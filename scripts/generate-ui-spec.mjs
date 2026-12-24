#!/usr/bin/env node
// Generates shared UI design-token modules for JS (@shamanicarts/manifold/ui)
// and Rust (crates/manifold-ui) from packages/manifold/ui-spec.json so themes,
// palette pairs, palette aliases, and layout metrics have ONE source of truth.
import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { writeGeneratedFile } from './write-generated-file.mjs';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const SPEC_PATH = resolve(ROOT, 'packages/manifold/ui-spec.json');
const JS_OUT = resolve(ROOT, 'packages/manifold/ui/ui-spec.generated.js');
const RS_OUT = resolve(ROOT, 'crates/manifold-ui/src/spec_generated.rs');

const spec = JSON.parse(readFileSync(SPEC_PATH, 'utf8'));

function hexToRgb(hex) {
  const clean = String(hex).replace('#', '');
  const n = Number.parseInt(clean, 16);
  return [(n >>> 16) & 255, (n >>> 8) & 255, n & 255];
}

function rgbRust(hex) {
  const [r, g, b] = hexToRgb(hex);
  return `Color32::from_rgb(${r}, ${g}, ${b})`;
}

function trackRust(s) {
  switch (s) {
    case 'tinted':
      return 'TrackStyle::Tinted';
    case 'recessed':
      return 'TrackStyle::Recessed';
    case 'grooved':
      return 'TrackStyle::Grooved';
    default:
      throw new Error(`Unknown trackStyle: ${s}`);
  }
}

function toggleRust(s) {
  switch (s) {
    case 'led':
      return 'ToggleStyle::Led';
    case 'switch':
      return 'ToggleStyle::Switch';
    case 'fill':
      return 'ToggleStyle::Fill';
    default:
      throw new Error(`Unknown toggleStyle: ${s}`);
  }
}

function emitJs() {
  return `// GENERATED FILE — DO NOT EDIT DIRECTLY.
// Source: packages/manifold/ui-spec.json
// Regenerate: node scripts/generate-ui-spec.mjs

export const UI_SPEC_VERSION = ${JSON.stringify(spec.version)};
export const DEFAULT_THEME_ID = ${JSON.stringify(spec.defaultTheme)};
export const GROUP_PALETTES = Object.freeze(${JSON.stringify(spec.groupPalettes)});
export const PALETTE_ALIASES = Object.freeze(${JSON.stringify(spec.paletteAliases, null, 2)});
export const UI_METRICS = Object.freeze(${JSON.stringify(spec.metrics, null, 2)});
export const PORTABLE_COMPONENT_TYPES = Object.freeze(${JSON.stringify(spec.portableComponentTypes ?? [], null, 2)});
export const WIDGET_CATALOG = Object.freeze(${JSON.stringify(spec.widgets ?? [], null, 2)});
export const THEME_SPEC = Object.freeze(${JSON.stringify(spec.themes, null, 2)});
`;
}

