#pragma once
// Single-threaded WASI compatibility layer for compiling upstream YUP (yup_core +
// yup_dsp_jit) under wasi-sdk without Emscripten runtime glue or upstream patches.

#define MAIN_THREAD_EM_ASM(...) ((void)0)
#define MAIN_THREAD_EM_ASM_INT(...) 0

#include <fcntl.h>
#include <pthread.h>
#include <sched.h>
#include <sys/types.h>
#include <time.h>
#include <unistd.h>

#undef pthread_create
#undef pthread_join
#undef pthread_detach

#ifndef F_RDLCK
#define F_RDLCK 0
#define F_WRLCK 1
#define F_UNLCK 2
#endif
#ifndef F_SETLK
#define F_GETLK 5
#define F_SETLK 6
#define F_SETLKW 7
#endif

#ifdef __cplusplus
extern "C" {
#endif
int pthread_create(pthread_t*, const pthread_attr_t*, void* (*)(void*), void*);
int pthread_join(pthread_t, void**);
int pthread_detach(pthread_t);
static inline int pthread_cancel(pthread_t) { return 0; }
static inline int pthread_getschedparam(pthread_t, int* policy, struct sched_param* param) {
    if (policy) *policy = 0;
    if (param) param->sched_priority = 0;
    return 0;
}
static inline int pthread_setschedparam(pthread_t, int, const struct sched_param*) { return 0; }
static inline void tzset(void) {}
extern char* tzname[2];
static inline uid_t getuid(void) { return 0; }
static inline uid_t geteuid(void) { return 0; }
static inline gid_t getgid(void) { return 0; }
static inline gid_t getegid(void) { return 0; }
static inline int setreuid(uid_t, uid_t) { return 0; }
static inline int setregid(gid_t, gid_t) { return 0; }
static inline int chmod(const char*, mode_t) { return 0; }
static inline int chown(const char*, uid_t, gid_t) { return 0; }
static inline int fchmod(int, mode_t) { return 0; }
static inline mode_t umask(mode_t) { return 0; }
static inline char* realpath(const char* p, char* out) {
    (void)p;
    (void)out;
    return 0;
}
#ifdef __cplusplus
}
#endif

#ifdef __cplusplus
#include <chrono>
#include <mutex>

// Enable xsimd Wasm SIMD128 under clang wasm32-wasip1 without defining YUP_EMSCRIPTEN.
#if defined(__wasm_simd128__) && !defined(__EMSCRIPTEN__)
#define __EMSCRIPTEN__ 1
#include <xsimd/config/xsimd_config.hpp>
#undef __EMSCRIPTEN__
#endif

namespace std {
class mutex {
public:
    constexpr mutex() noexcept = default;
    mutex(const mutex&) = delete;
    mutex& operator=(const mutex&) = delete;
    void lock() noexcept {}
    bool try_lock() noexcept { return true; }
    void unlock() noexcept {}
};

class recursive_mutex {
public:
    constexpr recursive_mutex() noexcept = default;
    recursive_mutex(const recursive_mutex&) = delete;
    recursive_mutex& operator=(const recursive_mutex&) = delete;
    void lock() noexcept {}
    bool try_lock() noexcept { return true; }
    void unlock() noexcept {}
};

template <class... Ms>
class scoped_lock {
public:
    explicit scoped_lock(Ms&...) {}
    ~scoped_lock() = default;
    scoped_lock(const scoped_lock&) = delete;
};

template <class M>
class unique_lock {
public:
    unique_lock() noexcept = default;
    explicit unique_lock(M& m) : m_(&m), owns_(true) { m_->lock(); }
    unique_lock(M& m, defer_lock_t) noexcept : m_(&m), owns_(false) {}
    unique_lock(M& m, try_to_lock_t) : m_(&m), owns_(m_->try_lock()) {}
    unique_lock(M& m, adopt_lock_t) noexcept : m_(&m), owns_(true) {}
    unique_lock(unique_lock&& o) noexcept : m_(o.m_), owns_(o.owns_) {
        o.m_ = nullptr;
        o.owns_ = false;
    }
    unique_lock& operator=(unique_lock&& o) noexcept {
        m_ = o.m_;
        owns_ = o.owns_;
        o.m_ = nullptr;
        o.owns_ = false;
        return *this;
    }
    ~unique_lock() {
        if (owns_ && m_) m_->unlock();
    }
    void lock() {
        if (m_) {
            m_->lock();
            owns_ = true;
        }
    }
    void unlock() {
        if (m_ && owns_) {
            m_->unlock();
            owns_ = false;
        }
    }
    bool owns_lock() const noexcept { return owns_; }
    explicit operator bool() const noexcept { return owns_; }
    M* mutex() const noexcept { return m_; }

private:
    M* m_ = nullptr;
    bool owns_ = false;
};

enum class cv_status { no_timeout, timeout };

class condition_variable {
public:
    void notify_one() noexcept {}
    void notify_all() noexcept {}
    template <class Lock>
    void wait(Lock&) {}
    template <class Lock, class Pred>
    void wait(Lock&, Pred p) {
        (void)p();
    }
    template <class Lock, class Rep, class Period>
    cv_status wait_for(Lock&, const chrono::duration<Rep, Period>&) {
        return cv_status::timeout;
    }
    template <class Lock, class Rep, class Period, class Pred>
    bool wait_for(Lock&, const chrono::duration<Rep, Period>&, Pred p) {
        return p();
    }
    template <class Lock, class Clock, class Dur>
    cv_status wait_until(Lock&, const chrono::time_point<Clock, Dur>&) {
        return cv_status::timeout;
    }
    template <class Lock, class Clock, class Dur, class Pred>
    bool wait_until(Lock&, const chrono::time_point<Clock, Dur>&, Pred p) {
        return p();
    }
};

class thread {
public:
    class id {
    public:
        constexpr id() noexcept = default;
        constexpr explicit id(unsigned v) noexcept : v_(v) {}
        friend bool operator==(id a, id b) noexcept { return a.v_ == b.v_; }
        friend bool operator!=(id a, id b) noexcept { return a.v_ != b.v_; }
        friend bool operator<(id a, id b) noexcept { return a.v_ < b.v_; }

    private:
        unsigned v_ = 0;
    };
    thread() noexcept = default;
    template <class F, class... Args>
    explicit thread(F&&, Args&&...) {}
    bool joinable() const noexcept { return false; }
    void join() {}
    void detach() {}
    id get_id() const noexcept { return id(1); }
    static unsigned hardware_concurrency() noexcept { return 1; }
};

namespace this_thread {
inline thread::id get_id() noexcept { return thread::id(1); }
inline void yield() noexcept {}
template <class Rep, class Period>
inline void sleep_for(const chrono::duration<Rep, Period>&) {}
template <class Clock, class Dur>
inline void sleep_until(const chrono::time_point<Clock, Dur>&) {}
} // namespace this_thread
} // namespace std
#endif
