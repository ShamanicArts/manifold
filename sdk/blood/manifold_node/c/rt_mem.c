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

#define MANIFOLD_INLINE_SCRATCH_BYTES 4096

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
#include <windows.h>

static __declspec(thread) uint8_t g_inline_scratch[MANIFOLD_INLINE_SCRATCH_BYTES];
static SRWLOCK g_large_scratch_lock = SRWLOCK_INIT;
static void *g_large_scratch = NULL;
static size_t g_large_scratch_cap = 0;

BOOL WINAPI DllMain(HINSTANCE hinst, DWORD reason, LPVOID reserved) {
    (void)hinst;
    (void)reserved;
    if (reason == DLL_PROCESS_DETACH) {
        AcquireSRWLockExclusive(&g_large_scratch_lock);
        free(g_large_scratch);
        g_large_scratch = NULL;
        g_large_scratch_cap = 0;
        ReleaseSRWLockExclusive(&g_large_scratch_lock);
    }
    return TRUE;
}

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

void *manifold_blood_scratch(size_t len) {
    size_t want = len ? len : 16;
    if (want <= MANIFOLD_INLINE_SCRATCH_BYTES) {
        return g_inline_scratch;
    }
    AcquireSRWLockExclusive(&g_large_scratch_lock);
    if (want > g_large_scratch_cap) {
        void *next = realloc(g_large_scratch, want);
        if (!next) {
            ReleaseSRWLockExclusive(&g_large_scratch_lock);
            return NULL;
        }
        g_large_scratch = next;
        g_large_scratch_cap = want;
    }
    void *out = g_large_scratch;
    ReleaseSRWLockExclusive(&g_large_scratch_lock);
    return out;
}
#else
#include <pthread.h>

/* Fixed per-thread inline scratch covers normal manifests/configs with zero heap
 * allocation and zero retained memory when short-lived worker threads exit. */
static _Thread_local uint8_t g_inline_scratch[MANIFOLD_INLINE_SCRATCH_BYTES];
static pthread_mutex_t g_large_scratch_mu = PTHREAD_MUTEX_INITIALIZER;
static void *g_large_scratch = NULL;
static size_t g_large_scratch_cap = 0;

__attribute__((destructor))
static void manifold_blood_scratch_cleanup(void) {
    pthread_mutex_lock(&g_large_scratch_mu);
    free(g_large_scratch);
    g_large_scratch = NULL;
    g_large_scratch_cap = 0;
    pthread_mutex_unlock(&g_large_scratch_mu);
}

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

void *manifold_blood_scratch(size_t len) {
    size_t want = len ? len : 16;
    if (want <= MANIFOLD_INLINE_SCRATCH_BYTES) {
        return g_inline_scratch;
    }
    pthread_mutex_lock(&g_large_scratch_mu);
    if (want > g_large_scratch_cap) {
        void *next = realloc(g_large_scratch, want);
        if (!next) {
            pthread_mutex_unlock(&g_large_scratch_mu);
            return NULL;
        }
        g_large_scratch = next;
        g_large_scratch_cap = want;
    }
    void *out = g_large_scratch;
    pthread_mutex_unlock(&g_large_scratch_mu);
    return out;
}
#endif
#endif
