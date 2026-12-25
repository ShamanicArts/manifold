#ifndef MANIFOLD_AUV3_H
#define MANIFOLD_AUV3_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct ManifoldAuv3 ManifoldAuv3;
typedef struct ManifoldAuv3View ManifoldAuv3View;

typedef struct ManifoldAuv3ParamInfo {
    uint64_t address;
    float min_value;
    float max_value;
    float default_value;
    bool discrete;
    char name[128];
    char module[128];
    char unit[32];
} ManifoldAuv3ParamInfo;

typedef struct ManifoldAuv3Transport {
    bool valid;
    bool playing;
    double tempo_bpm;
    double ppq_position;
    double bar_start_ppq;
    uint16_t time_sig_num;
    uint16_t time_sig_den;
} ManifoldAuv3Transport;

typedef struct ManifoldAuv3MidiEvent {
    uint32_t sample_offset;
    uint8_t status;
    uint8_t data1;
    uint8_t data2;
    uint8_t port_index;
} ManifoldAuv3MidiEvent;

typedef struct ManifoldAuv3ParamEvent {
    uint32_t sample_offset;
    uint64_t address;
    float value;
} ManifoldAuv3ParamEvent;

/* Product metadata */
const char *manifold_auv3_product_name(void);
const char *manifold_auv3_product_vendor(void);
const char *manifold_auv3_product_id(void);
bool manifold_auv3_product_is_instrument(void);

/* Lifecycle */
ManifoldAuv3 *manifold_auv3_new(void);
void manifold_auv3_free(ManifoldAuv3 *inst);

bool manifold_auv3_allocate(ManifoldAuv3 *inst, double sample_rate, uint32_t max_frames);
void manifold_auv3_deallocate(ManifoldAuv3 *inst);
void manifold_auv3_reset(ManifoldAuv3 *inst);

/* Real-time render (lock-free, allocation-free) */
bool manifold_auv3_render(
    ManifoldAuv3 *inst,
    const float *in_left,
    const float *in_right,
    float *out_left,
    float *out_right,
    uint32_t frames,
    const ManifoldAuv3Transport *transport,
    const ManifoldAuv3MidiEvent *midi_events,
    size_t midi_event_count,
    const ManifoldAuv3ParamEvent *param_events,
    size_t param_event_count,
    ManifoldAuv3MidiEvent *out_midi_events,
    size_t out_midi_capacity,
    size_t *out_midi_written
);

/* Same buffer contract as v1. ramp_frames is NULL or a parallel array of
   param_event_count durations. Zero means a point. A positive N reaches
   the target N samples after the event even across callback boundaries. */
bool manifold_auv3_render_v2(
    ManifoldAuv3 *inst,
    const float *in_left,
    const float *in_right,
    float *out_left,
    float *out_right,
    uint32_t frames,
    const ManifoldAuv3Transport *transport,
    const ManifoldAuv3MidiEvent *midi_events,
    size_t midi_event_count,
    const ManifoldAuv3ParamEvent *param_events,
    size_t param_event_count,
    const uint32_t *ramp_frames,
    ManifoldAuv3MidiEvent *out_midi_events,
    size_t out_midi_capacity,
    size_t *out_midi_written
);

/* Parameters */
uint32_t manifold_auv3_param_count(const ManifoldAuv3 *inst);
bool manifold_auv3_param_info(const ManifoldAuv3 *inst, uint32_t index, ManifoldAuv3ParamInfo *out_info);
float manifold_auv3_param_get(const ManifoldAuv3 *inst, uint64_t address);
bool manifold_auv3_param_set(ManifoldAuv3 *inst, uint64_t address, float value);
size_t manifold_auv3_param_format(
    const ManifoldAuv3 *inst,
    uint64_t address,
    float value,
    char *out_buf,
    size_t out_cap
);

/* Factory presets */
uint32_t manifold_auv3_preset_count(const ManifoldAuv3 *inst);
size_t manifold_auv3_preset_name(const ManifoldAuv3 *inst, uint32_t index, char *out_buf, size_t out_cap);
bool manifold_auv3_preset_select(ManifoldAuv3 *inst, uint32_t index);

/* State serialization */
uint8_t *manifold_auv3_state_save(const ManifoldAuv3 *inst, size_t *out_len);
bool manifold_auv3_state_restore(ManifoldAuv3 *inst, const uint8_t *data, size_t len);
void manifold_auv3_bytes_free(uint8_t *ptr, size_t len);

/* Latency & tail */
double manifold_auv3_latency_seconds(const ManifoldAuv3 *inst);
double manifold_auv3_tail_seconds(const ManifoldAuv3 *inst);
bool manifold_auv3_has_audio_input(const ManifoldAuv3 *inst);
bool manifold_auv3_has_midi_output(const ManifoldAuv3 *inst);

/* Zero-WebView Native egui GUI bridge (runs on UI thread) */
ManifoldAuv3View *manifold_auv3_view_new(ManifoldAuv3 *inst, uint32_t width, uint32_t height, float scale);
void manifold_auv3_view_free(ManifoldAuv3View *view);
void manifold_auv3_view_sync_state(ManifoldAuv3View *view, const ManifoldAuv3 *inst);
void manifold_auv3_view_resize(ManifoldAuv3View *view, uint32_t width, uint32_t height, float scale);
void manifold_auv3_view_pointer_move(ManifoldAuv3View *view, float x, float y);
void manifold_auv3_view_pointer_gone(ManifoldAuv3View *view);
void manifold_auv3_view_pointer_button(
    ManifoldAuv3View *view,
    float x,
    float y,
    int32_t button,
    bool pressed,
    uint32_t modifiers
);
void manifold_auv3_view_scroll(ManifoldAuv3View *view, float dx, float dy, uint32_t modifiers);
bool manifold_auv3_view_preferred_size(const ManifoldAuv3View *view, uint32_t *out_w, uint32_t *out_h);
bool manifold_auv3_view_render(
    ManifoldAuv3View *view,
    double time_secs,
    bool force,
    uint8_t *out_rgba,
    size_t out_len
);

/* Outbound gesture from native UI to AUParameterTree */
typedef struct ManifoldAuv3GuiGesture {
    uint8_t kind; /* 1 = begin, 2 = value, 3 = end */
    uint64_t address;
    float value;
} ManifoldAuv3GuiGesture;

bool manifold_auv3_view_pop_gesture(
    ManifoldAuv3View *view,
    const ManifoldAuv3 *inst,
    ManifoldAuv3GuiGesture *out_gesture
);

/* Shared macOS NSView presenter (reuses manifold-plugin-host's EditorSession:
 * native MacosEditor with AccessKit VoiceOver + keyboard, OR WKWebView for webView faces). */
typedef struct ManifoldAuv3MacosHost ManifoldAuv3MacosHost;
typedef void (*ManifoldAuv3GestureCallback)(void *ctx, const ManifoldAuv3GuiGesture *gesture);

ManifoldAuv3MacosHost *manifold_auv3_macos_view_attach(
    ManifoldAuv3 *inst,
    void *parent_nsview,
    uint32_t *out_w,
    uint32_t *out_h,
    ManifoldAuv3GestureCallback on_gesture,
    void *on_gesture_ctx
);
void manifold_auv3_macos_view_resize(ManifoldAuv3MacosHost *host, uint32_t width, uint32_t height);
void manifold_auv3_macos_view_detach(ManifoldAuv3MacosHost *host);

#ifdef __cplusplus
}
#endif

#endif /* MANIFOLD_AUV3_H */
