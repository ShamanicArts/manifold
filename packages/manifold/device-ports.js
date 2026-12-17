import { GraphContractError } from './graph-workspace.js';

// Authoring references for Device declarations: the registry that ties every
// visible reference to its private data, audio channel lanes, and the port
// conventions chain()/connect() use. Control-side only; nothing here runs on
// the audio thread.
export const devices = new WeakMap();
export const references = new WeakMap();
export const fail = (message, details) => {
  throw new GraphContractError('invalid-device', message, details);
};

function editDistance(a, b) {
  const m = a.length;
  const n = b.length;
  const dp = Array.from({ length: m + 1 }, () => new Uint16Array(n + 1));
  for (let i = 0; i <= m; i++) dp[i][0] = i;
  for (let j = 0; j <= n; j++) dp[0][j] = j;
  for (let i = 1; i <= m; i++) {
    for (let j = 1; j <= n; j++) {
      const cost = a[i - 1] === b[j - 1] ? 0 : 1;
      let best = Math.min(dp[i - 1][j] + 1, dp[i][j - 1] + 1, dp[i - 1][j - 1] + cost);
      if (i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1]) {
        best = Math.min(best, dp[i - 2][j - 2] + 1);
      }
      dp[i][j] = best;
    }
  }
  return dp[m][n];
}

export function suggestClosest(input, candidates, limit = 3) {
  const needle = String(input ?? '')
    .trim()
    .toLowerCase();
  if (!needle) return [];
  const maxDist = Math.max(2, Math.floor(needle.length / 2));
  const scored = [];
  for (const candidate of candidates) {
    const lower = String(candidate).toLowerCase();
    const dist = editDistance(needle, lower);
    const contains = lower.includes(needle) || needle.includes(lower);
    if (dist <= maxDist || contains) {
      scored.push({ candidate, score: contains ? Math.min(dist, 1) : dist });
    }
  }
  scored.sort((a, b) => a.score - b.score || a.candidate.localeCompare(b.candidate));
  return scored.slice(0, limit).map((item) => item.candidate);
}

export function formatDidYouMean(suggestions) {
  if (!suggestions?.length) return '';
  const quoted = suggestions.map((s) => `"${s}"`).join(', ');
  return ` Did you mean ${quoted}?`;
}

export function autoKey(state, rawBase) {
  const clean =
    String(rawBase ?? 'node')
      .replace(/[^A-Za-z0-9_-]+/g, '-')
      .replace(/^-+|-+$/g, '')
      .slice(0, 48) || 'node';
  if (!state.nodes.has(clean)) return clean;
  for (let i = 2; ; i++) {
    const candidate = `${clean}-${i}`;
    if (!state.nodes.has(candidate)) return candidate;
  }
}
export const named = (value) => {
  if (typeof value !== 'string' || !/^[A-Za-z0-9_-]{1,64}$/.test(value))
    fail('Use a stable name containing letters, digits, underscores or hyphens');
  return value;
};
export const ordered = (map) => [...map.entries()].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
export const reference = (data, visible) => {
  const ref = Object.freeze(visible);
  references.set(ref, data);
  return ref;
};
export const ownerOf = (ref, owner) => {
  const data = references.get(ref);
  if (!data || data.owner !== owner) fail('References must belong to this device');
  return data;
};
export const audioKind = (channels) => Object.freeze({ signal: 'audio', channels });
export const mono = audioKind(1),
  stereo = audioKind(2);
// An audio reference's channels, in order: [{ ref, channel }]. A bus has its
// declared width; a processor port is stereo; a selection or join lists its own.
export const lanesOf = (ref) => {
  const data = references.get(ref);
  if (data.lanes) return data.lanes;
  const count = data.boundary ? data.channels : 2;
  return Array.from({ length: count }, (_, channel) => ({ ref, channel }));
};
// Channels picked from an audio reference, in the order given. Duplicating a
// mono channel or reordering a pair is an explicit choice: select(0, 0).
export const select =
  (ref) =>
  (...channels) => {
    const data = references.get(ref);
    const lanes = lanesOf(ref);
    if (
      !channels.length ||
      channels.some((c) => !Number.isInteger(c) || c < 0 || c >= lanes.length)
    )
      fail(`Select channels 0 to ${lanes.length - 1} of ${data.key ?? data.name}`);
    return audioReference(
      {
        owner: data.owner,
        direction: data.direction,
        signal: 'audio',
        lanes: channels.map((c) => lanes[c]),
      },
      { channels: channels.length },
    );
  };
export const audioReference = (data, visible) => {
  const ref = reference(data, { ...visible, select: (...channels) => select(ref)(...channels) });
  return ref;
};
export const isInputLane = (lane) => references.get(lane.ref).boundary === 'inputs';
export const isDefaultPair = (pair) =>
  pair[0] &&
  pair[1] &&
  pair[0].ref === pair[1].ref &&
  pair[0].channel === 0 &&
  pair[1].channel === 1 &&
  references.get(pair[0].ref).channels === 2;
// The input node carrying two selected Device input channels.
export const inputNodeName = (pair) =>
  isDefaultPair(pair)
    ? references.get(pair[0].ref).key
    : pair.map((l) => (l ? `${references.get(l.ref).key}/${l.channel}` : 'silent')).join('/');
export const audio = Object.freeze({
  mono,
  stereo,
  /** A bus of any width; one and two channels are mono and stereo. */
  channels(count) {
    if (!Number.isInteger(count) || count < 1)
      fail('An audio bus has a whole number of channels, at least one');
    return count === 1 ? mono : count === 2 ? stereo : audioKind(count);
  },
  /** Channels of several sources as one source, for example a stereo pair from two mono buses. */
  join(...sources) {
    const datas = sources.map((ref) => references.get(ref));
    if (
      !datas.length ||
      datas.some(
        (d) =>
          !d || d.signal !== 'audio' || d.direction !== 'outputs' || d.owner !== datas[0].owner,
      )
    )
      fail('Join audio sources of one Device');
    return audioReference(
      {
        owner: datas[0].owner,
        direction: 'outputs',
        signal: 'audio',
        lanes: sources.flatMap(lanesOf),
      },
      { channels: sources.reduce((n, ref) => n + lanesOf(ref).length, 0) },
    );
  },
});
export const midi = Object.freeze({ events: Object.freeze({ signal: 'midi' }) });

// Signals a chain follows when neither side names a port. Control inputs exist
// for every parameter, so control wiring always names its ports.
export const CHAINABLE = new Set(['audio', 'midi', 'partials', 'ambisonics']);
// When a stage has several ports of one signal, the conventionally named one
// (inputs.audio / inputs.midi / outputs.out) is its main port.
export const isPrimary = (port, direction) =>
  direction === 'outputs'
    ? port.name === 'out' || port.name === port.signal
    : port.name === port.signal || port.name === 'in';
export const portLabel = (ref) => {
  const data = references.get(ref);
  if (data.lanes) return 'selected channels';
  if (data.boundary) return `device.${data.boundary}.${data.key}`;
  if (data.controlTarget)
    return `${data.controlTarget.node.key}.controls.${data.controlTarget.parameter}`;
  return `${data.node.key}.${data.direction}.${data.name}`;
};
