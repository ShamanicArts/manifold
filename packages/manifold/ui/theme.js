// @ts-self-types="./theme.d.ts"
// Unified Manifold ThemeTokens + optional skin renderer hooks.
// Theme presets, palette pairs, and aliases are generated from packages/manifold/ui-spec.json
// so JS (@shamanicarts/manifold/ui) and Rust (crates/manifold-ui) stay 1:1.

import { installFocusModalityTracker } from './a11y.js';
import { DEFAULT_THEME_ID, PALETTE_ALIASES, THEME_SPEC } from './ui-spec.generated.js';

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

export function relativeLuminance(hex) {
  const [r, g, b] = hexToRgb(hex);
  const lin = (c) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

export function isLightColor(hex) {
  return relativeLuminance(hex) > 0.32;
}

function rgbToHex(r, g, b) {
  return `#${[r, g, b]
    .map((c) =>
      Math.round(clamp(c, 0, 255))
        .toString(16)
        .padStart(2, '0'),
    )
    .join('')}`;
}

function isHexColor(value) {
  return (
    typeof value === 'string' && /^#[0-9a-f]{3}([0-9a-f]{3}([0-9a-f]{2})?)?$/i.test(value.trim())
  );
}

function desaturateHex(hex, amount = 0.75) {
  const [r, g, b] = hexToRgb(hex);
  const luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
  const k = clamp(amount, 0, 1);
  return rgbToHex(r + (luma - r) * k, g + (luma - g) * k, b + (luma - b) * k);
}

function contrastRatio(hexA, hexB) {
  const l1 = relativeLuminance(hexA);
  const l2 = relativeLuminance(hexB);
  const hi = Math.max(l1, l2);
  const lo = Math.min(l1, l2);
  return (hi + 0.05) / (lo + 0.05);
}

function solveContrastHex(startHex, targetHex, bgHexes, minRatio) {
  const bgs = (Array.isArray(bgHexes) ? bgHexes : [bgHexes]).filter(isHexColor);
  if (!isHexColor(startHex) || bgs.length === 0) return startHex;
  const minCr = (c) => Math.min(...bgs.map((bg) => contrastRatio(c, bg)));
  if (minCr(startHex) >= minRatio) return startHex;
  let lo = 0;
  let hi = 1;
  for (let i = 0; i < 20; i++) {
    const mid = (lo + hi) * 0.5;
    if (minCr(mixHex(startHex, targetHex, mid)) >= minRatio) hi = mid;
    else lo = mid;
  }
  let resolved = mixHex(startHex, targetHex, hi);
  let step = hi;
  while (minCr(resolved) < minRatio && step < 1) {
    step = Math.min(1, step + 0.004);
    resolved = mixHex(startHex, targetHex, step);
  }
  return resolved;
}

function bestPurePoleForBgs(bgs) {
  const list = (Array.isArray(bgs) ? bgs : [bgs]).filter(isHexColor);
  if (list.length === 0) return '#ffffff';
  const blackMin = Math.min(...list.map((bg) => contrastRatio('#000000', bg)));
  const whiteMin = Math.min(...list.map((bg) => contrastRatio('#ffffff', bg)));
  return blackMin >= whiteMin ? '#000000' : '#ffffff';
}

function bestPurePole(bgHex) {
  return bestPurePoleForBgs([bgHex]);
}

function solveDimInk(dimHex, textHex, bgHex, minRatio = 4.55) {
  if (!isHexColor(dimHex) || !isHexColor(bgHex)) return dimHex;
  if (contrastRatio(dimHex, bgHex) >= 4.5) return dimHex;
  const lightBg = isLightColor(bgHex);
  const fallback = lightBg ? '#000000' : '#ffffff';
  const preferred = isHexColor(textHex) ? textHex : fallback;
  let solved = solveContrastHex(dimHex, preferred, bgHex, minRatio);
  if (contrastRatio(solved, bgHex) >= 4.5) return solved;
  solved = solveContrastHex(dimHex, fallback, bgHex, minRatio);
  if (contrastRatio(solved, bgHex) >= 4.5) return solved;
  solved = solveContrastHex(dimHex, bestPurePole(bgHex), bgHex, minRatio);
  if (contrastRatio(solved, bgHex) >= 4.5) return solved;
  return solveContrastHex(dimHex, bestPurePole(bgHex), bgHex, 4.6);
}

function solveBorderStrong(borderHex, textHex, panelHex, minRatio = 3.05) {
  if (!isHexColor(borderHex) || !isHexColor(panelHex)) return borderHex;
  if (contrastRatio(borderHex, panelHex) >= 3.0) return borderHex;
  const lightBg = isLightColor(panelHex);
  const fallback = lightBg ? '#000000' : '#ffffff';
  const preferred = isHexColor(textHex) ? textHex : fallback;
  let solved = solveContrastHex(borderHex, preferred, panelHex, minRatio);
  if (contrastRatio(solved, panelHex) >= 3.0) return solved;
  solved = solveContrastHex(borderHex, fallback, panelHex, minRatio);
  if (contrastRatio(solved, panelHex) >= 3.0) return solved;
  solved = solveContrastHex(borderHex, bestPurePole(panelHex), panelHex, minRatio);
  if (contrastRatio(solved, panelHex) >= 3.0) return solved;
  return solveContrastHex(borderHex, bestPurePole(panelHex), panelHex, 3.1);
}

function solveSurfaceAccent(accentHex, panelHex, mode, minRatio = 3.05) {
  if (!isHexColor(accentHex) || !isHexColor(panelHex)) return accentHex;
  if (contrastRatio(accentHex, panelHex) >= 3.0) return accentHex;
  const lightBg = mode === 'light' || isLightColor(panelHex);
  const preferred = lightBg ? '#0b1017' : '#ffffff';
  let solved = solveContrastHex(accentHex, preferred, panelHex, minRatio);
  if (contrastRatio(solved, panelHex) >= 3.0) return solved;
  solved = solveContrastHex(accentHex, bestPurePole(panelHex), panelHex, minRatio);
  if (contrastRatio(solved, panelHex) >= 3.0) return solved;
  return solveContrastHex(accentHex, bestPurePole(panelHex), panelHex, 3.3);
}

function solveAccentInk(accentHex, rawInkHex, minRatio = 4.55) {
  if (!isHexColor(accentHex)) return isHexColor(rawInkHex) ? rawInkHex : '#0b1017';
  if (isHexColor(rawInkHex) && contrastRatio(rawInkHex, accentHex) >= 4.5) return rawInkHex;
  let pole =
    contrastRatio('#0b1017', accentHex) >= contrastRatio('#ffffff', accentHex)
      ? '#0b1017'
      : '#ffffff';
  if (contrastRatio(pole, accentHex) < 4.5) {
    pole = bestPurePole(accentHex);
  }
  if (isHexColor(rawInkHex)) {
    const solved = solveContrastHex(rawInkHex, pole, accentHex, Math.max(4.5, minRatio));
    if (contrastRatio(solved, accentHex) >= 4.5) return solved;
  }
  return pole;
}

function solveDisabledInk(inkHex, bgHex) {
  if (!isHexColor(bgHex)) return inkHex ?? '#676b70';
  const lightBg = isLightColor(bgHex);
  const baseStart = desaturateHex(bgHex, 0.35);
  let pole = isHexColor(inkHex) ? desaturateHex(inkHex, 0.8) : lightBg ? '#111317' : '#eef2f7';
  if (contrastRatio(pole, bgHex) < 3.2 || isLightColor(pole) === lightBg) {
    pole = lightBg ? '#111317' : '#eef2f7';
  }
  let solved = solveContrastHex(baseStart, pole, bgHex, 3.2);
  if (contrastRatio(solved, bgHex) < 3.1) {
    solved = solveContrastHex(baseStart, lightBg ? '#000000' : '#ffffff', bgHex, 3.2);
  }
  return solved;
}

function solvePaletteText(hueHex, surfaces, ink, mode, surface = 'panel') {
  if (!isHexColor(hueHex)) return hueHex;
  const inWell = surface === 'well';
  const bgs = inWell ? [surfaces.well] : [surfaces.panel, surfaces.panelAlt].filter(isHexColor);
  if (bgs.length === 0) return hueHex;
  const minCr = (c) => Math.min(...bgs.map((bg) => contrastRatio(c, bg)));
  if (minCr(hueHex) >= 4.5) return hueHex;
  const lightBg = inWell
    ? isLightColor(surfaces.well)
    : mode === 'light' || isLightColor(surfaces.panel);
  const primaryPole = lightBg ? '#0b1017' : '#ffffff';
  const fallbackPole = lightBg
    ? isHexColor(ink?.text) && !isLightColor(ink.text)
      ? ink.text
      : '#000000'
    : '#ffffff';
  let solved = solveContrastHex(hueHex, primaryPole, bgs, 4.55);
  if (minCr(solved) < 4.5) {
    solved = solveContrastHex(hueHex, fallbackPole, bgs, 4.55);
  }
  if (minCr(solved) < 4.5) {
    solved = solveContrastHex(hueHex, bestPurePoleForBgs(bgs), bgs, 4.55);
  }
  return solved;
}

export function contrastInk(bgHex, theme) {
  const lightBg = isLightColor(bgHex);
  if (theme) {
    if (lightBg) {
      return isLightColor(theme.ink.text) ? '#14171c' : theme.ink.text;
    }
    return isLightColor(theme.ink.wellText ?? theme.ink.text)
      ? (theme.ink.wellText ?? theme.ink.text)
      : '#f2f5fa';
  }
  return lightBg ? '#14171c' : '#f2f5fa';
}

/** Invoke an optional `spec.onMount(handle)` lifecycle hook (used by `createBindings`). */
export function finishMount(handle, spec) {
  const doc = handle?.element?.ownerDocument ?? globalThis.document;
  if (doc) installFocusModalityTracker(doc);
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
      modColourR,
      modRightAlpha = 0.72,
      modRange = null,
      modRangeColour,
      modLive = null,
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

    // Static modulation range preview + live mono/stereo modulation bars along top rim
    if (modRange) {
      const rx1 = Math.round(6 + trackW * modRange.min);
      const rx2 = Math.round(6 + trackW * modRange.max);
      ctx.save();
      ctx.globalAlpha = 0.28;
      ctx.fillStyle = modRangeColour || modColour || colour;
      ctx.fillRect(rx1, 1, Math.max(2, rx2 - rx1), 3.5);
      ctx.restore();
    }
    if (modLive?.active) {
      const startX = Math.round(6 + trackW * unit);
      if (!modLive.stereo) {
        const endX = Math.round(6 + trackW * modLive.endL);
        ctx.fillStyle = modColour || colour;
        ctx.fillRect(Math.min(startX, endX), 1, Math.max(2, Math.abs(endX - startX)), 2.5);
      } else {
        ctx.save();
        if (Math.abs(modLive.endL - unit) >= 1e-3) {
          const endXL = Math.round(6 + trackW * modLive.endL);
          ctx.globalAlpha = 1;
          ctx.fillStyle = modColour || colour;
          ctx.fillRect(Math.min(startX, endXL), 1, Math.max(2, Math.abs(endXL - startX)), 1.5);
        }
        if (Math.abs(modLive.endR - unit) >= 1e-3) {
          const endXR = Math.round(6 + trackW * modLive.endR);
          ctx.globalAlpha = modRightAlpha;
          ctx.fillStyle = modColourR || modColour || colour;
          ctx.fillRect(Math.min(startX, endXR), 3, Math.max(2, Math.abs(endXR - startX)), 1.5);
        }
        ctx.restore();
      }
    } else if (Math.abs(modDepth) > 0.005) {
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

// ── Curated Built-In Manifold Theme Presets (generated from ui-spec.json) ────

function deriveWellTokens(surfaces, ink) {
  const wellLight = isLightColor(surfaces.well);
  const panelLight = isLightColor(surfaces.panel);
  const wellControl =
    surfaces.wellControl ??
    (wellLight && panelLight
      ? mixHex(surfaces.well, surfaces.panel, 0.52)
      : mixHex(surfaces.well, wellLight ? '#000000' : '#ffffff', 0.11));
  const wellBorder =
    surfaces.wellBorder ?? mixHex(surfaces.well, wellLight ? '#000000' : '#ffffff', 0.18);
  const wellText =
    ink.wellText ?? (wellLight === panelLight ? ink.text : wellLight ? '#14171c' : '#eef3f8');
  const wellMuted =
    ink.wellMuted ?? (wellLight === panelLight ? ink.muted : wellLight ? '#4a505c' : '#a4b5c4');
  const wellDim =
    ink.wellDim ?? solveDimInk(mixHex(wellMuted, surfaces.well, 0.36), wellText, surfaces.well);
  const wellDisabled = ink.wellDisabled ?? solveDisabledInk(wellText, surfaces.well);
  return { wellControl, wellBorder, wellText, wellMuted, wellDim, wellDisabled };
}

function buildThemePreset(raw, renderers = {}) {
  const mode = raw.mode ?? 'dark';
  const panelLight = isLightColor(raw.surfaces.panel);
  const elevated =
    raw.surfaces.elevated ?? mixHex(raw.surfaces.panel, '#ffffff', panelLight ? 0.4 : 0.05);
  const borderSubtle =
    raw.surfaces.borderSubtle ?? mixHex(raw.surfaces.panel, raw.surfaces.border, 0.55);
  const disabledSurface =
    raw.surfaces.disabled ?? mixHex(raw.surfaces.panel, raw.surfaces.control, 0.45);
  const borderStrong = solveBorderStrong(
    raw.surfaces.borderStrong,
    raw.ink.text,
    raw.surfaces.panel,
  );
  const dim = solveDimInk(raw.ink.dim, raw.ink.text, raw.surfaces.panel);
  const {
    wellControl,
    wellBorder,
    wellText,
    wellMuted,
    wellDisabled,
    wellDim: derivedWellDim,
  } = deriveWellTokens(raw.surfaces, raw.ink);
  const wellDim = solveDimInk(derivedWellDim, wellText, raw.surfaces.well);
  const disabledInk = raw.ink.disabled ?? solveDisabledInk(raw.ink.text, raw.surfaces.panel);
  const accent = solveSurfaceAccent(raw.accent, raw.surfaces.panel, mode);
  const accentInk = solveAccentInk(accent, raw.ink.accentInk);
  const surfaces = Object.freeze({
    ...raw.surfaces,
    elevated,
    borderSubtle,
    borderStrong,
    disabled: disabledSurface,
    wellControl,
    wellBorder,
  });
  const inverse = raw.ink.inverse ?? '#ffffff';
  const draftInk = {
    ...raw.ink,
    disabled: disabledInk,
    dim,
    wellText,
    wellMuted,
    wellDim,
    wellDisabled,
    accentInk,
    inverse,
  };
  const accentMoved = accent !== raw.accent;
  const accentBgs = [surfaces.panel, surfaces.panelAlt].filter(isHexColor);
  const rawAccentText = !accentMoved && isHexColor(raw.ink.accentText) ? raw.ink.accentText : null;
  let accentText = rawAccentText ?? solvePaletteText(accent, surfaces, draftInk, mode, 'panel');
  if (
    accentBgs.length > 0 &&
    Math.min(...accentBgs.map((bg) => contrastRatio(accentText, bg))) < 4.5
  ) {
    accentText = solvePaletteText(accentText, surfaces, draftInk, mode, 'panel');
  }
  let wellAccent = isHexColor(raw.ink.wellAccent) ? raw.ink.wellAccent : accent;
  if (contrastRatio(wellAccent, surfaces.well) < 3.0) {
    wellAccent = solvePaletteText(wellAccent, surfaces, draftInk, mode, 'well');
    if (contrastRatio(wellAccent, surfaces.well) < 3.0) {
      wellAccent = solveSurfaceAccent(wellAccent, surfaces.well, mode);
    }
  }
  const ink = Object.freeze({
    ...draftInk,
    accentText,
    wellAccent,
  });
  const meter = raw.meter ?? {
    low: raw.status.live,
    mid: raw.status.warn,
    hot: raw.status.err,
  };
  const bands = raw.bands ?? {
    low: raw.palette.red?.colour ?? raw.status.err,
    mid: raw.palette.green?.colour ?? raw.status.live,
    high: raw.palette.cyan?.colour ?? raw.accent,
  };
  const palette = Object.freeze(
    Object.fromEntries(
      Object.entries(raw.palette).map(([k, v]) => [
        k,
        Object.freeze({
          ...v,
          ink: v.ink ?? contrastInk(v.colour, { ink }),
          text: v.text ?? solvePaletteText(v.colour, surfaces, ink, mode, 'panel'),
        }),
      ]),
    ),
  );
  return Object.freeze({
    id: raw.id,
    name: raw.name,
    category: raw.category ?? 'studio',
    mode,
    description: raw.description,
    surfaces,
    ink,
    accent,
    accentAlt: raw.accentAlt,
    status: Object.freeze({ ...raw.status }),
    glow: typeof raw.glow === 'number' ? raw.glow : mode === 'light' ? 0.08 : 0.22,
    meter: Object.freeze({ ...meter }),
    bands: Object.freeze({ ...bands }),
    radii: Object.freeze({ ...raw.radii }),
    spacing: Object.freeze({ ...raw.spacing }),
    typography: Object.freeze({ ...raw.typography }),
    trackStyle: raw.trackStyle,
    toggleStyle: raw.toggleStyle,
    knobStyle: raw.knobStyle,
    palette,
    renderers: Object.freeze(renderers),
  });
}

export const THEME_PRESETS = Object.freeze(
  Object.fromEntries(
    Object.entries(THEME_SPEC).map(([id, raw]) => [
      id,
      buildThemePreset(raw, id === 'eurorack' ? EURORACK_RENDERERS : {}),
    ]),
  ),
);

const customThemes = new Map();

export function registerTheme(id, spec, overrides = {}) {
  const key = String(id ?? '').trim();
  if (!key) throw new Error('registerTheme requires a non-empty theme id');
  const resolved = createTheme(spec, { ...overrides, id: key });
  customThemes.set(key, Object.freeze(resolved));
  return customThemes.get(key);
}

let defaultTheme = THEME_PRESETS[DEFAULT_THEME_ID];
const themeListeners = new Set();

function normalizeOverrides(overrides = {}) {
  if (!overrides || typeof overrides !== 'object') return {};
  const surfaces = { ...(overrides.surfaces ?? {}) };
  for (const key of [
    'canvas',
    'panel',
    'panelAlt',
    'elevated',
    'well',
    'wellControl',
    'wellBorder',
    'control',
    'controlHover',
    'controlActive',
    'disabled',
    'border',
    'borderSubtle',
    'borderStrong',
    'grid',
  ]) {
    if (typeof overrides[key] === 'string') surfaces[key] = overrides[key];
  }
  const ink = { ...(overrides.ink ?? {}) };
  if (typeof overrides.text === 'string') ink.text = overrides.text;
  if (typeof overrides.textMuted === 'string') ink.muted = overrides.textMuted;
  if (typeof overrides.textDim === 'string') ink.dim = overrides.textDim;
  if (typeof overrides.inkDisabled === 'string') ink.disabled = overrides.inkDisabled;
  if (typeof overrides.accentInk === 'string') ink.accentInk = overrides.accentInk;
  if (typeof overrides.accentText === 'string') ink.accentText = overrides.accentText;
  if (typeof overrides.wellAccent === 'string') ink.wellAccent = overrides.wellAccent;
  if (typeof overrides.wellText === 'string') ink.wellText = overrides.wellText;
  if (typeof overrides.wellMuted === 'string') ink.wellMuted = overrides.wellMuted;
  if (typeof overrides.wellDim === 'string') ink.wellDim = overrides.wellDim;
  if (typeof overrides.wellDisabled === 'string') ink.wellDisabled = overrides.wellDisabled;
  if (typeof overrides.inkInverse === 'string') ink.inverse = overrides.inkInverse;
  const radii = { ...(overrides.radii ?? {}) };
  if (typeof overrides.radius === 'number') {
    radii.card = overrides.radius;
    radii.control = Math.max(0, overrides.radius - 1);
    radii.well = Math.max(0, overrides.radius - 1);
  }
  if (typeof overrides.cardRadius === 'number') radii.card = overrides.cardRadius;
  if (typeof overrides.controlRadius === 'number') radii.control = overrides.controlRadius;
  if (typeof overrides.wellRadius === 'number') radii.well = overrides.wellRadius;
  const spacing = { ...(overrides.spacing ?? {}) };
  if (typeof overrides.gutter === 'number') spacing.gutter = overrides.gutter;
  if (typeof overrides.cardPad === 'number') spacing.cardPad = overrides.cardPad;
  if (typeof overrides.controlGap === 'number') spacing.controlGap = overrides.controlGap;
  if (typeof overrides.controlHeight === 'number') spacing.controlHeight = overrides.controlHeight;
  const mode =
    overrides.mode ??
    (typeof overrides.light === 'boolean' ? (overrides.light ? 'light' : 'dark') : undefined);
  return {
    ...overrides,
    ...(mode ? { mode } : {}),
    surfaces,
    ink,
    radii,
    spacing,
  };
}

function combineNormalizedOverrides(first, second) {
  return {
    ...first,
    ...second,
    surfaces: { ...(first.surfaces ?? {}), ...(second.surfaces ?? {}) },
    ink: { ...(first.ink ?? {}), ...(second.ink ?? {}) },
    radii: { ...(first.radii ?? {}), ...(second.radii ?? {}) },
    spacing: { ...(first.spacing ?? {}), ...(second.spacing ?? {}) },
    ...(first.status || second.status
      ? { status: { ...(first.status ?? {}), ...(second.status ?? {}) } }
      : {}),
    ...(first.meter || second.meter
      ? { meter: { ...(first.meter ?? {}), ...(second.meter ?? {}) } }
      : {}),
    ...(first.bands || second.bands
      ? { bands: { ...(first.bands ?? {}), ...(second.bands ?? {}) } }
      : {}),
    ...(first.typography || second.typography
      ? { typography: { ...(first.typography ?? {}), ...(second.typography ?? {}) } }
      : {}),
    ...(first.palette || second.palette
      ? { palette: { ...(first.palette ?? {}), ...(second.palette ?? {}) } }
      : {}),
    ...(first.renderers || second.renderers
      ? { renderers: { ...(first.renderers ?? {}), ...(second.renderers ?? {}) } }
      : {}),
  };
}

function mergeTheme(base, rawOverrides = {}, preNormalized = false) {
  if (!rawOverrides || typeof rawOverrides !== 'object') return base;
  const overrides = preNormalized ? rawOverrides : normalizeOverrides(rawOverrides);
  const nextMode = overrides.mode ?? base.mode;
  const nextSurfaces = { ...base.surfaces, ...overrides.surfaces };
  const nextInk = { ...base.ink, ...overrides.ink };
  const accentOverridden = typeof overrides.accent === 'string';
  let nextAccent = accentOverridden ? overrides.accent : base.accent;
  if (!accentOverridden && (overrides.surfaces.panel || overrides.mode)) {
    nextAccent = solveSurfaceAccent(nextAccent, nextSurfaces.panel, nextMode);
  }
  const accentChanged = nextAccent !== base.accent;
  if ((overrides.surfaces.panel || overrides.surfaces.control) && !overrides.surfaces.disabled) {
    nextSurfaces.disabled = mixHex(nextSurfaces.panel, nextSurfaces.control, 0.45);
  } else if (!nextSurfaces.disabled) {
    nextSurfaces.disabled = mixHex(nextSurfaces.panel, nextSurfaces.control, 0.45);
  }
  if ((overrides.surfaces.panel || overrides.ink.text) && !overrides.ink.disabled) {
    nextInk.disabled = solveDisabledInk(nextInk.text, nextSurfaces.panel);
  } else if (!nextInk.disabled) {
    nextInk.disabled = solveDisabledInk(nextInk.text, nextSurfaces.panel);
  }
  if (overrides.surfaces.well) {
    const derived = deriveWellTokens(
      {
        ...nextSurfaces,
        wellControl: overrides.surfaces.wellControl,
        wellBorder: overrides.surfaces.wellBorder,
      },
      {
        ...nextInk,
        wellText: overrides.ink.wellText,
        wellMuted: overrides.ink.wellMuted,
        wellDim: overrides.ink.wellDim,
        wellDisabled: overrides.ink.wellDisabled,
      },
    );
    if (!overrides.surfaces.wellControl) nextSurfaces.wellControl = derived.wellControl;
    if (!overrides.surfaces.wellBorder) nextSurfaces.wellBorder = derived.wellBorder;
    if (!overrides.ink.wellText) nextInk.wellText = derived.wellText;
    if (!overrides.ink.wellMuted) nextInk.wellMuted = derived.wellMuted;
    if (!overrides.ink.wellDim) nextInk.wellDim = derived.wellDim;
    if (!overrides.ink.wellDisabled) nextInk.wellDisabled = derived.wellDisabled;
  } else {
    if (overrides.ink.wellMuted && !overrides.ink.wellDim) {
      nextInk.wellDim = mixHex(nextInk.wellMuted, nextSurfaces.well, 0.36);
    }
    if ((overrides.ink.wellText || !nextInk.wellDisabled) && !overrides.ink.wellDisabled) {
      nextInk.wellDisabled = solveDisabledInk(nextInk.wellText, nextSurfaces.well);
    }
  }
  if (!overrides.ink.wellDim) {
    nextInk.wellDim = solveDimInk(nextInk.wellDim, nextInk.wellText, nextSurfaces.well);
  }
  if (!overrides.surfaces.borderStrong) {
    nextSurfaces.borderStrong = solveBorderStrong(
      nextSurfaces.borderStrong,
      nextInk.text,
      nextSurfaces.panel,
    );
  }
  if (!overrides.ink.dim) {
    nextInk.dim = solveDimInk(nextInk.dim, nextInk.text, nextSurfaces.panel);
  }
  const surfaceOrModeChanged = Boolean(
    overrides.mode || overrides.surfaces.panel || overrides.surfaces.panelAlt || overrides.ink.text,
  );
  if ((accentChanged || overrides.surfaces.panel || overrides.mode) && !overrides.ink.accentInk) {
    nextInk.accentInk = solveAccentInk(nextAccent, base.ink.accentInk);
  }
  if ((accentChanged || surfaceOrModeChanged) && !overrides.ink.accentText) {
    const startAccentText =
      !accentChanged && isHexColor(base.ink.accentText) ? base.ink.accentText : nextAccent;
    nextInk.accentText = solvePaletteText(
      startAccentText,
      nextSurfaces,
      nextInk,
      nextMode,
      'panel',
    );
  }
  if ((accentChanged || overrides.surfaces.well || overrides.mode) && !overrides.ink.wellAccent) {
    const startWellAccent =
      !accentChanged && isHexColor(base.ink.wellAccent) ? base.ink.wellAccent : nextAccent;
    let wellAccent = startWellAccent;
    if (contrastRatio(wellAccent, nextSurfaces.well) < 3.0) {
      wellAccent = solvePaletteText(wellAccent, nextSurfaces, nextInk, nextMode, 'well');
      if (contrastRatio(wellAccent, nextSurfaces.well) < 3.0) {
        wellAccent = solveSurfaceAccent(wellAccent, nextSurfaces.well, nextMode);
      }
    }
    nextInk.wellAccent = wellAccent;
  }
  const mergedPalette = {};
  for (const [k, v] of Object.entries(base.palette)) {
    mergedPalette[k] = surfaceOrModeChanged
      ? {
          ...v,
          ink: contrastInk(v.colour, { ink: nextInk }),
          text: solvePaletteText(v.colour, nextSurfaces, nextInk, nextMode, 'panel'),
        }
      : { ...v };
  }
  if (overrides.palette && typeof overrides.palette === 'object') {
    for (const [k, v] of Object.entries(overrides.palette)) {
      if (typeof v === 'string') {
        mergedPalette[k] = {
          colour: v,
          bg: overrides.surfaces.well ?? base.surfaces.well,
          ink: contrastInk(v, { ink: nextInk }),
          text: solvePaletteText(v, nextSurfaces, nextInk, nextMode, 'panel'),
        };
      } else if (v && typeof v === 'object') {
        const colour = v.colour ?? v.color ?? base.palette[k]?.colour ?? base.accent;
        mergedPalette[k] = {
          colour,
          bg: v.bg ?? base.palette[k]?.bg ?? base.surfaces.well,
          ink: v.ink ?? contrastInk(colour, { ink: nextInk }),
          text: v.text ?? solvePaletteText(colour, nextSurfaces, nextInk, nextMode, 'panel'),
        };
      }
    }
  }
  const nextStatus = { ...base.status, ...(overrides.status ?? {}) };
  return {
    ...base,
    ...overrides,
    mode: nextMode,
    accent: nextAccent,
    surfaces: nextSurfaces,
    ink: nextInk,
    status: nextStatus,
    meter: {
      ...(base.meter ?? { low: nextStatus.live, mid: nextStatus.warn, hot: nextStatus.err }),
      ...(overrides.meter ?? {}),
    },
    bands: {
      ...(base.bands ?? {
        low: mergedPalette.red?.colour ?? nextStatus.err,
        mid: mergedPalette.green?.colour ?? nextStatus.live,
        high: mergedPalette.cyan?.colour ?? base.accent,
      }),
      ...(overrides.bands ?? {}),
    },
    radii: { ...base.radii, ...overrides.radii },
    spacing: { ...base.spacing, ...overrides.spacing },
    typography: { ...base.typography, ...(overrides.typography ?? {}) },
    palette: mergedPalette,
    renderers: { ...base.renderers, ...(overrides.renderers ?? {}) },
  };
}

function lookupPreset(name) {
  return customThemes.get(name) ?? THEME_PRESETS[name];
}

export function createTheme(baseOrName = DEFAULT_THEME_ID, overrides = {}) {
  if (typeof baseOrName === 'string') {
    const base = lookupPreset(baseOrName) ?? THEME_PRESETS[DEFAULT_THEME_ID];
    return mergeTheme(base, overrides);
  }
  if (baseOrName && typeof baseOrName === 'object') {
    const baseKey =
      typeof baseOrName.base === 'string'
        ? baseOrName.base
        : typeof baseOrName.id === 'string' && lookupPreset(baseOrName.id)
          ? baseOrName.id
          : DEFAULT_THEME_ID;
    const base = lookupPreset(baseKey) ?? THEME_PRESETS[DEFAULT_THEME_ID];
    const combined = combineNormalizedOverrides(
      normalizeOverrides(baseOrName),
      normalizeOverrides(overrides),
    );
    return mergeTheme(base, combined, true);
  }
  return mergeTheme(THEME_PRESETS[DEFAULT_THEME_ID], overrides);
}

export function listThemes() {
  const all = [...Object.values(THEME_PRESETS), ...customThemes.values()];
  return all.map((t) => ({
    id: t.id,
    name: t.name,
    category: t.category ?? 'studio',
    mode: t.mode,
    description: t.description,
  }));
}

export function writeCssTokens(element, theme) {
  if (!element?.style?.setProperty) return;
  const s = element.style;
  const isLight = theme.mode === 'light';
  const wellLight = isLightColor(theme.surfaces.well);
  const glow = typeof theme.glow === 'number' ? theme.glow : isLight ? 0.08 : 0.22;
  const pal = theme.palette ?? THEME_PRESETS[DEFAULT_THEME_ID].palette;
  const wellTokens = deriveWellTokens(theme.surfaces, theme.ink);
  const surfaceRaised =
    theme.surfaces.elevated ?? mixHex(theme.surfaces.panel, '#ffffff', isLight ? 0.35 : 0.06);
  const raiseHi = mixHex(surfaceRaised, '#ffffff', isLight ? 0.55 : 0.14);
  const raiseLo = mixHex(theme.surfaces.panel, '#000000', isLight ? 0.16 : 0.42);
  const insetShadow = `inset 0 1px 3px ${withAlpha(mixHex(theme.surfaces.well, '#000000', 0.65), isLight ? 0.24 : 0.55)}`;
  const floatShadow = `0 10px 28px ${withAlpha(mixHex(theme.surfaces.canvas, '#000000', 0.8), isLight ? 0.22 : 0.62)}`;
  const softAlpha = isLight ? 0.14 : 0.16;
  const accentSoft = withAlpha(theme.accent, softAlpha);
  const borderSubtle =
    theme.surfaces.borderSubtle ?? mixHex(theme.surfaces.panel, theme.surfaces.border, 0.55);
  const analyzerRefFill = withAlpha(wellTokens.wellMuted, wellLight ? 0.16 : 0.14);
  const analyzerRefStroke = withAlpha(wellTokens.wellMuted, wellLight ? 0.52 : 0.48);
  const meter = theme.meter ?? {
    low: theme.status.live,
    mid: theme.status.warn,
    hot: theme.status.err,
  };
  const bands = theme.bands ?? {
    low: pal.red?.colour ?? theme.status.err,
    mid: pal.green?.colour ?? theme.status.live,
    high: pal.cyan?.colour ?? theme.accent,
  };

  const surfaceDisabled =
    theme.surfaces.disabled ?? mixHex(theme.surfaces.panel, theme.surfaces.control, 0.45);
  const inkDisabled = theme.ink.disabled ?? solveDisabledInk(theme.ink.text, theme.surfaces.panel);
  const accentText =
    theme.ink.accentText ??
    solvePaletteText(theme.accent, theme.surfaces, theme.ink, theme.mode, 'panel');
  const wellAccent =
    theme.ink.wellAccent ??
    solvePaletteText(theme.accent, theme.surfaces, theme.ink, theme.mode, 'well');

  // Core surfaces & borders
  s.setProperty('--mf-bg', theme.surfaces.canvas);
  s.setProperty('--mf-surface', theme.surfaces.panel);
  s.setProperty('--mf-surface-alt', theme.surfaces.panelAlt);
  s.setProperty('--mf-surface-elevated', surfaceRaised);
  s.setProperty('--mf-surface-raised', surfaceRaised);
  s.setProperty('--mf-surface-disabled', surfaceDisabled);
  s.setProperty('--mf-surface-well', theme.surfaces.well);
  s.setProperty('--mf-well-control', wellTokens.wellControl);
  s.setProperty('--mf-well-border', wellTokens.wellBorder);
  s.setProperty('--mf-control', theme.surfaces.control);
  s.setProperty('--mf-control-hover', theme.surfaces.controlHover);
  s.setProperty('--mf-control-active', theme.surfaces.controlActive);
  s.setProperty('--mf-border', theme.surfaces.border);
  s.setProperty('--mf-border-subtle', borderSubtle);
  s.setProperty('--mf-border-strong', theme.surfaces.borderStrong);
  s.setProperty('--mf-grid', theme.surfaces.grid);

  // Material & depth tokens (PC-052)
  s.setProperty('--mf-raise-hi', raiseHi);
  s.setProperty('--mf-raise-lo', raiseLo);
  s.setProperty('--mf-inset-shadow', insetShadow);
  s.setProperty('--mf-float-shadow', floatShadow);
  s.setProperty('--mf-border-width', '1px');
  s.setProperty('--mf-safe-gutter', `${Math.max(4, Math.round(theme.spacing?.gutter ?? 8))}px`);

  // Ink (panel + contrast-safe well ink + disabled ink + inverse ink + surface-context restoration tokens)
  s.setProperty('--mf-text', theme.ink.text);
  s.setProperty('--mf-text-muted', theme.ink.muted);
  s.setProperty('--mf-text-dim', theme.ink.dim);
  s.setProperty('--mf-ink', theme.ink.text);
  s.setProperty('--mf-ink-muted', theme.ink.muted);
  s.setProperty('--mf-ink-dim', theme.ink.dim);
  s.setProperty('--mf-ink-disabled', inkDisabled);
  s.setProperty('--mf-panel-text', theme.ink.text);
  s.setProperty('--mf-panel-muted', theme.ink.muted);
  s.setProperty('--mf-panel-dim', theme.ink.dim);
  s.setProperty('--mf-panel-disabled', inkDisabled);
  s.setProperty('--mf-panel-control', theme.surfaces.control);
  s.setProperty('--mf-panel-border', theme.surfaces.border);
  s.setProperty('--mf-well-text', wellTokens.wellText);
  s.setProperty('--mf-well-text-muted', wellTokens.wellMuted);
  s.setProperty('--mf-well-dim', wellTokens.wellDim);
  s.setProperty('--mf-well-ink-disabled', wellTokens.wellDisabled);
  s.setProperty('--mf-ink-inverse', theme.ink.inverse ?? '#ffffff');

  // Accents, container scope defaults, selection, focus & elevation
  s.setProperty('--mf-accent', theme.accent);
  s.setProperty('--mf-accent-alt', theme.accentAlt);
  s.setProperty('--mf-mod', theme.accentAlt ?? theme.accent);
  s.setProperty('--mf-mod-stereo', pal.cyan?.colour ?? theme.accent);
  s.setProperty('--mf-accent-ink', theme.ink.accentInk);
  s.setProperty('--mf-accent-text', accentText);
  s.setProperty('--mf-well-accent', wellAccent);
  s.setProperty('--mf-accent-soft', accentSoft);
  s.setProperty('--mf-scope-accent', theme.accent);
  s.setProperty('--mf-scope-accent-soft', accentSoft);
  s.setProperty('--mf-scope-accent-ink', theme.ink.accentInk);
  s.setProperty('--mf-scope-accent-text', accentText);
  s.setProperty('--mf-scope-accent-panel-text', accentText);
  s.setProperty('--mf-scope-accent-well-text', wellAccent);
  s.setProperty('--mf-accent-glow', withAlpha(theme.accent, glow));
  s.setProperty('--mf-selection', withAlpha(theme.accent, isLight ? 0.16 : 0.2));
  s.setProperty('--mf-selection-border', withAlpha(theme.accent, 0.45));
  s.setProperty('--mf-focus', theme.accent);
  s.setProperty('--mf-shadow', isLight ? 'rgba(15,18,24,0.14)' : 'rgba(0,0,0,0.42)');
  s.setProperty('--mf-shadow-lg', isLight ? 'rgba(15,18,24,0.22)' : 'rgba(0,0,0,0.58)');

  // Status + semantic aliases + contrast-solved foreground ink for status buttons
  const liveInk = solveAccentInk(theme.status.live, theme.ink.accentInk);
  const warnInk = solveAccentInk(theme.status.warn, theme.ink.accentInk);
  const errInk = solveAccentInk(theme.status.err, theme.ink.accentInk);
  s.setProperty('--mf-green', theme.status.live);
  s.setProperty('--mf-amber', theme.status.warn);
  s.setProperty('--mf-red', theme.status.err);
  s.setProperty('--mf-live', theme.status.live);
  s.setProperty('--mf-warn', theme.status.warn);
  s.setProperty('--mf-err', theme.status.err);
  s.setProperty('--mf-live-ink', liveInk);
  s.setProperty('--mf-warn-ink', warnInk);
  s.setProperty('--mf-err-ink', errInk);

  // Full 7-color semantic palette + tinted backgrounds + palette scope soft/ink/text
  const panelText = (c) => solvePaletteText(c, theme.surfaces, theme.ink, theme.mode, 'panel');
  const wellText = (c) => solvePaletteText(c, theme.surfaces, theme.ink, theme.mode, 'well');
  const pBlue = pal.blue;
  const pCyan = pal.cyan;
  const pViolet = pal.violet;
  const pPink = pal.pink;
  const pAmber = pal.amber;
  const pGreen = pal.green;
  const pRed = pal.red;
  if (pBlue) {
    s.setProperty('--mf-blue', pBlue.colour);
    s.setProperty('--mf-blue-bg', pBlue.bg);
    s.setProperty('--mf-palette-blue', pBlue.colour);
    s.setProperty('--mf-palette-blue-soft', withAlpha(pBlue.colour, softAlpha));
    s.setProperty('--mf-palette-blue-ink', contrastInk(pBlue.colour, theme));
    s.setProperty('--mf-palette-blue-text', panelText(pBlue.colour));
    s.setProperty('--mf-palette-blue-well-text', wellText(pBlue.colour));
  }
  if (pCyan) {
    s.setProperty('--mf-cyan', pCyan.colour);
    s.setProperty('--mf-cyan-bg', pCyan.bg);
    s.setProperty('--mf-palette-cyan', pCyan.colour);
    s.setProperty('--mf-palette-cyan-soft', withAlpha(pCyan.colour, softAlpha));
    s.setProperty('--mf-palette-cyan-ink', contrastInk(pCyan.colour, theme));
    s.setProperty('--mf-palette-cyan-text', panelText(pCyan.colour));
    s.setProperty('--mf-palette-cyan-well-text', wellText(pCyan.colour));
  }
  if (pViolet) {
    s.setProperty('--mf-violet', pViolet.colour);
    s.setProperty('--mf-violet-bg', pViolet.bg);
    s.setProperty('--mf-palette-violet', pViolet.colour);
    s.setProperty('--mf-palette-violet-soft', withAlpha(pViolet.colour, softAlpha));
    s.setProperty('--mf-palette-violet-ink', contrastInk(pViolet.colour, theme));
    s.setProperty('--mf-palette-violet-text', panelText(pViolet.colour));
    s.setProperty('--mf-palette-violet-well-text', wellText(pViolet.colour));
  }
  if (pPink) {
    s.setProperty('--mf-pink', pPink.colour);
    s.setProperty('--mf-pink-bg', pPink.bg);
    s.setProperty('--mf-palette-pink', pPink.colour);
    s.setProperty('--mf-palette-pink-soft', withAlpha(pPink.colour, softAlpha));
    s.setProperty('--mf-palette-pink-ink', contrastInk(pPink.colour, theme));
    s.setProperty('--mf-palette-pink-text', panelText(pPink.colour));
    s.setProperty('--mf-palette-pink-well-text', wellText(pPink.colour));
  }
  if (pAmber) {
    s.setProperty('--mf-amber-bg', pAmber.bg);
    s.setProperty('--mf-palette-amber', pAmber.colour);
    s.setProperty('--mf-palette-amber-soft', withAlpha(pAmber.colour, softAlpha));
    s.setProperty('--mf-palette-amber-ink', contrastInk(pAmber.colour, theme));
    s.setProperty('--mf-palette-amber-text', panelText(pAmber.colour));
    s.setProperty('--mf-palette-amber-well-text', wellText(pAmber.colour));
  }
  if (pGreen) {
    s.setProperty('--mf-green-bg', pGreen.bg);
    s.setProperty('--mf-palette-green', pGreen.colour);
    s.setProperty('--mf-palette-green-soft', withAlpha(pGreen.colour, softAlpha));
    s.setProperty('--mf-palette-green-ink', contrastInk(pGreen.colour, theme));
    s.setProperty('--mf-palette-green-text', panelText(pGreen.colour));
    s.setProperty('--mf-palette-green-well-text', wellText(pGreen.colour));
  }
  if (pRed) {
    s.setProperty('--mf-red-bg', pRed.bg);
    s.setProperty('--mf-palette-red', pRed.colour);
    s.setProperty('--mf-palette-red-soft', withAlpha(pRed.colour, softAlpha));
    s.setProperty('--mf-palette-red-ink', contrastInk(pRed.colour, theme));
    s.setProperty('--mf-palette-red-text', panelText(pRed.colour));
    s.setProperty('--mf-palette-red-well-text', wellText(pRed.colour));
  }

  // Audio visualization tokens (VU/LUFS meters + 3-band spectral waveforms + analyzer reference)
  s.setProperty('--mf-meter-low', meter.low);
  s.setProperty('--mf-meter-mid', meter.mid);
  s.setProperty('--mf-meter-hot', meter.hot);
  s.setProperty('--mf-band-low', bands.low);
  s.setProperty('--mf-band-mid', bands.mid);
  s.setProperty('--mf-band-high', bands.high);
  s.setProperty('--mf-analyzer-ref-fill', analyzerRefFill);
  s.setProperty('--mf-analyzer-ref-stroke', analyzerRefStroke);

  // Geometry & typographic scale (PC-052)
  s.setProperty('--mf-radius-card', `${theme.radii.card}px`);
  s.setProperty('--mf-radius-control', `${theme.radii.control}px`);
  s.setProperty('--mf-radius-well', `${theme.radii.well}px`);
  s.setProperty('--mf-gutter', `${theme.spacing.gutter}px`);
  s.setProperty('--mf-card-pad', `${theme.spacing.cardPad}px`);
  s.setProperty('--mf-control-gap', `${theme.spacing.controlGap}px`);
  s.setProperty('--mf-control-h', `${theme.spacing.controlHeight}px`);
  s.setProperty('--mf-font', theme.typography.ui);
  s.setProperty('--mf-mono', theme.typography.mono);
  s.setProperty('--mf-type-caption', '9.5px');
  s.setProperty('--mf-type-label', '10.5px');
  s.setProperty('--mf-type-value', '11.5px');
  s.setProperty('--mf-type-readout', '18px');
  s.setProperty('--mf-type-section', '11.5px');
  s.setProperty('--mf-type-display', '20px');
  s.setProperty('--mf-font-label', theme.typography.ui);
  s.setProperty('--mf-font-value', theme.typography.mono);
  s.setProperty('--mf-font-readout', theme.typography.mono);
  s.setProperty('--mf-type-label-case', 'uppercase');
  s.setProperty('--mf-type-label-tracking', '0.06em');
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
    installFocusModalityTracker(target.ownerDocument ?? globalThis.document);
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

export function observeResize(element, fn) {
  if (!element || typeof fn !== 'function' || typeof globalThis.ResizeObserver !== 'function') {
    return () => {};
  }
  let rafId = null;
  let disposed = false;
  const schedule = () => {
    if (disposed || rafId !== null) return;
    if (typeof globalThis.requestAnimationFrame === 'function') {
      rafId = globalThis.requestAnimationFrame(() => {
        rafId = null;
        if (!disposed) fn();
      });
    } else {
      fn();
    }
  };
  const ro = new globalThis.ResizeObserver(schedule);
  ro.observe(element);
  return () => {
    disposed = true;
    if (rafId !== null && typeof globalThis.cancelAnimationFrame === 'function') {
      globalThis.cancelAnimationFrame(rafId);
      rafId = null;
    }
    ro.disconnect();
  };
}

export function resolvePalettePair(theme, key, surface = 'panel') {
  const t = theme ?? THEME_PRESETS['manifold-slate'];
  const pal = t?.palette ?? THEME_PRESETS['manifold-slate'].palette;
  const resolvedSurface = surface === 'well' ? 'well' : 'panel';
  const formatPair = (colour, bg, existingInk) => ({
    colour,
    bg,
    ink: existingInk ?? contrastInk(colour, t),
    text: solvePaletteText(colour, t.surfaces, t.ink, t.mode, resolvedSurface),
  });
  if (!key) return formatPair(pal.blue.colour, pal.blue.bg, pal.blue.ink);
  if (typeof key === 'string') {
    const k = key.trim().toLowerCase();
    const mapped = pal[k] ?? pal[PALETTE_ALIASES[k]];
    if (mapped) return formatPair(mapped.colour, mapped.bg, mapped.ink);
    if (/^(#|rgb|hsl|oklch)/i.test(k)) return formatPair(key, t.surfaces.well);
    return formatPair(pal.blue.colour, pal.blue.bg, pal.blue.ink);
  }
  return formatPair(key.colour ?? key.color ?? pal.blue.colour, key.bg ?? t.surfaces.well, key.ink);
}

const SURFACE_TIERS = new Set(['well', 'panel', 'raised', 'inset', 'floating']);

function findAncestorAttr(element, attrName, datasetKey) {
  if (!element || typeof element !== 'object') return null;
  if (typeof element.closest === 'function') {
    const match = element.closest(`[${attrName}]`);
    if (match) {
      const val = match.getAttribute?.(attrName) ?? match.dataset?.[datasetKey];
      return typeof val === 'string' ? val.trim() : null;
    }
    return null;
  }
  let cur = element;
  while (cur) {
    const val = cur.getAttribute?.(attrName) ?? cur.dataset?.[datasetKey];
    if (typeof val === 'string' && val.trim()) return val.trim();
    cur = cur.parentElement ?? null;
  }
  return null;
}

/**
 * Resolve surface-context ink & control colors by walking to the nearest
 * `[data-mf-surface]` ancestor (`'well' | 'panel' | 'raised' | 'inset' | 'floating'`).
 * Ensures dark wells on light themes (`mpc-cream`, `arrakis-sand`) receive high-contrast
 * light well ink and dark well-tinted control caps instead of panel defaults.
 */
export function resolveSurfaceInk(element, theme) {
  const t = theme ?? resolveTheme(element);
  const rawSurface = findAncestorAttr(element, 'data-mf-surface', 'mfSurface')?.toLowerCase() ?? '';
  const surface = SURFACE_TIERS.has(rawSurface) ? rawSurface : 'panel';
  if (surface === 'well') {
    const wellLight = isLightColor(t.surfaces.well);
    const derived = deriveWellTokens(t.surfaces, t.ink);
    const cap = derived.wellControl;
    const capHover = mixHex(cap, wellLight ? '#000000' : '#ffffff', wellLight ? 0.08 : 0.09);
    const border = derived.wellBorder;
    return {
      surface: 'well',
      text: derived.wellText,
      muted: derived.wellMuted,
      dim: derived.wellDim,
      disabled: derived.wellDisabled,
      accent: t.ink.wellAccent ?? t.accent,
      cap,
      capHover,
      track: border,
      border,
    };
  }
  return {
    surface,
    text: t.ink.text,
    muted: t.ink.muted,
    dim: t.ink.dim,
    disabled: t.ink.disabled ?? solveDisabledInk(t.ink.text, t.surfaces.panel),
    accent: t.accent,
    cap: t.surfaces.control,
    capHover: t.surfaces.controlHover,
    track: t.surfaces.well,
    border: surface === 'floating' ? t.surfaces.borderStrong : t.surfaces.border,
  };
}

function readScopedCssAccent(element) {
  if (!element || typeof element !== 'object') return '';
  if (typeof globalThis.getComputedStyle === 'function') {
    try {
      const cs = globalThis.getComputedStyle(element);
      const val =
        typeof cs?.getPropertyValue === 'function'
          ? cs.getPropertyValue('--mf-scope-accent')?.trim()
          : '';
      if (val) return val;
    } catch {}
  }
  let cur = element;
  while (cur) {
    const val =
      typeof cur.style?.getPropertyValue === 'function'
        ? cur.style.getPropertyValue('--mf-scope-accent')?.trim()
        : '';
    if (val) return val;
    cur = cur.parentElement ?? null;
  }
  return '';
}

/**
 * Resolve container-scoped palette accent by walking to the nearest `[data-mf-palette]`
 * ancestor (falling back to computed `--mf-scope-accent`, then the active theme accent).
 */
export function resolveScopeAccent(element, theme) {
  const t = theme ?? resolveTheme(element);
  const isLight = t.mode === 'light';
  const softAlpha = isLight ? 0.14 : 0.16;
  const rawSurface = findAncestorAttr(element, 'data-mf-surface', 'mfSurface')?.toLowerCase() ?? '';
  const surface = SURFACE_TIERS.has(rawSurface) ? rawSurface : 'panel';
  const inWell = surface === 'well';
  const rawPalette = findAncestorAttr(element, 'data-mf-palette', 'mfPalette');
  if (rawPalette) {
    const norm = rawPalette.toLowerCase();
    if (norm !== 'accent' && norm !== 'default' && norm !== 'none') {
      const pair = resolvePalettePair(t, norm, surface);
      const colour = pair.colour;
      const soft = withAlpha(colour, softAlpha);
      return {
        palette: PALETTE_ALIASES[norm] ?? norm,
        colour,
        color: colour,
        fill: soft,
        soft,
        ink: pair.ink,
        text: pair.text,
      };
    }
  }
  const cssAccent = readScopedCssAccent(element);
  if (cssAccent && cssAccent.toLowerCase() !== String(t.accent).toLowerCase()) {
    const soft = withAlpha(cssAccent, softAlpha);
    return {
      palette: null,
      colour: cssAccent,
      color: cssAccent,
      fill: soft,
      soft,
      ink: contrastInk(cssAccent, t),
      text: solvePaletteText(cssAccent, t.surfaces, t.ink, t.mode, surface),
    };
  }
  const accentSoft = withAlpha(t.accent, softAlpha);
  const accentInk = t.ink?.accentInk ?? contrastInk(t.accent, t);
  const accentText = inWell
    ? (t.ink?.wellAccent ?? solvePaletteText(t.accent, t.surfaces, t.ink, t.mode, 'well'))
    : (t.ink?.accentText ?? solvePaletteText(t.accent, t.surfaces, t.ink, t.mode, 'panel'));
  return {
    palette: null,
    colour: t.accent,
    color: t.accent,
    fill: accentSoft,
    soft: accentSoft,
    ink: accentInk,
    text: accentText,
  };
}

function traceRoundedRectPath(ctx, rx, ry, w, h, r) {
  const rad = Math.max(0, Math.min(r, w / 2, h / 2));
  if (typeof ctx.beginPath === 'function') ctx.beginPath();
  if (typeof ctx.roundRect === 'function') {
    ctx.roundRect(rx, ry, w, h, rad);
    return true;
  }
  if (
    typeof ctx.moveTo === 'function' &&
    typeof ctx.lineTo === 'function' &&
    typeof ctx.quadraticCurveTo === 'function'
  ) {
    ctx.moveTo(rx + rad, ry);
    ctx.lineTo(rx + w - rad, ry);
    ctx.quadraticCurveTo(rx + w, ry, rx + w, ry + rad);
    ctx.lineTo(rx + w, ry + h - rad);
    ctx.quadraticCurveTo(rx + w, ry + h, rx + w - rad, ry + h);
    ctx.lineTo(rx + rad, ry + h);
    ctx.quadraticCurveTo(rx, ry + h, rx, ry + h - rad);
    ctx.lineTo(rx, ry + rad);
    ctx.quadraticCurveTo(rx, ry, rx + rad, ry);
    ctx.closePath?.();
    return true;
  }
  return false;
}

/**
 * Draw a theme-aware solid rounded pill behind plot text so canvas readouts never collide
 * with curves or waveforms. Safe in headless/mock 2D contexts without `roundRect`.
 */
export function drawCanvasTag(ctx, text, x, y, opts = {}) {
  const rawX = Number(x) || 0;
  const rawY = Number(y) || 0;
  const label = String(text ?? '');
  if (!ctx || !label) {
    return { x: rawX, y: rawY, width: 0, height: 0 };
  }
  const theme = opts.theme ?? null;
  const bg = opts.bg ?? theme?.surfaces?.well ?? '#0b1017';
  const border =
    opts.border ??
    theme?.surfaces?.wellBorder ??
    theme?.surfaces?.border ??
    'rgba(148,163,184,0.35)';
  const color = opts.color ?? theme?.ink?.wellText ?? '#e8f1f5';
  const align = opts.align ?? 'left';
  const baseline = opts.baseline ?? 'top';
  const font = opts.font ?? '600 10px monospace';
  const paddingX = Number.isFinite(opts.paddingX) ? Math.max(0, opts.paddingX) : 5;
  const paddingY = Number.isFinite(opts.paddingY) ? Math.max(0, opts.paddingY) : 2;
  const radius = Number.isFinite(opts.radius) ? Math.max(0, opts.radius) : 3;
  const alpha = Number.isFinite(opts.alpha) ? clamp(opts.alpha, 0, 1) : 0.92;

  const fontMatch = /(\d+(?:\.\d+)?)px/i.exec(font);
  const fontPx = fontMatch ? Number.parseFloat(fontMatch[1]) : 10;

  ctx.save?.();
  const prevAlpha = Number.isFinite(ctx.globalAlpha) ? ctx.globalAlpha : 1;
  ctx.font = font;
  const measured = typeof ctx.measureText === 'function' ? ctx.measureText(label) : null;
  const textW = Number.isFinite(measured?.width) ? measured.width : label.length * fontPx * 0.62;
  const textH = Math.ceil(fontPx * 1.15);
  const width = Math.ceil(textW + paddingX * 2);
  const height = Math.ceil(textH + paddingY * 2);

  let rx = rawX;
  if (align === 'right') rx = rawX - width;
  else if (align === 'center') rx = rawX - width / 2;

  let ry = rawY;
  if (baseline === 'bottom') ry = rawY - height;
  else if (baseline === 'middle') ry = rawY - height / 2;

  rx = Math.round(rx);
  ry = Math.round(ry);

  ctx.globalAlpha = prevAlpha * alpha;
  ctx.fillStyle = bg;
  if (traceRoundedRectPath(ctx, rx, ry, width, height, radius) && typeof ctx.fill === 'function') {
    ctx.fill();
  } else if (typeof ctx.fillRect === 'function') {
    ctx.fillRect(rx, ry, width, height);
  }

  if (border && border !== 'none' && border !== 'transparent') {
    ctx.strokeStyle = border;
    ctx.lineWidth = 1;
    const bw = Math.max(0, width - 1);
    const bh = Math.max(0, height - 1);
    if (
      traceRoundedRectPath(ctx, rx + 0.5, ry + 0.5, bw, bh, Math.max(0, radius - 0.5)) &&
      typeof ctx.stroke === 'function'
    ) {
      ctx.stroke();
    } else if (typeof ctx.strokeRect === 'function') {
      ctx.strokeRect(rx + 0.5, ry + 0.5, bw, bh);
    }
  }

  ctx.globalAlpha = prevAlpha;
  ctx.font = font;
  ctx.fillStyle = color;
  ctx.textAlign = 'center';
  ctx.textBaseline = 'middle';
  ctx.fillText?.(label, rx + width / 2, ry + height / 2 + 0.5);
  ctx.restore?.();

  return { x: rx, y: ry, width, height };
}
