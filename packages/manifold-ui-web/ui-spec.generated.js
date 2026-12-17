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
  "donutSize": 56,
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
  "tabHeight": 26
});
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
      "grid": "#1c2638"
    },
    "ink": {
      "text": "#e6edf6",
      "muted": "#8ea0b8",
      "dim": "#5e7089",
      "accentInk": "#09111a"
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
      "grid": "#28282d"
    },
    "ink": {
      "text": "#f0f0f3",
      "muted": "#9b9ba4",
      "dim": "#6c6c75",
      "accentInk": "#121214"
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
      "grid": "#21252b"
    },
    "ink": {
      "text": "#eef1f6",
      "muted": "#a4adb9",
      "dim": "#737c89",
      "accentInk": "#121417"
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
      "grid": "#d3cec2"
    },
    "ink": {
      "text": "#1a1c20",
      "muted": "#575b63",
      "dim": "#7f838b",
      "accentInk": "#ffffff"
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
      "grid": "#171d20"
    },
    "ink": {
      "text": "#e8f0ec",
      "muted": "#7f9390",
      "dim": "#4d5d5b",
      "accentInk": "#060808"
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
    }
  }
});
