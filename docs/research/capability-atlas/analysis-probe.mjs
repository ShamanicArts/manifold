// From repository root, run node <path-to-this-file>. Synthetic diagnostic PCM only.
// Compare the packaged analysis worker kernel to the spectral pack's four control outputs.
import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import assert from 'node:assert/strict';

console.log(process.version);
function moduleFrom(name) {
  const bytes = readFileSync('packages/manifold/runtime/packs/manifold-' + name + '.wasm');
  console.log(name, createHash('sha256').update(bytes).digest('hex'));
  return new WebAssembly.Module(bytes);
}
const offline = moduleFrom('analysis');
const spectral = moduleFrom('spectral');
const round = x => Math.round(x * 1e4) / 1e4;
const sine = (f, amp = 0.5) => t => amp * Math.sin(2 * Math.PI * f * t);
function source(rate, duration, left, right = left) {
  const pcm = new Float32Array(2 * Math.round(duration * rate));
  for (let i = 0; i < pcm.length / 2; ++i) {
    pcm[2 * i] = left(i / rate);
    pcm[2 * i + 1] = right(i / rate);
  }
  return pcm;
}
function summary(rate, pcm, temporal = false) {
  const m = new WebAssembly.Instance(offline, {}).exports;
  assert.equal(m.manifold_version(), 5);
  const n = pcm.length / 2;
  assert.equal(m.manifold_analysis_begin(n, rate), 1);
  new Float32Array(m.memory.buffer, m.manifold_analysis_ptr(), pcm.length).set(pcm);
  try {
    const ok = temporal ? m.manifold_analysis_run_temporal(0, n, 8) : m.manifold_analysis_run();
    if (ok !== 1) return { rejected: true };
  } catch (e) {
    if (!(e instanceof WebAssembly.RuntimeError)) throw e;
    return { wasmError: e.message };
  }
  const result = { rms: round(m.manifold_analysis_metric(1)), hz: round(m.manifold_analysis_metric(2)),
    score: round(m.manifold_analysis_metric(3)) };
  if (temporal) {
    result.globalHz = round(m.manifold_analysis_temporal_meta(4));
    result.globalScore = round(m.manifold_analysis_temporal_meta(5));
    result.mode = m.manifold_analysis_temporal_meta(6);
    result.hop = m.manifold_analysis_temporal_meta(8);
    result.starts = Array.from({ length: m.manifold_analysis_temporal_count() },
      (_, i) => m.manifold_analysis_temporal_frame_field(i, 1));
    result.firstRms = round(m.manifold_analysis_temporal_frame_field(0, 2));
    result.firstCount = m.manifold_analysis_temporal_frame_field(0, 5);
  }
  return result;
}
function detector(rate, pcm, block = 128, min = 40, max = 1000) {
  const m = new WebAssembly.Instance(spectral, {}).exports;
  const id = new TextEncoder().encode('manifold/pitch-detector');
  const ptr = m.manifold_node_buffer(id.length);
  new Uint8Array(m.memory.buffer, ptr, id.length).set(id);
  const h = m.manifold_node_create(ptr, id.length, 0, 0, rate, block);
  assert.ok(h > 0);
  for (const [p, value] of [min, max, 0.18, 0].entries()) {
    assert.equal(m.manifold_node_set_parameter(h, p, value), 1);
  }
  let firstVoiced = null, lastVoiced = null;
  const state = {};
  const view = (p, n) => {
    assert.ok(p > 0);
    return new Float32Array(m.memory.buffer, p, n);
  };
  for (let start = 0; start < pcm.length / 2; start += block) {
    const n = Math.min(pcm.length / 2 - start, block);
    for (const c of [0, 1]) {
      const x = view(m.manifold_node_input_ptr(h, 0, c), n);
      for (let i = 0; i < n; i++) x[i] = pcm[(i + start) * 2 + c];
    }
    try {
      assert.equal(m.manifold_node_process(h, n), 1);
    } catch (e) {
      if (!(e instanceof WebAssembly.RuntimeError)) throw e;
      return { wasmError: e.message };
    }
    for (const [p, name] of ['hz', 'midi', 'score', 'gate'].entries()) {
      const values = view(m.manifold_node_output_ptr(h, p, 0), n);
      for (let i = 0; i < n; ++i) {
        assert.ok(Number.isFinite(values[i]));
        if (p === 3 && values[i] > 0.5) {
          firstVoiced ??= start + i;
          lastVoiced = start + i;
        }
      }
      state[name] = round(values[n - 1]);
    }
  }
  return { ...state, firstVoiced, lastVoiced };
}
function report(label, data) { console.log(label, JSON.stringify(data)); }
const rate = 48000;
const f = sine(330);
for (const [label, left, right] of [
  ['reference', f], ['inverted R', f, t => -f(t)],
  ['quiet', sine(330, 0.008)], ['missing 110', t => 0.5 * (sine(220)(t) + f(t))],
  ['100 ms burst', t => t < 0.100 ? f(t) : 0],
  ['silence', () => 0],
]) {
  const pcm = source(rate, 0.25, left, right);
  report(label, { worker: summary(rate, pcm, true), live: detector(rate, pcm) });
}
for (const sr of [44100, 48000, 96000, 192000]) {
  for (const hz of [40, 41.2, 55, 82.4, 110, 220]) {
    const pcm = source(sr, 0.2, sine(hz));
    report(sr + '/' + hz, { worker: summary(sr, pcm), live: detector(sr, pcm) });
  }
}
const delayed = source(rate, 2.5, t => t < 2.2 ? 0 : f(t));
report('late 330', summary(rate, delayed));
const burst = source(rate, 0.25, t => t < 0.100 ? f(t) : 0);
for (const n of [64, 127, 128, 256]) report('burst block=' + n, detector(rate, burst, n));

