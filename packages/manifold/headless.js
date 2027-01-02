// @ts-self-types="./headless.d.ts"
import { readFile } from 'node:fs/promises';
import { PORT_CATALOG } from './catalog.generated.js';
import { isDevice, lowerDevice } from './device.js';
import { GraphWorkspace, getPrimitive, resolveParameterValue } from './graph-workspace.js';
import { decodeSampleAsset } from './sample-assets.js';
import { packNodeConfig, resolvePackTypeId, resolveRequiredPackUrls } from './pack-manifest.js';
import {
  GRAPH_CMD,
  NODE_RESOURCE,
  applyProjectModulation,
  encodeModRouteCommand,
  exportNodeResource,
  instantiateManifoldEngine,
  sendNodeCommand,
  uploadNodeResource,
} from './wasm-bridge.js';

const KIND_CODES = Object.fromEntries(
  Object.entries(PORT_CATALOG).map(([id, spec]) => [id, spec.code]),
);
const DEFAULT_WASM_URL = new URL('./runtime/manifold.wasm', import.meta.url);
const BLOCK_FRAMES = 128;
const CAPACITY = 2048;

let cachedModule = null;
let cachedWasmKey = null;

async function readBinary(source) {
  if (source instanceof URL && source.protocol !== 'file:') {
    const res = await fetch(source);
    if (!res.ok) throw new Error(`Failed to fetch ${source}: HTTP ${res.status}`);
    return new Uint8Array(await res.arrayBuffer());
  }
  if (typeof source === 'string' && /^https?:\/\//i.test(source)) {
    const res = await fetch(source);
    if (!res.ok) throw new Error(`Failed to fetch ${source}: HTTP ${res.status}`);
    return new Uint8Array(await res.arrayBuffer());
  }
  return await readFile(source);
}

async function compileWasm(wasmUrl = DEFAULT_WASM_URL) {
  const key = String(wasmUrl);
  if (cachedModule && cachedWasmKey === key) return cachedModule;
  const bytes = await readBinary(wasmUrl);
  cachedModule = await WebAssembly.compile(bytes);
  cachedWasmKey = key;
  return cachedModule;
}

/** Generate a built-in stereo test signal (planar [left, right] Float32Arrays). */
export function generateTestInput(kind = 'chord', frames = 48000, sampleRate = 48000) {
  const left = new Float32Array(frames);
  const right = new Float32Array(frames);
  if (kind === 'silence') return [left, right];
  if (kind === 'impulse') {
    if (frames > 0) {
      left[0] = 0.9;
      right[0] = 0.9;
    }
    return [left, right];
  }
  if (kind === 'sine') {
    for (let i = 0; i < frames; i++) {
      const v = 0.35 * Math.sin((2 * Math.PI * 220 * i) / sampleRate);
      left[i] = v;
      right[i] = v;
    }
    return [left, right];
  }
  if (kind === 'saw') {
    for (let i = 0; i < frames; i++) {
      const phL = ((110 * i) / sampleRate) % 1;
      const phR = ((110.4 * i) / sampleRate) % 1;
      left[i] = (phL * 2 - 1) * 0.25;
      right[i] = (phR * 2 - 1) * 0.25;
    }
    return [left, right];
  }
  if (kind === 'noise') {
    // Deterministic PRNG so headless A/B comparisons are exact and reproducible.
    let s1 = 0x12345678;
    let s2 = 0x9abcdef1;
    const next = (s) => {
      s ^= s << 13;
      s ^= s >>> 17;
      s ^= s << 5;
      return s >>> 0;
    };
    for (let i = 0; i < frames; i++) {
      s1 = next(s1);
      s2 = next(s2);
      left[i] = ((s1 / 0xffffffff) * 2 - 1) * 0.25;
      right[i] = ((s2 / 0xffffffff) * 2 - 1) * 0.25;
    }
    return [left, right];
  }
  if (kind === 'chord') {
    // Rich detuned C-minor saw triad (C2, G2, Eb3, Bb3) — exercises filter, drive, and stereo width.
    const freqsL = [65.41, 98.0, 155.56, 233.08];
    const freqsR = [65.58, 97.72, 156.02, 232.45];
    for (let i = 0; i < frames; i++) {
      const t = i / sampleRate;
      const env = Math.min(1, t / 0.015) * (0.65 + 0.35 * Math.sin(2 * Math.PI * 2 * t));
      let l = 0;
      let r = 0;
      for (let v = 0; v < freqsL.length; v++) {
        l += (((freqsL[v] * t) % 1) * 2 - 1) * 0.12;
        r += (((freqsR[v] * t) % 1) * 2 - 1) * 0.12;
      }
      left[i] = l * env;
      right[i] = r * env;
    }
    return [left, right];
  }
  throw new RangeError(
    `Unknown test input "${kind}". Expected chord, saw, sine, noise, impulse, or silence.`,
  );
}

/** Encode planar Float32Array channels as a standard 16-bit PCM WAV Buffer. */
export function encodeWav(channels, sampleRate = 48000) {
  const numChannels = channels.length;
  const frames = channels[0]?.length ?? 0;
  const dataBytes = frames * numChannels * 2;
  const buf = Buffer.alloc(44 + dataBytes);
  buf.write('RIFF', 0);
  buf.writeUInt32LE(36 + dataBytes, 4);
  buf.write('WAVE', 8);
  buf.write('fmt ', 12);
  buf.writeUInt32LE(16, 16);
  buf.writeUInt16LE(1, 20); // PCM
  buf.writeUInt16LE(numChannels, 22);
  buf.writeUInt32LE(sampleRate, 24);
  buf.writeUInt32LE(sampleRate * numChannels * 2, 28);
  buf.writeUInt16LE(numChannels * 2, 32);
  buf.writeUInt16LE(16, 34);
  buf.write('data', 36);
  buf.writeUInt32LE(dataBytes, 40);
  let offset = 44;
  for (let frame = 0; frame < frames; frame++) {
    for (let ch = 0; ch < numChannels; ch++) {
      const s = Math.max(-1, Math.min(1, channels[ch][frame] || 0));
      buf.writeInt16LE(Math.round(s * 32767), offset);
      offset += 2;
    }
  }
  return buf;
}

