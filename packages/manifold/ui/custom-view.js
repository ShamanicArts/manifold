// @ts-self-types="./custom-view.d.ts"
import { presentationControls } from './presentation-controls.js';
import { evaluateSource, projectFileDataUrl, validateWebView } from '../presentation.js';
import {
  compileMorphBank,
  createMorphCompileContextFromSnapshot,
  resolveMorphSiteIndex,
} from '../morph-compiler.js';

function isCompatibleDependency(name, available, requested) {
  if (!available) return false;
  if (available === requested) return true;
  if (!name.startsWith('@shamanicarts/manifold/')) return false;
  const a = String(available).split('.').map(Number);
  const r = String(requested).split('.').map(Number);
  return a.length >= 2 && r.length >= 2 && a[0] === r[0] && a[1] === r[1];
}

/** Mount authored web code over the existing project; modules are host supplied. */
export async function mountCustomView(
  element,
  definition,
  runtime,
  {
    modules = {},
    request = (command) => runtime.request(command),
    analysis = () => null,
    beginGesture: optBeginGesture,
    endGesture: optEndGesture,
    openHostParameterMenu: optOpenHostParameterMenu,
    network: optNetwork,
    configureNetwork: optConfigureNetwork,
    quality: optQuality,
    setQualityMode: optSetQualityMode,
    onError = (error) => console.error(error),
  } = {},
) {
  let view = validateWebView(definition);
  const resolved = {};
  for (const [name, version] of Object.entries(view.dependencies)) {
    const entry = modules[name];
    if (!entry || !isCompatibleDependency(name, entry.version, version))
      throw new Error(`Unavailable view dependency: ${name}@${version}`);
    resolved[name] = await entry.load();
  }
  const factory = evaluateSource(view.source, resolved, {}, (code, message) => {
    throw new Error(message);
  });
  if (typeof factory?.mount !== 'function')
    throw new Error('A custom view factory must return mount(element, api)');
  const controls = presentationControls(runtime, (command) =>
    request({ ...command, origin: 'custom-view' }),
  );
  const openGestures = new Set();
  const hostBeginGesture =
    typeof optBeginGesture === 'function'
      ? optBeginGesture
      : typeof runtime.beginGesture === 'function'
        ? (path) => runtime.beginGesture(path)
        : null;
  const hostEndGesture =
    typeof optEndGesture === 'function'
      ? optEndGesture
      : typeof runtime.endGesture === 'function'
        ? (path) => runtime.endGesture(path)
        : null;
  const beginGesture = (path) => {
    if (!hostBeginGesture || typeof path !== 'string' || !path || openGestures.has(path)) {
      return false;
    }
    const result = hostBeginGesture(path);
    if (result === false) {
      return false;
    }
    openGestures.add(path);
    return result === undefined ? true : result;
  };
  const endGesture = (path) => {
    if (!hostEndGesture || typeof path !== 'string' || !path || !openGestures.has(path)) {
      return false;
    }
    openGestures.delete(path);
    return hostEndGesture(path);
  };
  const isGestureActive = (path) => {
    if (typeof path !== 'string' || !path) return false;
    if (openGestures.has(path)) return true;
    return typeof runtime.isGestureActive === 'function'
      ? Boolean(runtime.isGestureActive(path))
      : false;
  };
  const hasActiveGestures = () => {
    if (openGestures.size > 0) return true;
    return typeof runtime.hasActiveGestures === 'function'
      ? Boolean(runtime.hasActiveGestures())
      : false;
  };
  const flushOpenGestures = () => {
    if (openGestures.size === 0) return;
    for (const path of [...openGestures]) endGesture(path);
  };
  const openHostParameterMenu = (path, coords = {}) => {
    if (typeof optOpenHostParameterMenu === 'function') {
      return Boolean(optOpenHostParameterMenu(path, coords));
    }
    if (typeof runtime.openHostParameterMenu === 'function') {
      return Boolean(runtime.openHostParameterMenu(path, coords));
    }
    return false;
  };
  const network = () => {
    if (typeof optNetwork === 'function') return optNetwork();
    if (typeof runtime.network === 'function') return runtime.network();
    return runtime.snapshot?.()?.network ?? null;
  };
  const configureNetwork = (config) => {
    if (typeof optConfigureNetwork === 'function') return optConfigureNetwork(config);
    if (typeof runtime.configureNetwork === 'function') return runtime.configureNetwork(config);
    return request({ operation: 'network.configure', config, origin: 'custom-view' });
  };
  const quality = () => {
    if (typeof optQuality === 'function') return optQuality();
    if (typeof runtime.quality === 'function') return runtime.quality();
    return runtime.snapshot?.()?.quality ?? null;
  };
  const setQualityMode = (mode) => {
    if (typeof optSetQualityMode === 'function') return optSetQualityMode(mode);
    if (typeof runtime.setQualityMode === 'function') return runtime.setQualityMode(mode);
    return request({ operation: 'quality.setMode', mode, origin: 'custom-view' });
  };
  const morphEditorMeta = () =>
    typeof runtime.morphEditorMeta === 'function'
      ? runtime.morphEditorMeta()
      : (runtime.snapshot?.()?.morphEditorMeta ?? null);
  const morphBankSlots = () =>
    typeof runtime.morphBankSlots === 'function'
      ? runtime.morphBankSlots()
      : (runtime.snapshot?.()?.morphBankSlots ?? []);
  const compileMorphBankForView = (spec, compileOptions = {}) => {
    const snap = runtime.snapshot?.() ?? {};
    const ctx = createMorphCompileContextFromSnapshot(snap, {
      morphBankSlots: morphBankSlots(),
      ...compileOptions,
    });
    return compileMorphBank(spec, ctx);
  };
  const setMorphBankForView = async (spec, compileOptions = {}) => {
    if (typeof runtime.setMorphBank === 'function') {
      return runtime.setMorphBank(spec, compileOptions);
    }
    const compiled = compileMorphBankForView(spec, compileOptions);
    const result = await request({
      operation: 'resource.upload',
      nodeIds: [0],
      slot: 0,
      kind: 13,
      meta: compiled.meta,
      data: compiled.data,
      editorMeta: compiled.editorMeta,
      morphBankSlots: compiled.allocatedSlots,
      origin: 'custom-view',
    });
    if (result === false) return false;
    return true;
  };
  const moveMorphSite = (idOrIndex, x, y) => {
    const index = resolveMorphSiteIndex(idOrIndex, morphEditorMeta() ?? runtime.morph?.());
    if (index < 0) return Promise.resolve(false);
    return typeof runtime.moveMorphSite === 'function'
      ? runtime.moveMorphSite(index, x, y)
      : request({
          operation: 'node.command',
          nodeIds: [0],
          op: 11,
          args: [index, x, y],
          origin: 'custom-view',
        });
  };
  let fallbackEditorState = JSON.parse(JSON.stringify(runtime.snapshot?.()?.editorState ?? {}));
  const getEditorState = () =>
    typeof runtime.getEditorState === 'function'
      ? JSON.parse(JSON.stringify(runtime.getEditorState() ?? {}))
      : JSON.parse(JSON.stringify(fallbackEditorState));
  const setEditorState = (patch, options) => {
    if (typeof runtime.setEditorState === 'function') {
      return runtime.setEditorState(patch, options);
    }
    if (!patch || typeof patch !== 'object' || Array.isArray(patch)) {
      throw new TypeError('editorState patch must be a plain JSON object');
    }
    const next = options?.replace ? {} : JSON.parse(JSON.stringify(fallbackEditorState));
    for (const [k, v] of Object.entries(patch)) {
      if (v === null || v === undefined) delete next[k];
      else next[k] = JSON.parse(JSON.stringify(v));
    }
    if (new TextEncoder().encode(JSON.stringify(next)).byteLength > 64 * 1024) {
      throw new RangeError('editorState exceeds 64 KiB limit');
    }
    fallbackEditorState = next;
    return JSON.parse(JSON.stringify(fallbackEditorState));
  };
  const api = Object.freeze({
    snapshot: () => runtime.snapshot(),
    analysis,
    nodeMeters: () => runtime.nodeMeters?.() ?? {},
    readMeter: (nodeIdOrPath, slot = 0) => runtime.readMeter?.(nodeIdOrPath, slot) ?? null,
    get layout() {
      return view.layout ?? [];
    },
    subscribe: (listener) => runtime.subscribe(listener),
    value: controls.value,
    set: controls.set,
    setBatch: controls.setBatch,
    beginGesture,
    endGesture,
    isGestureActive,
    hasActiveGestures,
    getEditorState,
    setEditorState,
    openHostParameterMenu,
    network,
    configureNetwork,
    quality,
    setQualityMode,
    morph: () => runtime.morph?.() ?? runtime.snapshot?.()?.morph ?? null,
    morphEditorMeta,
    morphBankSlots,
    compileMorphBank: compileMorphBankForView,
    setMorphBank: setMorphBankForView,
    moveMorphSite,
    clearMorphBank: () =>
      typeof runtime.clearMorphBank === 'function'
        ? runtime.clearMorphBank()
        : request({
            operation: 'node.command',
            nodeIds: [0],
            op: 16,
            args: [],
            origin: 'custom-view',
          }),
    request: (command) => request({ ...command, origin: 'custom-view' }),
    assetUrl: async (path) =>
      projectFileDataUrl(await request({ operation: 'file.read', path, origin: 'custom-view' })),
  });
  let instance,
    unsubscribe,
    disposed = false;
  try {
    element.style.height = `${view.height}px`;
    instance = factory.mount(element, api);
    if (!instance || typeof instance.dispose !== 'function' || instance.then)
      throw new Error('mount must return a synchronous instance with dispose()');
    const update = (state) => {
      try {
        instance.update?.(state);
      } catch (error) {
        onError(error);
      }
    };
    unsubscribe = runtime.subscribe(update);
    update(runtime.snapshot());
  } catch (error) {
    flushOpenGestures();
    controls.dispose();
    instance?.dispose?.();
    element.replaceChildren();
    throw error;
  }
  return {
    updateDefinition(definition) {
      const next = validateWebView(definition);
      if (
        disposed ||
        typeof instance.updateLayout !== 'function' ||
        next.source !== view.source ||
        JSON.stringify(next.dependencies) !== JSON.stringify(view.dependencies) ||
        next.role !== view.role
      )
        return false;
      view = next;
      element.style.height = `${view.height}px`;
      instance.updateLayout(runtime.snapshot());
      return true;
    },
    dispose() {
      if (disposed) return;
      disposed = true;
      flushOpenGestures();
      controls.dispose();
      unsubscribe?.();
      instance.dispose();
      element.replaceChildren();
    },
  };
}