// Verify where each slice actually plays from by reading its normalised cursor
// after one frame. Compare to an explicit equal grid in the same pack.
const sampler = moduleFrom('sampler');
const nFrames = 25600;
function sliceStarts(count, opcode, clicks) {
  const m = new WebAssembly.Instance(sampler, {}).exports;
  const id = new TextEncoder().encode('manifold/sample-slicer');
  const ptr = m.manifold_node_buffer(id.length);
  new Uint8Array(m.memory.buffer, ptr, id.length).set(id);
  const h = m.manifold_node_create(ptr, id.length, 0, 0, rate, 128);
  assert.ok(h > 0);
  const stage = n => {
    const ptr = m.manifold_node_resource_buffer(n);
    assert.ok(ptr > 0);
    return new Float32Array(m.memory.buffer, ptr, n);
  };
  const data = stage(2 * nFrames + 1);
  data.fill(0);
  data[0] = rate;
  for (const i of clicks) data[1 + i * 2] = data[2 + i * 2] = 0.8;
  assert.equal(m.manifold_node_receive_resource(h, 0, 1, 1, 2 * nFrames), 1);
  function command(code, args) {
    stage(args.length).set(args);
    assert.equal(m.manifold_node_apply_command(h, code, args.length), 1);
  }
  command(opcode, [count, 0.65]);
  const starts = [];
  for (let i = 0; i < count; ++i) {
    command(14, [i]);
    assert.equal(m.manifold_node_process(h, 1), 1);
    assert.equal(m.manifold_node_meter(h, 1), i);
    starts.push(Math.round(m.manifold_node_meter(h, 0) * nFrames - 1));
  }
  return starts;
}
for (const count of [3, 4]) {
  const peaks = [21 * 256 + 80, 72 * 256 + 180];
  report('slicer count=' + count, { peaks, auto: sliceStarts(count, 12, peaks),
    equal: sliceStarts(count, 13, peaks) });
}

// Check core and pack controls through the public Device graph path.
// A DC source through modulated-gain reports CV as audio at a known scale.
const { pathToFileURL } = await import('node:url');
const { createEffect, signalAnalysis, pitchDetector, constant, modulatedGain, envelopeControl } =
  await import(pathToFileURL('packages/manifold/index.js'));
