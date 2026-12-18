#!/usr/bin/env node
// Generates shared UI design-token modules for JS (@shamanicarts/manifold-ui-web)
// and Rust (crates/manifold-ui) from packages/manifold/ui-spec.json so themes,
// palette pairs, palette aliases, and layout metrics have ONE source of truth.
import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { writeGeneratedFile } from './write-generated-file.mjs';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const SPEC_PATH = resolve(ROOT, 'packages/manifold/ui-spec.json');
const JS_OUT = resolve(ROOT, 'packages/manifold-ui-web/ui-spec.generated.js');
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
export const THEME_SPEC = Object.freeze(${JSON.stringify(spec.themes, null, 2)});
`;
}

function emitRust() {
  const themeEntries = Object.values(spec.themes);
  const metrics = spec.metrics;
  const aliases = Object.entries(spec.paletteAliases);
  const groupPals = spec.groupPalettes;

  const presetArms = themeEntries
    .map((t) => {
      const p = t.palette;
      const pair = (k) =>
        `PalettePair {\n                    colour: ${rgbRust(p[k].colour)},\n                    bg: ${rgbRust(p[k].bg)},\n                }`;
      return `        ThemeId::${t.rustEnum} => Theme {
            id,
            light: ${t.mode === 'light'},
            canvas: ${rgbRust(t.surfaces.canvas)},
            panel: ${rgbRust(t.surfaces.panel)},
            panel_alt: ${rgbRust(t.surfaces.panelAlt)},
            well: ${rgbRust(t.surfaces.well)},
            control: ${rgbRust(t.surfaces.control)},
            control_hover: ${rgbRust(t.surfaces.controlHover)},
            control_active: ${rgbRust(t.surfaces.controlActive)},
            border: ${rgbRust(t.surfaces.border)},
            border_strong: ${rgbRust(t.surfaces.borderStrong)},
            grid: ${rgbRust(t.surfaces.grid)},
            text: ${rgbRust(t.ink.text)},
            text_muted: ${rgbRust(t.ink.muted)},
            text_dim: ${rgbRust(t.ink.dim)},
            accent: ${rgbRust(t.accent)},
            accent_alt: ${rgbRust(t.accentAlt)},
            accent_ink: ${rgbRust(t.ink.accentInk)},
            live: ${rgbRust(t.status.live)},
            warn: ${rgbRust(t.status.warn)},
            err: ${rgbRust(t.status.err)},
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

use crate::theme::{Palette, PalettePair, Theme, ThemeId, ToggleStyle, TrackStyle};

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
}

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
