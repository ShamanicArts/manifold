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

// The drawing surface for present(): controls by reference, plus labels,
// curves and the keyboard.
export function presenter(device, paint, view) {
  return (ui, snapshot) => {
    const drawn = new Set();
    const surface = Object.freeze({
      control(control, options = {}) {
        const path = deviceControlPath(device, control);
        const declared = view.find((component) => component.path === path) ?? {};
        drawn.add(path);
        ui.parameter(path, { ...declared, ...options });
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
