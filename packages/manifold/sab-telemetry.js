// Lock-free double-buffered SharedArrayBuffer telemetry bank for PreparedGraphRuntime.
// Eliminates AudioWorklet MessagePort round-trips, structured clones, and JS heap
// allocations during 30-60 Hz meter and audio-tap UI polling.
//
// Layout (all 4-byte aligned, single SharedArrayBuffer):
//   Header (4 i32):
//     [0] generation (bumped by main thread on graph publication; worklet echoes)
//     [1] meterSlots (64)
//     [2] tapSlots (4)
//     [3] reserved
//   Meter slots (64 × METER_SLOT_WORDS):
//     Header (4 i32): [nodeId, count, lastReadBlock, seq]
//     Payload (2 × 32 f32): double-buffered meter bands
//   Tap slots (4 × TAP_SLOT_WORDS):
//     Header (4 i32): [nodeId, frames, lastReadBlock, seq]
//     Payload (2 × (8 + 2048) f32):
//       header f32[0..8]: [sampleRate, rmsL, rmsR, peakL, peakR, correlation, count, 0]
//       interleaved stereo PCM f32[8..8+2048]

export const TELEMETRY_HEADER_WORDS = 4;
export const METER_SLOT_COUNT = 64;
export const METER_MAX_BANDS = 32;
export const METER_SLOT_HEADER_WORDS = 4;
export const METER_SLOT_WORDS = METER_SLOT_HEADER_WORDS + METER_MAX_BANDS * 2;

export const TAP_SLOT_COUNT = 4;
export const TAP_MAX_FRAMES = 1024;
export const TAP_META_FLOATS = 8;
export const TAP_HALF_FLOATS = TAP_META_FLOATS + TAP_MAX_FRAMES * 2;
export const TAP_SLOT_HEADER_WORDS = 4;
export const TAP_SLOT_WORDS = TAP_SLOT_HEADER_WORDS + TAP_HALF_FLOATS * 2;

export const MOD_MAX_SOURCES = 128;
export const MOD_MAX_TARGETS = 256;
export const MOD_HEADER_WORDS = 4; // [enabled, lastReadBlock, reserved, seq]
export const MOD_META_FLOATS = 4; // [version, sourceCount, targetCount, activeRouteCount]
export const MOD_HALF_FLOATS = MOD_META_FLOATS + MOD_MAX_SOURCES + MOD_MAX_TARGETS * 4;
export const MOD_TOTAL_WORDS = MOD_HEADER_WORDS + MOD_HALF_FLOATS * 2;

export const METER_BASE_WORD = TELEMETRY_HEADER_WORDS;
export const TAP_BASE_WORD = METER_BASE_WORD + METER_SLOT_COUNT * METER_SLOT_WORDS;
export const MOD_BASE_WORD = TAP_BASE_WORD + TAP_SLOT_COUNT * TAP_SLOT_WORDS;
export const TELEMETRY_TOTAL_WORDS = MOD_BASE_WORD + MOD_TOTAL_WORDS;

/** Blocks (~480 ms at 48 kHz / 128) after the last UI read before worklet stops publishing a slot. */
export const TELEMETRY_ACTIVE_WINDOW_BLOCKS = 180;

export function createTelemetryBank() {
  if (typeof SharedArrayBuffer === 'undefined') return null;
  const buffer = new SharedArrayBuffer(TELEMETRY_TOTAL_WORDS * 4);
  const i32 = new Int32Array(buffer);
  const f32 = new Float32Array(buffer);
  Atomics.store(i32, 0, 1);
  Atomics.store(i32, 1, METER_SLOT_COUNT);
  Atomics.store(i32, 2, TAP_SLOT_COUNT);
  return { buffer, i32, f32 };
}

export function attachTelemetryBank(buffer) {
  if (!buffer) return null;
  return {
    buffer,
    i32: new Int32Array(buffer),
    f32: new Float32Array(buffer),
  };
}

