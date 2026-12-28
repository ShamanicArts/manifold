# UI Authoring Paths & Tradeoffs

Manifold separates a device's DSP graph, typed controls, and presets from how its interface is painted. Every path below talks to the same lock-free audio engine and DAW parameter contract — choose the one that fits your visual complexity, memory budget, and platform targets.

## At a Glance

| Path | Authoring Surface | Native DAW Renderer | Typical RAM / Open Time | Accessibility | Status |
|---|---|---|---|---|---|
| **1. Full Declarative** | `device.present(ui)` | Zero-WebView Rust `egui` (`manifold-native-gui`) | ~10 MB / instant (< 1 frame) | Native OS AccessKit (VoiceOver, NVDA/Narrator, Orca AT-SPI2) | Shipped |
| **2. Declarative + Portable Imperative Canvas** | `device.present(ui)` + `ui.canvas({ commands })` (`ManifoldCanvas`) | `egui::Painter` (native) / Canvas2D (browser) | ~10–15 MB / instant | Host container + AccessKit semantics | Shipped |
| **3. Hybrid `egui` + Embedded WebView Leaf** | `device.present(ui)` shell + `ui.webSlot({ id, url, height })` sub-rect | Native `egui` chrome + OS child WebView sub-window | ~40–90 MB / WebView cold start | Native AccessKit outside leaf + ARIA inside leaf | Shipped (layout & geometry contract; OS-constrained) |
| **4. Full WebView (`device.webView(...)`)** | HTML, CSS, Canvas2D, WebGL, Three.js, or any web framework | Embedded OS WebView (`manifold-editor`) | ~50–120 MB / WebView cold start | Web ARIA + keyboard navigation + DAW host parameters | Shipped (with optional Lite `egui` fallback) |

---

## Path 1: Full Declarative (`device.present(ui)`)

Declare layout containers (`ui.row`, `ui.column`, `ui.grid`, `ui.group`, `ui.tabs`, `ui.scrollRegion`) and typed studio primitives (`knob`, `encoder`, `fader`, `slider`, `toggle`, `segmented`, `dropdown`, `valueCell`, `stepSelector`, `readoutField`, `xypad`, `adsr`, `eq`, `curve`, `scope`, `spectrum`, `vectorscope`, `loudness`, `spatial-panner`, `wavetable`, `waveform`, `granular`, `timeline`, `step-grid`, `euclidean`, `keyboard`, `chord-pads`, `meter`, `qualityBadge`, `networkStatus`, `button`, `label`) directly on the `Device`.

- **1:1 browser + native parity:** The exact same presentation tree renders in browsers via `mountDeviceView` (`@shamanicarts/manifold/ui`) and inside CLAP, VST3, AUv2, and AUv3 plug-ins via Manifold's zero-WebView CPU-rasterized Rust `egui` presenter (`manifold-ui` + `manifold-native-gui`).
- **Low footprint and instant open:** Roughly **~10 MB** per plug-in window with no browser engine process, no GPU driver context sharing inside the DAW, and instant window open/close even when dozens of plug-in instances are loaded in a session.
- **Native OS AccessKit out of the box:** `manifold-ui` publishes semantic `AccessKit` trees and action handlers wired into `accesskit_macos` (VoiceOver), `accesskit_windows` (NVDA / Narrator), and `accesskit_unix` (Orca AT-SPI2), alongside full keyboard focus, arrow stepping, `Shift` fine stepping, and split DAW automation gestures.
- **Tradeoff:** Visuals are bounded to Manifold's declarative widget vocabulary and portable style tokens (`theme`, `palette`, `accent`, `background`, `text`, spacing, and sizing). Arbitrary CSS layouts, custom shaders, and bespoke vector editors do not live here.

Use Path 1 as the default whenever your instrument or effect maps cleanly onto standard audio controls, envelopes, curves, meters, and analyzers.

---

## Path 2: Declarative + Portable Imperative Canvas (`ManifoldCanvas`)

> **Status: Shipped.** Build portable 2D draw lists with `createCanvasBuilder()`, mount them standalone with `mountManifoldCanvas(el, spec)` / `renderManifoldCanvas(ctx, cmds, opts)`, or embed them inside declarative device faces via `ui.canvas({ commands, height, width?, palette? })`.

Path 2 preserves the zero-WebView footprint and instant startup of Path 1 while letting a device author draw custom 2D displays — bespoke filter graphs, wavetable editors, modulation curves, phase displays, or custom meters — through a bounded, deterministic, JSON-serializable 2D draw-command IR (`manifold-canvas-v1`) that lowers directly to:

