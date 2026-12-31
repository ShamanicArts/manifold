import { createTonewheelEngine, prepareTonewheelMap } from '../index.js';
import type { TonewheelEngineOptions } from '../engines.js';
import { createGraphWorkspace } from '../graph-workspace.js';
import { createMockPluginHost } from '../test-host.js';
import { mountDeviceView } from '../ui/project-view.js';
import { mountCustomView } from '../ui/custom-view.js';
import type { WebView } from '../presentation.js';
import { BrowserGraphHost, createKitSession } from '../browser.js';

// Consumer check: createMockPluginHost satisfies both mountDeviceView and mountCustomView.
{
  const mockDev = createEffect({ id: 'type-check-fx', name: 'Type Check FX' });
  const mockHost = createMockPluginHost(mockDev);
  const el = null as unknown as HTMLElement;
  const viewDef = null as unknown as WebView;
  void (() => {
    mountDeviceView(el, mockDev, mockHost);
    void mountCustomView(el, viewDef, mockHost);
  });
}
import type { EventAdmission, GraphEvent, MidiTrace } from '../browser.js';
import { defineNetwork, HostServices } from '@shamanicarts/manifold/host-services';
import * as manifold from '../graph.js';
import { createDynamicEqEngine } from '../creative.js';
createDynamicEqEngine({ externalKey: true, bands: [{ detectorHz: 220 }] }).inputs.key;
// @ts-expect-error A self-keyed EQ has no separate key input.
createDynamicEqEngine().inputs.key;

const namespaceGraph = manifold.createGraphWorkspace();
namespaceGraph.add(manifold.svf.type, { id: 89 }).parameter('cutoff').set(1000);
namespaceGraph.add(manifold.eq8.type, { id: 88 }).parameter('band4Frequency').set(500);
manifold.defineNetwork({ udp: '127.0.0.1:0' }).onEvent(() => null);
// @ts-expect-error A filter has no oscillator frequency parameter.
namespaceGraph.add(manifold.svf.type, { id: 87 }).parameter('frequency');

defineNetwork({ udp: '127.0.0.1:0', link: { tempo: 120 } }).onEvent((event, accepted) => {
  return { reply: { type: event.type, revision: accepted.revision } };
});
// @ts-expect-error Network event handlers are callbacks, not callback names.
defineNetwork({}).onEvent('onNetwork');
// @ts-expect-error Link tempo is numeric.
defineNetwork({ link: { tempo: 'fast' } });

declare const host: BrowserGraphHost;
const features = namespaceGraph.add(manifold.spectralFeatures.type, { id: 86 });
features.parameter('minimumRms').set(0.01);
features.output('centroidHz');
features.output('novelty');
manifold.WORKSPACE_TYPES['spectral-features'].analysis?.hopFrames;
// @ts-expect-error The descriptor node produces control ports only.
features.output('audio');
const stereoLevels = namespaceGraph.add(manifold.stereoDetector.type, { id: 196 });
stereoLevels.parameter('holdMs').set(25);
stereoLevels.input('audio');
stereoLevels.output('linked');
stereoLevels.output('left');
stereoLevels.output('right');
// @ts-expect-error A detector returns envelopes only.
stereoLevels.output('audio');
const configuredGraph = createGraphWorkspace();
const mask = configuredGraph.add(manifold.spectralMask.type, { id: 33 });
mask.input('key');
mask.parameter('floorDb').set(-30);
mask.output('out');
// @ts-expect-error The independent key is a stereo audio input.
mask.output('key');
const configuredMixer = configuredGraph.add('mixer', { id: 4, config: { inputs: 13 } });
configuredMixer.input('in-13');
configuredGraph.describeNode(configuredMixer).outputs;
// @ts-expect-error Mixer configuration uses named constructor fields.
configuredGraph.add('mixer', { id: 5, config: { inputCount: 13 } });
// @ts-expect-error Mixer has no audio input named "audio".
configuredMixer.input('audio');
const admission: Promise<EventAdmission> = host.sendEventBatch([
  { nodeId: 4, kind: 0, note: 60, velocity: 100, offset: 64 },
]);
const bend: GraphEvent = { nodeId: 4, kind: 3, note: 0, velocity: 64 };
host.sendEventBatch([bend]);
const trace: Promise<MidiTrace> = host.readMidiTrace();
// @ts-expect-error Unknown MIDI event kind.
host.sendEventBatch([{ nodeId: 4, kind: 88, note: 60 }]);

