// @ts-self-types="./daw-widgets.d.ts"
// DAW Arrangement, Session & Console UI Primitives:
// - mountTransportBar    : Play/Stop/Loop/Rec/Metro, Bar.Beat.Tick LCD, draggable BPM + Tap, Time Sig, LUFS pill
// - mountTimeline        : Multi-track Arrangement View with zoomable ruler, loop brace, playhead, draggable/resizable MIDI & Audio clips
// - mountAutomationCurve : Interactive breakpoint automation lane (linear/exp/s-curve/step) with 1:1 `manifold/automation-lane` command export
// - mountClipLauncher    : Session View clip grid (Tracks × Scenes) with animated play progress & Scene Launch triggers
// - mountChannelStrip    : Full DAW mixer strip (header, insert slots, Pan/HPF/Aux sliders, M/S/R/Ø, vertical stereo-metered fader)
// Zero external dependencies. Theme-reactive via resolveTheme() / onThemeChange().

import {
  mixHex,
  observeResize,
  onThemeChange,
  resolvePalettePair,
  resolveTheme,
  withAlpha,
  finishMount,
} from './theme.js';
import { mountCompactSlider } from './compact-slider.js';
import { mountDropdown } from './dropdown.js';
import { mountFader } from './mixing-widgets.js';
import { enableTouchSurface } from './touch-drag.js';
import { createIcon } from './icons.js';
import { getSharedAnnouncer } from './a11y.js';

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));

function resolveColor(theme, key, fallback) {
  if (!key) return fallback;
  return resolvePalettePair(theme, key)?.colour ?? fallback;
}

function formatBarBeatTick(beat, beatsPerBar = 4) {
  const b = Math.max(0, Number.isFinite(beat) ? beat : 0);
  const bar = Math.floor(b / beatsPerBar) + 1;
  const beatInBar = Math.floor(b % beatsPerBar) + 1;
  const tick = Math.floor((b - Math.floor(b)) * 960);
  return `${String(bar).padStart(3, '0')}.${beatInBar}.${String(tick).padStart(3, '0')}`;
}

// ── 1. DAW Transport Bar ─────────────────────────────────────────────────────

