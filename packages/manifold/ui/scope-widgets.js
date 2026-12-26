// @ts-self-types="./scope-widgets.d.ts"
// Precision Time-Domain, Mastering Loudness & Transfer Inspection Widgets:
// - mountOscilloscope  : Zero-crossing pitch-locked triggered scope with A/B trace & freeze
// - mountLoudnessMeter : Broadcast LUFS (M/S/I/LRA/dBTP) bars + scrolling target history
// - mountTransferPlot  : Log-frequency Bode Magnitude+Phase OR 3-Band Reverb RT60 Decay plot
// Zero external dependencies. Theme-reactive via resolveTheme() / onThemeChange().

import { selectNonCollidingTicks } from './analysis-widgets.js';
import { resolveWidgetAccentColour } from './control-styles.js';
import {
  mixHex,
  observeResize,
  onThemeChange,
  resolveTheme,
  withAlpha,
  finishMount,
} from './theme.js';

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));

function setupCanvas(element, widthHint, heightHint) {
  if (!element.style.height) element.style.height = `${heightHint}px`;
  const canvas = document.createElement('canvas');
  canvas.style.display = 'block';
  canvas.style.width = '100%';
  canvas.style.height = '100%';
  canvas.style.userSelect = 'none';
  canvas.style.touchAction = 'none';
  element.replaceChildren(canvas);
  const measure = () => {
    const rect = canvas.getBoundingClientRect?.() ?? { width: 0, height: 0 };
    return {
      width: Math.max(140, Math.round(rect.width || element.clientWidth || widthHint)),
      height: Math.max(90, Math.round(rect.height || element.clientHeight || heightHint)),
    };
  };
  return { canvas, measure };
}

function resolvePalette(theme, key, fallback) {
  if (!key) return fallback;
  if (key.startsWith('#') || key.startsWith('rgb')) return key;
  return theme.palette?.[key]?.colour ?? fallback;
}

function defaultScopeBuffer(len = 512, phaseOffset = 0, harmonic = 0.35) {
  const out = new Float32Array(len);
  for (let i = 0; i < len; i++) {
    const t = (i / len) * Math.PI * 6 + phaseOffset;
    out[i] = clamp(
      Math.sin(t) * 0.68 +
        Math.sin(t * 2 + 0.4) * harmonic +
        Math.sin(t * 3 - 0.3) * (harmonic * 0.45),
      -0.98,
      0.98,
    );
  }
  return out;
}

// ── 1. Zero-Crossing Triggered Oscilloscope ──────────────────────────────────