/** Main-thread reset when a new graph is published so stale node IDs never bleed across swaps. */
export function resetTelemetryBank(bank) {
  if (!bank) return;
  const { i32 } = bank;
  Atomics.add(i32, 0, 1);
  for (let s = 0; s < METER_SLOT_COUNT; s++) {
    const base = METER_BASE_WORD + s * METER_SLOT_WORDS;
    Atomics.store(i32, base, 0);
    Atomics.store(i32, base + 1, 0);
    Atomics.store(i32, base + 2, 0);
    Atomics.store(i32, base + 3, 0);
  }
  for (let s = 0; s < TAP_SLOT_COUNT; s++) {
    const base = TAP_BASE_WORD + s * TAP_SLOT_WORDS;
    Atomics.store(i32, base, 0);
    Atomics.store(i32, base + 1, 0);
    Atomics.store(i32, base + 2, 0);
    Atomics.store(i32, base + 3, 0);
  }
  Atomics.store(i32, MOD_BASE_WORD, 0);
  Atomics.store(i32, MOD_BASE_WORD + 1, 0);
  Atomics.store(i32, MOD_BASE_WORD + 2, 0);
  Atomics.store(i32, MOD_BASE_WORD + 3, 0);
}

/** Claim (or refresh) a meter slot for (nodeId, count) and read latest seqlocked snapshot if ready. */
export function readMeterSlot(bank, nodeId, count, currentBlock) {
  if (!bank || !Number.isInteger(nodeId) || nodeId <= 0) return null;
  const clamped = Math.min(Math.max(1, count | 0), METER_MAX_BANDS);
  const { i32, f32 } = bank;
  let slotIndex = -1;
  let freeIndex = -1;
  let oldestIndex = 0;
  let oldestBlock = 0x7fffffff;

  for (let s = 0; s < METER_SLOT_COUNT; s++) {
    const base = METER_BASE_WORD + s * METER_SLOT_WORDS;
    const id = Atomics.load(i32, base);
    if (id === nodeId) {
      slotIndex = s;
      break;
    }
    if (id === 0 && freeIndex < 0) freeIndex = s;
    const last = Atomics.load(i32, base + 2);
    if (last < oldestBlock) {
      oldestBlock = last;
      oldestIndex = s;
    }
  }

  if (slotIndex < 0) {
    slotIndex = freeIndex >= 0 ? freeIndex : oldestIndex;
    const base = METER_BASE_WORD + slotIndex * METER_SLOT_WORDS;
    Atomics.store(i32, base + 3, 0);
    Atomics.store(i32, base + 1, clamped);
    Atomics.store(i32, base + 2, currentBlock | 0);
    Atomics.store(i32, base, nodeId | 0);
    return null;
  }

  const base = METER_BASE_WORD + slotIndex * METER_SLOT_WORDS;
  const prevCount = Atomics.load(i32, base + 1);
  if (clamped > prevCount) {
    Atomics.store(i32, base + 1, clamped);
    Atomics.store(i32, base + 2, currentBlock | 0);
    return null;
  }
  Atomics.store(i32, base + 2, currentBlock | 0);

  for (let attempt = 0; attempt < 4; attempt++) {
    const seq = Atomics.load(i32, base + 3) >>> 0;
    if (seq === 0) return null;
    const halfOffset = base + METER_SLOT_HEADER_WORDS + (seq & 1) * METER_MAX_BANDS;
    const out = new Float32Array(clamped);
    for (let i = 0; i < clamped; i++) out[i] = f32[halfOffset + i];
    if (Atomics.load(i32, base + 3) >>> 0 === seq) return out;
  }
  return null;
}

