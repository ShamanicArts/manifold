// Standalone `manifold-node-v1` Wasm pack for YUP `yup_dsp_jit` (`manifold/ydsp`).
//
// Audio-thread invariant:
// - `YdspWasmRuntime::registerKernel` and `freeKernel` run ONLY off the audio
//   callback during `manifold_node_create`, `manifold_node_receive_resource`,
//   and `manifold_node_destroy`.
// - `YdspWasmRuntime::beginBlock`, `callKernel`, and `blockFailed` execute 100%
//   in WebAssembly via direct `call_indirect` into `__indirect_function_table`
//   with ZERO JavaScript calls, ZERO `try/catch`, and ZERO allocations.
// - Emitted DSP kernels also import libm and YDSP runtime helpers directly from
//   `__indirect_function_table` (direct Wasm-to-Wasm calls).

#include <yup_dsp_jit/yup_dsp_jit.h>

#include <algorithm>
#include <array>
#include <bit>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <limits>
#include <memory>
#include <string>
#include <string_view>
#include <unordered_map>
#include <vector>

namespace {

constexpr uint32_t kAbiVersion = 1;
constexpr uint32_t kParamSlots = 16;
constexpr uint32_t kMaxMeters = 16;
constexpr size_t kMaxMidiEvents = 256;
constexpr size_t kMaxSourceBytes = 256 * 1024;
constexpr size_t kMaxStagingBytes = 4 * 1024 * 1024;
constexpr size_t kMaxResourceFloats = 2 * 1024 * 1024;
constexpr uint32_t kResourceYdspSource = 0x5944;
constexpr uint32_t kResourceYdspStatus = 0x5945;
constexpr uint32_t kCmdReset = 1;
constexpr uint32_t kCmdSetFastMath = 2;

constexpr const char* kDefaultPassthroughYdsp = R"(
processor Passthrough {
    input stream inL, inR;
    input event midi;
    output stream outL, outR;
    output parameter float level;

    process {
        outL = inL;
        outR = inR;
        level = max (abs (inL), abs (inR));
    }
}

graph Main {
    input stream inL, inR;
    input event midi;
    output stream outL, outR;
    output parameter float level;

    node pass = Passthrough;
    connection {
        inL -> pass.inL;
        inR -> pass.inR;
        midi -> pass.midi;
        pass.outL -> outL;
        pass.outR -> outR;
        pass.level -> level;
    }
}
)";

// Canonical manifest matching `crates/manifold-ydsp::official_ydsp_spec()` and
// `packages/manifold/ydsp.js::ydspNodeSpec()` byte-for-byte.
std::string buildManifestJson() {
    std::string out =
        "{\"schemaVersion\":1,\"nodes\":[{\"schemaVersion\":1,\"typeId\":\"manifold/ydsp\","
        "\"displayName\":\"YDSP Live JIT\",\"version\":\"0.2.69\","
        "\"inputs\":[{\"name\":\"audio\",\"signal\":\"audio\"},{\"name\":\"midi\",\"signal\":\"midi\"}],"
        "\"outputs\":[{\"name\":\"audio\",\"signal\":\"audio\"}],\"parameters\":[";
    for (uint32_t i = 0; i < kParamSlots; ++i) {
        if (i > 0) out += ',';
        out += "{\"id\":" + std::to_string(i) + ",\"name\":\"p" + std::to_string(i) +
               "\",\"label\":\"Param " + std::to_string(i + 1) +
               "\",\"unit\":\"\",\"min\":0.0,\"max\":1.0,\"default\":0.5,\"discrete\":false}";
    }
    out += "]}]}";
    return out;
}

std::string jsonEscape(std::string_view input) {
    std::string out;
    out.reserve(input.size() + 8);
    for (unsigned char c : input) {
        switch (c) {
        case '"':
            out += "\\\"";
            break;
        case '\\':
            out += "\\\\";
            break;
        case '\n':
            out += "\\n";
            break;
        case '\r':
            out += "\\r";
            break;
        case '\t':
            out += "\\t";
            break;
        default:
            if (c < 0x20) {
                char buf[8];
                std::snprintf(buf, sizeof(buf), "\\u%04x", static_cast<unsigned>(c));
                out += buf;
            } else {
                out.push_back(static_cast<char>(c));
            }
            break;
        }
    }
    return out;
}

std::string fmtFloat(double v) {
    if (!std::isfinite(v)) return "0";
    char buf[64];
    std::snprintf(buf, sizeof(buf), "%.9g", v);
    return buf;
}

// ---------------------------------------------------------------------------
// Direct Wasm-to-Wasm callback & libm table imported by emitted YDSP kernels
// ---------------------------------------------------------------------------

struct EnvEntry {
    const char* name;
    void (*fn)();
};

