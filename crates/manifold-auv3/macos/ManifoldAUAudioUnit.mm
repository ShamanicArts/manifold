#import "ManifoldAUAudioUnit.h"

#include <atomic>
#include <cmath>
#include <cstring>
#include <vector>

namespace {

constexpr uint32_t kDefaultMaxFrames = 4096;
constexpr size_t kMaxBlockMidiEvents = 512;
constexpr size_t kMaxBlockParamEvents = 512;
constexpr size_t kMaxBlockOutMidiEvents = 256;

struct RealtimeRenderState {
    ManifoldAuv3 *engine = nullptr;
    bool hasAudioInput = false;
    bool isInstrument = false;
    std::atomic<bool> bypassed{false};
    uint32_t maxFrames = 0;
    std::vector<float> inLeft;
    std::vector<float> inRight;
    std::vector<float> outLeft;
    std::vector<float> outRight;
};

} // namespace

@implementation ManifoldAUAudioUnit {
    ManifoldAuv3 *_engine;
    AUAudioUnitBus *_inputBus;
    AUAudioUnitBus *_outputBus;
    AUAudioUnitBusArray *_inputBusArray;
    AUAudioUnitBusArray *_outputBusArray;
    AUParameterTree *_parameterTree;
    NSArray<AUAudioUnitPreset *> *_factoryPresets;
    AUAudioUnitPreset *_currentPreset;
    RealtimeRenderState *_rtState;
    BOOL _hasAudioInput;
    BOOL _isInstrument;
    BOOL _hasMidiOutput;
}

- (nullable instancetype)initWithComponentDescription:(AudioComponentDescription)componentDescription
                                              options:(AudioComponentInstantiationOptions)options
                                                error:(NSError **)outError {
    self = [super initWithComponentDescription:componentDescription options:options error:outError];
    if (!self) {
        return nil;
    }

    _engine = manifold_auv3_new();
    if (!_engine) {
        if (outError) {
            *outError = [NSError errorWithDomain:NSOSStatusErrorDomain
                                            code:kAudioUnitErr_FailedInitialization
                                        userInfo:nil];
        }
        return nil;
    }

    _isInstrument = (componentDescription.componentType == kAudioUnitType_MusicDevice) ||
                    manifold_auv3_product_is_instrument();
    _hasAudioInput = (componentDescription.componentType != kAudioUnitType_MusicDevice) &&
                     manifold_auv3_has_audio_input(_engine);
    _hasMidiOutput = manifold_auv3_has_midi_output(_engine);

    _rtState = new RealtimeRenderState();
    _rtState->engine = _engine;
    _rtState->hasAudioInput = _hasAudioInput;
    _rtState->isInstrument = _isInstrument;

    AVAudioFormat *defaultFormat = [[AVAudioFormat alloc] initStandardFormatWithSampleRate:48000.0
                                                                                  channels:2];
    NSError *busError = nil;
    _outputBus = [[AUAudioUnitBus alloc] initWithFormat:defaultFormat error:&busError];
    if (!_outputBus) {
        if (outError) *outError = busError;
        return nil;
    }
    _outputBus.maximumChannelCount = 2;
    _outputBusArray = [[AUAudioUnitBusArray alloc] initWithAudioUnit:self
                                                             busType:AUAudioUnitBusTypeOutput
                                                              busses:@[_outputBus]];

    if (_hasAudioInput) {
        _inputBus = [[AUAudioUnitBus alloc] initWithFormat:defaultFormat error:&busError];
        if (!_inputBus) {
            if (outError) *outError = busError;
            return nil;
        }
        _inputBus.maximumChannelCount = 2;
        _inputBusArray = [[AUAudioUnitBusArray alloc] initWithAudioUnit:self
                                                                busType:AUAudioUnitBusTypeInput
                                                                 busses:@[_inputBus]];
    } else {
        _inputBusArray = [[AUAudioUnitBusArray alloc] initWithAudioUnit:self
                                                                busType:AUAudioUnitBusTypeInput
                                                                 busses:@[]];
    }

    self.maximumFramesToRender = kDefaultMaxFrames;

    [self buildParameterTree];
    [self buildFactoryPresets];
    return self;
}

