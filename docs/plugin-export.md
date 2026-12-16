# Native plug-in export: editor backends, pack gating, AUv2

`manifold package` turns a Device into a `manifold.package` plus a
`manifold.plugin-export` manifest. `manifold export` bakes that manifest into
the Graph CLAP/VST3 adapters through `build/plugin-export.rs`
(`MANIFOLD_EXPORT_CONFIG`). This note records why the exported plug-in is put
together the way it is, so later changes can keep or deliberately revisit it.

## Editor: native egui unless the device is a web page

| Device | Linux | macOS / Windows |
|---|---|---|
| Standard face (`presentation.view` or endpoints only) | **Native** `manifold-native-gui` | WebView (no native presenter yet) |
| Authored `presentation.webView` face | WebView | WebView |
| Live-authoring package (creator mode) | WebView | WebView |
| Studio graph build (no export manifest) | WebView | WebView |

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

Not done yet: Cocoa (`NSView`) and Win32 (`HWND`) presenters (the
rasterizer and protocol are portable; each needs a child view plus a bitmap
blit), HiDPI (`clap_plugin_gui.set_scale`), resizing, and Wayland embedding
(CLAP's `wayland` window API is floating-only; DAWs embed through XWayland).

## Official pack gating

`manifold-native` features: `pack-fx`, `pack-spectral`, `pack-main`,
`pack-sampler`, `pack-looper`, `pack-tape` (default `all-packs`), forwarded by
`manifold-project-js`, `manifold-plugin-host`, `manifold-clap` and
`manifold-vst3`. The plug-in crates depend on the others with
`default-features = false` so feature unification cannot silently re-enable
every pack. `manifold export` derives the list from the package graph with
`resolveRequiredPackIds` and builds with `--no-default-features --features
manifold-clap/pack-…`. A node type it cannot map falls back to all packs;
`--packs all|fx,spectral,…` overrides.

- fx, sampler and tape are dropped from the link entirely when disabled.
- spectral, main and looper still link, because `manifold-native` uses their
  types directly (`PartialSet`, `TemporalFrame`, `MainTemporalRecipe`,
  capture timing, looper ring storage). Disabling them removes their node
  registration, so their DSP is unreferenced and dropped by the linker. To make
  them truly optional, those shared types belong in `manifold-node` (the
  contract crate). That is a follow-up for the owners of the node and pack
  crates.
- A graph naming a pack the build left out fails to prepare with an
  unknown-node error. It is never silently bypassed.

Scripting (`psychoscript`) is not gated yet. `manifold-project-js` couples
package parsing (needed by every export) with the script worker. The clean
cut is a `scripting` feature on `manifold-project-js` that compiles
`ProjectScriptWorker` out and makes `ProjectPackage::parse` reject packages
with a bundle ("rebuild with scripting"), with `manifold export` enabling it
only for packages that carry `bundle` or live authoring. The scripted paths in
`manifold-clap/src/graph.rs` and `manifold-plugin-host/src/script.rs` then need
`cfg` seams of their own.

## `manifold export` DX checklist

Done here:
- [x] `--editor auto|native|webview` on `package`/`export`; the summary says
      which editor shipped. Linux exports with the native face no longer build
      `web/dist/editor` or copy `manifold-editor` and assets.
- [x] `--packs auto|all|<list>`; the summary lists the linked packs.
- [x] `scripts/build-auv2.sh` (below).

Next:
- [ ] **Stable parameter identity across re-exports.** `lowerDevice`
      already keeps host slots by endpoint path when it is given the
      `previous` project (`device-lowering.js`), but `manifold package` and
      `manifold export` lower without one, so every export allocates slots
      afresh in key order and a new control can shift existing automation in
      saved DAW sessions. Feed the previously exported
      `project.package.json` (or a `parameters: {path: slot}` table kept in
      the manifest) back in as `previous`, never reuse a retired slot, and fail
      the export when a shipped path would move.
- [ ] **State versioning.** Write `stateVersion` into saved plug-in state and
      give the package a `migrate(fromVersion, state)` hook the host runs off
      the audio thread before preparation. Refuse newer-than-known state.
- [ ] Fail early, before the long cargo build: missing Rust target
      (`rustup target add`), missing `npm` when a WebView editor is needed,
      unmapped pack types, AU codes for AUv2.
- [ ] `manifold export --check`: validate the manifest, package, packs and
      editor choice and print the cargo command without building.
- [ ] Reuse one `CARGO_TARGET_DIR` per checkout and print artifact sizes so
      gating wins are visible.
- [ ] `--install` to copy into `~/.clap`, `~/.vst3` or
      `~/Library/Audio/Plug-Ins/{CLAP,VST3,Components}`.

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
notarization and an `auval -v` pass. On macOS the AU's CLAP opens the WebView
editor until the Cocoa native presenter exists.
