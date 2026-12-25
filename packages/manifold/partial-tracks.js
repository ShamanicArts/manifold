// @ts-self-types="./partial-tracks.d.ts"
import { MAX_PARTIALS, MAX_TEMPORAL_FRAMES } from './workspace-validation.js';

function hz(value, name) {
  if (!Number.isFinite(value) || Math.fround(value) <= 0 || value > 24000) {
    throw new RangeError(`${name} must be positive and at most 24000 Hz`);
  }
  return value;
}

function scalar(value, name, min = 0) {
  if (!Number.isFinite(value) || !Number.isFinite(Math.fround(value)) || value < min) {
    throw new RangeError(`Invalid partial ${name}`);
  }
  return value;
}

function compareIds(a, b) {
  if (typeof a !== typeof b) return typeof a === 'number' ? -1 : 1;
  if (a === b) return 0;
  return a < b ? -1 : 1;
}

/**
 * Compile identified trajectories to fixed slots for temporalResynth.partials().
 * An ID always occupies the same slot, even through holes and crossings. The
 * caller supplies the reference pitch and IDs. This never infers note identity
 * from a frame's loudest or lowest partial.
 */
export function preparePartialTracks(frames, { fundamental } = {}) {
  hz(fundamental, 'fundamental');
  if (!Array.isArray(frames) || frames.length < 1 || frames.length > MAX_TEMPORAL_FRAMES) {
    throw new RangeError(`Expected 1..${MAX_TEMPORAL_FRAMES} frames`);
  }
  const tracks = new Map();
  for (const [index, frame] of frames.entries()) {
    if (!Array.isArray(frame) || frame.length > MAX_PARTIALS) {
      throw new RangeError(`Expected up to ${MAX_PARTIALS} partials in frame ${index}`);
    }
    for (const point of frame) {
      const id = point?.id;
      if (!Number.isSafeInteger(id) && !(typeof id === 'string' && id.trim())) {
        throw new TypeError(`Expected a track ID at frame ${index}`);
      }
      if (!tracks.has(id)) {
        if (tracks.size === MAX_PARTIALS) {
          throw new RangeError(`At most ${MAX_PARTIALS} distinct track IDs per table`);
        }
        tracks.set(id, []);
      }
      const track = tracks.get(id);
      if (track.at(-1)?.index === index) {
        throw new RangeError(`Duplicate track ${id} in frame ${index}`);
      }
      track.push({
        index,
        frequency: hz(point.frequency, 'frequency'),
        amplitude: scalar(point.amplitude, 'amplitude'),
        phase: scalar(point.phase ?? 0, 'phase', -Infinity),
        decay: scalar(point.decay ?? 0, 'decay'),
      });
    }
  }
  if (!tracks.size) throw new RangeError('Supply at least one identified partial');
  const ids = [...tracks.keys()].sort(compareIds);
  const targets = frames.map((_, target) => ({ target, fundamental, values: [] }));
  for (const id of ids) {
    const track = tracks.get(id);
    let cursor = 0;
    for (const { target: t, values } of targets) {
      while (cursor + 1 < track.length && track[cursor + 1].index <= t) cursor++;
      const left = track[cursor];
      const right = track[cursor + 1];
      let frequency = left.frequency;
      if (left.index < t && right) {
        // Traverse missing spans in log frequency. Outside the known span hold
        // the nearest endpoint, so birth and retirement never sweep to DC.
        const fraction = (t - left.index) / (right.index - left.index);
        frequency = Math.min(
          24000,
          Math.exp(
            Math.log(left.frequency) * (1 - fraction) + Math.log(right.frequency) * fraction,
          ),
        );
      }
      const amplitude = left.index === t ? left.amplitude : 0;
      values.push(frequency, amplitude, left.phase, left.decay);
    }
  }
  return { ids, targets };
}
