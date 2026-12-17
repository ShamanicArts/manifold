// Project the native host's accepted, normalized controls onto the same named
// endpoints the browser view reads. Slot numbers are host identities, not paths.
export function pluginRuntime(device, send) {
  const listeners = new Set();
  const endpoints = device.endpoints ?? [];
  const view =
    device.presentation?.view ??
    endpoints.map(({ path }) => ({ id: path, type: 'parameter', label: path, path }));
  const key = (node, id) => node + ':' + id;
  let state;
  let byPath = new Map();
  function receive(document) {
    const controls = new Map(document.controls.map((c) => [key(c.nodeId, c.parameterId), c]));
    const values = new Map((device.initialParameters ?? []).map((p) => [key(p.nodeId, p.id), p]));
    byPath = new Map();
    for (const ep of endpoints) {
      const k = key(ep.nodeId, ep.id);
      const c = controls.get(k);
      if (!c) continue;
      byPath.set(ep.path, c);
      const physical = c.min + c.normalized * (c.max - c.min);
      values.set(k, {
        nodeId: ep.nodeId,
        id: ep.id,
        value: c.discrete ? Math.round(physical) : physical,
      });
    }
    state = {
      view,
      graph: {
        endpoints,
        signal: {
          nodes: document.nodes,
          connections: document.connections,
          initialParameters: [...values.values()],
        },
      },
    };
    for (const listener of listeners) listener(state);
  }
  async function request(command) {
    if (command.operation === 'event.send') {
      const ev = command.event ?? {};
      if (ev.type === 'note-on') {
        send({ kind: 'midi-note', on: true, note: ev.note, velocity: ev.velocity ?? 100 });
        return;
      }
      if (ev.type === 'note-off') {
        send({ kind: 'midi-note', on: false, note: ev.note, velocity: 0 });
        return;
      }
      if (ev.type === 'panic') {
        send({ kind: 'midi-panic' });
        return;
      }
      throw new Error('Unsupported native editor event: ' + ev.type);
    }
    if (command.operation !== 'parameter.set' && command.operation !== 'parameter.batch')
      throw new Error('Unsupported native editor operation: ' + command.operation);
    const edits = command.operation === 'parameter.batch' ? command.edits : [command];
    const messages = edits.map(({ path, value }) => {
      const c = byPath.get(path);
      if (!c) throw new Error('No host parameter for ' + path);
      if (!Number.isFinite(value) || value < c.min || value > c.max || c.max <= c.min)
        throw new RangeError('Invalid value for ' + path);
      return { id: c.id, value: (value - c.min) / (c.max - c.min) };
    });
    for (const { id, value } of messages) {
      send({ kind: 'gesture-begin', id });
      send({ kind: 'parameter', id, value });
      send({ kind: 'gesture-end', id });
    }
  }
  return {
    receive,
    request,
    snapshot: () => state,
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}
