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
#include <string.h>

/* 64 KiB fixed OS-owned TLS scratch on native targets:
 * - Strictly thread-private (zero cross-thread aliasing, zero realloc races).
 * - Owned directly by the OS dynamic linker (PT_TLS / __declspec(thread)), so
 *   it is automatically reclaimed BOTH on worker thread exit AND on `dlclose`
 *   with zero pack-resident destructors, zero `pthread_key_create` races, and
 *   zero leaked allocations on persistent workers across repeated pack reloads.
 * - Requests larger than 64 KiB fail closed with NULL on native; native Rust
 *   hosts pass caller-owned buffers directly rather than relying on pack scratch. */
#define MANIFOLD_NATIVE_SCRATCH_BYTES 65536

static size_t normalize_align(size_t align) {
    size_t a = sizeof(void *);
    if (a < 16) {
        a = 16;
    }
    while (a < align && a < (1u << 20)) {
        a <<= 1;
    }
    return a;
}

#if defined(_WIN32)
#include <malloc.h>

static __declspec(thread) __declspec(align(16)) uint8_t g_native_scratch[MANIFOLD_NATIVE_SCRATCH_BYTES];

void *manifold_blood_alloc(size_t len, size_t align) {
    size_t n = len ? len : 16;
    size_t a = normalize_align(align);
    void *ptr = _aligned_malloc(n, a);
    if (ptr) {
        memset(ptr, 0, n);
    }
    return ptr;
}

void manifold_blood_free(void *ptr, size_t len) {
    (void)len;
    _aligned_free(ptr);
}
#else
static _Thread_local _Alignas(16) uint8_t g_native_scratch[MANIFOLD_NATIVE_SCRATCH_BYTES];

void *manifold_blood_alloc(size_t len, size_t align) {
    size_t n = len ? len : 16;
    size_t a = normalize_align(align);
    void *ptr = NULL;
    if (posix_memalign(&ptr, a, n) != 0 || !ptr) {
        return NULL;
    }
    memset(ptr, 0, n);
    return ptr;
}

void manifold_blood_free(void *ptr, size_t len) {
    (void)len;
    free(ptr);
}
#endif

void *manifold_blood_scratch(size_t len) {
    size_t want = len ? len : 16;
    if (want > MANIFOLD_NATIVE_SCRATCH_BYTES) {
        return NULL;
    }
    return g_native_scratch;
}
#endif