export function mountTransportBar(element, spec = {}) {
  const state = {
    playing: Boolean(spec.playing),
    recording: Boolean(spec.recording),
    loop: spec.loop !== false,
    metronome: Boolean(spec.metronome),
    bpm: clamp(spec.bpm ?? 120, 40, 240),
    timeSig: spec.timeSig ?? '4/4',
    beat: spec.beat ?? 0,
    lufs: spec.lufs ?? null,
    peakDb: spec.peakDb ?? null,
    status: spec.status ?? 'IDLE',
  };
  let tapTimes = [];

  const bar = document.createElement('div');
  bar.className = 'mf-daw-transport';
  element.replaceChildren(bar);

  const mkBtn = (label, title, cls = '', iconName = null) => {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = `mf-daw-tbtn ${cls}`.trim();
    if (iconName) {
      b.append(createIcon(iconName, { size: 12 }));
      b.setAttribute('aria-label', title);
    } else {
      b.textContent = label;
    }
    b.title = title;
    return b;
  };

  const left = document.createElement('div');
  left.className = 'mf-daw-tgroup';
  const playBtn = mkBtn('', 'Play / Pause (Space)', 'mf-daw-play', 'play');
  const stopBtn = mkBtn('', 'Stop & Rewind', '', 'stop');
  const recBtn = mkBtn('', 'Record Arm', 'mf-daw-rec', 'record');
  const loopBtn = mkBtn('', 'Toggle Loop', '', 'loop');
  const metroBtn = mkBtn('', 'Metronome', '', 'metronome');
  left.append(playBtn, stopBtn, recBtn, loopBtn, metroBtn);

  const center = document.createElement('div');
  center.className = 'mf-daw-tgroup';
  const lcd = document.createElement('div');
  lcd.className = 'mf-daw-lcd';
  lcd.title = 'Bar . Beat . Tick';

  const bpmBox = document.createElement('div');
  bpmBox.className = 'mf-daw-bpm';
  bpmBox.title = 'Drag vertically to change BPM · Shift for fine · Double-click to reset';

  const tapBtn = mkBtn('TAP', 'Tap Tempo');
  const sigSlot = document.createElement('div');
  sigSlot.className = 'mf-daw-sig';
  sigSlot.style.minWidth = '66px';
  sigSlot.title = 'Time Signature';
  const sigDrop = mountDropdown(sigSlot, {
    options: ['4/4', '3/4', '5/4', '6/8', '7/8'],
    value: state.timeSig,
    onChange: (nextSig) => {
      state.timeSig = String(nextSig || '4/4');
      render();
      spec.onTimeSigChange?.(state.timeSig);
    },
  });
  center.append(lcd, bpmBox, tapBtn, sigSlot);

  const right = document.createElement('div');
  right.className = 'mf-daw-tgroup mf-daw-telemetry';
  const lufsPill = document.createElement('span');
  lufsPill.className = 'mf-daw-pill';
  const peakPill = document.createElement('span');
  peakPill.className = 'mf-daw-pill';
  const statusPill = document.createElement('span');
  statusPill.className = 'mf-daw-pill mf-daw-status-pill';
  right.append(lufsPill, peakPill, statusPill);

  bar.append(left, center, right);

  function beatsPerBar() {
    const num = parseInt(String(state.timeSig).split('/')[0], 10);
    return Number.isFinite(num) && num > 0 ? num : 4;
  }

  function render() {
    playBtn.replaceChildren(createIcon(state.playing ? 'pause' : 'play', { size: 12 }));
    playBtn.classList.toggle('is-active', state.playing);
    recBtn.classList.toggle('is-active', state.recording);
    loopBtn.classList.toggle('is-active', state.loop);
    metroBtn.classList.toggle('is-active', state.metronome);
    lcd.textContent = formatBarBeatTick(state.beat, beatsPerBar());
    bpmBox.textContent = `${state.bpm.toFixed(1)} BPM`;
    lufsPill.textContent =
      state.lufs != null && Number.isFinite(state.lufs) && state.lufs > -65
        ? `${state.lufs.toFixed(1)} LUFS`
        : '— LUFS';
    peakPill.textContent =
      state.peakDb != null && Number.isFinite(state.peakDb) && state.peakDb > -70
        ? `TP ${state.peakDb.toFixed(1)} dB`
        : 'TP — dB';
    peakPill.classList.toggle('is-hot', state.peakDb != null && state.peakDb > -1.0);
    statusPill.textContent = state.status;
    statusPill.classList.toggle('is-live', state.playing);
  }

  playBtn.addEventListener('click', () => {
    state.playing = !state.playing;
    render();
    spec.onPlayToggle?.(state.playing);
  });
  stopBtn.addEventListener('click', () => {
    state.playing = false;
    state.beat = 0;
    render();
    spec.onStop?.();
  });
  recBtn.addEventListener('click', () => {
    state.recording = !state.recording;
    render();
    spec.onRecordToggle?.(state.recording);
  });
  loopBtn.addEventListener('click', () => {
    state.loop = !state.loop;
    render();
    spec.onLoopToggle?.(state.loop);
  });
  metroBtn.addEventListener('click', () => {
    state.metronome = !state.metronome;
    render();
    spec.onMetronomeToggle?.(state.metronome);
  });

  // Draggable BPM
  enableTouchSurface(bpmBox);
  let dragStartY = 0;
  let dragStartBpm = state.bpm;
  let bpmPointerId = null;
  bpmBox.addEventListener('pointerdown', (e) => {
    if (bpmPointerId !== null && bpmPointerId !== e.pointerId) return;
    if (e.pointerType === 'mouse' && e.button !== 0) return;
    e.preventDefault();
    bpmPointerId = e.pointerId;
    dragStartY = e.clientY;
    dragStartBpm = state.bpm;
    try {
      bpmBox.setPointerCapture?.(e.pointerId);
    } catch {}
  });
  bpmBox.addEventListener('pointermove', (e) => {
    if (bpmPointerId === null || e.pointerId !== bpmPointerId) return;
    e.preventDefault();
    const scale = e.shiftKey ? 0.1 : 0.45;
    state.bpm = clamp(
      Math.round((dragStartBpm + (dragStartY - e.clientY) * scale) * 10) / 10,
      40,
      240,
    );
    render();
    spec.onBpmChange?.(state.bpm);
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    bpmBox.addEventListener(ev, (e) => {
      if (bpmPointerId === e.pointerId) bpmPointerId = null;
    });
  }
  bpmBox.addEventListener('dblclick', () => {
    state.bpm = clamp(spec.bpm ?? 120, 40, 240);
    render();
    spec.onBpmChange?.(state.bpm);
  });

  tapBtn.addEventListener('click', () => {
    const now = performance.now();
    if (tapTimes.length && now - tapTimes[tapTimes.length - 1] > 2000) tapTimes = [];
    tapTimes.push(now);
    if (tapTimes.length > 5) tapTimes.shift();
    if (tapTimes.length >= 2) {
      let sum = 0;
      for (let i = 1; i < tapTimes.length; i++) sum += tapTimes[i] - tapTimes[i - 1];
      const avg = sum / (tapTimes.length - 1);
      state.bpm = clamp(Math.round((60000 / avg) * 10) / 10, 40, 240);
      render();
      spec.onBpmChange?.(state.bpm);
    }
  });

  render();

  return finishMount(
    {
      setPlaying(v) {
        state.playing = Boolean(v);
        render();
      },
      setBeat(b) {
        state.beat = Math.max(0, Number(b) || 0);
        lcd.textContent = formatBarBeatTick(state.beat, beatsPerBar());
      },
      setBpm(v) {
        state.bpm = clamp(Number(v) || 120, 40, 240);
        render();
      },
      setTelemetry({ lufs, peakDb, status } = {}) {
        if (lufs !== undefined) state.lufs = lufs;
        if (peakDb !== undefined) state.peakDb = peakDb;
        if (status !== undefined) state.status = status;
        render();
      },
      setTimeSig(sig) {
        state.timeSig = String(sig || '4/4');
        sigDrop.setValue(state.timeSig, false);
        render();
      },
      getState: () => ({ ...state }),
      destroy() {
        sigDrop.destroy?.();
        element.replaceChildren();
      },
    },
    spec,
  );
}

// ── 2. DAW Arrangement Timeline ──────────────────────────────────────────────

export function mountTimeline(element, spec = {}) {
  const heightHint = spec.height ?? 270;
  if (!element.style.height) element.style.height = `${heightHint}px`;
  enableTouchSurface(element);
  const canvas = document.createElement('canvas');
  canvas.style.display = 'block';
  canvas.style.width = '100%';
  canvas.style.height = '100%';
  enableTouchSurface(canvas);
  element.replaceChildren(canvas);

  const HEADER_W = 158;
  const RULER_H = 26;

  let tracks = (spec.tracks ?? []).map((t) => ({
    ...t,
    clips: (t.clips ?? []).map((c) => ({ ...c })),
  }));
  let markers = (spec.markers ?? []).map((m) => ({ ...m }));
  let totalBeats = spec.totalBeats ?? 16;
  let beatsPerBar = spec.beatsPerBar ?? 4;
  let loopStart = spec.loopStart ?? 0;
  let loopEnd = spec.loopEnd ?? 16;
  let loopEnabled = spec.loopEnabled !== false;
  let playhead = spec.playhead ?? 0;
  let selectedTrackId = spec.selectedTrackId ?? tracks[0]?.id ?? null;
  let selectedClipId = spec.selectedClipId ?? tracks[0]?.clips?.[0]?.id ?? null;
  let drag = null;

  function measure() {
    const rect = canvas.getBoundingClientRect?.() ?? { width: 0, height: 0 };
    return {
      width: Math.max(360, Math.round(rect.width || element.clientWidth || 720)),
      height: Math.max(150, Math.round(rect.height || element.clientHeight || heightHint)),
    };
  }

  function layout() {
    const { width, height } = measure();
    const laneCount = Math.max(1, tracks.length);
    const laneH = Math.max(44, (height - RULER_H) / laneCount);
    const gridW = Math.max(120, width - HEADER_W);
    const pxPerBeat = gridW / Math.max(4, totalBeats);
    return { width, height, laneH, gridW, pxPerBeat };
  }

  function beatToX(beat, lay) {
    return HEADER_W + beat * lay.pxPerBeat;
  }

  function xToBeat(x, lay, snap = 0.25) {
    const raw = clamp((x - HEADER_W) / lay.pxPerBeat, 0, totalBeats);
    return snap > 0 ? Math.round(raw / snap) * snap : raw;
  }

  function paint() {
    const theme = resolveTheme(element);
    const lay = layout();
    const dpr = Math.max(1, window.devicePixelRatio || 1);
    canvas.width = Math.round(lay.width * dpr);
    canvas.height = Math.round(lay.height * dpr);
    const ctx = canvas.getContext('2d');
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const isLight = theme.mode === 'light';
    const bg = theme.surfaces.well;
    const panelBg = theme.surfaces.panel;
    const panelAlt = theme.surfaces.panelAlt;
    const border = theme.surfaces.border;
    const gridCol = theme.surfaces.grid;
    const text = theme.ink.wellText ?? theme.ink.text;
    const muted = theme.ink.wellMuted ?? theme.ink.muted;
    const accent = theme.accent || resolveColor(theme, 'cyan', '#38bdf8');
    const playheadCol = text;

    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, lay.width, lay.height);

    // Alternating bar background shading
    const numBars = Math.ceil(totalBeats / beatsPerBar);
    for (let bar = 0; bar < numBars; bar++) {
      const x0 = beatToX(bar * beatsPerBar, lay);
      const x1 = beatToX((bar + 1) * beatsPerBar, lay);
      if (bar % 2 === 1) {
        ctx.fillStyle = withAlpha(isLight ? '#000000' : '#ffffff', isLight ? 0.035 : 0.02);
        ctx.fillRect(x0, RULER_H, x1 - x0, lay.height - RULER_H);
      }
    }

    // Ruler background
    ctx.fillStyle = panelAlt;
    ctx.fillRect(0, 0, lay.width, RULER_H);
    ctx.fillStyle = muted;
    ctx.font = '600 10px ui-monospace, monospace';
    ctx.fillText('ARRANGEMENT', 10, 17);

    // Loop brace highlight
    if (loopEnabled && loopEnd > loopStart) {
      const lx0 = beatToX(loopStart, lay);
      const lx1 = beatToX(loopEnd, lay);
      ctx.fillStyle = withAlpha(accent, isLight ? 0.28 : 0.22);
      ctx.fillRect(lx0, 2, lx1 - lx0, 9);
      ctx.fillStyle = accent;
      ctx.fillRect(lx0, 2, 4, 9);
      ctx.fillRect(lx1 - 4, 2, 4, 9);
    }

    // Beat & bar grid lines
    for (let b = 0; b <= totalBeats; b++) {
      const x = Math.round(beatToX(b, lay)) + 0.5;
      const isBar = b % beatsPerBar === 0;
      ctx.strokeStyle = isBar ? border : gridCol;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(x, isBar ? 12 : RULER_H);
      ctx.lineTo(x, lay.height);
      ctx.stroke();
      if (isBar && b < totalBeats) {
        ctx.fillStyle = muted;
        ctx.font = '600 10px ui-monospace, monospace';
        ctx.fillText(`${Math.floor(b / beatsPerBar) + 1}`, x + 4, 22);
      }
    }

    // Arrangement Section Markers (clickable flags along ruler)
    for (const mk of markers) {
      const mx = Math.round(beatToX(clamp(mk.beat, 0, totalBeats), lay));
      const mCol = resolveColor(theme, mk.palette, accent);
      const label = String(mk.name || 'SEC').toUpperCase();
      ctx.font = '700 8.5px ui-monospace, monospace';
      const mw = Math.max(30, ctx.measureText(label).width + 10);
      ctx.fillStyle = mCol;
      ctx.fillRect(mx, 11, mw, 13);
      ctx.fillStyle = isLight ? '#ffffff' : '#090d14';
      ctx.fillText(label, mx + 5, 20.5);
    }

    // Track lanes + headers + clips
    tracks.forEach((tr, ti) => {
      const y = RULER_H + ti * lay.laneH;
      const col = resolveColor(theme, tr.palette, accent);
      const isSel = tr.id === selectedTrackId;

      // Track header cell
      ctx.fillStyle = isSel ? mixHex(panelBg, col, 0.14) : panelBg;
      ctx.fillRect(0, y, HEADER_W, lay.laneH);
      ctx.fillStyle = col;
      ctx.fillRect(0, y, 4, lay.laneH);

      ctx.save();
      ctx.beginPath();
      ctx.rect(8, y, HEADER_W - 14, 21);
      ctx.clip();
      ctx.fillStyle = text;
      ctx.font = '600 11px Inter, system-ui, sans-serif';
      ctx.fillText(tr.name || `Track ${ti + 1}`, 12, y + 17);
      ctx.restore();

      ctx.save();
      ctx.beginPath();
      ctx.rect(8, y + 20, HEADER_W - 72, lay.laneH - 20);
      ctx.clip();
      ctx.fillStyle = muted;
      ctx.font = '500 9px ui-monospace, monospace';
      ctx.fillText(tr.subtitle || (tr.kind === 'audio' ? 'AUDIO' : 'MIDI'), 12, y + 30);
      ctx.restore();

      // M / S / R mini badges on header right
      const badges = [
        { k: 'M', on: Boolean(tr.muted), c: theme.status.err, x: HEADER_W - 64 },
        { k: 'S', on: Boolean(tr.solo), c: theme.status.warn, x: HEADER_W - 44 },
        { k: 'R', on: Boolean(tr.armed), c: theme.status.err, x: HEADER_W - 24 },
      ];
      for (const b of badges) {
        const by = y + lay.laneH - 22;
        ctx.fillStyle = b.on ? b.c : theme.surfaces.control;
        ctx.fillRect(b.x, by, 16, 15);
        ctx.strokeStyle = border;
        ctx.strokeRect(b.x + 0.5, by + 0.5, 15, 14);
        ctx.fillStyle = b.on ? theme.ink.accentInk : muted;
        ctx.font = '700 9px ui-monospace, monospace';
        ctx.textAlign = 'center';
        ctx.fillText(b.k, b.x + 8, by + 11);
      }
      ctx.textAlign = 'left';

      // Lane bottom divider
      ctx.strokeStyle = border;
      ctx.beginPath();
      ctx.moveTo(0, Math.round(y + lay.laneH) + 0.5);
      ctx.lineTo(lay.width, Math.round(y + lay.laneH) + 0.5);
      ctx.stroke();

      // Clips in this lane
      for (const clip of tr.clips ?? []) {
        const cx = beatToX(clip.startBeat, lay) + 1;
        const cw = Math.max(18, clip.lengthBeats * lay.pxPerBeat - 2);
        const cy = y + 4;
        const ch = lay.laneH - 8;
        const clipCol = resolveColor(theme, clip.palette || tr.palette, col);
        const clipSel = clip.id === selectedClipId;

        ctx.fillStyle = withAlpha(clipCol, tr.muted ? 0.14 : isLight ? 0.2 : 0.24);
        ctx.fillRect(cx, cy, cw, ch);
        ctx.fillStyle = withAlpha(clipCol, tr.muted ? 0.35 : isLight ? 0.85 : 0.78);
        ctx.fillRect(cx, cy, cw, 14);

        ctx.strokeStyle = clipSel ? playheadCol : withAlpha(clipCol, 0.9);
        ctx.lineWidth = clipSel ? 1.75 : 1;
        ctx.strokeRect(cx + 0.5, cy + 0.5, cw - 1, ch - 1);

        ctx.save();
        ctx.beginPath();
        ctx.rect(cx + 3, cy, cw - 6, ch);
        ctx.clip();
        ctx.fillStyle = isLight ? '#ffffff' : '#090d14';
        ctx.font = '700 9.5px ui-monospace, monospace';
        ctx.fillText(clip.name || 'Clip', cx + 5, cy + 10.5);

        // Mini MIDI note bars or audio waveform inside clip body
        const bodyY = cy + 16;
        const bodyH = Math.max(8, ch - 18);
        if (Array.isArray(clip.notes) && clip.notes.length) {
          let lo = 127;
          let hi = 0;
          for (const n of clip.notes) {
            if (n.note < lo) lo = n.note;
            if (n.note > hi) hi = n.note;
          }
          const span = Math.max(12, hi - lo + 2);
          ctx.fillStyle = isLight
            ? withAlpha(clipCol, tr.muted ? 0.4 : 0.95)
            : withAlpha('#ffffff', tr.muted ? 0.35 : 0.85);
          for (const n of clip.notes) {
            const nx = cx + (n.beat / Math.max(0.25, clip.lengthBeats)) * cw;
            const nw = Math.max(
              2.5,
              ((n.duration || 0.25) / Math.max(0.25, clip.lengthBeats)) * cw - 1,
            );
            const ny = bodyY + (1 - (n.note - lo + 1) / span) * (bodyH - 3);
            ctx.fillRect(nx, ny, nw, 2.5);
          }
        } else if (Array.isArray(clip.peaks) && clip.peaks.length) {
          ctx.fillStyle = withAlpha(clipCol, isLight ? 0.85 : 0.85);
          const midY = bodyY + bodyH / 2;
          const step = cw / clip.peaks.length;
          for (let i = 0; i < clip.peaks.length; i++) {
            const amp = clamp(clip.peaks[i], 0, 1) * (bodyH * 0.45);
            ctx.fillRect(cx + i * step, midY - amp, Math.max(1, step - 0.5), amp * 2);
          }
        }
        ctx.restore();
      }
    });

    // Header vertical divider
    ctx.strokeStyle = border;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(HEADER_W + 0.5, 0);
    ctx.lineTo(HEADER_W + 0.5, lay.height);
    ctx.stroke();

    // Ruler bottom divider
    ctx.beginPath();
    ctx.moveTo(0, RULER_H + 0.5);
    ctx.lineTo(lay.width, RULER_H + 0.5);
    ctx.stroke();

    // Live Playhead
    const px = Math.round(beatToX(clamp(playhead, 0, totalBeats), lay)) + 0.5;
    ctx.strokeStyle = playheadCol;
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.moveTo(px, 0);
    ctx.lineTo(px, lay.height);
    ctx.stroke();
    ctx.fillStyle = playheadCol;
    ctx.beginPath();
    ctx.moveTo(px - 5, 0);
    ctx.lineTo(px + 5, 0);
    ctx.lineTo(px, 8);
    ctx.closePath();
    ctx.fill();
  }

  function hitTest(x, y) {
    const lay = layout();
    if (y <= RULER_H && x >= HEADER_W) {
      if (y >= 11) {
        for (let mi = markers.length - 1; mi >= 0; mi--) {
          const mk = markers[mi];
          const mx = beatToX(clamp(mk.beat, 0, totalBeats), lay);
          const mw = Math.max(32, String(mk.name || 'SEC').length * 6 + 12);
          if (x >= mx && x <= mx + mw) return { type: 'marker', marker: mk, index: mi };
        }
      }
      if (loopEnabled && y <= 12) {
        const lx0 = beatToX(loopStart, lay);
        const lx1 = beatToX(loopEnd, lay);
        if (Math.abs(x - lx0) <= 8) return { type: 'loop-start' };
        if (Math.abs(x - lx1) <= 8) return { type: 'loop-end' };
      }
      return { type: 'ruler' };
    }
    const ti = Math.floor((y - RULER_H) / lay.laneH);
    const tr = tracks[ti];
    if (!tr) return null;
    const laneTop = RULER_H + ti * lay.laneH;
    if (x < HEADER_W) {
      const by = laneTop + lay.laneH - 22;
      if (y >= by && y <= by + 15) {
        if (x >= HEADER_W - 64 && x <= HEADER_W - 48) return { type: 'mute', tr, ti };
        if (x >= HEADER_W - 44 && x <= HEADER_W - 28) return { type: 'solo', tr, ti };
        if (x >= HEADER_W - 24 && x <= HEADER_W - 8) return { type: 'arm', tr, ti };
      }
      return { type: 'header', tr, ti };
    }
    for (let ci = (tr.clips ?? []).length - 1; ci >= 0; ci--) {
      const clip = tr.clips[ci];
      const cx = beatToX(clip.startBeat, lay);
      const cw = clip.lengthBeats * lay.pxPerBeat;
      if (x >= cx && x <= cx + cw) {
        if (x >= cx + cw - 8) return { type: 'resize', tr, clip };
        return { type: 'clip', tr, clip, grabBeat: xToBeat(x, lay, 0) - clip.startBeat };
      }
    }
    return { type: 'empty', tr, ti };
  }

  let tlPointerId = null;
  canvas.addEventListener('pointerdown', (e) => {
    if (tlPointerId !== null && tlPointerId !== e.pointerId) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    const r = canvas.getBoundingClientRect();
    const x = e.clientX - r.left;
    const y = e.clientY - r.top;
    const lay = layout();
    const hit = hitTest(x, y);
    if (!hit) return;
    e.preventDefault();

    if (hit.type === 'marker') {
      playhead = clamp(hit.marker.beat, 0, totalBeats);
      if (e.shiftKey) {
        const nextMk = markers[hit.index + 1];
        loopStart = playhead;
        loopEnd = nextMk ? clamp(nextMk.beat, loopStart + 1, totalBeats) : totalBeats;
        loopEnabled = true;
        spec.onLoopChange?.(loopStart, loopEnd);
      }
      paint();
      spec.onSeek?.(playhead);
      spec.onMarkerClick?.({ ...hit.marker }, e.shiftKey);
      return;
    }
    if (hit.type === 'mute') {
      hit.tr.muted = !hit.tr.muted;
      paint();
      spec.onTrackToggle?.(hit.tr.id, 'mute', hit.tr.muted);
      return;
    }
    if (hit.type === 'solo') {
      hit.tr.solo = !hit.tr.solo;
      paint();
      spec.onTrackToggle?.(hit.tr.id, 'solo', hit.tr.solo);
      return;
    }
    if (hit.type === 'arm') {
      hit.tr.armed = !hit.tr.armed;
      paint();
      spec.onTrackToggle?.(hit.tr.id, 'arm', hit.tr.armed);
      return;
    }
    if (hit.type === 'header' || hit.type === 'empty') {
      selectedTrackId = hit.tr.id;
      paint();
      spec.onSelectTrack?.(hit.tr.id);
      return;
    }
    if (hit.type === 'ruler') {
      playhead = xToBeat(x, lay, 0.25);
      drag = { type: 'ruler' };
      tlPointerId = e.pointerId;
      try {
        canvas.setPointerCapture?.(e.pointerId);
      } catch {}
      paint();
      spec.onSeek?.(playhead);
      return;
    }
    if (hit.type === 'loop-start' || hit.type === 'loop-end') {
      drag = { type: hit.type };
      tlPointerId = e.pointerId;
      try {
        canvas.setPointerCapture?.(e.pointerId);
      } catch {}
      return;
    }
    if (hit.type === 'clip' || hit.type === 'resize') {
      selectedTrackId = hit.tr.id;
      selectedClipId = hit.clip.id;
      drag = hit;
      tlPointerId = e.pointerId;
      try {
        canvas.setPointerCapture?.(e.pointerId);
      } catch {}
      paint();
      spec.onSelectClip?.(hit.tr.id, { ...hit.clip });
    }
  });

  canvas.addEventListener('pointermove', (e) => {
    if (!drag || (tlPointerId !== null && e.pointerId !== tlPointerId)) return;
    e.preventDefault();
    const r = canvas.getBoundingClientRect();
    const x = e.clientX - r.left;
    const lay = layout();
    if (drag.type === 'ruler') {
      playhead = xToBeat(x, lay, 0.25);
      paint();
      spec.onSeek?.(playhead);
    } else if (drag.type === 'loop-start') {
      loopStart = clamp(xToBeat(x, lay, 1), 0, loopEnd - 1);
      paint();
      spec.onLoopChange?.(loopStart, loopEnd);
    } else if (drag.type === 'loop-end') {
      loopEnd = clamp(xToBeat(x, lay, 1), loopStart + 1, totalBeats);
      paint();
      spec.onLoopChange?.(loopStart, loopEnd);
    } else if (drag.type === 'clip') {
      const nextStart = clamp(
        Math.round((xToBeat(x, lay, 0) - drag.grabBeat) * 4) / 4,
        0,
        Math.max(0, totalBeats - drag.clip.lengthBeats),
      );
      if (nextStart !== drag.clip.startBeat) {
        drag.clip.startBeat = nextStart;
        paint();
        spec.onClipMove?.(drag.tr.id, drag.clip.id, nextStart);
      }
    } else if (drag.type === 'resize') {
      const endBeat = clamp(xToBeat(x, lay, 0.25), drag.clip.startBeat + 0.5, totalBeats);
      const nextLen = endBeat - drag.clip.startBeat;
      if (nextLen !== drag.clip.lengthBeats) {
        drag.clip.lengthBeats = nextLen;
        paint();
        spec.onClipResize?.(drag.tr.id, drag.clip.id, nextLen);
      }
    }
  });

  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    canvas.addEventListener(ev, (e) => {
      if (tlPointerId !== null && e.pointerId !== tlPointerId) return;
      drag = null;
      tlPointerId = null;
    });
  }

  canvas.addEventListener('dblclick', (e) => {
    const r = canvas.getBoundingClientRect();
    const hit = hitTest(e.clientX - r.left, e.clientY - r.top);
    if (hit?.type === 'clip') spec.onOpenClip?.(hit.tr.id, { ...hit.clip });
  });

  const unobs = observeResize(element, paint);
  const untheme = onThemeChange(paint);
  paint();

  return finishMount(
    {
      setPlayhead(b) {
        playhead = clamp(Number(b) || 0, 0, totalBeats);
        paint();
      },
      setTracks(next) {
        tracks = next.map((t) => ({ ...t, clips: (t.clips ?? []).map((c) => ({ ...c })) }));
        paint();
      },
      updateClipNotes(trackId, clipId, notes) {
        const tr = tracks.find((t) => t.id === trackId);
        const clip = tr?.clips?.find((c) => c.id === clipId);
        if (clip) {
          clip.notes = notes.map((n) => ({ ...n }));
          paint();
        }
      },
      setTrackState(trackId, patch) {
        const tr = tracks.find((t) => t.id === trackId);
        if (tr) {
          Object.assign(tr, patch);
          paint();
        }
      },
      setLoop(start, end, enabled = loopEnabled) {
        loopStart = clamp(start, 0, totalBeats - 1);
        loopEnd = clamp(end, loopStart + 1, totalBeats);
        loopEnabled = Boolean(enabled);
        paint();
      },
      paint,
      destroy() {
        unobs();
        untheme();
        element.replaceChildren();
      },
    },
    spec,
  );
}

