// Deterministic scientific test stimuli & bandlimited musical audition corpus
// for the Manifold DSP acoustic benchmark (48 kHz stereo Float32).

import fs from 'node:fs';
import { decodeWav } from '../../packages/manifold/headless.js';

export const SAMPLE_RATE = 48_000;

/** Deterministic Mulberry32 PRNG for repeatable synthesis & drum noise. */
function makeRng(seed = 0x20261220) {
  let state = seed >>> 0;
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** Smooth cosine fade-in / fade-out in samples to avoid test boundary clicks. */
function applyFades(buf, fadeInSamples, fadeOutSamples) {
  const n = buf.length;
  for (let i = 0; i < fadeInSamples && i < n; i++) {
    buf[i] *= 0.5 * (1 - Math.cos((Math.PI * i) / fadeInSamples));
  }
  for (let i = 0; i < fadeOutSamples && i < n; i++) {
    const idx = n - 1 - i;
    buf[idx] *= 0.5 * (1 - Math.cos((Math.PI * i) / fadeOutSamples));
  }
}

/**
 * Farina (2000) exponential sine sweep (20 Hz -> 20 kHz, 4s).
 * Exposes aliasing mirror-folding lines on nonlinearities and allows exact
 * impulse/Bode deconvolution for filters & EQs.
 */
export function makeLogSweep({
  seconds = 4.0,
  f0 = 20,
  f1 = 20_000,
  amp = 0.5,
  sampleRate = SAMPLE_RATE,
} = {}) {
  const n = Math.round(seconds * sampleRate);
  const out = new Float32Array(n);
  const k = Math.log(f1 / f0);
  const scale = (2 * Math.PI * f0 * seconds) / k;
  for (let i = 0; i < n; i++) {
    const t = i / sampleRate;
    const phase = scale * (Math.exp((t / seconds) * k) - 1);
    out[i] = amp * Math.sin(phase);
  }
  applyFades(out, Math.round(0.01 * sampleRate), Math.round(0.02 * sampleRate));
  return [out, out.slice()];
}

/** Pure 1 kHz sine for THD & H2..H5 harmonic profile measurement. */
export function makePureSine({
  freq = 1000,
  seconds = 1.5,
  amp = 0.5,
  sampleRate = SAMPLE_RATE,
} = {}) {
  const n = Math.round(seconds * sampleRate);
  const out = new Float32Array(n);
  const w = (2 * Math.PI * freq) / sampleRate;
  for (let i = 0; i < n; i++) {
    out[i] = amp * Math.sin(w * i);
  }
  applyFades(out, Math.round(0.01 * sampleRate), Math.round(0.01 * sampleRate));
  return [out, out.slice()];
}

/** SMPTE IMD test tone: 60 Hz + 7 kHz at 4:1 amplitude ratio. */
export function makeSmpteImd({ seconds = 2.0, peak = 0.7, sampleRate = SAMPLE_RATE } = {}) {
  const n = Math.round(seconds * sampleRate);
  const out = new Float32Array(n);
  const a1 = peak * 0.8;
  const a2 = peak * 0.2;
  const w1 = (2 * Math.PI * 60) / sampleRate;
  const w2 = (2 * Math.PI * 7000) / sampleRate;
  for (let i = 0; i < n; i++) {
    out[i] = a1 * Math.sin(w1 * i) + a2 * Math.sin(w2 * i);
  }
  applyFades(out, Math.round(0.01 * sampleRate), Math.round(0.01 * sampleRate));
  return [out, out.slice()];
}

/** CCIF twin-tone IMD test: 19 kHz + 20 kHz at 1:1 amplitude ratio (exposes 1 kHz difference tone). */
export function makeCcifImd({ seconds = 2.0, peak = 0.7, sampleRate = SAMPLE_RATE } = {}) {
  const n = Math.round(seconds * sampleRate);
  const out = new Float32Array(n);
  const a = peak * 0.5;
  const w1 = (2 * Math.PI * 19_000) / sampleRate;
  const w2 = (2 * Math.PI * 20_000) / sampleRate;
  for (let i = 0; i < n; i++) {
    out[i] = a * (Math.sin(w1 * i) + Math.sin(w2 * i));
  }
  applyFades(out, Math.round(0.01 * sampleRate), Math.round(0.01 * sampleRate));
  return [out, out.slice()];
}

/** Clean unit Dirac impulse placed at delaySamples (for IR / Bode analysis). */
export function makeImpulse({
  seconds = 3.5,
  delaySamples = 64,
  amp = 0.9,
  sampleRate = SAMPLE_RATE,
} = {}) {
  const n = Math.round(seconds * sampleRate);
  const out = new Float32Array(n);
  if (delaySamples < n) out[delaySamples] = amp;
  return [out, out.slice()];
}

/**
 * Stepped 1 kHz sine ladder from -48 dBFS to 0 dBFS in 3 dB steps (17 steps x 0.18s = 3.06s)
 * for measuring static I/O transfer curves of dynamics processors.
 */
export function makeLevelLadder({
  startDb = -48,
  endDb = 0,
  stepDb = 3,
  stepSec = 0.18,
  leadInSec = 0.25,
  freq = 1000,
  sampleRate = SAMPLE_RATE,
} = {}) {
  const steps = [];
  for (let db = startDb; db <= endDb + 1e-6; db += stepDb) steps.push(db);
  const leadFrames = Math.round(leadInSec * sampleRate);
  const stepFrames = Math.round(stepSec * sampleRate);
  const total = leadFrames + steps.length * stepFrames;
  const out = new Float32Array(total);
  const w = (2 * Math.PI * freq) / sampleRate;
  const xfade = Math.round(0.004 * sampleRate);
  for (let s = 0; s < steps.length; s++) {
    const amp = 10 ** (steps[s] / 20);
    const prevAmp = s > 0 ? 10 ** (steps[s - 1] / 20) : 0;
    const base = leadFrames + s * stepFrames;
    for (let i = 0; i < stepFrames; i++) {
      const g = i < xfade ? prevAmp + (amp - prevAmp) * (i / xfade) : amp;
      out[base + i] = g * Math.sin(w * (base + i));
    }
  }
  return { channels: [out, out.slice()], stepsDb: steps, stepSec, leadInSec };
}

/**
 * Stepped-burst attack/release & Inter-Sample Peak (ISP) stress stimulus (2.4s):
 * - 0.00..0.40s: -30 dBFS 1 kHz tone (baseline)
 * - 0.40..0.90s: -2 dBFS 1 kHz tone (sudden +28 dB step -> attack envelope & click check)
 * - 0.90..1.40s: -30 dBFS 1 kHz tone (release recovery curve)
 * - 1.40..1.85s: Fs/4 (12 kHz) phase-shifted by pi/4 at 0.995 sample peak -> produces
 *                exact +3.01 dBTP inter-sample peaks (sqrt(2) * 0.995 = 1.407) to stress true-peak limiters!
 * - 1.85..2.40s: -30 dBFS 1 kHz tone (post-ISP release recovery)
 */
export function makeDynamicsBurst({ sampleRate = SAMPLE_RATE } = {}) {
  const seconds = 2.4;
  const n = Math.round(seconds * sampleRate);
  const out = new Float32Array(n);
  const lowAmp = 10 ** (-30 / 20);
  const hotAmp = 10 ** (-2 / 20);
  const w1k = (2 * Math.PI * 1000) / sampleRate;
  const wIsp = (2 * Math.PI * (sampleRate / 4)) / sampleRate; // Fs/4 = 12 kHz
  const t1 = Math.round(0.4 * sampleRate);
  const t2 = Math.round(0.9 * sampleRate);
  const t3 = Math.round(1.4 * sampleRate);
  const t4 = Math.round(1.85 * sampleRate);
  for (let i = 0; i < n; i++) {
    if (i < t1) {
      out[i] = lowAmp * Math.sin(w1k * i);
    } else if (i < t2) {
      out[i] = hotAmp * Math.sin(w1k * i);
    } else if (i < t3) {
      out[i] = lowAmp * Math.sin(w1k * i);
    } else if (i < t4) {
      // Phase = pi/4 at Fs/4 hits samples [0.707, 0.707, -0.707, -0.707] * peak;
      // scale so sample peak is 0.995 (-0.04 dBFS) while true inter-sample peak is +2.97 dBTP!
      const local = i - t3;
      const env = Math.min(1, local / 32) * Math.min(1, (t4 - i) / 32);
      out[i] = env * (0.995 / Math.SQRT1_2) * Math.sin(wIsp * local + Math.PI / 4);
    } else {
      out[i] = lowAmp * Math.sin(w1k * i);
    }
  }
  return [out, out.slice()];
}

/**
 * Multi-formant glottal-pulse vocal melody ("ah" -> "ee" -> "oo" -> "eh", 2.4s)
 * synthesized cleanly with bandlimited harmonics shaped by 3 parallel formant resonators.
 * Ideal for measuring pitch shifting & formant envelope preservation.
 */
export function makeVowelPhrase({ sampleRate = SAMPLE_RATE } = {}) {
  const vowels = [
    {
      name: 'ah',
      f0: 174.61,
      formants: [
        [730, 70, 1.0],
        [1090, 90, 0.7],
        [2440, 130, 0.35],
      ],
    }, // F3
    {
      name: 'ee',
      f0: 220.0,
      formants: [
        [270, 60, 1.0],
        [2290, 100, 0.65],
        [3010, 140, 0.3],
      ],
    }, // A3
    {
      name: 'oo',
      f0: 261.63,
      formants: [
        [300, 60, 1.0],
        [870, 80, 0.55],
        [2240, 120, 0.25],
      ],
    }, // C4
    {
      name: 'eh',
      f0: 196.0,
      formants: [
        [530, 70, 1.0],
        [1840, 100, 0.7],
        [2480, 130, 0.32],
      ],
    }, // G3
  ];
  const segSec = 0.6;
  const segFrames = Math.round(segSec * sampleRate);
  const total = vowels.length * segFrames;
  const out = new Float32Array(total);
  const rng = makeRng(0x11223344);

  // Synthesize via additive glottal spectrum weighted by analytical 2nd-order formant transfer functions
  for (let v = 0; v < vowels.length; v++) {
    const { f0, formants } = vowels[v];
    const base = v * segFrames;
    const maxHarm = Math.floor((sampleRate * 0.42) / f0);
    // Precompute harmonic gains shaped by the 3 formant Lorentzian peaks + -6 dB/oct glottal rolloff
    const gains = new Float32Array(maxHarm + 1);
    for (let h = 1; h <= maxHarm; h++) {
      const f = h * f0;
      const glottal = 1 / Math.pow(h, 0.85);
      let resp = 0;
      for (const [fc, bw, w] of formants) {
        const diff = (f - fc) / (bw * 0.5);
        resp += w / Math.sqrt(1 + diff * diff);
      }
      gains[h] = glottal * resp;
    }
    for (let i = 0; i < segFrames; i++) {
      const t = i / sampleRate;
      const vib = 1 + 0.006 * Math.sin(2 * Math.PI * 5.2 * t);
      const env =
        Math.min(1, i / (0.025 * sampleRate)) *
        Math.min(1, (segFrames - 1 - i) / (0.04 * sampleRate));
      let s = 0;
      for (let h = 1; h <= maxHarm; h++) {
        s += gains[h] * Math.sin(2 * Math.PI * f0 * h * vib * t);
      }
      // Subtle breathiness
      s += (rng() * 2 - 1) * 0.012;
      out[base + i] = s * env;
    }
  }
  // Normalize peak to -3 dBFS (~0.707)
  let peak = 1e-6;
  for (let i = 0; i < total; i++) peak = Math.max(peak, Math.abs(out[i]));
  const scale = 0.7 / peak;
  for (let i = 0; i < total; i++) out[i] *= scale;
  return [out, out.slice()];
}

/**
 * Lush bandlimited polyphonic Cm9 -> Abmaj7 -> Fm9 -> G7#9 chord progression (4.0s).
 * Strict bandlimited additive voices (harmonics < 18 kHz) so the source itself has zero aliasing.
 */
export function makePolyChordProgression({ sampleRate = SAMPLE_RATE } = {}) {
  const chords = [
    [48, 55, 58, 62, 63, 67], // Cm9
    [44, 51, 56, 60, 63, 67], // Abmaj7
    [41, 48, 53, 56, 60, 62], // Fm9
    [43, 50, 53, 59, 62, 66], // G7(#9/b13 tension)
  ];
  const segSec = 1.0;
  const segFrames = Math.round(segSec * sampleRate);
  const total = chords.length * segFrames;
  const left = new Float32Array(total);
  const right = new Float32Array(total);

  for (let c = 0; c < chords.length; c++) {
    const notes = chords[c];
    const base = c * segFrames;
    for (let nIdx = 0; nIdx < notes.length; nIdx++) {
      const midi = notes[nIdx];
      const f0 = 440 * 2 ** ((midi - 69) / 12);
      const pan = -0.55 + (nIdx / Math.max(1, notes.length - 1)) * 1.1;
      const gL = Math.cos(((pan + 1) * Math.PI) / 4);
      const gR = Math.sin(((pan + 1) * Math.PI) / 4);
      const maxH = Math.min(18, Math.floor(17_500 / f0));
      const delaySamp = Math.round(nIdx * 0.007 * sampleRate); // subtle strum
      for (let i = delaySamp; i < segFrames; i++) {
        const local = i - delaySamp;
        const t = local / sampleRate;
        const atk = Math.min(1, t / 0.008);
        const rel = Math.min(1, (segFrames - 1 - i) / (0.06 * sampleRate));
        const body = Math.exp(-t * 1.4) * 0.7 + 0.3;
        const bright = Math.exp(-t * 4.5);
        let s = 0;
        for (let h = 1; h <= maxH; h++) {
          const rolloff = (1 / Math.pow(h, 1.15)) * (h === 1 ? 1.0 : 0.35 + 0.65 * bright);
          s += rolloff * Math.sin(2 * Math.PI * f0 * h * t + h * 0.37);
        }
        const v = s * atk * rel * body;
        left[base + i] += v * gL;
        right[base + i] += v * gR;
      }
    }
  }
  let peak = 1e-6;
  for (let i = 0; i < total; i++) {
    peak = Math.max(peak, Math.abs(left[i]), Math.abs(right[i]));
  }
  const scale = 0.72 / peak;
  for (let i = 0; i < total; i++) {
    left[i] *= scale;
    right[i] *= scale;
  }
  return [left, right];
}

/**
 * Punchy 2-bar stereo acoustic drum break (Amen-style rhythm at 136 BPM, ~3.53s)
 * with realistic high crest factor (>14 dB) for transient preservation, dynamics, and reverb tests.
 * If breakWavPath is supplied and exists, loads and resamples/crops it instead.
 */
export function loadOrSynthesizeBreak({ breakWavPath = null, sampleRate = SAMPLE_RATE } = {}) {
  if (breakWavPath && fs.existsSync(breakWavPath)) {
    const decoded = decodeWav(fs.readFileSync(breakWavPath));
    const l = decoded.channels[0];
    const r = decoded.channels[1] ?? l.slice();
    return { channels: [l, r], source: breakWavPath };
  }

  const bpm = 136;
  const stepSec = 60 / bpm / 4; // 16th note (~0.1103s)
  const steps = 32; // 2 bars
  const total = Math.round(steps * stepSec * sampleRate);
  const left = new Float32Array(total);
  const right = new Float32Array(total);
  const rng = makeRng(0xabcd1337);

  // Simple 1-pole filter helper for shaping noise bursts
  const addKick = (start, vel) => {
    const len = Math.round(0.28 * sampleRate);
    let phase = 0;
    for (let i = 0; i < len && start + i < total; i++) {
      const t = i / sampleRate;
      const f = 52 + 175 * Math.exp(-t / 0.022);
      phase += (2 * Math.PI * f) / sampleRate;
      const body = Math.sin(phase) * Math.exp(-t / 0.11);
      const click = (rng() * 2 - 1) * Math.exp(-t / 0.0025) * 0.55;
      const s = (body * 0.95 + click) * vel;
      left[start + i] += s;
      right[start + i] += s;
    }
  };

  const addSnare = (start, vel, pan = -0.08) => {
    const len = Math.round(0.24 * sampleRate);
    const gL = Math.cos(((pan + 1) * Math.PI) / 4);
    const gR = Math.sin(((pan + 1) * Math.PI) / 4);
    let lpL = 0;
    let lpR = 0;
    let hpL = 0;
    let hpR = 0;
    for (let i = 0; i < len && start + i < total; i++) {
      const t = i / sampleRate;
      const tone =
        (Math.sin(2 * Math.PI * (195 + 40 * Math.exp(-t / 0.01)) * t) * 0.65 +
          Math.sin(2 * Math.PI * 332 * t) * 0.25) *
        Math.exp(-t / 0.045);
      const nL = rng() * 2 - 1;
      const nR = rng() * 2 - 1;
      // Highpass + lowpass bandpass for crisp snare wire rattle
      hpL = 0.86 * (hpL + nL - lpL);
      lpL = nL;
      hpR = 0.86 * (hpR + nR - lpR);
      lpR = nR;
      const snap = Math.exp(-t / 0.003) * 0.7;
      const wireEnv = Math.exp(-t / 0.075);
      const sL = (tone + hpL * wireEnv * 0.85 + nL * snap) * vel;
      const sR = (tone + hpR * wireEnv * 0.85 + nR * snap) * vel;
      left[start + i] += sL * gL;
      right[start + i] += sR * gR;
    }
  };

  const addHat = (start, vel, open = false) => {
    const len = Math.round((open ? 0.19 : 0.055) * sampleRate);
    const decay = open ? 0.065 : 0.016;
    const pan = 0.28;
    const gL = Math.cos(((pan + 1) * Math.PI) / 4);
    const gR = Math.sin(((pan + 1) * Math.PI) / 4);
    const freqs = [3120, 4480, 5910, 7420, 9680, 12150];
    let prev = 0;
    for (let i = 0; i < len && start + i < total; i++) {
      const t = i / sampleRate;
      let metal = 0;
      for (let k = 0; k < freqs.length; k++) {
        metal += Math.sin(2 * Math.PI * freqs[k] * t + k);
      }
      const white = rng() * 2 - 1;
      const hp = white - 0.85 * prev;
      prev = white;
      const s = (metal * 0.1 + hp * 0.65) * Math.exp(-t / decay) * vel;
      left[start + i] += s * gL;
      right[start + i] += s * gR;
    }
  };

  // Classic syncopated Amen-like 2-bar pattern
  const kicks = [0, 2, 10, 11, 16, 18, 26];
  const snares = [
    [4, 1.0],
    [7, 0.35],
    [9, 0.38],
    [12, 0.95],
    [15, 0.4],
    [20, 1.0],
    [23, 0.35],
    [25, 0.42],
    [28, 0.92],
    [30, 0.55],
  ];
  for (const s of kicks) addKick(Math.round(s * stepSec * sampleRate), 0.95);
  for (const [s, v] of snares) addSnare(Math.round(s * stepSec * sampleRate), v);
  for (let s = 0; s < steps; s += 2) {
    addHat(Math.round(s * stepSec * sampleRate), s % 4 === 0 ? 0.45 : 0.32, s === 14 || s === 30);
  }

  let peak = 1e-6;
  for (let i = 0; i < total; i++) {
    peak = Math.max(peak, Math.abs(left[i]), Math.abs(right[i]));
  }
  const scale = 0.88 / peak;
  for (let i = 0; i < total; i++) {
    left[i] *= scale;
    right[i] *= scale;
  }
  return { channels: [left, right], source: 'synthesized-amen-break-136bpm' };
}

/** Deep sub-bass + upper harmonic groove (3.0s) for bassComp, OTT low band, and limiter sub tests. */
export function makeSubBassPhrase({ sampleRate = SAMPLE_RATE } = {}) {
  const notes = [
    [36, 0.75], // C2 (65.4 Hz)
    [31, 0.75], // G1 (49.0 Hz)
    [34, 0.75], // Bb1 (58.3 Hz)
    [29, 0.75], // F1 (43.7 Hz)
  ];
  const total = Math.round(notes.reduce((s, n) => s + n[1], 0) * sampleRate);
  const out = new Float32Array(total);
  let cursor = 0;
  for (const [midi, dur] of notes) {
    const f0 = 440 * 2 ** ((midi - 69) / 12);
    const len = Math.round(dur * sampleRate);
    for (let i = 0; i < len && cursor + i < total; i++) {
      const t = i / sampleRate;
      const env = Math.min(1, t / 0.012) * Math.min(1, (len - 1 - i) / (0.03 * sampleRate));
      const s =
        0.72 * Math.sin(2 * Math.PI * f0 * t) +
        0.2 * Math.sin(2 * Math.PI * f0 * 2 * t) * Math.exp(-t * 2.5) +
        0.08 * Math.sin(2 * Math.PI * f0 * 3 * t) * Math.exp(-t * 4.0);
      out[cursor + i] = s * env * 0.8;
    }
    cursor += len;
  }
  return [out, out.slice()];
}
