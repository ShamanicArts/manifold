import { encodeMidiEvent } from './midi-event.js';
import { BrowserAudioRouting } from './audio-routing.js';
import { BrowserGraphHost } from './graph-host.js';
import {
  GraphContractError,
  LiveGraphSession,
  parameterValue,
  resolveParameterValue,
} from './graph-workspace.js';
import { lowerDevice, deviceControlPath } from './device.js';

const fail = (message, details) => {
  throw new GraphContractError('invalid-control', message, details);
};

// Every published control of a lowered Device, by name: a root control keeps
// its own name ('cutoff'), a nested Device's control its path ('voice/cutoff').
function controlTable(device, { graph, project, view }) {
  const entries = [];
  for (const component of view) {
    if (component.type !== 'parameter') continue;
    const endpoint = graph.findParameter(component.path);
    if (!endpoint) continue;
    const description = graph
      .describeNode(graph.find(endpoint.nodeId))
      .parameters.find((parameter) => parameter.id === endpoint.id);
    const name = component.path.slice(1);
    const choices = description?.choices;
    const meta = Object.freeze({
      id: name,
      path: component.path,
      label: component.label ?? name,
      min: endpoint.min,
      max: endpoint.max,
      default: endpoint.default,
      ...(component.unit ? { unit: component.unit } : {}),
      ...(component.group ? { group: component.group } : {}),
      discrete: Boolean(description?.discrete),
      ...(choices
        ? {
            choices: Object.freeze([...choices]),
            choiceValues: Object.freeze(
              choices.map((_, index) => description.choiceValues?.[index] ?? index),
            ),
          }
        : {}),
    });
    entries.push({
      name,
      meta,
      endpoint,
      control: device.controls[name] ?? meta,
      value: parameterValue(project, component.path),
    });
  }
  return entries;
}

/** Web Audio hosting for a Device. The caller retains ownership of its AudioContext. */
export class BrowserDeviceHost {
  #context;
  #host;
  #device;
  #session;
  #started = false;
  #closed = false;
  #routing;
  #midi = new Map();
  #byName = new Map();
  #byPath = new Map();
  #values = new Map();
  #snapshot = Object.freeze({});
  #controls = Object.freeze({});
  #listeners = new Set();

  constructor(context, options = {}) {
    this.#context = context;
    // Both modes load manifold-node-v1 packs and `modules` dynamically, so the
    // choice depends only on whether shared memory is available.
    const execution =
      options.execution ??
      (globalThis.crossOriginIsolated && typeof SharedArrayBuffer !== 'undefined'
        ? 'prepared'
        : 'worklet');
    this.#host = new BrowserGraphHost(context, { ...options, execution });
  }

  get ready() {
    return !this.#closed && !!this.#session && this.#host.ready;
  }
  get diagnostics() {
    return this.#host.diagnostics;
  }
  /** Accepted control values by name, as one frozen snapshot that changes identity only on change. */
  get values() {
    return this.#snapshot;
  }
  /** Declared control metadata by name. */
  get controls() {
    return this.#controls;
  }

