// @ts-self-types="./device-browser.d.ts"
import { encodeMidiEvent } from './midi-event.js';
import { BrowserAudioRouting } from './audio-routing.js';
import { BrowserGraphHost } from './graph-host.js';
import { NODE_RESOURCE } from './wasm-bridge.js';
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

function flattenViewParameters(view, out = [], seen = new Set()) {
  for (const component of view ?? []) {
    if (!component) continue;
    if (component.type === 'parameter' && component.path && !seen.has(component.path)) {
      seen.add(component.path);
      out.push(component);
    }
    if (Array.isArray(component.children)) {
      flattenViewParameters(component.children, out, seen);
    }
    if (Array.isArray(component.tabs)) {
      for (const tab of component.tabs) {
        if (Array.isArray(tab?.children)) flattenViewParameters(tab.children, out, seen);
      }
    }
  }
  return out;
}

// Every published control of a lowered Device, by name: a root control keeps
// its own name ('cutoff'), a nested Device's control its path ('voice/cutoff').
function controlTable(device, { graph, project, view }) {
  const entries = [];
  const viewParams = flattenViewParameters(view);
  const byPath = new Map(viewParams.map((c) => [c.path, c]));
  // Preserve authored presentation order first, then include any declared endpoint
  // omitted from a custom present() face so player.setControl() never drops it.
  const orderedPaths = viewParams.map((c) => c.path);
  for (const ep of project.endpoints ?? []) {
    if (ep?.path && !byPath.has(ep.path)) orderedPaths.push(ep.path);
  }
  for (const path of orderedPaths) {
    const component = byPath.get(path) ?? { type: 'parameter', path };
    const endpoint = graph.findParameter(path);
    if (!endpoint) continue;
    const description = graph
      .describeNode(graph.find(endpoint.nodeId))
      .parameters.find((parameter) => parameter.id === endpoint.id);
    const name = path.slice(1);
    const choices = description?.choices ?? component.choices;
    const choiceValues = description?.choiceValues ?? component.choiceValues;
    const meta = Object.freeze({
      id: name,
      path,
      label: component.label ?? name,
      min: endpoint.min,
      max: endpoint.max,
      default: endpoint.default,
      ...(component.unit ? { unit: component.unit } : {}),
      ...(component.group ? { group: component.group } : {}),
      ...(component.scale ? { scale: component.scale } : {}),
      discrete: Boolean(description?.discrete ?? component.discrete),
      ...(choices
        ? {
            choices: Object.freeze([...choices]),
            choiceValues: Object.freeze(choices.map((_, index) => choiceValues?.[index] ?? index)),
          }
        : {}),
    });
    entries.push({
      name,
      meta,
      endpoint,
      control: device.controls[name] ?? meta,
      value: parameterValue(project, path),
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
  #presets = Object.freeze([]);
  #instances = new Map();
  #listeners = new Set();
  #controlSeq = 0;
  #latestControlSeq = new Map();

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
  /** Declared factory presets, in declaration order. */
  get presets() {
    return this.#presets;
  }

  #adoptDevice(device, lowered) {
    const { graph, project } = lowered;
    this.#device = device;
    this.#instances.clear();
    this.#midi.clear();
    this.#byName.clear();
    this.#byPath.clear();
    this.#values.clear();
    this.#latestControlSeq.clear();
    for (const instance of project.instances) {
      this.#instances.set(instance.path, instance.nodeId);
      const short = instance.path
        .replace(/^\/device\/[^/]+\/processors\//, '')
        .replace(/\/processors\//g, '/');
      if (short !== instance.path) this.#instances.set(short, instance.nodeId);
      if (project.signal.nodes.some((n) => n.id === instance.nodeId && n.type === 'midi-input'))
        this.#midi.set(instance.path.split('/').at(-1), instance.nodeId);
    }
    this.#presets = Object.freeze(
      (project.presets ?? []).map((p) =>
        Object.freeze({ name: p.name, values: Object.freeze({ ...p.values }) }),
      ),
    );
    for (const entry of controlTable(device, lowered)) {
      this.#byName.set(entry.name, entry);
      this.#byPath.set(entry.meta.path, entry);
      this.#values.set(entry.name, entry.value);
    }
    this.#controls = Object.freeze(
      Object.fromEntries([...this.#byName].map(([name, entry]) => [name, entry.meta])),
    );
    this.#snapshot = Object.freeze(Object.fromEntries(this.#values));
    this.#session = new LiveGraphSession(
      graph,
      (route) => this.#host.setRoute(route),
      (edit) => this.#host.setParameter(edit),
      null,
      (edits) => this.#host.setParameterBatch(edits),
      () => this.#host.readPublishedParameters(),
    );
  }

  async prepare(device) {
    if (this.#started || this.#closed)
      throw new Error('Create a new host to prepare another device');
    const lowered = lowerDevice(device);
    const { project } = lowered;
    this.#started = true;
    await this.#host.prepare(project);
    if (this.#closed) throw new Error('Device host was closed during preparation');
    this.#routing = new BrowserAudioRouting(this.#context, this.#host);
    this.#adoptDevice(device, lowered);
    return this;
  }

  /** Compile another Device with the same I/O layout off the audio thread and swap
   *  atomically at the next audio block boundary without stopping audio (prepared mode). */
  async replaceDevice(device) {
    this.#requireReady();
    const lowered = lowerDevice(device);
    const { project } = lowered;
    await this.#host.replaceGraph(project);
    if (this.#closed) throw new Error('Device host was closed during replacement');
    this.#adoptDevice(device, lowered);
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

  #publish(pairs) {
    const changed = [];
    for (const [entry, value] of pairs) {
      if (this.#values.get(entry.name) !== value) {
        this.#values.set(entry.name, value);
        changed.push([entry, value]);
      }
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

  #accept(project, entries) {
    const changed = [];
    for (const entry of entries) {
      const value = parameterValue(project, entry.meta.path);
      const current = this.#values.get(entry.name);
      // Float32 round-trip of the same value we already published optimistically
      // should not trigger a duplicate listener tick or micro-snapback.
      if (
        current !== value &&
        !(
          typeof current === 'number' &&
          typeof value === 'number' &&
          Math.fround(current) === Math.fround(value)
        )
      ) {
        changed.push([entry, value]);
        this.#values.set(entry.name, value);
      }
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

  toPresentation() {
    this.#requireReady();
    return this.#device.toPresentation();
  }

  toProjectJson() {
    this.#requireReady();
    return JSON.stringify(this.#session.toProject());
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
    const { entry } = edit;
    const seq = ++this.#controlSeq;
    this.#latestControlSeq.set(entry.name, seq);
    this.#publish([[entry, edit.value]]);
    try {
      const result = await this.#session.setParameterPathFast(
        entry.meta.path,
        edit.value,
        () => this.#latestControlSeq.get(entry.name) !== seq,
      );
      if (this.#latestControlSeq.get(entry.name) === seq) {
        this.#latestControlSeq.delete(entry.name);
        if (!result.skipped) this.#publish([[entry, result.value]]);
      }
      return this.#values.get(entry.name);
    } catch (error) {
      if (this.#latestControlSeq.get(entry.name) === seq) {
        this.#latestControlSeq.delete(entry.name);
        this.#publish([[entry, parameterValue(this.#session.toProject(), entry.meta.path)]]);
      }
      throw error;
    }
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
    const seq = ++this.#controlSeq;
    for (const { entry } of edits) this.#latestControlSeq.set(entry.name, seq);
    this.#publish(edits.map(({ entry, value }) => [entry, value]));
    try {
      const acceptedValues =
        edits.length === 1
          ? [
              (await this.#session.setParameterPathFast(edits[0].entry.meta.path, edits[0].value))
                .value,
            ]
          : await this.#session.setParametersFast(
              edits.map(({ entry, value }) => ({
                nodeId: entry.endpoint.nodeId,
                id: entry.endpoint.id,
                value,
              })),
            );
      const pairs = [];
      for (let i = 0; i < edits.length; i++) {
        const entry = edits[i].entry;
        if (this.#latestControlSeq.get(entry.name) === seq) {
          this.#latestControlSeq.delete(entry.name);
          pairs.push([entry, acceptedValues[i]]);
        }
      }
      if (pairs.length) this.#publish(pairs);
      return this.#snapshot;
    } catch (error) {
      const project = this.#session.toProject();
      const reverted = [];
      for (const { entry } of edits) {
        if (this.#latestControlSeq.get(entry.name) === seq) {
          this.#latestControlSeq.delete(entry.name);
          reverted.push([entry, parameterValue(project, entry.meta.path)]);
        }
      }
      if (reverted.length) this.#publish(reverted);
      throw error;
    }
  }

  /** The current accepted value. */
  getControl(control) {
    this.#requireReady();
    return this.#values.get(this.#entry(control).name);
  }

  /** Apply a declared preset by name (exact or case-insensitive). */
  async loadPreset(name) {
    this.#requireReady();
    if (typeof name !== 'string' || !name.trim()) fail('loadPreset expects a preset name');
    const lower = name.trim().toLowerCase();
    const preset =
      this.#presets.find((p) => p.name === name) ??
      this.#presets.find((p) => p.name.toLowerCase() === lower);
    if (!preset) {
      const available = this.#presets.map((p) => p.name).join(', ') || 'none';
      fail(`Unknown preset ${JSON.stringify(name)}. Available presets: ${available}`);
    }
    return this.setControls(preset.values);
  }

  #resolveNodeId(processorOrKey, operation) {
    let nodeId = null;
    if (Number.isInteger(processorOrKey)) {
      nodeId = processorOrKey;
    } else if (typeof processorOrKey === 'string') {
      nodeId = this.#instances.get(processorOrKey) ?? null;
    } else if (
      processorOrKey &&
      typeof processorOrKey === 'object' &&
      typeof processorOrKey.name === 'string'
    ) {
      nodeId = this.#instances.get(processorOrKey.name) ?? null;
    }
    if (nodeId === null)
      fail(
        `Unknown processor ${JSON.stringify(processorOrKey?.name ?? processorOrKey)} for ${operation}`,
      );
    return nodeId;
  }

  /** Read bounded DSP meter bands for a processor (by processor ref, key like 'env' / 'space/limiter', instance path, or numeric node ID). */
  async readMeters(processorOrKey, count = 8) {
    this.#requireReady();
    const nodeId = this.#resolveNodeId(processorOrKey, 'readMeters');
    return this.#host.readNodeMeters(nodeId, count);
  }

  /** Read bounded DSP meters for many processors in one batched call (lock-free SAB in prepared mode; single MessagePort round-trip fallback). */
  async readMetersBatch(entries) {
    this.#requireReady();
    if (Array.isArray(entries)) {
      const normalized = entries.map((entry) => {
        if (Array.isArray(entry)) {
          return {
            nodeId: this.#resolveNodeId(entry[0], 'readMetersBatch'),
            count: entry[1] ?? 8,
          };
        }
        if (entry && typeof entry === 'object' && 'processor' in entry) {
          return {
            nodeId: this.#resolveNodeId(entry.processor, 'readMetersBatch'),
            count: entry.count ?? 8,
          };
        }
        return {
          nodeId: this.#resolveNodeId(entry, 'readMetersBatch'),
          count: 8,
        };
      });
      return this.#host.readNodeMetersBatch(normalized);
    }
    if (entries && typeof entries === 'object') {
      const keys = Object.keys(entries);
      const normalized = keys.map((key) => {
        const spec = entries[key];
        if (typeof spec === 'number') {
          return { nodeId: this.#resolveNodeId(key, 'readMetersBatch'), count: spec };
        }
        if (Array.isArray(spec)) {
          return { nodeId: this.#resolveNodeId(spec[0], 'readMetersBatch'), count: spec[1] ?? 8 };
        }
        if (spec && typeof spec === 'object' && 'processor' in spec) {
          return {
            nodeId: this.#resolveNodeId(spec.processor, 'readMetersBatch'),
            count: spec.count ?? 8,
          };
        }
        return { nodeId: this.#resolveNodeId(spec, 'readMetersBatch'), count: 8 };
      });
      const values = await this.#host.readNodeMetersBatch(normalized);
      const out = {};
      for (let i = 0; i < keys.length; i++) out[keys[i]] = values[i];
      return out;
    }
    fail('readMetersBatch expects an array of processor requests or a { [key]: count } map');
  }

  /** Apply a bounded node-defined command (`CustomNode::apply_command`, e.g. updating `midiClip` notes or `automationLane` breakpoints live). Pass an array (such as `voices.voiceKeys('modMat')`) to broadcast to all matching nodes. */
  async sendCommand(processorOrKey, opcode, args = []) {
    this.#requireReady();
    if (Array.isArray(processorOrKey)) {
      const nodeIds = processorOrKey.map((item) => this.#resolveNodeId(item, 'sendCommand'));
      const results = await Promise.all(
        nodeIds.map((nodeId) => this.#host.sendNodeCommand(nodeId, opcode, args)),
      );
      return results.every(Boolean);
    }
    const nodeId = this.#resolveNodeId(processorOrKey, 'sendCommand');
    return this.#host.sendNodeCommand(nodeId, opcode, args);
  }

  /** Upload a generic `manifold-node-v1` resource (`CustomNode::receive_resource`) into a running processor without rebuilding the graph. Pass an array (such as `voices.voiceKeys('oscA')`) to broadcast to all matching nodes. */
  async uploadResource(processorOrKey, { slot = 0, kind, meta = [], data = [] }) {
    this.#requireReady();
    if (Array.isArray(processorOrKey)) {
      const nodeIds = processorOrKey.map((item) => this.#resolveNodeId(item, 'uploadResource'));
      const results = await Promise.all(
        nodeIds.map((nodeId) => this.#host.uploadNodeResource(nodeId, { slot, kind, meta, data })),
      );
      return results.every(Boolean);
    }
    const nodeId = this.#resolveNodeId(processorOrKey, 'uploadResource');
    return this.#host.uploadNodeResource(nodeId, { slot, kind, meta, data });
  }

  /** Hot-swap stereo interleaved Float32 PCM into a running sampler/slicer processor (`slot = 1`, `STEREO_PCM`) with zero graph rebuild. */
  async replaceSample(processorOrKey, pcm, sourceRate = 48000) {
    this.#requireReady();
    const nodeId = this.#resolveNodeId(processorOrKey, 'replaceSample');
    return this.#host.uploadNodeResource(nodeId, {
      slot: 1,
      kind: NODE_RESOURCE.STEREO_PCM,
      meta: [Number(sourceRate) || 48000],
      data: pcm,
    });
  }

  /** Export a generic `manifold-node-v1` resource slice (`CustomNode::export_resource`) from a processor. */
  async exportResource(processorOrKey, { slot = 0, kind, offset = 0, maxMeta = 0, maxData = 0 }) {
    this.#requireReady();
    const nodeId = this.#resolveNodeId(processorOrKey, 'exportResource');
    return this.#host.exportNodeResource(nodeId, { slot, kind, offset, maxMeta, maxData });
  }

  /** Copy a stopped `loopCapture` / `loopLayer` stereo PCM take through the bounded chunked snapshot path. */
  async snapshotLoop(processorOrKey) {
    this.#requireReady();
    const nodeId = this.#resolveNodeId(processorOrKey, 'snapshotLoop');
    return this.#host.snapshotLoop(nodeId);
  }

  /** Capture a rolling time window (seconds) from a `retrospectiveCapture` node through the bounded staging path. */
  async captureWindow(processorOrKey, window = 1) {
    this.#requireReady();
    const nodeId = this.#resolveNodeId(processorOrKey, 'captureWindow');
    return this.#host.captureWindow(nodeId, window);
  }

  /** Read the latest chronological stereo PCM window + stereo RMS/peak/correlation from an `audioTap` probe node. */
  async readTap(processorOrKey, frames = 512) {
    this.#requireReady();
    const nodeId = this.#resolveNodeId(processorOrKey, 'readTap');
    const clampedFrames = Math.max(16, Math.min(1024, Math.round(frames)));
    const fast = this.#host.readAudioTap?.(nodeId, clampedFrames);
    if (fast) return fast;
    const offset = Math.max(0, 1024 - clampedFrames);
    const [meters, exported] = await Promise.all([
      this.#host.readNodeMeters(nodeId, 5),
      this.#host.exportNodeResource(nodeId, {
        slot: 0,
        kind: NODE_RESOURCE.STEREO_PCM,
        offset,
        maxMeta: 3,
        maxData: clampedFrames * 2,
      }),
    ]);
    const raw = exported?.data ?? new Float32Array(0);
    const meta = exported?.meta ?? new Float32Array(0);
    const count = Math.floor(raw.length / 2);
    const left = new Float32Array(count);
    const right = new Float32Array(count);
    for (let i = 0; i < count; i++) {
      left[i] = raw[i * 2];
      right[i] = raw[i * 2 + 1];
    }
    return {
      sampleRate: meta[0] || this.#context.sampleRate || 48000,
      left,
      right,
      rmsL: meters[0] ?? 0,
      rmsR: meters[1] ?? 0,
      peakL: meters[2] ?? 0,
      peakR: meters[3] ?? 0,
      correlation: meters[4] ?? 0,
    };
  }

  /** Enable or disable universal opt-in zero-CPU idle sleep for bypassed/silent FX branches. */
  async setIdleSleep(enabled) {
    this.#requireReady();
    return this.#host.setIdleSleep(enabled);
  }

  /** Update the sample-accurate audio-thread host transport clock (`midiClip`, `clipPlayer`, `automationLane`, etc.). */
  async setTransport(patch = {}) {
    this.#requireReady();
    return this.#host.setTransport(patch);
  }

  /** Read the live audio-thread host transport state (exact PPQ when SAB is active). */
  getTransport() {
    this.#requireReady();
    return this.#host.getTransport();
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