// ── 3. Interactive Automation Curve Editor (1:1 `manifold/automation-lane`) ──

const CURVE_NAMES = ['LIN', 'EXP', 'S-CRV', 'STEP'];

function evalAutomationAt(points, beat) {
  if (!points.length) return 0.5;
  if (beat <= points[0].beat) return points[0].value;
  for (let i = 0; i < points.length - 1; i++) {
    const a = points[i];
    const b = points[i + 1];
    if (beat <= b.beat) {
      const span = Math.max(1e-5, b.beat - a.beat);
      const t = clamp((beat - a.beat) / span, 0, 1);
      const shaped =
        a.curve === 1 ? t * t : a.curve === 2 ? t * t * (3 - 2 * t) : a.curve === 3 ? 0 : t;
      return a.value + (b.value - a.value) * shaped;
    }
  }
  return points[points.length - 1].value;
}

export function mountAutomationCurve(element, spec = {}) {
  const heightHint = spec.height ?? 148;
  if (!element.style.height) element.style.height = `${heightHint}px`;
  enableTouchSurface(element);
  const canvas = document.createElement('canvas');
  canvas.style.display = 'block';
  canvas.style.width = '100%';
  canvas.style.height = '100%';
  enableTouchSurface(canvas);
  element.replaceChildren(canvas);

  const lengthBeats = spec.lengthBeats ?? 4;
  const minOut = spec.minOut ?? 0;
  const maxOut = spec.maxOut ?? 1;
  const unit = spec.unit ?? '';
  const title = spec.title ?? 'AUTOMATION LANE';
  let points = (
    spec.points ?? [
      { beat: 0, value: 0.15, curve: 2 },
      { beat: 1.5, value: 0.92, curve: 1 },
      { beat: 2.5, value: 0.3, curve: 2 },
      { beat: 3.5, value: 0.98, curve: 1 },
      { beat: 4, value: 0.15, curve: 0 },
    ]
  )
    .map((p) => ({
      beat: clamp(p.beat, 0, lengthBeats),
      value: clamp(p.value, 0, 1),
      curve: p.curve ?? 0,
    }))
    .sort((a, b) => a.beat - b.beat);
  let playhead = 0;
  let dragIdx = -1;
  let selectedIdx = 0;

  canvas.tabIndex = 0;
  canvas.setAttribute('role', 'application');
  canvas.setAttribute('aria-roledescription', 'automation curve');
  canvas.setAttribute('aria-label', `${title} automation curve`);

  function syncAutoAria(announce = false) {
    selectedIdx = clamp(selectedIdx, 0, Math.max(0, points.length - 1));
    const pt = points[selectedIdx];
    const scaled = pt ? minOut + pt.value * (maxOut - minOut) : minOut;
    const valStr = `${scaled.toFixed(maxOut > 100 ? 0 : 2)}${unit ? ' ' + unit : ''}`;
    const text = pt
      ? `Point ${selectedIdx + 1} of ${points.length}, beat ${pt.beat.toFixed(2)}, ${valStr}, ${CURVE_NAMES[pt.curve] || 'LIN'}`
      : `${points.length} points`;
    canvas.setAttribute('aria-valuetext', text);
    if (announce) getSharedAnnouncer(element).announce(`${title}: ${text}`);
  }
  syncAutoAria(false);

  const PAD = { l: 10, r: 10, t: 22, b: 18 };

  function measure() {
    const rect = canvas.getBoundingClientRect?.() ?? { width: 0, height: 0 };
    return {
      width: Math.max(220, Math.round(rect.width || element.clientWidth || 480)),
      height: Math.max(100, Math.round(rect.height || element.clientHeight || heightHint)),
    };
  }

  function toXY(pt, w, h) {
    const pw = w - PAD.l - PAD.r;
    const ph = h - PAD.t - PAD.b;
    return {
      x: PAD.l + (pt.beat / lengthBeats) * pw,
      y: PAD.t + (1 - pt.value) * ph,
    };
  }

  function fromXY(x, y, w, h) {
    const pw = w - PAD.l - PAD.r;
    const ph = h - PAD.t - PAD.b;
    return {
      beat: clamp((x - PAD.l) / pw, 0, 1) * lengthBeats,
      value: clamp(1 - (y - PAD.t) / ph, 0, 1),
    };
  }

  function emitChange() {
    points.sort((a, b) => a.beat - b.beat);
    spec.onChange?.(
      points.map((p) => ({ ...p })),
      toCommandArgs(),
    );
  }

  function toCommandArgs() {
    const out = [];
    for (const p of points) out.push(p.beat, p.value, p.curve | 0);
    return out;
  }

  function paint() {
    const theme = resolveTheme(element);
    const { width: w, height: h } = measure();
    const dpr = Math.max(1, window.devicePixelRatio || 1);
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
    const ctx = canvas.getContext('2d');
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const isLight = theme.mode === 'light';
    const bg = theme.surfaces.well;
    const border = theme.surfaces.border;
    const gridCol = theme.surfaces.grid;
    const muted = theme.ink.wellMuted ?? theme.ink.muted;
    const col = resolveColor(theme, spec.palette, theme.accent || '#38bdf8');
    const playheadCol = theme.ink.wellText ?? theme.ink.text;

    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, w, h);
    ctx.strokeStyle = border;
    ctx.strokeRect(0.5, 0.5, w - 1, h - 1);

    const pw = w - PAD.l - PAD.r;
    const ph = h - PAD.t - PAD.b;

    // Grid
    ctx.strokeStyle = gridCol;
    ctx.lineWidth = 1;
    for (let b = 0; b <= lengthBeats; b++) {
      const gx = Math.round(PAD.l + (b / lengthBeats) * pw) + 0.5;
      ctx.beginPath();
      ctx.moveTo(gx, PAD.t);
      ctx.lineTo(gx, PAD.t + ph);
      ctx.stroke();
      ctx.fillStyle = muted;
      ctx.font = '500 9px ui-monospace, monospace';
      ctx.fillText(`B${b + 1}`, gx + 3, h - 5);
    }

    // Header + live value readout
    const liveNorm = evalAutomationAt(points, playhead);
    const liveScaled = minOut + liveNorm * (maxOut - minOut);
    ctx.fillStyle = col;
    ctx.font = '700 9.5px ui-monospace, monospace';
    ctx.fillText(title, PAD.l, 14);
    ctx.fillStyle = muted;
    ctx.textAlign = 'right';
    ctx.fillText(
      `${liveScaled.toFixed(maxOut > 100 ? 0 : 2)}${unit ? ' ' + unit : ''} · click=add · dblclick=del · ◇=curve`,
      w - PAD.r,
      14,
    );
    ctx.textAlign = 'left';

    // Shaded curve
    const steps = 160;
    ctx.beginPath();
    for (let i = 0; i <= steps; i++) {
      const bt = (i / steps) * lengthBeats;
      const v = evalAutomationAt(points, bt);
      const px = PAD.l + (bt / lengthBeats) * pw;
      const py = PAD.t + (1 - v) * ph;
      if (i === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    }
    ctx.strokeStyle = col;
    ctx.lineWidth = 2;
    ctx.stroke();

    ctx.lineTo(PAD.l + pw, PAD.t + ph);
    ctx.lineTo(PAD.l, PAD.t + ph);
    ctx.closePath();
    const grad = ctx.createLinearGradient(0, PAD.t, 0, PAD.t + ph);
    grad.addColorStop(0, withAlpha(col, isLight ? 0.24 : 0.28));
    grad.addColorStop(1, withAlpha(col, 0.02));
    ctx.fillStyle = grad;
    ctx.fill();

    // Segment midpoint curve-shape diamonds
    for (let i = 0; i < points.length - 1; i++) {
      const midBeat = 0.5 * (points[i].beat + points[i + 1].beat);
      const midVal = evalAutomationAt(points, midBeat);
      const mp = toXY({ beat: midBeat, value: midVal }, w, h);
      ctx.save();
      ctx.translate(mp.x, mp.y);
      ctx.rotate(Math.PI / 4);
      ctx.fillStyle = theme.surfaces.panel;
      ctx.strokeStyle = withAlpha(col, 0.9);
      ctx.lineWidth = 1.25;
      ctx.fillRect(-3.5, -3.5, 7, 7);
      ctx.strokeRect(-3.5, -3.5, 7, 7);
      ctx.restore();
      ctx.fillStyle = muted;
      ctx.font = '600 8px ui-monospace, monospace';
      ctx.fillText(CURVE_NAMES[points[i].curve] || 'LIN', mp.x + 6, mp.y - 4);
    }

    // Breakpoint handles
    points.forEach((pt, idx) => {
      const p = toXY(pt, w, h);
      const active = idx === dragIdx || idx === selectedIdx;
      ctx.fillStyle = active ? playheadCol : col;
      ctx.beginPath();
      ctx.arc(p.x, p.y, active ? 5.5 : 4.5, 0, Math.PI * 2);
      ctx.fill();
      ctx.strokeStyle = theme.surfaces.panel;
      ctx.lineWidth = 1.5;
      ctx.stroke();
    });

    // Live playhead cursor & tracking dot
    const phX = PAD.l + (clamp(playhead, 0, lengthBeats) / lengthBeats) * pw;
    const phY = PAD.t + (1 - liveNorm) * ph;
    ctx.strokeStyle = withAlpha(playheadCol, 0.65);
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(phX, PAD.t);
    ctx.lineTo(phX, PAD.t + ph);
    ctx.stroke();
    ctx.fillStyle = playheadCol;
    ctx.beginPath();
    ctx.arc(phX, phY, 4, 0, Math.PI * 2);
    ctx.fill();
  }

  let autoPointerId = null;
  canvas.addEventListener('pointerdown', (e) => {
    if (autoPointerId !== null && autoPointerId !== e.pointerId) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0 && e.button !== 2)
      return;
    e.preventDefault();
    const r = canvas.getBoundingClientRect();
    const x = e.clientX - r.left;
    const y = e.clientY - r.top;
    const { width: w, height: h } = measure();
    const hitR = e.pointerType === 'touch' ? 18 : 9;

    // Check existing point handle
    for (let i = 0; i < points.length; i++) {
      const p = toXY(points[i], w, h);
      if (Math.hypot(x - p.x, y - p.y) <= hitR) {
        if (e.button === 2 && i > 0 && i < points.length - 1) {
          points.splice(i, 1);
          paint();
          emitChange();
          return;
        }
        dragIdx = i;
        autoPointerId = e.pointerId;
        try {
          canvas.setPointerCapture?.(e.pointerId);
        } catch {}
        paint();
        return;
      }
    }

    // Check segment midpoint diamond (cycle curve shape)
    for (let i = 0; i < points.length - 1; i++) {
      const midBeat = 0.5 * (points[i].beat + points[i + 1].beat);
      const mp = toXY({ beat: midBeat, value: evalAutomationAt(points, midBeat) }, w, h);
      if (Math.hypot(x - mp.x, y - mp.y) <= Math.max(10, hitR)) {
        points[i].curve = (points[i].curve + 1) % 4;
        paint();
        emitChange();
        return;
      }
    }

    // Insert new breakpoint
    if (points.length < 64) {
      const np = fromXY(x, y, w, h);
      points.push({ beat: Math.round(np.beat * 8) / 8, value: np.value, curve: 2 });
      points.sort((a, b) => a.beat - b.beat);
      dragIdx = points.findIndex(
        (p) => Math.abs(p.beat - np.beat) < 0.2 && Math.abs(p.value - np.value) < 0.05,
      );
      autoPointerId = e.pointerId;
      try {
        canvas.setPointerCapture?.(e.pointerId);
      } catch {}
      paint();
      emitChange();
    }
  });

  canvas.addEventListener('pointermove', (e) => {
    if (dragIdx < 0 || (autoPointerId !== null && e.pointerId !== autoPointerId)) return;
    e.preventDefault();
    const r = canvas.getBoundingClientRect();
    const { width: w, height: h } = measure();
    const np = fromXY(e.clientX - r.left, e.clientY - r.top, w, h);
    const isFirst = dragIdx === 0;
    const isLast = dragIdx === points.length - 1;
    points[dragIdx].value = np.value;
    if (!isFirst && !isLast) {
      const minB = points[dragIdx - 1].beat + 0.05;
      const maxB = points[dragIdx + 1].beat - 0.05;
      points[dragIdx].beat = clamp(e.shiftKey ? np.beat : Math.round(np.beat * 8) / 8, minB, maxB);
    }
    paint();
    emitChange();
  });

  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    canvas.addEventListener(ev, (e) => {
      if (autoPointerId !== null && e.pointerId !== autoPointerId) return;
      if (dragIdx >= 0) {
        dragIdx = -1;
        autoPointerId = null;
        paint();
      }
    });
  }

  canvas.addEventListener('dblclick', (e) => {
    const r = canvas.getBoundingClientRect();
    const x = e.clientX - r.left;
    const y = e.clientY - r.top;
    const { width: w, height: h } = measure();
    for (let i = 1; i < points.length - 1; i++) {
      const p = toXY(points[i], w, h);
      if (Math.hypot(x - p.x, y - p.y) <= 10) {
        points.splice(i, 1);
        paint();
        emitChange();
        return;
      }
    }
  });
  canvas.addEventListener('contextmenu', (e) => e.preventDefault());

  canvas.addEventListener('keydown', (e) => {
    if (!points.length) return;
    selectedIdx = clamp(selectedIdx, 0, points.length - 1);
    const fine = e.shiftKey;
    if (e.key === '[' || e.key === ']') {
      e.preventDefault();
      selectedIdx = (selectedIdx + (e.key === ']' ? 1 : points.length - 1)) % points.length;
      paint();
      syncAutoAria(true);
      return;
    }
    const pt = points[selectedIdx];
    let changed = false;
    if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      const step = fine ? 0.01 : 0.05;
      pt.value = clamp(pt.value + (e.key === 'ArrowUp' ? step : -step), 0, 1);
      changed = true;
    } else if (
      (e.key === 'ArrowLeft' || e.key === 'ArrowRight') &&
      selectedIdx > 0 &&
      selectedIdx < points.length - 1
    ) {
      const step = fine ? 0.0625 : 0.25;
      const minB = points[selectedIdx - 1].beat + 0.05;
      const maxB = points[selectedIdx + 1].beat - 0.05;
      pt.beat = clamp(pt.beat + (e.key === 'ArrowRight' ? step : -step), minB, maxB);
      changed = true;
    } else if (e.key === 'c' || e.key === 'C') {
      pt.curve = ((pt.curve | 0) + 1) % 4;
      changed = true;
    } else if (e.key === 'Insert' && points.length < 64) {
      const nextIdx = Math.min(points.length - 1, selectedIdx + 1);
      const prevIdx = nextIdx === selectedIdx ? Math.max(0, selectedIdx - 1) : selectedIdx;
      const nb = clamp(
        0.5 * (points[prevIdx].beat + points[nextIdx].beat),
        0.05,
        lengthBeats - 0.05,
      );
      const nv = evalAutomationAt(points, nb);
      points.push({ beat: nb, value: nv, curve: 2 });
      points.sort((a, b) => a.beat - b.beat);
      selectedIdx = points.findIndex((p) => p.beat === nb && p.value === nv);
      changed = true;
    } else if (
      (e.key === 'Delete' || e.key === 'Backspace') &&
      selectedIdx > 0 &&
      selectedIdx < points.length - 1
    ) {
      points.splice(selectedIdx, 1);
      selectedIdx = Math.min(selectedIdx, points.length - 1);
      changed = true;
    }
    if (!changed) return;
    e.preventDefault();
    paint();
    syncAutoAria(true);
    emitChange();
  });

  const unobs = observeResize(element, paint);
  const untheme = onThemeChange(paint);
  paint();

  return finishMount(
    {
      setPlayhead(b) {
        playhead = (((Number(b) || 0) % lengthBeats) + lengthBeats) % lengthBeats;
        paint();
      },
      setPoints(next) {
        points = next
          .map((p) => ({
            beat: clamp(p.beat, 0, lengthBeats),
            value: clamp(p.value, 0, 1),
            curve: p.curve ?? 0,
          }))
          .sort((a, b) => a.beat - b.beat);
        paint();
      },
      getPoints: () => points.map((p) => ({ ...p })),
      toCommandArgs,
      paint,
      destroy() {
        unobs();
        untheme();
        element.replaceChildren();
      },
    },
    spec,
  );
}

