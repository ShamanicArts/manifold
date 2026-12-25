// @ts-self-types="./kit-session.d.ts"

// Control-plane only. The host can publish optimistic values while setControls()
// is pending. Serialize the writes and only checkpoint its acknowledgements.
const fail = (message) => {
  throw new RangeError(`Kit session: ${message}`);
};
const record = (values) => {
  if (!values || typeof values !== 'object' || Array.isArray(values) || !Object.keys(values).length)
    fail('expected a nonempty control map');
  return Object.freeze({ ...values });
};
const select = (keys, values) => Object.freeze(Object.fromEntries(keys.map((k) => [k, values[k]])));
const same = (a, b) => Math.fround(a) === Math.fround(b);

/** Coordinate a saved rhythm, an independent performing kit, and temporary recalls.
 * Use one session as the sole writer of these controls while it is active. */
export function createKitSession(host, patterns) {
  const controls = host.controls;
  function validate(values, allowed) {
    for (const [name, value] of Object.entries(values)) {
      if (!Object.hasOwn(controls, name) || (allowed && !allowed.includes(name)))
        fail(`unknown control ${name}`);
      const { min, max, discrete } = controls[name];
      if (
        !Number.isFinite(value) ||
        value < min ||
        value > max ||
        (discrete && !Number.isInteger(value))
      )
        fail(`invalid value for ${name}`);
    }
  }

  const saved = new Map();
  let rhythmKeys, kitKeys;
  for (const [name, p] of Object.entries(record(patterns))) {
    const rhythm = record(p?.rhythm),
      kit = record(p?.kit);
    rhythmKeys ??= Object.keys(rhythm);
    kitKeys ??= Object.keys(kit);
    if (
      !name ||
      Object.keys(rhythm).length !== rhythmKeys.length ||
      Object.keys(kit).length !== kitKeys.length
    )
      fail('every pattern must name the same rhythm and kit controls');
    validate(rhythm, rhythmKeys);
    validate(kit, kitKeys);
    saved.set(name, { rhythm, kit });
  }
  if (kitKeys.some((k) => rhythmKeys.includes(k))) fail('rhythm and kit controls must be disjoint');
  const managed = [...rhythmKeys, ...kitKeys];
  const checkpoints = new WeakSet();
  let accepted = null;
  let queue = Promise.resolve();

  function enqueue(work, expectedRevision) {
    const next = queue.then(() => {
      if (expectedRevision !== undefined && expectedRevision !== (accepted?.revision ?? 0))
        fail('stale revision');
      return work();
    });
    queue = next.catch(() => {});
    return next;
  }
  function current() {
    if (!accepted) fail('launch a pattern first');
    return accepted;
  }
  async function commit(pattern, values, reset = false) {
    const base = { ...accepted?.rhythm, ...accepted?.kit };
    if (!reset && managed.some((k) => !same(base[k], host.values[k])))
      fail('managed controls changed externally, launch the full pattern again');
    const result = await host.setControls(values);
    const target = { ...base, ...values };
    if (managed.some((k) => !same(result[k], target[k]) || !same(host.values[k], target[k])))
      fail('managed controls were superseded during host acknowledgement');
    accepted = Object.freeze({
      pattern,
      revision: (accepted?.revision ?? 0) + 1,
      rhythm: select(rhythmKeys, result),
      kit: select(kitKeys, result),
    });
    return accepted;
  }
  return Object.freeze({
    get state() {
      return accepted;
    },
    launch(name, { carryKit = false, expectedRevision } = {}) {
      return enqueue(() => {
        const next = saved.get(name);
        if (!next) fail(`unknown pattern ${name}`);
        if (carryKit) {
          current();
          return commit(name, next.rhythm);
        }
        return commit(name, { ...next.rhythm, ...next.kit }, true);
      }, expectedRevision);
    },
    reloadKit({ expectedRevision } = {}) {
      return enqueue(
        () => commit(current().pattern, saved.get(accepted.pattern).kit),
        expectedRevision,
      );
    },
    editKit(changes, { expectedRevision } = {}) {
      const values = record(changes);
      validate(values, kitKeys);
      return enqueue(() => commit(current().pattern, values), expectedRevision);
    },
    checkpoint({ expectedRevision } = {}) {
      return enqueue(() => {
        const snapshot = current();
        checkpoints.add(snapshot);
        return snapshot;
      }, expectedRevision);
    },
    restore(checkpoint, { section = 'kit', expectedRevision } = {}) {
      return enqueue(() => {
        if (!checkpoints.has(checkpoint)) fail('unknown checkpoint');
        if (section === 'kit') return commit(current().pattern, checkpoint.kit);
        if (section === 'rhythm') return commit(checkpoint.pattern, checkpoint.rhythm);
        if (section === 'both')
          return commit(checkpoint.pattern, { ...checkpoint.rhythm, ...checkpoint.kit });
        fail('section must be kit, rhythm or both');
      }, expectedRevision);
    },
    beginMove(amounts, { expectedRevision } = {}) {
      const targets = record(amounts);
      for (const [key, amount] of Object.entries(targets)) {
        if (!kitKeys.includes(key) || controls[key].discrete || !Number.isFinite(amount) || !amount)
          fail(`expected a continuous kit target and finite nonzero scale for ${key}`);
      }
      return enqueue(() => {
        const start = current();
        let revision = start.revision;
        return Object.freeze({
          targets,
          move(offset) {
            return enqueue(async () => {
              if (!Number.isFinite(offset) || Math.abs(offset) > 1)
                fail('offset must be in [-1, 1]');
              if (current().revision !== revision) fail('stale movement');
              const edits = Object.fromEntries(
                Object.entries(targets).map(([key, amount]) => {
                  const { min, max } = controls[key];
                  const value = start.kit[key] + offset * amount * (max - min);
                  return [key, Math.max(min, Math.min(max, value))];
                }),
              );
              const result = await commit(start.pattern, edits);
              revision = result.revision;
              return result;
            });
          },
        });
      }, expectedRevision);
    },
  });
}
