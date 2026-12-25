// @ts-self-types="./analysis-widgets.d.ts"
// Real-time audio metering and spectral analysis widgets for Manifold.
// Zero dependencies, preallocated ring buffers (no per-frame heap churn),
// and live-reactive to Manifold ThemeTokens (`applyTheme` / `THEME_PRESETS`).
import { fillRoundedRect, strokeRoundedRect } from './compact-slider.js';
import { enableTouchSurface } from './touch-drag.js';
import {
  mixHex,
  observeResize,
  onThemeChange,
  resolvePalettePair,
  resolveTheme,
  withAlpha,
  finishMount,
} from './theme.js';

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
const NOTE_NAMES = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];

function freqToNoteLabel(hz) {
  if (!(hz > 15)) return '';
  const midi = 69 + 12 * Math.log2(hz / 440);
  const nearest = Math.round(midi);
  const cents = Math.round((midi - nearest) * 100);
  const name = NOTE_NAMES[((nearest % 12) + 12) % 12];
  const oct = Math.floor(nearest / 12) - 1;
  const sign = cents > 0 ? '+' : '';
  return `${name}${oct}${cents === 0 ? '' : ` ${sign}${cents}c`}`;
}

function setupCanvas(element, className, paintFn) {
  element.classList?.add?.('mf-widget', className);
  enableTouchSurface(element);
  const canvas = document.createElement('canvas');
  canvas.style.display = 'block';
  canvas.style.width = '100%';
  canvas.style.height = '100%';
  enableTouchSurface(canvas);
  element.replaceChildren(canvas);

  let disposed = false;
  const paint = () => {
    if (!disposed) paintFn(canvas);
  };
  const stopResize = observeResize(element, paint);
  const unsubTheme = onThemeChange(() => paint());
  let initRafId = null;
  if (typeof globalThis.requestAnimationFrame === 'function') {
    initRafId = globalThis.requestAnimationFrame(() => {
      initRafId = null;
      paint();
    });
  }
  return {
    canvas,
    paint,
    cleanup() {
      disposed = true;
      if (initRafId !== null && typeof globalThis.cancelAnimationFrame === 'function') {
        globalThis.cancelAnimationFrame(initRafId);
        initRafId = null;
      }
      unsubTheme();
      stopResize();
      element.replaceChildren();
    },
  };
}

function getCtx(canvas, element, fallbackW, fallbackH) {
  const w = element.clientWidth || fallbackW;
  const h = element.clientHeight || fallbackH;
  const rect = element.getBoundingClientRect?.();
  const scale = rect && element.clientWidth ? rect.width / Math.max(1, element.clientWidth) : 1;
  const ratio = Math.min((globalThis.devicePixelRatio || 1) * scale, 3);
  const pw = Math.max(1, Math.round(w * ratio));
  const ph = Math.max(1, Math.round(h * ratio));
  if (canvas.width !== pw || canvas.height !== ph) {
    canvas.width = pw;
    canvas.height = ph;
  }
  const ctx = canvas.getContext('2d');
  ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
  ctx.clearRect(0, 0, w, h);
  return { ctx, w, h };
}

// ── 1. FFT Spectrum Analyzer & Waterfall Spectrogram ─────────────────────────

function makeDemoSpectrum(count) {
  const out = new Float32Array(count);
  for (let i = 0; i < count; i++) {
    const f = 20 * Math.pow(1000, i / Math.max(1, count - 1));
    // Rich musical harmonic spectrum (fundamental + warm low-mid + presence + air rolloff)
    const tilt = -10 * Math.log10(Math.max(1, f / 90));
    const sub = 14 * Math.exp(-0.5 * (Math.log2(f / 74) / 0.42) ** 2);
    const body = 11 * Math.exp(-0.5 * (Math.log2(f / 220) / 0.35) ** 2);
    const harm1 = 9 * Math.exp(-0.5 * (Math.log2(f / 440) / 0.22) ** 2);
    const harm2 = 10 * Math.exp(-0.5 * (Math.log2(f / 1320) / 0.28) ** 2);
    const air = 6 * Math.exp(-0.5 * (Math.log2(f / 4200) / 0.45) ** 2);
    const ripple = Math.sin(i * 0.43) * 1.4 + Math.cos(i * 0.19) * 1.1;
    out[i] = clamp(-36 + tilt + sub + body + harm1 + harm2 + air + ripple, -84, -2);
  }
  return out;
}

