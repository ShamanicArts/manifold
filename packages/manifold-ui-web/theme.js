// Unified Manifold ThemeTokens + optional skin renderer hooks.
// Bridges the ThemeTokens contract from manifold/ui/imgui/Theme.h and DESIGN.md
// across both CSS chrome and Canvas-rendered Manifold primitives.

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));

function hexToRgb(hex) {
  const clean = String(hex ?? '#38bdf8').replace('#', '');
  const full =
    clean.length === 3
      ? clean
          .split('')
          .map((c) => c + c)
          .join('')
      : clean.slice(0, 6);
  const n = Number.parseInt(full, 16);
  if (!Number.isFinite(n)) return [56, 189, 248];
  return [(n >>> 16) & 255, (n >>> 8) & 255, n & 255];
}

export function mixHex(a, b, t) {
  const [ar, ag, ab] = hexToRgb(a);
  const [br, bg, bb] = hexToRgb(b);
  const k = clamp(t, 0, 1);
  const r = Math.round(ar + (br - ar) * k);
  const g = Math.round(ag + (bg - ag) * k);
  const bl = Math.round(ab + (bb - ab) * k);
  return `#${[r, g, bl].map((c) => c.toString(16).padStart(2, '0')).join('')}`;
}

export function withAlpha(hex, alpha) {
  const [r, g, b] = hexToRgb(hex);
  return `rgba(${r},${g},${b},${clamp(alpha, 0, 1)})`;
}

/** Invoke an optional `spec.onMount(handle)` lifecycle hook (used by `createBindings`). */
export function finishMount(handle, spec) {
  if (typeof spec?.onMount === 'function') spec.onMount(handle);
  return handle;
}

// ── Eurorack Tactile Skeuomorphic Skin Renderers ─────────────────────────────
// Demonstrates Layer 2 skin hooks: custom material rendering over the exact
// same widget state, pointer capture, keyboard navigation, and DSP sync.

function drawEurorackScrew(ctx, cx, cy, r) {
  ctx.save();
  const g = ctx.createRadialGradient(cx - r * 0.3, cy - r * 0.3, 0.5, cx, cy, r);
  g.addColorStop(0, '#9ba3ad');
  g.addColorStop(0.7, '#4f5661');
  g.addColorStop(1, '#262a30');
  ctx.fillStyle = g;
  ctx.beginPath();
  ctx.arc(cx, cy, r, 0, Math.PI * 2);
  ctx.fill();
  ctx.strokeStyle = '#181a1f';
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(cx - r * 0.58, cy - r * 0.25);
  ctx.lineTo(cx + r * 0.58, cy + r * 0.25);
  ctx.stroke();
  ctx.restore();
}