- (void)dealloc {
    if (_engine) {
        manifold_auv3_deallocate(_engine);
        manifold_auv3_free(_engine);
        _engine = nullptr;
    }
    if (_rtState) {
        delete _rtState;
        _rtState = nullptr;
    }
}

- (nullable ManifoldAuv3 *)engineHandle {
    return _engine;
}

- (BOOL)isInstrument {
    return _isInstrument;
}

- (void)buildParameterTree {
    uint32_t count = manifold_auv3_param_count(_engine);
    NSMutableArray<AUParameter *> *params = [NSMutableArray arrayWithCapacity:count];
    for (uint32_t i = 0; i < count; ++i) {
        ManifoldAuv3ParamInfo info{};
        if (!manifold_auv3_param_info(_engine, i, &info)) {
            continue;
        }
        NSString *name = [NSString stringWithUTF8String:info.name];
        if (!name || name.length == 0) {
            name = [NSString stringWithFormat:@"Param %u", i];
        }
        NSString *identifier = [NSString stringWithFormat:@"p%llu", (unsigned long long)info.address];
        NSString *unitName = info.unit[0] != '\0' ? [NSString stringWithUTF8String:info.unit] : nil;

        AudioUnitParameterOptions flags = kAudioUnitParameterFlag_IsReadable |
                                          kAudioUnitParameterFlag_IsWritable;
        // Indexed parameters accept instantaneous changes only.
        if (!info.discrete) {
            flags |= kAudioUnitParameterFlag_CanRamp;
        }
        AudioUnitParameterUnit unit = info.discrete ? kAudioUnitParameterUnit_Indexed
                                                    : (unitName ? kAudioUnitParameterUnit_CustomUnit
                                                                : kAudioUnitParameterUnit_Generic);

        AUParameter *param = [AUParameterTree createParameterWithIdentifier:identifier
                                                                       name:name
                                                                    address:info.address
                                                                        min:info.min_value
                                                                        max:info.max_value
                                                                       unit:unit
                                                                   unitName:unitName
                                                                      flags:flags
                                                               valueStrings:nil
                                                        dependentParameters:nil];
        param.value = info.default_value;
        [params addObject:param];
    }

    _parameterTree = [AUParameterTree createTreeWithChildren:params];
    __weak ManifoldAUAudioUnit *weakSelf = self;

    _parameterTree.implementorValueObserver = ^(AUParameter *param, AUValue value) {
        ManifoldAUAudioUnit *strongSelf = weakSelf;
        if (!strongSelf || !strongSelf->_engine) return;
        manifold_auv3_param_set(strongSelf->_engine, param.address, value);
    };
    _parameterTree.implementorValueProvider = ^AUValue(AUParameter *param) {
        ManifoldAUAudioUnit *strongSelf = weakSelf;
        if (!strongSelf || !strongSelf->_engine) return 0.0f;
        return manifold_auv3_param_get(strongSelf->_engine, param.address);
    };
    _parameterTree.implementorStringFromValueCallback = ^NSString *(AUParameter *param, const AUValue *valuePtr) {
        ManifoldAUAudioUnit *strongSelf = weakSelf;
        if (!strongSelf || !strongSelf->_engine) {
            return [NSString stringWithFormat:@"%.3f", valuePtr ? *valuePtr : 0.0f];
        }
        float val = valuePtr ? *valuePtr : manifold_auv3_param_get(strongSelf->_engine, param.address);
        char buf[128];
        size_t len = manifold_auv3_param_format(strongSelf->_engine, param.address, val, buf, sizeof(buf));
        if (len > 0) {
            return [NSString stringWithUTF8String:buf];
        }
        return [NSString stringWithFormat:@"%.3f", val];
    };
}

