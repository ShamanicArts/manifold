// @ts-self-types="./analysis.d.ts"
/** Analyze a prepared stereo source on a separate Worker using the shared Rust/Wasm kernel. */
export function analyzeStereo(stereo, sourceRate) {
  if (
    !(stereo instanceof Float32Array) ||
    stereo.length < 2 ||
    stereo.length % 2 ||
    !Number.isFinite(sourceRate) ||
    sourceRate < 8_000 ||
    sourceRate > 384_000
  ) {
    return Promise.reject(new TypeError('Provide decoded stereo PCM and a supported sample rate'));
  }
  return new Promise((resolve, reject) => {
    const worker = new Worker(new URL('./analysis-worker.js', import.meta.url), { type: 'module' });
    const timeout = setTimeout(() => finish(new Error('Sample analysis timed out')), 30_000);
    let settled = false;
    function finish(error, result) {
      if (settled) return;
      settled = true;
      clearTimeout(timeout);
      worker.terminate();
      error ? reject(error) : resolve(result);
    }
    worker.onerror = () => finish(new Error('Sample analysis worker failed'));
    worker.onmessage = ({ data }) =>
      data.type === 'result'
        ? finish(null, {
            peak: data.peak,
            rms: data.rms,
            pitchHz: data.pitchHz,
            confidence: data.confidence,
            peaks: data.peaks,
          })
        : finish(new Error(data.message ?? 'Sample analysis failed'));
    const transfer = stereo.slice();
    worker.postMessage({ stereo: transfer, sourceRate }, [transfer.buffer]);
  });
}

/** Detect high-contrast amplitude rises on the strongest channel, offline.
 * Supply manual edits separately so re-analysis never overwrites a decision.
 */
export function analyzeLandmarks(channels, sampleRate, options) {
  const {
    sourceId,
    revision,
    hopMs = 2,
    thresholdDb = -42,
    riseDb = 9,
    separationMs = 25,
    edits = [],
  } = options ?? {};
  const frames = channels[0]?.length ?? 0;
  if (
    !frames ||
    !channels.every(
      (c) => c instanceof Float32Array && c.length === frames && c.every(Number.isFinite),
    )
  )
    throw new TypeError('Expected finite, equally long PCM channels');
  if (![sourceId, revision].every((v) => typeof v === 'string' && v.trim().length))
    throw new TypeError('Source ID and revision are required');
  if (
    !Number.isFinite(sampleRate) ||
    sampleRate < 8000 ||
    sampleRate > 384000 ||
    !Number.isFinite(hopMs) ||
    hopMs <= 0 ||
    hopMs > 100 ||
    !Number.isFinite(thresholdDb) ||
    thresholdDb < -180 ||
    thresholdDb > 0 ||
    !Number.isFinite(riseDb) ||
    riseDb <= 0 ||
    riseDb > 120 ||
    !Number.isFinite(separationMs) ||
    separationMs < 0 ||
    separationMs > 1000 ||
    !Array.isArray(edits)
  )
    throw new RangeError('Invalid detector settings');
  const hop = Math.max(1, Math.round((hopMs * sampleRate) / 1000));
  const separation = Math.round((separationMs * sampleRate) / 1000);
  const threshold = 10 ** (thresholdDb / 20);
  const candidates = [];
  let envelope = 0;
  const falloff = Math.exp(-hop / (sampleRate * 0.02));
  for (let start = 0; start < frames; start += hop) {
    const end = Math.min(frames, start + hop);
    let peak = 0,
      channel = 0;
    for (let i = start; i < end; i++) {
      for (let c = 0; c < channels.length; c++) {
        const a = Math.abs(channels[c][i]);
        if (a > peak) {
          peak = a;
          channel = c;
        }
      }
    }
    const scoreDb = 20 * Math.log10(Math.max(peak, 1e-12) / Math.max(envelope, threshold * 0.1));
    if (peak >= threshold && scoreDb >= riseDb) {
      // Backtrack from the window peak to the first significant sample.
      const crossing = Math.max(threshold, peak * 0.15);
      let frame = start;
      while (frame < end && Math.abs(channels[channel][frame]) < crossing) frame++;
      candidates.push({ frame, channel, scoreDb, peak, windowStart: start, windowEnd: end });
    }
    envelope = Math.max(envelope * falloff, peak);
  }
  const validFrame = (f) => Number.isSafeInteger(f) && f >= 0 && f < frames;
  const ids = new Set();
  const corrections = [];
  const rejected = [];
  const downbeats = [];
  const applied = edits.map((e) => {
    if (
      !e ||
      typeof e.id !== 'string' ||
      !e.id.trim() ||
      ids.has(e.id) ||
      e.sourceId !== sourceId ||
      e.revision !== revision ||
      !['slice', 'reject', 'downbeat'].includes(e.kind) ||
      !validFrame(e.frame) ||
      (e.originalFrame !== undefined && !validFrame(e.originalFrame))
    )
      throw new RangeError('Invalid, duplicate or stale landmark edit');
    ids.add(e.id);
    const copy = {
      id: e.id,
      sourceId,
      revision,
      kind: e.kind,
      frame: e.frame,
      originalFrame: e.originalFrame ?? e.frame,
    };
    if (copy.kind === 'downbeat') downbeats.push(copy.frame);
    else {
      rejected.push(copy.originalFrame);
      if (copy.kind === 'slice') corrections.push(copy.frame);
    }
    return copy;
  });
  // Manual positions cannot be suppressed by a new peak. Keep all raw
  // detector evidence for a UI to display, including rejected candidates.
  const decisions = [...new Set([...corrections, ...rejected])].sort((a, b) => a - b);
  const accepted = [];
  let cursor = 0;
  const distance = Math.max(1, separation);
  for (const c of candidates) {
    while (cursor < decisions.length && decisions[cursor] < c.frame - distance + 1) cursor++;
    if (cursor < decisions.length && decisions[cursor] < c.frame + distance) continue;
    const last = accepted.at(-1);
    if (!last || c.frame - last.frame >= distance) accepted.push(c);
    else if (c.scoreDb > last.scoreDb) accepted[accepted.length - 1] = c;
  }
  const slices = [...new Set([0, ...corrections, ...accepted.map((c) => c.frame)])].sort(
    (a, b) => a - b,
  );
  return {
    sourceId,
    revision,
    sampleRate,
    frames,
    method: 'peak-rise-v1',
    hopFrames: hop,
    thresholdDb,
    riseDb,
    separationFrames: separation,
    candidates,
    edits: applied,
    slices,
    downbeats: [...new Set(downbeats)].sort((a, b) => a - b),
  };
}

/** Convert source frames to the sample-slicer set-cuts payload. No silent truncation. */
export function slicerCuts({ frames, slices }) {
  if (
    !Number.isSafeInteger(frames) ||
    frames < 1 ||
    !Array.isArray(slices) ||
    slices[0] !== 0 ||
    slices.length > 32 ||
    !slices.every((f) => Number.isSafeInteger(f) && f >= 0 && f < frames)
  )
    throw new RangeError('Expected 1–32 source slices starting at zero');
  const cuts = [...slices.map((f) => Math.fround(f / frames)), 1];
  for (let i = 1; i < cuts.length; i++) {
    if (cuts[i] <= Math.fround(cuts[i - 1] + Math.fround(1e-5)))
      throw new RangeError('Cuts collide at sampler precision');
  }
  return cuts;
}