export function mountOscilloscope(element, spec = {}) {
  const { canvas, measure } = setupCanvas(element, spec.width ?? 480, spec.height ?? 186);
  const title = spec.title ?? 'TRIGGERED OSCILLOSCOPE';
  let samples = spec.empty
    ? new Float32Array(0)
    : (spec.samples ?? defaultScopeBuffer(512, 0.25, 0.32));
  let compareSamples = spec.empty
    ? null
    : spec.compareSamples === undefined
      ? defaultScopeBuffer(512, 0.25, 0.08)
      : spec.compareSamples;
  let triggerLevel = clamp(Number(spec.triggerLevel ?? 0), -0.9, 0.9);
  let zoom = clamp(Number(spec.zoom ?? 2), 1, 6);
  let frozen = Boolean(spec.frozen);
  let sampleRate = Number(spec.sampleRate ?? 48000);

  function findRisingTrigger(buf, level) {
    const searchLimit = Math.max(1, Math.floor(buf.length * 0.45));
    for (let i = 1; i < searchLimit; i++) {
      if (buf[i - 1] < level && buf[i] >= level) {
        const denom = Math.max(1e-6, buf[i] - buf[i - 1]);
        return i - 1 + (level - buf[i - 1]) / denom;
      }
    }
    return 0;
  }

  function estimateFreq(buf, startIdx) {
    const s0 = Math.floor(startIdx);
    let crossings = [];
    for (let i = s0 + 2; i < buf.length - 1 && crossings.length < 4; i++) {
      if (buf[i - 1] < 0 && buf[i] >= 0) crossings.push(i);
    }
    if (crossings.length >= 2) {
      const period = crossings[1] - crossings[0];
      if (period > 2) return sampleRate / period;
    }
    return 0;
  }

  function draw() {
    const theme = resolveTheme(element);
    const { width: w, height: h } = measure();
    const dpr = window.devicePixelRatio || 1;
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
    }
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const isLight = theme.mode === 'light';
    const colA = spec.palette
      ? resolvePalette(theme, spec.palette, theme.accent)
      : resolveWidgetAccentColour(element, theme, {
          fallback: resolvePalette(theme, 'cyan', theme.accent),
        });
    const colB = resolvePalette(theme, spec.comparePalette ?? 'amber', theme.accentAlt);
    const padL = 34;
    const padR = 10;
    const padT = 22;
    const padB = 12;
    const gw = Math.max(60, w - padL - padR);
    const gh = Math.max(40, h - padT - padB);

    ctx.fillStyle = theme.surfaces.well;
    ctx.fillRect(0, 0, w, h);

    // Graticule grid (8 x 4 divisions)
    ctx.strokeStyle = withAlpha(theme.surfaces.grid, 0.85);
    ctx.lineWidth = 1;
    for (let i = 0; i <= 8; i++) {
      const x = Math.round(padL + (i / 8) * gw) + 0.5;
      ctx.beginPath();
      ctx.moveTo(x, padT);
      ctx.lineTo(x, padT + gh);
      ctx.stroke();
    }
    for (let j = 0; j <= 4; j++) {
      const y = Math.round(padT + (j / 4) * gh) + 0.5;
      ctx.strokeStyle =
        j === 2
          ? withAlpha(theme.surfaces.borderStrong, 0.9)
          : withAlpha(theme.surfaces.grid, 0.85);
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(padL + gw, y);
      ctx.stroke();
    }

    // Y-axis amplitude labels (+1, 0, -1)
    ctx.font = `600 8px ${theme.typography.mono}`;
    ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.dim;
    ctx.textAlign = 'right';
    ctx.textBaseline = 'middle';
    ctx.fillText('+1.0', padL - 4, padT + 4);
    ctx.fillText(' 0.0', padL - 4, padT + gh / 2);
    ctx.fillText('-1.0', padL - 4, padT + gh - 4);
    ctx.textAlign = 'left';

    // Trigger threshold guide line
    const trigY = padT + (0.5 - triggerLevel * 0.45) * gh;
    ctx.save();
    ctx.setLineDash([4, 4]);
    ctx.strokeStyle = withAlpha(theme.status.warn, 0.65);
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(padL, trigY);
    ctx.lineTo(padL + gw, trigY);
    ctx.stroke();
    ctx.restore();
    ctx.fillStyle = theme.status.warn;
    ctx.beginPath();
    ctx.moveTo(padL - 1, trigY);
    ctx.lineTo(padL + 5, trigY - 3.5);
    ctx.lineTo(padL + 5, trigY + 3.5);
    ctx.closePath();
    ctx.fill();

    const drawTrace = (buf, colour, lineW, alpha, filled) => {
      if (!buf || buf.length < 4) return 0;
      const trig = findRisingTrigger(buf, triggerLevel);
      const visible = Math.max(32, Math.floor((buf.length - trig) / zoom));
      ctx.save();
      ctx.beginPath();
      ctx.rect(padL, padT, gw, gh);
      ctx.clip();

      ctx.beginPath();
      for (let i = 0; i < visible; i++) {
        const idx = Math.min(buf.length - 1, Math.floor(trig + i));
        const x = padL + (i / Math.max(1, visible - 1)) * gw;
        const y = padT + (0.5 - clamp(buf[idx], -1.1, 1.1) * 0.45) * gh;
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.strokeStyle = withAlpha(colour, alpha);
      ctx.lineWidth = lineW;
      ctx.stroke();

      if (filled) {
        ctx.lineTo(padL + gw, padT + gh / 2);
        ctx.lineTo(padL, padT + gh / 2);
        ctx.closePath();
        ctx.fillStyle = withAlpha(colour, isLight ? 0.12 : 0.14);
        ctx.fill();
      }
      ctx.restore();
      return trig;
    };

    if (compareSamples) drawTrace(compareSamples, colB, 1.25, 0.55, false);
    const hasSignal = samples && samples.length >= 4;
    let peak = 0;
    if (hasSignal) {
      for (let i = 0; i < samples.length; i++) peak = Math.max(peak, Math.abs(samples[i]));
    }
    const trigIdx = hasSignal && peak > 1e-4 ? drawTrace(samples, colA, 2, 1, true) : 0;
    if (!hasSignal || peak <= 1e-4) {
      ctx.strokeStyle = withAlpha(colA, 0.6);
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      ctx.moveTo(padL, padT + gh / 2);
      ctx.lineTo(padL + gw, padT + gh / 2);
      ctx.stroke();
    }
    const hz = hasSignal && peak > 1e-4 ? estimateFreq(samples, trigIdx) : 0;

    // Header overlay — measure & adapt so title and readout never collide at narrow widths
    ctx.font = `700 9.5px ${theme.typography.mono}`;
    const measureW = (text) =>
      typeof ctx.measureText === 'function' ? ctx.measureText(text).width : text.length * 6;
    const truncateText = (text, maxW) => {
      if (maxW <= 0) return '';
      if (measureW(text) <= maxW) return text;
      const ellipsis = '…';
      if (measureW(ellipsis) > maxW) return '';
      let out = text;
      while (out.length > 0 && measureW(out + ellipsis) > maxW) {
        out = out.slice(0, -1);
      }
      return out ? out + ellipsis : '';
    };

    const rawLeft = frozen ? `${title} · HOLD` : title;
    const availW = Math.max(0, w - 16);
    const minGap = 8;
    const hzText = hz > 15 ? `${hz.toFixed(0)} Hz · ` : '';
    const rightCandidates =
      hasSignal && peak > 1e-4
        ? w < 210
          ? [`PK ${peak.toFixed(2)}`]
          : [
              `${hzText}PK ${peak.toFixed(2)} · ${zoom.toFixed(1)}×`,
              `${hzText}PK ${peak.toFixed(2)}`,
              `PK ${peak.toFixed(2)}`,
            ]
        : ['IDLE'];

    const fullLeftW = measureW(rawLeft);
    let rightText = '';
    for (const candidate of rightCandidates) {
      if (fullLeftW + minGap + measureW(candidate) <= availW) {
        rightText = candidate;
        break;
      }
    }
    let leftText = rawLeft;
    if (!rightText && rightCandidates.length > 0) {
      const compact = rightCandidates.at(-1);
      const compactW = measureW(compact);
      const maxLeftW = availW - minGap - compactW;
      if (maxLeftW >= 42) {
        leftText = truncateText(rawLeft, maxLeftW);
        rightText = compact;
      } else {
        leftText = truncateText(rawLeft, availW);
      }
    } else if (fullLeftW > availW) {
      leftText = truncateText(rawLeft, availW);
    }

    ctx.fillStyle = colA;
    ctx.textAlign = 'left';
    if (leftText) ctx.fillText(leftText, 8, 12);
    if (rightText) {
      ctx.textAlign = 'right';
      ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.muted;
      ctx.fillText(rightText, w - 8, 12);
    }
    ctx.textAlign = 'left';

    ctx.strokeStyle = theme.surfaces.border;
    ctx.lineWidth = 1;
    ctx.strokeRect(0.5, 0.5, w - 1, h - 1);
  }

  canvas.addEventListener('click', () => {
    frozen = !frozen;
    draw();
  });
  canvas.addEventListener(
    'wheel',
    (e) => {
      e.preventDefault();
      zoom = clamp(zoom + (e.deltaY > 0 ? -0.5 : 0.5), 1, 6);
      draw();
    },
    { passive: false },
  );

  const unsub = onThemeChange(draw);
  const stopResize = observeResize(element, draw);
  draw();

  return finishMount(
    {
      pushSamples(next, compare) {
        if (frozen) return;
        if (next) samples = next;
        if (compare !== undefined) compareSamples = compare;
        draw();
      },
      setTrigger(level) {
        triggerLevel = clamp(Number(level), -0.9, 0.9);
        draw();
      },
      setZoom(next) {
        zoom = clamp(Number(next), 1, 6);
        draw();
      },
      setFrozen(next) {
        frozen = Boolean(next);
        draw();
      },
      paint: draw,
      destroy() {
        unsub();
        stopResize();
      },
    },
    spec,
  );
}

