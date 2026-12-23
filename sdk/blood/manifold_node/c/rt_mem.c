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

typedef struct ScratchNode {
    void *buf;
    size_t cap;
    struct ScratchNode *prev;
    struct ScratchNode *next;
} ScratchNode;

#if defined(_WIN32)
#include <malloc.h>
#include <windows.h>

static __declspec(thread) uint8_t g_inline_scratch[MANIFOLD_INLINE_SCRATCH_BYTES];
static SRWLOCK g_scratch_lock = SRWLOCK_INIT;
static ScratchNode *g_scratch_head = NULL;
static DWORD g_scratch_tls = TLS_OUT_OF_INDEXES;

static void unlink_and_free_node_locked(ScratchNode *node) {
    if (node->prev) {
        node->prev->next = node->next;
    } else if (g_scratch_head == node) {
        g_scratch_head = node->next;
    }
    if (node->next) {
        node->next->prev = node->prev;
    }
    free(node->buf);
    free(node);
}

static void cleanup_all_scratch_nodes_win32(void) {
    AcquireSRWLockExclusive(&g_scratch_lock);
    ScratchNode *cur = g_scratch_head;
    g_scratch_head = NULL;
    while (cur) {
        ScratchNode *next = cur->next;
        free(cur->buf);
        free(cur);
        cur = next;
    }
    ReleaseSRWLockExclusive(&g_scratch_lock);
    if (g_scratch_tls != TLS_OUT_OF_INDEXES) {
        TlsFree(g_scratch_tls);
        g_scratch_tls = TLS_OUT_OF_INDEXES;
    }
}

#ifdef _WINDLL
BOOL WINAPI DllMain(HINSTANCE hinst, DWORD reason, LPVOID reserved) {
    (void)hinst;
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        g_scratch_tls = TlsAlloc();
    } else if (reason == DLL_THREAD_DETACH) {
        if (g_scratch_tls != TLS_OUT_OF_INDEXES) {
            ScratchNode *node = (ScratchNode *)TlsGetValue(g_scratch_tls);
            if (node) {
                TlsSetValue(g_scratch_tls, NULL);
                AcquireSRWLockExclusive(&g_scratch_lock);
                unlink_and_free_node_locked(node);
                ReleaseSRWLockExclusive(&g_scratch_lock);
            }
        }
    } else if (reason == DLL_PROCESS_DETACH) {
        cleanup_all_scratch_nodes_win32();
    }
    return TRUE;
}
#else
static int g_win32_atexit_registered = 0;
#endif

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
    AcquireSRWLockExclusive(&g_scratch_lock);
    if (g_scratch_tls == TLS_OUT_OF_INDEXES) {
        g_scratch_tls = TlsAlloc();
    }
#ifndef _WINDLL
    if (!g_win32_atexit_registered) {
        atexit(cleanup_all_scratch_nodes_win32);
        g_win32_atexit_registered = 1;
    }
#endif
    DWORD tls_idx = g_scratch_tls;
    ReleaseSRWLockExclusive(&g_scratch_lock);
    if (tls_idx == TLS_OUT_OF_INDEXES) {
        return NULL;
    }
    ScratchNode *node = (ScratchNode *)TlsGetValue(tls_idx);
    if (!node) {
        node = (ScratchNode *)calloc(1, sizeof(ScratchNode));
        if (!node) {
            return NULL;
        }
        AcquireSRWLockExclusive(&g_scratch_lock);
        node->next = g_scratch_head;
        if (g_scratch_head) {
            g_scratch_head->prev = node;
        }
        g_scratch_head = node;
        ReleaseSRWLockExclusive(&g_scratch_lock);
        if (!TlsSetValue(tls_idx, node)) {
            AcquireSRWLockExclusive(&g_scratch_lock);
            unlink_and_free_node_locked(node);
            ReleaseSRWLockExclusive(&g_scratch_lock);
            return NULL;
        }
    }
    if (want > node->cap) {
        void *next = realloc(node->buf, want);
        if (!next) {
            return NULL;
        }
        node->buf = next;
        node->cap = want;
    }
    return node->buf;
}
#else
#include <pthread.h>

