import { parameterValue } from './graph-workspace.js';
import { devices, fail, references } from './device-ports.js';

// Host adapters resolve an actual authored reference, never a lookalike object.
export function deviceControlPath(device, control) {
  const state = devices.get(device);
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

// The drawing surface for present(): controls by reference, House widgets,
// envelopes, scopes/spectra, chord pads, and scale-aware keyboards.
export function presenter(device, paint, view) {
  return (ui, snapshot) => {
    const drawn = new Set();
    const emitControl = (control, options = {}) => {
      const path = deviceControlPath(device, control);
      const declared = view.find((component) => component.path === path) ?? {};
      drawn.add(path);
      ui.parameter(path, { ...declared, ...options });
    };
    const surface = Object.freeze({
      control: emitControl,
      knob: (control, options = {}) => emitControl(control, { ...options, widget: 'knob' }),
      toggle: (control, options = {}) => emitControl(control, { ...options, widget: 'toggle' }),
      segmented: (control, options = {}) =>
        emitControl(control, { ...options, widget: 'segmented' }),
      numberbox: (control, options = {}) =>
        emitControl(control, { ...options, widget: 'numberbox' }),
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
      adsr(aOrOpts, decay, sustain, release, options = {}) {
        const isObj =
          aOrOpts &&
          typeof aOrOpts === 'object' &&
          !('path' in aOrOpts) &&
          ('attack' in aOrOpts ||
            'decay' in aOrOpts ||
            'sustain' in aOrOpts ||
            'release' in aOrOpts);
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
      scope: (options = {}) => ui.scope(options),
      spectrum: (options = {}) => ui.spectrum(options),
      loudness: (options = {}) => ui.loudness(options),
      meter: (options = {}) =>
        ui.meter({
          ...options,
          ...(options.control ? { path: resolveMaybePath(device, options.control) } : {}),
        }),
      button: (options = {}) =>
        ui.button({
          ...options,
          ...(options.control ? { path: resolveMaybePath(device, options.control) } : {}),
        }),
      chordPads: (options = {}) => ui.chordPads(options),
      label(text, options = {}) {
        if (typeof options === 'string') {
          fail(
            `ui.label(text, options?) takes text first and an optional { id, group, fontSize, style } object — did you mean ui.label(${JSON.stringify(options)}, { id: ${JSON.stringify(text)} })?`,
          );
        }
        const { id, ...rest } = options ?? {};
        return ui.label(text, id, rest);
      },
      curve: (options) => ui.curve(options),
      keyboard: (options = {}) => ui.keyboard(options),
      // The response of a filter whose controls are named type, cutoff and resonance.
      filterResponse: (id = 'response') => ui.filterResponse('', id),
    });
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
    parameter: (path, options = {}) =>
      add({ ...options, id: options.id ?? path, type: 'parameter', path }),
    control: (path, options = {}) =>
      add({ ...options, id: options.id ?? path, type: 'control', path }),
    label: (text, id = `label-${out.length}`, options = {}) =>
      add({ ...options, id, type: 'label', label: String(text) }),
    keyboard: (options = {}) => add({ ...options, id: options.id ?? 'keyboard', type: 'keyboard' }),
    chordPads: (options = {}) =>
      add({ ...options, id: options.id ?? `chord-pads-${out.length}`, type: 'chord-pads' }),
    xypad: (options = {}) =>
      add({ ...options, id: options.id ?? `xypad-${out.length}`, type: 'xypad' }),
    adsr: (options = {}) =>
      add({ ...options, id: options.id ?? `adsr-${out.length}`, type: 'adsr' }),
    scope: (options = {}) =>
      add({ ...options, id: options.id ?? `scope-${out.length}`, type: 'scope' }),
    spectrum: (options = {}) =>
      add({ ...options, id: options.id ?? `spectrum-${out.length}`, type: 'spectrum' }),
    loudness: (options = {}) =>
      add({ ...options, id: options.id ?? `loudness-${out.length}`, type: 'loudness' }),
    meter: (options = {}) =>
      add({ ...options, id: options.id ?? `meter-${out.length}`, type: 'meter' }),
    button: (options = {}) =>
      add({ ...options, id: options.id ?? `button-${out.length}`, type: 'button' }),
    curve: (options) => add({ ...options, id: options.id ?? `curve-${out.length}`, type: 'curve' }),
    filterResponse: (base = '', id = 'response') => add({ id, type: 'filter-response', base }),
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
