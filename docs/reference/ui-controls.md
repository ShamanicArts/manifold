<!-- GENERATED FILE — DO NOT EDIT DIRECTLY. -->
# Manifold UI Controls Reference

> Generated from `packages/manifold/ui-spec.json`.
> Regenerate: `node scripts/generate-docs.mjs`
> Verify parity: `node scripts/generate-docs.mjs --check`

The shared UI spec currently declares **69** controls across three layers: standard parameter/choice controls, signal/analysis/editor canvases, and host shells/composed views. Every entry is available in JS via `@shamanicarts/manifold/ui` and in Rust via `crates/manifold-ui` (same metrics, palette, and widget metadata).

## UI Authoring Paths

Manifold supports four UI paths that share the same lock-free engine and DAW parameter contract (see [`docs/ui-paths.md`](../ui-paths.md) for full tradeoffs):

1. **Full Declarative (`device.present(ui)`)**: zero-WebView Rust `egui` / browser 1:1 rendering using typed `ui.*` primitives and standard controls.
2. **Declarative + Portable Imperative Canvas (`ManifoldCanvas`)**: `ui.canvas({ commands })` / `mountManifoldCanvas` draw-command IR lowered to `egui::Painter` or Canvas2D.
3. **Hybrid `egui` + Embedded WebView Leaf (`web-slot`)**: native accessible shell with a bounded OS child WebView sub-rect via `ui.webSlot(...)`.
4. **Full WebView (`device.webView(...)`)**: arbitrary HTML/CSS/Canvas2D/WebGL using `@shamanicarts/manifold/ui` against the shared host protocol.

### SVG Skinning

Standard controls render as DOM + inline SVG with `--mf-*` CSS custom properties (zero per-control `<canvas>` allocations). Hosts and third parties can supply bespoke visuals without leaving the themed happy path by calling `registerControlStyle(kind, name, skin)` from `@shamanicarts/manifold/ui`:

- **Primary skin descriptor:** `{ renderMode: 'svg', mount(host, state) => { update(state), destroy?() } }` for deterministic SVG/DOM skins that inherit the active theme automatically.
- **Legacy fallback:** Canvas2D `theme.renderers.*` entries and `(ctx, state) => void` functions remain supported lazily for backward compatibility.

## Controls by Category

### Standard Parameter & Choice Controls — Zero-Canvas DOM+SVG

| ID | Mount Export | Declarative ui.* | Kind | Description |
|---|---|---|---|---|
| `slider` | `mountCompactSlider` | `ui.slider` | `parameter` | Horizontal Manifold House tinted compact slider with value readout |
| `knob` | `mountKnob` | `ui.knob` | `parameter` | 270° rotary potentiometer knob or 360° continuous rotary encoder (mode: 'encoder') with double-click reset and fine drag |
| `fader` | `mountFader` | `ui.fader` | `parameter` | Vertical mixing console fader with dB scale and optional level meter |
| `toggle` | `mountToggle` | `ui.toggle` | `parameter` | LED/switch/fill boolean toggle control |
| `segmented` | `mountSegmented` | `ui.segmented` | `parameter` | Inline segmented button strip for discrete choices |
| `radio` | `mountRadio` | `ui.segmented` | `parameter` | Exclusive discrete radio choice group |
| `dropdown` | `mountDropdown` | `ui.dropdown` | `parameter` | Dropdown selector for discrete parameter options |
| `number` | `mountNumberBox` | `ui.numberbox` | `parameter` | Draggable numeric value box with keyboard entry |
| `button` | `mountButton` | `ui.button` | `leaf` | Momentary action or MIDI trigger button |
| `value-cell` | `mountValueCell` | `ui.valueCell` | `parameter` | Compact draggable and type-in value cell with label lip and modulation target support |
| `step-selector` | `mountStepSelector` | `ui.stepSelector` | `parameter` | Inline chevron choice stepper with themed viewport-clamped dropdown list |
| `readout-field` | `mountReadoutField` | `ui.readoutField` | `parameter` | Large typographic numeric readout field with drag, type-in, modulation bar, and optional dual-unit pair |

### Signal, Analysis & Editor Canvases