/** Decode a 16/24-bit PCM or 32-bit float WAV Buffer into planar Float32Array channels. */
export function decodeWav(buffer) {
  const view = new DataView(buffer.buffer, buffer.byteOffset, buffer.byteLength);
  const tag = (o) =>
    String.fromCharCode(
      view.getUint8(o),
      view.getUint8(o + 1),
      view.getUint8(o + 2),
      view.getUint8(o + 3),
    );
  if (buffer.byteLength < 44 || tag(0) !== 'RIFF' || tag(8) !== 'WAVE') {
    throw new Error('Expected a RIFF/WAVE audio file');
  }
  let audioFormat = 0;
  let numChannels = 0;
  let sampleRate = 48000;
  let bitsPerSample = 0;
  let dataOffset = -1;
  let dataSize = 0;
  let pos = 12;
  while (pos + 8 <= buffer.byteLength) {
    const id = tag(pos);
    const size = view.getUint32(pos + 4, true);
    if (id === 'fmt ') {
      if (size < 16 || pos + 8 + size > buffer.byteLength)
        throw new Error('Malformed WAV fmt chunk');
      audioFormat = view.getUint16(pos + 8, true);
      // WAVE_FORMAT_EXTENSIBLE carries the actual PCM / float tag in the subtype GUID.
      if (audioFormat === 0xfffe) {
        const guid = pos + 32;
        const suffix = [0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113];
        if (
          size < 40 ||
          view.getUint16(pos + 24, true) < 22 ||
          !suffix.every((byte, i) => view.getUint8(guid + 4 + i) === byte)
        ) {
          throw new Error('Unsupported WAV extensible subtype');
        }
        audioFormat = view.getUint32(guid, true);
      }
      numChannels = view.getUint16(pos + 10, true);
      sampleRate = view.getUint32(pos + 12, true);
      bitsPerSample = view.getUint16(pos + 22, true);
    } else if (id === 'data') {
      dataOffset = pos + 8;
      dataSize = Math.min(size, buffer.byteLength - dataOffset);
      break;
    }
    pos += 8 + size + (size & 1);
  }
  if (dataOffset < 0 || numChannels < 1)
    throw new Error('Malformed WAV file: missing fmt/data chunks');
  const pcm = audioFormat === 1 && (bitsPerSample === 16 || bitsPerSample === 24);
  if (!pcm && !(audioFormat === 3 && bitsPerSample === 32)) {
    throw new Error(`Unsupported WAV format=${audioFormat} bits=${bitsPerSample}`);
  }
  const bytesPerSample = bitsPerSample / 8;
  const frames = Math.floor(dataSize / (numChannels * bytesPerSample));
  const channels = Array.from({ length: numChannels }, () => new Float32Array(frames));
  let ptr = dataOffset;
  for (let f = 0; f < frames; f++) {
    for (let c = 0; c < numChannels; c++) {
      if (audioFormat === 1 && bitsPerSample === 16) {
        channels[c][f] = view.getInt16(ptr, true) / 32768;
      } else if (audioFormat === 1 && bitsPerSample === 24) {
        const raw =
          view.getUint8(ptr) | (view.getUint8(ptr + 1) << 8) | (view.getInt8(ptr + 2) << 16);
        channels[c][f] = raw / 8388608;
      } else {
        channels[c][f] = view.getFloat32(ptr, true);
      }
      ptr += bytesPerSample;
    }
  }
  return { sampleRate, channels };
}

const toDb = (linear) => (linear > 1e-12 ? +(20 * Math.log10(linear)).toFixed(2) : -Infinity);

/** Compute calibrated DSP health and level metrics on planar Float32Array channels (or a `decodeWav` result). */
export function analyzeAudio(channelsOrDecoded, sampleRate = 48000) {
  let channels = channelsOrDecoded;
  if (
    channelsOrDecoded &&
    !Array.isArray(channelsOrDecoded) &&
    Array.isArray(channelsOrDecoded.channels)
  ) {
    channels = channelsOrDecoded.channels;
    if (Number.isFinite(channelsOrDecoded.sampleRate) && arguments.length < 2) {
      sampleRate = channelsOrDecoded.sampleRate;
    }
  }
  const numChannels = channels.length;
  const frames = channels[0]?.length ?? 0;
  let sumSq = 0;
  let peak = 0;
  let sum = 0;
  let nanCount = 0;
  let infCount = 0;
  let clippingSamples = 0;
  let zeroCrossings = 0;
  const totalSamples = frames * numChannels;
  const perChannel = channels.map((ch) => {
    let cSq = 0;
    let cPeak = 0;
    let cSum = 0;
    let prev = 0;
    for (let i = 0; i < frames; i++) {
      const v = ch[i];
      if (Number.isNaN(v)) {
        nanCount++;
        continue;
      }
      if (!Number.isFinite(v)) {
        infCount++;
        continue;
      }
      const a = Math.abs(v);
      if (a >= 0.999) clippingSamples++;
      if (a > cPeak) cPeak = a;
      cSq += v * v;
      cSum += v;
      if (i > 0 && ((prev < 0 && v >= 0) || (prev >= 0 && v < 0))) zeroCrossings++;
      prev = v;
    }
    sumSq += cSq;
    if (cPeak > peak) peak = cPeak;
    sum += cSum;
    const cRms = frames > 0 ? Math.sqrt(cSq / frames) : 0;
    return {
      rms: +cRms.toFixed(6),
      rmsDb: toDb(cRms),
      peak: +cPeak.toFixed(6),
      peakDb: toDb(cPeak),
    };
  });

  let stereoCorrelation = null;
  if (numChannels >= 2 && frames > 0) {
    let dot = 0;
    let sqL = 0;
    let sqR = 0;
    const l = channels[0];
    const r = channels[1];
    for (let i = 0; i < frames; i++) {
      const a = Number.isFinite(l[i]) ? l[i] : 0;
      const b = Number.isFinite(r[i]) ? r[i] : 0;
      dot += a * b;
      sqL += a * a;
      sqR += b * b;
    }
    const denom = Math.sqrt(sqL * sqR);
    stereoCorrelation = denom > 1e-12 ? +(dot / denom).toFixed(4) : 1;
  }

  const rms = totalSamples > 0 ? Math.sqrt(sumSq / totalSamples) : 0;
  const dcOffset = totalSamples > 0 ? sum / totalSamples : 0;
  const durationSeconds = frames / sampleRate;
  const zeroCrossingHz =
    durationSeconds > 0 && numChannels > 0
      ? +(zeroCrossings / numChannels / (2 * durationSeconds)).toFixed(1)
      : 0;

  return {
    sampleRate,
    channels: numChannels,
    frames,
    durationSeconds: +durationSeconds.toFixed(4),
    rms: +rms.toFixed(6),
    rmsDb: toDb(rms),
    peak: +peak.toFixed(6),
    peakDb: toDb(peak),
    dcOffset: +dcOffset.toFixed(6),
    nanCount,
    infCount,
    clippingSamples,
    silent: peak < 1e-6,
    stereoCorrelation,
    zeroCrossingHz,
    perChannel,
  };
}

