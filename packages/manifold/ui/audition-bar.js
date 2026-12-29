// @ts-self-types="./audition-bar.d.ts"
// Dev-only browser Audition Bar for testing pure `createEffect()` and hybrid
// Audio+MIDI Manifold devices outside a DAW without polluting `device.js` or exports.
// Zero external audio assets: synthesizes seamless looping AudioBuffers on demand,
// plus local WAV/MP3 drop and live microphone input.

import { mountCompactSlider } from './compact-slider.js';
import { enableTouchSurface } from './touch-drag.js';

const DEFAULT_SOURCES = ['break', 'chords', 'vocal', 'acid', 'tone', 'noise', 'file', 'mic'];

const SOURCE_LABELS = {
  break: 'BREAK',
  chords: 'CHORDS',
  vocal: 'VOCAL',
  acid: 'ACID',
  tone: 'TONE',
  noise: 'NOISE',
  file: 'WAV',
  mic: 'MIC',
};

const MIDI_CHORDS = [
  { label: 'Cm9', notes: [48, 55, 58, 62, 63] },
  { label: 'EbMaj7', notes: [51, 58, 62, 63, 67] },
  { label: 'Fm9', notes: [53, 60, 63, 67, 68] },
  { label: 'AbMaj7', notes: [56, 60, 63, 67] },
  { label: 'Gm7', notes: [55, 58, 62, 65] },
  { label: 'G7#9', notes: [55, 59, 62, 65, 70] },
];

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
const midiToHz = (m) => 440 * Math.pow(2, (m - 69) / 12);

