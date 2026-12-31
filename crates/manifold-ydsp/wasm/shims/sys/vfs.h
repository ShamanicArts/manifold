#pragma once
#include <stdint.h>
struct statfs {
    uint32_t f_type;
    uint32_t f_bsize;
    uint64_t f_blocks;
    uint64_t f_bfree;
    uint64_t f_bavail;
    uint64_t f_files;
    uint64_t f_ffree;
    int64_t f_fsid[2];
    uint32_t f_namelen;
    uint32_t f_frsize;
    uint32_t f_flags;
};
static inline int statfs(const char*, struct statfs*) { return -1; }
static inline int fstatfs(int, struct statfs*) { return -1; }