- (void)buildFactoryPresets {
    uint32_t count = manifold_auv3_preset_count(_engine);
    NSMutableArray<AUAudioUnitPreset *> *presets = [NSMutableArray arrayWithCapacity:count];
    for (uint32_t i = 0; i < count; ++i) {
        char buf[128];
        size_t len = manifold_auv3_preset_name(_engine, i, buf, sizeof(buf));
        AUAudioUnitPreset *preset = [[AUAudioUnitPreset alloc] init];
        preset.number = (NSInteger)i;
        preset.name = len > 0 ? [NSString stringWithUTF8String:buf]
                              : [NSString stringWithFormat:@"Preset %u", i + 1];
        [presets addObject:preset];
    }
    _factoryPresets = [presets copy];
    if (_factoryPresets.count > 0) {
        _currentPreset = _factoryPresets[0];
    }
}

- (void)refreshTreeFromEngine {
    for (AUParameter *param in _parameterTree.allParameters) {
        float val = manifold_auv3_param_get(_engine, param.address);
        [param setValue:val originator:nil];
    }
}

- (AUAudioUnitBusArray *)inputBusses {
    return _inputBusArray;
}

- (AUAudioUnitBusArray *)outputBusses {
    return _outputBusArray;
}

- (AUParameterTree *)parameterTree {
    return _parameterTree;
}

- (NSArray<AUAudioUnitPreset *> *)factoryPresets {
    return _factoryPresets;
}

- (AUAudioUnitPreset *)currentPreset {
    return _currentPreset;
}

- (void)setCurrentPreset:(AUAudioUnitPreset *)currentPreset {
    if (!currentPreset) {
        _currentPreset = nil;
        return;
    }
    if (currentPreset.number >= 0 && (NSUInteger)currentPreset.number < _factoryPresets.count) {
        if (manifold_auv3_preset_select(_engine, (uint32_t)currentPreset.number)) {
            _currentPreset = currentPreset;
            [self refreshTreeFromEngine];
        }
    } else {
        _currentPreset = currentPreset;
    }
}

- (NSDictionary<NSString *, id> *)fullState {
    NSMutableDictionary<NSString *, id> *state =
        [[super fullState] mutableCopy] ?: [NSMutableDictionary dictionary];
    size_t len = 0;
    uint8_t *bytes = manifold_auv3_state_save(_engine, &len);
    if (bytes && len > 0) {
        state[@"manifoldState"] = [NSData dataWithBytes:bytes length:len];
        manifold_auv3_bytes_free(bytes, len);
    }
    return state;
}

- (void)setFullState:(NSDictionary<NSString *, id> *)fullState {
    [super setFullState:fullState];
    id raw = fullState[@"manifoldState"];
    if ([raw isKindOfClass:[NSData class]]) {
        NSData *data = (NSData *)raw;
        if (data.length > 0) {
            manifold_auv3_state_restore(_engine, (const uint8_t *)data.bytes, data.length);
            [self refreshTreeFromEngine];
        }
    }
}

- (BOOL)shouldBypassEffect {
    return _rtState->bypassed.load(std::memory_order_acquire);
}

- (void)setShouldBypassEffect:(BOOL)shouldBypassEffect {
    _rtState->bypassed.store(shouldBypassEffect ? true : false, std::memory_order_release);
}

- (BOOL)canProcessInPlace {
    return _hasAudioInput;
}

- (NSArray<NSNumber *> *)channelCapabilities {
    if (_hasAudioInput) {
        return @[@1, @1, @2, @2];
    }
    return @[@0, @1, @0, @2];
}

- (NSTimeInterval)latency {
    return manifold_auv3_latency_seconds(_engine);
}

- (NSTimeInterval)tailTime {
    return manifold_auv3_tail_seconds(_engine);
}

- (NSArray<NSString *> *)MIDIOutputNames {
    return _hasMidiOutput ? @[@"MIDI Out"] : @[];
}

