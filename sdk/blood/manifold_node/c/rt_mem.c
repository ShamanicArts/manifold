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

#if defined(_WIN32)
#include <malloc.h>

static __declspec(thread) void *g_scratch = NULL;
static __declspec(thread) size_t g_scratch_cap = 0;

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
#else
#include <pthread.h>

typedef struct ScratchNode {
    void *buf;
    size_t cap;
    struct ScratchNode *next;
} ScratchNode;

static pthread_mutex_t g_scratch_mu = PTHREAD_MUTEX_INITIALIZER;
static ScratchNode *g_scratch_head = NULL;
static _Thread_local ScratchNode *g_thread_scratch = NULL;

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

__attribute__((destructor))
static void manifold_blood_scratch_cleanup(void) {
    pthread_mutex_lock(&g_scratch_mu);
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
    ScratchNode *node = g_thread_scratch;
    if (!node) {
        node = (ScratchNode *)calloc(1, sizeof(ScratchNode));
        if (!node) {
            return NULL;
        }
        pthread_mutex_lock(&g_scratch_mu);
        node->next = g_scratch_head;
        g_scratch_head = node;
        pthread_mutex_unlock(&g_scratch_mu);
        g_thread_scratch = node;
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