function emitRust() {
  const themeEntries = Object.values(spec.themes);
  const metrics = spec.metrics;
  const aliases = Object.entries(spec.paletteAliases);
  const groupPals = spec.groupPalettes;

  const enumVariants = themeEntries.map((t) => `    ${t.rustEnum},`).join('\n');
  const allEntries = themeEntries.map((t) => `        ThemeId::${t.rustEnum},`).join('\n');
  const idStrArms = themeEntries
    .map((t) => `            ThemeId::${t.rustEnum} => ${JSON.stringify(t.id)},`)
    .join('\n');
  const labelArms = themeEntries
    .map((t) => `            ThemeId::${t.rustEnum} => ${JSON.stringify(t.name)},`)
    .join('\n');
  const categoryArms = themeEntries
    .map(
      (t) => `            ThemeId::${t.rustEnum} => ${JSON.stringify(t.category ?? 'studio')},`,
    )
    .join('\n');

  const extraNameAliases = {
    'studio-charcoal': ['charcoal'],
    eurorack: ['hardware'],
    'daylight-lab': ['daylight', 'light'],
    phosphor: ['terminal'],
    'mpc-cream': ['mpc', 'mpc-2000xl'],
    'neve-console': ['console-1073', '1073'],
    'braun-field': ['field-aluminium', 'field'],
    risograph: ['risograph-94'],
    'arrakis-sand': ['arrakis', 'fludruid'],
    'stilltent-night': ['stilltent', 'fludruid-dark'],
  };
  const fromNameArms = themeEntries
    .map((t) => {
      const names = [t.id, ...(extraNameAliases[t.id] ?? [])];
      return `            ${names.map((n) => JSON.stringify(n)).join(' | ')} => ThemeId::${t.rustEnum},`;
    })
    .join('\n');

  const presetArms = themeEntries
    .map((t) => {
      const p = t.palette;
      const meter = t.meter ?? { low: t.status.live, mid: t.status.warn, hot: t.status.err };
      const bands = t.bands ?? {
        low: p.red.colour,
        mid: p.green.colour,
        high: p.cyan.colour,
      };
      const pair = (k) =>
        `PalettePair {\n                    colour: ${rgbRust(p[k].colour)},\n                    bg: ${rgbRust(p[k].bg)},\n                }`;
      return `        ThemeId::${t.rustEnum} => Theme {
            id,
            light: ${t.mode === 'light'},
            canvas: ${rgbRust(t.surfaces.canvas)},
            panel: ${rgbRust(t.surfaces.panel)},
            panel_alt: ${rgbRust(t.surfaces.panelAlt)},
            elevated: ${rgbRust(t.surfaces.elevated ?? t.surfaces.panel)},
            well: ${rgbRust(t.surfaces.well)},
            control: ${rgbRust(t.surfaces.control)},
            control_hover: ${rgbRust(t.surfaces.controlHover)},
            control_active: ${rgbRust(t.surfaces.controlActive)},
            border: ${rgbRust(t.surfaces.border)},
            border_subtle: ${rgbRust(t.surfaces.borderSubtle ?? t.surfaces.border)},
            border_strong: ${rgbRust(t.surfaces.borderStrong)},
            grid: ${rgbRust(t.surfaces.grid)},
            text: ${rgbRust(t.ink.text)},
            text_muted: ${rgbRust(t.ink.muted)},
            text_dim: ${rgbRust(t.ink.dim)},
            well_text: ${rgbRust(t.ink.wellText ?? t.ink.text)},
            well_text_muted: ${rgbRust(t.ink.wellMuted ?? t.ink.muted)},
            ink_inverse: ${rgbRust(t.ink.inverse ?? '#ffffff')},
            accent: ${rgbRust(t.accent)},
            accent_alt: ${rgbRust(t.accentAlt)},
            accent_ink: ${rgbRust(t.ink.accentInk)},
            accent_text: ${rgbRust(t.ink.accentText ?? t.accent)},
            well_accent: ${rgbRust(t.ink.wellAccent ?? t.accent)},
            live: ${rgbRust(t.status.live)},
            warn: ${rgbRust(t.status.warn)},
            err: ${rgbRust(t.status.err)},
            glow: ${Number(t.glow ?? 0.2).toFixed(2)},
            meter_low: ${rgbRust(meter.low)},
            meter_mid: ${rgbRust(meter.mid)},
            meter_hot: ${rgbRust(meter.hot)},
            band_low: ${rgbRust(bands.low)},
            band_mid: ${rgbRust(bands.mid)},
            band_high: ${rgbRust(bands.high)},
            card_radius: ${Number(t.radii.card).toFixed(1)},
            control_radius: ${Number(t.radii.control).toFixed(1)},
            well_radius: ${Number(t.radii.well).toFixed(1)},
            card_pad: ${Number(t.spacing.cardPad).toFixed(1)},
            control_gap: ${Number(t.spacing.controlGap).toFixed(1)},
            control_height: ${Number(t.spacing.controlHeight).toFixed(1)},
            gutter: ${Number(t.spacing.gutter).toFixed(1)},
            track_style: ${trackRust(t.trackStyle)},
            toggle_style: ${toggleRust(t.toggleStyle)},
            palette: Palette {
                blue: ${pair('blue')},
                cyan: ${pair('cyan')},
                violet: ${pair('violet')},
                pink: ${pair('pink')},
                amber: ${pair('amber')},
                green: ${pair('green')},
                red: ${pair('red')},
            },
        },`;
    })
    .join('\n');

  const aliasArms = aliases.map(([k, v]) => `        "${k}" => "${v}",`).join('\n');

  return `// GENERATED FILE — DO NOT EDIT DIRECTLY.
// Source: packages/manifold/ui-spec.json
// Regenerate: node scripts/generate-ui-spec.mjs

use egui::Color32;

use crate::theme::{Palette, PalettePair, Theme, ToggleStyle, TrackStyle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeId {
${enumVariants}
}

impl ThemeId {
    pub const ALL: [ThemeId; ${themeEntries.length}] = [
${allEntries}
    ];

    pub const fn id_str(self) -> &'static str {
        match self {
${idStrArms}
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
${labelArms}
        }
    }

    pub const fn category(self) -> &'static str {
        match self {
${categoryArms}
        }
    }

    pub fn from_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
${fromNameArms}
            _ => ThemeId::ManifoldSlate,
        }
    }
}

pub const GROUP_PALETTES: [&str; ${groupPals.length}] = [${groupPals.map((g) => `"${g}"`).join(', ')}];

pub mod metrics {
    pub const TWO_COLUMN_BREAKPOINT: f32 = ${Number(metrics.twoColumnBreakpoint).toFixed(1)};
    pub const KNOB_SIZE: f32 = ${Number(metrics.knobSize).toFixed(1)};
    pub const KNOB_CELL_WIDTH: f32 = ${Number(metrics.knobCellWidth).toFixed(1)};
    pub const FADER_WIDTH: f32 = ${Number(metrics.faderWidth).toFixed(1)};
    pub const FADER_HEIGHT: f32 = ${Number(metrics.faderHeight).toFixed(1)};
    pub const DONUT_SIZE: f32 = ${Number(metrics.donutSize).toFixed(1)};
    pub const SCOPE_HEIGHT: f32 = ${Number(metrics.scopeHeight).toFixed(1)};
    pub const SPECTRUM_HEIGHT: f32 = ${Number(metrics.spectrumHeight).toFixed(1)};
    pub const VECTORSCOPE_HEIGHT: f32 = ${Number(metrics.vectorscopeHeight).toFixed(1)};
    pub const LOUDNESS_HEIGHT: f32 = ${Number(metrics.loudnessHeight).toFixed(1)};
    pub const ADSR_HEIGHT: f32 = ${Number(metrics.adsrHeight).toFixed(1)};
    pub const EQ_HEIGHT: f32 = ${Number(metrics.eqHeight).toFixed(1)};
    pub const SPATIAL_PANNER_HEIGHT: f32 = ${Number(metrics.spatialPannerHeight).toFixed(1)};
    pub const STEP_GRID_HEIGHT: f32 = ${Number(metrics.stepGridHeight).toFixed(1)};
    pub const KEYBOARD_HEIGHT: f32 = ${Number(metrics.keyboardHeight).toFixed(1)};
    pub const XYPAD_HEIGHT: f32 = ${Number(metrics.xypadHeight).toFixed(1)};
    pub const BUTTON_HEIGHT: f32 = ${Number(metrics.buttonHeight).toFixed(1)};
    pub const TAB_HEIGHT: f32 = ${Number(metrics.tabHeight).toFixed(1)};
    pub const WAVETABLE_HEIGHT: f32 = ${Number(metrics.wavetableHeight ?? 136).toFixed(1)};
    pub const TIMELINE_HEIGHT: f32 = ${Number(metrics.timelineHeight ?? 180).toFixed(1)};
    pub const WAVEFORM_HEIGHT: f32 = ${Number(metrics.waveformHeight ?? 96).toFixed(1)};
    pub const EUCLIDEAN_HEIGHT: f32 = ${Number(metrics.euclideanHeight ?? 148).toFixed(1)};
    pub const GRANULAR_HEIGHT: f32 = ${Number(metrics.granularHeight ?? 124).toFixed(1)};
    pub const MSEG_HEIGHT: f32 = ${Number(metrics.msegHeight ?? 124).toFixed(1)};
    pub const HARMONIC_EDITOR_HEIGHT: f32 = ${Number(metrics.harmonicEditorHeight ?? 124).toFixed(1)};
    pub const DYNAMICS_HISTORY_HEIGHT: f32 = ${Number(metrics.dynamicsHistoryHeight ?? 116).toFixed(1)};
    pub const SAMPLE_SLICER_HEIGHT: f32 = ${Number(metrics.sampleSlicerHeight ?? 120).toFixed(1)};
    pub const KEYZONE_MAP_HEIGHT: f32 = ${Number(metrics.keyzoneMapHeight ?? 136).toFixed(1)};
    pub const PIANO_ROLL_HEIGHT: f32 = ${Number(metrics.pianoRollHeight ?? 156).toFixed(1)};
    pub const PATCHBAY_HEIGHT: f32 = ${Number(metrics.patchbayHeight ?? 148).toFixed(1)};
}

#[derive(Debug, Clone, Copy)]
pub struct WidgetCatalogEntry {
    pub id: &'static str,
    pub mount: &'static str,
    pub kind: &'static str,
    pub category: &'static str,
    pub description: &'static str,
}

pub const PORTABLE_COMPONENT_TYPES: &[&str] = &[
${(spec.portableComponentTypes ?? []).map((t) => `    ${JSON.stringify(t)},`).join('\n')}
];

pub const WIDGET_CATALOG: &[WidgetCatalogEntry] = &[
${(spec.widgets ?? [])
  .map(
    (w) => `    WidgetCatalogEntry {
        id: ${JSON.stringify(w.id)},
        mount: ${JSON.stringify(w.mount)},
        kind: ${JSON.stringify(w.kind)},
        category: ${JSON.stringify(w.category)},
        description: ${JSON.stringify(w.description)},
    },`,
  )
  .join('\n')}
];

pub fn canonical_palette_name(name: &str) -> &str {
    match name {
${aliasArms}
        other => other,
    }
}

pub fn theme_preset(id: ThemeId) -> Theme {
    match id {
${presetArms}
    }
}
`;
}

const checkOnly = process.argv.includes('--check');
const jsContent = emitJs();
const rsContent = emitRust();

if (checkOnly) {
  let ok = true;
  for (const [path, expected] of [
    [JS_OUT, jsContent],
    [RS_OUT, rsContent],
  ]) {
    let actual = '';
    try {
      actual = readFileSync(path, 'utf8');
    } catch {
      actual = '';
    }
    if (actual !== expected) {
      console.error(`UI spec out of date: ${path} (run: node scripts/generate-ui-spec.mjs)`);
      ok = false;
    }
  }
  if (!ok) process.exit(1);
  console.log('UI spec parity check passed (JS + Rust match packages/manifold/ui-spec.json).');
} else {
  writeGeneratedFile(JS_OUT, jsContent);
  writeGeneratedFile(RS_OUT, rsContent);
  console.log('Generated:', JS_OUT);
  console.log('Generated:', RS_OUT);
}