- (BOOL)allocateRenderResourcesAndReturnError:(NSError **)outError {
    if (![super allocateRenderResourcesAndReturnError:outError]) {
        return NO;
    }

    AVAudioFormat *outFmt = _outputBus.format;
    if (outFmt.channelCount < 1 || outFmt.channelCount > 2) {
        if (outError) {
            *outError = [NSError errorWithDomain:NSOSStatusErrorDomain
                                            code:kAudioUnitErr_FormatNotSupported
                                        userInfo:nil];
        }
        [super deallocateRenderResources];
        return NO;
    }
    if (_hasAudioInput && _inputBus) {
        AVAudioFormat *inFmt = _inputBus.format;
        if (inFmt.channelCount < 1 || inFmt.channelCount > 2 ||
            std::fabs(inFmt.sampleRate - outFmt.sampleRate) > 0.5) {
            if (outError) {
                *outError = [NSError errorWithDomain:NSOSStatusErrorDomain
                                                code:kAudioUnitErr_FormatNotSupported
                                            userInfo:nil];
            }
            [super deallocateRenderResources];
            return NO;
        }
    }

    uint32_t maxFrames = self.maximumFramesToRender;
    if (maxFrames == 0) {
        maxFrames = kDefaultMaxFrames;
    }

    if (!manifold_auv3_allocate(_engine, outFmt.sampleRate, maxFrames)) {
        if (outError) {
            *outError = [NSError errorWithDomain:NSOSStatusErrorDomain
                                            code:kAudioUnitErr_FailedInitialization
                                        userInfo:nil];
        }
        [super deallocateRenderResources];
        return NO;
    }

    _rtState->maxFrames = maxFrames;
    _rtState->inLeft.assign(maxFrames, 0.0f);
    _rtState->inRight.assign(maxFrames, 0.0f);
    _rtState->outLeft.assign(maxFrames, 0.0f);
    _rtState->outRight.assign(maxFrames, 0.0f);
    return YES;
}

- (void)deallocateRenderResources {
    manifold_auv3_deallocate(_engine);
    _rtState->inLeft.clear();
    _rtState->inRight.clear();
    _rtState->outLeft.clear();
    _rtState->outRight.clear();
    _rtState->maxFrames = 0;
    [super deallocateRenderResources];
}

- (void)reset {
    [super reset];
    manifold_auv3_reset(_engine);
}