const graph = createGraphWorkspace();
const oscillator = graph.add('oscillator', { id: 4 });
const configuredLoop = graph.add('loop-capture', { id: 20, config: { capacitySeconds: 0.5 } });
graph.configure(configuredLoop, { capacitySeconds: 1.5 });
graph.add('fixed-gain', { id: 21, config: { gain: 0.25 } });
// @ts-expect-error Misspelled constructor field.
graph.add('loop-capture', { id: 22, config: { capacity: 1 } });
// @ts-expect-error Live transport is a parameter, not structural configuration.
graph.configure(configuredLoop, { playing: true });
// @ts-expect-error Oscillator live frequency is a parameter.
graph.add('oscillator', { id: 23, config: { capacitySeconds: 1 } });
const discoveredNode = graph.find(20);
if (discoveredNode) graph.configure(discoveredNode, { capacitySeconds: 1.5 });
const lfo = graph.add('lfo', { id: 5 });
const gain = graph.add('modulated-gain', { id: 6 });
graph.connect(oscillator.output('out'), gain.input('audio'));
graph.connect(lfo.output('inv'), gain.input('cv'));
graph.connect(gain.output('out'), graph.output.input('in'));

// @ts-expect-error The LFO has no fourth output.
lfo.output('missing');
// @ts-expect-error Control cannot connect to an audio input.
graph.connect(lfo.output('inv'), gain.input('audio'));
// @ts-expect-error The type ID must be in the generated Rust catalog.
graph.add('unlisted-processor', { id: 10 });
import { compileTracker } from '@shamanicarts/manifold/tracker';
const phrase = compileTracker({
  instruments: ['a'],
  rows: [[{ id: 'one', kind: 'attack', instrument: 'a', note: 60 }]],
});
const columnPitch: number | undefined = phrase.stateAt(1).memory[0]?.note;
const tupleWords: number[] = phrase.midiNotes('a');
// @ts-expect-error Compiled note timings are immutable.
phrase.notes[0].tick = 256;

import { instantiateProjectPackage, type PackageController } from '../package.js';
async function eventOnlyPackage(host: BrowserGraphHost, bytes: string) {
  interface InstrumentController extends PackageController {
    event(event: { kind: 0; note: number; velocity: number }): Promise<unknown>;
  }
  const { controller } = await instantiateProjectPackage<InstrumentController>(bytes, host);
  await controller.event({ kind: 0, note: 60, velocity: 100 });
  controller.toProject();
}
import {
  LiveProjectRuntime,
  type EventMappingSession,
  type ProjectEvent,
} from '../live-project.js';
import { decodeMidiControl } from '../midi-control.js';
import { getProgram } from '../examples/primitive-library.mjs';
const playableCreator = new LiveProjectRuntime(null, getProgram('voice-synth').source);
const note: ProjectEvent | null = decodeMidiControl(new Uint8Array([0x90, 60, 100]));
if (note) playableCreator.request({ operation: 'event.send', event: note });
declare const eventSession: EventMappingSession;
eventSession.parameters([{ nodeId: 31, id: 4, value: 1 }]);
playableCreator
  .presentation()
  .components.filter((c) => c.type === 'keyboard')
  .map((c) => c.firstNote);

import type { PaintUI, ComponentStyle } from '../live-project.js';
declare const painter: PaintUI;
const palette: ComponentStyle = { accent: '#38bdf8', background: '#112a36', text: '#e0f2fe' };
painter.label('Play', 'title', { fontSize: 22, group: 'Sound', style: palette });
painter.curve({
  id: 'preview',
  points: [
    [0, 0.5],
    [1, 0.5],
  ],
  height: 160,
  style: palette,
});
// @ts-expect-error Arbitrary CSS is not part of the portable color contract.
const unsupportedStyle: ComponentStyle = { display: 'grid' };