| ID | Mount Export | Declarative ui.* | Kind | Description |
|---|---|---|---|---|
| `donut` | `mountDonut` | — | `browser-canvas` | Circular looper playhead and waveform ring in @shamanicarts/manifold/ui/looper (looper-only — never a core parameter widget; use knob with mode: 'encoder' for 360° rotary encoders) |
| `meter` | `mountMeter` | `ui.meter` | `leaf` | Level meter bar with peak hold |
| `xypad` | `mountXYPad` | `ui.xypad` | `leaf` | 2D XY modulation and morph pad bound to two parameters |
| `filter-response` | `mountFilterResponse` | `ui.filterResponse` | `leaf` | Filter frequency magnitude response curve |
| `keyboard` | `mountKeyboard` | `ui.keyboard` | `leaf` | Playable piano keyboard with scale highlighting and QWERTY input |
| `adsr` | `mountAdsr` | `ui.adsr` | `leaf` | Interactive draggable ADSR envelope curve bound to 4 parameters |
| `eq` | `mountEq` | `ui.eq` | `leaf` | Parametric multi-band EQ frequency curve with draggable handles |
| `curve` | `mountCurve` | `ui.curve` | `leaf` | Generic reactive curve display for waveshapers, LFOs, or responses |
| `step-grid` | `mountStepGrid` | `ui.stepGrid` | `leaf` | Multi-row step sequencer pattern grid |
| `spectrum` | `mountSpectrum` | `ui.spectrum` | `leaf` | Live FFT spectrum analyzer |
| `vectorscope` | `mountVectorscope` | `ui.vectorscope` | `leaf` | Stereo Lissajous phase vectorscope and correlation meter |
| `spatial-panner` | `mountSpatialPanner` | `ui.spatialPanner` | `leaf` | 3D Ambisonics and stereo azimuth/elevation/distance radar panner |
| `scope` | `mountOscilloscope` | `ui.scope` | `leaf` | Live time-domain audio oscilloscope |
| `loudness` | `mountLoudnessMeter` | `ui.loudness` | `leaf` | EBU R128 / ITU-R BS.1770 LUFS momentary/short-term/integrated loudness meter |
| `wavetable` | `mountWavetableView` | `ui.wavetable` | `leaf` | 3D stacked morphing wavetable oscillator display with interactive morph drag |
| `timeline` | `mountTimeline` | `ui.timeline` | `leaf` | Multi-track arrangement loop bar with bar ruler, loop brace, clips, playhead, and M/S/R |
| `waveform` | `mountWaveform` | `ui.waveform` | `leaf` | Audio buffer and loop capture waveform display with playhead and seek (@shamanicarts/manifold/ui/looper) |
| `euclidean` | `mountEuclidean` | `ui.euclidean` | `leaf` | Concentric polar Euclidean rhythm rings bound to steps, pulses, and rotation |
| `granular` | `mountGranularView` | `ui.granular` | `leaf` | Granular cloud visualizer over waveform with position, spray, size, and region drag |
| `dynamics-history` | `mountDynamicsHistory` | `ui.dynamicsHistory` | `leaf` | Rolling input/output level and gain-reduction trace bound to live threshold and analysis |
| `mseg` | `mountMseg` | — | `browser-canvas` | Browser-canvas multi-segment breakpoint envelope editor with curve bends |
| `harmonic-editor` | `mountHarmonicEditor` | — | `browser-canvas` | Browser-canvas additive harmonic partial amplitude bar editor |
| `sample-slicer` | `mountSampleSlicer` | — | `browser-canvas` | Browser-canvas beat-sliced sample waveform with slice markers and transient triggers |
| `keyzone-map` | `mountKeyzoneMap` | — | `browser-canvas` | Browser-canvas multisample MIDI key and velocity zone mapping grid |
| `piano-roll` | `mountPianoRoll` | — | `browser-canvas` | Browser-canvas MIDI note lane editor with bar grid and velocity stems |
| `patchbay` | `mountPatchbay` | — | `browser-canvas` | Browser-canvas modular CV and audio jack-and-cable routing patchbay |
| `pie-dial` | `mountPieDial` | — | `browser-canvas` | Compact frameless circular modulation depth pie dial with unipolar, bipolar, stereo, and aux states |
| `canvas` | `mountManifoldCanvas` | `ui.canvas` | `leaf` | Portable imperative 2D draw-command surface (egui::Painter native + HTML5 Canvas2D browser) |

