// GENERATED FILE — DO NOT EDIT DIRECTLY.
// Source: packages/manifold/ui-spec.json
// Regenerate: node scripts/generate-ui-spec.mjs

export const UI_SPEC_VERSION = 1;
export const DEFAULT_THEME_ID = "manifold-slate";
export const GROUP_PALETTES = Object.freeze(["cyan","amber","violet","green","pink","blue","red"]);
export const PALETTE_ALIASES = Object.freeze({
  "emerald": "green",
  "mint": "green",
  "lime": "green",
  "teal": "cyan",
  "aqua": "cyan",
  "sky": "blue",
  "indigo": "blue",
  "purple": "violet",
  "lavender": "violet",
  "magenta": "pink",
  "rose": "pink",
  "fuchsia": "pink",
  "orange": "amber",
  "gold": "amber",
  "yellow": "amber",
  "crimson": "red",
  "coral": "red"
});
export const UI_METRICS = Object.freeze({
  "twoColumnBreakpoint": 560,
  "knobSize": 52,
  "knobCellWidth": 72,
  "faderWidth": 54,
  "faderHeight": 148,
  "scopeHeight": 124,
  "spectrumHeight": 124,
  "vectorscopeHeight": 136,
  "loudnessHeight": 124,
  "adsrHeight": 132,
  "eqHeight": 168,
  "spatialPannerHeight": 176,
  "stepGridHeight": 144,
  "keyboardHeight": 86,
  "xypadHeight": 132,
  "buttonHeight": 26,
  "tabHeight": 26,
  "wavetableHeight": 136,
  "timelineHeight": 180,
  "waveformHeight": 96,
  "euclideanHeight": 148,
  "granularHeight": 124,
  "dynamicsHistoryHeight": 116,
  "canvasHeight": 140,
  "webSlotHeight": 180
});
export const PORTABLE_COMPONENT_TYPES = Object.freeze([
  "group",
  "row",
  "column",
  "grid",
  "tabs",
  "scroll-region",
  "parameter",
  "control",
  "label",
  "filter-response",
  "keyboard",
  "chord-pads",
  "xypad",
  "adsr",
  "eq",
  "spatial-panner",
  "step-grid",
  "scope",
  "spectrum",
  "vectorscope",
  "loudness",
  "meter",
  "button",
  "curve",
  "canvas",
  "web-slot",
  "quality-badge",
  "network-status",
  "wavetable",
  "timeline",
  "waveform",
  "euclidean",
  "granular",
  "dynamics-history"
]);
export const WIDGET_CATALOG = Object.freeze([
  {
    "id": "slider",
    "mount": "mountCompactSlider",
    "kind": "parameter",
    "category": "control",
    "surfaceMethod": "slider",
    "description": "Horizontal Manifold House tinted compact slider with value readout"
  },
  {
    "id": "knob",
    "mount": "mountKnob",
    "kind": "parameter",
    "category": "control",
    "surfaceMethod": "knob",
    "description": "270° rotary potentiometer knob or 360° continuous rotary encoder (mode: 'encoder') with double-click reset and fine drag"
  },
  {
    "id": "fader",
    "mount": "mountFader",
    "kind": "parameter",
    "category": "control",
    "surfaceMethod": "fader",
    "description": "Vertical mixing console fader with dB scale and optional level meter"
  },
  {
    "id": "toggle",
    "mount": "mountToggle",
    "kind": "parameter",
    "category": "control",
    "surfaceMethod": "toggle",
    "description": "LED/switch/fill boolean toggle control"
  },
  {
    "id": "segmented",
    "mount": "mountSegmented",
    "kind": "parameter",
    "category": "control",
    "surfaceMethod": "segmented",
    "description": "Inline segmented button strip for discrete choices"
  },
  {
    "id": "radio",
    "mount": "mountRadio",
    "kind": "parameter",
    "category": "control",
    "surfaceMethod": "segmented",
    "description": "Exclusive discrete radio choice group"
  },
  {
    "id": "dropdown",
    "mount": "mountDropdown",
    "kind": "parameter",
    "category": "control",
    "surfaceMethod": "dropdown",
    "description": "Dropdown selector for discrete parameter options"
  },
  {
    "id": "number",
    "mount": "mountNumberBox",
    "kind": "parameter",
    "category": "control",
    "surfaceMethod": "numberbox",
    "description": "Draggable numeric value box with keyboard entry"
  },
  {
    "id": "donut",
    "mount": "mountDonut",
    "kind": "browser-canvas",
    "category": "looper",
    "surfaceMethod": null,
    "description": "Circular looper playhead and waveform ring in @shamanicarts/manifold/ui/looper (looper-only — never a core parameter widget; use knob with mode: 'encoder' for 360° rotary encoders)"
  },
  {
    "id": "button",
    "mount": "mountButton",
    "kind": "leaf",
    "category": "control",
    "surfaceMethod": "button",
    "description": "Momentary action or MIDI trigger button"
  },
  {
    "id": "tabs",
    "mount": "mountTabs",
    "kind": "container",
    "category": "layout",
    "surfaceMethod": "tabs",
    "description": "Tabbed multi-page container"
  },
  {
    "id": "meter",
    "mount": "mountMeter",
    "kind": "leaf",
    "category": "telemetry",
    "surfaceMethod": "meter",
    "description": "Level meter bar with peak hold"
  },
  {
    "id": "xypad",
    "mount": "mountXYPad",
    "kind": "leaf",
    "category": "control",
    "surfaceMethod": "xypad",
    "description": "2D XY modulation and morph pad bound to two parameters"
  },
  {
    "id": "filter-response",
    "mount": "mountFilterResponse",
    "kind": "leaf",
    "category": "dsp",
    "surfaceMethod": "filterResponse",
    "description": "Filter frequency magnitude response curve"
  },
  {
    "id": "keyboard",
    "mount": "mountKeyboard",
    "kind": "leaf",
    "category": "playable",
    "surfaceMethod": "keyboard",
    "description": "Playable piano keyboard with scale highlighting and QWERTY input"
  },
  {
    "id": "adsr",
    "mount": "mountAdsr",
    "kind": "leaf",
    "category": "synth",
    "surfaceMethod": "adsr",
    "description": "Interactive draggable ADSR envelope curve bound to 4 parameters"
  },
  {
    "id": "eq",
    "mount": "mountEq",
    "kind": "leaf",
    "category": "dsp",
    "surfaceMethod": "eq",
    "description": "Parametric multi-band EQ frequency curve with draggable handles"
  },
  {
    "id": "curve",
    "mount": "mountCurve",
    "kind": "leaf",
    "category": "dsp",
    "surfaceMethod": "curve",
    "description": "Generic reactive curve display for waveshapers, LFOs, or responses"
  },
  {
    "id": "step-grid",
    "mount": "mountStepGrid",
    "kind": "leaf",
    "category": "sequencer",
    "surfaceMethod": "stepGrid",
    "description": "Multi-row step sequencer pattern grid"
  },
  {
    "id": "spectrum",
    "mount": "mountSpectrum",
    "kind": "leaf",
    "category": "telemetry",
    "surfaceMethod": "spectrum",
    "description": "Live FFT spectrum analyzer"
  },
  {
    "id": "vectorscope",
    "mount": "mountVectorscope",
    "kind": "leaf",
    "category": "telemetry",
    "surfaceMethod": "vectorscope",
    "description": "Stereo Lissajous phase vectorscope and correlation meter"
  },
  {
    "id": "spatial-panner",
    "mount": "mountSpatialPanner",
    "kind": "leaf",
    "category": "spatial",
    "surfaceMethod": "spatialPanner",
    "description": "3D Ambisonics and stereo azimuth/elevation/distance radar panner"
  },
  {
    "id": "scope",
    "mount": "mountOscilloscope",
    "kind": "leaf",
    "category": "telemetry",
    "surfaceMethod": "scope",
    "description": "Live time-domain audio oscilloscope"
  },
  {
    "id": "loudness",
    "mount": "mountLoudnessMeter",
    "kind": "leaf",
    "category": "telemetry",
    "surfaceMethod": "loudness",
    "description": "EBU R128 / ITU-R BS.1770 LUFS momentary/short-term/integrated loudness meter"
  },
  {
    "id": "wavetable",
    "mount": "mountWavetableView",
    "kind": "leaf",
    "category": "synth",
    "surfaceMethod": "wavetable",
    "description": "3D stacked morphing wavetable oscillator display with interactive morph drag"
  },
  {
    "id": "timeline",
    "mount": "mountTimeline",
    "kind": "leaf",
    "category": "daw",
    "surfaceMethod": "timeline",
    "description": "Multi-track arrangement loop bar with bar ruler, loop brace, clips, playhead, and M/S/R"
  },
  {
    "id": "waveform",
    "mount": "mountWaveform",
    "kind": "leaf",
    "category": "looper",
    "surfaceMethod": "waveform",
    "description": "Audio buffer and loop capture waveform display with playhead and seek (@shamanicarts/manifold/ui/looper)"
  },
  {
    "id": "euclidean",
    "mount": "mountEuclidean",
    "kind": "leaf",
    "category": "sequencer",
    "surfaceMethod": "euclidean",
    "description": "Concentric polar Euclidean rhythm rings bound to steps, pulses, and rotation"
  },
  {
    "id": "granular",
    "mount": "mountGranularView",
    "kind": "leaf",
    "category": "synth",
    "surfaceMethod": "granular",
    "description": "Granular cloud visualizer over waveform with position, spray, size, and region drag"
  },
  {
    "id": "dynamics-history",
    "mount": "mountDynamicsHistory",
    "kind": "leaf",
    "category": "telemetry",
    "surfaceMethod": "dynamicsHistory",
    "description": "Rolling input/output level and gain-reduction trace bound to live threshold and analysis"
  },
  {
    "id": "mseg",
    "mount": "mountMseg",
    "kind": "browser-canvas",
    "category": "synth",
    "surfaceMethod": null,
    "description": "Browser-canvas multi-segment breakpoint envelope editor with curve bends"
  },
  {
    "id": "harmonic-editor",
    "mount": "mountHarmonicEditor",
    "kind": "browser-canvas",
    "category": "synth",
    "surfaceMethod": null,
    "description": "Browser-canvas additive harmonic partial amplitude bar editor"
  },
  {
    "id": "sample-slicer",
    "mount": "mountSampleSlicer",
    "kind": "browser-canvas",
    "category": "sampler",
    "surfaceMethod": null,
    "description": "Browser-canvas beat-sliced sample waveform with slice markers and transient triggers"
  },
  {
    "id": "keyzone-map",
    "mount": "mountKeyzoneMap",
    "kind": "browser-canvas",
    "category": "sampler",
    "surfaceMethod": null,
    "description": "Browser-canvas multisample MIDI key and velocity zone mapping grid"
  },
  {
    "id": "piano-roll",
    "mount": "mountPianoRoll",
    "kind": "browser-canvas",
    "category": "sequencer",
    "surfaceMethod": null,
    "description": "Browser-canvas MIDI note lane editor with bar grid and velocity stems"
  },
  {
    "id": "patchbay",
    "mount": "mountPatchbay",
    "kind": "browser-canvas",
    "category": "modular",
    "surfaceMethod": null,
    "description": "Browser-canvas modular CV and audio jack-and-cable routing patchbay"
  },
  {
    "id": "pie-dial",
    "mount": "mountPieDial",
    "kind": "browser-canvas",
    "category": "modulation",
    "surfaceMethod": null,
    "description": "Compact frameless circular modulation depth pie dial with unipolar, bipolar, stereo, and aux states"
  },
  {
    "id": "chord-pads",
    "mount": "mountChordPads",
    "kind": "composed",
    "category": "playable",
    "surfaceMethod": "chordPads",
    "description": "Diatonic chord pads with QWERTY Q-U hotkeys and Roman numeral voicing badges"
  },
  {
    "id": "performance-deck",
    "mount": "mountPerformanceDeck",
    "kind": "composed",
    "category": "playable",
    "surfaceMethod": "performanceDeck",
    "description": "Tabbed Chord Pads and Playable Keyboard performance deck"
  },
  {
    "id": "channel-strip",
    "mount": "mountChannelStrip",
    "kind": "composed",
    "category": "mixing",
    "surfaceMethod": "channelStrip",
    "description": "DAW channel strip with gain, pan, mute/solo, and meter"
  },
  {
    "id": "transport-bar",
    "mount": "mountTransportBar",
    "kind": "composed",
    "category": "daw",
    "surfaceMethod": "transportBar",
    "description": "Transport play/stop/record/loop bar with BPM and bar readout"
  },
  {
    "id": "drum-rack",
    "mount": "mountDrumRack",
    "kind": "composed",
    "category": "playable",
    "surfaceMethod": "drumPads",
    "description": "4x4 playable drum rack pads"
  },
  {
    "id": "pad-grid",
    "mount": "mountPadGrid",
    "kind": "composed",
    "category": "playable",
    "surfaceMethod": "drumPads",
    "description": "Playable MIDI trigger pad grid"
  },
  {
    "id": "lfo",
    "mount": "mountLfo",
    "kind": "composed",
    "category": "modulation",
    "surfaceMethod": "lfoView",
    "description": "LFO waveshape preview with rate, depth, and shape controls"
  },
  {
    "id": "transfer-plot",
    "mount": "mountTransferPlot",
    "kind": "composed",
    "category": "dsp",
    "surfaceMethod": "transferPlot",
    "description": "Transfer function Bode or RT60 response plot"
  },
  {
    "id": "mod-matrix",
    "mount": "mountModMatrix",
    "kind": "composed",
    "category": "modulation",
    "surfaceMethod": "modMatrix",
    "description": "Modulation source-to-target depth routing matrix"
  },
  {
    "id": "clip-launcher",
    "mount": "mountClipLauncher",
    "kind": "composed",
    "category": "daw",
    "surfaceMethod": "clipLauncher",
    "description": "Track-by-scene clip and loop launcher grid"
  },
  {
    "id": "harmonic-grid",
    "mount": "mountHarmonicGrid",
    "kind": "composed",
    "category": "playable",
    "surfaceMethod": "harmonicGrid",
    "description": "Isomorphic scale-locked harmonic note pad grid"
  },
  {
    "id": "chain-rack",
    "mount": "mountChainRack",
    "kind": "composed",
    "category": "mixing",
    "surfaceMethod": "chainRack",
    "description": "Horizontal signal-chain module strip with bypass toggles"
  },
  {
    "id": "automation-curve",
    "mount": "mountAutomationCurve",
    "kind": "composed",
    "category": "sequencer",
    "surfaceMethod": "automationCurve",
    "description": "Timed parameter automation breakpoint curve"
  },
  {
    "id": "preset-bar",
    "mount": "mountPresetBar",
    "kind": "shell",
    "category": "shell",
    "surfaceMethod": null,
    "description": "Host header preset selector and A/B compare bar"
  },
  {
    "id": "project-view",
    "mount": "mountProjectView",
    "kind": "shell",
    "category": "shell",
    "surfaceMethod": null,
    "description": "Portable compositional project renderer (1:1 twin of native PluginView)"
  },
  {
    "id": "device-view",
    "mount": "mountDeviceView",
    "kind": "shell",
    "category": "shell",
    "surfaceMethod": null,
    "description": "Device-bound portable renderer with preset bar"
  },
  {
    "id": "control-panel",
    "mount": "mountControlPanel",
    "kind": "shell",
    "category": "shell",
    "surfaceMethod": null,
    "description": "Host auto-generated control panel wrapper"
  },
  {
    "id": "settings-panel",
    "mount": "mountSettingsPanel",
    "kind": "shell",
    "category": "shell",
    "surfaceMethod": null,
    "description": "Host modal/settings form panel wrapper"
  },
  {
    "id": "audition-bar",
    "mount": "mountAuditionBar",
    "kind": "shell",
    "category": "shell",
    "surfaceMethod": null,
    "description": "Workbench audio audition test source bar"
  },
  {
    "id": "browser",
    "mount": "mountBrowser",
    "kind": "shell",
    "category": "shell",
    "surfaceMethod": null,
    "description": "Host file/sample/preset media browser shell"
  },
  {
    "id": "grid-surface",
    "mount": "mountGridSurface",
    "kind": "shell",
    "category": "shell",
    "surfaceMethod": null,
    "description": "Host draggable freeform tile layout shell"
  },
  {
    "id": "rack",
    "mount": "mountRack",
    "kind": "shell",
    "category": "shell",
    "surfaceMethod": null,
    "description": "Host multi-device rack container shell"
  },
  {
    "id": "theme-switcher",
    "mount": "mountThemeSwitcher",
    "kind": "shell",
    "category": "shell",
    "surfaceMethod": null,
    "description": "Live-synced theme switcher dropdown bound to onThemeChange"
  },
  {
    "id": "value-cell",
    "mount": "mountValueCell",
    "kind": "parameter",
    "category": "controls",
    "surfaceMethod": "valueCell",
    "description": "Compact draggable and type-in value cell with label lip and modulation target support"
  },
  {
    "id": "step-selector",
    "mount": "mountStepSelector",
    "kind": "parameter",
    "category": "controls",
    "surfaceMethod": "stepSelector",
    "description": "Inline chevron choice stepper with themed viewport-clamped dropdown list"
  },
  {
    "id": "readout-field",
    "mount": "mountReadoutField",
    "kind": "parameter",
    "category": "controls",
    "surfaceMethod": "readoutField",
    "description": "Large typographic numeric readout field with drag, type-in, modulation bar, and optional dual-unit pair"
  },
  {
    "id": "floating-panel",
    "mount": "mountFloatingPanel",
    "kind": "shell",
    "category": "overlays",
    "surfaceMethod": null,
    "description": "Hovering glass or bevel control dock anchored over full-bleed graph canvases"
  },
  {
    "id": "category-picker",
    "mount": "mountCategoryPicker",
    "kind": "shell",
    "category": "overlays",
    "surfaceMethod": null,
    "description": "Two-column searchable categorized destination picker built on openPopover"
  },
  {
    "id": "spine-section",
    "mount": "mountSpineSection",
    "kind": "shell",
    "category": "layout",
    "surfaceMethod": null,
    "description": "Collapsible module section with rotated palette-scoped left spine and power toggle"
  },
  {
    "id": "tab-rail",
    "mount": "mountTabRail",
    "kind": "shell",
    "category": "layout",
    "surfaceMethod": null,
    "description": "Horizontal or vertical tab rail with live mini-canvas activity indicators"
  },
  {
    "id": "scroll-region",
    "mount": "mountScrollRegion",
    "kind": "container",
    "category": "layout",
    "surfaceMethod": "scrollRegion",
    "description": "Overflow scroll container with dynamic start and end edge fade masks"
  },
  {
    "id": "canvas",
    "mount": "mountManifoldCanvas",
    "kind": "leaf",
    "category": "graphics",
    "surfaceMethod": "canvas",
    "description": "Portable imperative 2D draw-command surface (egui::Painter native + HTML5 Canvas2D browser)"
  },
  {
    "id": "shader-surface",
    "mount": "mountShaderSurface",
    "kind": "browser-canvas",
    "category": "graphics",
    "surfaceMethod": null,
    "description": "GPU-accelerated visualization surface with automatic WebGPU -> WebGL2 -> Canvas2D fallback, plugin-wide GPU toggle, AudioTap/theme uniforms, FPS cap, visibility pause, and raw GPU escape hatch"
  }
]);
export const THEME_SPEC = Object.freeze({
  "manifold-slate": {
    "id": "manifold-slate",
    "rustEnum": "ManifoldSlate",
    "name": "Manifold Slate",
    "mode": "dark",
    "description": "Refined original Manifold slate chassis with paired tinted slider tracks and LED toggles.",
    "surfaces": {
      "canvas": "#0d121c",
      "panel": "#141b28",
      "panelAlt": "#101622",
      "well": "#0a0f18",
      "control": "#1c2536",
      "controlHover": "#243047",
      "controlActive": "#2c3b56",
      "border": "#253247",
      "borderStrong": "#364866",
      "grid": "#1c2638",
      "elevated": "#202633",
      "borderSubtle": "#1d2839"
    },
    "ink": {
      "text": "#e6edf6",
      "muted": "#8ea0b8",
      "dim": "#5e7089",
      "accentInk": "#09111a",
      "wellText": "#e6edf6",
      "wellMuted": "#8ea0b8",
      "inverse": "#0b0d10",
      "accentText": "#38bdf8",
      "wellAccent": "#38bdf8"
    },
    "accent": "#38bdf8",
    "accentAlt": "#a78bfa",
    "status": {
      "live": "#4ade80",
      "warn": "#fbbf24",
      "err": "#f87171"
    },
    "radii": {
      "card": 3,
      "control": 2,
      "well": 2
    },
    "spacing": {
      "gutter": 8,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "led",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#38bdf8",
        "bg": "#173047"
      },
      "cyan": {
        "colour": "#22d3ee",
        "bg": "#10313b"
      },
      "violet": {
        "colour": "#a78bfa",
        "bg": "#261e40"
      },
      "pink": {
        "colour": "#f472b6",
        "bg": "#38192c"
      },
      "amber": {
        "colour": "#fbbf24",
        "bg": "#36270e"
      },
      "green": {
        "colour": "#4ade80",
        "bg": "#143322"
      },
      "red": {
        "colour": "#f87171",
        "bg": "#38181b"
      }
    },
    "category": "studio",
    "glow": 0.22,
    "meter": {
      "low": "#4ade80",
      "mid": "#fbbf24",
      "hot": "#f87171"
    },
    "bands": {
      "low": "#f87171",
      "mid": "#4ade80",
      "high": "#22d3ee"
    }
  },
  "studio-charcoal": {
    "id": "studio-charcoal",
    "rustEnum": "StudioCharcoal",
    "name": "Studio Charcoal",
    "mode": "dark",
    "description": "Neutral matte charcoal DAW desk with recessed wells and warm amber active state.",
    "surfaces": {
      "canvas": "#19191b",
      "panel": "#232326",
      "panelAlt": "#1e1e21",
      "well": "#121214",
      "control": "#2e2e33",
      "controlHover": "#38383f",
      "controlActive": "#42424a",
      "border": "#34343a",
      "borderStrong": "#4a4a52",
      "grid": "#28282d",
      "elevated": "#2e2e31",
      "borderSubtle": "#2c2c31"
    },
    "ink": {
      "text": "#f0f0f3",
      "muted": "#9b9ba4",
      "dim": "#6c6c75",
      "accentInk": "#121214",
      "wellText": "#f0f0f3",
      "wellMuted": "#9b9ba4",
      "inverse": "#0b0d10",
      "accentText": "#f59e0b",
      "wellAccent": "#f59e0b"
    },
    "accent": "#f59e0b",
    "accentAlt": "#5b8ec9",
    "status": {
      "live": "#52a666",
      "warn": "#f59e0b",
      "err": "#d95757"
    },
    "radii": {
      "card": 3,
      "control": 2,
      "well": 2
    },
    "spacing": {
      "gutter": 6,
      "cardPad": 9,
      "controlGap": 5,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "recessed",
    "toggleStyle": "led",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#5b8ec9",
        "bg": "#121214"
      },
      "cyan": {
        "colour": "#47a3a3",
        "bg": "#121214"
      },
      "violet": {
        "colour": "#8f6ce0",
        "bg": "#121214"
      },
      "pink": {
        "colour": "#bf5e7e",
        "bg": "#121214"
      },
      "amber": {
        "colour": "#d99a32",
        "bg": "#121214"
      },
      "green": {
        "colour": "#5aa65b",
        "bg": "#121214"
      },
      "red": {
        "colour": "#d95757",
        "bg": "#121214"
      }
    },
    "category": "studio",
    "glow": 0.16,
    "meter": {
      "low": "#52a666",
      "mid": "#f59e0b",
      "hot": "#d95757"
    },
    "bands": {
      "low": "#d95757",
      "mid": "#5aa65b",
      "high": "#47a3a3"
    }
  },
  "eurorack": {
    "id": "eurorack",
    "rustEnum": "Eurorack",
    "name": "Eurorack Hardware",
    "mode": "dark",
    "description": "Tactile skeuomorphic pack: anodized faceplates, grooved fader caps, knurled dials, recessed LEDs.",
    "surfaces": {
      "canvas": "#1a1c20",
      "panel": "#282c33",
      "panelAlt": "#22252b",
      "well": "#121418",
      "control": "#363b45",
      "controlHover": "#434956",
      "controlActive": "#2a2e36",
      "border": "#49505e",
      "borderStrong": "#646d7e",
      "grid": "#21252b",
      "elevated": "#33373d",
      "borderSubtle": "#3a404b"
    },
    "ink": {
      "text": "#eef1f6",
      "muted": "#a4adb9",
      "dim": "#737c89",
      "accentInk": "#121417",
      "wellText": "#eef1f6",
      "wellMuted": "#a4adb9",
      "inverse": "#0b0d10",
      "accentText": "#ff8a2a",
      "wellAccent": "#ff8a2a"
    },
    "accent": "#ff8a2a",
    "accentAlt": "#3ec7b8",
    "status": {
      "live": "#4cd964",
      "warn": "#ffae2a",
      "err": "#ff4d4f"
    },
    "radii": {
      "card": 2,
      "control": 2,
      "well": 2
    },
    "spacing": {
      "gutter": 6,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 26
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "grooved",
    "toggleStyle": "led",
    "knobStyle": "hardware",
    "palette": {
      "blue": {
        "colour": "#5b8ec9",
        "bg": "#192a3d"
      },
      "cyan": {
        "colour": "#3fa7b8",
        "bg": "#122c33"
      },
      "violet": {
        "colour": "#8f6ce0",
        "bg": "#231b38"
      },
      "pink": {
        "colour": "#c95c82",
        "bg": "#331926"
      },
      "amber": {
        "colour": "#d99a32",
        "bg": "#302310"
      },
      "green": {
        "colour": "#52a666",
        "bg": "#152e1d"
      },
      "red": {
        "colour": "#d95757",
        "bg": "#331618"
      }
    },
    "category": "hardware",
    "glow": 0.24,
    "meter": {
      "low": "#4cd964",
      "mid": "#ffae2a",
      "hot": "#ff4d4f"
    },
    "bands": {
      "low": "#d95757",
      "mid": "#52a666",
      "high": "#3fa7b8"
    }
  },
  "daylight-lab": {
    "id": "daylight-lab",
    "rustEnum": "DaylightLab",
    "name": "Daylight Lab",
    "mode": "light",
    "description": "Warm industrial alabaster & stone instrument surface with crisp graphite ink and Rams accents.",
    "surfaces": {
      "canvas": "#e3dfd6",
      "panel": "#f4f1ea",
      "panelAlt": "#ece8df",
      "well": "#dbd6ca",
      "control": "#e6e2d8",
      "controlHover": "#dcd7cb",
      "controlActive": "#cfc9bc",
      "border": "#c4beb0",
      "borderStrong": "#9f9889",
      "grid": "#d3cec2",
      "elevated": "#f8f6f1",
      "borderSubtle": "#dad5ca"
    },
    "ink": {
      "text": "#1a1c20",
      "muted": "#575b63",
      "dim": "#7f838b",
      "accentInk": "#ffffff",
      "wellText": "#1a1c20",
      "wellMuted": "#575b63",
      "inverse": "#ffffff",
      "accentText": "#b53f24",
      "wellAccent": "#953722"
    },
    "accent": "#d94826",
    "accentAlt": "#2463a6",
    "status": {
      "live": "#267a48",
      "warn": "#c07a10",
      "err": "#c6362c"
    },
    "radii": {
      "card": 3,
      "control": 2,
      "well": 2
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "switch",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#669cd4",
        "bg": "#d6e1ec"
      },
      "cyan": {
        "colour": "#4fa8a5",
        "bg": "#d3e5e4"
      },
      "violet": {
        "colour": "#9977c7",
        "bg": "#e1daeb"
      },
      "pink": {
        "colour": "#d46c8e",
        "bg": "#ecd8df"
      },
      "amber": {
        "colour": "#dfa238",
        "bg": "#eee3cd"
      },
      "green": {
        "colour": "#55ab76",
        "bg": "#d4e6db"
      },
      "red": {
        "colour": "#db6558",
        "bg": "#eed8d5"
      }
    },
    "category": "studio",
    "glow": 0.06,
    "meter": {
      "low": "#267a48",
      "mid": "#c07a10",
      "hot": "#c6362c"
    },
    "bands": {
      "low": "#c6362c",
      "mid": "#267a48",
      "high": "#2463a6"
    }
  },
  "phosphor": {
    "id": "phosphor",
    "rustEnum": "Phosphor",
    "name": "Phosphor Terminal",
    "mode": "dark",
    "description": "Obsidian zero-radius technical deck with hairline grid dividers and high-contrast phosphor traces.",
    "surfaces": {
      "canvas": "#08090a",
      "panel": "#0e1012",
      "panelAlt": "#0a0c0e",
      "well": "#040506",
      "control": "#15191d",
      "controlHover": "#1d2329",
      "controlActive": "#262e36",
      "border": "#242c30",
      "borderStrong": "#3c4a52",
      "grid": "#171d20",
      "elevated": "#1a1c1e",
      "borderSubtle": "#1a1f23"
    },
    "ink": {
      "text": "#e8f0ec",
      "muted": "#7f9390",
      "dim": "#4d5d5b",
      "accentInk": "#060808",
      "wellText": "#e8f0ec",
      "wellMuted": "#7f9390",
      "inverse": "#0b0d10",
      "accentText": "#ffb000",
      "wellAccent": "#ffb000"
    },
    "accent": "#ffb000",
    "accentAlt": "#1ee6c2",
    "status": {
      "live": "#2ee67a",
      "warn": "#ffb000",
      "err": "#ff495c"
    },
    "radii": {
      "card": 0,
      "control": 0,
      "well": 0
    },
    "spacing": {
      "gutter": 5,
      "cardPad": 8,
      "controlGap": 5,
      "controlHeight": 23
    },
    "typography": {
      "ui": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "recessed",
    "toggleStyle": "led",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#26c6ff",
        "bg": "#050607"
      },
      "cyan": {
        "colour": "#1ee6c2",
        "bg": "#050607"
      },
      "violet": {
        "colour": "#b47cff",
        "bg": "#050607"
      },
      "pink": {
        "colour": "#ff5294",
        "bg": "#050607"
      },
      "amber": {
        "colour": "#ffb000",
        "bg": "#050607"
      },
      "green": {
        "colour": "#2ee67a",
        "bg": "#050607"
      },
      "red": {
        "colour": "#ff495c",
        "bg": "#050607"
      }
    },
    "category": "studio",
    "glow": 0.36,
    "meter": {
      "low": "#2ee67a",
      "mid": "#ffb000",
      "hot": "#ff495c"
    },
    "bands": {
      "low": "#ff495c",
      "mid": "#ffb000",
      "high": "#1ee6c2"
    }
  },
  "tokyo-night": {
    "id": "tokyo-night",
    "rustEnum": "TokyoNight",
    "name": "Tokyo Night",
    "category": "editor",
    "mode": "dark",
    "description": "Deep indigo night chassis with electric cobalt, violet and mint highlights.",
    "surfaces": {
      "canvas": "#16161e",
      "panel": "#1a1b26",
      "panelAlt": "#14151e",
      "elevated": "#282933",
      "well": "#101017",
      "control": "#24283b",
      "controlHover": "#2f354d",
      "controlActive": "#40455b",
      "border": "#2e344e",
      "borderSubtle": "#25293c",
      "borderStrong": "#414868",
      "grid": "#1f2335"
    },
    "ink": {
      "text": "#c0caf5",
      "muted": "#8c96bf",
      "dim": "#5f6994",
      "accentInk": "#0f111a",
      "wellText": "#c0caf5",
      "wellMuted": "#8c96bf",
      "inverse": "#111318",
      "accentText": "#7aa2f7",
      "wellAccent": "#7aa2f7"
    },
    "accent": "#7aa2f7",
    "accentAlt": "#bb9af7",
    "status": {
      "live": "#9ece6a",
      "warn": "#ff9e64",
      "err": "#f7768e"
    },
    "glow": 0.24,
    "meter": {
      "low": "#9ece6a",
      "mid": "#ff9e64",
      "hot": "#f7768e"
    },
    "bands": {
      "low": "#f7768e",
      "mid": "#9ece6a",
      "high": "#7dcfff"
    },
    "radii": {
      "card": 3,
      "control": 2,
      "well": 2
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "led",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#7aa2f7",
        "bg": "#242c42"
      },
      "cyan": {
        "colour": "#7dcfff",
        "bg": "#253443"
      },
      "violet": {
        "colour": "#bb9af7",
        "bg": "#302a42"
      },
      "pink": {
        "colour": "#ff75a0",
        "bg": "#3d2331"
      },
      "amber": {
        "colour": "#ff9e64",
        "bg": "#3d2b26"
      },
      "green": {
        "colour": "#9ece6a",
        "bg": "#2b3427"
      },
      "red": {
        "colour": "#f7768e",
        "bg": "#3c232e"
      }
    }
  },
  "synthwave": {
    "id": "synthwave",
    "rustEnum": "Synthwave",
    "name": "Synthwave 84",
    "category": "editor",
    "mode": "dark",
    "description": "Outrun plum night, neon pink and laser cyan with warm cream silkscreen.",
    "surfaces": {
      "canvas": "#20182b",
      "panel": "#2b213a",
      "panelAlt": "#241b2f",
      "elevated": "#382e46",
      "well": "#181122",
      "control": "#36294a",
      "controlHover": "#45355e",
      "controlActive": "#54456b",
      "border": "#493968",
      "borderSubtle": "#3c2e53",
      "borderStrong": "#6d5499",
      "grid": "#312545"
    },
    "ink": {
      "text": "#f4eee4",
      "muted": "#b8accf",
      "dim": "#7f72a3",
      "accentInk": "#181122",
      "wellText": "#f4eee4",
      "wellMuted": "#b8accf",
      "inverse": "#111318",
      "accentText": "#ff7edb",
      "wellAccent": "#ff7edb"
    },
    "accent": "#ff7edb",
    "accentAlt": "#36f9f6",
    "status": {
      "live": "#72f1b8",
      "warn": "#fede5d",
      "err": "#fe4450"
    },
    "glow": 0.42,
    "meter": {
      "low": "#72f1b8",
      "mid": "#fede5d",
      "hot": "#fe4450"
    },
    "bands": {
      "low": "#fe4450",
      "mid": "#fede5d",
      "high": "#36f9f6"
    },
    "radii": {
      "card": 3,
      "control": 2,
      "well": 2
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "led",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#6e8efb",
        "bg": "#28294b"
      },
      "cyan": {
        "colour": "#36f9f6",
        "bg": "#1e3d4a"
      },
      "violet": {
        "colour": "#c084fc",
        "bg": "#38274b"
      },
      "pink": {
        "colour": "#ff7edb",
        "bg": "#442645"
      },
      "amber": {
        "colour": "#fede5d",
        "bg": "#44382d"
      },
      "green": {
        "colour": "#72f1b8",
        "bg": "#293c3f"
      },
      "red": {
        "colour": "#fe4450",
        "bg": "#441b2b"
      }
    }
  },
  "dracula": {
    "id": "dracula",
    "rustEnum": "Dracula",
    "name": "Dracula",
    "category": "editor",
    "mode": "dark",
    "description": "Twilight slate-plum chassis with orchid pink, purple and mint signals.",
    "surfaces": {
      "canvas": "#21222c",
      "panel": "#282a36",
      "panelAlt": "#232530",
      "elevated": "#353742",
      "well": "#191a21",
      "control": "#343746",
      "controlHover": "#414558",
      "controlActive": "#505465",
      "border": "#44475a",
      "borderSubtle": "#373a4a",
      "borderStrong": "#6272a4",
      "grid": "#2f3241"
    },
    "ink": {
      "text": "#f8f8f2",
      "muted": "#b2bad6",
      "dim": "#7282b5",
      "accentInk": "#191a21",
      "wellText": "#f8f8f2",
      "wellMuted": "#b2bad6",
      "inverse": "#111318",
      "accentText": "#ff79c6",
      "wellAccent": "#ff79c6"
    },
    "accent": "#ff79c6",
    "accentAlt": "#bd93f9",
    "status": {
      "live": "#50fa7b",
      "warn": "#ffb86c",
      "err": "#ff5555"
    },
    "glow": 0.28,
    "meter": {
      "low": "#50fa7b",
      "mid": "#ffb86c",
      "hot": "#ff5555"
    },
    "bands": {
      "low": "#ff5555",
      "mid": "#50fa7b",
      "high": "#8be9fd"
    },
    "radii": {
      "card": 3,
      "control": 2,
      "well": 2
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "led",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#7c93d6",
        "bg": "#2c3143"
      },
      "cyan": {
        "colour": "#8be9fd",
        "bg": "#2f414b"
      },
      "violet": {
        "colour": "#bd93f9",
        "bg": "#38314a"
      },
      "pink": {
        "colour": "#ff79c6",
        "bg": "#452c40"
      },
      "amber": {
        "colour": "#f1fa8c",
        "bg": "#424535"
      },
      "green": {
        "colour": "#50fa7b",
        "bg": "#234532"
      },
      "red": {
        "colour": "#ff5555",
        "bg": "#45252b"
      }
    }
  },
  "monokai": {
    "id": "monokai",
    "rustEnum": "Monokai",
    "name": "Monokai",
    "category": "editor",
    "mode": "dark",
    "description": "Warm olive-charcoal darkroom with laser magenta, acid lime and cyan.",
    "surfaces": {
      "canvas": "#1e1f1a",
      "panel": "#272822",
      "panelAlt": "#22231e",
      "elevated": "#34352f",
      "well": "#171814",
      "control": "#33352c",
      "controlHover": "#404237",
      "controlActive": "#4f5147",
      "border": "#46483c",
      "borderSubtle": "#383a30",
      "borderStrong": "#656856",
      "grid": "#2e3028"
    },
    "ink": {
      "text": "#f8f8f2",
      "muted": "#b5b3a2",
      "dim": "#85826f",
      "accentInk": "#ffffff",
      "wellText": "#f8f8f2",
      "wellMuted": "#b5b3a2",
      "inverse": "#111318",
      "accentText": "#f86199",
      "wellAccent": "#f93b80"
    },
    "accent": "#f92672",
    "accentAlt": "#a6e22e",
    "status": {
      "live": "#a6e22e",
      "warn": "#e6db74",
      "err": "#f92672"
    },
    "glow": 0.25,
    "meter": {
      "low": "#a6e22e",
      "mid": "#e6db74",
      "hot": "#f92672"
    },
    "bands": {
      "low": "#f92672",
      "mid": "#a6e22e",
      "high": "#66d9ef"
    },
    "radii": {
      "card": 2,
      "control": 2,
      "well": 2
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "led",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#66d9ef",
        "bg": "#263d3e"
      },
      "cyan": {
        "colour": "#66d9ef",
        "bg": "#263d3e"
      },
      "violet": {
        "colour": "#ae81ff",
        "bg": "#342c41"
      },
      "pink": {
        "colour": "#f92672",
        "bg": "#421b26"
      },
      "amber": {
        "colour": "#e6db74",
        "bg": "#3e3d26"
      },
      "green": {
        "colour": "#a6e22e",
        "bg": "#323e19"
      },
      "red": {
        "colour": "#ff5c8a",
        "bg": "#43252a"
      }
    }
  },
  "gruvbox": {
    "id": "gruvbox",
    "rustEnum": "Gruvbox",
    "name": "Gruvbox Dark",
    "category": "editor",
    "mode": "dark",
    "description": "Warm retro charcoal and parchment ink with burnt orange, gold and olive.",
    "surfaces": {
      "canvas": "#1d2021",
      "panel": "#282828",
      "panelAlt": "#232323",
      "elevated": "#353535",
      "well": "#17191a",
      "control": "#3c3836",
      "controlHover": "#504945",
      "controlActive": "#5e5854",
      "border": "#504945",
      "borderSubtle": "#3e3a38",
      "borderStrong": "#665c54",
      "grid": "#32302f"
    },
    "ink": {
      "text": "#ebdbb2",
      "muted": "#c2b397",
      "dim": "#928374",
      "accentInk": "#1d2021",
      "wellText": "#ebdbb2",
      "wellMuted": "#c2b397",
      "inverse": "#111318",
      "accentText": "#fe8019",
      "wellAccent": "#fe8019"
    },
    "accent": "#fe8019",
    "accentAlt": "#8ec07c",
    "status": {
      "live": "#b8bb26",
      "warn": "#fabd2f",
      "err": "#fb4934"
    },
    "glow": 0.2,
    "meter": {
      "low": "#b8bb26",
      "mid": "#fabd2f",
      "hot": "#fb4934"
    },
    "bands": {
      "low": "#fb4934",
      "mid": "#b8bb26",
      "high": "#83a598"
    },
    "radii": {
      "card": 2,
      "control": 2,
      "well": 2
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "led",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#83a598",
        "bg": "#2c3432"
      },
      "cyan": {
        "colour": "#8ec07c",
        "bg": "#2e392d"
      },
      "violet": {
        "colour": "#d3869b",
        "bg": "#3b2e33"
      },
      "pink": {
        "colour": "#d3869b",
        "bg": "#3b2e33"
      },
      "amber": {
        "colour": "#fabd2f",
        "bg": "#42381e"
      },
      "green": {
        "colour": "#b8bb26",
        "bg": "#36381c"
      },
      "red": {
        "colour": "#fb4934",
        "bg": "#42221f"
      }
    }
  },
  "nord": {
    "id": "nord",
    "rustEnum": "Nord",
    "name": "Nord",
    "category": "editor",
    "mode": "dark",
    "description": "Calm arctic blue-grey desk with frost cyan, aurora gold and sage.",
    "surfaces": {
      "canvas": "#242933",
      "panel": "#2e3440",
      "panelAlt": "#292e39",
      "elevated": "#3b404b",
      "well": "#1e222a",
      "control": "#3b4252",
      "controlHover": "#434c5e",
      "controlActive": "#525a6b",
      "border": "#434c5e",
      "borderSubtle": "#3a4151",
      "borderStrong": "#5b677f",
      "grid": "#343b49"
    },
    "ink": {
      "text": "#eceff4",
      "muted": "#bcc7d9",
      "dim": "#8290ab",
      "accentInk": "#1e222a",
      "wellText": "#eceff4",
      "wellMuted": "#bcc7d9",
      "inverse": "#111318",
      "accentText": "#88c0d0",
      "wellAccent": "#88c0d0"
    },
    "accent": "#88c0d0",
    "accentAlt": "#81a1c1",
    "status": {
      "live": "#a3be8c",
      "warn": "#ebcb8b",
      "err": "#bf616a"
    },
    "glow": 0.16,
    "meter": {
      "low": "#a3be8c",
      "mid": "#ebcb8b",
      "hot": "#bf616a"
    },
    "bands": {
      "low": "#bf616a",
      "mid": "#a3be8c",
      "high": "#88c0d0"
    },
    "radii": {
      "card": 3,
      "control": 2,
      "well": 2
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "led",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#81a1c1",
        "bg": "#313a47"
      },
      "cyan": {
        "colour": "#88c0d0",
        "bg": "#32404a"
      },
      "violet": {
        "colour": "#b48ead",
        "bg": "#3b3743"
      },
      "pink": {
        "colour": "#d08770",
        "bg": "#403537"
      },
      "amber": {
        "colour": "#ebcb8b",
        "bg": "#45423c"
      },
      "green": {
        "colour": "#a3be8c",
        "bg": "#37403d"
      },
      "red": {
        "colour": "#bf616a",
        "bg": "#3d2e36"
      }
    }
  },
  "cyberpunk": {
    "id": "cyberpunk",
    "rustEnum": "Cyberpunk",
    "name": "Cyberpunk",
    "category": "editor",
    "mode": "dark",
    "description": "Pitch midnight blue with hyper-saturated magenta, acid mint and cyan.",
    "surfaces": {
      "canvas": "#05051b",
      "panel": "#0a0a2a",
      "panelAlt": "#070722",
      "elevated": "#191937",
      "well": "#030312",
      "control": "#141442",
      "controlHover": "#1d1d59",
      "controlActive": "#2f2f66",
      "border": "#27276b",
      "borderSubtle": "#1a1a4e",
      "borderStrong": "#4848a8",
      "grid": "#12123c"
    },
    "ink": {
      "text": "#0fff95",
      "muted": "#95a3f0",
      "dim": "#6670b8",
      "accentInk": "#05051b",
      "wellText": "#0fff95",
      "wellMuted": "#95a3f0",
      "inverse": "#111318",
      "accentText": "#ff00ff",
      "wellAccent": "#ff00ff"
    },
    "accent": "#ff00ff",
    "accentAlt": "#00ffff",
    "status": {
      "live": "#0fff95",
      "warn": "#ffd700",
      "err": "#ff3b6b"
    },
    "glow": 0.48,
    "meter": {
      "low": "#0fff95",
      "mid": "#ffd700",
      "hot": "#ff3b6b"
    },
    "bands": {
      "low": "#ff00ff",
      "mid": "#0fff95",
      "high": "#00ffff"
    },
    "radii": {
      "card": 0,
      "control": 0,
      "well": 0
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "led",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#6495ed",
        "bg": "#151f3c"
      },
      "cyan": {
        "colour": "#00ffff",
        "bg": "#02333f"
      },
      "violet": {
        "colour": "#b967ff",
        "bg": "#26163f"
      },
      "pink": {
        "colour": "#ff00ff",
        "bg": "#33023f"
      },
      "amber": {
        "colour": "#ffd700",
        "bg": "#332b0f"
      },
      "green": {
        "colour": "#0fff95",
        "bg": "#05332b"
      },
      "red": {
        "colour": "#ff3b6b",
        "bg": "#330e23"
      }
    }
  },
  "solarized-dark": {
    "id": "solarized-dark",
    "rustEnum": "SolarizedDark",
    "name": "Solarized Dark",
    "category": "editor",
    "mode": "dark",
    "description": "Precision deep petrol-teal chassis with cobalt, cyan and golden ochre.",
    "surfaces": {
      "canvas": "#00212b",
      "panel": "#002b36",
      "panelAlt": "#073642",
      "elevated": "#0f3842",
      "well": "#001a22",
      "control": "#0b3c49",
      "controlHover": "#124a59",
      "controlActive": "#255866",
      "border": "#184e5c",
      "borderSubtle": "#0d3e4b",
      "borderStrong": "#2c6878",
      "grid": "#08333e"
    },
    "ink": {
      "text": "#c4d2d2",
      "muted": "#89a0a6",
      "dim": "#657b83",
      "accentInk": "#001a22",
      "wellText": "#c4d2d2",
      "wellMuted": "#89a0a6",
      "inverse": "#ffffff",
      "accentText": "#36a69e",
      "wellAccent": "#2aa198"
    },
    "accent": "#2aa198",
    "accentAlt": "#268bd2",
    "status": {
      "live": "#859900",
      "warn": "#b58900",
      "err": "#dc322f"
    },
    "glow": 0.16,
    "meter": {
      "low": "#859900",
      "mid": "#b58900",
      "hot": "#dc322f"
    },
    "bands": {
      "low": "#dc322f",
      "mid": "#859900",
      "high": "#2aa198"
    },
    "radii": {
      "card": 2,
      "control": 2,
      "well": 2
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "led",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#268bd2",
        "bg": "#072f43"
      },
      "cyan": {
        "colour": "#2aa198",
        "bg": "#083438"
      },
      "violet": {
        "colour": "#6c71c4",
        "bg": "#152b41"
      },
      "pink": {
        "colour": "#d33682",
        "bg": "#281f34"
      },
      "amber": {
        "colour": "#b58900",
        "bg": "#222f1c"
      },
      "green": {
        "colour": "#859900",
        "bg": "#19321c"
      },
      "red": {
        "colour": "#dc322f",
        "bg": "#2a1f24"
      }
    }
  },
  "solarized-light": {
    "id": "solarized-light",
    "rustEnum": "SolarizedLight",
    "name": "Solarized Light",
    "category": "editor",
    "mode": "light",
    "description": "Warm sunlit cream parchment with low-glare slate ink and cobalt/teal accents.",
    "surfaces": {
      "canvas": "#eee8d5",
      "panel": "#fdf6e3",
      "panelAlt": "#f5eedb",
      "elevated": "#fefaef",
      "well": "#e5dfc9",
      "control": "#eae3ce",
      "controlHover": "#e0d9c2",
      "controlActive": "#cec8b2",
      "border": "#d2cab2",
      "borderSubtle": "#e5dec8",
      "borderStrong": "#a9a087",
      "grid": "#ddd6c0"
    },
    "ink": {
      "text": "#2e4046",
      "muted": "#52676e",
      "dim": "#758a90",
      "accentInk": "#ffffff",
      "wellText": "#2e4046",
      "wellMuted": "#4d6167",
      "inverse": "#ffffff",
      "accentText": "#216fa6",
      "wellAccent": "#1e5e8c"
    },
    "accent": "#268bd2",
    "accentAlt": "#2aa198",
    "status": {
      "live": "#5f7300",
      "warn": "#a17600",
      "err": "#c92a27"
    },
    "glow": 0.08,
    "meter": {
      "low": "#5f7300",
      "mid": "#a17600",
      "hot": "#c92a27"
    },
    "bands": {
      "low": "#c92a27",
      "mid": "#5f7300",
      "high": "#268bd2"
    },
    "radii": {
      "card": 3,
      "control": 2,
      "well": 2
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "switch",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#268bd2",
        "bg": "#cbd5cf"
      },
      "cyan": {
        "colour": "#2aa198",
        "bg": "#cbd8c5"
      },
      "violet": {
        "colour": "#6c71c4",
        "bg": "#d6d1cc"
      },
      "pink": {
        "colour": "#d33682",
        "bg": "#e6c7c2"
      },
      "amber": {
        "colour": "#b58900",
        "bg": "#e2d5ad"
      },
      "green": {
        "colour": "#6b8000",
        "bg": "#d6d3ad"
      },
      "red": {
        "colour": "#dc322f",
        "bg": "#e8c7b5"
      }
    }
  },
  "palenight": {
    "id": "palenight",
    "rustEnum": "Palenight",
    "name": "Palenight",
    "category": "editor",
    "mode": "dark",
    "description": "Velvety midnight indigo with orchid violet, ice cyan and honey gold.",
    "surfaces": {
      "canvas": "#212433",
      "panel": "#292d3e",
      "panelAlt": "#242838",
      "elevated": "#363a4a",
      "well": "#1a1d2a",
      "control": "#34394f",
      "controlHover": "#414761",
      "controlActive": "#50566e",
      "border": "#434a66",
      "borderSubtle": "#373d54",
      "borderStrong": "#5b6487",
      "grid": "#2f3448"
    },
    "ink": {
      "text": "#d6dcfa",
      "muted": "#9ea7cc",
      "dim": "#737ca3",
      "accentInk": "#1a1d2a",
      "wellText": "#d6dcfa",
      "wellMuted": "#9ea7cc",
      "inverse": "#111318",
      "accentText": "#c792ea",
      "wellAccent": "#c792ea"
    },
    "accent": "#c792ea",
    "accentAlt": "#89ddff",
    "status": {
      "live": "#c3e88d",
      "warn": "#ffcb6b",
      "err": "#f07178"
    },
    "glow": 0.24,
    "meter": {
      "low": "#c3e88d",
      "mid": "#ffcb6b",
      "hot": "#f07178"
    },
    "bands": {
      "low": "#f07178",
      "mid": "#c3e88d",
      "high": "#89ddff"
    },
    "radii": {
      "card": 4,
      "control": 3,
      "well": 3
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "led",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#82aaff",
        "bg": "#2e3852"
      },
      "cyan": {
        "colour": "#89ddff",
        "bg": "#2f4152"
      },
      "violet": {
        "colour": "#c792ea",
        "bg": "#3b334e"
      },
      "pink": {
        "colour": "#f07178",
        "bg": "#432d39"
      },
      "amber": {
        "colour": "#ffcb6b",
        "bg": "#463e36"
      },
      "green": {
        "colour": "#c3e88d",
        "bg": "#3a443d"
      },
      "red": {
        "colour": "#ff5370",
        "bg": "#462737"
      }
    }
  },
  "one-dark-pro": {
    "id": "one-dark-pro",
    "rustEnum": "OneDarkPro",
    "name": "One Dark Pro",
    "category": "editor",
    "mode": "dark",
    "description": "Signature cool slate with vivid sky blue, orchid violet and warm sand.",
    "surfaces": {
      "canvas": "#21252b",
      "panel": "#282c34",
      "panelAlt": "#242830",
      "elevated": "#353940",
      "well": "#1b1f24",
      "control": "#333842",
      "controlHover": "#3e4451",
      "controlActive": "#4d535f",
      "border": "#3e4451",
      "borderSubtle": "#343944",
      "borderStrong": "#5c6370",
      "grid": "#2f343e"
    },
    "ink": {
      "text": "#dcdfe4",
      "muted": "#a5adbc",
      "dim": "#78808f",
      "accentInk": "#1b1f24",
      "wellText": "#dcdfe4",
      "wellMuted": "#a5adbc",
      "inverse": "#111318",
      "accentText": "#61afef",
      "wellAccent": "#61afef"
    },
    "accent": "#61afef",
    "accentAlt": "#c678dd",
    "status": {
      "live": "#98c379",
      "warn": "#e5c07b",
      "err": "#e06c75"
    },
    "glow": 0.2,
    "meter": {
      "low": "#98c379",
      "mid": "#e5c07b",
      "hot": "#e06c75"
    },
    "bands": {
      "low": "#e06c75",
      "mid": "#98c379",
      "high": "#61afef"
    },
    "radii": {
      "card": 3,
      "control": 2,
      "well": 2
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "led",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#61afef",
        "bg": "#283a4b"
      },
      "cyan": {
        "colour": "#56b6c2",
        "bg": "#263c42"
      },
      "violet": {
        "colour": "#c678dd",
        "bg": "#3b3047"
      },
      "pink": {
        "colour": "#e06c75",
        "bg": "#402e33"
      },
      "amber": {
        "colour": "#e5c07b",
        "bg": "#413e35"
      },
      "green": {
        "colour": "#98c379",
        "bg": "#333e34"
      },
      "red": {
        "colour": "#e06c75",
        "bg": "#402e33"
      }
    }
  },
  "kanagawa": {
    "id": "kanagawa",
    "rustEnum": "Kanagawa",
    "name": "Kanagawa",
    "category": "editor",
    "mode": "dark",
    "description": "Hokusai woodblock sumi ink, warm rice paper text, wave blue and carp gold.",
    "surfaces": {
      "canvas": "#16161d",
      "panel": "#1f1f28",
      "panelAlt": "#1a1a22",
      "elevated": "#2c2c35",
      "well": "#121218",
      "control": "#2a2a37",
      "controlHover": "#363646",
      "controlActive": "#464655",
      "border": "#363646",
      "borderSubtle": "#2c2c39",
      "borderStrong": "#54546d",
      "grid": "#252530"
    },
    "ink": {
      "text": "#dcd7ba",
      "muted": "#aba68f",
      "dim": "#7d7a6c",
      "accentInk": "#16161d",
      "wellText": "#dcd7ba",
      "wellMuted": "#aba68f",
      "inverse": "#111318",
      "accentText": "#e6c384",
      "wellAccent": "#e6c384"
    },
    "accent": "#e6c384",
    "accentAlt": "#7e9cd8",
    "status": {
      "live": "#98bb6c",
      "warn": "#ffa066",
      "err": "#e46876"
    },
    "glow": 0.18,
    "meter": {
      "low": "#98bb6c",
      "mid": "#ffa066",
      "hot": "#e46876"
    },
    "bands": {
      "low": "#e46876",
      "mid": "#98bb6c",
      "high": "#7fb4ca"
    },
    "radii": {
      "card": 3,
      "control": 2,
      "well": 2
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "led",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#7e9cd8",
        "bg": "#272c3c"
      },
      "cyan": {
        "colour": "#7fb4ca",
        "bg": "#27313a"
      },
      "violet": {
        "colour": "#957fb8",
        "bg": "#2b2736"
      },
      "pink": {
        "colour": "#d27e99",
        "bg": "#362731"
      },
      "amber": {
        "colour": "#e6c384",
        "bg": "#3a342d"
      },
      "green": {
        "colour": "#98bb6c",
        "bg": "#2b3228"
      },
      "red": {
        "colour": "#e46876",
        "bg": "#3a222a"
      }
    }
  },
  "rose-pine": {
    "id": "rose-pine",
    "rustEnum": "RosePine",
    "name": "Rosé Pine",
    "category": "editor",
    "mode": "dark",
    "description": "Soho velvet plum with warm rose-gold, foam teal and soft iris highlights.",
    "surfaces": {
      "canvas": "#14121d",
      "panel": "#191724",
      "panelAlt": "#1f1d2e",
      "elevated": "#272531",
      "well": "#100e17",
      "control": "#26233a",
      "controlHover": "#312d4a",
      "controlActive": "#413e58",
      "border": "#393552",
      "borderSubtle": "#2b283d",
      "borderStrong": "#524f67",
      "grid": "#221f33"
    },
    "ink": {
      "text": "#e0def4",
      "muted": "#a29ebd",
      "dim": "#787494",
      "accentInk": "#191724",
      "wellText": "#e0def4",
      "wellMuted": "#a29ebd",
      "inverse": "#111318",
      "accentText": "#ebbcba",
      "wellAccent": "#ebbcba"
    },
    "accent": "#ebbcba",
    "accentAlt": "#c4a7e7",
    "status": {
      "live": "#9ccfd8",
      "warn": "#f6c177",
      "err": "#eb6f92"
    },
    "glow": 0.2,
    "meter": {
      "low": "#9ccfd8",
      "mid": "#f6c177",
      "hot": "#eb6f92"
    },
    "bands": {
      "low": "#eb6f92",
      "mid": "#f6c177",
      "high": "#9ccfd8"
    },
    "radii": {
      "card": 4,
      "control": 3,
      "well": 3
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "led",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#56949f",
        "bg": "#1d2731"
      },
      "cyan": {
        "colour": "#9ccfd8",
        "bg": "#2b333c"
      },
      "violet": {
        "colour": "#c4a7e7",
        "bg": "#322b3f"
      },
      "pink": {
        "colour": "#ebbcba",
        "bg": "#3a2f36"
      },
      "amber": {
        "colour": "#f6c177",
        "bg": "#3c3029"
      },
      "green": {
        "colour": "#9ccfd8",
        "bg": "#2b333c"
      },
      "red": {
        "colour": "#eb6f92",
        "bg": "#3a202e"
      }
    }
  },
  "ember": {
    "id": "ember",
    "rustEnum": "Ember",
    "name": "Ember",
    "category": "editor",
    "mode": "dark",
    "description": "Smoked mahogany and espresso walnut with toasted cream, amber and sage.",
    "surfaces": {
      "canvas": "#16110f",
      "panel": "#231b17",
      "panelAlt": "#1c1512",
      "elevated": "#302925",
      "well": "#110c0b",
      "control": "#2f2520",
      "controlHover": "#3d3029",
      "controlActive": "#4d413a",
      "border": "#4a372f",
      "borderSubtle": "#382a24",
      "borderStrong": "#65483c",
      "grid": "#2a201b"
    },
    "ink": {
      "text": "#f1ded0",
      "muted": "#bfa797",
      "dim": "#8e7667",
      "accentInk": "#16110f",
      "wellText": "#f1ded0",
      "wellMuted": "#bfa797",
      "inverse": "#111318",
      "accentText": "#e7ae52",
      "wellAccent": "#e7ae52"
    },
    "accent": "#e7ae52",
    "accentAlt": "#9bb7d9",
    "status": {
      "live": "#8fca8a",
      "warn": "#d7a86d",
      "err": "#de7c74"
    },
    "glow": 0.22,
    "meter": {
      "low": "#8fca8a",
      "mid": "#d7a86d",
      "hot": "#de7c74"
    },
    "bands": {
      "low": "#e16161",
      "mid": "#8fca8a",
      "high": "#9bb7d9"
    },
    "radii": {
      "card": 3,
      "control": 2,
      "well": 2
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "led",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#9bb7d9",
        "bg": "#2b2c32"
      },
      "cyan": {
        "colour": "#8cbdb9",
        "bg": "#282e2c"
      },
      "violet": {
        "colour": "#c59ec4",
        "bg": "#33282e"
      },
      "pink": {
        "colour": "#de7c74",
        "bg": "#38211f"
      },
      "amber": {
        "colour": "#e7ae52",
        "bg": "#3a2b18"
      },
      "green": {
        "colour": "#8fca8a",
        "bg": "#293023"
      },
      "red": {
        "colour": "#e16161",
        "bg": "#391c1b"
      }
    }
  },
  "everforest": {
    "id": "everforest",
    "rustEnum": "Everforest",
    "name": "Everforest",
    "category": "editor",
    "mode": "dark",
    "description": "Warm cedar-slate darkroom with lichen sage, river aqua and terracotta.",
    "surfaces": {
      "canvas": "#232a2e",
      "panel": "#2d353b",
      "panelAlt": "#283035",
      "elevated": "#3a4147",
      "well": "#1c2226",
      "control": "#374148",
      "controlHover": "#424e56",
      "controlActive": "#515c64",
      "border": "#475258",
      "borderSubtle": "#3b454b",
      "borderStrong": "#5d6b72",
      "grid": "#333c42"
    },
    "ink": {
      "text": "#dfd3b8",
      "muted": "#adb8ae",
      "dim": "#849184",
      "accentInk": "#1c2226",
      "wellText": "#dfd3b8",
      "wellMuted": "#adb8ae",
      "inverse": "#111318",
      "accentText": "#a7c080",
      "wellAccent": "#a7c080"
    },
    "accent": "#a7c080",
    "accentAlt": "#7fbbb3",
    "status": {
      "live": "#a7c080",
      "warn": "#dbbc7f",
      "err": "#e67e80"
    },
    "glow": 0.16,
    "meter": {
      "low": "#a7c080",
      "mid": "#dbbc7f",
      "hot": "#e67e80"
    },
    "bands": {
      "low": "#e67e80",
      "mid": "#a7c080",
      "high": "#7fbbb3"
    },
    "radii": {
      "card": 3,
      "control": 2,
      "well": 2
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "led",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#7fbbb3",
        "bg": "#2f3f41"
      },
      "cyan": {
        "colour": "#83c092",
        "bg": "#30403b"
      },
      "violet": {
        "colour": "#d699b6",
        "bg": "#3f3941"
      },
      "pink": {
        "colour": "#e67e80",
        "bg": "#423337"
      },
      "amber": {
        "colour": "#dbbc7f",
        "bg": "#403f37"
      },
      "green": {
        "colour": "#a7c080",
        "bg": "#364037"
      },
      "red": {
        "colour": "#e67e80",
        "bg": "#423337"
      }
    }
  },
  "dub-plate": {
    "id": "dub-plate",
    "rustEnum": "DubPlate",
    "name": "Dub Plate",
    "category": "hardware",
    "mode": "dark",
    "description": "Kingston sound system wax and mahogany console — roasted gold, dub emerald and vermilion.",
    "surfaces": {
      "canvas": "#12100d",
      "panel": "#1c1813",
      "panelAlt": "#171410",
      "elevated": "#2a2621",
      "well": "#0c0a08",
      "control": "#28221b",
      "controlHover": "#352d23",
      "controlActive": "#453e35",
      "border": "#3d3326",
      "borderSubtle": "#2e271d",
      "borderStrong": "#594a36",
      "grid": "#241e17"
    },
    "ink": {
      "text": "#f2eadc",
      "muted": "#b8ac98",
      "dim": "#857966",
      "accentInk": "#12100d",
      "wellText": "#f2eadc",
      "wellMuted": "#b8ac98",
      "inverse": "#111318",
      "accentText": "#e8a825",
      "wellAccent": "#e8a825"
    },
    "accent": "#e8a825",
    "accentAlt": "#38b86a",
    "status": {
      "live": "#38b86a",
      "warn": "#e8a825",
      "err": "#e04f3e"
    },
    "glow": 0.26,
    "meter": {
      "low": "#38b86a",
      "mid": "#e8a825",
      "hot": "#e04f3e"
    },
    "bands": {
      "low": "#e04f3e",
      "mid": "#e8a825",
      "high": "#38b86a"
    },
    "radii": {
      "card": 2,
      "control": 2,
      "well": 2
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "led",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#5897c4",
        "bg": "#1a252c"
      },
      "cyan": {
        "colour": "#40b5a4",
        "bg": "#162a26"
      },
      "violet": {
        "colour": "#b478c9",
        "bg": "#2c1f2d"
      },
      "pink": {
        "colour": "#df6b82",
        "bg": "#341c1f"
      },
      "amber": {
        "colour": "#e8a825",
        "bg": "#36280e"
      },
      "green": {
        "colour": "#38b86a",
        "bg": "#142b1b"
      },
      "red": {
        "colour": "#e04f3e",
        "bg": "#341712"
      }
    }
  },
  "mpc-cream": {
    "id": "mpc-cream",
    "rustEnum": "MpcCream",
    "name": "MPC 2000XL",
    "category": "hardware",
    "mode": "light",
    "description": "Classic off-white sampler chassis with dark backlit LCD well and crimson silkscreen.",
    "surfaces": {
      "canvas": "#d5d0c5",
      "panel": "#e8e4da",
      "panelAlt": "#dfdacf",
      "elevated": "#f2efea",
      "well": "#172026",
      "control": "#d6d1c6",
      "controlHover": "#cbc5b9",
      "controlActive": "#bbb5aa",
      "border": "#b8b1a3",
      "borderSubtle": "#cec8bc",
      "borderStrong": "#8c8577",
      "grid": "#243038"
    },
    "ink": {
      "text": "#1b1d20",
      "muted": "#464a52",
      "dim": "#686d76",
      "accentInk": "#ffffff",
      "wellText": "#e8f1f5",
      "wellMuted": "#a4bcc9",
      "inverse": "#ffffff",
      "accentText": "#ab3526",
      "wellAccent": "#de6e61"
    },
    "accent": "#d63e2a",
    "accentAlt": "#2e5f87",
    "status": {
      "live": "#26804e",
      "warn": "#b87410",
      "err": "#c93326"
    },
    "glow": 0.1,
    "meter": {
      "low": "#26804e",
      "mid": "#b87410",
      "hot": "#c93326"
    },
    "bands": {
      "low": "#ff5947",
      "mid": "#4ae088",
      "high": "#4cc9ff"
    },
    "radii": {
      "card": 2,
      "control": 2,
      "well": 2
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "switch",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#2e5f87",
        "bg": "#bdc0be"
      },
      "cyan": {
        "colour": "#278282",
        "bg": "#bcc6bd"
      },
      "violet": {
        "colour": "#785ca8",
        "bg": "#c9c0c3"
      },
      "pink": {
        "colour": "#bd466d",
        "bg": "#d4bcb9"
      },
      "amber": {
        "colour": "#b87410",
        "bg": "#d3c4ab"
      },
      "green": {
        "colour": "#26804e",
        "bg": "#bcc6b4"
      },
      "red": {
        "colour": "#d63e2a",
        "bg": "#d8bbaf"
      }
    }
  },
  "neve-console": {
    "id": "neve-console",
    "rustEnum": "NeveConsole",
    "name": "Console 1073",
    "category": "hardware",
    "mode": "dark",
    "description": "British steel-blue mixing desk with cream silkscreen, maroon and tungsten VU lamps.",
    "surfaces": {
      "canvas": "#161f28",
      "panel": "#202c38",
      "panelAlt": "#1b2631",
      "elevated": "#2d3944",
      "well": "#10171f",
      "control": "#2b3a4a",
      "controlHover": "#354759",
      "controlActive": "#455666",
      "border": "#3b4e61",
      "borderSubtle": "#2f3f4f",
      "borderStrong": "#546d85",
      "grid": "#243240"
    },
    "ink": {
      "text": "#ece7dc",
      "muted": "#aab9c6",
      "dim": "#788b9c",
      "accentInk": "#12181f",
      "wellText": "#ece7dc",
      "wellMuted": "#aab9c6",
      "inverse": "#111318",
      "accentText": "#f0a63a",
      "wellAccent": "#f0a63a"
    },
    "accent": "#f0a63a",
    "accentAlt": "#d45266",
    "status": {
      "live": "#58b874",
      "warn": "#f0a63a",
      "err": "#d94c5c"
    },
    "glow": 0.22,
    "meter": {
      "low": "#58b874",
      "mid": "#f0a63a",
      "hot": "#d94c5c"
    },
    "bands": {
      "low": "#d94c5c",
      "mid": "#f0a63a",
      "high": "#669cd4"
    },
    "radii": {
      "card": 2,
      "control": 2,
      "well": 2
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "led",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#669cd4",
        "bg": "#203041"
      },
      "cyan": {
        "colour": "#4fb8b8",
        "bg": "#1c363c"
      },
      "violet": {
        "colour": "#9c7fd1",
        "bg": "#2b2b41"
      },
      "pink": {
        "colour": "#d45266",
        "bg": "#35222c"
      },
      "amber": {
        "colour": "#f0a63a",
        "bg": "#3b3224"
      },
      "green": {
        "colour": "#58b874",
        "bg": "#1e362f"
      },
      "red": {
        "colour": "#d94c5c",
        "bg": "#36212b"
      }
    }
  },
  "vfd-rack": {
    "id": "vfd-rack",
    "rustEnum": "VfdRack",
    "name": "VFD Rack",
    "category": "hardware",
    "mode": "dark",
    "description": "90s rackmount sampler — pitch-black anodized chassis with ice-cyan vacuum fluorescent glow.",
    "surfaces": {
      "canvas": "#080a0d",
      "panel": "#11151c",
      "panelAlt": "#0d1016",
      "elevated": "#1f232a",
      "well": "#040608",
      "control": "#19202b",
      "controlHover": "#222b3a",
      "controlActive": "#343c4a",
      "border": "#253142",
      "borderSubtle": "#1c2431",
      "borderStrong": "#3b4e68",
      "grid": "#141c26"
    },
    "ink": {
      "text": "#ddf7f5",
      "muted": "#8bb3b8",
      "dim": "#5b7a80",
      "accentInk": "#040a0a",
      "wellText": "#ddf7f5",
      "wellMuted": "#8bb3b8",
      "inverse": "#111318",
      "accentText": "#32f5e4",
      "wellAccent": "#32f5e4"
    },
    "accent": "#32f5e4",
    "accentAlt": "#ffaa22",
    "status": {
      "live": "#32f59a",
      "warn": "#ffaa22",
      "err": "#ff4769"
    },
    "glow": 0.42,
    "meter": {
      "low": "#32f59a",
      "mid": "#ffaa22",
      "hot": "#ff4769"
    },
    "bands": {
      "low": "#ff4769",
      "mid": "#ffaa22",
      "high": "#32f5e4"
    },
    "radii": {
      "card": 1,
      "control": 1,
      "well": 1
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "led",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#38b6ff",
        "bg": "#0e2737"
      },
      "cyan": {
        "colour": "#32f5e4",
        "bg": "#0d3332"
      },
      "violet": {
        "colour": "#a78bfa",
        "bg": "#231f36"
      },
      "pink": {
        "colour": "#ff5ca8",
        "bg": "#341626"
      },
      "amber": {
        "colour": "#ffaa22",
        "bg": "#34250d"
      },
      "green": {
        "colour": "#32f59a",
        "bg": "#0d3324"
      },
      "red": {
        "colour": "#ff4769",
        "bg": "#34121a"
      }
    }
  },
  "braun-field": {
    "id": "braun-field",
    "rustEnum": "BraunField",
    "name": "Field Aluminium",
    "category": "editorial",
    "mode": "light",
    "description": "Cool anodized aluminum industrial shell with international safety orange and graphite.",
    "surfaces": {
      "canvas": "#d4d7dc",
      "panel": "#e9ebee",
      "panelAlt": "#dfe2e6",
      "elevated": "#f2f3f5",
      "well": "#cfd3d9",
      "control": "#dadde2",
      "controlHover": "#cfd3d9",
      "controlActive": "#bec2c8",
      "border": "#b6bbc3",
      "borderSubtle": "#cdd1d6",
      "borderStrong": "#8b929c",
      "grid": "#c2c7cf"
    },
    "ink": {
      "text": "#14171c",
      "muted": "#474e59",
      "dim": "#6c7482",
      "accentInk": "#ffffff",
      "wellText": "#14171c",
      "wellMuted": "#474e59",
      "inverse": "#ffffff",
      "accentText": "#ae3b09",
      "wellAccent": "#92340c"
    },
    "accent": "#ff4f00",
    "accentAlt": "#2563eb",
    "status": {
      "live": "#1b7a43",
      "warn": "#b86d00",
      "err": "#c92a20"
    },
    "glow": 0.08,
    "meter": {
      "low": "#1b7a43",
      "mid": "#b86d00",
      "hot": "#c92a20"
    },
    "bands": {
      "low": "#d93025",
      "mid": "#1b7a43",
      "high": "#2563eb"
    },
    "radii": {
      "card": 2,
      "control": 2,
      "well": 2
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "switch",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#2563eb",
        "bg": "#bdc9e3"
      },
      "cyan": {
        "colour": "#0d8a80",
        "bg": "#b9d0d2"
      },
      "violet": {
        "colour": "#7c3aed",
        "bg": "#cbc3e4"
      },
      "pink": {
        "colour": "#c7236b",
        "bg": "#d7bfcf"
      },
      "amber": {
        "colour": "#c46c04",
        "bg": "#d6cbbe"
      },
      "green": {
        "colour": "#1b7a43",
        "bg": "#bbcdc9"
      },
      "red": {
        "colour": "#d93025",
        "bg": "#dac1c4"
      }
    }
  },
  "risograph": {
    "id": "risograph",
    "rustEnum": "Risograph",
    "name": "Risograph 94",
    "category": "editorial",
    "mode": "light",
    "description": "90s Warp / Ninja Tune print sleeve — warm newsprint, cobalt ink and fluoro coral.",
    "surfaces": {
      "canvas": "#eae3d5",
      "panel": "#f5f0e6",
      "panelAlt": "#efe9dc",
      "elevated": "#f9f6f1",
      "well": "#e1d9c8",
      "control": "#ebe4d5",
      "controlHover": "#e2dac8",
      "controlActive": "#d0c9b8",
      "border": "#26242c",
      "borderSubtle": "#838080",
      "borderStrong": "#14131a",
      "grid": "#d6cebd"
    },
    "ink": {
      "text": "#14131a",
      "muted": "#464352",
      "dim": "#6c6878",
      "accentInk": "#f5f0e6",
      "wellText": "#14131a",
      "wellMuted": "#464352",
      "inverse": "#ffffff",
      "accentText": "#1d4ed8",
      "wellAccent": "#1c4bcd"
    },
    "accent": "#1d4ed8",
    "accentAlt": "#e03131",
    "status": {
      "live": "#157a3a",
      "warn": "#bd6805",
      "err": "#e03131"
    },
    "glow": 0,
    "meter": {
      "low": "#157a3a",
      "mid": "#bd6805",
      "hot": "#e03131"
    },
    "bands": {
      "low": "#e03131",
      "mid": "#157a3a",
      "high": "#1d4ed8"
    },
    "radii": {
      "card": 0,
      "control": 0,
      "well": 0
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "switch",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#1d4ed8",
        "bg": "#caccd5"
      },
      "cyan": {
        "colour": "#0e7490",
        "bg": "#c8d2ca"
      },
      "violet": {
        "colour": "#6d28d9",
        "bg": "#d7c6d6"
      },
      "pink": {
        "colour": "#c7236b",
        "bg": "#e5c5c4"
      },
      "amber": {
        "colour": "#bd6805",
        "bg": "#e4d0b4"
      },
      "green": {
        "colour": "#157a3a",
        "bg": "#c9d3bc"
      },
      "red": {
        "colour": "#e03131",
        "bg": "#e9c7bb"
      }
    }
  },
  "arrakis-sand": {
    "id": "arrakis-sand",
    "rustEnum": "ArrakisSand",
    "name": "Arrakis Sand",
    "category": "editorial",
    "mode": "light",
    "description": "Sand + signal: sandstone slabs, deep brown-black ink, water-blue signal fills and Deep Water readable text accents.",
    "surfaces": {
      "canvas": "#a88455",
      "panel": "#c8aa72",
      "panelAlt": "#b89460",
      "elevated": "#d7be8d",
      "well": "#46331f",
      "control": "#b89460",
      "controlHover": "#a88455",
      "controlActive": "#967244",
      "border": "#6f5433",
      "borderSubtle": "#8e6f43",
      "borderStrong": "#46331f",
      "grid": "#5a4228"
    },
    "ink": {
      "text": "#24180f",
      "muted": "#46331f",
      "dim": "#5a4228",
      "accentInk": "#24180f",
      "wellText": "#f0dfbd",
      "wellMuted": "#d9c394",
      "inverse": "#ffffff",
      "accentText": "#154050",
      "wellAccent": "#00c4ff"
    },
    "accent": "#00c4ff",
    "accentAlt": "#255f74",
    "status": {
      "live": "#4b6342",
      "warn": "#9c6e18",
      "err": "#8e4f2d"
    },
    "glow": 0.24,
    "meter": {
      "low": "#4b6342",
      "mid": "#9c6e18",
      "hot": "#8e4f2d"
    },
    "bands": {
      "low": "#c96d3f",
      "mid": "#d7a63d",
      "high": "#00c4ff"
    },
    "radii": {
      "card": 3,
      "control": 2,
      "well": 2
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "switch",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#255f74",
        "bg": "#a9976b"
      },
      "cyan": {
        "colour": "#008cb8",
        "bg": "#a39e76"
      },
      "violet": {
        "colour": "#6a567d",
        "bg": "#b4966c"
      },
      "pink": {
        "colour": "#8e4f2d",
        "bg": "#ba955f"
      },
      "amber": {
        "colour": "#9c6e18",
        "bg": "#bc9a5c"
      },
      "green": {
        "colour": "#4b6342",
        "bg": "#af9863"
      },
      "red": {
        "colour": "#8e4f2d",
        "bg": "#ba955f"
      }
    }
  },
  "stilltent-night": {
    "id": "stilltent-night",
    "rustEnum": "StilltentNight",
    "name": "Stilltent Night",
    "category": "editorial",
    "mode": "dark",
    "description": "Arrakis dark mode: stilltent espresso panels, cream relief, water-blue signal fills and warm Alert Gold text highlights.",
    "surfaces": {
      "canvas": "#24180f",
      "panel": "#382717",
      "panelAlt": "#2e2013",
      "elevated": "#46331f",
      "well": "#1a110a",
      "control": "#4d3822",
      "controlHover": "#5e452b",
      "controlActive": "#6f5433",
      "border": "#6f5433",
      "borderSubtle": "#543e25",
      "borderStrong": "#8e6f43",
      "grid": "#332315"
    },
    "ink": {
      "text": "#f0dfbd",
      "muted": "#d9c394",
      "dim": "#a89066",
      "accentInk": "#24180f",
      "wellText": "#f0dfbd",
      "wellMuted": "#d9c394",
      "inverse": "#24180f",
      "accentText": "#e6b958",
      "wellAccent": "#00c4ff"
    },
    "accent": "#00c4ff",
    "accentAlt": "#d7a63d",
    "status": {
      "live": "#7fa372",
      "warn": "#d7a63d",
      "err": "#cf6f46"
    },
    "glow": 0.34,
    "meter": {
      "low": "#7fa372",
      "mid": "#d7a63d",
      "hot": "#cf6f46"
    },
    "bands": {
      "low": "#cf6f46",
      "mid": "#d7a63d",
      "high": "#00c4ff"
    },
    "radii": {
      "card": 3,
      "control": 2,
      "well": 2
    },
    "spacing": {
      "gutter": 7,
      "cardPad": 10,
      "controlGap": 6,
      "controlHeight": 24
    },
    "typography": {
      "ui": "system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", sans-serif",
      "mono": "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    },
    "trackStyle": "tinted",
    "toggleStyle": "led",
    "knobStyle": "arc",
    "palette": {
      "blue": {
        "colour": "#3d99b8",
        "bg": "#212c2d"
      },
      "cyan": {
        "colour": "#00c4ff",
        "bg": "#15353b"
      },
      "violet": {
        "colour": "#a68ebd",
        "bg": "#362a2e"
      },
      "pink": {
        "colour": "#cf7d5b",
        "bg": "#3e271a"
      },
      "amber": {
        "colour": "#d7a63d",
        "bg": "#402f14"
      },
      "green": {
        "colour": "#7fa372",
        "bg": "#2e2e1f"
      },
      "red": {
        "colour": "#cf6f46",
        "bg": "#3e2416"
      }
    }
  }
});