// ── 2. Broadcast LUFS Loudness & True-Peak Meter ─────────────────────────────

export function mountLoudnessMeter(element, spec = {}) {
  const { canvas, measure } = setupCanvas(element, spec.width ?? 480, spec.height ?? 186);
  const title = spec.title ?? 'LOUDNESS · ITU-R BS.1770';
  let targetLufs = Number(spec.targetLufs ?? -14);
  let momentary = Number(spec.momentary ?? -12.4);
  let shortTerm = Number(spec.shortTerm ?? -13.6);
  let integrated = Number(spec.integrated ?? -14.1);
  let truePeak = Number(spec.truePeak ?? -0.8);
  let lra = Number(spec.lra ?? 5.4);
  const historyLen = 96;
  const history = new Float32Array(historyLen);
  for (let i = 0; i < historyLen; i++) {
    history[i] = -15.5 + Math.sin(i * 0.14) * 2.4 + Math.cos(i * 0.05) * 1.4;
  }

  function dbToUnit(db) {
    return clamp((db + 48) / 48, 0, 1);
  }

  function draw() {
    const theme = resolveTheme(element);
    const { width: w, height: h } = measure();
    const dpr = window.devicePixelRatio || 1;
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
    }
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const isLight = theme.mode === 'light';
    const colLive = theme.status.live;
    const colWarn = theme.status.warn;
    const colErr = theme.status.err;
    const colAccent = theme.accent;
    const compact = w < 320;

    ctx.fillStyle = theme.surfaces.well;
    ctx.fillRect(0, 0, w, h);

    // Header (responsive so title and target never collide at narrow rack widths)
    ctx.font = `700 9.5px ${theme.typography.mono}`;
    ctx.textBaseline = 'middle';
    const fullRight = `TARGET ${targetLufs.toFixed(0)} LUFS · LRA ${lra.toFixed(1)} LU`;
    const shortRight = w >= 210 ? `${targetLufs.toFixed(0)} LUFS` : `T ${targetLufs.toFixed(0)}`;
    const shortTitle = title === 'LOUDNESS · ITU-R BS.1770' ? 'LOUDNESS' : title;
    const fullFits =
      !compact &&
      (ctx.measureText?.(title)?.width ?? title.length * 6) +
        (ctx.measureText?.(fullRight)?.width ?? fullRight.length * 6) +
        24 <=
        w;
    const headerTitle = fullFits ? title : shortTitle;
    const headerRight = fullFits ? fullRight : shortRight;
    ctx.fillStyle = colAccent;
    ctx.fillText(headerTitle, 8, 12);
    ctx.textAlign = 'right';
    ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.dim;
    ctx.fillText(headerRight, w - 8, 12);
    ctx.textAlign = 'left';

    const topY = 24;
    const botY = compact ? h - 28 : h - 22;
    const meterH = Math.max(40, botY - topY);

    // 3 vertical LUFS bars (M, S, I) + True Peak
    const bars = [
      { key: 'M', val: momentary, col: colAccent },
      { key: 'S', val: shortTerm, col: colLive },
      { key: 'I', val: integrated, col: theme.accentAlt },
      { key: 'TP', val: truePeak, col: truePeak > -1 ? colErr : colWarn },
    ];

    if (compact) {
      // Compact 4-bar layout matching native Rust egui at narrow card widths (< 320px)
      const padX = 10;
      const barGap = Math.max(6, Math.min(12, Math.floor((w - padX * 2) * 0.05)));
      const innerW = Math.max(60, w - padX * 2);
      const slotW = (innerW - barGap * (bars.length - 1)) / bars.length;
      const barW = Math.max(12, Math.min(34, Math.floor(slotW)));
      bars.forEach((b, idx) => {
        const slotX = padX + idx * (slotW + barGap);
        const bx = Math.round(slotX + (slotW - barW) * 0.5);
        ctx.fillStyle = isLight ? mixHex(theme.surfaces.well, '#000000', 0.08) : '#080b10';
        ctx.fillRect(bx, topY, barW, meterH);

        const u = dbToUnit(b.val);
        const fh = Math.round(u * meterH);
        const fy = topY + meterH - fh;
        const g = ctx.createLinearGradient(0, topY + meterH, 0, topY);
        g.addColorStop(0, withAlpha(b.col, 0.72));
        g.addColorStop(0.76, b.col);
        g.addColorStop(0.92, colWarn);
        g.addColorStop(1, colErr);
        ctx.fillStyle = g;
        ctx.fillRect(bx + 1, fy, barW - 2, fh);

        if (b.key !== 'TP') {
          const ty = topY + meterH - dbToUnit(targetLufs) * meterH;
          ctx.fillStyle = isLight ? '#111827' : '#ffffff';
          ctx.fillRect(bx - 1, ty - 0.75, barW + 2, 1.5);
        }

        ctx.strokeStyle = theme.surfaces.border;
        ctx.lineWidth = 1;
        ctx.strokeRect(bx + 0.5, topY + 0.5, barW - 1, meterH - 1);

        const cx = slotX + slotW * 0.5;
        ctx.textAlign = 'center';
        ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.muted;
        ctx.font = `700 8.5px ${theme.typography.mono}`;
        ctx.fillText(b.key, cx, botY + 9);
        ctx.fillStyle = b.col;
        ctx.font = `700 8px ${theme.typography.mono}`;
        ctx.fillText(b.val.toFixed(1), cx, botY + 20);
      });
      ctx.textAlign = 'left';
      ctx.strokeStyle = theme.surfaces.border;
      ctx.lineWidth = 1;
      ctx.strokeRect(0.5, 0.5, w - 1, h - 1);
      return;
    }

    const barW = w >= 380 ? 18 : 16;
    const barGap = w >= 380 ? 8 : 6;
    const barsLeft = w >= 380 ? 10 : 8;
    bars.forEach((b, idx) => {
      const bx = barsLeft + idx * (barW + barGap);
      ctx.fillStyle = isLight ? mixHex(theme.surfaces.well, '#000000', 0.08) : '#080b10';
      ctx.fillRect(bx, topY, barW, meterH);

      const u = dbToUnit(b.val);
      const fh = Math.round(u * meterH);
      const fy = topY + meterH - fh;
      const g = ctx.createLinearGradient(0, topY + meterH, 0, topY);
      g.addColorStop(0, withAlpha(b.col, 0.72));
      g.addColorStop(0.76, b.col);
      g.addColorStop(0.92, colWarn);
      g.addColorStop(1, colErr);
      ctx.fillStyle = g;
      ctx.fillRect(bx + 1, fy, barW - 2, fh);

      // Target tick on LUFS bars
      if (b.key !== 'TP') {
        const ty = topY + meterH - dbToUnit(targetLufs) * meterH;
        ctx.fillStyle = isLight ? '#111827' : '#ffffff';
        ctx.fillRect(bx - 1, ty - 0.75, barW + 2, 1.5);
      }

      ctx.strokeStyle = theme.surfaces.border;
      ctx.lineWidth = 1;
      ctx.strokeRect(bx + 0.5, topY + 0.5, barW - 1, meterH - 1);

      ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.muted;
      ctx.font = `700 8.5px ${theme.typography.mono}`;
      ctx.textAlign = 'center';
      ctx.fillText(b.key, bx + barW / 2, botY + 11);
    });
    ctx.textAlign = 'left';

    // Middle-right: scrolling Short-Term loudness history graph + numeric readout pills
    const graphX = barsLeft + bars.length * (barW + barGap) + (w >= 380 ? 12 : 8);
    const readoutW = w >= 380 ? 108 : 92;
    const graphGap = w >= 380 ? 8 : 6;
    const graphW = Math.max(48, w - graphX - readoutW - graphGap - 8);

    ctx.fillStyle = isLight ? mixHex(theme.surfaces.well, '#000000', 0.04) : '#070a0f';
    ctx.fillRect(graphX, topY, graphW, meterH);

    // dB gridlines
    for (const db of [-6, -14, -24, -36]) {
      const y = topY + (1 - dbToUnit(db)) * meterH;
      const isTarget = Math.abs(db - targetLufs) < 1;
      ctx.strokeStyle = isTarget ? withAlpha(colWarn, 0.85) : withAlpha(theme.surfaces.grid, 0.75);
      ctx.lineWidth = isTarget ? 1.25 : 1;
      ctx.beginPath();
      ctx.moveTo(graphX, Math.round(y) + 0.5);
      ctx.lineTo(graphX + graphW, Math.round(y) + 0.5);
      ctx.stroke();
    }

    // History filled curve
    ctx.beginPath();
    for (let i = 0; i < historyLen; i++) {
      const x = graphX + (i / (historyLen - 1)) * graphW;
      const y = topY + (1 - dbToUnit(history[i])) * meterH;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.strokeStyle = colLive;
    ctx.lineWidth = 1.6;
    ctx.stroke();
    ctx.lineTo(graphX + graphW, topY + meterH);
    ctx.lineTo(graphX, topY + meterH);
    ctx.closePath();
    ctx.fillStyle = withAlpha(colLive, 0.16);
    ctx.fill();

    ctx.strokeStyle = theme.surfaces.border;
    ctx.strokeRect(graphX + 0.5, topY + 0.5, graphW - 1, meterH - 1);

    // Numeric LUFS readout column on right
    const rx = graphX + graphW + graphGap;
    const rows = [
      { label: 'INT LUFS', val: integrated.toFixed(1), col: theme.accentAlt },
      { label: 'SHORT', val: shortTerm.toFixed(1), col: colLive },
      { label: 'MOMENT', val: momentary.toFixed(1), col: colAccent },
      { label: 'TRUE PK', val: `${truePeak.toFixed(1)}`, col: truePeak > -1 ? colErr : colWarn },
    ];
    const rowH = (meterH - 9) / rows.length;
    rows.forEach((row, idx) => {
      const ry = topY + idx * (rowH + 3);
      ctx.fillStyle = theme.surfaces.panel;
      ctx.beginPath();
      ctx.roundRect(rx, ry, readoutW, rowH, 2);
      ctx.fill();
      ctx.strokeStyle = theme.surfaces.border;
      ctx.stroke();

      ctx.font = `700 7.5px ${theme.typography.mono}`;
      ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.dim;
      ctx.fillText(row.label, rx + 5, ry + rowH * 0.36);

      ctx.font = `700 12px ${theme.typography.mono}`;
      ctx.fillStyle = row.col;
      ctx.textAlign = 'right';
      ctx.fillText(row.val, rx + readoutW - 5, ry + rowH * 0.62);
      ctx.textAlign = 'left';
    });

    ctx.strokeStyle = theme.surfaces.border;
    ctx.lineWidth = 1;
    ctx.strokeRect(0.5, 0.5, w - 1, h - 1);
  }

  const unsub = onThemeChange(draw);
  const stopResize = observeResize(element, draw);
  draw();

  return finishMount(
    {
      pushMetrics(m) {
        if (m.momentary !== undefined) momentary = Number(m.momentary);
        if (m.shortTerm !== undefined) {
          shortTerm = Number(m.shortTerm);
          history.copyWithin(0, 1);
          history[historyLen - 1] = shortTerm;
        }
        if (m.integrated !== undefined) integrated = Number(m.integrated);
        if (m.truePeak !== undefined) truePeak = Number(m.truePeak);
        if (m.lra !== undefined) lra = Number(m.lra);
        draw();
      },
      setTarget(lufs) {
        targetLufs = clamp(Number(lufs), -30, -4);
        draw();
      },
      paint: draw,
      destroy() {
        unsub();
        stopResize();
      },
    },
    spec,
  );
}