// ── 4. Session View Clip Launcher ──────────────────────────────

export function mountClipLauncher(element, spec = {}) {
  let tracks = (spec.tracks ?? []).map((t) => ({ ...t }));
  let scenes = (spec.scenes ?? []).map((s) => ({ ...s }));
  let playingSlots = new Map(
    Object.entries(spec.playingSlots ?? {}).map(([k, v]) => [Number(k), v]),
  );
  let phase = 0;

  const wrap = document.createElement('div');
  wrap.className = 'mf-daw-launcher';
  element.replaceChildren(wrap);

  function render() {
    const theme = resolveTheme(element);
    const cols = tracks.length;
    wrap.style.gridTemplateColumns = `repeat(${cols}, minmax(0, 1fr)) 104px`;
    wrap.replaceChildren();

    // Header row
    tracks.forEach((tr, ti) => {
      const h = document.createElement('div');
      h.className = 'mf-daw-lhead';
      const col = resolveColor(theme, tr.palette, '#38bdf8');
      h.style.borderTop = `3px solid ${col}`;
      const hTitle = document.createElement('strong');
      hTitle.textContent = String(tr.name ?? '');
      const hSub = document.createElement('span');
      hSub.textContent = String(tr.subtitle || 'TRACK');
      h.append(hTitle, hSub);
      h.addEventListener('click', () => spec.onSelectTrack?.(tr.id, ti));
      wrap.append(h);
    });
    const sh = document.createElement('div');
    sh.className = 'mf-daw-lhead mf-daw-shead';
    sh.innerHTML = '<strong>SCENES</strong><span>LAUNCH</span>';
    wrap.append(sh);

    // Scene rows
    scenes.forEach((sc, si) => {
      tracks.forEach((tr, ti) => {
        const clip = sc.clips?.[ti] ?? null;
        const isPlaying = playingSlots.get(ti) === si;
        const cell = document.createElement('button');
        cell.type = 'button';
        cell.className = `mf-daw-clipcell ${clip ? 'has-clip' : 'is-empty'} ${isPlaying ? 'is-playing' : ''}`;
        const col = resolveColor(theme, clip?.palette || tr.palette, '#38bdf8');
        if (clip) {
          cell.style.setProperty('--clip-col', col);
          const glyph = document.createElement('span');
          glyph.className = 'mf-daw-clipglyph';
          glyph.textContent = isPlaying ? '▶' : '▸';
          const cname = document.createElement('span');
          cname.className = 'mf-daw-clipname';
          cname.textContent = String(clip.name ?? '');
          const cbar = document.createElement('span');
          cbar.className = 'mf-daw-clipbar';
          const cfill = document.createElement('i');
          cfill.style.width = `${isPlaying ? Math.round(phase * 100) : 0}%`;
          cbar.append(cfill);
          cell.append(glyph, cname, cbar);
          cell.addEventListener('click', () => {
            playingSlots.set(ti, si);
            render();
            spec.onLaunchClip?.(ti, si, clip);
          });
        } else {
          cell.innerHTML = '<span class="mf-daw-clipstop">■</span>';
          cell.title = `Stop ${tr.name}`;
          cell.addEventListener('click', () => {
            playingSlots.delete(ti);
            render();
            spec.onStopTrack?.(ti);
          });
        }
        wrap.append(cell);
      });

      const sbtn = document.createElement('button');
      sbtn.type = 'button';
      sbtn.className = 'mf-daw-scenebtn';
      const sGlyph = document.createElement('span');
      sGlyph.textContent = '▶';
      const sTitle = document.createElement('strong');
      sTitle.textContent = String(sc.name || `Scene ${si + 1}`);
      sbtn.append(sGlyph, sTitle);
      sbtn.addEventListener('click', () => {
        tracks.forEach((_, ti) => {
          if (sc.clips?.[ti]) playingSlots.set(ti, si);
          else playingSlots.delete(ti);
        });
        render();
        spec.onLaunchScene?.(si, sc);
      });
      wrap.append(sbtn);
    });
  }

  const untheme = onThemeChange(render);
  render();

  return finishMount(
    {
      setPhase(p) {
        phase = (((Number(p) || 0) % 1) + 1) % 1;
        for (const bar of wrap.querySelectorAll('.mf-daw-clipcell.is-playing .mf-daw-clipbar i')) {
          bar.style.width = `${Math.round(phase * 100)}%`;
        }
      },
      setPlayingSlot(trackIndex, sceneIndex) {
        if (sceneIndex == null || sceneIndex < 0) playingSlots.delete(trackIndex);
        else playingSlots.set(trackIndex, sceneIndex);
        render();
      },
      paint: render,
      destroy() {
        untheme();
        element.replaceChildren();
      },
    },
    spec,
  );
}