/** Claim (or refresh) an audio-tap slot for (nodeId, frames) and read latest seqlocked snapshot if ready. */
export function readTapSlot(bank, nodeId, frames, currentBlock, fallbackSampleRate = 48000) {
  if (!bank || !Number.isInteger(nodeId) || nodeId <= 0) return null;
  const clampedFrames = Math.max(16, Math.min(TAP_MAX_FRAMES, Math.round(frames)));
  const { i32, f32 } = bank;
  let slotIndex = -1;
  let freeIndex = -1;
  let oldestIndex = 0;
  let oldestBlock = 0x7fffffff;

  for (let s = 0; s < TAP_SLOT_COUNT; s++) {
    const base = TAP_BASE_WORD + s * TAP_SLOT_WORDS;
    const id = Atomics.load(i32, base);
    if (id === nodeId) {
      slotIndex = s;
      break;
    }
    if (id === 0 && freeIndex < 0) freeIndex = s;
    const last = Atomics.load(i32, base + 2);
    if (last < oldestBlock) {
      oldestBlock = last;
      oldestIndex = s;
    }
  }

  if (slotIndex < 0) {
    slotIndex = freeIndex >= 0 ? freeIndex : oldestIndex;
    const base = TAP_BASE_WORD + slotIndex * TAP_SLOT_WORDS;
    Atomics.store(i32, base + 3, 0);
    Atomics.store(i32, base + 1, clampedFrames | 0);
    Atomics.store(i32, base + 2, currentBlock | 0);
    Atomics.store(i32, base, nodeId | 0);
    return null;
  }

  const base = TAP_BASE_WORD + slotIndex * TAP_SLOT_WORDS;
  const prevFrames = Atomics.load(i32, base + 1);
  if (clampedFrames !== prevFrames) {
    Atomics.store(i32, base + 1, clampedFrames | 0);
  }
  Atomics.store(i32, base + 2, currentBlock | 0);

  for (let attempt = 0; attempt < 4; attempt++) {
    const seq = Atomics.load(i32, base + 3) >>> 0;
    if (seq === 0) return null;
    const halfBase = base + TAP_SLOT_HEADER_WORDS + (seq & 1) * TAP_HALF_FLOATS;
    const sampleRate = f32[halfBase] || fallbackSampleRate;
    const rmsL = f32[halfBase + 1];
    const rmsR = f32[halfBase + 2];
    const peakL = f32[halfBase + 3];
    const peakR = f32[halfBase + 4];
    const correlation = f32[halfBase + 5];
    const availFrames = Math.min(clampedFrames, Math.max(0, f32[halfBase + 6] | 0));
    const pcmStart = halfBase + TAP_META_FLOATS;
    const left = new Float32Array(availFrames);
    const right = new Float32Array(availFrames);
    for (let i = 0; i < availFrames; i++) {
      left[i] = f32[pcmStart + i * 2];
      right[i] = f32[pcmStart + i * 2 + 1];
    }
    if (Atomics.load(i32, base + 3) >>> 0 === seq) {
      return { sampleRate, left, right, rmsL, rmsR, peakL, peakR, correlation };
    }
  }
  return null;
}

/**
 * Claim/refresh flat modulation telemetry publishing and read the latest seqlocked
 * snapshot of active modulation source values + modulated target `[effL, effR]` pairs.
 * Zero-allocation when caller passes a reusable `{ sourceValues, targetData }` scratch.
 */
export function readModTelemetrySlot(bank, currentBlock, reuse = null) {
  if (!bank) return null;
  const { i32, f32 } = bank;
  Atomics.store(i32, MOD_BASE_WORD + 1, currentBlock | 0);
  Atomics.store(i32, MOD_BASE_WORD, 1);

  for (let attempt = 0; attempt < 4; attempt++) {
    const seq = Atomics.load(i32, MOD_BASE_WORD + 3) >>> 0;
    if (seq === 0) return null;
    const halfBase = MOD_BASE_WORD + MOD_HEADER_WORDS + (seq & 1) * MOD_HALF_FLOATS;
    const version = f32[halfBase] | 0;
    const sourceCount = Math.min(MOD_MAX_SOURCES, Math.max(0, f32[halfBase + 1] | 0));
    const targetCount = Math.min(MOD_MAX_TARGETS, Math.max(0, f32[halfBase + 2] | 0));
    const activeRouteCount = Math.max(0, f32[halfBase + 3] | 0);
    const srcStart = halfBase + MOD_META_FLOATS;
    const tgtStart = srcStart + sourceCount;

    const sourceValues =
      reuse?.sourceValues instanceof Float32Array && reuse.sourceValues.length >= sourceCount
        ? reuse.sourceValues
        : new Float32Array(sourceCount);
    for (let i = 0; i < sourceCount; i++) sourceValues[i] = f32[srcStart + i];

    const targetFloats = targetCount * 4;
    const targetData =
      reuse?.targetData instanceof Float32Array && reuse.targetData.length >= targetFloats
        ? reuse.targetData
        : new Float32Array(targetFloats);
    for (let i = 0; i < targetFloats; i++) targetData[i] = f32[tgtStart + i];

    if (Atomics.load(i32, MOD_BASE_WORD + 3) >>> 0 === seq) {
      return {
        version,
        sourceCount,
        targetCount,
        activeRouteCount,
        sourceValues: sourceValues.subarray(0, sourceCount),
        targetData: targetData.subarray(0, targetFloats),
      };
    }
  }
  return null;
}