// ── 3. Log-Frequency Bode Transfer / 3-Band Reverb RT60 Decay Plot ───────────

export function mountTransferPlot(element, spec = {}) {
  const { canvas, measure } = setupCanvas(element, spec.width ?? 480, spec.height ?? 186);
  let mode = spec.mode === 'rt60' ? 'rt60' : 'bode';
  let cutoffHz = Number(spec.cutoffHz ?? 1600);
  let resonance = Number(spec.resonance ?? 0.58);
  let rt60Low = Number(spec.rt60Low ?? 4.2);
  let rt60Mid = Number(spec.rt60Mid ?? 3.1);
  let rt60High = Number(spec.rt60High ?? 1.4);
  const title = spec.title ?? 'TRANSFER · BODE / RT60';

  function freqToX(hz, x0, gw) {
    const t = Math.log10(clamp(hz, 20, 20000) / 20) / Math.log10(20000 / 20);
    return x0 + t * gw;
  }

  function draw() {
    const theme = resolveTheme(element);
    const { width: w, height: h } = measure();
    const dpr = window.devicePixelRatio || 1;
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
    }
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const isLight = theme.mode === 'light';
    const colMag = spec.palette
      ? resolvePalette(theme, spec.palette, theme.accent)
      : resolveWidgetAccentColour(element, theme, {
          fallback: resolvePalette(theme, 'cyan', theme.accent),
        });
    const colPhase = resolvePalette(theme, 'amber', theme.status.warn);
    const padL = 36;
    const padR = 10;
    const padT = 22;
    const padB = 20;
    const gw = Math.max(60, w - padL - padR);
    const gh = Math.max(40, h - padT - padB);

    ctx.fillStyle = theme.surfaces.well;
    ctx.fillRect(0, 0, w, h);

    // Log frequency gridlines + collision-aware axis labels
    const freqs = [
      { f: 20, priority: 2 },
      { f: 50, priority: 0 },
      { f: 100, priority: 2 },
      { f: 200, priority: 0 },
      { f: 500, priority: 1 },
      { f: 1000, priority: 2 },
      { f: 2000, priority: 0 },
      { f: 5000, priority: 1 },
      { f: 10000, priority: 1 },
      { f: 20000, priority: 2 },
    ];
    ctx.font = `600 8px ${theme.typography.mono}`;
    ctx.textBaseline = 'middle';
    const measureW = (txt) =>
      typeof ctx.measureText === 'function' ? ctx.measureText(txt).width : txt.length * 5.2;
    const tickCandidates = [];
    for (const { f, priority } of freqs) {
      const x = Math.round(freqToX(f, padL, gw)) + 0.5;
      ctx.strokeStyle = withAlpha(theme.surfaces.grid, 0.85);
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(x, padT);
      ctx.lineTo(x, padT + gh);
      ctx.stroke();

      const label = f >= 1000 ? `${f / 1000}k` : String(f);
      tickCandidates.push({
        x,
        label,
        width: measureW(label),
        priority,
        align: 'center',
      });
    }
    const visibleTicks = selectNonCollidingTicks(tickCandidates, 6, {
      minX: padL - 6,
      maxX: w - 2,
    });
    ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.dim;
    ctx.textAlign = 'center';
    for (const tick of visibleTicks) {
      ctx.fillText(tick.label, tick.x, padT + gh + 10);
    }
    ctx.textAlign = 'left';

    // Horizontal gridlines
    for (let j = 0; j <= 4; j++) {
      const y = Math.round(padT + (j / 4) * gh) + 0.5;
      ctx.strokeStyle = withAlpha(theme.surfaces.grid, 0.8);
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(padL + gw, y);
      ctx.stroke();
    }

    const steps = 128;
    if (mode === 'bode') {
      // Y-axis dB labels (+18, 0, -36 dB)
      ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.dim;
      ctx.textAlign = 'right';
      ctx.fillText('+18', padL - 4, padT + 4);
      ctx.fillText('  0', padL - 4, padT + gh * 0.35);
      ctx.fillText('-36', padL - 4, padT + gh - 4);
      ctx.textAlign = 'left';

      const q = 0.5 + resonance * 7.5;
      // Phase trace (dashed)
      ctx.save();
      ctx.setLineDash([4, 3]);
      ctx.beginPath();
      for (let i = 0; i <= steps; i++) {
        const hz = 20 * Math.pow(1000, i / steps);
        const r = hz / Math.max(40, cutoffHz);
        const phase = -Math.atan2(r / q, 1 - r * r); // 0..-pi
        const x = padL + (i / steps) * gw;
        const y = padT + clamp(-phase / Math.PI, 0, 1) * gh;
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.strokeStyle = withAlpha(colPhase, 0.85);
      ctx.lineWidth = 1.25;
      ctx.stroke();
      ctx.restore();

      // Magnitude trace (2-pole resonant lowpass)
      ctx.beginPath();
      for (let i = 0; i <= steps; i++) {
        const hz = 20 * Math.pow(1000, i / steps);
        const r = hz / Math.max(40, cutoffHz);
        const denom = Math.hypot(1 - r * r, r / q);
        const db = 20 * Math.log10(1 / Math.max(1e-4, denom));
        const x = padL + (i / steps) * gw;
        const y = padT + clamp((18 - db) / 54, 0, 1) * gh;
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.strokeStyle = colMag;
      ctx.lineWidth = 2;
      ctx.stroke();
      ctx.lineTo(padL + gw, padT + gh);
      ctx.lineTo(padL, padT + gh);
      ctx.closePath();
      ctx.fillStyle = withAlpha(colMag, isLight ? 0.14 : 0.18);
      ctx.fill();
    } else {
      // 3-band FDN RT60 decay seconds vs frequency
      const maxSec = Math.max(6, Math.ceil(Math.max(rt60Low, rt60Mid, rt60High) + 1));
      ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.dim;
      ctx.textAlign = 'right';
      ctx.fillText(`${maxSec}s`, padL - 4, padT + 4);
      ctx.fillText(`${(maxSec / 2).toFixed(1)}s`, padL - 4, padT + gh / 2);
      ctx.fillText('0s', padL - 4, padT + gh - 4);
      ctx.textAlign = 'left';

      ctx.beginPath();
      for (let i = 0; i <= steps; i++) {
        const hz = 20 * Math.pow(1000, i / steps);
        const lowW = 1 / (1 + Math.pow(hz / 240, 2));
        const highW = 1 / (1 + Math.pow(3600 / hz, 2));
        const midW = Math.max(0, 1 - lowW - highW);
        const sec = lowW * rt60Low + midW * rt60Mid + highW * rt60High;
        const x = padL + (i / steps) * gw;
        const y = padT + (1 - clamp(sec / maxSec, 0, 1)) * gh;
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.strokeStyle = theme.accentAlt;
      ctx.lineWidth = 2;
      ctx.stroke();
      ctx.lineTo(padL + gw, padT + gh);
      ctx.lineTo(padL, padT + gh);
      ctx.closePath();
      ctx.fillStyle = withAlpha(theme.accentAlt, 0.2);
      ctx.fill();
    }

    // Header
    ctx.font = `700 9.5px ${theme.typography.mono}`;
    ctx.fillStyle = mode === 'bode' ? colMag : theme.accentAlt;
    ctx.fillText(title, 8, 12);
    ctx.textAlign = 'right';
    ctx.fillStyle = theme.ink.wellMuted ?? theme.ink.muted;
    ctx.fillText(
      mode === 'bode'
        ? `MAG + PHASE · FC ${Math.round(cutoffHz)} Hz · Q ${(0.5 + resonance * 7.5).toFixed(1)}`
        : `RT60 · LO ${rt60Low.toFixed(1)}s · MID ${rt60Mid.toFixed(1)}s · HI ${rt60High.toFixed(1)}s`,
      w - 8,
      12,
    );
    ctx.textAlign = 'left';

    ctx.strokeStyle = theme.surfaces.border;
    ctx.lineWidth = 1;
    ctx.strokeRect(0.5, 0.5, w - 1, h - 1);
  }

  const unsub = onThemeChange(draw);
  const stopResize = observeResize(element, draw);
  draw();

  return finishMount(
    {
      setMode(next) {
        mode = next === 'rt60' ? 'rt60' : 'bode';
        draw();
      },
      setBode({ cutoffHz: fc, resonance: res }) {
        if (fc !== undefined) cutoffHz = clamp(Number(fc), 20, 20000);
        if (res !== undefined) resonance = clamp(Number(res), 0, 1);
        draw();
      },
      setRt60({ low, mid, high }) {
        if (low !== undefined) rt60Low = clamp(Number(low), 0.1, 20);
        if (mid !== undefined) rt60Mid = clamp(Number(mid), 0.1, 20);
        if (high !== undefined) rt60High = clamp(Number(high), 0.1, 20);
        draw();
      },
      paint: draw,
      destroy() {
        unsub();
        stopResize();
      },
    },
    spec,
  );
}