- (AUInternalRenderBlock)internalRenderBlock {
    RealtimeRenderState *rt = _rtState;
    AUHostMusicalContextBlock musicalContext = self.musicalContextBlock;
    AUHostTransportStateBlock transportState = self.transportStateBlock;
    AUMIDIOutputEventBlock midiOutBlock = self.MIDIOutputEventBlock;

    return ^AUAudioUnitStatus(
        AudioUnitRenderActionFlags *actionFlags,
        const AudioTimeStamp *timestamp,
        AUAudioFrameCount frameCount,
        NSInteger outputBusNumber,
        AudioBufferList *outputData,
        const AURenderEvent *realtimeEventListHead,
        AURenderPullInputBlock pullInputBlock) {
        if (outputBusNumber != 0 || !outputData || outputData->mNumberBuffers == 0) {
            return kAudioUnitErr_InvalidParameter;
        }
        if (frameCount > rt->maxFrames) {
            return kAudioUnitErr_TooManyFramesToProcess;
        }

        const uint32_t frames = (uint32_t)frameCount;
        const bool stereoOut = outputData->mNumberBuffers >= 2;

        // CoreAudio allows hosts to pass mData == NULL to ask the AU to provide buffers.
        if (outputData->mBuffers[0].mData == nullptr) {
            outputData->mBuffers[0].mData = rt->outLeft.data();
            outputData->mBuffers[0].mDataByteSize = frames * sizeof(float);
        }
        if (stereoOut && outputData->mBuffers[1].mData == nullptr) {
            outputData->mBuffers[1].mData = rt->outRight.data();
            outputData->mBuffers[1].mDataByteSize = frames * sizeof(float);
        }

        float *outL = static_cast<float *>(outputData->mBuffers[0].mData);
        float *outR = stereoOut ? static_cast<float *>(outputData->mBuffers[1].mData) : nullptr;

        const float *inL = nullptr;
        const float *inR = nullptr;

        if (rt->hasAudioInput && pullInputBlock != nil) {
            // Pull into dedicated non-aliasing scratch buffers so in-place processing is safe.
            struct {
                UInt32 mNumberBuffers;
                AudioBuffer mBuffers[2];
            } inputList;
            inputList.mNumberBuffers = stereoOut ? 2 : 1;
            inputList.mBuffers[0].mNumberChannels = 1;
            inputList.mBuffers[0].mDataByteSize = frames * sizeof(float);
            inputList.mBuffers[0].mData = rt->inLeft.data();
            inputList.mBuffers[1].mNumberChannels = 1;
            inputList.mBuffers[1].mDataByteSize = frames * sizeof(float);
            inputList.mBuffers[1].mData = rt->inRight.data();

            AudioUnitRenderActionFlags pullFlags = 0;
            AUAudioUnitStatus pullStatus = pullInputBlock(
                &pullFlags, timestamp, frameCount, 0,
                reinterpret_cast<AudioBufferList *>(&inputList));
            if (pullStatus != noErr) {
                return pullStatus;
            }
            inL = rt->inLeft.data();
            inR = stereoOut ? rt->inRight.data() : rt->inLeft.data();

            if (!rt->isInstrument && rt->bypassed.load(std::memory_order_relaxed)) {
                std::memcpy(outL, inL, frames * sizeof(float));
                if (outR) {
                    std::memcpy(outR, inR, frames * sizeof(float));
                }
                return noErr;
            }
        }

        // Gather transport info
        ManifoldAuv3Transport transport{};
        transport.tempo_bpm = 120.0;
        transport.time_sig_num = 4;
        transport.time_sig_den = 4;
        if (musicalContext != nil) {
            double tempo = 120.0;
            double beatNum = 4.0;
            NSInteger beatDen = 4;
            double currentBeat = 0.0;
            double downbeat = 0.0;
            if (musicalContext(&tempo, &beatNum, &beatDen, &currentBeat, nullptr, &downbeat)) {
                transport.valid = true;
                transport.tempo_bpm = tempo;
                transport.ppq_position = currentBeat;
                transport.bar_start_ppq = downbeat;
                transport.time_sig_num = (uint16_t)(beatNum > 0.0 ? beatNum : 4.0);
                transport.time_sig_den = (uint16_t)(beatDen > 0 ? beatDen : 4);
            }
        }
        if (transportState != nil) {
            AUHostTransportStateFlags tFlags = 0;
            if (transportState(&tFlags, nullptr, nullptr, nullptr)) {
                transport.playing = (tFlags & AUHostTransportStateMoving) != 0;
            }
        }

        // Parse sample-accurate AURenderEvents into fixed stack buffers (zero allocs).
        ManifoldAuv3MidiEvent midiBuf[kMaxBlockMidiEvents];
        size_t midiCount = 0;
        ManifoldAuv3ParamEvent paramBuf[kMaxBlockParamEvents];
        uint32_t rampFrames[kMaxBlockParamEvents];
        size_t paramCount = 0;

        const int64_t nowSample = timestamp ? (int64_t)timestamp->mSampleTime : 0;
        for (const AURenderEvent *ev = realtimeEventListHead; ev != nullptr; ev = ev->head.next) {
            int64_t rawOffset = ev->head.eventSampleTime - nowSample;
            uint32_t offset = rawOffset <= 0 ? 0 : (rawOffset >= frames ? frames - 1 : (uint32_t)rawOffset);

            switch (ev->head.eventType) {
                case AURenderEventParameter:
                case AURenderEventParameterRamp:
                    if (paramCount == kMaxBlockParamEvents) {
                        std::memset(outL, 0, frames * sizeof(float));
                        if (outR) std::memset(outR, 0, frames * sizeof(float));
                        return kAudioUnitErr_InvalidParameter;
                    }
                    {
                        rampFrames[paramCount] = ev->head.eventType == AURenderEventParameterRamp
                            ? ev->parameter.rampDurationSampleFrames : 0;
                        paramBuf[paramCount++] = ManifoldAuv3ParamEvent{
                            offset,
                            ev->parameter.parameterAddress,
                            ev->parameter.value,
                        };
                    }
                    break;
                case AURenderEventMIDI:
                    if (ev->MIDI.length >= 2 && midiCount < kMaxBlockMidiEvents) {
                        midiBuf[midiCount++] = ManifoldAuv3MidiEvent{
                            offset,
                            ev->MIDI.data[0],
                            ev->MIDI.data[1],
                            ev->MIDI.length >= 3 ? ev->MIDI.data[2] : (uint8_t)0,
                            ev->MIDI.cable,
                        };
                    }
                    break;
#if defined(__MAC_12_0) && __MAC_OS_X_VERSION_MAX_ALLOWED >= __MAC_12_0
                case AURenderEventMIDIEventList: {
                    const MIDIEventList *list = &ev->MIDIEventsList.eventList;
                    const MIDIEventPacket *pkt = &list->packet[0];
                    for (UInt32 p = 0; p < list->numPackets; ++p) {
                        for (UInt32 w = 0; w < pkt->wordCount && midiCount < kMaxBlockMidiEvents; ++w) {
                            uint32_t word = pkt->words[w];
                            uint8_t msgType = (word >> 28) & 0x0F;
                            if (msgType == 0x2) { // MIDI 1.0 Channel Voice UMP
                                uint8_t group = (word >> 24) & 0x0F;
                                uint8_t status = (word >> 16) & 0xFF;
                                uint8_t d1 = (word >> 8) & 0x7F;
                                uint8_t d2 = word & 0x7F;
                                midiBuf[midiCount++] = ManifoldAuv3MidiEvent{
                                    offset, status, d1, d2, group,
                                };
                            }
                        }
                        pkt = MIDIEventPacketNext(pkt);
                    }
                    break;
                }
#endif
                default:
                    break;
            }
        }

        ManifoldAuv3MidiEvent outMidiBuf[kMaxBlockOutMidiEvents];
        size_t outMidiWritten = 0;

        bool ok = manifold_auv3_render_v2(
            rt->engine,
            inL,
            inR,
            outL,
            outR ? outR : rt->outRight.data(),
            frames,
            &transport,
            midiBuf,
            midiCount,
            paramBuf,
            paramCount,
            rampFrames,
            midiOutBlock ? outMidiBuf : nullptr,
            midiOutBlock ? kMaxBlockOutMidiEvents : 0,
            &outMidiWritten);
        if (!ok) {
            std::memset(outL, 0, frames * sizeof(float));
            if (outR) std::memset(outR, 0, frames * sizeof(float));
            return kAudioUnitErr_FailedInitialization;
        }

        if (actionFlags) {
            *actionFlags &= ~kAudioUnitRenderAction_OutputIsSilence;
        }

        if (midiOutBlock && outMidiWritten > 0) {
            for (size_t i = 0; i < outMidiWritten; ++i) {
                const auto &m = outMidiBuf[i];
                uint8_t bytes[3] = {m.status, m.data1, m.data2};
                uint8_t hi = m.status & 0xF0;
                NSInteger len = (hi == 0xC0 || hi == 0xD0) ? 2 : 3;
                midiOutBlock(nowSample + (AUEventSampleTime)m.sample_offset, m.port_index, len, bytes);
            }
        }

        return noErr;
    };
}

@end
