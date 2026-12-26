import { parameterValue } from './graph-workspace.js';
import { devices, fail, references } from './device-ports.js';
import {
  composeAutomationCurve,
  composeChainRack,
  composeChannelStrip,
  composeChordPads,
  composeClipLauncher,
  composeDrumPads,
  composeHarmonicGrid,
  composeLfoView,
  composeMacroBar,
  composeModMatrix,
  composePerformanceDeck,
  composeTransferPlot,
  composeTransportBar,
  normalizeScaleId,
} from './ui-compose.js';

// Host adapters resolve an actual authored reference (or declared control name/path),
// never a forged lookalike object.
export function deviceControlPath(device, control) {
  const state = devices.get(device);
  if (typeof control === 'string' && state) {
    const normalized = control.startsWith('/') ? control : `/${control}`;
    const byName = state.controls.get(control.replace(/^\//, ''));
    if (byName) return byName.control.path;
    const byPath = [...state.controls.values()].find((entry) => entry.control.path === normalized);
    if (byPath) return byPath.control.path;
  }
  if (state && [...state.controls.values()].some((entry) => entry.control === control))
    return control.path;
  const ref = references.get(control);
  if (ref?.owner === device && ref.node?.device && ref.target) return control.path;
  fail('Use a control declared by the device prepared in this host');
}

// What a presenter or handler reads: accepted control values, by reference.
function liveValues(device, view, snapshot) {
  const state = devices.get(device);
  const byPath = new Map(
    [...state.controls.values()].map(({ control }) => [control.path, control]),
  );
  return Object.freeze({
    value: (control) => parameterValue(snapshot.graph, deviceControlPath(device, control)),
    control: (path) => byPath.get(path) ?? null,
  });
}

function resolveMaybePath(device, controlOrPath) {
  if (!controlOrPath) return '';
  if (typeof controlOrPath === 'string') return controlOrPath;
  return deviceControlPath(device, controlOrPath);
}

// Build a scoped drawing surface backed by any component collector (top-level or nested container).
function buildSurface(device, view, ui, drawn) {
  const emitControl = (control, options = {}) => {
    const path = deviceControlPath(device, control);
    const declared = view.find((component) => component.path === path) ?? {};
    drawn.add(path);
    ui.parameter(path, { ...declared, ...options });
  };

  const collectNested = (buildFn) => {
    const children = [];
    if (typeof buildFn === 'function') {
      const childCollector = createViewCollector(children);
      const childSurface = buildSurface(device, view, childCollector, drawn);
      buildFn(childSurface);
    }
    return children;
  };

  const surface = Object.freeze({
    // ── Compositional layout containers ────────────────────────────────────
    group(label, buildFn, options = {}) {
      const children = collectNested(buildFn);
      ui.group({ ...options, label: String(label ?? ''), children });
    },
    row(buildFn, options = {}) {
      const children = collectNested(buildFn);
      ui.row({ ...options, children });
    },
    column(buildFn, options = {}) {
      const children = collectNested(buildFn);
      ui.column({ ...options, children });
    },
    grid(buildFn, options = {}) {
      const children = collectNested(buildFn);
      ui.grid({ ...options, children });
    },
    tabs(tabSpecs = [], options = {}) {
      const tabs = tabSpecs.map((tab, idx) => ({
        id: tab.id ?? `tab-${idx}`,
        label: String(tab.label ?? `Tab ${idx + 1}`),
        children: collectNested(tab.build),
      }));
      ui.tabs({ ...options, tabs });
    },
    scrollRegion(buildFn, options = {}) {
      const children = collectNested(buildFn);
      ui.scrollRegion({ ...options, children });
    },

    // ── Leaf value controls ────────────────────────────────────────────────
    control: emitControl,
    slider: (control, options = {}) => emitControl(control, { ...options, widget: 'slider' }),
    knob: (control, options = {}) => emitControl(control, { ...options, widget: 'knob' }),
    encoder: (control, options = {}) =>
      emitControl(control, { ...options, widget: 'knob', mode: 'encoder' }),
    fader: (control, options = {}) => emitControl(control, { ...options, widget: 'fader' }),
    donut: (control, options = {}) => emitControl(control, { ...options, widget: 'donut' }),
    toggle: (control, options = {}) => emitControl(control, { ...options, widget: 'toggle' }),
    segmented: (control, options = {}) => emitControl(control, { ...options, widget: 'segmented' }),
    numberbox: (control, options = {}) => emitControl(control, { ...options, widget: 'numberbox' }),
    dropdown: (control, options = {}) => emitControl(control, { ...options, widget: 'dropdown' }),
    valueCell: (control, options = {}) =>
      emitControl(control, { ...options, widget: 'value-cell' }),
    stepSelector: (control, options = {}) =>
      emitControl(control, { ...options, widget: 'step-selector' }),
    readoutField: (control, options = {}) =>
      emitControl(control, { ...options, widget: 'readout-field' }),

    xypad(xControl, yControl, options = {}) {
      const xPath = resolveMaybePath(device, xControl);
      const yPath = resolveMaybePath(device, yControl);
      if (xPath) drawn.add(xPath);
      if (yPath) drawn.add(yPath);
      const xDecl = view.find((c) => c.path === xPath);
      const yDecl = view.find((c) => c.path === yPath);
      ui.xypad({
        ...options,
        xPath,
        yPath,
        xLabel: options.xLabel ?? xDecl?.label ?? 'X',
        yLabel: options.yLabel ?? yDecl?.label ?? 'Y',
      });
    },

    // ── Leaf DSP / playable / telemetry primitives ─────────────────────────
    adsr(aOrOpts, decay, sustain, release, options = {}) {
      const isObj =
        aOrOpts &&
        typeof aOrOpts === 'object' &&
        !('path' in aOrOpts) &&
        ('attack' in aOrOpts || 'decay' in aOrOpts || 'sustain' in aOrOpts || 'release' in aOrOpts);
      const {
        attack: aCtrl,
        decay: dCtrl,
        sustain: sCtrl,
        release: rCtrl,
        ...rest
      } = isObj ? aOrOpts : { attack: aOrOpts, decay, sustain, release, ...options };
      const attackPath = resolveMaybePath(device, aCtrl);
      const decayPath = resolveMaybePath(device, dCtrl);
      const sustainPath = resolveMaybePath(device, sCtrl);
      const releasePath = resolveMaybePath(device, rCtrl);
      for (const p of [attackPath, decayPath, sustainPath, releasePath]) if (p) drawn.add(p);
      ui.adsr({
        ...rest,
        attackPath,
        decayPath,
        sustainPath,
        releasePath,
      });
    },

    eq(options = {}) {
      const bands = (options.bands ?? []).map((band, idx) => {
        const freqPath = resolveMaybePath(device, band.freq ?? band.freqPath);
        const gainPath = resolveMaybePath(device, band.gain ?? band.gainPath);
        const qPath = resolveMaybePath(device, band.q ?? band.qPath);
        const typePath = resolveMaybePath(device, band.type ?? band.typePath);
        const enabledPath = resolveMaybePath(device, band.enabled ?? band.enabledPath);
        for (const p of [freqPath, gainPath, qPath, typePath, enabledPath]) if (p) drawn.add(p);
        return {
          id: band.id ?? `b${idx + 1}`,
          label: band.label ?? `${idx + 1}`,
          bandType: band.bandType ?? 'bell',
          palette: band.palette ?? '',
          freqPath,
          gainPath,
          qPath,
          typePath,
          enabledPath,
          freq: band.freqValue,
          gain: band.gainValue,
          q: band.qValue,
        };
      });
      ui.eq({ ...options, bands });
    },

    spatialPanner(options = {}) {
      const azimuthPath = resolveMaybePath(device, options.azimuth ?? options.azimuthPath);
      const elevationPath = resolveMaybePath(device, options.elevation ?? options.elevationPath);
      const distancePath = resolveMaybePath(device, options.distance ?? options.distancePath);
      const spreadPath = resolveMaybePath(device, options.spread ?? options.spreadPath);
      for (const p of [azimuthPath, elevationPath, distancePath, spreadPath]) if (p) drawn.add(p);
      ui.spatialPanner({
        ...options,
        azimuthPath,
        elevationPath,
        distancePath,
        spreadPath,
      });
    },

    stepGrid(options = {}) {
      const stepPaths = (options.controls ?? []).map((c) => {
        const p = resolveMaybePath(device, c);
        if (p) drawn.add(p);
        return p;
      });
      ui.stepGrid({
        ...options,
        ...(stepPaths.length ? { stepPaths } : {}),
      });
    },

    scope: (options = {}) => ui.scope(options),
    spectrum: (options = {}) => ui.spectrum(options),
    vectorscope: (options = {}) => ui.vectorscope(options),
    loudness: (options = {}) => ui.loudness(options),
    meter: (options = {}) => {
      const path = options.control
        ? resolveMaybePath(device, options.control)
        : (options.path ?? '');
      ui.meter({ ...options, ...(path ? { path } : {}) });
    },
    button: (options = {}) => {
      const path = options.control
        ? resolveMaybePath(device, options.control)
        : (options.path ?? '');
      if (path && options.markDrawn) drawn.add(path);
      ui.button({ ...options, ...(path ? { path } : {}) });
    },
    label(text, options = {}) {
      if (typeof options === 'string') {
        fail(
          `ui.label(text, options?) takes text first and an optional { id, group, fontSize, style } object — did you mean ui.label(${JSON.stringify(options)}, { id: ${JSON.stringify(text)} })?`,
        );
      }
      const { id, ...rest } = options ?? {};
      return ui.label(text, id, rest);
    },
    curve(options = {}) {
      const { drive, symmetry, ...rest } = options ?? {};
      const drivePath = resolveMaybePath(device, drive ?? options?.drivePath);
      const symmetryPath = resolveMaybePath(device, symmetry ?? options?.symmetryPath);
      if (options?.markDrawn) {
        if (drivePath) drawn.add(drivePath);
        if (symmetryPath) drawn.add(symmetryPath);
      }
      ui.curve({
        ...rest,
        ...(drivePath ? { drivePath } : {}),
        ...(symmetryPath ? { symmetryPath } : {}),
      });
    },
    canvas(options = {}) {
      const rawCmds = options?.commands;
      const commands = Array.isArray(rawCmds)
        ? rawCmds
        : typeof rawCmds?.build === 'function'
          ? rawCmds.build()
          : typeof rawCmds?.toCommands === 'function'
            ? rawCmds.toCommands()
            : [];
      ui.canvas({ ...options, commands });
    },
    webSlot: (options = {}) => ui.webSlot(options),
    qualityBadge: (options = {}) => ui.qualityBadge(options),
    networkStatus: (options = {}) => ui.networkStatus(options),
    keyboard: (options = {}) =>
      ui.keyboard({
        ...options,
        ...(options.scale ? { scale: normalizeScaleId(options.scale) } : {}),
      }),
    filterResponse: (id = 'response') => ui.filterResponse('', id),

    // ── Extended Rich Portable Leaf Widgets (1:1 Browser + Native egui) ──
    wavetable(options = {}) {
      const { morph, table, warp, ...rest } = options;
      const morphPath = resolveMaybePath(device, morph ?? options.morphPath);
      const tablePath = resolveMaybePath(device, table ?? options.tablePath);
      const warpPath = resolveMaybePath(device, warp ?? options.warpPath);
      if (options.markDrawn) {
        for (const p of [morphPath, tablePath, warpPath]) if (p) drawn.add(p);
      }
      ui.wavetable({
        ...rest,
        ...(morphPath ? { morphPath } : {}),
        ...(tablePath ? { tablePath } : {}),
        ...(warpPath ? { warpPath } : {}),
      });
    },
    timeline(options = {}) {
      const { seek, tracks: rawTracks, ...rest } = options;
      const seekPath = resolveMaybePath(device, seek ?? options.seekPath);
      const tracks = (rawTracks ?? []).map((t) => {
        const { mute, arm, ...tRest } = t;
        const mutePath = mute ? resolveMaybePath(device, mute) : t.mutePath;
        const armPath = arm ? resolveMaybePath(device, arm) : t.armPath;
        return {
          ...tRest,
          ...(mutePath ? { mutePath } : {}),
          ...(armPath ? { armPath } : {}),
        };
      });
      ui.timeline({
        ...rest,
        ...(seekPath ? { seekPath } : {}),
        ...(tracks.length ? { tracks } : {}),
      });
    },
    waveform(options = {}) {
      const { seek, ...rest } = options;
      const seekPath = resolveMaybePath(device, seek ?? options.seekPath);
      ui.waveform({ ...rest, ...(seekPath ? { seekPath } : {}) });
    },
    euclidean(options = {}) {
      const { steps, pulses, rotation, ...rest } = options;
      const stepsPath = resolveMaybePath(device, steps ?? options.stepsPath);
      const pulsesPath = resolveMaybePath(device, pulses ?? options.pulsesPath);
      const rotationPath = resolveMaybePath(device, rotation ?? options.rotationPath);
      if (options.markDrawn) {
        for (const p of [stepsPath, pulsesPath, rotationPath]) if (p) drawn.add(p);
      }
      ui.euclidean({
        ...rest,
        ...(typeof steps === 'number' ? { steps } : {}),
        ...(typeof pulses === 'number' ? { pulses } : {}),
        ...(typeof rotation === 'number' ? { rotation } : {}),
        ...(stepsPath ? { stepsPath } : {}),
        ...(pulsesPath ? { pulsesPath } : {}),
        ...(rotationPath ? { rotationPath } : {}),
      });
    },
    granular(options = {}) {
      const { position, spray, size, regionStart, regionEnd, ...rest } = options;
      const positionPath = resolveMaybePath(device, position ?? options.positionPath);
      const sprayPath = resolveMaybePath(device, spray ?? options.sprayPath);
      const sizePath = resolveMaybePath(device, size ?? options.sizePath);
      const regionStartPath = resolveMaybePath(device, regionStart ?? options.regionStartPath);
      const regionEndPath = resolveMaybePath(device, regionEnd ?? options.regionEndPath);
      if (options.markDrawn) {
        for (const p of [positionPath, sprayPath, sizePath, regionStartPath, regionEndPath]) {
          if (p) drawn.add(p);
        }
      }
      ui.granular({
        ...rest,
        ...(positionPath ? { positionPath } : {}),
        ...(sprayPath ? { sprayPath } : {}),
        ...(sizePath ? { sizePath } : {}),
        ...(regionStartPath ? { regionStartPath } : {}),
        ...(regionEndPath ? { regionEndPath } : {}),
      });
    },
    dynamicsHistory(options = {}) {
      const { threshold, ratio, makeup, ...rest } = options;
      const thresholdPath = resolveMaybePath(device, threshold ?? options.thresholdPath);
      const ratioPath = resolveMaybePath(device, ratio ?? options.ratioPath);
      const makeupPath = resolveMaybePath(device, makeup ?? options.makeupPath);
      ui.dynamicsHistory({
        ...rest,
        ...(thresholdPath ? { thresholdPath } : {}),
        ...(ratioPath ? { ratioPath } : {}),
        ...(makeupPath ? { makeupPath } : {}),
      });
    },

    // ── Composed House widgets (100% derived from the leaf primitives above) ──
    chordPads: (options = {}) => composeChordPads(surface, options),
    performanceDeck: (options = {}) => composePerformanceDeck(surface, options),
    channelStrip: (options = {}) => composeChannelStrip(surface, options),
    transportBar: (options = {}) => composeTransportBar(surface, options),
    macroBar: (controls, options = {}) => composeMacroBar(surface, controls, options),
    drumPads: (pads, options = {}) => composeDrumPads(surface, pads, options),
    lfoView: (options = {}) => composeLfoView(surface, options),
    transferPlot: (options = {}) => composeTransferPlot(surface, options),
    modMatrix: (rows, options = {}) => composeModMatrix(surface, rows, options),
    clipLauncher: (options = {}) => composeClipLauncher(surface, options),
    harmonicGrid: (options = {}) => composeHarmonicGrid(surface, options),
    chainRack: (modules, options = {}) => composeChainRack(surface, modules, options),
    automationCurve: (options = {}) => composeAutomationCurve(surface, options),
  });

  return surface;
}

// The drawing surface for present(): controls by reference, compositional containers,
// leaf DSP/playable primitives, and composed House widgets.
export function presenter(device, paint, view) {
  return (ui, snapshot) => {
    const drawn = new Set();
    const surface = buildSurface(device, view, ui, drawn);
    const result = paint(surface, liveValues(device, view, snapshot));
    // Controls the presenter does not place (one exposed later in Studio, say)
    // still appear, after the drawn face.
    for (const component of view)
      if (component.type === 'parameter' && !drawn.has(component.path))
        ui.parameter(component.path, component);
    return result;
  };
}

export function createViewCollector(out) {
  const add = (component) => out.push(component);
  return Object.freeze({
    group: (options = {}) =>
      add({ ...options, id: options.id ?? `group-${out.length}`, type: 'group' }),
    row: (options = {}) => add({ ...options, id: options.id ?? `row-${out.length}`, type: 'row' }),
    column: (options = {}) =>
      add({ ...options, id: options.id ?? `column-${out.length}`, type: 'column' }),
    grid: (options = {}) =>
      add({ ...options, id: options.id ?? `grid-${out.length}`, type: 'grid' }),
    tabs: (options = {}) =>
      add({ ...options, id: options.id ?? `tabs-${out.length}`, type: 'tabs' }),
    scrollRegion: (options = {}) =>
      add({ ...options, id: options.id ?? `scroll-region-${out.length}`, type: 'scroll-region' }),
    parameter: (path, options = {}) =>
      add({ ...options, id: options.id ?? path, type: 'parameter', path }),
    control: (path, options = {}) =>
      add({ ...options, id: options.id ?? path, type: 'control', path }),
    label: (text, id = `label-${out.length}`, options = {}) =>
      add({ ...options, id, type: 'label', label: String(text) }),
    keyboard: (options = {}) => add({ ...options, id: options.id ?? 'keyboard', type: 'keyboard' }),
    xypad: (options = {}) =>
      add({ ...options, id: options.id ?? `xypad-${out.length}`, type: 'xypad' }),
    adsr: (options = {}) =>
      add({ ...options, id: options.id ?? `adsr-${out.length}`, type: 'adsr' }),
    eq: (options = {}) => add({ ...options, id: options.id ?? `eq-${out.length}`, type: 'eq' }),
    spatialPanner: (options = {}) =>
      add({ ...options, id: options.id ?? `spatial-panner-${out.length}`, type: 'spatial-panner' }),
    stepGrid: (options = {}) =>
      add({ ...options, id: options.id ?? `step-grid-${out.length}`, type: 'step-grid' }),
    scope: (options = {}) =>
      add({ ...options, id: options.id ?? `scope-${out.length}`, type: 'scope' }),
    spectrum: (options = {}) =>
      add({ ...options, id: options.id ?? `spectrum-${out.length}`, type: 'spectrum' }),
    vectorscope: (options = {}) =>
      add({ ...options, id: options.id ?? `vectorscope-${out.length}`, type: 'vectorscope' }),
    loudness: (options = {}) =>
      add({ ...options, id: options.id ?? `loudness-${out.length}`, type: 'loudness' }),
    meter: (options = {}) =>
      add({ ...options, id: options.id ?? `meter-${out.length}`, type: 'meter' }),
    button: (options = {}) =>
      add({ ...options, id: options.id ?? `button-${out.length}`, type: 'button' }),
    curve: (options) => add({ ...options, id: options.id ?? `curve-${out.length}`, type: 'curve' }),
    canvas: (options = {}) =>
      add({ ...options, id: options.id ?? `canvas-${out.length}`, type: 'canvas' }),
    webSlot: (options = {}) =>
      add({ ...options, id: options.id ?? `web-slot-${out.length}`, type: 'web-slot' }),
    qualityBadge: (options = {}) =>
      add({ ...options, id: options.id ?? `quality-badge-${out.length}`, type: 'quality-badge' }),
    networkStatus: (options = {}) =>
      add({ ...options, id: options.id ?? `network-status-${out.length}`, type: 'network-status' }),
    filterResponse: (base = '', id = 'response') => add({ id, type: 'filter-response', base }),
    wavetable: (options = {}) =>
      add({ ...options, id: options.id ?? `wavetable-${out.length}`, type: 'wavetable' }),
    timeline: (options = {}) =>
      add({ ...options, id: options.id ?? `timeline-${out.length}`, type: 'timeline' }),
    waveform: (options = {}) =>
      add({ ...options, id: options.id ?? `waveform-${out.length}`, type: 'waveform' }),
    euclidean: (options = {}) =>
      add({ ...options, id: options.id ?? `euclidean-${out.length}`, type: 'euclidean' }),
    granular: (options = {}) =>
      add({ ...options, id: options.id ?? `granular-${out.length}`, type: 'granular' }),
    dynamicsHistory: (options = {}) =>
      add({
        ...options,
        id: options.id ?? `dynamics-history-${out.length}`,
        type: 'dynamics-history',
      }),
  });
}

export function networkHandler(device, handler, view) {
  return (event, snapshot) => {
    const result = handler(event, liveValues(device, view, snapshot));
    if (!result) return null;
    if (result.then) fail('Network handlers must be synchronous');
    const edits = (result.set ?? []).map(([control, value]) => ({
      path: deviceControlPath(device, control),
      value,
    }));
    if (!edits.length) return null;
    return {
      command:
        edits.length === 1
          ? { operation: 'parameter.set', ...edits[0] }
          : { operation: 'parameter.batch', edits },
      ...(result.reply !== undefined ? { reply: result.reply } : {}),
    };
  };
}
