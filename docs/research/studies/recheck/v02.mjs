// Run from repo root with node <path>/v02.mjs. Node built-ins only.
// Diagnostic arrays stay in memory. No speech, music, models or exported audio.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { createHash } from 'node:crypto';
const file = name => readFileSync('packages/manifold/runtime/' + name + '.wasm');
const pack = file('packs/manifold-spectral');
const sha = b => createHash('sha256').update(b).digest('hex');
console.log({ node: process.version, spectral: sha(pack), core: sha(file('manifold')) });
const { instance } = await WebAssembly.instantiate(pack, {});
const m = instance.exports;
const id = new TextEncoder().encode('manifold/vocoder');
const rate = 48000, maxFrames = 256;
const view = (ptr, n) => {
  assert.ok(ptr > 0);
  return new Float32Array(m.memory.buffer, ptr, n);
};
const zeros = () => 0;
const sine = (hz, a = 0.2, sr = rate) => i => a * Math.sin(2 * Math.PI * i * hz / sr);
const bipolar = f => i => -f(i);
const centers = sr => Array.from({ length: 20 }, (_, i) =>
  90 * (Math.min(10000, sr * 0.42) / 90) ** (i / 19));
const db = (x, ref = 1) => 20 * Math.log10(x / ref);
const rms = (x, start = 0, end = x.length) => {
  let e = 0;
  for (let i = start; i < end; ++i) e += x[i] ** 2;
  return Math.sqrt(e / (end - start));
};
const peakDiff = (x, y, from = 0, to = x.length) => {
  let peak = 0;
  for (let i = from; i < to; ++i) peak = Math.max(peak, Math.abs(x[i] - y[i]));
  return peak;
};
const fmt = (...xs) => xs.map(x => Number(x.toPrecision(7)));
const names = ['shift', 'attack', 'release', 'bw', 'sib', 'level', 'mix'];
function render({ carrier = zeros, mod = zeros, sr = rate, frames = 14400,
  block = 128, p = {}, edits = [], report = false } = {}) {
  const ptr = m.manifold_node_buffer(id.length);
  new Uint8Array(m.memory.buffer, ptr, id.length).set(id);
  const h = m.manifold_node_create(ptr, id.length, 0, 0, sr, maxFrames);
  assert.ok(h > 0);
  const set = params => {
    for (const [key, value] of Object.entries(params)) {
      const n = names.indexOf(key);
      assert.ok(n >= 0);
      assert.equal(m.manifold_node_set_parameter(h, n, value), 1);
    }
  };
  if (report) console.log('defaults', fmt(...names.map((_, i) =>
    m.manifold_node_parameter_target(h, i))), 'latency', m.manifold_node_latency(h), 'tail', m.manifold_node_tail(h));
  set(p);
  m.manifold_node_reset(h);
  const out = [new Float32Array(frames), new Float32Array(frames)];
  let event = 0;
  for (let start = 0; start < frames;) {
    while (edits[event]?.[0] === start) set(edits[event++][1]);
    const n = Math.min(block, (edits[event]?.[0] ?? frames) - start);
    assert.ok(n > 0 && n <= maxFrames);
    for (let port = 0; port < 2; port++) {
      const src = port ? mod : carrier;
      for (let ch = 0; ch < 2; ch++) {
        const signal = Array.isArray(src) ? src[ch] : src;
        const input = view(m.manifold_node_input_ptr(h, port, ch), n);
        for (let i = 0; i < n; i++) input[i] = signal(start + i);
      }
    }
    assert.equal(m.manifold_node_process(h, n), 1);
    for (let ch = 0; ch < 2; ch++) {
      out[ch].set(view(m.manifold_node_output_ptr(h, 0, ch), n), start);
    }
    start += n;
  }
  m.manifold_node_destroy(h);
  assert.ok(out.every(x => x.every(Number.isFinite)));
  return out;
}
for (const sr of [44100,48000,96000,192000]) {
  const hi=sine(8000,.2,sr), tone=sine(1000,.2,sr);
  let cases=0, worst=0, wet=0, dryError=0, moving=0, first=0;
  for (const block of [1,31,128,255]) {
    for (const carrier of [tone,zeros]) {
      for (const mod of [hi,[hi,zeros],[zeros,hi]]) {
        const opts={sr,carrier,mod,block,frames:4096};
        const muted=render({...opts,p:{sib:1,level:0,mix:1}});
        for(const ch of muted)for(const y of ch)worst=Math.max(worst,Math.abs(y));
        const audible=render({...opts,p:{sib:1,level:1,mix:1}});
        const loud=rms(audible[0],2048);
        assert(loud>.003);
        wet=Math.max(wet,loud);
        cases++;
      }
    }
    const partial=render({sr,carrier:tone,mod:hi,block,frames:4096,p:{sib:1,level:0,mix:.5}});
    for(const ch of partial)ch.forEach((y,i)=>{dryError=Math.max(dryError,Math.abs(y-.5*tone(i)))});
    const tail=render({sr,carrier:tone,mod:hi,block,frames:4096+Math.ceil(sr*.16),p:{sib:1,level:1,mix:1},edits:[[4096,{level:0}]]});
    for(const ch of tail) {
      first=Math.max(first,rms(ch,4096,4096+128));
      moving=Math.max(moving,rms(ch,ch.length-128));
    }
  }
  console.log({sr,cases,worst,wet,dryError,first,moving});
  assert.equal(worst,0);
  assert(dryError<1e-7);
  assert(first>1e-3&&moving<1e-6);
}
console.log("PASS");