export function mountSpectrum(element, spec = {}) {
  const binCount = Math.max(32, Math.min(512, Math.floor(spec.bins ?? 128)));
  const minDb = spec.minDb ?? -84;
  const maxDb = spec.maxDb ?? 0;
  const sampleRate = spec.sampleRate ?? 48000;
  const title = spec.title ?? 'SPECTRUM';
  const paletteKey = typeof spec.palette === 'string' ? spec.palette : 'cyan';
  const peakDecay = clamp(Number(spec.peakDecay ?? 0.35), 0.02, 5);
  const smoothing = clamp(Number(spec.smoothing ?? 0.55), 0, 0.96);
  let mode = spec.mode === 'waterfall' || spec.mode === 'split' ? spec.mode : 'fft';

  const smoothed = spec.empty ? new Float32Array(binCount).fill(minDb) : makeDemoSpectrum(binCount);
  const peaks = new Float32Array(smoothed);
  if (!spec.empty) {
    for (let i = 0; i < binCount; i++) peaks[i] = clamp(smoothed[i] + 4.5, minDb, maxDb);
  }

  // Offscreen waterfall ring buffer (reused across frames, zero allocations in pushBins)
  const wfRows = 64;
  const wfHistory = new Float32Array(wfRows * binCount);
  let wfHead = 0;
  if (!spec.empty) {
    for (let r = 0; r < wfRows; r++) {
      const drift = Math.sin(r * 0.16) * 3.5;
      const base = r * binCount;
      for (let i = 0; i < binCount; i++) {
        wfHistory[base + i] = clamp(
          smoothed[i] + drift + Math.cos((i + r) * 0.21) * 2.2,
          minDb,
          maxDb,
        );
      }
    }
  } else {
    wfHistory.fill(minDb);
  }

  let hoverX = -1;
  let hoverY = -1;

  if (spec.height) element.style.height = `${spec.height}px`;
  else element.style.height = '148px';
  element.tabIndex = 0;
  element.setAttribute('role', 'img');
  element.setAttribute('aria-label', `${title} FFT spectrum analyzer`);

  const padL = 28;
  const padR = 8;
  const padT = 18;
  const padB = 16;

  const freqToX = (f, gw) => (Math.log(clamp(f, 20, 20000) / 20) / Math.log(1000)) * gw;
  const xToFreq = (x, gw) => 20 * Math.pow(1000, clamp(x / Math.max(1, gw), 0, 1));
  const dbToY = (db, top, gh) =>
    top + ((maxDb - clamp(db, minDb, maxDb)) / Math.max(1, maxDb - minDb)) * gh;

  function sampleSmoothedAtLog(u) {
    const pos = clamp(u, 0, 1) * (binCount - 1);
    const i0 = Math.floor(pos);
    const i1 = Math.min(binCount - 1, i0 + 1);
    const frac = pos - i0;
    return smoothed[i0] + (smoothed[i1] - smoothed[i0]) * frac;
  }

  function samplePeakAtLog(u) {
    const pos = clamp(u, 0, 1) * (binCount - 1);
    const i0 = Math.floor(pos);
    const i1 = Math.min(binCount - 1, i0 + 1);
    const frac = pos - i0;
    return peaks[i0] + (peaks[i1] - peaks[i0]) * frac;
  }

  function paintWaterfall(ctx, x0, y0, gw, gh, theme, primaryCol, warmCol) {
    const rowH = Math.max(1, gh / wfRows);
    const cols = Math.min(binCount, Math.max(48, Math.floor(gw / 3)));
    const colW = gw / cols;
    const isLight = theme.mode === 'light';
    const baseCol = theme.surfaces.well;
    const hotCol = isLight ? '#b91c1c' : '#fff4d6';
    // Precompute a 32-step smooth perceptual LUT so hot rendering allocates zero strings
    const lut = new Array(32);
    for (let k = 0; k < 32; k++) {
      const n = k / 31;
      if (n < 0.52) lut[k] = mixHex(baseCol, primaryCol, Math.pow(n / 0.52, 0.85));
      else if (n < 0.84) lut[k] = mixHex(primaryCol, warmCol, (n - 0.52) / 0.32);
      else lut[k] = mixHex(warmCol, hotCol, (n - 0.84) / 0.16);
    }
    for (let r = 0; r < wfRows; r++) {
      const rowIdx = (wfHead - 1 - r + wfRows * 4) % wfRows;
      const base = rowIdx * binCount;
      const ry = y0 + r * rowH;
      for (let c = 0; c < cols; c++) {
        const bi = Math.min(binCount - 1, Math.floor((c / cols) * binCount));
        const norm = clamp((wfHistory[base + bi] - minDb) / Math.max(1, maxDb - minDb), 0, 1);
        if (norm < 0.05) continue;
        ctx.fillStyle = lut[Math.min(31, Math.floor(norm * 31.99))];
        ctx.fillRect(x0 + c * colW, ry, Math.ceil(colW), Math.ceil(rowH));
      }
    }
  }

  const { paint, cleanup } = setupCanvas(element, 'mf-spectrum', (canvas) => {
    const { ctx, w, h } = getCtx(canvas, element, 360, 148);
    const theme = resolveTheme(element);
    const r = theme.radii.well;
    const primary = resolvePalettePair(theme, paletteKey).colour;
    const warm = resolvePalettePair(theme, 'amber').colour;

    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.well);

    const gw = Math.max(20, w - padL - padR);
    const totalGh = Math.max(24, h - padT - padB);
    const fftTop = padT;
    const fftH = mode === 'split' ? Math.floor(totalGh * 0.6) : mode === 'fft' ? totalGh : 0;
    const wfTop = mode === 'split' ? padT + fftH + 3 : padT;
    const wfH =
      mode === 'split' ? Math.max(12, totalGh - fftH - 3) : mode === 'waterfall' ? totalGh : 0;

    // Frequency grid lines + labels
    const freqs = [50, 100, 200, 500, 1000, 2000, 5000, 10000];
    ctx.strokeStyle = theme.surfaces.grid;
    ctx.lineWidth = 1;
    ctx.font = `500 8.5px ${theme.typography.mono}`;
    ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.dim;
    ctx.textAlign = 'center';
    ctx.textBaseline = 'bottom';
    for (const f of freqs) {
      const gx = Math.round(padL + freqToX(f, gw)) + 0.5;
      ctx.beginPath();
      ctx.moveTo(gx, padT);
      ctx.lineTo(gx, h - padB);
      ctx.stroke();
      const label = f >= 1000 ? `${f / 1000}k` : String(f);
      ctx.fillText(label, gx, h - 2);
    }

    // Waterfall spectrogram band (if waterfall or split)
    if (wfH > 0) {
      paintWaterfall(ctx, padL, wfTop, gw, wfH, theme, primary, warm);
      if (mode === 'split') {
        ctx.strokeStyle = theme.surfaces.border;
        ctx.beginPath();
        ctx.moveTo(padL, wfTop - 1.5);
        ctx.lineTo(w - padR, wfTop - 1.5);
        ctx.stroke();
      }
    }

    // FFT dB grid + spectrum curve + peak hold
    if (fftH > 0) {
      ctx.textAlign = 'right';
      ctx.textBaseline = 'middle';
      for (const db of [0, -12, -24, -48, -72]) {
        if (db < minDb || db > maxDb) continue;
        const gy = Math.round(dbToY(db, fftTop, fftH)) + 0.5;
        ctx.strokeStyle = db === 0 ? theme.surfaces.borderStrong : theme.surfaces.grid;
        ctx.beginPath();
        ctx.moveTo(padL, gy);
        ctx.lineTo(w - padR, gy);
        ctx.stroke();
        ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.dim;
        ctx.fillText(String(db), padL - 4, gy);
      }

      const samples = Math.max(48, Math.min(220, Math.round(gw / 2)));
      const bottomY = fftTop + fftH;

      // Filled gradient spectrum area
      const grad = ctx.createLinearGradient(0, fftTop, 0, bottomY);
      grad.addColorStop(0, withAlpha(warm, theme.mode === 'light' ? 0.35 : 0.42));
      grad.addColorStop(0.35, withAlpha(primary, theme.mode === 'light' ? 0.24 : 0.3));
      grad.addColorStop(1, withAlpha(primary, 0.03));
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.moveTo(padL, bottomY);
      for (let i = 0; i <= samples; i++) {
        const u = i / samples;
        const x = padL + u * gw;
        const y = dbToY(sampleSmoothedAtLog(u), fftTop, fftH);
        ctx.lineTo(x, y);
      }
      ctx.lineTo(padL + gw, bottomY);
      ctx.closePath();
      ctx.fill();

      // Main spectrum trace
      ctx.strokeStyle = primary;
      ctx.lineWidth = 1.6;
      ctx.beginPath();
      for (let i = 0; i <= samples; i++) {
        const u = i / samples;
        const x = padL + u * gw;
        const y = dbToY(sampleSmoothedAtLog(u), fftTop, fftH);
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();

      // Peak-hold dashed trace
      ctx.strokeStyle = withAlpha(warm, 0.72);
      ctx.lineWidth = 1;
      ctx.setLineDash([2, 2]);
      ctx.beginPath();
      for (let i = 0; i <= samples; i++) {
        const u = i / samples;
        const x = padL + u * gw;
        const y = dbToY(samplePeakAtLog(u), fftTop, fftH);
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();
      ctx.setLineDash([]);
    }

    // Hover crosshair & exact Hz / musical note / dB readout
    let readout = mode === 'waterfall' ? 'WATERFALL' : mode === 'split' ? 'FFT + SPEC' : 'FFT PEAK';
    if (hoverX >= padL && hoverX <= padL + gw && hoverY >= padT && hoverY <= h - padB) {
      const u = (hoverX - padL) / gw;
      const hz = xToFreq(hoverX - padL, gw);
      const db = sampleSmoothedAtLog(u);
      ctx.strokeStyle = withAlpha(theme.ink.wellText ?? theme.ink.text, 0.45);
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(hoverX + 0.5, padT);
      ctx.lineTo(hoverX + 0.5, h - padB);
      ctx.stroke();
      const hzTxt = hz >= 1000 ? `${(hz / 1000).toFixed(2)}kHz` : `${Math.round(hz)}Hz`;
      readout = `${hzTxt} (${freqToNoteLabel(hz)}) · ${db.toFixed(1)} dB`;
    }

    // Header bar inside well
    ctx.font = `600 9.5px ${theme.typography.mono}`;
    ctx.textAlign = 'left';
    ctx.textBaseline = 'top';
    ctx.fillStyle = primary;
    ctx.fillText(title, 6, 4);
    ctx.textAlign = 'right';
    ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.muted;
    ctx.fillText(readout, w - 6, 4);
    ctx.textAlign = 'left';

    strokeRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.border, 1);
  });

  function pushBins(bins, options = {}) {
    if (!bins || !bins.length) return;
    const isLinear = options.linear === true;
    const isByte = bins instanceof Uint8Array;
    const srcLen = bins.length;
    const nyquist = (options.sampleRate ?? sampleRate) * 0.5;
    for (let i = 0; i < binCount; i++) {
      let srcIdx;
      if (options.logSpaced) {
        srcIdx = Math.min(srcLen - 1, Math.floor((i / binCount) * srcLen));
      } else {
        const f = 20 * Math.pow(1000, i / Math.max(1, binCount - 1));
        srcIdx = clamp(Math.round((f / Math.max(1, nyquist)) * (srcLen - 1)), 0, srcLen - 1);
      }
      let db;
      if (isByte) {
        db = minDb + (bins[srcIdx] / 255) * (maxDb - minDb);
      } else if (isLinear) {
        const mag = Math.max(1e-5, Number(bins[srcIdx]) || 0);
        db = 20 * Math.log10(mag);
      } else {
        db = Number(bins[srcIdx]);
      }
      if (!Number.isFinite(db)) db = minDb;
      db = clamp(db, minDb, maxDb);
      smoothed[i] = smoothed[i] * smoothing + db * (1 - smoothing);
      peaks[i] = Math.max(smoothed[i], peaks[i] - peakDecay);
    }
    const base = wfHead * binCount;
    wfHistory.set(smoothed, base);
    wfHead = (wfHead + 1) % wfRows;
    paint();
  }

  element.addEventListener('pointermove', (e) => {
    const rect = element.getBoundingClientRect();
    hoverX = e.clientX - rect.left;
    hoverY = e.clientY - rect.top;
    paint();
  });
  element.addEventListener('pointerleave', () => {
    hoverX = -1;
    hoverY = -1;
    paint();
  });
  element.addEventListener('click', () => {
    peaks.set(smoothed);
    paint();
  });

  paint();
  return finishMount(
    {
      element,
      paint,
      pushBins,
      getMode: () => mode,
      setMode(next) {
        if (next === 'fft' || next === 'waterfall' || next === 'split') {
          mode = next;
          paint();
        }
      },
      resetPeaks() {
        peaks.set(smoothed);
        paint();
      },
      destroy() {
        cleanup();
      },
    },
    spec,
  );
}

