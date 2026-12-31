# manifold-ydsp

The default build is pure Rust and requires no C++ toolchain. Supply a
`YdspCompilerBackend` to compile source into a prepared `CompiledYdspGraph`.
The adapter uses Manifold's standard `CustomNode` and `NodeRegistry` interfaces.
For the native YUP compiler, set `YDSP_SOURCE_DIR` to a kunitoki/yup checkout
containing `modules/yup_dsp_jit` and build with `--features native-jit`.
This enables the CMake bridge and `YupYdspBackend`.

## Live editing

Call `YdspNodeFactory::new` with the backend and initial source. Register the
factory and keep its handle on the control thread. Use one factory per live
stream, with a distinct type ID for each stream in the registry. Replacement
plans for that stream can inherit the running graph.

- `compile_source` compiles synchronously on the caller. `compile_source_async`
  queues work for the background thread. Check `status()` for diagnostics.
  Generation zero is the initial graph. Failed edits leave playback running.
- For `RESOURCE_YDSP_SOURCE`, use slot zero, empty metadata and one numeric
  `f32` per UTF-8 byte. The worker polls every 5 ms. Both asynchronous paths
  share four preallocated buffers of 256 KiB each. A false return means the
  request was rejected. A true return means queued.
- At the next block the newest prepared graph inherits persistent state and
  host edits, matched by parameter name then index. Untouched parameters use
  the new source defaults. The initial spec fixes the exposed controls and
  stereo port pairs. New controls require a new spec to expose them to hosts.
  An odd final channel folds stereo input to mono and mirrors mono output.
- Retired graphs are destroyed on the next compilation or at teardown.
  Dispose of plans and handles off the audio thread. Backend processing,
  metadata access, reset and state transfer must all be real-time safe.

## Standalone WebAssembly pack (`manifold-ydsp.wasm`)

`./scripts/build-ydsp-wasm.sh` compiles `wasm/manifold_ydsp_wasm.cpp` against
`kunitoki/yup` using `wasi-sdk` (`-msimd128`, `-fwasm-exceptions`) into an
opt-in `manifold-node-v1` Wasm pack that executes compiled `.ydsp` kernels via
direct Wasm `call_indirect` into `__indirect_function_table` with zero JS calls
on the audio thread and zero Emscripten runtime glue.

## Attribution & Licensing

- The `manifold-ydsp` adapter itself is licensed under the MIT License
  ([`../../LICENSE`](../../LICENSE)).
- No YUP source is vendored in this repository; native (`--features native-jit`)
  and Wasm (`scripts/build-ydsp-wasm.sh`) builds fetch or link
  [YUP (`kunitoki/yup`)](https://github.com/kunitoki/yup) under the **ISC
  License** (`Copyright (c) 2024-2026 kunitoki@gmail.com`) alongside its
  permissive transitive dependencies (`xsimd` BSD-3-Clause, `AsmJit` Zlib,
  `zlib` Zlib, `SLEEF` BSL-1.0). Full copyright and license notices are
  preserved in [`../../THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md)
  and bundled with all prebuilt release artifacts.