// ── 5. Full DAW Console Channel Strip ────────────────────────────────────────

export function mountChannelStrip(element, spec = {}) {
  const kind = spec.kind ?? 'track'; // 'track' | 'return' | 'group' | 'master'
  const isReturn = kind === 'return';
  const isMaster = kind === 'master';
  const state = {
    kind,
    name: spec.name ?? (isReturn ? 'RET A' : isMaster ? 'MASTER' : 'CH 1'),
    subtitle: spec.subtitle ?? (isReturn ? 'RETURN' : isMaster ? 'MASTER' : 'AUDIO'),
    ioLabel: spec.ioLabel ?? (isReturn ? 'AUX → MST' : isMaster ? 'OUT 1–2' : 'IN → MST'),
    palette: spec.palette ?? (isReturn ? 'violet' : isMaster ? 'emerald' : 'cyan'),
    faderDb: spec.faderDb ?? 0,
    pan: spec.pan ?? 0,
    hpfHz: spec.hpfHz ?? 30,
    auxASend: spec.auxASend ?? 0.2,
    auxBSend: spec.auxBSend ?? null,
    auxPreFader: Boolean(spec.auxPreFader),
    mute: Boolean(spec.mute),
    solo: Boolean(spec.solo),
    armed: Boolean(spec.armed),
    phaseInvert: Boolean(spec.phaseInvert),
    inserts: (spec.inserts ?? []).map((ins) => ({ name: ins.name, active: ins.active !== false })),
  };

  const card = document.createElement('div');
  card.className = `mf-daw-strip mf-daw-strip-${kind}`;
  element.replaceChildren(card);

  const head = document.createElement('div');
  head.className = 'mf-daw-strip-head';
  const headTitle = document.createElement('strong');
  headTitle.textContent = String(state.name ?? '');
  const headSub = document.createElement('span');
  headSub.textContent = String(state.subtitle ?? '');
  head.append(headTitle, headSub);
  head.addEventListener('click', () => spec.onSelect?.());

  const ioBadge = document.createElement('div');
  ioBadge.className = 'mf-daw-strip-io';
  ioBadge.textContent = state.ioLabel;

  const insBox = document.createElement('div');
  insBox.className = 'mf-daw-inserts';
  function renderInserts() {
    insBox.replaceChildren();
    state.inserts.forEach((ins, idx) => {
      const pill = document.createElement('button');
      pill.type = 'button';
      pill.className = `mf-daw-ins ${ins.active ? 'is-on' : ''}`;
      pill.textContent = ins.name;
      pill.addEventListener('click', () => {
        ins.active = !ins.active;
        renderInserts();
        spec.onInsertToggle?.(idx, ins.active, ins.name);
      });
      insBox.append(pill);
    });
  }
  renderInserts();

  const panEl = document.createElement('div');
  panEl.className = 'manifold-slider';
  const panSlider = mountCompactSlider(panEl, {
    label: 'Pan',
    min: -1,
    max: 1,
    step: 0.01,
    value: state.pan,
    palette: state.palette,
    onChange: (v) => {
      state.pan = v;
      spec.onPanChange?.(v);
    },
  });

  const extraSliders = [];
  const sliderNodes = [panEl];

  if (!isReturn && !isMaster) {
    const hpfEl = document.createElement('div');
    hpfEl.className = 'manifold-slider';
    extraSliders.push(
      mountCompactSlider(hpfEl, {
        label: 'HPF',
        min: 20,
        max: 400,
        step: 1,
        value: state.hpfHz,
        palette: state.palette,
        onChange: (v) => {
          state.hpfHz = v;
          spec.onHpfChange?.(v);
        },
      }),
    );
    sliderNodes.push(hpfEl);

    const auxEl = document.createElement('div');
    auxEl.className = 'manifold-slider';
    extraSliders.push(
      mountCompactSlider(auxEl, {
        label: 'Aux A',
        min: 0,
        max: 1.2,
        step: 0.01,
        value: state.auxASend,
        palette: state.palette,
        onChange: (v) => {
          state.auxASend = v;
          spec.onAuxAChange?.(v);
        },
      }),
    );
    sliderNodes.push(auxEl);

    if (state.auxBSend != null || typeof spec.onAuxBChange === 'function') {
      const auxBEl = document.createElement('div');
      auxBEl.className = 'manifold-slider';
      extraSliders.push(
        mountCompactSlider(auxBEl, {
          label: 'Aux B',
          min: 0,
          max: 1.2,
          step: 0.01,
          value: state.auxBSend ?? 0,
          palette: state.palette,
          onChange: (v) => {
            state.auxBSend = v;
            spec.onAuxBChange?.(v);
          },
        }),
      );
      sliderNodes.push(auxBEl);
    }
  }

  const btnRow = document.createElement('div');
  btnRow.className = 'mf-daw-strip-btns';
  const mkSBtn = (lbl, cls, key, cb) => {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = `mf-daw-sbtn ${cls}`;
    b.textContent = lbl;
    b.classList.toggle('is-on', state[key]);
    b.addEventListener('click', () => {
      state[key] = !state[key];
      b.classList.toggle('is-on', state[key]);
      cb?.(state[key]);
    });
    return b;
  };
  const muteBtn = mkSBtn('M', 'is-mute', 'mute', spec.onMuteChange);
  const soloBtn = mkSBtn('S', 'is-solo', 'solo', spec.onSoloChange);
  const thirdBtn = isReturn
    ? mkSBtn('PRE', 'is-phi', 'auxPreFader', spec.onAuxPreChange)
    : mkSBtn('R', 'is-arm', 'armed', spec.onArmChange);
  const phiBtn = mkSBtn('Ø', 'is-phi', 'phaseInvert', spec.onPhaseChange);
  btnRow.append(muteBtn, soloBtn, thirdBtn, phiBtn);

  const faderWrap = document.createElement('div');
  faderWrap.className = 'mf-daw-strip-fader';
  const fader = mountFader(faderWrap, {
    label: state.name,
    value: state.faderDb,
    minDb: -60,
    maxDb: 12,
    height: spec.faderHeight ?? 148,
    showMeter: true,
    palette: state.palette,
    onChange: (db) => {
      state.faderDb = db;
      spec.onFaderChange?.(db);
    },
  });

  card.append(head, ioBadge, insBox, ...sliderNodes, btnRow, faderWrap);

  function syncTheme() {
    const theme = resolveTheme(element);
    const col = resolveColor(theme, state.palette, theme.accent || '#38bdf8');
    card.style.borderTop = `3px solid ${col}`;
  }
  const untheme = onThemeChange(syncTheme);
  syncTheme();

  return finishMount(
    {
      setLevel(l, r = l) {
        fader.setLevel(l, r);
      },
      setMute(v) {
        state.mute = Boolean(v);
        muteBtn.classList.toggle('is-on', state.mute);
      },
      setSolo(v) {
        state.solo = Boolean(v);
        soloBtn.classList.toggle('is-on', state.solo);
      },
      setFaderDb(db) {
        state.faderDb = db;
        fader.setValue(db, false);
      },
      paint() {
        syncTheme();
        fader.paint();
        panSlider.paint?.();
        for (const s of extraSliders) s.paint?.();
      },
      destroy() {
        untheme();
        fader.destroy?.();
        element.replaceChildren();
      },
    },
    spec,
  );
}