const wideMixer = graph.add('mixer', { id: 300, config: { inputs: 513 } });
graph.connect(graph.input.output('out'), wideMixer.input('in-513'));
wideMixer.parameter('input513Gain').set(0.5);
wideMixer.parameter('input513Pan').set(-1);
// @ts-expect-error Mixer controls retain meaningful names, not arbitrary strings.
wideMixer.parameter('unrelatedParameter');
import { createEffect } from '../device.js';
import { mixer as mixerDefinition } from '../primitives.js';
const wideEffect = createEffect({ id: 'wide-mix', name: 'Wide mix' });
const wideBlend = wideEffect.add('mix', mixerDefinition, { config: { inputs: 513 } });
wideEffect.connect(wideEffect.inputs.audio, wideBlend.inputs['in-513']);
wideEffect.control('lastLevel', wideBlend.parameters.input513Gain, {
  label: 'Last input',
  min: 0,
  max: 2,
  default: 0.5,
});

// A Device's face and networking take control references, not paths.
import { createDevice, audio } from '../device.js';
import { oscillator as oscillatorDefinition } from '../primitives.js';
const typedDevice = createDevice({ id: 'typed', name: 'Typed' });
typedDevice.output('audio', audio.stereo);
const typedVoice = typedDevice.add('voice', oscillatorDefinition);
const typedPitch = typedDevice.control('pitch', typedVoice.parameters.frequency, {
  label: 'Pitch',
  min: 40,
  max: 2000,
  default: 220,
});
typedDevice.label('title', 'Tone', { group: 'Play', fontSize: 20 });
typedDevice.present((ui, live) => {
  ui.control(typedPitch);
  ui.label(`${live.value(typedPitch)} Hz`, { id: 'readout' });
});
typedDevice.network({ udp: '127.0.0.1:0' }, (event, live) => ({
  set: [[typedPitch, live.value(typedPitch) * 2]],
}));
// @ts-expect-error The oscillator's parameter is frequency, not an invented pitch member.
typedVoice.parameters.pitch;
// @ts-expect-error The face reads values by control reference, not by path.
typedDevice.present((ui, live) => live.value('/pitch'));

// Device buses of any width; channels are selected and joined explicitly.
import {
  createDevice as createBusDevice,
  audio as deviceAudio,
  midi as deviceMidi,
} from '../device.js';
const buses = createBusDevice({ id: 'buses', name: 'Buses' });
const busMain = buses.input('main', deviceAudio.channels(3), { name: 'Main', optional: false });
const busAux = buses.input('aux', deviceAudio.mono, { optional: true });
const busOut = buses.output('out', deviceAudio.channels(4), { name: 'Out' });
buses.connect(deviceAudio.join(busMain.select(2), busAux), busOut.select(0, 1));
const busNotes = buses.input('notes', deviceMidi.events);
// @ts-expect-error MIDI references have no channels to select.
busNotes.select(0);
// @ts-expect-error Output buses have no optional flag.
buses.output('send', deviceAudio.mono, { optional: true });

import { defineCustomNode } from '../index.js';
const customClip = defineCustomNode({
  schemaVersion: 1,
  typeId: 'example/clip',
  displayName: 'Clip',
  version: '1',
  inputs: [{ name: 'audio', signal: 'audio' }],
  outputs: [{ name: 'out', signal: 'audio' }],
  parameters: [
    {
      id: 12,
      name: 'drive',
      label: 'Drive',
      min: 0,
      max: 4,
      default: 1,
      discrete: false,
      unit: 'x',
    },
  ],
});
const clipDevice = createEffect({ id: 'clip', name: 'Clip' });
const clip = clipDevice.add('sat', customClip).configure({ drive: 2.8 });
clipDevice.connect(clipDevice.inputs.audio, clip.inputs.audio);
clipDevice.connect(clip.outputs.out, clipDevice.outputs.audio);
const clipDrive = clipDevice.control('drive', clip.parameters.drive);
clipDevice.present((ui) => ui.control(clipDrive));
const serializedClip: string = clipDevice.toProjectJson();
const customHandle = graph.add(customClip.type, { id: 91, config: { drive: 2 } });
graph.describeNode(customHandle);
customHandle.parameter('drive').set(3);
// @ts-expect-error Named custom parameters are inferred from the spec.
clip.configure({ voltage: 3 });
// @ts-expect-error A custom parameter's modulation port expects a control signal.
clipDevice.connect(clipDevice.inputs.audio, clip.inputs.drive);
// @ts-expect-error Only declared output names exist.
clip.outputs.other;

