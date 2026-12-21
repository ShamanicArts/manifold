# `manifold-ui`

Presentation-only Rust `egui` client (`ProjectView`) for [Manifold](https://github.com/ShamanicArts/manifold) audio instruments and effects, with built-in **AccessKit** screen-reader semantics and full keyboard operation.

`manifold-ui` never runs on the audio thread. It renders a Manifold `Presentation` tree (`device.present(ui)`) and emits named parameter gesture events (`gesture-begin`, `parameter`, `gesture-end`) back to the host.

## Install (Cargo / crates.io)

For embedding inside a DAW plug-in or custom host without pulling in `eframe`/`winit`:

```sh
cargo add manifold-ui --no-default-features
```

To embed directly into a native OS window (macOS `NSView`, Windows `HWND`, Linux X11) with zero WebView and native OS screen-reader adapters (**VoiceOver**, **NVDA**, **Narrator**, **Orca**), pair it with `manifold-native-gui`:

```sh
cargo add manifold-native-gui
```

Or pull both through the `manifold-audio` umbrella crate:

```sh
cargo add manifold-audio --features ui,native-gui
```

For a standalone desktop window shell powered by `eframe`, keep the default `app` feature:

```sh
cargo add manifold-ui
```

`manifold-ui` renders the exact same `Presentation` tree as `@shamanicarts/manifold/ui` (shipped in `jsr:@shamanicarts/manifold`) so a single `device.present(ui)` declaration drives both native OS windows and browser views 1:1.

## Accessibility & Keyboard Controls

Every control emitted by `ProjectView` carries semantic AccessKit metadata (label, role, numeric value + bounds, formatted display value with units, and group/tab container hierarchy):

- **Screen readers:** `manifold-native-gui` bridges `ProjectView`'s AccessKit tree directly to **macOS VoiceOver** (`accesskit_macos`), **Windows NVDA & Narrator** (`accesskit_windows`), and **Linux Orca / AT-SPI2** (`accesskit_unix`).
- **Keyboard navigation:**
  - `Tab` / `Shift+Tab` moves focus across tabs, sliders, knobs, toggles, and choice selectors.
  - `ArrowUp` / `ArrowRight` and `ArrowDown` / `ArrowLeft` step values (hold `Shift` for fine steps).
  - `Home` / `End` jump to minimum / maximum.
  - `Backspace` / `Delete` reset a focused control to its declared default value.
  - `Enter` / `Space` activate buttons, toggles, tabs, and discrete choices.

## Quick Verification with a Screen Reader

From a checkout of this repository, run the standalone `a11y_host` example in `manifold-native-gui` with your screen reader active:

```sh
cargo run -p manifold-native-gui --example a11y_host
```

## License

MIT — see [LICENSE](../../LICENSE).