extern "C" {
void ydspCommitOutputEvent(yup::YdspOutputEventQueue* queue, int64_t shapeTag,
                           int32_t sampleOffset, int32_t endpointIndex);
void ydspTraceInt(yup::YdspTraceQueue* queue, int32_t slot, int64_t value);
void ydspTraceFloat(yup::YdspTraceQueue* queue, int32_t slot, double value);
void ydspTraceCommit(yup::YdspTraceQueue* queue, int32_t site);

static void manifoldYdspCommitOutputEventWasm(yup::YdspOutputEventQueue* queue, int32_t shapeTag,
                                              int32_t sampleOffset, int32_t endpointIndex) {
    ydspCommitOutputEvent(queue, static_cast<int64_t>(shapeTag), sampleOffset, endpointIndex);
}

static void manifoldYdspTransformWasm(yup::YdspKernelContext* ctx, int32_t planIndex,
                                      int32_t inverse) {
    if (ctx && ctx->transform) {
        ctx->transform(ctx->transforms, ctx->stateArrays, planIndex, inverse);
    }
}

static void manifoldYdspTraceIntWasm(yup::YdspTraceQueue* queue, int32_t slot, int32_t low,
                                     int32_t high) {
    const uint64_t bits = static_cast<uint32_t>(low) |
                          (static_cast<uint64_t>(static_cast<uint32_t>(high)) << 32);
    ydspTraceInt(queue, slot, std::bit_cast<int64_t>(bits));
}

// Off-audio-only host imports for instantiating newly emitted Wasm kernels into
// this module's exported `__indirect_function_table`.
__attribute__((import_module("manifold_jit"), import_name("register_kernel"))) int32_t
manifold_jit_register_kernel(const uint8_t* bytes, uint32_t len, const EnvEntry* env_table,
                             char* err_buf, uint32_t err_cap);

__attribute__((import_module("manifold_jit"), import_name("free_kernel"))) void
manifold_jit_free_kernel(int32_t slot);
} // extern "C"