import { startInstrument, startEffect, loadSample } from '@shamanicarts/manifold/browser';
import { createInstrument } from '@shamanicarts/manifold';
import { prepareKeyboardTuning, tunedPoly } from '@shamanicarts/manifold/tuning';
const tuning = prepareKeyboardTuning({ intervals: [300, '3/2', '3/1'], keyboard: [0, 1, null, 2] });
const reference: number | null = tuning.frequencies[69];
const tuned = createInstrument({ id: 'tuned', name: 'Tuned' });
const bank = tunedPoly(tuned, 'keys', 4, tuning, (voice, pitch) => {
  const osc = voice.add(manifold.oscillator);
  voice.connect(pitch, osc.inputs['parameter:1']);
  // @ts-expect-error Frequency is a control signal.
  voice.connect(pitch, voice.outputs.audio);
});
tuned.connect(bank.outputs.audio, tuned.outputs.audio);
// @ts-expect-error The compiled table is immutable.
tuning.frequencies[69] = 440;
// @ts-expect-error Compile edits before passing a tuning to the voice graph.
tunedPoly(tuned, 'bad', 1, tuning.source, () => {});

import { preparePartialTracks, temporalResynth } from '@shamanicarts/manifold';
const trackedDevice = createInstrument({ id: 'partials', name: 'Partials' });
const timeline = trackedDevice.add('timeline', temporalResynth);
const tracked = preparePartialTracks([[{ id: 'low', frequency: 220, amplitude: 0.4 }]], {
  fundamental: 220,
});
for (const target of tracked.targets) timeline.partials(target);
// @ts-expect-error Every peak requires an explicit, stable ID.
preparePartialTracks([[{ frequency: 220, amplitude: 1 }]], { fundamental: 220 });

async function playInBrowser(context: AudioContext, input: AudioNode) {
  const keys = createInstrument({ id: 'keys', name: 'Keys' });
  const player = await startInstrument(keys);
  await player.noteOn(60);
  await player.noteOff(60);
  const output = context.createAnalyser();
  const routed = await startInstrument(keys, { output, preparedWasmUrl: '/wire.wasm' });
  await routed.noteOn(64, 80);
  const fx = await startEffect(clipDevice, { input, output });
  const desk = createDevice({ id: 'desk', name: 'Desk' });
  desk.input('riff', audio.stereo);
  desk.input('bass', audio.stereo);
  desk.output('audio', audio.stereo);
  const mix = await startEffect(desk, { inputs: { riff: input, bass: input }, output });
  const saved: string = mix.toProjectJson();
  await mix.close();
  // @ts-expect-error Choose a single source or a map of named buses.
  await startEffect(clipDevice, { input, inputs: { audio: input } });
  keys.add(manifold.sampleInstrument).sample(await loadSample('key.wav'));
  const accepted: number = await fx.setControl(clipDrive, 2.8);
  await fx.setControl('drive', 2.8);
  await fx.setControl('/drive', 3);
  const preset: Readonly<Record<string, number>> = await fx.setControls({ drive: 2 });
  const now: number =
    fx.getControl(clipDrive) + preset.drive + fx.values.drive + fx.controls.drive.max;
  const stop: () => void = fx.onControl(({ name, value }) => console.log(name, value, now));
  stop();
  await player.allNotesOff();
  await player.controlChange(1, 64, 2);
  await player.pitchBend(8192);
  // @ts-expect-error Control values are numbers, choice names or booleans.
  await fx.setControl(clipDrive, { value: 1 });
  // @ts-expect-error Effects need an audio source.
  await startEffect(clipDevice);
  // @ts-expect-error An effect does not declare the standard MIDI input.
  await startInstrument(clipDevice);
  // @ts-expect-error An instrument has no standard audio input.
  await startEffect(keys, { input });
  await Promise.all([player.close(), routed.close(), fx.close()]);
}