/* Fixed per-thread inline scratch covers normal manifests/configs (<= 4 KiB) with
 * zero heap allocation, zero cross-thread aliasing, and zero retained worker state. */
static _Thread_local uint8_t g_inline_scratch[MANIFOLD_INLINE_SCRATCH_BYTES];

/* Requests > 4 KiB use strictly thread-private heap ScratchNodes linked into a
 * doubly-linked library list:
 * - Each thread owns its own `ScratchNode` (zero cross-thread aliasing or realloc races).
 * - Exited worker threads immediately reclaim their node via `scratch_thread_dtor`.
 * - Library unload (`__attribute__((destructor))`) calls `pthread_key_delete` BEFORE
 *   unmapping code (preventing any post-dlclose destructor invocation) and frees any
 *   remaining nodes belonging to still-live threads. */
static pthread_mutex_t g_scratch_mu = PTHREAD_MUTEX_INITIALIZER;
static ScratchNode *g_scratch_head = NULL;
static pthread_key_t g_scratch_key;
static int g_scratch_key_ready = 0;
static int g_scratch_torn_down = 0;

static void unlink_and_free_node_locked(ScratchNode *node) {
    ScratchNode *cur = g_scratch_head;
    int found = 0;
    while (cur) {
        if (cur == node) {
            found = 1;
            break;
        }
        cur = cur->next;
    }
    if (!found) {
        return;
    }
    if (node->prev) {
        node->prev->next = node->next;
    } else {
        g_scratch_head = node->next;
    }
    if (node->next) {
        node->next->prev = node->prev;
    }
    free(node->buf);
    free(node);
}

static void scratch_thread_dtor(void *arg) {
    ScratchNode *node = (ScratchNode *)arg;
    if (!node) {
        return;
    }
    pthread_mutex_lock(&g_scratch_mu);
    unlink_and_free_node_locked(node);
    pthread_mutex_unlock(&g_scratch_mu);
}

__attribute__((destructor))
static void manifold_blood_scratch_cleanup(void) {
    pthread_mutex_lock(&g_scratch_mu);
    g_scratch_torn_down = 1;
    if (g_scratch_key_ready) {
        /* Disarm thread-exit callback before the shared object is unmapped. */
        pthread_key_delete(g_scratch_key);
        g_scratch_key_ready = 0;
    }
    ScratchNode *cur = g_scratch_head;
    g_scratch_head = NULL;
    pthread_mutex_unlock(&g_scratch_mu);
    while (cur) {
        ScratchNode *next = cur->next;
        free(cur->buf);
        free(cur);
        cur = next;
    }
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
    pthread_mutex_lock(&g_scratch_mu);
    if (g_scratch_torn_down) {
        pthread_mutex_unlock(&g_scratch_mu);
        return NULL;
    }
    if (!g_scratch_key_ready) {
        if (pthread_key_create(&g_scratch_key, scratch_thread_dtor) != 0) {
            pthread_mutex_unlock(&g_scratch_mu);
            return NULL;
        }
        g_scratch_key_ready = 1;
    }
    pthread_key_t key = g_scratch_key;
    pthread_mutex_unlock(&g_scratch_mu);

    ScratchNode *node = (ScratchNode *)pthread_getspecific(key);
    if (!node) {
        node = (ScratchNode *)calloc(1, sizeof(ScratchNode));
        if (!node) {
            return NULL;
        }
        pthread_mutex_lock(&g_scratch_mu);
        node->next = g_scratch_head;
        if (g_scratch_head) {
            g_scratch_head->prev = node;
        }
        g_scratch_head = node;
        pthread_mutex_unlock(&g_scratch_mu);
        if (pthread_setspecific(key, node) != 0) {
            pthread_mutex_lock(&g_scratch_mu);
            unlink_and_free_node_locked(node);
            pthread_mutex_unlock(&g_scratch_mu);
            return NULL;
        }
    }
    if (want > node->cap) {
        void *next = realloc(node->buf, want);
        if (!next) {
            return NULL;
        }
        node->buf = next;
        node->cap = want;
    }
    return node->buf;
}
#endif
#endif
