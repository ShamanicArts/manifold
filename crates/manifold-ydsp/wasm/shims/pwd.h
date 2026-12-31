#pragma once
#include <stddef.h>
#include <sys/types.h>
struct passwd {
    char* pw_name;
    char* pw_passwd;
    uid_t pw_uid;
    gid_t pw_gid;
    char* pw_gecos;
    char* pw_dir;
    char* pw_shell;
};
static inline struct passwd* getpwuid(uid_t) { return 0; }
static inline struct passwd* getpwnam(const char*) { return 0; }
static inline int getpwnam_r(const char*, struct passwd*, char*, size_t, struct passwd** r) {
    if (r) *r = 0;
    return -1;
}
