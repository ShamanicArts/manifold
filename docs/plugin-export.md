# Native plug-in export: zero-Rust prebuilt stamping, editor backends, pack gating, AUv2 & AUv3

`manifold package` turns a Device into a `manifold.package` plus a
`manifold.plugin-export` manifest. `manifold export` supports two modes:

1. **Zero-Rust 3-OS prebuilt stamping (`--prebuilt`, automatic when `rustc` is absent):**
   Downloads (and caches) generic signed-off Manifold CLAP + VST3 shells for
   `x86_64-unknown-linux-gnu`, `x86_64-pc-windows-msvc`, and
   `aarch64-apple-darwin` from GitHub Releases and stamps the manifest +
   package into them in milliseconds — **no Rust toolchain required**. The
   layout and trailer assembly live in browser- and Node-portable
   `@shamanicarts/manifold/export-prebuilt` (`assemblePrebuiltBundleFiles`,
   `stampClapBinary`, `createBundlePayloadFiles`) so both `manifold export --prebuilt`
   and browser-based exporters share one single source of truth.
2. **Source compilation (`--compile`):** Bakes that manifest directly into the
   Graph CLAP/VST3/AUv2/AUv3 adapters through `build/plugin-export.rs`
   (`MANIFOLD_EXPORT_CONFIG`) against crates.io or a local checkout, linking
   only the required DSP packs and omitting PsychoScript when static.

This note records why the exported plug-in is put together the way it is, so
later changes can keep or deliberately revisit it.

## Editor: native egui unless the device is a web page

| Device | Linux | macOS | Windows |
|---|---|---|---|
| Standard face (`presentation.view` or endpoints only) | **Native** `manifold-native-gui` (X11) | **Native** `manifold-native-gui` (Cocoa `NSView` CGContext blit for CLAP, VST3 & AUv3) | **Native** `manifold-native-gui` (Win32 `HWND` `StretchDIBits` blit for CLAP & VST3) |
| Authored `presentation.webView` face | WebView | WebView | WebView |
| Live-authoring package (creator mode) | WebView | WebView | WebView |
| Studio graph build (no export manifest) | WebView | WebView | WebView |

`EditorBackend::select` (`manifold-plugin-host/src/editor.rs`) makes this
choice from the compiled-in editor definition; the manifest's optional
`"editor": "native" | "webview"` (`--editor`) forces it.

Why a CPU rasterizer and our own X11 child window rather than eframe/winit,
baseview or GL:

- A plug-in does not own the process or the main loop. winit wants both
  (one event loop per process, on the main thread), which is why plug-in
  frameworks use baseview-style per-editor windows. We need only a child
  window, input and a blit, so `x11rb` (pure Rust, MIT/Apache) covers it with
  no libX11/GTK/WebKit and nothing for CI to install.
- GL inside a DAW means sharing a process with the host's GL contexts,
  drivers and threading rules. egui already tessellates everything, with
  anti-aliasing baked into vertex alpha, so drawing its triangles into an RGBA
  buffer gives the same look with no driver in the way. A full 800×600 frame
  of a real exported face costs about 15 ms in release on this machine, and
  frames are only drawn on input, host state or egui's own repaint requests.
  If a face ever needs more, a GPU presenter can implement the same
  "pixels in, events out" seam without touching the protocol.
- The native view speaks the existing editor protocol (`state`/`show`/`hide`/
  `quit` in; `editor-ready`, `gesture-begin`/`parameter`/`gesture-end` out),
  and its output goes through the same `EditorInbox` validation and the
  format's lock-free gesture queue. There is no second host path to keep in
  sync and no way for UI code to reach the audio thread.
- `PluginFace` is the Rust twin of `web/src/plugin-runtime.js`: host slots
  stay host identities, the face addresses parameters by endpoint path. DAW
  gestures follow the pointer (begin on first move, end on release); egui's
  undoable release commit is Studio history and is not forwarded, because the
  DAW owns undo for host parameters.

Remaining gaps: HiDPI dynamic scale changes (`clap_plugin_gui.set_scale`),
live resize, and native Wayland embedding (CLAP's `wayland` window API is
floating-only; DAWs embed through XWayland). Cocoa (`NSView` + NSAccessibility)
and Win32 (`HWND` + UIA) presenters are implemented alongside Linux X11 + AT-SPI2.

## Official pack gating

`manifold-native` features: `pack-fx`, `pack-synth`, `pack-spatial`,
`pack-daw`, `pack-compose`, `pack-spectral`, `pack-main`, `pack-sampler`,
`pack-looper`, `pack-tape` (default `all-packs`; plus standalone off-thread
`manifold-pack-analysis` = 11 modular packs total), forwarded by
`manifold-project-js`, `manifold-plugin-host`, `manifold-clap` and
`manifold-vst3`. The plug-in crates depend on the others with
`default-features = false` so feature unification cannot silently re-enable
every pack. `manifold export --compile` derives the list from the package graph
with `resolveRequiredPackIds` and builds with `--no-default-features --features
manifold-clap/pack-…`. A node type it cannot map falls back to all packs;
`--packs all|fx,spectral,…` overrides.

