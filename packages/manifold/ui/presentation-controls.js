import { createParameterGesture, PARAMETER_GESTURE } from './parameter-gesture.js';

/** Cached project values and the same coalesced gesture path used by project-view.
 * Frame reads never clone the project or publish authoring transactions.
 */
export function presentationControls(runtime, request, { onError = console.error } = {}) {
  const ownedGesture = !runtime?.[PARAMETER_GESTURE];
  const gesture = ownedGesture ? createParameterGesture(runtime, request, onError) : runtime;
  const values = new Map(),
    controls = new Set();
  function update(state) {
    values.clear();
    controls.clear();
    const parameters = new Map(
      state.graph.signal.initialParameters.map((p) => [`${p.nodeId}:${p.id}`, p.value]),
    );
    for (const endpoint of state.graph.endpoints ?? [])
      values.set(endpoint.path, parameters.get(`${endpoint.nodeId}:${endpoint.id}`));
    for (const control of state.graph.controls ?? []) {
      values.set(control.path, control.value);
      controls.add(control.path);
    }
  }
  update(gesture.snapshot());
  const unsubscribe = gesture.subscribe(update);
  return {
    value: (path) => values.get(path),
    set: (path, value) =>
      gesture.set(path, value, 'retained', controls.has(path) ? 'control.set' : 'parameter.set'),
    setBatch(edits) {
      const mapped = edits.filter((edit) => controls.has(edit.path)).length;
      if (mapped && mapped !== edits.length)
        return Promise.reject(
          new TypeError('Batch targets must all be parameters or all be mapped controls'),
        );
      return gesture.setBatch(edits, 'retained', mapped ? 'control.set' : 'parameter.set');
    },
    dispose() {
      unsubscribe();
      if (ownedGesture) gesture.destroy();
    },
  };
}
