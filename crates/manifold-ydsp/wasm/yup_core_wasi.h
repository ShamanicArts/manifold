#pragma once
// Injected only for yup_core.cpp under wasi-sdk: provides a no-op WebInputStream::Pimpl
// because upstream yup_Network_wasm.cpp only defines it under YUP_EMSCRIPTEN.
#include <yup_core/yup_core.h>

namespace yup {
class WebInputStream::Pimpl {
public:
    Pimpl(WebInputStream&, const URL&, bool) {}
    void withExtraHeaders(const String&) {}
    void withCustomRequestCommand(const String&) {}
    void withConnectionTimeout(int) {}
    void withNumRedirectsToFollow(int) {}
    StringPairArray getRequestHeaders() const { return {}; }
    StringPairArray getResponseHeaders() const { return {}; }
    bool isError() const { return true; }
    void cancel() {}
    bool isExhausted() { return true; }
    int64 getPosition() { return 0; }
    int64 getTotalLength() { return -1; }
    int read(void*, int) { return 0; }
    bool setPosition(int64) { return false; }
    int getStatusCode() const { return 0; }
    bool connect(WebInputStream::Listener*) { return false; }
};
} // namespace yup

#undef YUP_CORE_H_INCLUDED