- All 10 native-linkable DSP packs (`fx`, `synth`, `spatial`, `daw`, `compose`,
  `spectral`, `main`, `sampler`, `looper`, `tape`, plus standalone
  `analysis` for 11 total packs) are 100% optional dependencies of
  `manifold-native` and are dropped from the link entirely when disabled —
  shared wire types (`PartialSet`, `TemporalFrame`, `MainTemporalRecipe`,
  looper staging/timing) live in `manifold_node::protocol`.
  `cargo check -p manifold-native --no-default-features` links zero pack crates.
- A graph naming a pack the build left out fails to prepare with an
  unknown-node error. It is never silently bypassed.

Scripting (`psychoscript` + `oxc`) is gated behind the optional `scripting`
feature (enabled by default in Studio/dev builds). `manifold export` defaults
to `--scripting auto`, omitting `scripting` whenever a Device package uses the
default static `PORTABLE_CONTROLLER_BUNDLE` and has no live-authoring project,
so pure-DSP exports link zero JS parser/compiler code. Pass
`--scripting on|off` to override.

## `manifold export` DX checklist

Done here:
- [x] `--editor auto|native|webview` on `package`/`export`; the summary says
      which editor shipped. Linux exports with the native face no longer build
      `web/dist/editor` or copy `manifold-editor` and assets.
- [x] `--packs auto|all|<list>`; the summary lists the linked packs.
- [x] `--scripting auto|on|off`; omits PsychoScript + oxc for static pure-DSP
      Devices.
- [x] Stable parameter slot preservation across re-exports via `--previous`
      (auto-detected from existing `<out>/project.package.json`).
- [x] `manifold export --check`: validates manifest, package, packs, scripting
      and editor choice and prints the exact cargo command without building.
- [x] Prints exported `.clap` / `.vst3` binary sizes so gating wins are visible.
- [x] `stateVersion: 1` stamped on save and validated on load (rejecting newer-than-known state).
- [x] Fail early before cargo build: missing Rust target (`rustup target add`),
      missing `npm` when a WebView editor is needed, unmapped pack types.
- [x] `--install` copies into `~/.clap` / `~/.vst3`, `~/Library/Audio/Plug-Ins/{CLAP,VST3}`,
      or `%CommonProgramFiles%\{CLAP,VST3}` (including sibling WebView assets on Linux).
- [x] `scripts/build-auv2.sh` and `scripts/build-auv3.sh` (integrated via `--format auv2,auv3`).

Next:
- [ ] Package `migrate(fromVersion, state)` hook run off the audio thread before preparation.
- [ ] Static `--custom-node <crate-path>` linking in `manifold export`.

## AUv2 through clap-wrapper

`scripts/build-auv2.sh <export.json>` (macOS only) builds `Manifold.clap`
once per architecture through `manifold export --format clap --target …`,
joins the slices with `lipo`, then generates a small CMake project that adds
`free-audio/clap-wrapper` (MIT, pinned `v0.18.0`) and calls
`target_add_auv2_wrapper(... MACOS_EMBEDDED_CLAP_LOCATION <clap>)`.
clap-wrapper's build helper loads the CLAP at build time to read its
descriptor and generate the AU entry points and Info.plist, then copies the
CLAP into `Contents/PlugIns/`, so the `.component` is self-contained. Its SDK
dependencies are the CLAP SDK (MIT) and Apple's AudioUnitSDK (Apache-2.0),
fetched by clap-wrapper's CPM download.

AU identity: type `aumu` (Instrument) or `aufx` (Fx); subtype derived from the
plug-in id unless `auv2.subtypeCode` or `--subtype-code` is given; the
manufacturer code comes from `auv2.manufacturerCode` / `--manufacturer-code`.
A derived fallback with a warning exists only for local builds. Apple
requires an uppercase letter and expects vendors to register their code.
The script ad-hoc signs; distribution needs Developer ID signing,
notarization and an `auval -v` pass. On macOS the AUv2's CLAP opens the WebView
editor until CLAP/VST3 share the Cocoa native presenter.

## Native AUv3 (`crates/manifold-auv3` + `scripts/build-auv3.sh`)

`crates/manifold-auv3` is a 100% MIT-licensed Rust `staticlib` (`libmanifold_auv3.a`)
paired with a thin Objective-C++ `AUAudioUnit` + `AUViewController` App Extension
(`crates/manifold-auv3/macos/`) and container host `.app`.

- **Zero CMake / zero GPL / zero WebView:** `scripts/build-auv3.sh` compiles the
  Rust staticlib (`--features all-packs,native-gui`, with `scripting` opt-in so
  App Sandbox extensions stay lean), links `ManifoldAUAudioUnit.mm` +
  `ManifoldAUViewController.mm` directly with `clang++ -fapplication-extension`,
  applies the required `com.apple.security.app-sandbox` entitlement, registers
  with LaunchServices/`pluginkit`, and validates with Apple's `auval -v`.
- **Zero-WebView Retina `NSView` UI:** `ManifoldAUViewController` embeds
  `ManifoldNativeCanvasView`, which drives `manifold_native_gui::ManifoldGui`
  (`PluginView` CPU rasterizer) through the C bridge (`crates/manifold-native-gui/src/ffi.rs`)
  and blits premultiplied RGBA8 straight into `CGContext` — no `WKWebView`, no
  Metal/GL context conflicts inside DAWs, full bidirectional `AUParameterTree`
  touch/value/release automation sync.
- **Usage:** `manifold export my-device.js --format auv3` (macOS) or
  `bash scripts/build-auv3.sh [export.json] --arch arm64|x86_64|universal --validate`.
