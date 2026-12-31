cmake_minimum_required(VERSION 3.28)
project(manifold_ydsp_wasm LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_SCAN_FOR_MODULES OFF)

if(NOT DEFINED YDSP_SOURCE_DIR OR NOT EXISTS "${YDSP_SOURCE_DIR}/modules/yup_dsp_jit/yup_dsp_jit.h")
    message(FATAL_ERROR "Set -DYDSP_SOURCE_DIR=/path/to/kunitoki/yup")
endif()

foreach(flag BUILD_EXAMPLES BUILD_PLUGINS BUILD_TESTS BUILD_WHEEL ENABLE_VULKAN)
    set(YUP_${flag} OFF CACHE BOOL "" FORCE)
endforeach()
set(YUP_ENABLE_EMSCRIPTEN_THREADS OFF CACHE BOOL "" FORCE)
option(YUP_FETCH_UPSTREAM_MODULES "Fetch missing sources for selected modules" ON)

# Configure YUP's web/wasm platform variables without setting __EMSCRIPTEN__ in the compiler.
set(EMSCRIPTEN ON)
include("${YDSP_SOURCE_DIR}/cmake/yup.cmake")

foreach(module thirdparty/zlib thirdparty/xsimd thirdparty/asmjit_library
               modules/yup_core modules/yup_simd
               modules/yup_audio_basics modules/yup_audio_mpe
               modules/yup_dsp modules/yup_dsp_jit)
    yup_add_module("${YDSP_SOURCE_DIR}/${module}" "" "YUP")
endforeach()

# Stub yup_yaml as a header-only INTERFACE target so the Wasm pack compiles cleanly
# with -fno-exceptions (YAML is only used by YdspProject::loadFromFile on disk).
add_library(yup_yaml INTERFACE)
target_include_directories(yup_yaml INTERFACE "${YDSP_SOURCE_DIR}/modules/yup_yaml")
target_compile_definitions(yup_yaml INTERFACE YUP_MODULE_AVAILABLE_yup_yaml=1)

add_executable(manifold-ydsp manifold_ydsp_wasm.cpp)
set_target_properties(manifold-ydsp PROPERTIES SUFFIX ".wasm")

target_include_directories(manifold-ydsp PRIVATE
    "${CMAKE_CURRENT_SOURCE_DIR}/shims"
    "${YDSP_SOURCE_DIR}/modules"
)
target_compile_definitions(manifold-ydsp PRIVATE
    _WASI_EMULATED_MMAN
    _WASI_EMULATED_PROCESS_CLOCKS
    _WASI_EMULATED_SIGNAL
    _WASI_EMULATED_GETPID
)
target_compile_options(manifold-ydsp PRIVATE
    -O2
    -msimd128
    -fwasm-exceptions
    -ffunction-sections
    -fdata-sections
    "$<$<COMPILE_LANGUAGE:CXX>:-include;${CMAKE_CURRENT_SOURCE_DIR}/wasi_compat.h>"
)

# yup_core.cpp omits WebInputStream::Pimpl when YUP_EMSCRIPTEN is not set; inject
# a minimal no-op stub only for yup_core.cpp without modifying upstream YUP.
set_source_files_properties(
    "${YDSP_SOURCE_DIR}/modules/yup_core/yup_core.cpp"
    PROPERTIES COMPILE_OPTIONS
    "-include;${CMAKE_CURRENT_SOURCE_DIR}/yup_core_wasi.h"
)

target_link_libraries(manifold-ydsp PRIVATE
    yup_dsp_jit
    wasi-emulated-mman
    wasi-emulated-process-clocks
    wasi-emulated-signal
    wasi-emulated-getpid
)

target_link_options(manifold-ydsp PRIVATE
    -fwasm-exceptions
    -mexec-model=reactor
    -Wl,--max-memory=268435456
    -Wl,--export-table
    -Wl,--growable-table
    -Wl,--gc-sections
    -Wl,--strip-all
    -Wl,--export=manifold_node_abi_version
    -Wl,--export=manifold_node_buffer
    -Wl,--export=manifold_node_manifest_len
    -Wl,--export=manifold_node_manifest_copy
    -Wl,--export=manifold_node_create
    -Wl,--export=manifold_node_destroy
    -Wl,--export=manifold_node_input_ptr
    -Wl,--export=manifold_node_output_ptr
    -Wl,--export=manifold_node_set_input_mask
    -Wl,--export=manifold_node_process
    -Wl,--export=manifold_node_set_parameter
    -Wl,--export=manifold_node_set_parameter_stereo
    -Wl,--export=manifold_node_parameter_target
    -Wl,--export=manifold_node_send_event
    -Wl,--export=manifold_node_reset
    -Wl,--export=manifold_node_meter
    -Wl,--export=manifold_node_latency
    -Wl,--export=manifold_node_tail
    -Wl,--export=manifold_node_drain_midi
    -Wl,--export=manifold_node_midi_out_offsets_ptr
    -Wl,--export=manifold_node_midi_out_ptr
    -Wl,--export=manifold_node_set_quality_tier
    -Wl,--export=manifold_node_set_transport
    -Wl,--export=manifold_node_resource_buffer
    -Wl,--export=manifold_node_receive_resource
    -Wl,--export=manifold_node_apply_command
    -Wl,--export=manifold_node_export_resource
    -Wl,--export=manifold_node_export_meta_len
    -Wl,--export=manifold_node_export_data_len
    -Wl,--export=manifold_node_export_ptr
    -Wl,--export=manifold_node_transfer_meta_ptr
    -Wl,--export=manifold_node_transfer_state
)