const EURORACK_RENDERERS = Object.freeze({
  slider(ctx, state) {
    const {
      width: w,
      height: h,
      unit,
      colour,
      label,
      valueText,
      hovered,
      dragging,
      fontSize,
      bidirectional,
      modDepth = 0,
      modColour,
    } = state;
    // Recessed aluminum fader cavity
    const bgGrad = ctx.createLinearGradient(0, 0, 0, h);
    bgGrad.addColorStop(0, '#121418');
    bgGrad.addColorStop(1, '#1d2026');
    ctx.fillStyle = bgGrad;
    ctx.beginPath();
    ctx.roundRect(0.5, 0.5, w - 1, h - 1, 2);
    ctx.fill();
    ctx.strokeStyle = hovered || dragging ? '#76808f' : '#3a404a';
    ctx.lineWidth = 1;
    ctx.stroke();

    // Grooved fader track along lower band + illuminated LED bar + physical metallic cap
    const grooveY = h - 6;
    const trackW = Math.max(0, w - 12);
    ctx.fillStyle = '#090a0d';
    ctx.fillRect(6, grooveY, trackW, 3);
    const usable = Math.max(1, w - 16);
    if (bidirectional) {
      const centerX = 6 + Math.round(trackW * 0.5);
      const valX = 6 + Math.round(trackW * unit);
      ctx.fillStyle = colour;
      ctx.fillRect(Math.min(centerX, valX), grooveY, Math.max(1, Math.abs(valX - centerX)), 3);
      ctx.fillStyle = '#8e96a3';
      ctx.fillRect(centerX - 0.5, grooveY - 2, 1, 7);
    } else {
      const fillW = Math.round(usable * unit);
      if (fillW > 0) {
        ctx.fillStyle = colour;
        ctx.fillRect(6, grooveY, fillW + 2, 3);
      }
    }

    // Physical brushed-metal fader cap riding cleanly on the lower groove (zero label overlap)
    const capW = 10;
    const capH = 7;
    const capX = 6 + clamp(Math.round((usable - capW + 4) * unit), 0, Math.max(0, w - 12 - capW));
    const capY = grooveY - 2;
    const capGrad = ctx.createLinearGradient(capX, capY, capX, capY + capH);
    capGrad.addColorStop(0, dragging ? '#dde3ec' : '#a8b1be');
    capGrad.addColorStop(0.5, '#626a78');
    capGrad.addColorStop(1, '#2b3038');
    ctx.fillStyle = capGrad;
    ctx.beginPath();
    ctx.roundRect(capX, capY, capW, capH, 1.5);
    ctx.fill();
    ctx.strokeStyle = '#111317';
    ctx.lineWidth = 1;
    ctx.stroke();
    ctx.fillStyle = colour;
    ctx.fillRect(capX + Math.floor(capW / 2) - 0.5, capY + 1, 1.5, capH - 2);

    // Modulation range bar along top rim when modulated
    if (Math.abs(modDepth) > 0.005) {
      const targetT = clamp(unit + modDepth, 0, 1);
      const x1 = Math.round(6 + trackW * Math.min(unit, targetT));
      const x2 = Math.round(6 + trackW * Math.max(unit, targetT));
      ctx.fillStyle = modColour || colour;
      ctx.fillRect(x1, 1, Math.max(2, x2 - x1), 2);
    }

    // Crisp engraved readout in upper band
    ctx.font = `600 ${Math.min(10, fontSize)}px ui-monospace, SFMono-Regular, Menlo, monospace`;
    ctx.textBaseline = 'middle';
    const ty = Math.floor((grooveY - 2) / 2) + 1;
    if (label) {
      ctx.fillStyle = '#d5dbe3';
      ctx.textAlign = 'left';
      ctx.fillText(label, 7, ty);
    }
    if (valueText) {
      ctx.fillStyle = '#f3f5f8';
      ctx.textAlign = 'right';
      ctx.fillText(valueText, w - 7, ty);
    }
    ctx.textAlign = 'left';
  },

  knob(ctx, state) {
    const {
      width: w,
      height: h,
      unit,
      colour,
      label,
      valueText,
      hovered,
      dragging,
      startAngle,
      sweepAngle,
    } = state;
    const cx = w / 2;
    const cy = Math.min(w, h - 20) * 0.48 + 3;
    const r = Math.max(12, Math.min(w * 0.34, (h - 24) * 0.42));

    // Tick scale around dial
    for (let i = 0; i <= 10; i++) {
      const a = startAngle + (i / 10) * sweepAngle;
      const activeTick = i / 10 <= unit + 0.01;
      ctx.strokeStyle = activeTick ? colour : '#545b66';
      ctx.lineWidth = i % 5 === 0 ? 1.5 : 1;
      ctx.beginPath();
      ctx.moveTo(cx + Math.cos(a) * (r + 3), cy + Math.sin(a) * (r + 3));
      ctx.lineTo(
        cx + Math.cos(a) * (r + (i % 5 === 0 ? 6.5 : 5)),
        cy + Math.sin(a) * (r + (i % 5 === 0 ? 6.5 : 5)),
      );
      ctx.stroke();
    }

    // Recessed bezel shadow
    ctx.fillStyle = '#0c0e11';
    ctx.beginPath();
    ctx.arc(cx, cy + 1.5, r + 1.5, 0, Math.PI * 2);
    ctx.fill();

    // Knurled Bakelite / anodized aluminum cap
    const capGrad = ctx.createRadialGradient(cx - r * 0.32, cy - r * 0.35, 1, cx, cy, r);
    capGrad.addColorStop(0, dragging ? '#757e8c' : hovered ? '#646c79' : '#535a65');
    capGrad.addColorStop(0.55, '#2b2f36');
    capGrad.addColorStop(1, '#14161a');
    ctx.fillStyle = capGrad;
    ctx.beginPath();
    ctx.arc(cx, cy, r, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle = dragging ? colour : '#697280';
    ctx.lineWidth = 1;
    ctx.stroke();

    // Inner recessed metal disc
    ctx.fillStyle = '#23272e';
    ctx.beginPath();
    ctx.arc(cx, cy, r * 0.66, 0, Math.PI * 2);
    ctx.fill();

    // Illuminated indicator line
    const angle = startAngle + unit * sweepAngle;
    ctx.strokeStyle = colour;
    ctx.lineWidth = 2.4;
    ctx.lineCap = 'round';
    ctx.beginPath();
    ctx.moveTo(cx + Math.cos(angle) * (r * 0.22), cy + Math.sin(angle) * (r * 0.22));
    ctx.lineTo(cx + Math.cos(angle) * (r * 0.88), cy + Math.sin(angle) * (r * 0.88));
    ctx.stroke();

    // Value + engraved label
    ctx.font = '600 9.5px ui-monospace, SFMono-Regular, Menlo, monospace';
    ctx.fillStyle = '#e5e9ef';
    ctx.textAlign = 'center';
    ctx.textBaseline = 'top';
    ctx.fillText(valueText, cx, cy + r + 5);
    if (label) {
      ctx.font = '600 9px system-ui, sans-serif';
      ctx.fillStyle = '#9aa3b0';
      ctx.fillText(label.toUpperCase(), cx, Math.min(h - 11, cy + r + 16));
    }
    ctx.textAlign = 'left';
  },

  toggle(ctx, state) {
    const { width: w, height: h, value, label, accent, hovered, pressed } = state;
    const yOff = pressed ? 0.5 : 0;
    const g = ctx.createLinearGradient(0, yOff, 0, h);
    g.addColorStop(0, hovered ? '#464d58' : '#3a404a');
    g.addColorStop(1, '#24282f');
    ctx.fillStyle = g;
    ctx.beginPath();
    ctx.roundRect(0.5, 0.5 + yOff, w - 1, h - 1 - yOff, 2);
    ctx.fill();
    ctx.strokeStyle = value ? accent : '#565e6b';
    ctx.lineWidth = 1;
    ctx.stroke();

    // Recessed glowing hardware LED bezel
    const ledX = 12;
    const ledY = h / 2 + yOff * 0.5;
    ctx.fillStyle = '#0c0e11';
    ctx.beginPath();
    ctx.arc(ledX, ledY, 4.8, 0, Math.PI * 2);
    ctx.fill();
    if (value) {
      ctx.fillStyle = withAlpha(accent, 0.35);
      ctx.beginPath();
      ctx.arc(ledX, ledY, 7.2, 0, Math.PI * 2);
      ctx.fill();
      const lg = ctx.createRadialGradient(ledX - 1, ledY - 1, 0.5, ledX, ledY, 3.6);
      lg.addColorStop(0, '#ffffff');
      lg.addColorStop(0.45, accent);
      lg.addColorStop(1, mixHex(accent, '#000000', 0.4));
      ctx.fillStyle = lg;
    } else {
      ctx.fillStyle = '#262b33';
    }
    ctx.beginPath();
    ctx.arc(ledX, ledY, 3.4, 0, Math.PI * 2);
    ctx.fill();

    ctx.font = '600 10.5px system-ui, sans-serif';
    ctx.fillStyle = value ? '#f3f6fa' : '#b2bac6';
    ctx.textBaseline = 'middle';
    ctx.textAlign = 'left';
    ctx.fillText(label, 23, h / 2 + yOff * 0.5);
  },

  button(ctx, state) {
    const { width: w, height: h, label, accent, variant, hovered, pressed } = state;
    const isAccent = variant === 'accent' || variant === 'primary';
    const g = ctx.createLinearGradient(0, 0, 0, h);
    if (pressed) {
      g.addColorStop(0, isAccent ? mixHex(accent, '#000000', 0.35) : '#1f232a');
      g.addColorStop(1, isAccent ? mixHex(accent, '#000000', 0.15) : '#2e333c');
    } else if (isAccent) {
      g.addColorStop(
        0,
        hovered ? mixHex(accent, '#ffffff', 0.16) : mixHex(accent, '#ffffff', 0.08),
      );
      g.addColorStop(1, mixHex(accent, '#000000', 0.22));
    } else {
      g.addColorStop(0, hovered ? '#505764' : '#424854');
      g.addColorStop(1, '#262a32');
    }
    ctx.fillStyle = g;
    ctx.beginPath();
    ctx.roundRect(0.5, 0.5, w - 1, h - 1, 2);
    ctx.fill();
    ctx.strokeStyle = isAccent ? mixHex(accent, '#ffffff', 0.25) : '#606876';
    ctx.lineWidth = 1;
    ctx.stroke();

    // Top brushed specular bevel
    if (!pressed) {
      ctx.fillStyle = 'rgba(255,255,255,0.14)';
      ctx.fillRect(2, 1.5, Math.max(0, w - 4), 1);
    }

    ctx.font = '600 11px system-ui, sans-serif';
    ctx.fillStyle = isAccent ? '#121417' : '#eef1f6';
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillText(label, w / 2, h / 2 + (pressed ? 0.5 : 0));
    ctx.textAlign = 'left';
  },

  panelChrome(ctx, w, h) {
    drawEurorackScrew(ctx, 8, 8, 3.2);
    drawEurorackScrew(ctx, w - 8, 8, 3.2);
    drawEurorackScrew(ctx, 8, h - 8, 3.2);
    drawEurorackScrew(ctx, w - 8, h - 8, 3.2);
  },
});

// ── 5 Curated Built-In Manifold Theme Presets ────────────────────────────────

const BASE_STUDIO_PALETTE = Object.freeze({
  blue: Object.freeze({ colour: '#5b8ec9', bg: '#192a3d' }),
  cyan: Object.freeze({ colour: '#3fa7b8', bg: '#122c33' }),
  violet: Object.freeze({ colour: '#8f6ce0', bg: '#231b38' }),
  pink: Object.freeze({ colour: '#c95c82', bg: '#331926' }),
  amber: Object.freeze({ colour: '#d99a32', bg: '#302310' }),
  green: Object.freeze({ colour: '#52a666', bg: '#152e1d' }),
  red: Object.freeze({ colour: '#d95757', bg: '#331618' }),
});

export const THEME_PRESETS = Object.freeze({
  'manifold-slate': Object.freeze({
    id: 'manifold-slate',
    name: 'Manifold Slate',
    mode: 'dark',
    description:
      'Refined original Manifold slate chassis with paired tinted slider tracks and LED toggles.',
    surfaces: Object.freeze({
      canvas: '#0d121c',
      panel: '#141b28',
      panelAlt: '#101622',
      well: '#0a0f18',
      control: '#1c2536',
      controlHover: '#243047',
      controlActive: '#2c3b56',
      border: '#253247',
      borderStrong: '#364866',
      grid: '#1c2638',
    }),
    ink: Object.freeze({
      text: '#e6edf6',
      muted: '#8ea0b8',
      dim: '#5e7089',
      accentInk: '#09111a',
    }),
    accent: '#38bdf8',
    accentAlt: '#a78bfa',
    status: Object.freeze({
      live: '#4ade80',
      warn: '#fbbf24',
      err: '#f87171',
    }),
    radii: Object.freeze({
      card: 3,
      control: 2,
      well: 2,
    }),
    spacing: Object.freeze({
      gutter: 8,
      cardPad: 10,
      controlGap: 6,
      controlHeight: 24,
    }),
    typography: Object.freeze({
      ui: 'system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif',
      mono: 'ui-monospace, SFMono-Regular, Menlo, Consolas, monospace',
    }),
    trackStyle: 'tinted',
    toggleStyle: 'led',
    knobStyle: 'arc',
    palette: Object.freeze({
      blue: Object.freeze({ colour: '#38bdf8', bg: '#173047' }),
      cyan: Object.freeze({ colour: '#22d3ee', bg: '#10313b' }),
      violet: Object.freeze({ colour: '#a78bfa', bg: '#261e40' }),
      pink: Object.freeze({ colour: '#f472b6', bg: '#38192c' }),
      amber: Object.freeze({ colour: '#fbbf24', bg: '#36270e' }),
      green: Object.freeze({ colour: '#4ade80', bg: '#143322' }),
      red: Object.freeze({ colour: '#f87171', bg: '#38181b' }),
    }),
    renderers: Object.freeze({}),
  }),

  'studio-charcoal': Object.freeze({
    id: 'studio-charcoal',
    name: 'Studio Charcoal',
    mode: 'dark',
    description: 'Neutral matte charcoal DAW desk with recessed wells and warm amber active state.',
    surfaces: Object.freeze({
      canvas: '#19191b',
      panel: '#232326',
      panelAlt: '#1e1e21',
      well: '#121214',
      control: '#2e2e33',
      controlHover: '#38383f',
      controlActive: '#42424a',
      border: '#34343a',
      borderStrong: '#4a4a52',
      grid: '#28282d',
    }),
    ink: Object.freeze({
      text: '#f0f0f3',
      muted: '#9b9ba4',
      dim: '#6c6c75',
      accentInk: '#121214',
    }),
    accent: '#f59e0b',
    accentAlt: '#5b8ec9',
    status: Object.freeze({
      live: '#52a666',
      warn: '#f59e0b',
      err: '#d95757',
    }),
    radii: Object.freeze({
      card: 3,
      control: 2,
      well: 2,
    }),
    spacing: Object.freeze({
      gutter: 6,
      cardPad: 9,
      controlGap: 5,
      controlHeight: 24,
    }),
    typography: Object.freeze({
      ui: 'system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif',
      mono: 'ui-monospace, SFMono-Regular, Menlo, Consolas, monospace',
    }),
    trackStyle: 'recessed',
    toggleStyle: 'led',
    knobStyle: 'arc',
    palette: Object.freeze({
      blue: Object.freeze({ colour: '#5b8ec9', bg: '#121214' }),
      cyan: Object.freeze({ colour: '#47a3a3', bg: '#121214' }),
      violet: Object.freeze({ colour: '#8f6ce0', bg: '#121214' }),
      pink: Object.freeze({ colour: '#bf5e7e', bg: '#121214' }),
      amber: Object.freeze({ colour: '#d99a32', bg: '#121214' }),
      green: Object.freeze({ colour: '#5aa65b', bg: '#121214' }),
      red: Object.freeze({ colour: '#d95757', bg: '#121214' }),
    }),
    renderers: Object.freeze({}),
  }),

  eurorack: Object.freeze({
    id: 'eurorack',
    name: 'Eurorack Hardware',
    mode: 'dark',
    description:
      'Tactile skeuomorphic pack: anodized faceplates, grooved fader caps, knurled dials, recessed LEDs.',
    surfaces: Object.freeze({
      canvas: '#1a1c20',
      panel: '#282c33',
      panelAlt: '#22252b',
      well: '#121418',
      control: '#363b45',
      controlHover: '#434956',
      controlActive: '#2a2e36',
      border: '#49505e',
      borderStrong: '#646d7e',
      grid: '#21252b',
    }),
    ink: Object.freeze({
      text: '#eef1f6',
      muted: '#a4adb9',
      dim: '#737c89',
      accentInk: '#121417',
    }),
    accent: '#ff8a2a',
    accentAlt: '#3ec7b8',
    status: Object.freeze({
      live: '#4cd964',
      warn: '#ffae2a',
      err: '#ff4d4f',
    }),
    radii: Object.freeze({
      card: 2,
      control: 2,
      well: 2,
    }),
    spacing: Object.freeze({
      gutter: 6,
      cardPad: 10,
      controlGap: 6,
      controlHeight: 26,
    }),
    typography: Object.freeze({
      ui: 'system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif',
      mono: 'ui-monospace, SFMono-Regular, Menlo, Consolas, monospace',
    }),
    trackStyle: 'grooved',
    toggleStyle: 'led',
    knobStyle: 'hardware',
    palette: BASE_STUDIO_PALETTE,
    renderers: EURORACK_RENDERERS,
  }),

  'daylight-lab': Object.freeze({
    id: 'daylight-lab',
    name: 'Daylight Lab',
    mode: 'light',
    description:
      'Warm industrial alabaster & stone instrument surface with crisp graphite ink and Rams accents.',
    surfaces: Object.freeze({
      canvas: '#e3dfd6',
      panel: '#f4f1ea',
      panelAlt: '#ece8df',
      well: '#dbd6ca',
      control: '#e6e2d8',
      controlHover: '#dcd7cb',
      controlActive: '#cfc9bc',
      border: '#c4beb0',
      borderStrong: '#9f9889',
      grid: '#d3cec2',
    }),
    ink: Object.freeze({
      text: '#1a1c20',
      muted: '#575b63',
      dim: '#7f838b',
      accentInk: '#ffffff',
    }),
    accent: '#d94826',
    accentAlt: '#2463a6',
    status: Object.freeze({
      live: '#267a48',
      warn: '#c07a10',
      err: '#c6362c',
    }),
    radii: Object.freeze({
      card: 3,
      control: 2,
      well: 2,
    }),
    spacing: Object.freeze({
      gutter: 7,
      cardPad: 10,
      controlGap: 6,
      controlHeight: 24,
    }),
    typography: Object.freeze({
      ui: 'system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif',
      mono: 'ui-monospace, SFMono-Regular, Menlo, Consolas, monospace',
    }),
    trackStyle: 'tinted',
    toggleStyle: 'switch',
    knobStyle: 'arc',
    palette: Object.freeze({
      blue: Object.freeze({ colour: '#669cd4', bg: '#d6e1ec' }),
      cyan: Object.freeze({ colour: '#4fa8a5', bg: '#d3e5e4' }),
      violet: Object.freeze({ colour: '#9977c7', bg: '#e1daeb' }),
      pink: Object.freeze({ colour: '#d46c8e', bg: '#ecd8df' }),
      amber: Object.freeze({ colour: '#dfa238', bg: '#eee3cd' }),
      green: Object.freeze({ colour: '#55ab76', bg: '#d4e6db' }),
      red: Object.freeze({ colour: '#db6558', bg: '#eed8d5' }),
    }),
    renderers: Object.freeze({}),
  }),

  phosphor: Object.freeze({
    id: 'phosphor',
    name: 'Phosphor Terminal',
    mode: 'dark',
    description:
      'Obsidian zero-radius technical deck with hairline grid dividers and high-contrast phosphor traces.',
    surfaces: Object.freeze({
      canvas: '#08090a',
      panel: '#0e1012',
      panelAlt: '#0a0c0e',
      well: '#040506',
      control: '#15191d',
      controlHover: '#1d2329',
      controlActive: '#262e36',
      border: '#242c30',
      borderStrong: '#3c4a52',
      grid: '#171d20',
    }),
    ink: Object.freeze({
      text: '#e8f0ec',
      muted: '#7f9390',
      dim: '#4d5d5b',
      accentInk: '#060808',
    }),
    accent: '#ffb000',
    accentAlt: '#1ee6c2',
    status: Object.freeze({
      live: '#2ee67a',
      warn: '#ffb000',
      err: '#ff495c',
    }),
    radii: Object.freeze({
      card: 0,
      control: 0,
      well: 0,
    }),
    spacing: Object.freeze({
      gutter: 5,
      cardPad: 8,
      controlGap: 5,
      controlHeight: 23,
    }),
    typography: Object.freeze({
      ui: 'ui-monospace, SFMono-Regular, Menlo, Consolas, monospace',
      mono: 'ui-monospace, SFMono-Regular, Menlo, Consolas, monospace',
    }),
    trackStyle: 'recessed',
    toggleStyle: 'led',
    knobStyle: 'arc',
    palette: Object.freeze({
      blue: Object.freeze({ colour: '#26c6ff', bg: '#050607' }),
      cyan: Object.freeze({ colour: '#1ee6c2', bg: '#050607' }),
      violet: Object.freeze({ colour: '#b47cff', bg: '#050607' }),
      pink: Object.freeze({ colour: '#ff5294', bg: '#050607' }),
      amber: Object.freeze({ colour: '#ffb000', bg: '#050607' }),
      green: Object.freeze({ colour: '#2ee67a', bg: '#050607' }),
      red: Object.freeze({ colour: '#ff495c', bg: '#050607' }),
    }),
    renderers: Object.freeze({}),
  }),
});

let defaultTheme = THEME_PRESETS['manifold-slate'];
const themeListeners = new Set();

function mergeTheme(base, overrides = {}) {
  if (!overrides || typeof overrides !== 'object') return base;
  return {
    ...base,
    ...overrides,
    surfaces: { ...base.surfaces, ...(overrides.surfaces ?? {}) },
    ink: { ...base.ink, ...(overrides.ink ?? {}) },
    status: { ...base.status, ...(overrides.status ?? {}) },
    radii: { ...base.radii, ...(overrides.radii ?? {}) },
    spacing: { ...base.spacing, ...(overrides.spacing ?? {}) },
    typography: { ...base.typography, ...(overrides.typography ?? {}) },
    palette: { ...base.palette, ...(overrides.palette ?? {}) },
    renderers: { ...base.renderers, ...(overrides.renderers ?? {}) },
  };
}

export function createTheme(baseOrName = 'manifold-slate', overrides = {}) {
  const base =
    typeof baseOrName === 'string'
      ? (THEME_PRESETS[baseOrName] ?? THEME_PRESETS['manifold-slate'])
      : mergeTheme(THEME_PRESETS['manifold-slate'], baseOrName);
  return mergeTheme(base, overrides);
}

export function listThemes() {
  return Object.values(THEME_PRESETS).map((t) => ({
    id: t.id,
    name: t.name,
    mode: t.mode,
    description: t.description,
  }));
}

function writeCssTokens(element, theme) {
  if (!element?.style?.setProperty) return;
  const s = element.style;
  s.setProperty('--mf-bg', theme.surfaces.canvas);
  s.setProperty('--mf-surface', theme.surfaces.panel);
  s.setProperty('--mf-surface-alt', theme.surfaces.panelAlt);
  s.setProperty('--mf-surface-well', theme.surfaces.well);
  s.setProperty('--mf-control', theme.surfaces.control);
  s.setProperty('--mf-control-hover', theme.surfaces.controlHover);
  s.setProperty('--mf-control-active', theme.surfaces.controlActive);
  s.setProperty('--mf-border', theme.surfaces.border);
  s.setProperty('--mf-border-strong', theme.surfaces.borderStrong);
  s.setProperty('--mf-grid', theme.surfaces.grid);
  s.setProperty('--mf-text', theme.ink.text);
  s.setProperty('--mf-text-muted', theme.ink.muted);
  s.setProperty('--mf-text-dim', theme.ink.dim);
  s.setProperty('--mf-accent', theme.accent);
  s.setProperty('--mf-accent-alt', theme.accentAlt);
  s.setProperty('--mf-accent-ink', theme.ink.accentInk);
  s.setProperty('--mf-green', theme.status.live);
  s.setProperty('--mf-amber', theme.status.warn);
  s.setProperty('--mf-red', theme.status.err);
  s.setProperty('--mf-radius-card', `${theme.radii.card}px`);
  s.setProperty('--mf-radius-control', `${theme.radii.control}px`);
  s.setProperty('--mf-radius-well', `${theme.radii.well}px`);
  s.setProperty('--mf-gutter', `${theme.spacing.gutter}px`);
  s.setProperty('--mf-card-pad', `${theme.spacing.cardPad}px`);
  s.setProperty('--mf-control-gap', `${theme.spacing.controlGap}px`);
  s.setProperty('--mf-control-h', `${theme.spacing.controlHeight}px`);
  s.setProperty('--mf-font', theme.typography.ui);
  s.setProperty('--mf-mono', theme.typography.mono);
  if (typeof element.setAttribute === 'function') {
    element.setAttribute('data-mf-theme', theme.id);
    element.setAttribute('data-mf-mode', theme.mode);
  }
}

export function notifyThemeChange() {
  for (const fn of [...themeListeners]) {
    try {
      fn();
    } catch {}
  }
}

export function setDefaultTheme(themeOrName, overrides) {
  defaultTheme = createTheme(themeOrName, overrides);
  const root = globalThis.document?.documentElement;
  if (root) {
    root.__mfTheme = defaultTheme;
    writeCssTokens(root, defaultTheme);
  }
  notifyThemeChange();
  return defaultTheme;
}

export function applyTheme(element, themeOrName, overrides) {
  const theme = createTheme(themeOrName, overrides);
  const target = element ?? globalThis.document?.documentElement;
  if (target) {
    target.__mfTheme = theme;
    writeCssTokens(target, theme);
    if (target === globalThis.document?.documentElement || target === globalThis.document?.body) {
      defaultTheme = theme;
    }
  }
  notifyThemeChange();
  return theme;
}

export function resolveTheme(element) {
  let cur = element ?? null;
  while (cur) {
    if (cur.__mfTheme) return cur.__mfTheme;
    cur = cur.parentElement ?? null;
  }
  return globalThis.document?.documentElement?.__mfTheme ?? defaultTheme;
}

export function onThemeChange(fn) {
  if (typeof fn !== 'function') return () => {};
  themeListeners.add(fn);
  return () => themeListeners.delete(fn);
}

const PALETTE_ALIASES = Object.freeze({
  emerald: 'green',
  mint: 'green',
  lime: 'green',
  teal: 'cyan',
  aqua: 'cyan',
  sky: 'blue',
  indigo: 'blue',
  purple: 'violet',
  lavender: 'violet',
  magenta: 'pink',
  rose: 'pink',
  fuchsia: 'pink',
  orange: 'amber',
  gold: 'amber',
  yellow: 'amber',
  crimson: 'red',
  coral: 'red',
});

export function resolvePalettePair(theme, key) {
  const pal = theme?.palette ?? THEME_PRESETS['manifold-slate'].palette;
  if (!key) return pal.blue;
  if (typeof key === 'string') {
    const k = key.trim().toLowerCase();
    const mapped = pal[k] ?? pal[PALETTE_ALIASES[k]];
    if (mapped) return mapped;
    if (/^(#|rgb|hsl|oklch)/i.test(k)) return { colour: key, bg: theme.surfaces.well };
    return pal.blue;
  }
  return {
    colour: key.colour ?? key.color ?? pal.blue.colour,
    bg: key.bg ?? theme.surfaces.well,
  };
}