import {
  createEffect as createChainEffect,
  lowPassFilter as chainFilter,
  stereoDelay as chainDelay,
  distortion as chainDrive,
} from '@shamanicarts/manifold';
const chained = createChainEffect({ id: 'chained', name: 'Chained' });
const chainedDrive = chained.add('drive', chainDrive, { drive: 4 });
const chainedFilter = chained.add('filter', chainFilter, { cutoff: 1400, mode: 'highpass' });
const chainedDelay = chained.add('delay', chainDelay).configure({ pingPong: true, freeze: false });
chained.chain(
  chained.inputs.audio,
  chainedDrive,
  chainedFilter,
  chainedDelay,
  chained.outputs.audio,
);
chained.connect(chainedDrive, chainedFilter);
chained.control('mode', chainedFilter.parameters.mode, { default: 'bandpass' });
const modeChoices: readonly string[] | undefined = chained.controls.mode.choices;
const modeDiscrete: boolean = chained.controls.mode.discrete;
// @ts-expect-error Inline values only name declared parameters.
chained.add('filter2', chainFilter, { frequency: 3 });

// PC-017 Layer 1: Atomic modulation visuals (`setModulationRange` + stereo `setModulation`)
import {
  mountCompactSlider as uiMountCompactSlider,
  mountFader as uiMountFader,
  mountKnob as uiMountKnob,
  mountMseg as uiMountMseg,
  mountPatchbay as uiMountPatchbay,
  mountPieDial as uiMountPieDial,
  createModulationSession as uiCreateModulationSession,
  attachPieModOverlay as uiAttachPieModOverlay,
  type ModulationInput as UiModulationInput,
  type StereoModulationInput as UiStereoModulationInput,
} from '../ui/index.js';
function checkCompoundEditors(canvas: HTMLElement, editor: HTMLElement) {
  uiMountMseg(canvas, { editor }).destroy();
  uiMountPatchbay(canvas, { editor, title: 'Studio' }).destroy();
  // @ts-expect-error The editor must be a DOM element.
  uiMountPatchbay(canvas, { editor: '#panel' });
}
function checkAtomicModulationTypes(el: HTMLElement) {
  const knob = uiMountKnob(el, {
    label: 'Cutoff',
    value: 0.5,
    modDepth: [0.2, -0.15],
    modRange: [0.2, 0.85],
  });
  const slider = uiMountCompactSlider(el, {
    label: 'Morph',
    value: 0.4,
    modRange: [0.1, 0.9],
  });
  const fader = uiMountFader(el, {
    label: 'Gain',
    value: 0,
    modRange: [0.25, 0.75],
  });
  const pie = uiMountPieDial(el, {
    size: 20,
    value: 0.5,
    bipolar: true,
    stereo: true,
    auxColour: 'var(--mf-amber)',
  });
  pie.setStereo(false);
  pie.setAuxColour(null);
  pie.destroy();
  const modSession = uiCreateModulationSession({
    getSources: () => [{ id: 'lfo1', label: 'LFO 1', short: 'L1', colour: 'var(--mf-cyan)' }],
    getTargets: () => [
      { id: 'cutoff', label: 'Cutoff', min: 20, max: 20000, scale: 'log', stereo: true },
    ],
    getRoutes: () => [{ sourceId: 'lfo1', targetId: 'cutoff', amount: 0.4, bipolar: true }],
    getTargetNorm: () => 0.5,
    getTargetValue: () => 1000,
  });
  const overlay = uiAttachPieModOverlay(modSession, { pieSize: 22 });
  overlay.registerTarget('cutoff', el, knob);
  overlay.registerTarget('morph', el, slider);
  overlay.registerTarget('gain', el, fader);
  overlay.setTargetModulation('cutoff', [0.2, -0.15]);
  overlay.destroy();
  const ownedOverlay = uiAttachPieModOverlay({ adapter: modSession.adapter, pieSize: 18 });
  ownedOverlay.destroy();
  modSession.destroy();
  const stereoEffective: UiStereoModulationInput = {
    left: 0.72,
    right: 0.34,
    mode: 'effective',
    color: 'var(--mf-cyan)',
  };
  const modPayloads: readonly UiModulationInput[] = [
    0.25,
    null,
    [0.2, -0.2],
    { left: 0.1, right: -0.1, mode: 'delta', colour: 'amber' },
    stereoEffective,
  ];
  for (const ctrl of [knob, slider, fader]) {
    ctrl.setModulationRange(0.2, 0.8);
    ctrl.setModulationRange(0.8, 0.2, 'cyan');
    ctrl.setModulationRange(0.2, 0.8, { color: 'var(--mf-mod)' });
    ctrl.setModulationRange(null);
    for (const payload of modPayloads) ctrl.setModulation(payload);
    ctrl.setModulation([0.15, -0.15], 'pink');
    ctrl.setModulation(0.2, 'var(--mf-mod)');
    ctrl.setModulation(0);
  }
  // @ts-expect-error mode must be 'delta' or 'effective'.
  knob.setModulation({ left: 0.5, right: 0.5, mode: 'absolute' });
}
void checkAtomicModulationTypes;