const { renderDevice, analyzePitches } = await import(pathToFileURL('packages/manifold/headless.js'));
async function trace(primitive, config, port, scale, sr, input) {
  const fx = createEffect({ id: 'analysis-check', name: 'Analysis check' });
  const analyser = fx.add('analysis', primitive).configure(config);
  const dc = fx.add('dc', constant).configure({ value: 1 });
  const read = fx.add('read', modulatedGain).configure({ base: 0, depth: scale });
  fx.connect(fx.inputs.audio, analyser.inputs.audio);
  fx.connect(dc.outputs.out, read.inputs.audio);
  fx.connect(analyser.outputs[port], read.inputs.cv);
  fx.connect(read.outputs.out, fx.outputs.audio);
  const { outputs } = await renderDevice(fx, {
    input, sampleRate: sr, seconds: input[0].length / sr,
  });
  assert.ok(outputs[0].every(Number.isFinite));
  return outputs[0].map(x => x / scale);
}
function channels(sr, hz, phase = 1, duration = 0.25) {
  const a = Float32Array.from({ length: Math.round(duration * sr) }, (_, i) => sine(hz)(i / sr));
  return [a, a.map(x => x * phase)];
}
for (const sr of [48000, 96000]) {
  for (const hz of [55, 82.4, 110, 330]) {
    const input = channels(sr, hz);
    const y = await trace(signalAnalysis, { minPitchHz: 40 }, 'pitch', 0.001, sr, input);
    report('core ' + sr + '/' + hz, { first: y.findIndex(x => x > 0), lastHz: round(y.at(-1)) });
  }
}
for (const phase of [1, -1]) {
  const input = channels(rate, 330, phase);
  const last = {};
  for (const port of ['rms', 'peak', 'pitch', 'clarity']) {
    const y = await trace(signalAnalysis, {}, port, port === 'pitch' ? 0.001 : 1, rate, input);
    last[port] = round(y.at(-1));
  }
  const voiced = await trace(pitchDetector, { minHz: 40, glideMs: 0 }, 'gate', 1, rate, input);
  report('graph R sign=' + phase, { last, firstGate: voiced.findIndex(x => x > 0.5),
    offline: analyzePitches(input, rate).windows });
}
for (const phase of [1, 0]) {
  for (const mode of [0, 1]) {
    const y = await trace(envelopeControl, { mode, attackMs: 10, releaseMs: 10, highpassHz: 5 },
      'out', 1, rate, channels(rate, 1000, phase));
    report('envelope R scale=' + phase + ' mode=' + mode,
      { meanLast50ms: round(y.slice(-2400).reduce((a,b) => a + b) / 2400) });
  }
}

const repeated = channels(rate, 330, 1, 0.6);
for (const channel of repeated) channel.fill(0, 9600, 19200);
const { windows, pitchSequence } = analyzePitches(repeated, rate);
report('same pitch, silent middle', { hz: windows.map(w => w.hz), pitchSequence });

// Two short transients. Both occur in separate 128-frame blocks, one near
// the start, one near the end. Compare an authored detector's two readers.
const { cvCompare, cvMath, edgeDetector } = await import(pathToFileURL('packages/manifold/index.js'));
const impacts = [4096 + 15, 8192 + 125];
for (const sampleEdge of [true, false]) {
  const fx = createEffect({ id: 'attack-check', name: 'Attack check' });
  const fast = fx.add('fast', envelopeControl).configure({ attackMs: 0.1, releaseMs: 0.2 });
  const slow = fx.add('slow', envelopeControl).configure({ attackMs: 10, releaseMs: 40 });
  const diff = fx.add('difference', cvMath).configure({ operation: 1, constant: 0 });
  const hit = sampleEdge ?
    fx.add('edges', edgeDetector).configure({ threshold: 0.06, holdMs: 0 }) :
    fx.add('compare', cvCompare).configure({ direction: 0, threshold: 0.06, hysteresis: 0 });
  const dc = fx.add('dc', constant).configure({ value: 1 });
  const read = fx.add('read', modulatedGain).configure({ base: 0, depth: 1 });
  fx.connect(fx.inputs.audio, fast.inputs.audio);
  fx.connect(fx.inputs.audio, slow.inputs.audio);
  fx.connect(fast.outputs.out, diff.inputs.a);
  fx.connect(slow.outputs.out, diff.inputs.b);
  fx.connect(diff.outputs.out, hit.inputs.cv);
  fx.connect(dc.outputs.out, read.inputs.audio);
  fx.connect(sampleEdge ? hit.outputs.rise : hit.outputs.trig, read.inputs.cv);
  fx.connect(read.outputs.out, fx.outputs.audio);
  const x = new Float32Array(12000);
  for (const t of impacts) x[t] = 0.8;
  const { outputs: [y] } = await renderDevice(fx, { sampleRate: rate, input: [x, x], seconds: 0.25 });
  assert.ok(y.every(Number.isFinite));
  const runs = [];
  for (let i = 0; i < y.length; ++i) {
    if (y[i] <= 0.5) continue;
    if (i === 0 || y[i - 1] <= 0.5) runs.push({ start: i, frames: 0 });
    runs.at(-1).frames++;
  }
  report(sampleEdge ? 'edge-detector' : 'cv-compare', { impacts, runs });
}
