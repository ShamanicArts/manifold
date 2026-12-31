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
