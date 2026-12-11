// Live view of a hosted project. The server owns the document and runs the
// project runtime; this tab shows it, sends its own edits to it, and lends its
// Wasm audio host to it while audio is running. Same shape as the native
// creator proxy: no graph evaluation happens here.
//
// Owner secret: minted once per browser and kept in localStorage; it is what
// makes a project "yours" to this tab. Agents get their own tokens from the
// Connect agent button; this secret never leaves the browser except to the
// server that issued it.
const OWNER_KEY = 'manifold.remote-owner';

async function api(base, owner, path, init = {}) {
  const response = await fetch(base + path, {
    ...init,
    headers: { 'content-type': 'application/json', ...(owner ? { 'x-manifold-owner': owner } : {}), ...init.headers },
  });
  const body = await response.json().catch(() => ({}));
  if (!response.ok) throw Object.assign(new Error(body.error ?? `Remote Studio ${response.status}`), { status: response.status });
  return body;
}

async function ownerSecret(base) {
  let owner = null;
  try { owner = localStorage.getItem(OWNER_KEY); } catch { /* no storage: a fresh owner per load */ }
  if (owner) return owner;
  owner = (await api(base, null, '/owner', { method: 'POST' })).owner;
  try { localStorage.setItem(OWNER_KEY, owner); } catch { /* ignore */ }
  return owner;
}

/**
 * @param {object} options
 * @param {string} options.base          API prefix on this origin, e.g. '/__manifold/remote'
 * @param {string|null} options.projectId  from the URL, or null to create one
 * @param {() => {name:string, source:string}} options.create  what a new project starts from
 * @param {object} options.adapter       the page's audio host adapter (setParameter, replaceGraph, sendEvent…)
 * @param {(projectId:string) => void} options.onProject  called with the project id (new or existing)
 */
export async function connectRemoteProject({ base, projectId, create, adapter, onProject = () => {} }) {
  const owner = await ownerSecret(base);
  if (!projectId) {
    const { name, source } = create();
    projectId = (await api(base, owner, '/projects', { method: 'POST', body: JSON.stringify({ name, source }) })).projectId;
  }
  onProject(projectId);
  const request = (path, init) => api(base, owner, `/projects/${encodeURIComponent(projectId)}${path}`, init);

  let state = null, saved = null, tabId = null, heard = true, tabs = 0, name = null;
  const subscribers = new Set();
  let first, tail = Promise.resolve();
  const ready = new Promise((resolve, reject) => { first = { resolve, reject }; });
  const accept = (next) => {
    if (!next?.graph?.endpoints || !Array.isArray(next.components)) return;
    if (state && next.revision < state.revision) return;
    // The catalog is sent once, on attach; later states omit it.
    state = next.catalog || !state ? next : { ...next, catalog: state.catalog };
    first?.resolve(); first = null;
    for (const listener of subscribers) { try { listener(state); } catch (error) { console.error('Remote project listener failed', error); } }
  };

  // The audio host the server is talking to is this tab's adapter.
  const answerHost = async ({ id, method, args }) => {
    let result;
    try { result = adapter.ready && typeof adapter[method] === 'function' ? await adapter[method](...args) : undefined; }
    catch (error) { console.warn(`Remote host ${method} failed`, error); result = false; }
    try { await request('/host', { method: 'POST', body: JSON.stringify({ tabId, id, result: result === undefined ? null : result }) }); }
    catch { /* the stream will reattach */ }
  };

  let source, audioOn = false;
  const declareAudio = (on) => request('/host', { method: 'POST', body: JSON.stringify({ tabId, audio: on }) }).catch(() => {});
  const open = () => {
    source = new EventSource(`${base}/projects/${encodeURIComponent(projectId)}/events?owner=${encodeURIComponent(owner)}`);
    source.onmessage = (event) => {
      const message = JSON.parse(event.data);
      if (message.type === 'attached') { tabId = message.tabId; if (audioOn) declareAudio(true); }
      else if (message.type === 'state') { if (message.saved) saved = message.saved; if (message.name) name = message.name; heard = message.heard; tabs = message.tabs; accept(message.state); }
      else if (message.type === 'host') answerHost(message);
    };
    source.onerror = () => { if (first) { first.reject(new Error('Remote Studio is not reachable')); first = null; } };
  };
  open();
  await ready;

  const runtime = {
    get source() { return state.source; },
    get revision() { return state.revision; },
    get project() { return state.graph; },
    snapshot: () => state,
    presentation: () => state,
    save: () => ({ ...(saved ?? { format: 'manifold.live-project', version: 1 }), source: state.source, graph: state.graph, view: state.view }),
    subscribe(listener) { subscribers.add(listener); return () => subscribers.delete(listener); },
    request(command) {
      const work = tail.then(async () => {
        const result = await request('/command', { method: 'POST', body: JSON.stringify({ ...command, expectedRevision: command.expectedRevision ?? state.revision }) });
        if (result?.graph?.endpoints && Array.isArray(result.components)) accept(result);
        if (/^(file|composition)\./.test(command.operation ?? '')) saved = await request('/document');
        return result;
      });
      tail = work.catch(() => {});
      return work;
    },
    remote: {
      base, projectId, owner,
      get name() { return name; },
      get tabId() { return tabId; },
      get heard() { return heard; },
      get tabs() { return tabs; },
      api: request,
      /** Audio started or stopped in this tab: it becomes, or stops being, the project's audio host. */
      audio(on) { audioOn = on; if (tabId) return declareAudio(on); },
      close() { source?.close(); },
    },
  };
  window.addEventListener('pagehide', () => source?.close(), { once: true });
  return runtime;
}
