#include "ydsp_c_api.h"
#include <yup_dsp_jit/yup_dsp_jit.h>
#include <climits>
#include <string_view>
#include <utility>

constexpr size_t maxChannels = 32;
constexpr size_t maxEvents = 256;

struct ManifoldYdspCompiler {
    yup::YdspCompiler compiler;
};

struct RawMidi {
    uint32_t offset;
    uint8_t bytes[3];
    uint8_t length;
};

struct ManifoldYdspGraph {
    std::unique_ptr<yup::YdspAudioGraph> graph;
    yup::MidiBuffer midi;
    std::vector<const yup::MidiBuffer*> eventInputs;
    std::array<RawMidi, maxEvents> pending;
    size_t count = 0;
    size_t block = 0;
};

static void copyText(char* out, size_t cap, std::string_view text) noexcept {
    if (out && cap) {
        const auto n = std::min(cap - 1, text.size());
        if (n)
            std::memcpy(out, text.data(), n);
        out[n] = 0;
    }
}

extern "C" {
ManifoldYdspCompiler* manifold_ydsp_compiler_create() try {
    return new ManifoldYdspCompiler;
} catch (...) {
    return nullptr;
}

void manifold_ydsp_compiler_destroy(ManifoldYdspCompiler* compiler) try {
    delete compiler;
} catch (...) {
}

void manifold_ydsp_graph_destroy(ManifoldYdspGraph* graph) try { delete graph; } catch (...) {
}

int32_t manifold_ydsp_compile(ManifoldYdspCompiler* c, const char* source, size_t sourceLen,
                              const char* base, size_t baseLen, int32_t fastMath, double rate,
                              size_t block, ManifoldYdspGraph** result, char* error, size_t cap,
                              char* diag, size_t diagCap) try {
    if (result)
        *result = nullptr;
    copyText(diag, diagCap, "");
    copyText(error, cap, "");
    auto fail = [&](const char* message) {
        copyText(error, cap, message);
        return 1;
    };
    if (!c || !result || !source || sourceLen > INT_MAX || (!base && baseLen) ||
        baseLen > INT_MAX || !std::isfinite(rate) || rate <= 0 || !block || block > INT_MAX)
        return fail("Invalid YDSP source, import path, rate or block size");

    yup::YdspCompileOptions options;
    options.fastMath = fastMath != 0;
    auto compiled =
        c->compiler.compile(yup::String::fromUTF8(source, int(sourceLen)), options,
                            baseLen ? yup::String::fromUTF8(base, int(baseLen)) : yup::String());
    if (compiled.failed()) {
        const auto& messages = c->compiler.getDiagnostics();
        std::string lines;
        for (int i = 0; i < messages.getCount(); ++i) {
            const auto& item = messages.getItem(i);
            auto message = item.message.toStdString();
            std::replace(message.begin(), message.end(), '\n', ' ');
            lines += std::to_string(item.line) + ":" + std::to_string(item.column) + ":" + message +
                     "\n";
        }
        copyText(diag, diagCap, lines);
        return fail(compiled.getErrorMessage().toRawUTF8());
    }

    auto handle = std::make_unique<ManifoldYdspGraph>();
    handle->graph = std::move(compiled).getValue();
    auto& g = *handle->graph;
    if (g.getInputStreamCount() > int(maxChannels) || g.getOutputStreamCount() > int(maxChannels))
        return fail("YDSP supports up to 32 audio streams per direction");
    for (int i = 0; i < g.getInputStreamCount(); ++i)
        if (g.getInputStreamType(i) != yup::YdspElementType::float32)
            return fail("Manifold requires float32 audio inputs");
    for (int i = 0; i < g.getOutputStreamCount(); ++i)
        if (g.getOutputStreamType(i) != yup::YdspElementType::float32)
            return fail("Manifold requires float32 audio outputs");

    auto prepared = g.prepare(rate, int(block));
    if (prepared.failed())
        return fail(prepared.getErrorMessage().toRawUTF8());
    handle->block = block;
    // MidiBuffer stores a 32-bit timestamp, 16-bit length and up to three data bytes.
    handle->midi.ensureSize(maxEvents * 9);
    // The Manifold port supplies one undirected stream. Fan it out to each event input.
    handle->eventInputs.assign(size_t(g.getEventInputCount()), &handle->midi);
    *result = handle.release();
    return 0;
} catch (...) {
    copyText(error, cap, "Exception compiling or preparing YDSP");
    return 1;
}

int32_t manifold_ydsp_graph_counts(const ManifoldYdspGraph* h, size_t* in, size_t* out,
                                   size_t* events, size_t* sends, size_t* params, size_t* meters,
                                   size_t* latency) try {
    if (!h || !in || !out || !events || !sends || !params || !meters || !latency)
        return 1;
    auto& g = *h->graph;
    *in = g.getInputStreamCount();
    *out = g.getOutputStreamCount();
    *events = g.getEventInputCount();
    *sends = g.hasEventOutput();
    *params = g.getParameterCount();
    *meters = g.getOutputValueCount();
    *latency = g.getLatencySamples();
    return 0;
} catch (...) {
    return 1;
}

int32_t manifold_ydsp_graph_param_info(const ManifoldYdspGraph* h, size_t i,
                                       ManifoldYdspParam* out) try {
    if (!h || !out || i >= size_t(h->graph->getParameterCount()))
        return 1;
    const auto& p = h->graph->getParameterInfo(int(i));
    *out = {p.name.toRawUTF8(), p.displayName.toRawUTF8(),
            p.unit.toRawUTF8(), float(p.minValue),
            float(p.maxValue),  float(p.defaultValue),
            float(p.stepSize),  size_t(p.discreteValues.size()),
            p.bipolar};
    return 0;
} catch (...) {
    return 1;
}

const char* manifold_ydsp_graph_label(const ManifoldYdspGraph* h, size_t i, size_t j) try {
    if (!h || i >= size_t(h->graph->getParameterCount()))
        return nullptr;
    const auto& labels = h->graph->getParameterInfo(int(i)).discreteValues;
    return j < size_t(labels.size()) ? labels[int(j)].toRawUTF8() : nullptr;
} catch (...) {
    return nullptr;
}

int32_t manifold_ydsp_graph_meter_name(const ManifoldYdspGraph* h, size_t i, char* out,
                                       size_t cap) try {
    if (!h || i >= size_t(h->graph->getOutputValueCount()))
        return 1;
    auto name = h->graph->getOutputValueName(int(i)).toStdString();
    if (name.size() >= cap)
        return 2;
    copyText(out, cap, name);
    return 0;
} catch (...) {
    return 1;
}

void manifold_ydsp_graph_set_param(ManifoldYdspGraph* h, size_t i, float value) try {
    if (!h || i >= size_t(h->graph->getParameterCount()) || !std::isfinite(value))
        return;
    auto& g = *h->graph;
    switch (g.getParameterInfo(int(i)).type) {
    case yup::YdspElementType::float32:
        g.setParameterBySlot(int(i), value);
        break;
    case yup::YdspElementType::float64:
        g.setDoubleParameterBySlot(int(i), value);
        break;
    default:
        if (value >= -0x1p63f && value < 0x1p63f)
            g.setIntParameterBySlot(int(i), int64_t(value));
    }
} catch (...) {
}

int32_t manifold_ydsp_graph_get_param(const ManifoldYdspGraph* h, size_t i, float* out) try {
    if (!h || !out || i >= size_t(h->graph->getParameterCount()))
        return 1;
    auto& g = *h->graph;
    switch (g.getParameterInfo(int(i)).type) {
    case yup::YdspElementType::float32:
        *out = g.getParameterBySlot(int(i));
        break;
    case yup::YdspElementType::float64:
        *out = float(g.getDoubleParameterBySlot(int(i)));
        break;
    default:
        *out = float(g.getIntParameterBySlot(int(i)));
    }
    return 0;
} catch (...) {
    return 1;
}

int32_t manifold_ydsp_graph_get_meter(const ManifoldYdspGraph* h, size_t i, float* out) try {
    if (!h || !out || i >= size_t(h->graph->getOutputValueCount()))
        return 1;
    auto& g = *h->graph;
    // YUP exposes no meter type query. Reads of a mismatched type return zero.
    *out = g.getOutputValueBySlot(int(i));
    if (*out == 0)
        *out = float(g.getDoubleOutputValueBySlot(int(i)));
    if (*out == 0)
        *out = float(g.getIntOutputValueBySlot(int(i)));
    return 0;
} catch (...) {
    return 1;
}

void manifold_ydsp_graph_push_midi_raw(ManifoldYdspGraph* h, uint32_t offset, uint8_t status,
                                       uint8_t a, uint8_t b, uint8_t length) try {
    if (!h || h->count == maxEvents || offset >= h->block || status < 0x80 || status >= 0xf0)
        return;
    if (length != ((status & 0xe0) == 0xc0 ? 2 : 3) || a >= 128 || b >= 128)
        return;
    h->pending[h->count++] = {offset, {status, a, b}, length};
} catch (...) {
}

int32_t manifold_ydsp_graph_transfer_persistent_state(ManifoldYdspGraph* dst,
                                                      const ManifoldYdspGraph* src) try {
    return dst && src && dst->graph->transferPersistentStateFrom(*src->graph);
} catch (...) {
    return 0;
}

void manifold_ydsp_graph_reset(ManifoldYdspGraph* h) try {
    if (h) {
        h->count = 0;
        h->graph->reset();
    }
} catch (...) {
}

int32_t manifold_ydsp_graph_process(ManifoldYdspGraph* h, const float* const* in, size_t ni,
                                    float* const* out, size_t no, size_t frames) try {
    if (!h)
        return 1;
    const size_t count = std::exchange(h->count, 0);
    if (ni > maxChannels || no > maxChannels || frames > h->block || (ni && !in) || (no && !out))
        return 1;
    yup::YdspInputBuffer inputs[maxChannels];
    yup::YdspOutputBuffer outputs[maxChannels];
    for (size_t i = 0; i < ni; ++i)
        inputs[i] = yup::Span<const float>(in[i], frames);
    for (size_t i = 0; i < no; ++i)
        outputs[i] = yup::Span<float>(out[i], frames);

    yup::YdspProcessRequest request{};
    request.inputs = {inputs, ni};
    request.outputs = {outputs, no};
    request.numSamples = int(frames);
    if (count && h->graph->getEventInputCount()) {
        h->midi.clear();
        for (size_t i = 0; i < count; ++i) {
            const auto& event = h->pending[i];
            if (event.offset < frames)
                h->midi.addEvent(event.bytes, event.length, int(event.offset));
        }
        request.eventInputs = {h->eventInputs.data(), h->eventInputs.size()};
    }
    return h->graph->process(request) == yup::YdspProcessResult::ok ? 0 : 1;
} catch (...) {
    return 1;
}
}
