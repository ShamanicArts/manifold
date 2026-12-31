#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct ManifoldYdspCompiler ManifoldYdspCompiler;
typedef struct ManifoldYdspGraph ManifoldYdspGraph;

// Metadata pointers are borrowed UTF-8. Copy before modifying or releasing the graph.
typedef struct ManifoldYdspParam {
    const char *name, *display_name, *unit;
    float minimum, maximum, initial, step;
    size_t labels;
    int32_t bipolar;
} ManifoldYdspParam;

// Status is zero on success. Diagnostics use line:column:message records.
ManifoldYdspCompiler* manifold_ydsp_compiler_create(void);
void manifold_ydsp_compiler_destroy(ManifoldYdspCompiler*);
int32_t manifold_ydsp_compile(ManifoldYdspCompiler*, const char* source, size_t source_len,
                              const char* base, size_t base_len, int32_t fast_math, double rate,
                              size_t block, ManifoldYdspGraph** result, char* error,
                              size_t error_cap, char* diagnostics, size_t diag_cap);
void manifold_ydsp_graph_destroy(ManifoldYdspGraph*);
int32_t manifold_ydsp_graph_counts(const ManifoldYdspGraph*, size_t* inputs, size_t* outputs,
                                   size_t* event_inputs, size_t* event_outputs, size_t* parameters,
                                   size_t* meters, size_t* latency);
int32_t manifold_ydsp_graph_param_info(const ManifoldYdspGraph*, size_t, ManifoldYdspParam*);
const char* manifold_ydsp_graph_label(const ManifoldYdspGraph*, size_t param, size_t label);
int32_t manifold_ydsp_graph_meter_name(const ManifoldYdspGraph*, size_t, char*, size_t);

// Single audio owner. Transfer returns 1 for a compatible state copy, 0 otherwise.
void manifold_ydsp_graph_set_param(ManifoldYdspGraph*, size_t, float);
int32_t manifold_ydsp_graph_get_param(const ManifoldYdspGraph*, size_t, float*);
int32_t manifold_ydsp_graph_get_meter(const ManifoldYdspGraph*, size_t, float*);
void manifold_ydsp_graph_push_midi_raw(ManifoldYdspGraph*, uint32_t offset, uint8_t status,
                                       uint8_t data1, uint8_t data2, uint8_t length);
int32_t manifold_ydsp_graph_transfer_persistent_state(ManifoldYdspGraph*, const ManifoldYdspGraph*);
void manifold_ydsp_graph_reset(ManifoldYdspGraph*);
int32_t manifold_ydsp_graph_process(ManifoldYdspGraph*, const float* const*, size_t inputs,
                                    float* const*, size_t outputs, size_t frames);

#ifdef __cplusplus
}
#endif
