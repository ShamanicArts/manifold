// @ts-self-types="./wavetable-morph.d.ts"
// Offline, in-place radix-2 transform. Playback still uses the pack's mip builder.
function fft(re, im, inverse = false) {
  const n = re.length;
  for (let i = 1, j = 0; i < n; i++) {
    let bit = n >> 1;
    while (j & bit) {
      j ^= bit;
      bit >>= 1;
    }
    j ^= bit;
    if (i < j) {
      [re[i], re[j]] = [re[j], re[i]];
      [im[i], im[j]] = [im[j], im[i]];
    }
  }
  for (let size = 2; size <= n; size *= 2) {
    const step = ((inverse ? 2 : -2) * Math.PI) / size;
    for (let k = 0; k < size / 2; k++) {
      const c = Math.cos(step * k);
      const s = Math.sin(step * k);
      for (let i = k; i < n; i += size) {
        const j = i + size / 2;
        const real = c * re[j] - s * im[j];
        const imag = s * re[j] + c * im[j];
        re[j] = re[i] - real;
        im[j] = im[i] - imag;
        re[i] += real;
        im[i] += imag;
      }
    }
  }
  if (inverse) {
    for (let i = 0; i < n; i++) re[i] /= n;
  }
}

function copyCycle(samples) {
  if (!Array.isArray(samples) && !ArrayBuffer.isView(samples))
    throw new TypeError('Expected a cycle');
  return Float64Array.from(samples, (x) => {
    if (!Number.isFinite(x) || !Number.isFinite(Math.fround(x))) {
      throw new RangeError('Expected finite Float32 samples');
    }
    return x;
  });
}

/**
 * Bake two periodic cycles into ordinary wavetable frames. Linear mode permits
 * cancellation. Phase mode interpolates magnitudes and takes the short arc of
 * each harmonic, with an explicit direction at a half turn. Use two endpoints
 * for a linear fade since the playback oscillator normalizes each frame.
 */
export function prepareWavetableMorph(
  from,
  to,
  { mode = 'phase', frameCount = mode === 'linear' ? 2 : 33, halfTurn = 'positive' } = {},
) {
  const n = from?.length;
  if (!Number.isInteger(n) || n < 8 || n !== to?.length || !Number.isInteger(Math.log2(n))) {
    throw new RangeError('Expected two equal power-of-two cycles of at least 8 samples');
  }
  if (!Number.isInteger(frameCount) || frameCount < 2 || frameCount > 256) {
    throw new RangeError('frameCount must be an integer in 2..256');
  }
  if (mode !== 'linear' && mode !== 'phase') throw new RangeError('Unknown morph mode');
  if (halfTurn !== 'positive' && halfTurn !== 'negative') throw new RangeError('Unknown halfTurn');
  const a = copyCycle(from);
  const b = copyCycle(to);
  const frames = [Float32Array.from(a)];
  const last = Float32Array.from(b);
  const ai = new Float64Array(n);
  const bi = new Float64Array(n);
  if (mode === 'phase') {
    fft(a, ai);
    fft(b, bi);
    for (let k = 1; k < n / 2; k++) {
      const ma = Math.hypot(a[k], ai[k]);
      const mb = Math.hypot(b[k], bi[k]);
      let angle = Math.atan2(ai[k], a[k]);
      const end = Math.atan2(bi[k], b[k]);
      // An absent bin takes the phase of its audible neighbour.
      if (ma <= mb * 1e-7) angle = end;
      const diff = mb <= ma * 1e-7 ? 0 : end - angle;
      let arc = Math.atan2(Math.sin(diff), Math.cos(diff));
      if (Math.abs(Math.abs(arc) - Math.PI) < 1e-7) {
        arc = halfTurn === 'positive' ? Math.PI : -Math.PI;
      }
      a[k] = ma;
      b[k] = mb;
      ai[k] = angle;
      bi[k] = arc;
    }
  }
  for (let frame = 1; frame < frameCount - 1; frame++) {
    const t = frame / (frameCount - 1);
    const re = new Float64Array(n);
    const im = new Float64Array(n);
    if (mode === 'linear') {
      for (let k = 0; k < n; k++) re[k] = (1 - t) * a[k] + t * b[k];
    } else {
      // The two self-conjugate bins are always real.
      for (const k of [0, n / 2]) re[k] = (1 - t) * a[k] + t * b[k];
      for (let k = 1; k < n / 2; k++) {
        const magnitude = (1 - t) * a[k] + t * b[k];
        const phase = ai[k] + t * bi[k];
        re[k] = re[n - k] = magnitude * Math.cos(phase);
        im[k] = magnitude * Math.sin(phase);
        im[n - k] = -im[k];
      }
      fft(re, im, true);
    }
    const samples = Float32Array.from(re);
    if (!samples.every(Number.isFinite)) throw new RangeError('Morph exceeds Float32 range');
    frames.push(samples);
  }
  frames.push(last);
  return frames;
}