- **`egui::Painter`** inside `manifold-ui` (`crates/manifold-ui/src/canvas.rs`) / `manifold-native-gui` (CPU-rasterized, zero WebView, zero GL context conflicts), and
- **HTML5 Canvas2D** inside the browser view (`packages/manifold/ui/manifold-canvas.js`).

### `manifold-canvas-v1` Command Set
- `clear`: `{ op: "clear", color? }`
- `rect`: `{ op: "rect", x, y, w, h, fill?, stroke?, strokeWidth?, radius? }`
- `circle`: `{ op: "circle", cx, cy, r, fill?, stroke?, strokeWidth? }`
- `line`: `{ op: "line", x1, y1, x2, y2, stroke, strokeWidth? }`
- `polyline`: `{ op: "polyline", points: [[x, y], ...], stroke?, strokeWidth?, fill?, closed? }`
- `path`: `{ op: "path", cmds: [{ t: "M"|"L"|"Q"|"C"|"Z", ... }], fill?, stroke?, strokeWidth? }` (quadratic and cubic Bézier curves flatten smoothly onto `egui::Painter` and render natively via `quadraticCurveTo`/`bezierCurveTo` in Canvas2D)
- `grid`: `{ op: "grid", x, y, w, h, cols, rows, stroke?, strokeWidth? }`
- `text`: `{ op: "text", x, y, text, color?, size?, align?, baseline?, mono? }`
- `tag`: `{ op: "tag", x, y, text, bg?, color?, border?, align? }` (contrast-safe pill tag matching `drawCanvasTag`)
- `clip` / `unclip`: `{ op: "clip", x, y, w, h }` / `{ op: "unclip" }`

All color fields accept either **semantic theme tokens** (`"accent"`, `"text"`, `"muted"`, `"well"`, `"wellText"`, `"wellControl"`, `"wellBorder"`, `"panel"`, `"border"`, `"grid"`, `"live"`, `"warn"`, `"err"`, `"palette:cyan"`, `"palette:amber:wellText"`, etc.) or hex strings (`#rgb`, `#rrggbb`, `#rrggbbaa`) resolved identically against the active `Theme` in both Rust and JS.

Properties and tradeoffs:
- **Zero-WebView footprint:** Retains Path 1's ~10–15 MB memory budget, instant open, and native OS AccessKit for all surrounding declarative controls.
- **Explicit draw-command boundary:** Drawing commands and pointer/keyboard hit-testing run strictly off the audio thread using metered snapshots and parameter values, never touching audio callbacks.
- **Tradeoff:** 2D vector/procedural drawing only — no DOM layout engine, CSS, or WebGL/Three.js shaders.

---

## Path 3: Hybrid `egui` + Embedded WebView Leaf (`web-slot`)

A native `egui` shell (`device.present(ui)`) handles the surrounding chrome, parameter banks, preset bar, and accessible controls while reserving a bounded rectangular leaf region via `ui.webSlot({ id, url?, height?, width?, fallbackLabel? })` (`{ type: "web-slot", ... }`).

- **Exact sub-rect contract:** `manifold-ui` allocates the exact requested bounded rectangle, paints a clean themed inset fallback frame when no native child WebView is mounted, emits `{ "kind": "web-slot", "id", "url", "rect": [x, y, w, h] }` in `control_geometry`, and exposes `ProjectView::web_slots()` / `PluginView::web_slots()` so native GUI hosts (`manifold-native-gui`) can position an optional OS child WebView over the exact sub-rect.
- **Best of both when the rich visual is localized:** Standard controls stay crisp, immediate, and natively accessible via AccessKit while one specific panel uses web graphics.
- **Hard OS child-window z-order constraint:** On macOS (`WKWebView` / `NSView`), Windows (WebView2 / `HWND`), and Linux (X11 child window), an embedded WebView is a **native OS child window that always composites on top of the parent `egui` pixel buffer**.
  - **No floating `egui` overlays over the WebView sub-rect:** `egui` dropdown menus, context menus, tooltips, modal dialogs, and combo popups **cannot** render above the WebView rectangle — they will be clipped behind it.
  - Design layouts so menus, dropdowns, and popups open away from the `web-slot` leaf (for example, top/side chrome with non-overlapping bounds), or move overlay interactions inside the WebView itself.