### Host Shells & Composed Views

| ID | Mount Export | Declarative ui.* | Kind | Description |
|---|---|---|---|---|
| `tabs` | `mountTabs` | `ui.tabs` | `container` | Tabbed multi-page container |
| `chord-pads` | `mountChordPads` | `ui.chordPads` | `composed` | Diatonic chord pads with QWERTY Q-U hotkeys and Roman numeral voicing badges |
| `performance-deck` | `mountPerformanceDeck` | `ui.performanceDeck` | `composed` | Tabbed Chord Pads and Playable Keyboard performance deck |
| `channel-strip` | `mountChannelStrip` | `ui.channelStrip` | `composed` | DAW channel strip with gain, pan, mute/solo, and meter |
| `transport-bar` | `mountTransportBar` | `ui.transportBar` | `composed` | Transport play/stop/record/loop bar with BPM and bar readout |
| `drum-rack` | `mountDrumRack` | `ui.drumPads` | `composed` | 4x4 playable drum rack pads |
| `pad-grid` | `mountPadGrid` | `ui.drumPads` | `composed` | Playable MIDI trigger pad grid |
| `lfo` | `mountLfo` | `ui.lfoView` | `composed` | LFO waveshape preview with rate, depth, and shape controls |
| `transfer-plot` | `mountTransferPlot` | `ui.transferPlot` | `composed` | Transfer function Bode or RT60 response plot |
| `mod-matrix` | `mountModMatrix` | `ui.modMatrix` | `composed` | Modulation source-to-target depth routing matrix |
| `clip-launcher` | `mountClipLauncher` | `ui.clipLauncher` | `composed` | Track-by-scene clip and loop launcher grid |
| `harmonic-grid` | `mountHarmonicGrid` | `ui.harmonicGrid` | `composed` | Isomorphic scale-locked harmonic note pad grid |
| `chain-rack` | `mountChainRack` | `ui.chainRack` | `composed` | Horizontal signal-chain module strip with bypass toggles |
| `automation-curve` | `mountAutomationCurve` | `ui.automationCurve` | `composed` | Timed parameter automation breakpoint curve |
| `preset-bar` | `mountPresetBar` | — | `shell` | Host header preset selector and A/B compare bar |
| `project-view` | `mountProjectView` | — | `shell` | Portable compositional project renderer (1:1 twin of native PluginView) |
| `device-view` | `mountDeviceView` | — | `shell` | Device-bound portable renderer with preset bar |
| `control-panel` | `mountControlPanel` | — | `shell` | Host auto-generated control panel wrapper |
| `settings-panel` | `mountSettingsPanel` | — | `shell` | Host modal/settings form panel wrapper |
| `audition-bar` | `mountAuditionBar` | — | `shell` | Workbench audio audition test source bar |
| `browser` | `mountBrowser` | — | `shell` | Host file/sample/preset media browser shell |
| `grid-surface` | `mountGridSurface` | — | `shell` | Host draggable freeform tile layout shell |
| `rack` | `mountRack` | — | `shell` | Host multi-device rack container shell |
| `theme-switcher` | `mountThemeSwitcher` | — | `shell` | Live-synced theme switcher dropdown bound to onThemeChange |
| `floating-panel` | `mountFloatingPanel` | — | `shell` | Hovering glass or bevel control dock anchored over full-bleed graph canvases |
| `category-picker` | `mountCategoryPicker` | — | `shell` | Two-column searchable categorized destination picker built on openPopover |
| `spine-section` | `mountSpineSection` | — | `shell` | Collapsible module section with rotated palette-scoped left spine and power toggle |
| `tab-rail` | `mountTabRail` | — | `shell` | Horizontal or vertical tab rail with live mini-canvas activity indicators |
| `scroll-region` | `mountScrollRegion` | `ui.scrollRegion` | `container` | Overflow scroll container with dynamic start and end edge fade masks |