const NOTE_NAMES = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];
const midiToName = (midi) => `${NOTE_NAMES[((midi % 12) + 12) % 12]}${Math.floor(midi / 12) - 1}`;

/** Estimate windowed dominant pitches via normalized autocorrelation (useful for verifying arps, scales, and tuning). */
export function analyzePitches(
  channels,
  sampleRate = 48000,
  { windowMs = 200, minHz = 55, maxHz = 2000, minRmsDb = -50, minClarity = 0.35 } = {},
) {
  const numChannels = channels.length;
  const frames = channels[0]?.length ?? 0;
  const mono = new Float32Array(frames);
  if (numChannels > 0) {
    const inv = 1 / numChannels;
    for (let c = 0; c < numChannels; c++) {
      const ch = channels[c];
      for (let i = 0; i < frames; i++) mono[i] += (ch[i] || 0) * inv;
    }
  }
  const winFrames = Math.max(512, Math.round((windowMs / 1000) * sampleRate));
  const minLag = Math.max(2, Math.floor(sampleRate / maxHz));
  const maxLag = Math.min(Math.floor(winFrames / 2), Math.ceil(sampleRate / minHz));
  const windows = [];

  for (let start = 0; start + winFrames <= frames; start += winFrames) {
    let mean = 0;
    for (let i = 0; i < winFrames; i++) mean += mono[start + i];
    mean /= winFrames;
    let energy = 0;
    for (let i = 0; i < winFrames; i++) {
      const v = mono[start + i] - mean;
      energy += v * v;
    }
    const rms = Math.sqrt(energy / winFrames);
    const rmsDb = toDb(rms);
    if (rmsDb < minRmsDb || energy < 1e-10) {
      windows.push({
        startSec: +(start / sampleRate).toFixed(3),
        hz: null,
        midi: null,
        note: null,
        clarity: 0,
        rmsDb,
      });
      continue;
    }

    // Normalized autocorrelation across lags; pick first clear peak >= 0.85 * globalMax to avoid subharmonic octave errors.
    const acf = new Float32Array(maxLag + 1);
    let globalMax = 0;
    for (let lag = minLag; lag <= maxLag; lag++) {
      let num = 0;
      let denA = 0;
      let denB = 0;
      const limit = winFrames - lag;
      for (let i = 0; i < limit; i++) {
        const a = mono[start + i] - mean;
        const b = mono[start + i + lag] - mean;
        num += a * b;
        denA += a * a;
        denB += b * b;
      }
      const denom = Math.sqrt(denA * denB);
      const r = denom > 1e-12 ? num / denom : 0;
      acf[lag] = r;
      if (r > globalMax) globalMax = r;
    }

    let bestLag = -1;
    let bestVal = 0;
    const threshold = Math.max(minClarity, globalMax * 0.85);
    for (let lag = minLag + 1; lag < maxLag; lag++) {
      if (acf[lag] >= threshold && acf[lag] >= acf[lag - 1] && acf[lag] >= acf[lag + 1]) {
        bestLag = lag;
        bestVal = acf[lag];
        break;
      }
    }
    if (bestLag < 0 && globalMax >= minClarity) {
      for (let lag = minLag; lag <= maxLag; lag++) {
        if (acf[lag] === globalMax) {
          bestLag = lag;
          bestVal = globalMax;
          break;
        }
      }
    }

    if (bestLag > 0) {
      // Parabolic interpolation around bestLag for sub-sample frequency accuracy
      const y0 = acf[bestLag - 1] ?? bestVal;
      const y1 = bestVal;
      const y2 = acf[bestLag + 1] ?? bestVal;
      const denom = y0 - 2 * y1 + y2;
      const shift =
        Math.abs(denom) > 1e-12 ? Math.max(-0.5, Math.min(0.5, (0.5 * (y0 - y2)) / denom)) : 0;
      const hz = sampleRate / (bestLag + shift);
      const midi = Math.round(69 + 12 * Math.log2(hz / 440));
      windows.push({
        startSec: +(start / sampleRate).toFixed(3),
        hz: +hz.toFixed(1),
        midi,
        note: midiToName(midi),
        clarity: +bestVal.toFixed(3),
        rmsDb,
      });
    } else {
      windows.push({
        startSec: +(start / sampleRate).toFixed(3),
        hz: null,
        midi: null,
        note: null,
        clarity: +globalMax.toFixed(3),
        rmsDb,
      });
    }
  }

  const voiced = windows.filter((w) => w.midi !== null);
  const pitchSequence = [];
  for (const w of voiced) {
    if (pitchSequence.at(-1) !== w.midi) pitchSequence.push(w.midi);
  }
  const uniqueMidi = [...new Set(voiced.map((w) => w.midi))].sort((a, b) => a - b);
  return {
    windowMs,
    windows,
    pitchSequence,
    noteSequence: pitchSequence.map(midiToName),
    uniqueMidi,
    uniqueNotes: uniqueMidi.map(midiToName),
  };
}

/** Quantify audible difference between two rendered takes (same length & channel count). */
export function compareAudio(channelsA, channelsB, sampleRate = 48000) {
  const statsA = analyzeAudio(channelsA, sampleRate);
  const statsB = analyzeAudio(channelsB, sampleRate);
  const numChannels = Math.min(channelsA.length, channelsB.length);
  const frames = Math.min(channelsA[0]?.length ?? 0, channelsB[0]?.length ?? 0);
  let diffSq = 0;
  let maxAbsDiff = 0;
  for (let c = 0; c < numChannels; c++) {
    const a = channelsA[c];
    const b = channelsB[c];
    for (let i = 0; i < frames; i++) {
      const d = Math.abs((b[i] || 0) - (a[i] || 0));
      if (d > maxAbsDiff) maxAbsDiff = d;
      diffSq += d * d;
    }
  }
  const diffRms = frames * numChannels > 0 ? Math.sqrt(diffSq / (frames * numChannels)) : 0;
  return {
    diffRms: +diffRms.toFixed(6),
    diffRmsDb: toDb(diffRms),
    maxAbsDiff: +maxAbsDiff.toFixed(6),
    rmsDeltaDb:
      Number.isFinite(statsA.rmsDb) && Number.isFinite(statsB.rmsDb)
        ? +(statsB.rmsDb - statsA.rmsDb).toFixed(2)
        : null,
    peakDeltaDb:
      Number.isFinite(statsA.peakDb) && Number.isFinite(statsB.peakDb)
        ? +(statsB.peakDb - statsA.peakDb).toFixed(2)
        : null,
    zeroCrossingDeltaHz: +(statsB.zeroCrossingHz - statsA.zeroCrossingHz).toFixed(1),
    audibleDifference: diffRms > 1e-4,
    a: statsA,
    b: statsB,
  };
}