// ── 6. DAW Device & Preset Library Browser ───────────────────────────────────

export function mountBrowser(element, spec = {}) {
  const title = spec.title ?? 'LIBRARY';
  let items = (spec.items ?? []).map((it) => ({ ...it }));
  const categories = spec.categories ?? [
    'All',
    ...new Set(items.map((i) => i.category).filter(Boolean)),
  ];
  let activeCat = categories[0] ?? 'All';
  let query = '';
  let selectedId = spec.selectedId ?? null;

  const box = document.createElement('div');
  box.className = 'mf-daw-browser';
  element.replaceChildren(box);

  const head = document.createElement('div');
  head.className = 'mf-daw-browser-head';
  const titleEl = document.createElement('strong');
  titleEl.textContent = title;
  const countEl = document.createElement('span');
  head.append(titleEl, countEl);

  const search = document.createElement('input');
  search.type = 'search';
  search.className = 'mf-daw-browser-search';
  search.placeholder = spec.placeholder ?? 'Search devices, packs, presets…';

  const catBar = document.createElement('div');
  catBar.className = 'mf-daw-browser-cats';

  const list = document.createElement('div');
  list.className = 'mf-daw-browser-list';
  if (spec.height) list.style.maxHeight = `${Math.max(120, spec.height - 86)}px`;

  box.append(head, search, catBar, list);

  function renderCats() {
    catBar.replaceChildren();
    for (const cat of categories) {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = `mf-daw-browser-cat ${cat === activeCat ? 'is-active' : ''}`;
      b.textContent = cat;
      b.addEventListener('click', () => {
        activeCat = cat;
        renderCats();
        renderList();
      });
      catBar.append(b);
    }
  }

  function renderList() {
    const q = query.trim().toLowerCase();
    const filtered = items.filter((it) => {
      if (activeCat !== 'All' && it.category !== activeCat) return false;
      if (!q) return true;
      return (
        String(it.name || '')
          .toLowerCase()
          .includes(q) ||
        String(it.badge || '')
          .toLowerCase()
          .includes(q) ||
        String(it.subtitle || '')
          .toLowerCase()
          .includes(q)
      );
    });
    countEl.textContent = `${filtered.length}`;
    list.replaceChildren();
    for (const it of filtered) {
      const row = document.createElement('button');
      row.type = 'button';
      row.className = `mf-daw-browser-row ${it.id === selectedId ? 'is-selected' : ''}`;
      const nameEl = document.createElement('span');
      nameEl.className = 'mf-daw-browser-name';
      nameEl.textContent = String(it.name ?? '');
      row.append(nameEl);
      if (it.badge) {
        const badgeEl = document.createElement('span');
        badgeEl.className = 'mf-daw-browser-badge';
        badgeEl.textContent = String(it.badge);
        row.append(badgeEl);
      }
      if (it.subtitle) row.title = it.subtitle;
      row.addEventListener('click', () => {
        selectedId = it.id;
        renderList();
        spec.onSelect?.({ ...it });
      });
      row.addEventListener('dblclick', () => {
        selectedId = it.id;
        spec.onInsert?.({ ...it });
      });
      list.append(row);
    }
  }

  search.addEventListener('input', () => {
    query = search.value;
    renderList();
  });

  renderCats();
  renderList();

  return finishMount(
    {
      setItems(next) {
        items = next.map((it) => ({ ...it }));
        renderList();
      },
      setQuery(q) {
        query = String(q ?? '');
        search.value = query;
        renderList();
      },
      setCategory(cat) {
        activeCat = cat;
        renderCats();
        renderList();
      },
      destroy() {
        element.replaceChildren();
      },
    },
    spec,
  );
}