- **Footprint tradeoff:** Instantiating even one embedded WebView brings in the OS WebView runtime's memory and startup cost.

---

## Path 4: Full WebView (`device.webView(...)`)

Author the entire plug-in face with `device.webView({ role, source, dependencies, width, height })` using standard HTML, CSS, `@shamanicarts/manifold/ui`, Canvas2D, WebGL, Three.js, or any frontend framework.

- **Unlimited visual freedom:** Arbitrary layout, typography, custom shaders, 3D views, rich drag-and-drop modulation matrices, and custom interactive editors — with the same view source running in browsers (`mountCustomView`) and native plug-ins (`manifold-editor`).
- **Shared host protocol:** The WebView talks over the same validated newline-delimited JSON IPC boundary (`web/src/plugin-runtime.js` -> `EditorInbox`) with split automation gestures (`beginGesture` / `set` / `endGesture`), live modulation routing, chunked resource upload, meter/analysis readback, network configuration, and quality-mode selection. Never accesses the audio thread directly.
- **Tradeoff:** Higher memory footprint (~50–120 MB depending on the OS WebView and scene complexity), cold-start time when opening the editor window, and Web ARIA rather than native OS AccessKit widgets inside the web canvas.

### Dual-Face Option: "Power WebView / Lite `egui`"

Because `device.present(ui)` and `device.webView(...)` can coexist on the same `Device`, you can ship **both** faces from a single codebase:

- **Power face (`device.webView(...)`):** The full custom HTML/Canvas/WebGL interface for rich visual editing and exploration (`--editor auto` or `--editor webview`).
- **Lite face (`device.present(ui)`):** A compact, instant-open, ~10 MB native `egui` face with full AccessKit screen-reader support for high-track-count sessions, older hardware, or accessibility-first workflows (`--editor native`).

Both faces bind to the exact same `Device` controls, presets, and DSP graph, so switching between Power and Lite never changes sound, automation lanes, or saved DAW project state.

---

## Standard Controls: Pure DOM + Inline SVG, SVG Skins & Native GPU Seam

Across Browser and WebView hosts (Paths 1–4), all 11 standard parameter/choice controls (`mountKnob`, `mountDropdown`, `mountCompactSlider`, `mountFader`, `mountPieDial`, `mountToggle`, `mountButton`, `mountSegmented`, `mountRadio`, `mountNumberBox`, `mountMeter`) plus `PC-054` (`mountValueCell`, `mountStepSelector`, `mountReadoutField`) render as **pure DOM + inline SVG + `--mf-*` CSS custom properties**:

- **Zero per-control `<canvas>` allocations:** `<canvas>` is reserved strictly for continuous signal, waveform, and 2D/3D geometry surfaces (scopes, spectra, EQ/ADSR/MSEG, wavetables, granular clouds, XY/Voronoi pads). This eliminates Chromium/Electron Canvas2D surface exhaustion (`[x_x]` white crash boxes), cuts idle VRAM, delivers native subpixel text at any DPR/zoom, and lets the browser GPU compositor accelerate `transform` / `stroke-dashoffset` / `opacity` updates directly.
- **Zero `ResizeObserver` & zero hot-path `getComputedStyle()`:** SVG `viewBox` + CSS flexbox/grid scale natively, and theme switches cascade in O(1) via `--mf-*` CSS custom properties.
- **Dirty-gated modulation:** `setModulation()` / `setModulationRange()` short-circuit on unchanged/no-op updates (`modStateEqual` / `modRangeEqual`), and `attachPieModOverlay` skips hidden-tab targets and caches last-pushed ranges.
- **Third-party visual uniqueness without leaving the happy path:** `registerControlStyle(kind, name, skin)` accepts **SVG/DOM skin descriptors** (`{ renderMode: 'svg', mount(host, state) => { update(state), destroy?() } }`) as the primary skinning extension point, while preserving legacy Canvas2D `theme.renderers.*` and `(ctx, state) => void` functions as a lazy backward-compatible fallback.
- **Native GPU seam (planned, MIT-clean):** Keeping built-in and custom control skins as data-driven SVG trees backed by shared `packages/manifold/ui-spec.json` metrics prepares cleanly for native SVG rendering in `manifold-ui` / `manifold-native-gui` via MIT/Apache-2.0 Rust crates (`usvg` + `vello_cpu` for zero-driver-risk DAW default, with an opt-in `wgpu` / `vello` GPU backend) without rewriting widget contracts or third-party skins.
