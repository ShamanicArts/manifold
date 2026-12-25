# UI Authoring Paths & Tradeoffs

Manifold separates a device's DSP graph, typed controls, and presets from how its interface is painted. Every path below talks to the same lock-free audio engine and DAW parameter contract — choose the one that fits your visual complexity, memory budget, and platform targets.

## At a Glance

| Path | Authoring Surface | Native DAW Renderer | Typical RAM / Open Time | Accessibility | Status |
|---|---|---|---|---|---|
| **1. Full Declarative** | `device.present(ui)` | Zero-WebView Rust `egui` (`manifold-native-gui`) | ~10 MB / instant (< 1 frame) | Native OS AccessKit (VoiceOver, NVDA/Narrator, Orca AT-SPI2) | Shipped |
| **2. Declarative + Portable Imperative Canvas** | `device.present(ui)` + portable 2D draw list (`ManifoldCanvas`) | `egui::Painter` (native) / Canvas2D (browser) | ~10–15 MB / instant | Host container + AccessKit semantics | Roadmap |
| **3. Hybrid `egui` + Embedded WebView Leaf** | `device.present(ui)` shell + embedded WebView sub-rect | Native `egui` chrome + OS child WebView sub-window | ~40–90 MB / WebView cold start | Native AccessKit outside leaf + ARIA inside leaf | Advanced / OS-constrained |
| **4. Full WebView (`device.webView(...)`)** | HTML, CSS, Canvas2D, WebGL, Three.js, or any web framework | Embedded OS WebView (`manifold-editor`) | ~50–120 MB / WebView cold start | Web ARIA + keyboard navigation + DAW host parameters | Shipped (with optional Lite `egui` fallback) |

---

## Path 1: Full Declarative (`device.present(ui)`)

Declare layout containers (`ui.row`, `ui.column`, `ui.grid`, `ui.group`, `ui.tabs`) and typed studio primitives (`knob`, `fader`, `slider`, `toggle`, `segmented`, `dropdown`, `xypad`, `adsr`, `eq`, `scope`, `spectrum`, `vectorscope`, `loudness`, `spatial-panner`, `wavetable`, `waveform`, `granular`, `timeline`, `step-grid`, `euclidean`, `keyboard`, `chord-pads`, `meter`, `button`, `label`) directly on the `Device`.

- **1:1 browser + native parity:** The exact same presentation tree renders in browsers via `mountDeviceView` (`@shamanicarts/manifold/ui`) and inside CLAP, VST3, AUv2, and AUv3 plug-ins via Manifold's zero-WebView CPU-rasterized Rust `egui` presenter (`manifold-ui` + `manifold-native-gui`).
- **Low footprint and instant open:** Roughly **~10 MB** per plug-in window with no browser engine process, no GPU driver context sharing inside the DAW, and instant window open/close even when dozens of plug-in instances are loaded in a session.
- **Native OS AccessKit out of the box:** `manifold-ui` publishes semantic `AccessKit` trees and action handlers wired into `accesskit_macos` (VoiceOver), `accesskit_windows` (NVDA / Narrator), and `accesskit_unix` (Orca AT-SPI2), alongside full keyboard focus, arrow stepping, `Shift` fine stepping, and split DAW automation gestures.
- **Tradeoff:** Visuals are bounded to Manifold's declarative widget vocabulary and portable style tokens (`theme`, `palette`, `accent`, `background`, `text`, spacing, and sizing). Arbitrary CSS layouts, custom shaders, and bespoke vector editors do not live here.

Use Path 1 as the default whenever your instrument or effect maps cleanly onto standard audio controls, envelopes, curves, meters, and analyzers.

---

## Path 2: Declarative + Portable Imperative Canvas *(Roadmap)*

> **Status: Roadmap.** This path is planned and documented here so authors can structure custom visualizations cleanly without locking themselves into a full WebView unnecessarily.

The goal of Path 2 is to keep the zero-WebView footprint and instant startup of Path 1 while letting a device author draw custom 2D displays — bespoke filter graphs, wavetable editors, modulation curves, phase displays, or custom meters — through a bounded, deterministic 2D drawing surface (`ManifoldCanvas`) that lowers directly to:

- **`egui::Painter`** inside `manifold-ui` / `manifold-native-gui` (CPU-rasterized, zero WebView, zero GL context conflicts), and
- **HTML5 Canvas2D** inside the browser view.

Planned properties and tradeoffs:
- **Zero-WebView footprint:** Retains Path 1's ~10–15 MB memory budget, instant open, and native OS AccessKit for all surrounding declarative controls.
- **Explicit draw-command boundary:** Drawing commands (`path`, `stroke`, `fill`, `rect`, `circle`, `text`, `clip`) and pointer/keyboard hit-testing run strictly off the audio thread using metered snapshots and parameter values, never touching audio callbacks.
- **Tradeoff:** 2D vector/procedural drawing only — no DOM layout engine, CSS, or WebGL/Three.js shaders.

---

## Path 3: Hybrid `egui` + Embedded WebView Leaf

A native `egui` shell (`device.present(ui)`) handles the surrounding chrome, parameter banks, preset bar, and accessible controls while reserving a rectangular leaf region for a native child WebView (for example, a single custom WebGL visualizer or rich HTML canvas embedded inside an otherwise lightweight native window).

- **Best of both when the rich visual is localized:** Standard controls stay crisp, immediate, and natively accessible via AccessKit while one specific panel uses web graphics.
- **Hard OS child-window z-order constraint:** On macOS (`WKWebView` / `NSView`), Windows (WebView2 / `HWND`), and Linux (X11 child window), an embedded WebView is a **native OS child window that always composites on top of the parent `egui` pixel buffer**.
  - **No floating `egui` overlays over the WebView sub-rect:** `egui` dropdown menus, context menus, tooltips, modal dialogs, and combo popups **cannot** render above the WebView rectangle — they will be clipped behind it.
  - Design layouts so menus, dropdowns, and popups open away from the WebView leaf (for example, top/side chrome with non-overlapping bounds), or move overlay interactions inside the WebView itself.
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