// ── 2. Stereo Vectorscope / Goniometer + Phase Correlation Meter ─────────────

export function mountVectorscope(element, spec = {}) {
  const maxPoints = Math.max(64, Math.min(1024, Math.floor(spec.points ?? 256)));
  const leftBuf = new Float32Array(maxPoints);
  const rightBuf = new Float32Array(maxPoints);
  let correlation = spec.empty ? 0 : clamp(Number(spec.correlation ?? 0.68), -1, 1);
  let widthPct = spec.empty ? 0 : clamp(Number(spec.widthPct ?? 54), 0, 100);
  let hasSignal = !spec.empty;
  const title = spec.title ?? 'VECTORSCOPE';
  const paletteKey = typeof spec.palette === 'string' ? spec.palette : 'green';

  if (!spec.empty) {
    // Rich stereo supersaw/pad Lissajous preview
    for (let i = 0; i < maxPoints; i++) {
      const t = (i / maxPoints) * Math.PI * 2;
      const env = 0.55 + 0.35 * Math.sin(t * 2 + 0.3);
      leftBuf[i] = Math.sin(t * 3) * 0.65 * env + Math.cos(t * 7 + 0.4) * 0.25 * env;
      rightBuf[i] = Math.sin(t * 3 + 0.48) * 0.65 * env + Math.cos(t * 7 - 0.5) * 0.25 * env;
    }
  }

  if (spec.height) element.style.height = `${spec.height}px`;
  else element.style.height = '148px';
  element.tabIndex = 0;
  element.setAttribute('role', 'img');
  element.setAttribute('aria-label', `${title} stereo goniometer and phase correlation meter`);

  const { paint, cleanup } = setupCanvas(element, 'mf-vectorscope', (canvas) => {
    const { ctx, w, h } = getCtx(canvas, element, 180, 148);
    const theme = resolveTheme(element);
    const r = theme.radii.well;
    const primary = resolvePalettePair(theme, paletteKey).colour;

    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.well);

    const corrBarH = 26;
    const scopeTop = 18;
    const scopeH = Math.max(36, h - scopeTop - corrBarH - 8);
    const cx = w / 2;
    const cy = scopeTop + scopeH / 2;
    const rad = Math.max(14, Math.min(w * 0.4, scopeH * 0.43));

    // Concentric graticule circles & 45° L/R + M/S axes
    ctx.strokeStyle = theme.surfaces.grid;
    ctx.lineWidth = 1;
    for (const k of [0.5, 1]) {
      ctx.beginPath();
      ctx.arc(cx, cy, rad * k, 0, Math.PI * 2);
      ctx.stroke();
    }
    const diag = rad * 0.7071;
    ctx.beginPath();
    ctx.moveTo(cx, cy - rad);
    ctx.lineTo(cx, cy + rad);
    ctx.moveTo(cx - rad, cy);
    ctx.lineTo(cx + rad, cy);
    ctx.moveTo(cx - diag, cy - diag);
    ctx.lineTo(cx + diag, cy + diag);
    ctx.moveTo(cx + diag, cy - diag);
    ctx.lineTo(cx - diag, cy + diag);
    ctx.stroke();

    // Axis corner markers (L / R / M)
    ctx.font = `600 8px ${theme.typography.mono}`;
    ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.dim;
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillText('L', cx - diag - 7, cy - diag - 3);
    ctx.fillText('R', cx + diag + 7, cy - diag - 3);
    ctx.fillText('M', cx, cy - rad - 6);

    // 45° rotated M/S Lissajous stereo cloud + connected trace
    ctx.strokeStyle = withAlpha(primary, theme.mode === 'light' ? 0.45 : 0.35);
    ctx.lineWidth = 1.1;
    ctx.beginPath();
    for (let i = 0; i < maxPoints; i++) {
      const l = clamp(leftBuf[i], -1, 1);
      const ri = clamp(rightBuf[i], -1, 1);
      const mid = (l + ri) * 0.7071;
      const side = (l - ri) * 0.7071;
      const px = cx - side * rad;
      const py = cy - mid * rad;
      if (i === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    }
    ctx.stroke();

    ctx.fillStyle = withAlpha(primary, theme.mode === 'light' ? 0.85 : 0.9);
    for (let i = 0; i < maxPoints; i += 2) {
      const l = clamp(leftBuf[i], -1, 1);
      const ri = clamp(rightBuf[i], -1, 1);
      const mid = (l + ri) * 0.7071;
      const side = (l - ri) * 0.7071;
      ctx.fillRect(cx - side * rad - 0.8, cy - mid * rad - 0.8, 1.8, 1.8);
    }

    // Bottom Phase Correlation Meter (-1 .. 0 .. +1)
    const barX = 8;
    const barW = Math.max(20, w - 16);
    const barY = h - corrBarH + 2;
    const barH = 7;
    fillRoundedRect(ctx, barX, barY, barW, barH, theme.radii.control, theme.surfaces.control);
    const midX = barX + barW / 2;
    const corrX = barX + (correlation + 1) * 0.5 * barW;
    const corrCol =
      correlation < 0
        ? theme.status.err
        : correlation < 0.25
          ? theme.status.warn
          : theme.status.live;
    if (hasSignal) {
      fillRoundedRect(
        ctx,
        Math.min(midX, corrX),
        barY + 1,
        Math.max(2, Math.abs(corrX - midX)),
        barH - 2,
        1,
        corrCol,
      );
    }
    ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.dim;
    ctx.fillRect(Math.round(midX), barY - 1, 1, barH + 2);

    ctx.font = `600 8px ${theme.typography.mono}`;
    ctx.textBaseline = 'top';
    ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.dim;
    ctx.textAlign = 'left';
    ctx.fillText('-1', barX, barY + barH + 1);
    ctx.textAlign = 'center';
    ctx.fillStyle = hasSignal ? corrCol : (theme.ink.wellMuted ?? theme.ink.dim);
    ctx.fillText(
      hasSignal ? `Φ ${correlation >= 0 ? '+' : ''}${correlation.toFixed(2)}` : 'Φ 0.00',
      midX,
      barY + barH + 1,
    );
    ctx.textAlign = 'right';
    ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.dim;
    ctx.fillText('+1', barX + barW, barY + barH + 1);

    // Header
    ctx.font = `600 9.5px ${theme.typography.mono}`;
    ctx.textAlign = 'left';
    ctx.textBaseline = 'top';
    ctx.fillStyle = primary;
    ctx.fillText(title, 6, 4);
    ctx.textAlign = 'right';
    ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.muted;
    ctx.fillText(hasSignal ? `W ${Math.round(widthPct)}%` : 'IDLE', w - 6, 4);
    ctx.textAlign = 'left';

    strokeRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.border, 1);
  });

  function pushStereo(left, right) {
    if (!left || !right) return;
    const n = Math.min(left.length, right.length);
    if (!n) return;
    const stride = Math.max(1, Math.floor(n / maxPoints));
    let sumLR = 0;
    let sumLL = 0;
    let sumRR = 0;
    let sumMid = 0;
    let sumSide = 0;
    let outIdx = 0;
    for (let i = 0; i < n && outIdx < maxPoints; i += stride) {
      const l = Number(left[i]) || 0;
      const ri = Number(right[i]) || 0;
      leftBuf[outIdx] = l;
      rightBuf[outIdx] = ri;
      outIdx++;
      sumLR += l * ri;
      sumLL += l * l;
      sumRR += ri * ri;
      const m = (l + ri) * 0.5;
      const s = (l - ri) * 0.5;
      sumMid += m * m;
      sumSide += s * s;
    }
    const denom = Math.sqrt(sumLL * sumRR);
    if (denom > 1e-9) {
      const nextCorr = clamp(sumLR / denom, -1, 1);
      correlation = correlation * 0.7 + nextCorr * 0.3;
    }
    const totalEnergy = sumMid + sumSide;
    hasSignal = totalEnergy > 1e-8;
    if (totalEnergy > 1e-9) {
      widthPct = widthPct * 0.7 + clamp((sumSide / totalEnergy) * 140, 0, 100) * 0.3;
    }
    paint();
  }

  paint();
  return finishMount(
    {
      element,
      paint,
      pushStereo,
      getCorrelation: () => correlation,
      getWidthPct: () => widthPct,
      destroy() {
        cleanup();
      },
    },
    spec,
  );
}