#define MANIFOLD_YDSP_MATH_PAIR(fn, ...)                                                           \
    {#fn, reinterpret_cast<void (*)()>(static_cast<double (*)(__VA_ARGS__)>(::fn))},               \
        {#fn "f", reinterpret_cast<void (*)()>(::fn##f)}

const EnvEntry kKernelEnvTable[] = {
    {"ydspCommitOutputEvent", reinterpret_cast<void (*)()>(manifoldYdspCommitOutputEventWasm)},
    {"ydspTransform", reinterpret_cast<void (*)()>(manifoldYdspTransformWasm)},
    {"ydspTraceInt", reinterpret_cast<void (*)()>(manifoldYdspTraceIntWasm)},
    {"ydspTraceFloat", reinterpret_cast<void (*)()>(ydspTraceFloat)},
    {"ydspTraceCommit", reinterpret_cast<void (*)()>(ydspTraceCommit)},
    MANIFOLD_YDSP_MATH_PAIR(sin, double),
    MANIFOLD_YDSP_MATH_PAIR(cos, double),
    MANIFOLD_YDSP_MATH_PAIR(tan, double),
    MANIFOLD_YDSP_MATH_PAIR(asin, double),
    MANIFOLD_YDSP_MATH_PAIR(acos, double),
    MANIFOLD_YDSP_MATH_PAIR(atan, double),
    MANIFOLD_YDSP_MATH_PAIR(sinh, double),
    MANIFOLD_YDSP_MATH_PAIR(cosh, double),
    MANIFOLD_YDSP_MATH_PAIR(tanh, double),
    MANIFOLD_YDSP_MATH_PAIR(asinh, double),
    MANIFOLD_YDSP_MATH_PAIR(acosh, double),
    MANIFOLD_YDSP_MATH_PAIR(atanh, double),
    MANIFOLD_YDSP_MATH_PAIR(exp, double),
    MANIFOLD_YDSP_MATH_PAIR(log, double),
    MANIFOLD_YDSP_MATH_PAIR(log10, double),
    MANIFOLD_YDSP_MATH_PAIR(round, double),
    MANIFOLD_YDSP_MATH_PAIR(pow, double, double),
    MANIFOLD_YDSP_MATH_PAIR(atan2, double, double),
    MANIFOLD_YDSP_MATH_PAIR(fmod, double, double),
    {nullptr, nullptr},
};

#undef MANIFOLD_YDSP_MATH_PAIR

// ---------------------------------------------------------------------------
// Per-instance `manifold/ydsp` node state
// ---------------------------------------------------------------------------

struct RawMidi {
    uint8_t bytes[3];
    uint8_t length;
};

struct ParamSlot {
    float normalized = 0.5f;
    bool edited = false;
    int32_t mappedIndex = -1;
    float minVal = 0.0f;
    float maxVal = 1.0f;
    float defaultVal = 0.0f;
    yup::YdspElementType type = yup::YdspElementType::float32;
};

struct NodeInstance {
    yup::YdspCompiler compiler;
    std::unique_ptr<yup::YdspAudioGraph> graph;
    yup::MidiBuffer midi;
    std::vector<const yup::MidiBuffer*> eventInputs;
    std::array<RawMidi, kMaxMidiEvents> pendingMidi{};
    size_t pendingMidiCount = 0;

    float sampleRate = 48000.0f;
    size_t maxFrames = 512;
    bool fastMath = true;
    uint32_t inputMask = 1;

    std::vector<float> inL;
    std::vector<float> inR;
    std::vector<float> outL;
    std::vector<float> outR;
    std::vector<float> extraZero;
    std::vector<float> extraScratch;

    std::array<ParamSlot, kParamSlots> slots{};
    std::array<float, kMaxMeters> meters{};
    size_t meterCount = 0;

    std::string source;
    std::string lastError;
    std::string statusJson;
    uint64_t generation = 0;
    uint64_t compileAttempts = 0;

    // 4 ms cosine de-click tail carried across live hot-swaps.
    float prevOutL = 0.0f;
    float prevOutR = 0.0f;
    uint32_t fadePos = 0;
    uint32_t fadeLen = 0;

    float mapSlotToGraph(const ParamSlot& s) const noexcept {
        const float span = s.maxVal - s.minVal;
        if (!std::isfinite(span) || std::abs(span) <= 1e-12f) {
            return s.defaultVal;
        }
        return s.minVal + std::clamp(s.normalized, 0.0f, 1.0f) * span;
    }

    float mapGraphToNormalized(float val, float minV, float maxV) const noexcept {
        const float span = maxV - minV;
        if (!std::isfinite(span) || std::abs(span) <= 1e-12f) return 0.5f;
        return std::clamp((val - minV) / span, 0.0f, 1.0f);
    }

    void applyGraphParam(int32_t idx, yup::YdspElementType type, float value) noexcept {
        if (!graph || idx < 0 || !std::isfinite(value)) return;
        switch (type) {
        case yup::YdspElementType::float32:
            graph->setParameterBySlot(idx, value);
            break;
        case yup::YdspElementType::float64:
            graph->setDoubleParameterBySlot(idx, static_cast<double>(value));
            break;
        default:
            if (value >= -0x1p63f && value < 0x1p63f) {
                graph->setIntParameterBySlot(idx, static_cast<int64_t>(value));
            }
            break;
        }
    }

    void rebindParams(const std::unordered_map<std::string, float>& editedValues) {
        for (auto& slot : slots) {
            slot.mappedIndex = -1;
            slot.minVal = 0.0f;
            slot.maxVal = 1.0f;
            slot.defaultVal = 0.5f;
            slot.type = yup::YdspElementType::float32;
        }
        if (!graph) return;
        const int count = std::min<int>(graph->getParameterCount(), static_cast<int>(kParamSlots));
        for (int i = 0; i < count; ++i) {
            const auto& info = graph->getParameterInfo(i);
            auto& slot = slots[static_cast<size_t>(i)];
            slot.mappedIndex = i;
            slot.minVal = static_cast<float>(info.minValue);
            slot.maxVal = static_cast<float>(info.maxValue);
            slot.defaultVal = static_cast<float>(info.defaultValue);
            slot.type = info.type;

            const std::string name = info.name.toStdString();
            const auto it = editedValues.find(name);
            if (it != editedValues.end()) {
                const float clamped = std::clamp(it->second, slot.minVal, slot.maxVal);
                slot.normalized = mapGraphToNormalized(clamped, slot.minVal, slot.maxVal);
                slot.edited = true;
                applyGraphParam(i, slot.type, clamped);
            } else {
                slot.normalized = mapGraphToNormalized(slot.defaultVal, slot.minVal, slot.maxVal);
                slot.edited = false;
                applyGraphParam(i, slot.type, slot.defaultVal);
            }
        }
    }

    void rebuildStatusJson() {
        std::string j = "{\"schemaVersion\":1,\"backend\":\"yup-dsp-jit-wasm\",\"generation\":";
        j += std::to_string(generation);
        j += ",\"compileAttempts\":" + std::to_string(compileAttempts);
        if (graph) {
            j += ",\"audioInputs\":" + std::to_string(graph->getInputStreamCount());
            j += ",\"audioOutputs\":" + std::to_string(graph->getOutputStreamCount());
            j += ",\"eventInputs\":" + std::to_string(graph->getEventInputCount());
            j += ",\"latencySamples\":" + std::to_string(graph->getLatencySamples());
            j += ",\"params\":[";
            const int pc = graph->getParameterCount();
            for (int i = 0; i < pc; ++i) {
                if (i > 0) j += ',';
                const auto& p = graph->getParameterInfo(i);
                j += "{\"id\":" + std::to_string(i);
                j += ",\"name\":\"" + jsonEscape(p.name.toStdString()) + "\"";
                j += ",\"displayName\":\"" + jsonEscape(p.displayName.toStdString()) + "\"";
                j += ",\"unit\":\"" + jsonEscape(p.unit.toStdString()) + "\"";
                j += ",\"min\":" + fmtFloat(p.minValue);
                j += ",\"max\":" + fmtFloat(p.maxValue);
                j += ",\"default\":" + fmtFloat(p.defaultValue);
                j += ",\"step\":" + fmtFloat(p.stepSize);
                j += ",\"bipolar\":" + std::string(p.bipolar ? "true" : "false") + "}";
            }
            j += "],\"meters\":[";
            const int mc = graph->getOutputValueCount();
            for (int i = 0; i < mc; ++i) {
                if (i > 0) j += ',';
                j += "{\"index\":" + std::to_string(i);
                j += ",\"name\":\"" + jsonEscape(graph->getOutputValueName(i).toStdString()) + "\"}";
            }
            j += "]";
        } else {
            j += ",\"audioInputs\":0,\"audioOutputs\":0,\"eventInputs\":0,\"latencySamples\":0,"
                 "\"params\":[],\"meters\":[]";
        }
        if (lastError.empty()) {
            j += ",\"lastError\":null}";
        } else {
            j += ",\"lastError\":\"" + jsonEscape(lastError) + "\"}";
        }
        statusJson = std::move(j);
    }

    bool compileAndSwap(std::string_view nextSource, bool isInitial) {
        if (!isInitial) ++compileAttempts;

        // Snapshot host-edited parameter values by name before swapping.
        std::unordered_map<std::string, float> editedValues;
        if (graph) {
            const int pc =
                std::min<int>(graph->getParameterCount(), static_cast<int>(kParamSlots));
            for (int i = 0; i < pc; ++i) {
                const auto& slot = slots[static_cast<size_t>(i)];
                if (slot.edited && slot.mappedIndex == i) {
                    editedValues.emplace(graph->getParameterInfo(i).name.toStdString(),
                                         mapSlotToGraph(slot));
                }
            }
        }

        yup::YdspCompileOptions opts;
        opts.fastMath = fastMath;
        auto compiled = compiler.compile(
            yup::String::fromUTF8(nextSource.data(), static_cast<int>(nextSource.size())), opts,
            yup::String());
        if (compiled.failed()) {
            std::string diag;
            const auto& messages = compiler.getDiagnostics();
            for (int i = 0; i < messages.getCount(); ++i) {
                const auto& item = messages.getItem(i);
                if (!diag.empty()) diag += '\n';
                diag += std::to_string(item.line) + ":" + std::to_string(item.column) + ": " +
                        item.message.toStdString();
            }
            lastError = diag.empty() ? compiled.getErrorMessage().toStdString() : diag;
            rebuildStatusJson();
            return false;
        }

        auto nextGraph = std::move(compiled).getValue();
        for (int i = 0; i < nextGraph->getInputStreamCount(); ++i) {
            if (nextGraph->getInputStreamType(i) != yup::YdspElementType::float32) {
                lastError = "Manifold requires float32 audio inputs";
                rebuildStatusJson();
                return false;
            }
        }
        for (int i = 0; i < nextGraph->getOutputStreamCount(); ++i) {
            if (nextGraph->getOutputStreamType(i) != yup::YdspElementType::float32) {
                lastError = "Manifold requires float32 audio outputs";
                rebuildStatusJson();
                return false;
            }
        }

        auto prep = nextGraph->prepare(static_cast<double>(sampleRate), static_cast<int>(maxFrames));
        if (prep.failed()) {
            lastError = prep.getErrorMessage().toStdString();
            rebuildStatusJson();
            return false;
        }

        if (graph) {
            nextGraph->transferPersistentStateFrom(*graph);
            fadeLen = std::max<uint32_t>(1, static_cast<uint32_t>(sampleRate * 0.004f));
            fadePos = 0;
        }

        graph = std::move(nextGraph);
        eventInputs.assign(static_cast<size_t>(graph->getEventInputCount()), &midi);
        meterCount = std::min<size_t>(static_cast<size_t>(graph->getOutputValueCount()), kMaxMeters);
        meters.fill(0.0f);
        source.assign(nextSource.data(), nextSource.size());
        lastError.clear();
        if (!isInitial) ++generation;
        rebindParams(editedValues);
        rebuildStatusJson();
        return true;
    }

    void pushMidiRaw(uint8_t status, uint8_t d1, uint8_t d2, uint8_t len) noexcept {
        if (pendingMidiCount >= kMaxMidiEvents) return;
        pendingMidi[pendingMidiCount++] = {{status, d1, d2}, len};
    }
};

struct ModuleState {
    std::string manifestJson;
    std::vector<uint8_t> staging;
    std::vector<float> resourceStaging;
    std::vector<float> exportStaging;
    size_t exportMetaLen = 0;
    size_t exportDataLen = 0;
    std::array<float, 16> transferMeta{};
    std::array<uint32_t, 128 * 6> midiOutWords{};
    std::array<uint32_t, 128> midiOutOffsets{};
    std::vector<std::unique_ptr<NodeInstance>> nodes;

    ModuleState() : manifestJson(buildManifestJson()) {}

    NodeInstance* get(uint32_t handle) noexcept {
        if (handle == 0 || handle > nodes.size()) return nullptr;
        return nodes[handle - 1].get();
    }
};

ModuleState& host() {
    static ModuleState state;
    return state;
}

} // namespace

// ---------------------------------------------------------------------------
// Custom zero-JS-on-audio-thread `yup::YdspWasmRuntime` (`call_indirect`)
// ---------------------------------------------------------------------------

namespace yup {

YdspWasmKernelHandle YdspWasmRuntime::registerKernel(const uint8_t* bytes, size_t numBytes,
                                                     String& errorMessage) {
    if (!bytes || numBytes == 0 || numBytes > static_cast<size_t>(INT32_MAX)) {
        errorMessage = "Wasm kernel module is empty or too large";
        return -1;
    }
    char errBuf[512] = {};
    const int32_t slot = manifold_jit_register_kernel(
        bytes, static_cast<uint32_t>(numBytes), kKernelEnvTable, errBuf, sizeof(errBuf));
    if (slot <= 0) {
        errorMessage = errBuf[0] ? String::fromUTF8(errBuf)
                                 : String("Host failed to instantiate YDSP Wasm kernel");
        return -1;
    }
    return slot;
}

bool YdspWasmRuntime::beginBlock(const std::vector<YdspWasmKernelHandle>& kernelIds) noexcept {
    for (int id : kernelIds) {
        if (id <= 0) return false;
    }
    return true;
}

void YdspWasmRuntime::callKernel(YdspWasmKernelHandle handle, void* ctx) noexcept {
    if (handle <= 0) return;
    using KernelFn = void (*)(void*);
    auto fn = reinterpret_cast<KernelFn>(static_cast<uintptr_t>(handle));
    fn(ctx);
}

bool YdspWasmRuntime::blockFailed() noexcept {
    return false;
}

void YdspWasmRuntime::freeKernel(YdspWasmKernelHandle handle) {
    if (handle > 0) {
        manifold_jit_free_kernel(handle);
    }
}

Result YdspWasmRuntime::prewarmInCurrentRealm(const std::vector<YdspWasmKernelHandle>&,
                                              const std::vector<std::vector<uint8_t>>&) {
    return Result::ok();
}

// Stubbed YAML::parse (only used by on-disk .ydsp-project files; keeps Wasm -fno-exceptions).
Result YAML::parse(const String&, var& parsedResult) {
    parsedResult = var();
    return Result::fail("YAML project manifests are unavailable in Wasm");
}

} // namespace yup

// ---------------------------------------------------------------------------
// Single-threaded POSIX symbols required by yup_core under wasi-sdk-p1
// ---------------------------------------------------------------------------

extern "C" {
char* tzname[2] = {const_cast<char*>("UTC"), const_cast<char*>("UTC")};
int pthread_mutexattr_init(pthread_mutexattr_t*) { return 0; }
int pthread_mutexattr_destroy(pthread_mutexattr_t*) { return 0; }
int pthread_mutexattr_settype(pthread_mutexattr_t*, int) { return 0; }
int pthread_mutex_init(pthread_mutex_t*, const pthread_mutexattr_t*) { return 0; }
int pthread_mutex_destroy(pthread_mutex_t*) { return 0; }
int pthread_mutex_lock(pthread_mutex_t*) { return 0; }
int pthread_mutex_trylock(pthread_mutex_t*) { return 0; }
int pthread_mutex_unlock(pthread_mutex_t*) { return 0; }
int pthread_rwlock_init(pthread_rwlock_t*, const pthread_rwlockattr_t*) { return 0; }
int pthread_rwlock_destroy(pthread_rwlock_t*) { return 0; }
int pthread_rwlock_rdlock(pthread_rwlock_t*) { return 0; }
int pthread_rwlock_tryrdlock(pthread_rwlock_t*) { return 0; }
int pthread_rwlock_wrlock(pthread_rwlock_t*) { return 0; }
int pthread_rwlock_trywrlock(pthread_rwlock_t*) { return 0; }
int pthread_rwlock_unlock(pthread_rwlock_t*) { return 0; }
int pthread_attr_init(pthread_attr_t*) { return 0; }
int pthread_attr_destroy(pthread_attr_t*) { return 0; }
int pthread_attr_setstacksize(pthread_attr_t*, size_t) { return 0; }
int pthread_create(pthread_t*, const pthread_attr_t*, void* (*)(void*), void*) { return -1; }
int pthread_join(pthread_t, void**) { return 0; }
int pthread_detach(pthread_t) { return 0; }
pthread_t pthread_self(void) { return static_cast<pthread_t>(1); }
int pthread_equal(pthread_t a, pthread_t b) { return a == b; }
void* __cxa_allocate_exception(size_t n) { return std::calloc(1, n ? n : 1); }
void __cxa_free_exception(void* p) { std::free(p); }
void __cxa_throw(void*, void*, void (*)(void*)) { __builtin_trap(); }
void* __cxa_begin_catch(void* p) { return p; }
void __cxa_end_catch() {}
void __cxa_rethrow() { __builtin_trap(); }
} // extern "C"

// ---------------------------------------------------------------------------
// Standard `manifold-node-v1` C ABI exports
// ---------------------------------------------------------------------------

#define MF_EXPORT(name) __attribute__((export_name(#name)))

extern "C" {

MF_EXPORT(manifold_node_abi_version)
uint32_t manifold_node_abi_version() {
    return kAbiVersion;
}

MF_EXPORT(manifold_node_buffer)
uint8_t* manifold_node_buffer(size_t len) {
    if (len > kMaxStagingBytes) return nullptr;
    auto& buf = host().staging;
    if (len == 0) {
        if (buf.empty()) buf.resize(1, 0);
        return buf.data();
    }
    if (buf.size() < len) buf.resize(len, 0);
    return buf.data();
}

MF_EXPORT(manifold_node_manifest_len)
size_t manifold_node_manifest_len() {
    return host().manifestJson.size();
}

MF_EXPORT(manifold_node_manifest_copy)
size_t manifold_node_manifest_copy(uint8_t* ptr, size_t cap) {
    const auto& json = host().manifestJson;
    if (!ptr || cap < json.size()) return 0;
    std::memcpy(ptr, json.data(), json.size());
    return json.size();
}

MF_EXPORT(manifold_node_create)
uint32_t manifold_node_create(const uint8_t* type_ptr, size_t type_len, const uint8_t*, size_t,
                              float sample_rate, size_t max_frames) {
    if (!type_ptr || type_len == 0 || !std::isfinite(sample_rate) || sample_rate <= 0.0f ||
        max_frames == 0) {
        return 0;
    }
    const std::string_view typeId(reinterpret_cast<const char*>(type_ptr), type_len);
    if (typeId != "manifold/ydsp") return 0;

    auto inst = std::make_unique<NodeInstance>();
    inst->sampleRate = sample_rate;
    inst->maxFrames = std::clamp<size_t>(max_frames, 1, 4096);
    inst->inL.assign(inst->maxFrames, 0.0f);
    inst->inR.assign(inst->maxFrames, 0.0f);
    inst->outL.assign(inst->maxFrames, 0.0f);
    inst->outR.assign(inst->maxFrames, 0.0f);
    inst->extraZero.assign(inst->maxFrames, 0.0f);
    inst->extraScratch.assign(inst->maxFrames, 0.0f);
    inst->midi.ensureSize(kMaxMidiEvents * 9);

    if (!inst->compileAndSwap(kDefaultPassthroughYdsp, true)) {
        return 0;
    }

    auto& nodes = host().nodes;
    for (size_t i = 0; i < nodes.size(); ++i) {
        if (!nodes[i]) {
            nodes[i] = std::move(inst);
            return static_cast<uint32_t>(i + 1);
        }
    }
    nodes.push_back(std::move(inst));
    return static_cast<uint32_t>(nodes.size());
}

MF_EXPORT(manifold_node_destroy)
void manifold_node_destroy(uint32_t handle) {
    auto& nodes = host().nodes;
    if (handle == 0 || handle > nodes.size()) return;
    nodes[handle - 1].reset();
}

MF_EXPORT(manifold_node_input_ptr)
float* manifold_node_input_ptr(uint32_t handle, size_t port, size_t channel) {
    auto* n = host().get(handle);
    if (!n || port != 0 || channel > 1) return nullptr;
    return channel == 0 ? n->inL.data() : n->inR.data();
}

MF_EXPORT(manifold_node_output_ptr)
const float* manifold_node_output_ptr(uint32_t handle, size_t port, size_t channel) {
    auto* n = host().get(handle);
    if (!n || port != 0 || channel > 1) return nullptr;
    return channel == 0 ? n->outL.data() : n->outR.data();
}

MF_EXPORT(manifold_node_set_input_mask)
uint32_t manifold_node_set_input_mask(uint32_t handle, uint32_t mask) {
    auto* n = host().get(handle);
    if (!n) return 0;
    n->inputMask = mask;
    return 1;
}

MF_EXPORT(manifold_node_process)
uint32_t manifold_node_process(uint32_t handle, size_t frames) {
    auto* n = host().get(handle);
    if (!n || frames == 0 || frames > n->maxFrames) return 0;

    if (!n->graph) {
        std::fill_n(n->outL.data(), frames, 0.0f);
        std::fill_n(n->outR.data(), frames, 0.0f);
        return 1;
    }

    auto& g = *n->graph;
    n->midi.clear();
    for (size_t i = 0; i < n->pendingMidiCount; ++i) {
        const auto& ev = n->pendingMidi[i];
        n->midi.addEvent(ev.bytes, static_cast<int>(ev.length), 0);
    }
    n->pendingMidiCount = 0;

    constexpr size_t kMaxCh = 32;
    yup::YdspInputBuffer inBufs[kMaxCh];
    yup::YdspOutputBuffer outBufs[kMaxCh];
    const size_t ni = std::min<size_t>(static_cast<size_t>(g.getInputStreamCount()), kMaxCh);
    const size_t no = std::min<size_t>(static_cast<size_t>(g.getOutputStreamCount()), kMaxCh);

    for (size_t c = 0; c < ni; ++c) {
        const float* ptr = (c == 0) ? n->inL.data() : (c == 1) ? n->inR.data() : n->extraZero.data();
        inBufs[c] = yup::Span<const float>(ptr, frames);
    }
    for (size_t c = 0; c < no; ++c) {
        float* ptr = (c == 0) ? n->outL.data() : (c == 1) ? n->outR.data() : n->extraScratch.data();
        outBufs[c] = yup::Span<float>(ptr, frames);
    }
    if (no == 0) {
        std::fill_n(n->outL.data(), frames, 0.0f);
        std::fill_n(n->outR.data(), frames, 0.0f);
    }

    yup::YdspProcessRequest req;
    req.inputs = yup::Span<const yup::YdspInputBuffer>(inBufs, ni);
    req.outputs = yup::Span<yup::YdspOutputBuffer>(outBufs, no);
    if (!n->eventInputs.empty()) {
        req.eventInputs =
            yup::Span<const yup::MidiBuffer*>(n->eventInputs.data(), n->eventInputs.size());
    }
    req.numSamples = static_cast<int>(frames);
    g.process(req);

    // Mirror mono output onto right channel to match Rust YdspLiveNode.
    if (no == 1) {
        std::memcpy(n->outR.data(), n->outL.data(), frames * sizeof(float));
    }

    // Sanitize NaN/Inf + apply 4 ms cosine de-click ramp if a hot-swap just occurred.
    for (size_t i = 0; i < frames; ++i) {
        float l = std::isfinite(n->outL[i]) ? n->outL[i] : 0.0f;
        float r = std::isfinite(n->outR[i]) ? n->outR[i] : 0.0f;
        if (n->fadePos < n->fadeLen) {
            const float t = static_cast<float>(n->fadePos) / static_cast<float>(n->fadeLen);
            const float alpha = 0.5f - 0.5f * std::cos(3.14159265358979323846f * t);
            l = n->prevOutL * (1.0f - alpha) + l * alpha;
            r = n->prevOutR * (1.0f - alpha) + r * alpha;
            ++n->fadePos;
        }
        n->outL[i] = l;
        n->outR[i] = r;
    }
    n->prevOutL = n->outL[frames - 1];
    n->prevOutR = n->outR[frames - 1];

    // Cache live meter outputs (direct Wasm memory reads, zero allocs).
    for (size_t m = 0; m < n->meterCount; ++m) {
        float v = g.getOutputValueBySlot(static_cast<int>(m));
        if (v == 0.0f) v = static_cast<float>(g.getDoubleOutputValueBySlot(static_cast<int>(m)));
        if (v == 0.0f) v = static_cast<float>(g.getIntOutputValueBySlot(static_cast<int>(m)));
        n->meters[m] = std::isfinite(v) ? v : 0.0f;
    }

    return 1;
}

MF_EXPORT(manifold_node_set_parameter)
uint32_t manifold_node_set_parameter(uint32_t handle, uint32_t id, float value) {
    auto* n = host().get(handle);
    if (!n || id >= kParamSlots || !std::isfinite(value)) return 0;
    auto& slot = n->slots[id];
    slot.normalized = std::clamp(value, 0.0f, 1.0f);
    slot.edited = true;
    if (slot.mappedIndex >= 0) {
        n->applyGraphParam(slot.mappedIndex, slot.type, n->mapSlotToGraph(slot));
    }
    return 1;
}

MF_EXPORT(manifold_node_set_parameter_stereo)
uint32_t manifold_node_set_parameter_stereo(uint32_t handle, uint32_t id, float left, float) {
    return manifold_node_set_parameter(handle, id, left);
}

MF_EXPORT(manifold_node_parameter_target)
float manifold_node_parameter_target(uint32_t handle, uint32_t id) {
    auto* n = host().get(handle);
    if (!n || id >= kParamSlots) return std::numeric_limits<float>::quiet_NaN();
    return n->slots[id].normalized;
}

MF_EXPORT(manifold_node_send_event)
uint32_t manifold_node_send_event(uint32_t handle, uint32_t kind, uint32_t a, uint32_t b,
                                  uint32_t c, float value) {
    auto* n = host().get(handle);
    if (!n) return 0;
    const uint8_t ch = static_cast<uint8_t>(a & 0x0f);
    switch (kind) {
    case 0: // NoteOn
        n->pushMidiRaw(static_cast<uint8_t>(0x90 | ch), static_cast<uint8_t>(b & 0x7f),
                       static_cast<uint8_t>(c & 0x7f), 3);
        return 1;
    case 1: // NoteOff
        n->pushMidiRaw(static_cast<uint8_t>(0x80 | ch), static_cast<uint8_t>(b & 0x7f), 0, 3);
        return 1;
    case 9: { // NoteOnId
        const uint8_t vel = static_cast<uint8_t>(
            std::clamp(std::lround(std::clamp(value, 0.0f, 1.0f) * 127.0f), 1L, 127L));
        n->pushMidiRaw(static_cast<uint8_t>(0x90 | ch), static_cast<uint8_t>(b & 0x7f), vel, 3);
        return 1;
    }
    case 10: // NoteOffId
        n->pushMidiRaw(static_cast<uint8_t>(0x80 | ch), static_cast<uint8_t>(b & 0x7f), 0, 3);
        return 1;
    case 2: // AllNotesOff
        for (uint8_t chan = 0; chan < 16; ++chan) {
            n->pushMidiRaw(static_cast<uint8_t>(0xB0 | chan), 123, 0, 3);
        }
        return 1;
    case 11: // Panic
        for (uint8_t chan = 0; chan < 16; ++chan) {
            n->pushMidiRaw(static_cast<uint8_t>(0xB0 | chan), 120, 0, 3);
            n->pushMidiRaw(static_cast<uint8_t>(0xB0 | chan), 123, 0, 3);
        }
        return 1;
    case 3: { // PitchBend (14-bit)
        const uint32_t bend = std::min<uint32_t>(b, 16383);
        n->pushMidiRaw(static_cast<uint8_t>(0xE0 | ch), static_cast<uint8_t>(bend & 0x7f),
                       static_cast<uint8_t>((bend >> 7) & 0x7f), 3);
        return 1;
    }
    case 4: // ControlChange
        n->pushMidiRaw(static_cast<uint8_t>(0xB0 | ch), static_cast<uint8_t>(b & 0x7f),
                       static_cast<uint8_t>(c & 0x7f), 3);
        return 1;
    case 6: // ChannelPressure
        n->pushMidiRaw(static_cast<uint8_t>(0xD0 | ch), static_cast<uint8_t>(b & 0x7f), 0, 2);
        return 1;
    case 7: // PolyPressure
        n->pushMidiRaw(static_cast<uint8_t>(0xA0 | ch), static_cast<uint8_t>(b & 0x7f),
                       static_cast<uint8_t>(c & 0x7f), 3);
        return 1;
    default:
        return 0;
    }
}

MF_EXPORT(manifold_node_reset)
void manifold_node_reset(uint32_t handle) {
    auto* n = host().get(handle);
    if (!n) return;
    n->pendingMidiCount = 0;
    n->meters.fill(0.0f);
    n->prevOutL = 0.0f;
    n->prevOutR = 0.0f;
    n->fadePos = n->fadeLen;
    if (n->graph) n->graph->reset();
}

MF_EXPORT(manifold_node_meter)
float manifold_node_meter(uint32_t handle, size_t band) {
    auto* n = host().get(handle);
    if (!n || band >= n->meterCount) return 0.0f;
    return n->meters[band];
}

MF_EXPORT(manifold_node_latency)
uint32_t manifold_node_latency(uint32_t handle) {
    auto* n = host().get(handle);
    if (!n || !n->graph) return 0;
    return static_cast<uint32_t>(std::max(0, n->graph->getLatencySamples()));
}

MF_EXPORT(manifold_node_tail)
uint32_t manifold_node_tail(uint32_t) {
    return UINT32_MAX;
}

MF_EXPORT(manifold_node_drain_midi)
size_t manifold_node_drain_midi(uint32_t, size_t) {
    return 0;
}

MF_EXPORT(manifold_node_midi_out_offsets_ptr)
const uint32_t* manifold_node_midi_out_offsets_ptr() {
    return host().midiOutOffsets.data();
}

MF_EXPORT(manifold_node_midi_out_ptr)
const uint32_t* manifold_node_midi_out_ptr() {
    return host().midiOutWords.data();
}

MF_EXPORT(manifold_node_set_quality_tier)
void manifold_node_set_quality_tier(uint32_t) {}

MF_EXPORT(manifold_node_set_transport)
void manifold_node_set_transport(uint32_t, double, double, double, uint32_t, uint32_t, uint32_t) {}

MF_EXPORT(manifold_node_resource_buffer)
float* manifold_node_resource_buffer(size_t len) {
    if (len > kMaxResourceFloats) return nullptr;
    auto& buf = host().resourceStaging;
    if (len == 0) {
        if (buf.empty()) buf.resize(1, 0.0f);
        return buf.data();
    }
    if (buf.size() < len) buf.resize(len, 0.0f);
    return buf.data();
}

MF_EXPORT(manifold_node_receive_resource)
uint32_t manifold_node_receive_resource(uint32_t handle, uint32_t slot, uint32_t kind,
                                        size_t meta_len, size_t data_len) {
    auto* n = host().get(handle);
    if (!n || slot != 0 || kind != kResourceYdspSource) return 0;
    if (data_len == 0 || data_len > kMaxSourceBytes) return 0;
    const auto& buf = host().resourceStaging;
    if (meta_len + data_len > buf.size()) return 0;

    std::string source;
    source.resize(data_len);
    for (size_t i = 0; i < data_len; ++i) {
        const float v = buf[meta_len + i];
        if (!std::isfinite(v) || v < 0.0f || v > 255.0f) return 0;
        source[i] = static_cast<char>(static_cast<uint8_t>(v));
    }
    // Always accept the resource upload (even on YDSP syntax error) so the host
    // can immediately read structured diagnostics back via RESOURCE_YDSP_STATUS.
    n->compileAndSwap(source, false);
    return 1;
}

MF_EXPORT(manifold_node_apply_command)
uint32_t manifold_node_apply_command(uint32_t handle, uint32_t opcode, size_t args_len) {
    auto* n = host().get(handle);
    if (!n) return 0;
    const auto& buf = host().resourceStaging;
    switch (opcode) {
    case kCmdReset:
        manifold_node_reset(handle);
        return 1;
    case kCmdSetFastMath:
        if (args_len < 1 || buf.empty()) return 0;
        n->fastMath = buf[0] >= 0.5f;
        if (!n->source.empty()) {
            n->compileAndSwap(n->source, false);
        }
        return 1;
    default:
        return 0;
    }
}

MF_EXPORT(manifold_node_export_resource)
uint32_t manifold_node_export_resource(uint32_t handle, uint32_t slot, uint32_t kind,
                                       uint32_t offset, size_t max_meta, size_t max_data) {
    auto* n = host().get(handle);
    auto& h = host();
    h.exportMetaLen = 0;
    h.exportDataLen = 0;
    if (!n || slot != 0 || kind != kResourceYdspStatus) return 0;

    const auto& json = n->statusJson;
    const size_t total = json.size();
    const size_t start = std::min<size_t>(offset, total);
    const size_t avail = total - start;
    const size_t count = std::min<size_t>(avail, max_data);
    const size_t metaCount = std::min<size_t>(2, max_meta);

    if (h.exportStaging.size() < metaCount + count) {
        h.exportStaging.resize(metaCount + count, 0.0f);
    }
    if (metaCount > 0) h.exportStaging[0] = static_cast<float>(total);
    if (metaCount > 1) h.exportStaging[1] = static_cast<float>(n->generation);
    for (size_t i = 0; i < count; ++i) {
        h.exportStaging[metaCount + i] = static_cast<float>(static_cast<uint8_t>(json[start + i]));
    }
    h.exportMetaLen = metaCount;
    h.exportDataLen = count;
    return 1;
}

MF_EXPORT(manifold_node_export_meta_len)
size_t manifold_node_export_meta_len() {
    return host().exportMetaLen;
}

MF_EXPORT(manifold_node_export_data_len)
size_t manifold_node_export_data_len() {
    return host().exportDataLen;
}

MF_EXPORT(manifold_node_export_ptr)
const float* manifold_node_export_ptr() {
    return host().exportStaging.data();
}

MF_EXPORT(manifold_node_transfer_meta_ptr)
float* manifold_node_transfer_meta_ptr() {
    return host().transferMeta.data();
}

MF_EXPORT(manifold_node_transfer_state)
uint32_t manifold_node_transfer_state(uint32_t next_handle, uint32_t prev_handle, size_t) {
    auto* next = host().get(next_handle);
    auto* prev = host().get(prev_handle);
    if (!next || !prev || !prev->graph) return 0;
    if (!prev->source.empty() && prev->source != next->source) {
        next->compileAndSwap(prev->source, false);
    }
    if (next->graph) {
        next->graph->transferPersistentStateFrom(*prev->graph);
        next->slots = prev->slots;
        for (size_t i = 0; i < kParamSlots; ++i) {
            if (next->slots[i].mappedIndex >= 0) {
                next->applyGraphParam(next->slots[i].mappedIndex, next->slots[i].type,
                                      next->mapSlotToGraph(next->slots[i]));
            }
        }
        return 1;
    }
    return 0;
}

} // extern "C"
