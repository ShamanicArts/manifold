cmake_minimum_required(VERSION 3.28)
project(manifold_ydsp LANGUAGES C CXX)
if(APPLE)
    enable_language(OBJC OBJCXX)
    set(CMAKE_OBJCXX_STANDARD 20)
endif()
set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_SCAN_FOR_MODULES OFF)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
if(MSVC)
    set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreadedDLL" CACHE STRING "" FORCE)
    add_compile_options(/bigobj)
endif()
set(CMAKE_ARCHIVE_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/lib")
set(CMAKE_ARCHIVE_OUTPUT_DIRECTORY_RELEASE "${CMAKE_BINARY_DIR}/lib")

if(NOT EXISTS "${YDSP_SOURCE_DIR}/modules/yup_dsp_jit/yup_dsp_jit.h")
    message(FATAL_ERROR "Set YDSP_SOURCE_DIR to the root of a YUP checkout with yup_dsp_jit")
endif()
foreach(flag BUILD_EXAMPLES BUILD_PLUGINS BUILD_TESTS BUILD_WHEEL ENABLE_VULKAN)
    set(YUP_${flag} OFF CACHE BOOL "" FORCE)
endforeach()
option(YUP_FETCH_UPSTREAM_MODULES "Fetch missing sources for selected modules" ON)

# The top-level project registers every graphics module. Use its module helper
# directly so only dependencies in the JIT closure are configured or fetched.
include("${YDSP_SOURCE_DIR}/cmake/yup.cmake")
foreach(module thirdparty/zlib thirdparty/xsimd thirdparty/asmjit_library
               thirdparty/sleef_library modules/yup_core modules/yup_simd
               modules/yup_audio_basics modules/yup_audio_mpe modules/yup_yaml
               modules/yup_dsp modules/yup_dsp_jit)
    yup_add_module("${YDSP_SOURCE_DIR}/${module}" "" "YUP")
endforeach()

# YUP INTERFACE sources compile directly into this archive.
add_library(manifold_ydsp_shim STATIC ydsp_c_api.cpp)
target_link_libraries(manifold_ydsp_shim PRIVATE yup_dsp_jit)
