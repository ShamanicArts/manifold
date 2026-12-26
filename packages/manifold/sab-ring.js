// @ts-self-types="./sab-ring.d.ts"
// Lock-free Single-Producer Single-Consumer (SPSC) control, MIDI, and meter ring
// over SharedArrayBuffer for zero-allocation AudioWorklet <-> main-thread IPC.
// Falls back cleanly when SharedArrayBuffer / crossOriginIsolated is unavailable.

export const SAB_CMD = Object.freeze({
  SET_PARAM: 1,
  NOTE_ON: 2,
  NOTE_OFF: 3,
  CONTROL_CHANGE: 4,
  PITCH_BEND: 5,
  ALL_NOTES_OFF: 6,
});

// Header layout (Int32 words):
//   0: writeIdx (producer atomic store, consumer atomic load)
//   1: readIdx  (consumer atomic store, producer atomic load)
//   2: capacity (power of two slots)
//   3: droppedCount
//   4: processedCount
//   5: outputRmsBits (IEEE-754 f32)
//   6: outputPeakBits (IEEE-754 f32)
//   7: latencySamples
const HEADER_WORDS = 16;
const SLOT_WORDS = 4; // [cmd, nodeId, arg1, arg2OrFloatBits]

const _f32 = new Float32Array(1);
const _i32 = new Int32Array(_f32.buffer);

function f32ToBits(v) {
  _f32[0] = v;
  return _i32[0];
}

function bitsToF32(bits) {
  _i32[0] = bits;
  return _f32[0];
}

function nextPow2(n) {
  let p = 16;
  while (p < n) p <<= 1;
  return p;
}

/**
 * Create a SharedArrayBuffer-backed SPSC control/MIDI/meter ring.
 * Returns `null` when SharedArrayBuffer is unavailable (e.g. non-COOP/COEP browser).
 */
export function createSharedControlRing(capacity = 512) {
  if (typeof SharedArrayBuffer === 'undefined') return null;
  const slots = nextPow2(capacity);
  const buffer = new SharedArrayBuffer((HEADER_WORDS + slots * SLOT_WORDS) * 4);
  const words = new Int32Array(buffer);
  words[2] = slots;
  const mask = slots - 1;

  function freeSlots() {
    const w = Atomics.load(words, 0);
    const r = Atomics.load(words, 1);
    const used = (w - r) | 0;
    return used >= slots ? 0 : slots - used;
  }

  function pushRaw(cmd, nodeId, arg1, arg2) {
    const w = Atomics.load(words, 0);
    const r = Atomics.load(words, 1);
    if (((w - r) | 0) >= slots) {
      Atomics.add(words, 3, 1);
      return false;
    }
    const base = HEADER_WORDS + (w & mask) * SLOT_WORDS;
    words[base] = cmd;
    words[base + 1] = nodeId | 0;
    words[base + 2] = arg1 | 0;
    words[base + 3] = arg2 | 0;
    Atomics.store(words, 0, (w + 1) | 0);
    return true;
  }

  function setParameters(updates) {
    const count = updates.length | 0;
    if (count <= 0) return true;
    const w = Atomics.load(words, 0);
    const r = Atomics.load(words, 1);
    if (((w - r) | 0) + count > slots) {
      return false;
    }
    for (let i = 0; i < count; i++) {
      const u = updates[i];
      const base = HEADER_WORDS + ((w + i) & mask) * SLOT_WORDS;
      words[base] = SAB_CMD.SET_PARAM;
      words[base + 1] = u.nodeId | 0;
      words[base + 2] = u.id | 0;
      words[base + 3] = f32ToBits(u.value);
    }
    Atomics.store(words, 0, (w + count) | 0);
    return true;
  }

  return {
    buffer,
    capacity: slots,
    freeSlots,
    setParameter(nodeId, paramId, value) {
      return pushRaw(SAB_CMD.SET_PARAM, nodeId, paramId, f32ToBits(value));
    },
    setParameters,
    noteOn(nodeId, channel, note, velocity) {
      return pushRaw(
        SAB_CMD.NOTE_ON,
        nodeId,
        ((channel & 0x0f) << 8) | (note & 0x7f),
        velocity & 0x7f,
      );
    },
    noteOff(nodeId, channel, note) {
      return pushRaw(SAB_CMD.NOTE_OFF, nodeId, ((channel & 0x0f) << 8) | (note & 0x7f), 0);
    },
    controlChange(nodeId, channel, controller, value) {
      return pushRaw(
        SAB_CMD.CONTROL_CHANGE,
        nodeId,
        ((channel & 0x0f) << 8) | (controller & 0x7f),
        value & 0x7f,
      );
    },
    pitchBend(nodeId, channel, value14) {
      return pushRaw(SAB_CMD.PITCH_BEND, nodeId, channel & 0x0f, value14 & 0x3fff);
    },
    allNotesOff(nodeId) {
      return pushRaw(SAB_CMD.ALL_NOTES_OFF, nodeId, 0, 0);
    },
    readMeters() {
      return {
        rms: bitsToF32(Atomics.load(words, 5)),
        peak: bitsToF32(Atomics.load(words, 6)),
        latencySamples: Atomics.load(words, 7),
        processedCount: Atomics.load(words, 4),
        droppedCount: Atomics.load(words, 3),
      };
    },
  };
}

/**
 * Attach the consumer (AudioWorklet render-thread) side of a SharedArrayBuffer ring.
 * Performs zero heap allocations inside `drain` and `writeMeters`.
 */
export function attachSharedControlRing(buffer) {
  if (typeof SharedArrayBuffer === 'undefined' || !(buffer instanceof SharedArrayBuffer)) {
    throw new TypeError('Expected a SharedArrayBuffer');
  }
  const words = new Int32Array(buffer);
  const slots = words[2];
  if (!slots || (slots & (slots - 1)) !== 0) {
    throw new RangeError('Invalid SharedArrayBuffer ring header');
  }
  const mask = slots - 1;
  return {
    drain(onCommand) {
      let r = Atomics.load(words, 1);
      const w = Atomics.load(words, 0);
      let count = 0;
      while (r !== w) {
        const base = HEADER_WORDS + (r & mask) * SLOT_WORDS;
        const cmd = words[base];
        const nodeId = words[base + 1];
        const arg1 = words[base + 2];
        const arg2 = words[base + 3];
        onCommand(cmd, nodeId, arg1, cmd === SAB_CMD.SET_PARAM ? bitsToF32(arg2) : arg2);
        r = (r + 1) | 0;
        count++;
      }
      if (count > 0) {
        Atomics.store(words, 1, r);
        Atomics.add(words, 4, count);
      }
      return count;
    },
    writeMeters(rms, peak, latencySamples) {
      Atomics.store(words, 5, f32ToBits(rms));
      Atomics.store(words, 6, f32ToBits(peak));
      Atomics.store(words, 7, latencySamples | 0);
    },
  };
}