  async prepare(device) {
    if (this.#started || this.#closed)
      throw new Error('Create a new host to prepare another device');
    const lowered = lowerDevice(device);
    const { graph, project } = lowered;
    this.#started = true;
    await this.#host.prepare(project);
    if (this.#closed) throw new Error('Device host was closed during preparation');
    this.#device = device;
    for (const instance of project.instances)
      if (project.signal.nodes.some((n) => n.id === instance.nodeId && n.type === 'midi-input'))
        this.#midi.set(instance.path.split('/').at(-1), instance.nodeId);
    for (const entry of controlTable(device, lowered)) {
      this.#byName.set(entry.name, entry);
      this.#byPath.set(entry.meta.path, entry);
      this.#values.set(entry.name, entry.value);
    }
    this.#controls = Object.freeze(
      Object.fromEntries([...this.#byName].map(([name, entry]) => [name, entry.meta])),
    );
    this.#snapshot = Object.freeze(Object.fromEntries(this.#values));
    this.#routing = new BrowserAudioRouting(this.#context, this.#host);
    this.#session = new LiveGraphSession(
      graph,
      (route) => this.#host.setRoute(route),
      (edit) => this.#host.setParameter(edit),
      null,
      (edits) => this.#host.setParameterBatch(edits),
      () => this.#host.readPublishedParameters(),
    );
    return this;
  }

  #requireReady() {
    if (!this.ready) throw new Error('Prepare the device before using its host');
  }

  // A DeviceControl reference, a control name ('cutoff', 'voice/cutoff') or a path ('/cutoff').
  #entry(control) {
    if (typeof control === 'string') {
      const entry = control.startsWith('/') ? this.#byPath.get(control) : this.#byName.get(control);
      if (!entry)
        fail(
          `Unknown control ${JSON.stringify(control)}. Controls: ${[...this.#byName.keys()].join(', ') || 'none'}`,
        );
      return entry;
    }
    const path = deviceControlPath(this.#device, control);
    return this.#byPath.get(path) ?? fail(`Control ${path} is not published by this device`);
  }

  #edit(control, value) {
    const entry = this.#entry(control);
    const number = resolveParameterValue(entry.meta, value, entry.meta.label);
    if (!Number.isFinite(number) || number < entry.meta.min || number > entry.meta.max)
      fail(`Invalid ${entry.name} value ${value}; expected ${entry.meta.min} to ${entry.meta.max}`);
    return { entry, value: number };
  }

  #accept(project, entries) {
    const changed = [];
    for (const entry of entries) {
      const value = parameterValue(project, entry.meta.path);
      if (this.#values.get(entry.name) !== value) changed.push([entry, value]);
      this.#values.set(entry.name, value);
    }
    if (!changed.length) return;
    this.#snapshot = Object.freeze(Object.fromEntries(this.#values));
    for (const [entry, value] of changed)
      for (const listener of [...this.#listeners])
        listener({
          name: entry.name,
          path: entry.meta.path,
          control: entry.control,
          value,
          values: this.#snapshot,
        });
  }

  connectInput(name, source, sourceOutput = 0) {
    this.#requireReady();
    this.#routing.connectInput(name, source, sourceOutput);
    return this;
  }

  connectOutput(name, destination, destinationInput = 0) {
    this.#requireReady();
    this.#host.connectOutput(name, destination, destinationInput);
    return this;
  }

  async sendMidi(input, event) {
    this.#requireReady();
    const nodeId = this.#midi.get(input);
    return this.#host.sendEvent(encodeMidiEvent(nodeId, event));
  }

  async setControl(control, value) {
    this.#requireReady();
    const edit = this.#edit(control, value);
    const accepted = await this.#session.parameterPath(edit.entry.meta.path, edit.value);
    this.#accept(accepted, [edit.entry]);
    return parameterValue(accepted, edit.entry.meta.path);
  }

  /** Apply several controls as one acknowledged group, e.g. a preset. */
  async setControls(values) {
    this.#requireReady();
    if (!values || typeof values !== 'object' || Array.isArray(values))
      fail('setControls expects { [control name or path]: value }');
    const edits = Object.entries(values).map(([control, value]) => this.#edit(control, value));
    if (new Set(edits.map((edit) => edit.entry)).size !== edits.length)
      fail('setControls names each control once');
    if (!edits.length) return this.#snapshot;
    const accepted =
      edits.length === 1
        ? await this.#session.parameterPath(edits[0].entry.meta.path, edits[0].value)
        : await this.#session.parameters(
            edits.map(({ entry, value }) => ({
              nodeId: entry.endpoint.nodeId,
              id: entry.endpoint.id,
              value,
            })),
          );
    this.#accept(
      accepted,
      edits.map((edit) => edit.entry),
    );
    return this.#snapshot;
  }

  /** The current accepted value. */
  getControl(control) {
    this.#requireReady();
    return this.#values.get(this.#entry(control).name);
  }

  /** Called with { name, path, control, value, values } after each accepted change. */
  onControl(listener) {
    if (typeof listener !== 'function')
      throw new TypeError('onControl expects a listener function');
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  }

  async close() {
    this.#closed = true;
    this.#listeners.clear();
    try {
      await this.#host.close();
    } finally {
      this.#routing?.close();
    }
  }
}