const organOptions: TonewheelEngineOptions = {
  lowNote: 48,
  highNote: 72,
  stops: [{ semitones: 0 }, { semitones: 12, gain: 0.75 }],
};
createTonewheelEngine(organOptions).inputs.midi;
const wheel: number = prepareTonewheelMap(organOptions).keys[0].terminals[1];
// @ts-expect-error A stop needs a semitone offset.
prepareTonewheelMap({ stops: [{ gain: 1 }] });

import { prepareWavetableMorph, wavetableOsc } from '../index.js';
const morph = prepareWavetableMorph(new Float32Array(64), new Float32Array(64), {
  frameCount: 65,
  halfTurn: 'negative',
});
const morphInstrument = createInstrument({ id: 'cycle', name: 'Cycle' });
morphInstrument.add('table', wavetableOsc, { table: 'Custom' }).wavetable(morph);
// @ts-expect-error Non-deterministic half-turn policies are not supported.
prepareWavetableMorph(morph[0], morph[1], { halfTurn: 'random' });

import { analyzeNoteEvents } from '../headless.js';
const occurrences = analyzeNoteEvents([new Float32Array(1024)], 48000, {
  channel: 'strongest',
  onsetFrames: [512],
});
const noteFrame: number | undefined = occurrences.events.at(0)?.startFrame;
void noteFrame;
// @ts-expect-error The channel choice is explicit.
analyzeNoteEvents([], 48000, { channel: 'guess' });

import { analyzeLandmarks, slicerCuts } from '../analysis.js';
const landmarks = analyzeLandmarks([new Float32Array(2000)], 48000, {
  sourceId: 'stem',
  revision: '1',
});
const cutPositions: number[] = slicerCuts(landmarks);
// @ts-expect-error An edit must identify the source and its revision.
analyzeLandmarks([new Float32Array(80)], 44100, { sourceId: 'stem' });

declare const services: HostServices;
services.bindOsc('127.0.0.1:0', { latePolicy: 'drop' });
services.sendOscBundle(1, '127.0.0.1:9000', { seconds: 0, fractional: 1 }, [
  { path: '/gain', args: [0.1, true] },
]);
// @ts-expect-error A single floating-point value loses low bits of the OSC time tag.
services.sendOscBundle(1, '127.0.0.1:9000', 3.5, []);

declare const kitHost: import('../browser.js').BrowserDeviceHost;
const kits = createKitSession(kitHost, { A: { rhythm: { fill: 2 }, kit: { decay: 0.2 } } });
const snapshot = await kits.launch('A');
await kits.reloadKit({ expectedRevision: snapshot.revision });
const storedKit = await kits.checkpoint();
await kits.restore(storedKit, { section: 'kit' });
// @ts-expect-error Device transport state is outside kit recall.
await kits.restore(storedKit, { section: 'transport' });

declare const noteHost: import('../browser.js').StartedDevice;
noteHost.exportVoiceTelemetry('voices/allocator').then((sample) => {
  const selected = sample?.focus({ note: 60, channel: 0 });
  if (sample && selected) {
    sample.targetEffective('cutoff', selected);
    sample.targetRange('cutoff')?.max[0];
    // @ts-expect-error The generation and allocator are needed for a stable lane reference.
    sample.focus({ index: 0 });
  }
});

import { createRotaryCabinetEngine, type RotaryCabinetEngineOptions } from '@shamanicarts/manifold';
const cabinetSettings: RotaryCabinetEngineOptions = {
  speed: 0.7,
  horn: { fastHz: 6.5 },
  drum: { fallSamples: 35000 },
};
const cabinet = wideEffect.add('cabinet', createRotaryCabinetEngine(cabinetSettings));
wideEffect.chain(wideEffect.inputs.audio, cabinet, wideEffect.outputs.audio);
// @ts-expect-error Rotor inertia uses samples.
createRotaryCabinetEngine({ horn: { riseSeconds: 0.3 } });