function mulberry32(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function biquadBandpass(x, st, freq, q, sr) {
  const w0 = (2 * Math.PI * clamp(freq, 40, sr * 0.44)) / sr;
  const alpha = Math.sin(w0) / Math.max(0.5, 2 * q);
  const cosw = Math.cos(w0);
  const invA0 = 1 / (1 + alpha);
  const b0 = alpha * invA0;
  const b2 = -alpha * invA0;
  const a1 = -2 * cosw * invA0;
  const a2 = (1 - alpha) * invA0;
  const y = b0 * x + b2 * st.x2 - a1 * st.y1 - a2 * st.y2;
  st.x2 = st.x1;
  st.x1 = x;
  st.y2 = st.y1;
  st.y1 = y;
  return y;
}

/** Synthesize a seamless looping stereo AudioBuffer for a named test source. */
export function buildAuditionBuffer(ctx, kind, bpm = 128) {
  const sr = ctx.sampleRate || 48000;
  const safeBpm = clamp(Number(bpm) || 128, 60, 220);
  const beatSec = 60 / safeBpm;
  const bars = kind === 'chords' || kind === 'vocal' ? 4 : 2;
  const totalSec = beatSec * 4 * bars;
  const frames = Math.max(1024, Math.round(totalSec * sr));
  const buf = ctx.createBuffer(2, frames, sr);
  const L = buf.getChannelData(0);
  const R = buf.getChannelData(1);
  const rand = mulberry32(0x51a7c0de ^ (kind.charCodeAt(0) * 997));

  if (kind === 'break') {
    const steps = 16 * bars;
    const stepF = frames / steps;
    const kicks = new Set([0, 2, 10, 16, 18, 26, 28]);
    const snares = new Set([4, 12, 20, 28]);
    const ghosts = new Set([7, 9, 15, 23, 25, 31]);
    for (let s = 0; s < steps; s++) {
      const start = Math.floor(s * stepF);
      // Kick
      if (kicks.has(s)) {
        const len = Math.min(frames - start, Math.floor(sr * 0.24));
        let ph = 0;
        for (let i = 0; i < len; i++) {
          const t = i / sr;
          const f = 48 + 130 * Math.exp(-t * 36);
          ph += (2 * Math.PI * f) / sr;
          const env = Math.exp(-t * 14) * (1 - Math.exp(-t * 400));
          const click = Math.exp(-t * 220) * (rand() * 2 - 1) * 0.28;
          const v = (Math.sin(ph) * 0.92 + click) * env * 0.72;
          L[start + i] += v;
          R[start + i] += v;
        }
      }
      // Snare / ghost
      const isMainSnare = snares.has(s);
      const isGhost = ghosts.has(s);
      if (isMainSnare || isGhost) {
        const g = isMainSnare ? 0.62 : 0.22;
        const len = Math.min(frames - start, Math.floor(sr * (isMainSnare ? 0.2 : 0.11)));
        let hp = 0;
        let prev = 0;
        for (let i = 0; i < len; i++) {
          const t = i / sr;
          const n = rand() * 2 - 1;
          hp = 0.72 * (hp + n - prev);
          prev = n;
          const body =
            Math.sin(2 * Math.PI * (195 - 45 * Math.min(1, t * 18)) * t) * Math.exp(-t * 26);
          const snap = hp * Math.exp(-t * (isMainSnare ? 18 : 32));
          const v = (body * 0.45 + snap * 0.75) * g;
          L[start + i] += v * 0.98;
          R[start + i] += v * 1.02;
        }
      }
      // Crisp 8th/16th hi-hats
      const hatAmp = s % 2 === 0 ? 0.24 : 0.12;
      const open = s === 14 || s === 30;
      const hatLen = Math.min(frames - start, Math.floor(sr * (open ? 0.18 : 0.045)));
      let prevN = 0;
      for (let i = 0; i < hatLen; i++) {
        const t = i / sr;
        const n = rand() * 2 - 1;
        const hp = n - prevN * 0.88;
        prevN = n;
        const v = hp * Math.exp(-t * (open ? 16 : 68)) * hatAmp;
        const pan = s % 4 === 0 ? 0.42 : 0.58;
        L[start + i] += v * (1 - pan) * 1.4;
        R[start + i] += v * pan * 1.4;
      }
    }
  } else if (kind === 'chords') {
    const prog = [
      [48, 55, 58, 62, 63], // Cm9
      [44, 51, 55, 58, 60], // AbMaj7(9)
      [41, 48, 51, 55, 56], // Fm9
      [43, 50, 53, 59, 63], // G7#5
    ];
    const barF = Math.floor(frames / prog.length);
    let lpL = 0;
    let lpR = 0;
    for (let b = 0; b < prog.length; b++) {
      const notes = prog[b];
      const base = b * barF;
      const end = b === prog.length - 1 ? frames : base + barF;
      const len = end - base;
      const phasesL = notes.map(() => rand());
      const phasesR = notes.map(() => rand());
      for (let i = 0; i < len; i++) {
        const u = i / len;
        const env =
          Math.min(1, u * 26) * Math.min(1, (1 - u) * 18) * (0.65 + 0.35 * Math.exp(-u * 3.5));
        let sl = 0;
        let srS = 0;
        for (let k = 0; k < notes.length; k++) {
          const hz = midiToHz(notes[k]);
          phasesL[k] = (phasesL[k] + (hz * 0.997) / sr) % 1;
          phasesR[k] = (phasesR[k] + (hz * 1.003) / sr) % 1;
          sl += (phasesL[k] * 2 - 1) * 0.16;
          srS += (phasesR[k] * 2 - 1) * 0.16;
        }
        const cut = 0.08 + 0.24 * Math.exp(-u * 2.8);
        lpL += cut * (sl * env - lpL);
        lpR += cut * (srS * env - lpR);
        L[base + i] = lpL;
        R[base + i] = lpR;
      }
    }
  } else if (kind === 'vocal') {
    // Expressive formant-filtered sung phrase (ideal for pitch-shift/vocoder/formant processing!)
    const phrase = [
      { note: 57, f1: 730, f2: 1090, f3: 2440 }, // A3 "Ah"
      { note: 60, f1: 270, f2: 2290, f3: 3010 }, // C4 "Ee"
      { note: 62, f1: 570, f2: 840, f3: 2410 }, // D4 "Oh"
      { note: 64, f1: 300, f2: 870, f3: 2240 }, // E4 "Oo"
      { note: 62, f1: 530, f2: 1840, f3: 2480 }, // D4 "Eh"
      { note: 60, f1: 730, f2: 1090, f3: 2440 }, // C4 "Ah"
      { note: 57, f1: 570, f2: 840, f3: 2410 }, // A3 "Oh"
      { note: 55, f1: 300, f2: 870, f3: 2240 }, // G3 "Oo"
    ];
    const segF = frames / phrase.length;
    const st1 = { x1: 0, x2: 0, y1: 0, y2: 0 };
    const st2 = { x1: 0, x2: 0, y1: 0, y2: 0 };
    const st3 = { x1: 0, x2: 0, y1: 0, y2: 0 };
    let ph = 0;
    let curHz = midiToHz(phrase[0].note);
    let f1 = phrase[0].f1;
    let f2 = phrase[0].f2;
    let f3 = phrase[0].f3;
    for (let i = 0; i < frames; i++) {
      const idx = Math.min(phrase.length - 1, Math.floor(i / segF));
      const localU = (i - idx * segF) / segF;
      const target = phrase[idx];
      const tgtHz = midiToHz(target.note) * (1 + 0.008 * Math.sin((2 * Math.PI * 5.4 * i) / sr));
      curHz += (tgtHz - curHz) * 0.004;
      f1 += (target.f1 - f1) * 0.002;
      f2 += (target.f2 - f2) * 0.002;
      f3 += (target.f3 - f3) * 0.002;
      ph = (ph + curHz / sr) % 1;
      // Glottal buzz (rich saw + soft pulse + subtle breathiness)
      const glottal = (ph * 2 - 1) * 0.65 + (ph < 0.22 ? 0.35 : -0.12) + (rand() * 2 - 1) * 0.03;
      const v1 = biquadBandpass(glottal, st1, f1, 7.5, sr) * 1.6;
      const v2 = biquadBandpass(glottal, st2, f2, 9.0, sr) * 1.1;
      const v3 = biquadBandpass(glottal, st3, f3, 11.0, sr) * 0.55;
      const env = Math.min(1, localU * 22) * Math.min(1, (1 - localU) * 16);
      const sig = Math.tanh((v1 + v2 + v3) * env * 1.15) * 0.68;
      L[i] = sig;
      R[i] = sig;
    }
  } else if (kind === 'acid') {
    const seq = [36, 36, 48, 36, 39, 36, 43, 46, 36, 36, 48, 43, 39, 41, 43, 46];
    const steps = 16 * bars;
    const stepF = frames / steps;
    let ph = 0;
    let curHz = midiToHz(seq[0]);
    let lp1 = 0;
    let lp2 = 0;
    for (let i = 0; i < frames; i++) {
      const s = Math.floor(i / stepF);
      const u = (i - s * stepF) / stepF;
      const note = seq[s % seq.length];
      const accent = s % 4 === 2 || s % 8 === 7;
      const slide = s % 8 === 6;
      const tgtHz = midiToHz(note);
      curHz += (tgtHz - curHz) * (slide ? 0.0018 : 0.08);
      ph = (ph + curHz / sr) % 1;
      const osc = ph * 2 - 1;
      const env = Math.exp(-u * (accent ? 4.2 : 7.5));
      const cut = clamp(0.04 + env * (accent ? 0.55 : 0.32), 0.02, 0.72);
      const fb = (lp1 - lp2) * (accent ? 1.55 : 1.05);
      lp1 += cut * (Math.tanh(osc + fb) - lp1);
      lp2 += cut * (lp1 - lp2);
      const out = Math.tanh(lp2 * 1.5) * (0.25 + 0.75 * env) * 0.62;
      L[i] = out;
      R[i] = out;
    }
  } else if (kind === 'tone') {
    // Clean 220 Hz sine + crisp impulse ping every bar for measuring tails & filters
    const barF = Math.floor(frames / bars);
    for (let i = 0; i < frames; i++) {
      const local = i % barF;
      const u = local / barF;
      const env = u < 0.5 ? Math.min(1, u * 60) * Math.min(1, (0.5 - u) * 30) : 0;
      const sine = Math.sin((2 * Math.PI * 220 * i) / sr) * 0.42 * env;
      const ping = local < 6 ? (local === 0 ? 0.85 : 0) : 0;
      L[i] = sine + ping;
      R[i] = sine + ping;
    }
  } else {
    // Gated pink-ish noise pulses (lets reverb/delay tails ring cleanly in gaps)
    const beatF = Math.floor(frames / (bars * 4));
    let b0 = 0,
      b1 = 0,
      b2 = 0;
    for (let i = 0; i < frames; i++) {
      const local = i % beatF;
      const u = local / beatF;
      const gate = u < 0.28 ? Math.sin((u / 0.28) * Math.PI) : 0;
      const w = rand() * 2 - 1;
      b0 = 0.997 * b0 + w * 0.029;
      b1 = 0.985 * b1 + w * 0.032;
      b2 = 0.95 * b2 + w * 0.048;
      const p = (b0 + b1 + b2 + w * 0.14) * gate * 0.55;
      L[i] = p;
      R[i] = p * 0.96;
    }
  }

  // Soft-normalize & 2 ms loop boundary cross-fade safety
  let peak = 0;
  for (let i = 0; i < frames; i++) {
    const a = Math.max(Math.abs(L[i]), Math.abs(R[i]));
    if (a > peak) peak = a;
  }
  if (peak > 0.88) {
    const g = 0.85 / peak;
    for (let i = 0; i < frames; i++) {
      L[i] *= g;
      R[i] *= g;
    }
  }
  const fade = Math.min(96, Math.floor(frames / 16));
  for (let i = 0; i < fade; i++) {
    const g = i / fade;
    L[i] *= g;
    R[i] *= g;
    L[frames - 1 - i] *= g;
    R[frames - 1 - i] *= g;
  }
  return buf;
}

let styleInjected = false;
function ensureStyles() {
  if (styleInjected || typeof document === 'undefined') return;
  styleInjected = true;
  const style = document.createElement('style');
  style.textContent = `
.mf-audition-bar {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 7px 12px;
  background: var(--mf-surface-alt, var(--mf-surface, #141820));
  border: 1px solid var(--mf-border, #283142);
  border-radius: 6px;
  font-family: ui-monospace, "JetBrains Mono", monospace;
  color: var(--mf-text, #e5ebf3);
  user-select: none;
}
.mf-audition-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}
.mf-audition-tag {
  font-size: 9px;
  font-weight: 800;
  letter-spacing: 0.12em;
  padding: 3px 6px;
  border-radius: 3px;
  background: var(--mf-surface-well, #0c1016);
  color: var(--mf-well-accent, var(--mf-accent, #f59e0b));
  border: 1px solid var(--mf-border, #283142);
}
.mf-audition-btn {
  appearance: none;
  font: 700 10px/1 ui-monospace, "JetBrains Mono", monospace;
  letter-spacing: 0.06em;
  padding: 5px 8px;
  border-radius: 4px;
  border: 1px solid var(--mf-border, #283142);
  background: var(--mf-control, #1c222d);
  color: var(--mf-text, #e5ebf3);
  cursor: pointer;
}
.mf-audition-btn:hover {
  background: var(--mf-control-hover, #252d3b);
}
.mf-audition-btn.is-active {
  background: var(--mf-accent, #f59e0b);
  color: var(--mf-accent-ink, #0a0c10);
  border-color: var(--mf-accent, #f59e0b);
}
.mf-audition-btn.is-live {
  background: var(--mf-live, #22c55e);
  color: var(--mf-accent-ink, #0a0c10);
  border-color: var(--mf-live, #22c55e);
}
.mf-audition-btn.is-warn {
  background: var(--mf-err, #ef4444);
  color: var(--mf-ink-inverse, #ffffff);
  border-color: var(--mf-err, #ef4444);
}
.mf-audition-pills {
  display: flex;
  gap: 3px;
  flex-wrap: wrap;
}
.mf-audition-bpm {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  padding: 2px 5px;
  border-radius: 4px;
  background: var(--mf-surface-well, #0c1016);
  color: var(--mf-well-text, #e5ebf3);
  border: 1px solid var(--mf-border, #283142);
  font-size: 10px;
  font-weight: 700;
}
.mf-audition-bpm button {
  appearance: none;
  border: none;
  background: transparent;
  color: var(--mf-well-text-muted, #9aa6b8);
  font: 800 11px/1 ui-monospace, "JetBrains Mono", monospace;
  cursor: pointer;
  padding: 1px 4px;
}
.mf-audition-bpm button:hover {
  color: var(--mf-well-text, #ffffff);
}
.mf-audition-level {
  width: 112px;
}
.mf-audition-spacer {
  flex: 1;
}
.mf-audition-file-name {
  font-size: 10px;
  color: var(--mf-text-muted, #94a3b8);
  max-width: 150px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
`;
  document.head.appendChild(style);
}

/**
 * Mount a reusable dev-only audio & MIDI audition source bar for testing pure
 * `createEffect()` or hybrid Audio+MIDI devices in the browser without adding
 * test generators to `device.js`.
 */
export function mountAuditionBar(container, options = {}) {
  if (!container) throw new TypeError('mountAuditionBar requires a container element');
  ensureStyles();

  const sources = (options.sources ?? DEFAULT_SOURCES).filter((id) => id in SOURCE_LABELS);
  let activeSource = sources.includes(options.defaultSource)
    ? options.defaultSource
    : sources[0] || 'break';
  const rawBpm = options.bpm === undefined ? 128 : Number(options.bpm);
  let bpm = clamp(Number.isFinite(rawBpm) ? rawBpm : 128, 60, 220);
  const rawLevel = options.level === undefined ? 0.72 : Number(options.level);
  let level = clamp(Number.isFinite(rawLevel) ? rawLevel : 0.72, 0, 1.5);
  let playing = false;
  let bypassed = false;
  let chordHold = false;
  let heldNotes = [];

  let ctx = null;
  let outputGain = null;
  let activeNode = null;
  let micStream = null;
  let customBuffer = null;
  let customFileName = '';
  const bufferCache = new Map();

  const root = document.createElement('div');
  root.className = 'mf-audition-bar';

  const topRow = document.createElement('div');
  topRow.className = 'mf-audition-row';

  const tag = document.createElement('span');
  tag.className = 'mf-audition-tag';
  tag.textContent = options.label ?? 'DEV AUDITION · NOT EXPORTED';
  tag.title =
    'Browser-only test audio generator. Never included in device.js or CLAP/VST3 exports.';

  const playBtn = document.createElement('button');
  playBtn.type = 'button';
  playBtn.className = 'mf-audition-btn';
  playBtn.textContent = '▶ PLAY';

  const pills = document.createElement('div');
  pills.className = 'mf-audition-pills';
  const pillButtons = new Map();

  const fileInput = document.createElement('input');
  fileInput.type = 'file';
  fileInput.accept = 'audio/*,.wav,.mp3,.flac,.ogg';
  fileInput.style.display = 'none';

  const fileLabel = document.createElement('span');
  fileLabel.className = 'mf-audition-file-name';

  for (const id of sources) {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'mf-audition-btn';
    b.textContent = SOURCE_LABELS[id];
    b.addEventListener('click', () => {
      if (id === 'file' && !customBuffer) {
        fileInput.click();
        return;
      }
      setSource(id);
    });
    if (id === 'file') {
      b.title = 'Click to load a WAV/MP3 file (or drag & drop onto this bar)';
      b.addEventListener('dblclick', () => fileInput.click());
    }
    pillButtons.set(id, b);
    pills.appendChild(b);
  }

  const bpmWrap = document.createElement('div');
  bpmWrap.className = 'mf-audition-bpm';
  const bpmDown = document.createElement('button');
  bpmDown.type = 'button';
  bpmDown.textContent = '−';
  const bpmText = document.createElement('span');
  bpmText.textContent = `${bpm} BPM`;
  const bpmUp = document.createElement('button');
  bpmUp.type = 'button';
  bpmUp.textContent = '+';
  bpmDown.addEventListener('click', () => setBpm(bpm - 4));
  bpmUp.addEventListener('click', () => setBpm(bpm + 4));
  bpmWrap.append(bpmDown, bpmText, bpmUp);

  const levelWrap = document.createElement('div');
  levelWrap.className = 'mf-audition-level';
  const levelSlider = mountCompactSlider(levelWrap, {
    label: 'IN',
    min: 0,
    max: 1.5,
    value: level,
    step: 0.01,
    format: (v) => `${Math.round(v * 100)}%`,
    onChange: (v) => {
      level = clamp(v, 0, 1.5);
      if (outputGain && ctx) {
        outputGain.gain.setTargetAtTime(playing ? level : 0, ctx.currentTime, 0.012);
      }
    },
  });

  const spacer = document.createElement('span');
  spacer.className = 'mf-audition-spacer';

  let bypassBtn = null;
  if (typeof options.onBypassChange === 'function') {
    bypassBtn = document.createElement('button');
    bypassBtn.type = 'button';
    bypassBtn.className = 'mf-audition-btn';
    bypassBtn.textContent = 'FX ON';
    bypassBtn.addEventListener('click', () => {
      bypassed = !bypassed;
      bypassBtn.textContent = bypassed ? 'BYPASSED' : 'FX ON';
      bypassBtn.classList.toggle('is-warn', bypassed);
      options.onBypassChange(bypassed);
    });
  }

  topRow.append(tag, playBtn, pills, bpmWrap, levelWrap, fileLabel, spacer);
  if (bypassBtn) topRow.append(bypassBtn);
  root.append(topRow, fileInput);

  // Optional MIDI chord trigger strip for hybrid Audio+MIDI effects (e.g. harmonizer/vocoder)
  let midiRow = null;
  const chordButtons = [];
  if (options.showMidiChords) {
    midiRow = document.createElement('div');
    midiRow.className = 'mf-audition-row';
    const mTag = document.createElement('span');
    mTag.className = 'mf-audition-tag';
    mTag.textContent = 'DEV MIDI CHORDS';
    midiRow.appendChild(mTag);

    const holdBtn = document.createElement('button');
    holdBtn.type = 'button';
    holdBtn.className = 'mf-audition-btn';
    holdBtn.textContent = 'HOLD';
    holdBtn.addEventListener('click', () => {
      chordHold = !chordHold;
      holdBtn.classList.toggle('is-active', chordHold);
      if (!chordHold) releaseHeldChord();
    });
    midiRow.appendChild(holdBtn);

    for (const ch of MIDI_CHORDS) {
      const cb = document.createElement('button');
      cb.type = 'button';
      cb.className = 'mf-audition-btn';
      cb.textContent = ch.label;
      enableTouchSurface(cb);
      let activePointerId = null;
      cb.addEventListener('pointerdown', (e) => {
        if (activePointerId !== null && activePointerId !== e.pointerId) return;
        e.preventDefault();
        activePointerId = e.pointerId ?? null;
        if (activePointerId != null) {
          try {
            cb.setPointerCapture?.(activePointerId);
          } catch {}
        }
        triggerChord(ch.notes, cb);
      });
      const finishChord = (e) => {
        if (activePointerId != null && e.pointerId != null && e.pointerId !== activePointerId) {
          return;
        }
        if (activePointerId != null) {
          try {
            if (cb.hasPointerCapture?.(activePointerId)) {
              cb.releasePointerCapture?.(activePointerId);
            }
          } catch {}
        }
        activePointerId = null;
        if (!chordHold) releaseHeldChord();
      };
      cb.addEventListener('pointerup', finishChord);
      cb.addEventListener('pointercancel', finishChord);
      cb.addEventListener('lostpointercapture', finishChord);
      cb.addEventListener('pointerleave', (e) => {
        if (activePointerId != null && cb.hasPointerCapture?.(activePointerId)) return;
        if (!chordHold) releaseHeldChord();
      });
      chordButtons.push(cb);
      midiRow.appendChild(cb);
    }

    const panicBtn = document.createElement('button');
    panicBtn.type = 'button';
    panicBtn.className = 'mf-audition-btn';
    panicBtn.textContent = 'ALL OFF';
    panicBtn.addEventListener('click', () => releaseHeldChord());
    midiRow.appendChild(panicBtn);
    root.appendChild(midiRow);
  }

  container.appendChild(root);

  function releaseHeldChord() {
    if (heldNotes.length && typeof options.onMidi === 'function') {
      for (const note of heldNotes) {
        options.onMidi({ type: 'noteOff', note, velocity: 0, channel: 0 });
      }
    }
    heldNotes = [];
    for (const b of chordButtons) b.classList.remove('is-active');
  }

  function triggerChord(notes, activeBtn) {
    releaseHeldChord();
    heldNotes = notes.slice();
    if (activeBtn) activeBtn.classList.add('is-active');
    if (typeof options.onMidi === 'function') {
      for (const note of heldNotes) {
        options.onMidi({ type: 'noteOn', note, velocity: 100, channel: 0 });
      }
    }
  }

  let booting = false;

  function syncUi() {
    playBtn.textContent = booting ? 'BOOTING…' : playing ? '■ STOP' : '▶ PLAY';
    playBtn.classList.toggle('is-live', playing);
    playBtn.classList.toggle('is-booting', booting);
    bpmText.textContent = `${bpm} BPM`;
    fileLabel.textContent = customFileName;
    for (const [id, b] of pillButtons) {
      b.classList.toggle('is-active', id === activeSource);
    }
  }

  function teardownSourceNode() {
    if (activeNode) {
      try {
        activeNode.stop?.();
      } catch {}
      try {
        activeNode.disconnect();
      } catch {}
      activeNode = null;
    }
    if (micStream) {
      for (const track of micStream.getTracks()) track.stop();
      micStream = null;
    }
  }

  async function rebuildRunningSource() {
    teardownSourceNode();
    if (!playing || !ctx || !outputGain) return;
    outputGain.gain.setTargetAtTime(level, ctx.currentTime, 0.012);

    if (activeSource === 'mic') {
      if (!navigator.mediaDevices?.getUserMedia) {
        fileLabel.textContent = 'Mic unavailable';
        return;
      }
      try {
        micStream = await navigator.mediaDevices.getUserMedia({
          audio: {
            echoCancellation: false,
            noiseSuppression: false,
            autoGainControl: false,
          },
        });
        const src = ctx.createMediaStreamSource(micStream);
        src.connect(outputGain);
        activeNode = src;
      } catch (err) {
        fileLabel.textContent = `Mic blocked: ${err.message || err}`;
      }
      return;
    }

    let buf = null;
    if (activeSource === 'file') {
      buf = customBuffer;
      if (!buf) return;
    } else {
      const key = `${activeSource}@${bpm}@${ctx.sampleRate}`;
      buf = bufferCache.get(key);
      if (!buf) {
        buf = buildAuditionBuffer(ctx, activeSource, bpm);
        bufferCache.set(key, buf);
      }
    }
    const src = ctx.createBufferSource();
    src.buffer = buf;
    src.loop = true;
    src.connect(outputGain);
    src.start();
    activeNode = src;
  }

  async function loadAudioFile(file) {
    if (!file) return;
    customFileName = file.name;
    if (!ctx) {
      activeSource = 'file';
      syncUi();
      return;
    }
    try {
      const arr = await file.arrayBuffer();
      customBuffer = await ctx.decodeAudioData(arr);
      activeSource = 'file';
      syncUi();
      if (playing) await rebuildRunningSource();
    } catch (err) {
      fileLabel.textContent = `Decode failed: ${err.message || err}`;
    }
  }

  fileInput.addEventListener('change', () => {
    const f = fileInput.files?.[0];
    if (f) loadAudioFile(f);
    fileInput.value = '';
  });
  root.addEventListener('dragover', (e) => {
    e.preventDefault();
  });
  root.addEventListener('drop', (e) => {
    e.preventDefault();
    const f = e.dataTransfer?.files?.[0];
    if (f) loadAudioFile(f);
  });

  playBtn.addEventListener('click', async () => {
    if (booting) return;
    if (playing) {
      stop();
      return;
    }
    if (typeof options.onBeforePlay === 'function') {
      booting = true;
      syncUi();
      try {
        const result = await options.onBeforePlay();
        if (result && typeof result.createGain === 'function' && !ctx) {
          attach(result);
        }
      } catch (err) {
        booting = false;
        syncUi();
        fileLabel.textContent = `Audio error: ${err?.message || err}`;
        console.error('[Manifold AuditionBar] onBeforePlay failed:', err);
        return;
      }
      booting = false;
    }
    start();
  });

  function attach(audioContext, targetNode = null) {
    if (ctx !== audioContext) {
      teardownSourceNode();
      if (outputGain) {
        try {
          outputGain.disconnect();
        } catch {}
      }
      ctx = audioContext;
      bufferCache.clear();
      outputGain = ctx.createGain();
      outputGain.gain.value = playing ? level : 0;
    }
    if (targetNode) {
      outputGain.connect(targetNode);
    }
    if (playing) rebuildRunningSource();
    return outputGain;
  }

  function start() {
    playing = true;
    syncUi();
    if (ctx && outputGain) {
      if (ctx.state === 'suspended') ctx.resume().catch(() => {});
      rebuildRunningSource();
    }
  }

  function stop() {
    playing = false;
    syncUi();
    if (outputGain && ctx) {
      outputGain.gain.setTargetAtTime(0, ctx.currentTime, 0.01);
    }
    teardownSourceNode();
  }

  function setSource(id) {
    if (!sources.includes(id)) return;
    activeSource = id;
    syncUi();
    options.onSourceChange?.(id);
    if (playing) rebuildRunningSource();
  }

  function setBpm(nextBpm) {
    bpm = clamp(Math.round(Number(nextBpm) || 128), 60, 220);
    syncUi();
    if (playing && activeSource !== 'mic' && activeSource !== 'file') {
      rebuildRunningSource();
    }
  }

  function dispose() {
    releaseHeldChord();
    teardownSourceNode();
    if (outputGain) {
      try {
        outputGain.disconnect();
      } catch {}
      outputGain = null;
    }
    levelSlider?.dispose?.();
    root.remove();
  }

  syncUi();

  return {
    element: root,
    attach,
    start,
    stop,
    setSource,
    setBpm,
    getState: () => ({ source: activeSource, bpm, level, playing, bypassed }),
    dispose,
  };
}