/**
 * Render a Manifold Device (or project JSON) headlessly through real manifold.wasm in Node.
 */
export async function renderDevice(
  deviceOrProject,
  {
    sampleRate = 48000,
    seconds = 1.5,
    input = 'chord',
    preset = null,
    controls = {},
    automation,
    commands,
    notes = automation === undefined && commands === undefined ? null : [],
    velocityMode = 'auto',
    compensateLatency = false,
    tempoBpm,
    transport,
    wasmUrl = DEFAULT_WASM_URL,
    modules = [],
  } = {},
) {
  if (!Number.isFinite(sampleRate) || sampleRate <= 0) {
    throw new RangeError(`sampleRate must be a positive finite number, got ${sampleRate}`);
  }
  if (!Number.isFinite(seconds) || seconds <= 0) {
    throw new RangeError(`seconds must be a positive finite number, got ${seconds}`);
  }
  if (notes != null && !Array.isArray(notes)) {
    throw new TypeError('Expected notes to be an array');
  }
  if (velocityMode !== 'auto' && velocityMode !== 'midi' && velocityMode !== 'normalized') {
    throw new RangeError(
      `velocityMode must be 'auto', 'midi', or 'normalized', got ${String(velocityMode)}`,
    );
  }
  if (typeof compensateLatency !== 'boolean') {
    throw new TypeError('Expected compensateLatency to be a boolean');
  }
  const lowered = isDevice(deviceOrProject) ? lowerDevice(deviceOrProject) : null;
  const project = lowered
    ? lowered.project
    : GraphWorkspace.fromProject(deviceOrProject).toProject();

  const loadedModules = [];
  for (const packUrl of resolveRequiredPackUrls(project.signal)) {
    loadedModules.push(await readBinary(packUrl));
  }
  for (const mod of modules ?? []) {
    if (
      mod instanceof WebAssembly.Module ||
      mod instanceof Uint8Array ||
      mod instanceof ArrayBuffer ||
      ArrayBuffer.isView(mod)
    ) {
      loadedModules.push(mod);
    } else {
      loadedModules.push(await readBinary(mod));
    }
  }

  const coreModule = await compileWasm(wasmUrl);
  const { engine, bridge } = await instantiateManifoldEngine(coreModule, loadedModules);
  if (engine.manifold_version() !== 5) throw new Error('Incompatible manifold.wasm ABI version');

  const graph = project.signal;
  if (engine.manifold_graph_begin(graph.nodes.length, graph.connections.length) !== 1) {
    throw new Error('Graph too large for Wasm runtime');
  }
  engine.manifold_graph_patchable(1);
  for (const node of graph.nodes) {
    const code = KIND_CODES[node.type];
    const packType = resolvePackTypeId(node.type);
    if (node.customSpec || (code === undefined && bridge.hasExternalType(node.type))) {
      if (!bridge.addCustomNode(node.id, node.type, node.config ?? {})) {
        throw new Error(
          `Custom node "${node.type}" is not loaded; pass its .wasm module via { modules: [...] } or --module <path.wasm>`,
        );
      }
    } else if (packType && bridge.hasExternalType(packType)) {
      if (!bridge.addCustomNode(node.id, packType, packNodeConfig(node, graph.initialParameters))) {
        throw new Error(`Failed to instantiate pack node ${node.id} (${packType})`);
      }
    } else if (
      code === undefined ||
      engine.manifold_graph_node(node.id, code, node.a ?? 0, node.b ?? 0) !== 1
    ) {
      throw new Error(`Invalid graph node ${node.id} (${node.type})`);
    }
  }
  for (const edge of graph.connections) {
    if (
      engine.manifold_graph_edge_ports(edge.from, edge.outputPort ?? 0, edge.to, edge.inputPort) !==
      1
    ) {
      throw new Error(`Invalid graph connection ${edge.from} -> ${edge.to}`);
    }
  }

  const io = graph.io ?? null;
  if (io) {
    const ioBytes = new TextEncoder().encode(JSON.stringify(io));
    if (engine.manifold_graph_io_begin(ioBytes.length) !== 1)
      throw new Error('Invalid graph I/O layout');
    const ioPtr = engine.manifold_graph_io_ptr();
    new Uint8Array(engine.memory.buffer, ioPtr, ioBytes.length).set(ioBytes);
    if (engine.manifold_graph_io_commit() !== 1) throw new Error('Invalid graph I/O layout');
  }

  const postPrepare = [];
  for (const param of graph.initialParameters ?? []) {
    if (engine.manifold_graph_initial_parameter(param.nodeId, param.id, param.value) !== 1) {
      postPrepare.push(param);
    }
  }
  if (project.modulation) {
    applyProjectModulation(engine, project.modulation);
  }
  if (engine.manifold_prepare(sampleRate, CAPACITY) !== 1)
    throw new Error('Wasm graph preparation failed');
  if (graph.idleSleep && typeof engine.manifold_set_idle_sleep === 'function') {
    engine.manifold_set_idle_sleep(1);
  }
  for (const param of postPrepare) {
    if (engine.manifold_set_node_parameter(param.nodeId, param.id, param.value) !== 1) {
      throw new Error(`Failed to set parameter ${param.nodeId}/${param.id}`);
    }
  }
  if (engine.manifold_graph_reset_processing() !== 1) throw new Error('Graph state reset failed');

  for (const asset of (project.assets ?? []).map(decodeSampleAsset)) {
    const ok = uploadNodeResource(engine, asset.nodeId, {
      slot: 0,
      kind: NODE_RESOURCE.STEREO_PCM,
      meta: [asset.sourceRate],
      data: asset.stereo,
    });
    if (!ok) throw new Error(`Sample asset loading failed for node ${asset.nodeId}`);
  }
  for (const binding of project.sampleBindings ?? []) {
    const probe = exportNodeResource(engine, binding.sourceNodeId, {
      slot: 0,
      kind: NODE_RESOURCE.STEREO_PCM,
    });
    if (!probe || probe.dataLen === 0) {
      throw new Error(`Sample binding failed (${binding.sourceNodeId} -> ${binding.nodeId})`);
    }
    const exported = exportNodeResource(engine, binding.sourceNodeId, {
      slot: 0,
      kind: NODE_RESOURCE.STEREO_PCM,
      offset: 0,
      maxMeta: probe.metaLen,
      maxData: probe.dataLen,
    });
    if (
      !exported ||
      !uploadNodeResource(engine, binding.nodeId, {
        slot: 0,
        kind: NODE_RESOURCE.STEREO_PCM,
        meta: exported.meta,
        data: exported.data,
      })
    ) {
      throw new Error(`Sample binding failed (${binding.sourceNodeId} -> ${binding.nodeId})`);
    }
  }
  for (const target of project.targets ?? []) {
    const ok = uploadNodeResource(engine, target.nodeId, {
      slot: target.target ?? 0,
      kind: NODE_RESOURCE.PARTIAL_SET,
      meta: [target.fundamental],
      data: target.values,
    });
    if (!ok) throw new Error(`Partial set loading failed for node ${target.nodeId}`);
  }
  for (const res of project.nodeResources ?? []) {
    const ok = uploadNodeResource(engine, res.nodeId, {
      slot: res.slot ?? 0,
      kind: res.kind,
      meta: res.meta ?? [],
      data: res.data,
    });
    if (!ok) throw new Error(`Node resource loading failed for node ${res.nodeId}`);
  }

  // Apply optional preset first, then requested control overrides by name ('cutoff')
  // or path ('/cutoff'), accepting numbers, booleans, and discrete choice names.
  let mergedControls = { ...(controls ?? {}) };
  let presetModRoutes = null;
  if (preset != null) {
    const presets = project.presets ?? [];
    const lower = String(preset).trim().toLowerCase();
    const found =
      presets.find((p) => p.name === preset) ?? presets.find((p) => p.name.toLowerCase() === lower);
    if (!found) {
      const available = presets.map((p) => p.name).join(', ') || 'none';
      throw new RangeError(`Unknown preset "${preset}". Available presets: ${available}`);
    }
    mergedControls = { ...found.values, ...mergedControls };
    if (Array.isArray(found.modRoutes)) {
      presetModRoutes = found.modRoutes;
    }
  }
  const appliedControls = {};
  function resolveControl(key, rawValue) {
    if (typeof key !== 'string' || !key) throw new TypeError('Expected a control name');
    const path = key.startsWith('/') ? key : `/${key}`;
    const endpoint = (project.endpoints ?? []).find((e) => e.path === path);
    if (!endpoint) {
      const available =
        (project.endpoints ?? []).map((e) => e.path.replace(/^\//, '')).join(', ') || 'none';
      throw new RangeError(`Unknown control "${key}". Available controls: ${available}`);
    }
    const node = (project.signal?.nodes ?? []).find((n) => n.id === endpoint.nodeId);
    const paramMeta = node
      ? getPrimitive(node.type)?.parameters?.find((p) => p.id === endpoint.id)
      : null;
    const findViewParam = (nodes) => {
      for (const v of nodes ?? []) {
        if (!v) continue;
        if (v.type === 'parameter' && v.path === path) return v;
        if (Array.isArray(v.children)) {
          const hit = findViewParam(v.children);
          if (hit) return hit;
        }
        if (Array.isArray(v.tabs)) {
          for (const tab of v.tabs) {
            const hit = findViewParam(tab?.children);
            if (hit) return hit;
          }
        }
      }
      return null;
    };
    const viewMeta = findViewParam(lowered?.view);
    const desc = {
      min: endpoint.min,
      max: endpoint.max,
      discrete: paramMeta?.discrete ?? viewMeta?.discrete ?? false,
      choices: paramMeta?.choices ?? viewMeta?.choices,
      choiceValues: paramMeta?.choiceValues ?? viewMeta?.choiceValues,
    };
    const value = resolveParameterValue(desc, rawValue, `Control "${key}"`);
    if (!Number.isFinite(value) || !(value >= endpoint.min && value <= endpoint.max)) {
      throw new RangeError(
        `Control "${key}" value ${value} is outside [${endpoint.min}, ${endpoint.max}]`,
      );
    }
    return { endpoint, path, value };
  }
  function applyControl({ endpoint, path, value }) {
    if (engine.manifold_set_node_parameter(endpoint.nodeId, endpoint.id, value) !== 1) {
      throw new Error(`Rust engine rejected control "${path}" = ${value}`);
    }
    appliedControls[path] = value;
  }

  for (const [key, value] of Object.entries(mergedControls)) {
    applyControl(resolveControl(key, value));
  }
  if (presetModRoutes !== null) {
    sendNodeCommand(engine, 0, GRAPH_CMD.MOD_CLEAR_ROUTES, []);
    for (let i = 0; i < presetModRoutes.length; i++) {
      const args = encodeModRouteCommand(presetModRoutes[i], i);
      if (!sendNodeCommand(engine, 0, GRAPH_CMD.MOD_SET_ROUTE, args)) {
        throw new Error(`Rust engine rejected preset modulation route ${i}`);
      }
    }
  }

  const totalFrames = Math.max(BLOCK_FRAMES, Math.round(seconds * sampleRate));
  if (automation !== undefined && !Array.isArray(automation))
    throw new TypeError('Expected an automation array');
  const changes = (automation ?? [])
    .map((event, i) => {
      const { time, control, value } = event ?? {};
      if (!Number.isFinite(time) || time < 0) {
        throw new RangeError(`automation[${i}].time must be finite, non-negative seconds`);
      }
      return { frame: Math.round(time * sampleRate), ...resolveControl(control, value) };
    })
    .filter((event) => event.frame < totalFrames)
    .sort((a, b) => a.frame - b.frame);

  if (commands !== undefined && !Array.isArray(commands)) {
    throw new TypeError('Expected a commands array');
  }
  const resolveCommandNodeId = (target, index) => {
    if (typeof target === 'number') {
      if (!Number.isInteger(target) || target < 0) {
        throw new RangeError(
          `commands[${index}].node must be a non-negative integer, got ${target}`,
        );
      }
      return target;
    }
    if (typeof target === 'string') {
      const trimmed = target.trim();
      if (trimmed === 'graph' || trimmed === '0') return 0;
      const normalizedPath = trimmed.startsWith('/') ? trimmed : `/${trimmed}`;
      const instances = project.instances ?? graph.instances ?? [];
      const inst = instances.find(
        (entry) =>
          entry &&
          (entry.path === trimmed ||
            entry.path === normalizedPath ||
            entry.path.endsWith(`/processors/${trimmed}`)),
      );
      if (inst && Number.isInteger(inst.nodeId)) return inst.nodeId;
      const found = (graph.nodes ?? []).find(
        (n) =>
          String(n.id) === trimmed ||
          n.label === trimmed ||
          n.name === trimmed ||
          n.type === trimmed,
      );
      if (found) return found.id;
      throw new RangeError(`commands[${index}].node "${target}" did not match any graph node`);
    }
    throw new TypeError(`commands[${index}].node must be a node ID or name`);
  };
  const scheduledCommands = (commands ?? [])
    .map((event, i) => {
      if (!event || typeof event !== 'object') {
        throw new TypeError(`commands[${i}] must be an object`);
      }
      const { time, sample, node, opcode, args = [] } = event;
      let frame;
      if (sample !== undefined) {
        if (!Number.isInteger(sample) || sample < 0) {
          throw new RangeError(
            `commands[${i}].sample must be a non-negative integer, got ${sample}`,
          );
        }
        frame = sample;
      } else {
        const t = time ?? 0;
        if (!Number.isFinite(t) || t < 0) {
          throw new RangeError(
            `commands[${i}].time must be finite, non-negative seconds, got ${t}`,
          );
        }
        frame = Math.round(t * sampleRate);
      }
      if (!Number.isInteger(opcode) || opcode < 0) {
        throw new RangeError(`commands[${i}].opcode must be a non-negative integer, got ${opcode}`);
      }
      if (!Array.isArray(args) || !args.every((v) => typeof v === 'number' && Number.isFinite(v))) {
        throw new TypeError(`commands[${i}].args must be an array of finite numbers`);
      }
      return {
        frame,
        nodeId: resolveCommandNodeId(node, i),
        opcode,
        args,
        order: i,
      };
    })
    .filter((event) => event.frame < totalFrames)
    .sort((a, b) => a.frame - b.frame || a.order - b.order);
  const inputChannels = io ? io.inputs.reduce((sum, b) => sum + b.channels, 0) : 4;
  const outputChannels = io
    ? Math.max(
        2,
        io.outputs.reduce((sum, b) => sum + b.channels, 0),
      )
    : 2;
  const declaredOutCount = io ? io.outputs.reduce((sum, b) => sum + b.channels, 0) : 2;

  let sourceChannels;
  if (Array.isArray(input)) {
    sourceChannels = input;
  } else if (inputChannels === 0) {
    sourceChannels = [];
  } else {
    sourceChannels = generateTestInput(input, totalFrames, sampleRate);
  }

  // Schedule MIDI events if the graph has a midi-input node.
  const midiNode = graph.nodes.find((n) => n.type === 'midi-input');
  const events = [];
  const validateSchedule = (schedule) => {
    const maxVelocity = velocityMode === 'normalized' ? 1 : 127;
    for (let i = 0; i < schedule.length; i++) {
      const item = schedule[i];
      if (!item || typeof item !== 'object') {
        throw new TypeError(`notes[${i}] must be an object`);
      }
      const note = item.note;
      const velocity = item.velocity ?? (velocityMode === 'normalized' ? 100 / 127 : 100);
      const channel = item.channel ?? 0;
      const start = item.start ?? 0;
      const duration = item.duration ?? 0.5;
      if (!Number.isInteger(note) || note < 0 || note > 127) {
        throw new RangeError(`notes[${i}].note must be an integer in [0, 127], got ${note}`);
      }
      if (velocityMode === 'midi') {
        if (!Number.isInteger(velocity) || velocity < 0 || velocity > 127) {
          throw new RangeError(
            `notes[${i}].velocity must be an integer in [0, 127] under velocityMode 'midi', got ${velocity}`,
          );
        }
      } else if (!Number.isFinite(velocity) || !(velocity >= 0 && velocity <= maxVelocity)) {
        throw new RangeError(
          `notes[${i}].velocity must be a finite number in [0, ${maxVelocity}], got ${velocity}`,
        );
      }
      if (!Number.isInteger(channel) || channel < 0 || channel > 15) {
        throw new RangeError(`notes[${i}].channel must be an integer in [0, 15], got ${channel}`);
      }
      if (!Number.isFinite(start) || start < 0) {
        throw new RangeError(
          `notes[${i}].start must be a finite non-negative number, got ${start}`,
        );
      }
      if (!Number.isFinite(duration) || duration <= 0) {
        throw new RangeError(
          `notes[${i}].duration must be a positive finite number, got ${duration}`,
        );
      }
    }
  };
  if (notes != null) {
    validateSchedule(notes);
  }
  if (midiNode) {
    const defaultDemoScale = velocityMode === 'normalized' ? 1 / 127 : 1;
    const schedule = notes ?? [
      {
        note: 60,
        velocity: 100 * defaultDemoScale,
        start: 0.02,
        duration: Math.min(0.6, seconds * 0.45),
      },
      {
        note: 63,
        velocity: 92 * defaultDemoScale,
        start: 0.02,
        duration: Math.min(0.6, seconds * 0.45),
      },
      {
        note: 67,
        velocity: 96 * defaultDemoScale,
        start: 0.02,
        duration: Math.min(0.6, seconds * 0.45),
      },
    ];
    for (const item of schedule) {
      const start = item.start ?? 0;
      const duration = item.duration ?? 0.5;
      const channel = item.channel ?? 0;
      const rawVelocity = item.velocity ?? (velocityMode === 'normalized' ? 100 / 127 : 100);
      let velocity;
      if (rawVelocity === 0) {
        velocity = 0;
      } else if (velocityMode === 'normalized') {
        velocity = Math.max(1, Math.min(127, Math.round(rawVelocity * 127)));
      } else if (velocityMode === 'midi') {
        velocity = Math.max(0, Math.min(127, Math.round(rawVelocity)));
      } else if (rawVelocity > 0 && rawVelocity < 1) {
        // Strict per-event normalized fraction (0, 1): never depends on sibling notes.
        velocity = Math.max(1, Math.min(127, Math.round(rawVelocity * 127)));
      } else {
        velocity = Math.max(1, Math.min(127, Math.round(rawVelocity)));
      }
      const onFrame = Math.max(0, Math.round(start * sampleRate));
      if (onFrame >= totalFrames) continue;
      const offFrame = Math.round((start + duration) * sampleRate);
      events.push({
        frame: onFrame,
        nodeId: midiNode.id,
        kind: 0,
        channel,
        note: item.note,
        velocity,
      });
      if (offFrame < totalFrames) {
        events.push({
          frame: offFrame,
          nodeId: midiNode.id,
          kind: 1,
          channel,
          note: item.note,
          velocity: 0,
        });
      }
    }
    events.sort((a, b) => a.frame - b.frame);
  }

  const inputView = new Float32Array(
    engine.memory.buffer,
    engine.manifold_input_ptr(),
    CAPACITY * Math.max(1, inputChannels),
  );
  const outputView = new Float32Array(
    engine.memory.buffer,
    engine.manifold_output_ptr(),
    CAPACITY * outputChannels,
  );
  const outputs = Array.from(
    { length: Math.max(1, declaredOutCount) },
    () => new Float32Array(totalFrames),
  );

  const latencySamples =
    typeof engine.manifold_latency === 'function' ? Number(engine.manifold_latency()) || 0 : 0;
  const trimLatency = compensateLatency ? latencySamples : 0;
  const renderFrames = totalFrames + trimLatency;

  const transportEnabled =
    (transport != null && typeof transport === 'object') ||
    (tempoBpm !== undefined && tempoBpm !== null);
  const transportCfg = transportEnabled
    ? {
        playing: transport?.playing ?? true,
        tempoBpm:
          Number.isFinite(transport?.tempoBpm) && transport.tempoBpm > 0
            ? Number(transport.tempoBpm)
            : Number.isFinite(tempoBpm) && tempoBpm > 0
              ? Number(tempoBpm)
              : 120,
        ppqStart: Number.isFinite(transport?.ppqStart) ? Number(transport.ppqStart) : 0,
        timeSigNum:
          Number.isInteger(transport?.timeSigNum) && transport.timeSigNum > 0
            ? transport.timeSigNum
            : 4,
        timeSigDen:
          Number.isInteger(transport?.timeSigDen) && transport.timeSigDen > 0
            ? transport.timeSigDen
            : 4,
        valid: transport?.valid ?? true,
      }
    : null;
  const beatsPerBar = transportCfg ? transportCfg.timeSigNum * (4 / transportCfg.timeSigDen) : 4;

  let eventCursor = 0;
  let changeCursor = 0;
  let commandCursor = 0;
  let blocks = 0;
  let maxBlockMs = 0;
  let overBudgetBlocks = 0;
  const quantumMs = (BLOCK_FRAMES / sampleRate) * 1000;
  const dspStart = performance.now();
  for (let frame = 0; frame < renderFrames; ) {
    // End the previous slice exactly at the control or command boundary. Keep the same
    // running plan and let each DSP node own its smoothing. Same-frame MIDI follows.
    while (changes[changeCursor]?.frame === frame) {
      applyControl(changes[changeCursor++]);
    }
    while (scheduledCommands[commandCursor]?.frame === frame) {
      const cmd = scheduledCommands[commandCursor++];
      if (!sendNodeCommand(engine, cmd.nodeId, cmd.opcode, cmd.args)) {
        throw new Error(
          `Rust engine rejected command opcode ${cmd.opcode} on node ${cmd.nodeId} at frame ${frame}`,
        );
      }
    }
    const nextChange = changes[changeCursor]?.frame ?? renderFrames;
    const nextCommand = scheduledCommands[commandCursor]?.frame ?? renderFrames;
    const boundary = Math.min(nextChange, nextCommand);
    const count = Math.min(BLOCK_FRAMES, renderFrames - frame, boundary - frame);
    if (transportCfg && typeof engine.manifold_set_transport === 'function') {
      const elapsedSec = frame / sampleRate;
      const ppq = transportCfg.playing
        ? transportCfg.ppqStart + elapsedSec * (transportCfg.tempoBpm / 60)
        : transportCfg.ppqStart;
      const barStartPpq = Math.floor(ppq / beatsPerBar) * beatsPerBar;
      engine.manifold_set_transport(
        transportCfg.playing ? 1 : 0,
        transportCfg.tempoBpm,
        ppq,
        barStartPpq,
        transportCfg.timeSigNum,
        transportCfg.timeSigDen,
        transportCfg.valid ? 1 : 0,
      );
    }
    if (inputChannels > 0) {
      for (let ch = 0; ch < inputChannels; ch++) {
        const src = sourceChannels[ch] ?? sourceChannels[ch % Math.max(1, sourceChannels.length)];
        const base = ch * CAPACITY;
        for (let i = 0; i < count; i++) {
          const absFrame = frame + i;
          inputView[base + i] =
            src && absFrame < totalFrames && absFrame < src.length ? src[absFrame] : 0;
        }
      }
    }
    while (eventCursor < events.length && events[eventCursor].frame < frame + count) {
      const ev = events[eventCursor++];
      const accepted = engine.manifold_event_push(
        ev.nodeId,
        ev.frame - frame,
        ev.kind,
        ev.channel,
        ev.note,
        ev.velocity,
        0,
      );
      if (accepted !== 1)
        throw new Error(`Rust engine rejected MIDI note ${ev.note} at frame ${ev.frame}`);
    }
    const blockStart = performance.now();
    if (engine.manifold_process(count) !== 1) {
      throw new Error(`Wasm audio processing failed at frame ${frame}`);
    }
    const blockMs = performance.now() - blockStart;
    blocks += 1;
    if (blockMs > maxBlockMs) maxBlockMs = blockMs;
    if (count === BLOCK_FRAMES && blockMs > quantumMs) overBudgetBlocks += 1;
    const copyStart = Math.max(frame, trimLatency);
    const copyEnd = Math.min(frame + count, renderFrames);
    if (copyEnd > copyStart) {
      const srcOffset = copyStart - frame;
      const copyLen = copyEnd - copyStart;
      const dstOffset = copyStart - trimLatency;
      for (let ch = 0; ch < declaredOutCount; ch++) {
        const base = ch * CAPACITY;
        outputs[ch].set(
          outputView.subarray(base + srcOffset, base + srcOffset + copyLen),
          dstOffset,
        );
      }
    }
    frame += count;
  }
  const dspMs = performance.now() - dspStart;
  const audioSec = renderFrames / sampleRate;
  const cpuPctOfRealtime = audioSec > 0 ? (dspMs / (audioSec * 1000)) * 100 : 0;

  const activeOutputs = declaredOutCount > 0 ? outputs.slice(0, declaredOutCount) : [];
  return {
    sampleRate,
    channels: declaredOutCount,
    frames: totalFrames,
    latencySamples,
    outputs: activeOutputs,
    appliedControls,
    stats: analyzeAudio(activeOutputs, sampleRate),
    perf: {
      dspMs: +dspMs.toFixed(2),
      audioSec: +audioSec.toFixed(3),
      cpuPctOfRealtime: +cpuPctOfRealtime.toFixed(2),
      projectedLaptopCpuPct: +(cpuPctOfRealtime * 6).toFixed(1),
      blocks,
      avgBlockMs: blocks > 0 ? +(dspMs / blocks).toFixed(4) : 0,
      maxBlockMs: +maxBlockMs.toFixed(4),
      quantumMs: +quantumMs.toFixed(3),
      overBudgetBlocks,
    },
  };
}

/** Estimate separate monophonic attacks without changing the condensed pitchSequence summary. */
export function analyzeNoteEvents(channels, sampleRate = 48000, options = {}) {
  const {
    channel = 'strongest',
    windowMs = 40,
    gateMs = 2,
    releaseMs = 12,
    minimumMs = 20,
    minRmsDb = -50,
    minClarity = 0.55,
    minHz = 55,
    maxHz = 2000,
    onsetFrames = [],
  } = options;
  const frames = channels[0]?.length ?? 0;
  if (
    !channels.length ||
    !channels.every(
      (c) => c instanceof Float32Array && c.length === frames && c.every(Number.isFinite),
    )
  )
    throw new TypeError('Expected equally long finite PCM channels');
  if (
    !Number.isFinite(sampleRate) ||
    sampleRate < 8000 ||
    sampleRate > 384000 ||
    ![windowMs, gateMs, releaseMs, minimumMs, minHz, maxHz].every(
      (n) => Number.isFinite(n) && n > 0,
    ) ||
    windowMs > 1000 ||
    gateMs > windowMs ||
    minHz >= maxHz ||
    maxHz > sampleRate / 2 ||
    !Number.isFinite(minRmsDb) ||
    !Number.isFinite(minClarity) ||
    minClarity < 0 ||
    minClarity > 1
  )
    throw new RangeError('Invalid note analysis rate, window or threshold');
  if (
    !(
      channel === 'strongest' ||
      channel === 'mid' ||
      (channel === 'side' && channels.length === 2) ||
      (Number.isInteger(channel) && channel >= 0 && channel < channels.length)
    )
  )
    throw new RangeError('Invalid analysis channel selector');
  if (
    !Array.isArray(onsetFrames) ||
    !onsetFrames.every(
      (n, i) => Number.isSafeInteger(n) && n >= 0 && n < frames && (!i || n > onsetFrames[i - 1]),
    )
  )
    throw new RangeError('Onsets must be strictly increasing source frame indices');
  const asFrames = (ms) => Math.max(1, Math.round((sampleRate * ms) / 1000));
  const hop = asFrames(gateMs);
  const width = Math.max(512, asFrames(windowMs));
  const release = asFrames(releaseMs);
  const minimum = asFrames(minimumMs);
  const threshold = 10 ** (minRmsDb / 10);
  const streams =
    channel === 'strongest'
      ? channels
      : typeof channel === 'number'
        ? [channels[channel]]
        : [
            Float32Array.from({ length: frames }, (_, i) =>
              channel === 'side'
                ? (channels[0][i] - channels[1][i]) / 2
                : channels.reduce((sum, c) => sum + c[i] / channels.length, 0),
            ),
          ];
  // Pick a physical channel for a whole pitch observation. Switching individual
  // samples across channels can synthesize a new fundamental.
  function power(from, to) {
    let peak = -1,
      selected = 0;
    for (let c = 0; c < streams.length; c++) {
      let energy = 0;
      for (let i = from; i < to; i++) energy += streams[c][i] ** 2;
      if (energy > peak) {
        peak = energy;
        selected = c;
      }
    }
    return { selected, mean: peak / (to - from) };
  }
  const windows = [],
    events = [];
  let nextOnset = 0;
  function segment(start, end) {
    if (end - start < minimum) return;
    let active = null;
    function finish(at) {
      if (active && at - active.startFrame >= minimum) {
        events.push({ ...active, id: events.length + 1, endFrame: at });
      }
      active = null;
    }
    for (let from = start; from < end; from += width) {
      const to = Math.min(from + width, end);
      // A short final fragment belongs to the preceding pitch estimate.
      if (from !== start && to - from < minimum) break;
      const { selected } = power(from, to);
      const pcm = streams[selected].subarray(from, to);
      let samples = pcm;
      if (pcm.length < 512) {
        samples = new Float32Array(512);
        samples.set(pcm);
      }
      const [estimate] = analyzePitches([samples], sampleRate, {
        windowMs: (1000 * samples.length) / sampleRate,
        minRmsDb,
        minClarity,
        minHz,
        maxHz,
      }).windows;
      const { midi, hz, clarity, rmsDb } = estimate;
      const sourceChannel = channel === 'strongest' ? selected : channel;
      windows.push({
        startFrame: from,
        endFrame: to,
        channel: sourceChannel,
        midi,
        hz,
        clarity,
        rmsDb,
      });
      if (midi === null || clarity < minClarity) {
        finish(from);
        continue;
      }
      if (active?.midi !== midi) {
        finish(from);
        active = {
          startFrame: from,
          confirmedFrame: to,
          midi,
          hz,
          clarity,
          channel: sourceChannel,
        };
      }
    }
    finish(end);
  }
  let opening = -1,
    quiet = -1;
  for (let i = 0; i < frames; ) {
    const boundary = onsetFrames[nextOnset];
    if (boundary === i) {
      if (opening >= 0) segment(opening, quiet < 0 ? i : quiet);
      opening = quiet = -1;
      nextOnset++;
    }
    const end = Math.min(i + hop, frames, onsetFrames[nextOnset] ?? frames);
    const { mean } = power(i, end);
    if (opening < 0) {
      if (mean >= threshold) opening = i;
    } else if (mean < threshold / 4) {
      if (quiet < 0) quiet = i;
      if (end - quiet >= release) {
        segment(opening, quiet);
        opening = quiet = -1;
      }
    } else quiet = -1;
    i = end;
  }
  if (opening >= 0) segment(opening, quiet < 0 ? frames : quiet);
  return {
    method: 'gated-autocorrelation-v1',
    sampleRate,
    frames,
    channel,
    windowFrames: width,
    hopFrames: hop,
    windows,
    events,
  };
}
