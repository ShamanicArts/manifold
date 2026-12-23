#include <stddef.h>
#include <stdint.h>

#ifdef __wasm__
extern void *blood_alloc(size_t len, size_t align);
extern void blood_free(void *ptr, size_t len);

static void *g_scratch = NULL;
static size_t g_scratch_cap = 0;

void *manifold_blood_alloc(size_t len, size_t align) {
    return blood_alloc(len ? len : 16, align ? align : 16);
}

void manifold_blood_free(void *ptr, size_t len) {
    if (ptr) {
        blood_free(ptr, len);
    }
}

void *manifold_blood_scratch(size_t len) {
    size_t want = len ? len : 16;
    if (want > g_scratch_cap) {
        void *next = blood_alloc(want, 16);
        if (!next) {
            return NULL;
        }
        if (g_scratch) {
            blood_free(g_scratch, g_scratch_cap);
        }
        g_scratch = next;
        g_scratch_cap = want;
    }
    return g_scratch;
}
#else
#include <stdlib.h>

static _Thread_local void *g_scratch = NULL;
static _Thread_local size_t g_scratch_cap = 0;

void *manifold_blood_alloc(size_t len, size_t align) {
    (void)align;
    return calloc(1, len ? len : 16);
}

void manifold_blood_free(void *ptr, size_t len) {
    (void)len;
    free(ptr);
}

void *manifold_blood_scratch(size_t len) {
    size_t want = len ? len : 16;
    if (want > g_scratch_cap) {
        void *next = realloc(g_scratch, want);
        if (!next) {
            return NULL;
        }
        g_scratch = next;
        g_scratch_cap = want;
    }
    return g_scratch;
}
#endif