// ── 3. Rolling Loudness & Gain-Reduction History (Dynamics & Limiting) ───

export function mountDynamicsHistory(element, spec = {}) {
  const capacity = Math.max(48, Math.min(512, Math.floor(spec.history ?? 160)));
  const minDb = spec.minDb ?? -48;
  const maxDb = spec.maxDb ?? 0;
  let thresholdDb = clamp(Number(spec.thresholdDb ?? -10), minDb, maxDb);
  const title = spec.title ?? 'DYNAMICS';

  const inputHist = new Float32Array(capacity).fill(minDb);
  const outputHist = new Float32Array(capacity).fill(minDb);
  const grHist = new Float32Array(capacity).fill(0); // negative dB (0 down to -24)
  let head = 0;
  let lufsM = Number(spec.lufsM ?? -11.4);
  let lufsS = Number(spec.lufsS ?? -12.8);
  let truePeakDb = Number(spec.truePeakDb ?? -0.8);
  let maxGrDb = Number(spec.maxGrDb ?? -5.2);

  if (!spec.empty) {
    for (let i = 0; i < capacity; i++) {
      const beat = i % 20;
      const kick = Math.exp(-beat * 0.28) * 18;
      const snare = beat >= 10 ? Math.exp(-(beat - 10) * 0.32) * 14 : 0;
      const bed = -22 + Math.sin(i * 0.14) * 3.5;
      const inp = clamp(bed + kick + snare, minDb, -0.4);
      const gr = inp > thresholdDb ? -(inp - thresholdDb) * 0.68 : 0;
      inputHist[i] = inp;
      grHist[i] = clamp(gr, -24, 0);
      outputHist[i] = clamp(inp + grHist[i], minDb, -0.3);
    }
  }

  if (spec.height) element.style.height = `${spec.height}px`;
  else element.style.height = '148px';
  element.tabIndex = 0;
  element.setAttribute('role', 'img');
  element.setAttribute('aria-label', `${title} loudness and gain-reduction history`);

  const { paint, cleanup } = setupCanvas(element, 'mf-dynamics-history', (canvas) => {
    const { ctx, w, h } = getCtx(canvas, element, 360, 148);
    const theme = resolveTheme(element);
    const r = theme.radii.well;
    const waveCol = resolvePalettePair(theme, 'blue').colour;
    const grCol = resolvePalettePair(theme, 'amber').colour;

    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.well);

    const readoutW = w >= 260 ? 86 : 0;
    const padL = 24;
    const padR = readoutW + 8;
    const padT = 18;
    const padB = 8;
    const gw = Math.max(24, w - padL - padR);
    const gh = Math.max(24, h - padT - padB);

    const dbToY = (db) =>
      padT + ((maxDb - clamp(db, minDb, maxDb)) / Math.max(1, maxDb - minDb)) * gh;
    const grToY = (grDb) => padT + (clamp(-grDb, 0, 24) / 24) * (gh * 0.72);

    // Horizontal dB grid
    ctx.font = `500 8px ${theme.typography.mono}`;
    ctx.textAlign = 'right';
    ctx.textBaseline = 'middle';
    for (const db of [0, -6, -12, -24, -36]) {
      if (db < minDb) continue;
      const gy = Math.round(dbToY(db)) + 0.5;
      ctx.strokeStyle = db === 0 ? theme.surfaces.borderStrong : theme.surfaces.grid;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(padL, gy);
      ctx.lineTo(padL + gw, gy);
      ctx.stroke();
      ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.dim;
      ctx.fillText(String(db), padL - 4, gy);
    }

    // Input silhouette (subtle background)
    const bottomY = padT + gh;
    ctx.fillStyle = withAlpha(
      theme.ink.wellMuted ?? theme.ink.muted,
      theme.mode === 'light' ? 0.18 : 0.14,
    );
    ctx.beginPath();
    ctx.moveTo(padL, bottomY);
    for (let i = 0; i < capacity; i++) {
      const idx = (head + i) % capacity;
      const x = padL + (i / Math.max(1, capacity - 1)) * gw;
      ctx.lineTo(x, dbToY(inputHist[idx]));
    }
    ctx.lineTo(padL + gw, bottomY);
    ctx.closePath();
    ctx.fill();

    // Output silhouette (foreground)
    ctx.fillStyle = withAlpha(waveCol, theme.mode === 'light' ? 0.34 : 0.3);
    ctx.beginPath();
    ctx.moveTo(padL, bottomY);
    for (let i = 0; i < capacity; i++) {
      const idx = (head + i) % capacity;
      const x = padL + (i / Math.max(1, capacity - 1)) * gw;
      ctx.lineTo(x, dbToY(outputHist[idx]));
    }
    ctx.lineTo(padL + gw, bottomY);
    ctx.closePath();
    ctx.fill();

    ctx.strokeStyle = waveCol;
    ctx.lineWidth = 1.25;
    ctx.beginPath();
    for (let i = 0; i < capacity; i++) {
      const idx = (head + i) % capacity;
      const x = padL + (i / Math.max(1, capacity - 1)) * gw;
      const y = dbToY(outputHist[idx]);
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();

    // Threshold / ceiling dashed line
    const threshY = Math.round(dbToY(thresholdDb)) + 0.5;
    ctx.strokeStyle = withAlpha(theme.ink.wellMuted ?? theme.ink.muted, 0.55);
    ctx.setLineDash([3, 3]);
    ctx.beginPath();
    ctx.moveTo(padL, threshY);
    ctx.lineTo(padL + gw, threshY);
    ctx.stroke();
    ctx.setLineDash([]);

    // Gain-Reduction trace hanging down from 0 dB top ceiling
    ctx.fillStyle = withAlpha(grCol, theme.mode === 'light' ? 0.28 : 0.26);
    ctx.beginPath();
    ctx.moveTo(padL, padT);
    for (let i = 0; i < capacity; i++) {
      const idx = (head + i) % capacity;
      const x = padL + (i / Math.max(1, capacity - 1)) * gw;
      ctx.lineTo(x, grToY(grHist[idx]));
    }
    ctx.lineTo(padL + gw, padT);
    ctx.closePath();
    ctx.fill();

    ctx.strokeStyle = grCol;
    ctx.lineWidth = 1.7;
    ctx.beginPath();
    for (let i = 0; i < capacity; i++) {
      const idx = (head + i) % capacity;
      const x = padL + (i / Math.max(1, capacity - 1)) * gw;
      const y = grToY(grHist[idx]);
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();

    // Right-hand broadcast telemetry column (LUFS-M, LUFS-S, True Peak, Max GR)
    if (readoutW > 0) {
      const rx = w - readoutW - 2;
      ctx.strokeStyle = theme.surfaces.border;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(rx - 3, padT);
      ctx.lineTo(rx - 3, h - padB);
      ctx.stroke();

      const rows = [
        ['LUFS-M', `${lufsM.toFixed(1)}`, theme.ink.wellText ?? theme.ink.text],
        ['LUFS-S', `${lufsS.toFixed(1)}`, theme.ink.wellMuted ?? theme.ink.muted],
        [
          'TRUE PK',
          `${truePeakDb.toFixed(1)}`,
          truePeakDb > -0.1 ? theme.status.err : theme.status.live,
        ],
        ['MAX GR', `${maxGrDb.toFixed(1)}`, grCol],
      ];
      const stepY = gh / rows.length;
      ctx.textAlign = 'left';
      for (let i = 0; i < rows.length; i++) {
        const [lbl, val, col] = rows[i];
        const ry = padT + i * stepY + 2;
        ctx.font = `600 7.5px ${theme.typography.mono}`;
        ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.dim;
        ctx.textBaseline = 'top';
        ctx.fillText(lbl, rx + 2, ry);
        ctx.font = `700 10.5px ${theme.typography.mono}`;
        ctx.fillStyle = col;
        ctx.fillText(val, rx + 2, ry + 9);
      }
    }

    // Header
    ctx.font = `600 9.5px ${theme.typography.mono}`;
    ctx.textAlign = 'left';
    ctx.textBaseline = 'top';
    ctx.fillStyle = grCol;
    ctx.fillText(title, 6, 4);
    ctx.textAlign = 'right';
    ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.muted;
    ctx.fillText(`THR ${thresholdDb.toFixed(1)} dB`, padL + gw, 4);
    ctx.textAlign = 'left';

    strokeRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.border, 1);
  });

  function pushFrame(frame = {}) {
    const inp = clamp(Number(frame.inputDb ?? minDb), minDb, maxDb);
    const gr = clamp(Number(frame.grDb ?? 0), -24, 0);
    const out = clamp(Number(frame.outputDb ?? inp + gr), minDb, maxDb);
    inputHist[head] = inp;
    outputHist[head] = out;
    grHist[head] = gr;
    head = (head + 1) % capacity;
    if (Number.isFinite(frame.lufsM)) lufsM = frame.lufsM;
    if (Number.isFinite(frame.lufsS)) lufsS = frame.lufsS;
    if (Number.isFinite(frame.truePeakDb)) truePeakDb = Math.max(truePeakDb, frame.truePeakDb);
    if (gr < maxGrDb) maxGrDb = gr;
    paint();
  }

  element.addEventListener('click', () => {
    truePeakDb = -60;
    maxGrDb = 0;
    paint();
  });

  paint();
  return finishMount(
    {
      element,
      paint,
      pushFrame,
      setThreshold(db) {
        thresholdDb = clamp(Number(db) || 0, minDb, maxDb);
        paint();
      },
      resetPeaks() {
        truePeakDb = -60;
        maxGrDb = 0;
        paint();
      },
      destroy() {
        cleanup();
      },
    },
    spec,
  );
}
