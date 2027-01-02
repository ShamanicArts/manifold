// @ts-self-types="./graph-workspace.d.ts"
import {
  assertCustomMatch,
  customConfig,
  getCustomNode,
  validateCustomSpec,
} from './custom-nodes.js';
import { PORT_CATALOG } from './catalog.generated.js';
import { validateSampleAsset, encodeSampleAsset } from './sample-assets.js';
import {
  CAPTURE_WINDOW_FIELDS,
  acceptsSampleAsset,
  compareEdge,
  comparePath,
  configuredNode,
  copy,
  exactKeys,
  fail,
  getPrimitive,
  nodeCapabilities,
  nodeParameters,
  nodePorts,
  record,
  stable,
  validArguments,
  validCaptureWindow,
  validateHostAssignments,
  validateHostBindings,
  validateIoLayout,
  validateNamedInstances,
  validateParameterEndpoints,
  validatePartialTarget,
  validateProjectControls,
} from './workspace-validation.js';
import { PortRef, NodeHandle } from './workspace-handles.js';

export { decodeSampleAsset, encodeSampleAsset } from './sample-assets.js';
export {
  GraphContractError,
  MAX_PARTIALS,
  MAX_TEMPORAL_FRAMES,
  getPrimitive,
  listPrimitives,
  nodeCapabilities,
  parameterValue,
  resolveParameterValue,
  validateHostAssignments,
  validateHostBindings,
  validateIoLayout,
  validateNamedInstances,
  validateParameterEndpoints,
  validatePartialTarget,
  validateProjectControls,
} from './workspace-validation.js';
export { NodeHandle, ParameterRef } from './workspace-handles.js';
export { LiveGraphSession, createLiveGraphSession } from './workspace-session.js';

const describedNodes = new WeakMap();
const ENDPOINT_PATH_RE = /^\/[A-Za-z0-9_-]+(?:\/[A-Za-z0-9_-]+)*$/;

export class GraphWorkspace {
  #nodes = new Map();
  #edges = new Map();
  #parameters = new Map();
  #omittedParameters = new Set();
  #endpoints = new Map();
  #endpointByTarget = new Map();
  #nodeParamSpecs = new Map();
  #hostBindings = new Map();
  #hostAssignments = new Map();
  #explicitHostBindings = false;
  #controls = new Map();
  #instances = new Map();
  #assets = new Map();
  #targets = new Map();
  #nodeResources = new Map();
  #sampleBindings = new Map();
  #generations = new Map();
  #revision = 0;
  #inputSource = 'none';
  #captureSources = [];
  #defaultCaptureSourceId = null;
  #selectedCaptureSourceId = null;
  #selectedCaptureNodeId = null;
  #sidechainSource = undefined;
  #captureWindow = {};
  #io = null;
  #idleSleep = false;
  #presets = [];
  #modulation = null;

  constructor() {
    this.#insert(1, 'input.raw');
    this.#insert(3, 'output');
  }

  get revision() {
    return this.#revision;
  }
  get input() {
    return this.find(1);
  }
  get output() {
    return this.find(3);
  }
  get ioLayout() {
    return this.#io;
  }
  get idleSleep() {
    return this.#idleSleep;
  }

  setIdleSleep(enabled) {
    const next = Boolean(enabled);
    if (this.#idleSleep !== next) {
      this.#idleSleep = next;
      this.#revision++;
    }
    return this;
  }

  setIoLayout(layout) {
    const checked = validateIoLayout(layout, [...this.#nodes.values()]);
    this.#io = checked;
    this.#revision++;
    return this;
  }

  setInputSource(source) {
    if (this.#io)
      fail('declared-io', 'Use declared input buses instead of the legacy input recipe');
    if (!['none', 'external'].includes(source)) {
      fail('invalid-input-source', 'Input source must be external or none');
    }
    if (this.#inputSource !== source) {
      this.#inputSource = source;
      this.#revision++;
    }
    return this;
  }

  setSidechainSource(source) {
    if (this.#io)
      fail('declared-io', 'Use declared input buses instead of the legacy sidechain recipe');
    if (!['none', 'oscillator', 'microphone'].includes(source)) {
      fail('invalid-sidechain-source', 'Sidechain source must be none, oscillator, or microphone');
    }
    if (this.#sidechainSource !== source) {
      this.#sidechainSource = source;
      this.#revision++;
    }
    return this;
  }

  configureCaptureWindow(settings) {
    if (!validCaptureWindow(settings)) {
      fail('invalid-capture-window', 'Capture window settings are outside the supported range');
    }
    this.#captureWindow = copy(settings);
    this.#revision++;
    return this;
  }

  registerCaptureSource(handle, name, kind = 'custom', id = null) {
    this.assertHandle(handle);
    if (
      !nodeCapabilities(handle).captureRing ||
      typeof name !== 'string' ||
      !name ||
      name.trim() !== name ||
      name.length > 80 ||
      !['input', 'sidechain', 'layer', 'custom'].includes(kind) ||
      this.#captureSources.some((source) => source.nodeId === handle.id)
    ) {
      fail(
        'invalid-capture-source',
        'Capture source needs a unique prepared capture node, name, and kind',
      );
    }
    const used = new Set(this.#captureSources.map((source) => source.id));
    const sourceId =
      id ??
      Array.from({ length: 256 }, (_, candidate) => candidate).find(
        (candidate) => !used.has(candidate),
      );
    if (!Number.isInteger(sourceId) || sourceId < 0 || sourceId > 255 || used.has(sourceId)) {
      fail('invalid-capture-source', 'Capture source ID must be a unique byte');
    }
    this.#captureSources.push({ id: sourceId, nodeId: handle.id, name, kind });
    this.#defaultCaptureSourceId ??= sourceId;
    this.#selectedCaptureSourceId ??= sourceId;
    this.#selectedCaptureNodeId = this.#captureSources.find(
      (source) => source.id === this.#selectedCaptureSourceId,
    ).nodeId;
    this.#revision++;
    return this;
  }

  selectCaptureSource(id) {
    if (!this.#captureSources.some((source) => source.id === id)) {
      fail('unknown-capture-source', 'Capture source ID is not registered');
    }
    if (this.#selectedCaptureSourceId !== id) {
      this.#selectedCaptureSourceId = id;
      this.#selectedCaptureNodeId = this.#captureSources.find((source) => source.id === id).nodeId;
      this.#revision++;
    }
    return this;
  }

  listCaptureSources() {
    return stable(this.#captureSources.map(copy));
  }

  static fromProject(project) {
    if (
      !record(project) ||
      Object.keys(project).some(
        (key) =>
          ![
            'format',
            'schemaVersion',
            'projectId',
            'signal',
            'endpoints',
            'hostBindings',
            'hostAssignments',
            'controls',
            'instances',
            'assets',
            'sampleBindings',
            'targets',
            'presets',
            'liveAuthoring',
            'stateVersion',
            'nodeResources',
            'modulation',
          ].includes(key),
      ) ||
      ['format', 'schemaVersion', 'projectId', 'signal'].some(
        (key) => !Object.hasOwn(project, key),
      ) ||
      project.format !== 'manifold.project' ||
      project.schemaVersion !== 1 ||
      project.projectId !== 'manifold.graph-workspace' ||
      (project.stateVersion !== undefined &&
        (!Number.isInteger(project.stateVersion) ||
          project.stateVersion < 1 ||
          project.stateVersion > 1))
    ) {
      fail('unsupported-project', 'Expected a plain graph-workspace project version 1');
    }
    const signal = project.signal;
    const required = ['inputs', 'outputs', 'nodes', 'connections', 'initialParameters'];
    const keys = Object.keys(signal ?? {});
    if (
      !record(signal) ||
      required.some((key) => !Object.hasOwn(signal, key)) ||
      keys.some(
        (key) =>
          ![
            ...required,
            'io',
            'inputSource',
            'sidechainSource',
            'captureSources',
            'defaultCaptureSourceId',
            'selectedCaptureSourceId',
            'selectedCaptureNodeId',
            'idleSleep',
            ...CAPTURE_WINDOW_FIELDS,
          ].includes(key),
      ) ||
      (signal.idleSleep !== undefined && typeof signal.idleSleep !== 'boolean') ||
      (signal.io === undefined && (signal.inputs !== 2 || signal.outputs !== 2)) ||
      !['none', 'external'].includes(signal.inputSource ?? 'none') ||
      (signal.sidechainSource !== undefined &&
        !['none', 'oscillator', 'microphone'].includes(signal.sidechainSource)) ||
      !Array.isArray(signal.nodes) ||
      !Array.isArray(signal.connections) ||
      !Array.isArray(signal.initialParameters)
    ) {
      fail('unsupported-project-fields', 'Expected a stereo graph with supported project fields');
    }
    if (signal.nodes.length < 2) {
      fail('project-size', 'Graph needs input and output boundaries');
    }
    const graph = new GraphWorkspace();
    graph.#inputSource = signal.inputSource ?? 'none';
    graph.#sidechainSource = signal.sidechainSource;
    graph.#idleSleep = Boolean(signal.idleSleep);
    graph.#captureWindow = Object.fromEntries(
      CAPTURE_WINDOW_FIELDS.filter((key) => signal[key] !== undefined).map((key) => [
        key,
        signal[key],
      ]),
    );
    if (!validCaptureWindow(graph.#captureWindow)) {
      fail('invalid-capture-window', 'Project capture window settings are invalid');
    }
    const seen = new Set();
    const customSpecs = new Map();
    for (const node of signal.nodes) {
      if (
        !record(node) ||
        !Number.isInteger(node.id) ||
        node.id < 1 ||
        node.id > 0xffffffff ||
        seen.has(node.id)
      ) {
        fail('invalid-project-node', 'Project has an unknown, duplicate, or invalid graph node');
      }
      seen.add(node.id);
      if (Object.hasOwn(node, 'customSpec')) {
        if (
          !exactKeys(node, ['id', 'type', 'config', 'customSpec']) ||
          node.id === 1 ||
          node.id === 3 ||
          node.type !== node.customSpec?.typeId
        ) {
          fail('invalid-project-node', 'Invalid custom graph node');
        }
        // Portable documents can be inspected before a host loads its factories.
        // Keep embedded metadata local to this graph, even on a failed import.
        try {
          const spec = validateCustomSpec(node.customSpec);
          const known = customSpecs.get(node.type) ?? getCustomNode(node.type)?.customSpec;
          if (known) assertCustomMatch(known, spec);
          customSpecs.set(node.type, spec);
          graph.#insert(node.id, node.type, {
            ...node,
            config: customConfig(node.config),
            customSpec: spec,
          });
        } catch (error) {
          fail('invalid-project-node', error.message);
        }
        continue;
      }
      // Early granular and look-back FX projects predate optional trailing constructor
      // words. Keep the saved shape until an author explicitly configures the option.
      if (
        ((node.type === 'granulator' || node.type === 'reverse-delay' || node.type === 'stutter') &&
          exactKeys(node, ['id', 'type']) &&
          node.id !== 1 &&
          node.id !== 3) ||
        (node.type === 'micro-looper' &&
          exactKeys(node, ['id', 'type', 'a']) &&
          node.id !== 1 &&
          node.id !== 3 &&
          validArguments(node.type, { ...PORT_CATALOG[node.type].args, ...node }))
      ) {
        graph.#insert(node.id, node.type, copy(node));
        continue;
      }
      const spec = Object.hasOwn(PORT_CATALOG, node.type) ? PORT_CATALOG[node.type] : undefined;
      if (
        !spec ||
        !exactKeys(node, ['id', 'type', ...Object.keys(spec.args)]) ||
        !validArguments(node.type, node)
      ) {
        fail('invalid-project-node', 'Project has an unknown, duplicate, or invalid graph node');
      }
      if (node.id === 1 || node.id === 3) {
        if (node.type !== (node.id === 1 ? 'input.raw' : 'output')) {
          fail('invalid-project-boundary', 'Project boundary IDs have the wrong type');
        }
      } else {
        const config = Object.fromEntries(
          Object.entries(PORT_CATALOG[node.type].configuration).map(([name, field]) => [
            name,
            node[field.argument],
          ]),
        );
        graph.add(node.type, { id: node.id, config });
      }
    }
    if (!seen.has(1) || !seen.has(3))
      fail('missing-project-boundary', 'Project needs input and output boundary nodes');
    if (
      signal.captureSources !== undefined ||
      signal.defaultCaptureSourceId !== undefined ||
      signal.selectedCaptureSourceId !== undefined
    ) {
      if (!Array.isArray(signal.captureSources) || signal.captureSources.length < 1) {
        fail('invalid-capture-sources', 'Project capture registry must contain a source');
      }
      for (const source of signal.captureSources) {
        if (!exactKeys(source, ['id', 'nodeId', 'name', 'kind'])) {
          fail('invalid-capture-source', 'Project capture source has invalid fields');
        }
        const handle = graph.find(source.nodeId);
        if (!handle) fail('invalid-capture-source', 'Project capture source node is missing');
        graph.registerCaptureSource(handle, source.name, source.kind, source.id);
      }
      if (
        !graph.#captureSources.some((source) => source.id === signal.defaultCaptureSourceId) ||
        !graph.#captureSources.some(
          (source) =>
            source.id === signal.selectedCaptureSourceId &&
            source.nodeId === signal.selectedCaptureNodeId,
        )
      ) {
        fail('invalid-capture-source', 'Project capture selection does not match its registry');
      }
      graph.#defaultCaptureSourceId = signal.defaultCaptureSourceId;
      graph.selectCaptureSource(signal.selectedCaptureSourceId);
    } else if (signal.selectedCaptureNodeId !== undefined) {
      const handle = graph.find(signal.selectedCaptureNodeId);
      if (!handle || !nodeCapabilities(handle).captureRing) {
        fail('invalid-capture-source', 'Selected capture node is missing');
      }
      graph.#selectedCaptureNodeId = signal.selectedCaptureNodeId;
    }
    if (project.assets !== undefined) {
      if (!Array.isArray(project.assets)) {
        fail('invalid-assets', 'Expected PCM assets');
      }
      for (const asset of project.assets) {
        const node = graph.find(asset?.nodeId);
        if (!node || !acceptsSampleAsset(graph.#nodes.get(node.id)) || graph.#assets.has(node.id)) {
          fail('invalid-asset-node', 'PCM asset needs a unique compatible graph node');
        }
        let portable;
        try {
          portable = validateSampleAsset(asset);
        } catch {
          fail('invalid-asset', 'Sample asset has invalid metadata or PCM');
        }
        if (portable.nodeId !== node.id)
          fail('invalid-asset-node', 'PCM asset node changed during validation');
        graph.#assets.set(node.id, portable);
      }
    }
    if (project.targets !== undefined) {
      if (!Array.isArray(project.targets)) fail('invalid-targets', 'Expected partial targets');
      for (const target of project.targets) {
        const node = graph.find(target?.nodeId);
        if (!node) fail('invalid-target-node', 'Partial target needs a graph node');
        const validated = validatePartialTarget(graph.#nodes.get(node.id), target);
        const key = `${node.id}:${validated.target}`;
        if (graph.#targets.has(key)) fail('invalid-target-node', 'One partial set per node target');
        graph.#targets.set(key, validated);
      }
    }
    if (project.nodeResources !== undefined) {
      if (!Array.isArray(project.nodeResources))
        fail('invalid-node-resources', 'Expected nodeResources array');
      for (const entry of project.nodeResources) {
        const node = graph.find(entry?.nodeId);
        if (!node) fail('invalid-node-resource', 'Node resource needs a graph node');
        const slot = entry.slot ?? 0;
        const kind = entry.kind;
        const meta = entry.meta ?? [];
        const data = entry.data;
        if (
          !Number.isInteger(slot) ||
          slot < 0 ||
          !Number.isInteger(kind) ||
          kind <= 0 ||
          !Array.isArray(meta) ||
          !Array.isArray(data) ||
          meta.some((v) => typeof v !== 'number' || !Number.isFinite(v)) ||
          data.some((v) => typeof v !== 'number' || !Number.isFinite(v))
        ) {
          fail(
            'invalid-node-resource',
            'Node resource expects integer kind/slot and finite arrays',
          );
        }
        const key = `${node.id}:${slot}:${kind}`;
        graph.#nodeResources.set(key, {
          nodeId: node.id,
          slot,
          kind,
          meta: [...meta],
          data: [...data],
        });
      }
    }
    if (project.sampleBindings !== undefined) {
      if (!Array.isArray(project.sampleBindings)) {
        fail('invalid-sample-bindings', 'Expected sample bindings');
      }
      for (const binding of project.sampleBindings) {
        if (
          !exactKeys(binding, ['sourceNodeId', 'nodeId']) ||
          !Number.isInteger(binding.sourceNodeId) ||
          !Number.isInteger(binding.nodeId) ||
          !graph.#assets.has(binding.sourceNodeId) ||
          !nodeCapabilities(graph.find(binding.sourceNodeId)).supportsSampleSharing ||
          !nodeCapabilities(graph.find(binding.nodeId)).supportsSampleSharing ||
          binding.sourceNodeId === binding.nodeId ||
          graph.#assets.has(binding.nodeId) ||
          graph.#sampleBindings.has(binding.nodeId)
        ) {
          fail(
            'invalid-sample-binding',
            'Sample binding needs one source asset and a distinct unbound region',
          );
        }
        graph.#sampleBindings.set(binding.nodeId, binding.sourceNodeId);
      }
    }
    for (const edge of signal.connections) {
      if (
        !(
          exactKeys(edge, ['from', 'to', 'inputPort']) ||
          exactKeys(edge, ['from', 'outputPort', 'to', 'inputPort'])
        ) ||
        !Number.isInteger(edge.from) ||
        !Number.isInteger(edge.to) ||
        !Number.isInteger(edge.inputPort) ||
        !Number.isInteger(edge.outputPort ?? 0)
      ) {
        fail('invalid-project-edge', 'Project connection has invalid indices or fields');
      }
      const from = graph.find(edge.from);
      const to = graph.find(edge.to);
      const output = from && graph.describeNode(from).outputs[edge.outputPort ?? 0];
      const input = to && graph.describeNode(to).inputs[edge.inputPort];
      if (!output || !input)
        fail('invalid-project-edge', 'Project connection refers to a missing node or port');
      graph.connect(from.output(output.name), to.input(input.name));
    }
    const parameters = new Set();
    for (const entry of signal.initialParameters) {
      if (
        !exactKeys(entry, ['nodeId', 'id', 'value']) ||
        !Number.isInteger(entry.nodeId) ||
        !Number.isInteger(entry.id)
      ) {
        fail('invalid-project-parameter', 'Project parameter has invalid fields');
      }
      const handle = graph.find(entry.nodeId);
      const key = `${entry.nodeId}:${entry.id}`;
      if (!handle || parameters.has(key) || !graph.#parameters.has(key)) {
        fail('invalid-project-parameter', 'Project parameter is unknown or repeated');
      }
      parameters.add(key);
      graph.setParameter(handle, entry.id, entry.value);
    }
    for (const key of graph.#parameters.keys()) {
      if (parameters.has(key)) continue;
      const [nodeId, id] = key.split(':').map(Number);
      const nodeType = graph.find(nodeId)?.type;
      if (
        (nodeType === 'sample-region' && id >= 9 && id <= 12) ||
        (nodeType === 'wavetable-osc' && id >= 11 && id <= 15) ||
        (nodeType === 'eq8' && id >= 42 && id <= 57) ||
        (nodeType === 'gain-computer' && id === 7) ||
        (nodeType === 'midi-clip' && id === 8) ||
        (nodeType === 'svf' && id === 3) ||
        (nodeType === 'modulated-svf' && id === 4) ||
        (nodeType === 'lfo' && id >= 2 && id <= 6) ||
        (nodeType === 'euclidean-seq' && id >= 12 && id <= 13) ||
        ((nodeType === 'step-sequencer' || nodeType === 'step-sequencer-v2') && id === 8) ||
        (nodeType === 'turing-machine' && id >= 10 && id <= 12) ||
        (nodeType === 'markov-melody' && id >= 10 && id <= 11) ||
        (nodeType === 'chord-engine' && id >= 7 && id <= 9) ||
        (nodeType === 'midi-scale-quantizer' && id >= 3 && id <= 4) ||
        (nodeType === 'cv-quantizer' && id >= 3 && id <= 4) ||
        (nodeType === 'granulator' && id === 11) ||
        (nodeType === 'stutter' && id >= 8 && id <= 9) ||
        (nodeType === 'chorus' && id >= 7 && id <= 8) ||
        (nodeType === 'phaser' && id >= 5 && id <= 6) ||
        (nodeType === 'harmonic-fm-shifter' && id === 4) ||
        (nodeType === 'phase-vocoder' && id === 5) ||
        (nodeType === 'sample-instrument' && id === 14) ||
        (nodeType === 'compressor' && (id === 2 || id === 3 || id === 11))
      ) {
        graph.#omittedParameters.add(key);
      } else {
        fail('missing-project-parameter', 'Project must specify every initial parameter');
      }
    }
    for (const endpoint of validateParameterEndpoints(graph.snapshot(), project.endpoints ?? [])) {
      graph.#endpoints.set(endpoint.path, endpoint);
      graph.#endpointByTarget.set(`${endpoint.nodeId}:${endpoint.id}`, endpoint);
    }
    graph.#explicitHostBindings =
      Object.hasOwn(project, 'hostBindings') || Object.hasOwn(project, 'hostAssignments');
    for (const assignment of validateHostAssignments(project.hostAssignments ?? [])) {
      graph.#hostAssignments.set(assignment.slot, assignment);
    }
    for (const binding of validateHostBindings(graph.snapshot(), project.hostBindings ?? [])) {
      const assignment = graph.#hostAssignments.get(binding.slot);
      const endpoint = assignment && graph.findParameter(assignment.path);
      if (
        assignment?.path !== undefined &&
        (!endpoint || endpoint.nodeId !== binding.nodeId || endpoint.id !== binding.id)
      )
        fail('reserved-host-slot', `Automation slot belongs to ${assignment.path}`);
      graph.#hostBindings.set(binding.slot, binding);
    }
    for (const control of validateProjectControls(
      project.controls ?? [],
      project.endpoints ?? [],
    )) {
      graph.#controls.set(control.path, control);
    }
    for (const instance of validateNamedInstances(graph.snapshot(), project.instances ?? [])) {
      graph.#instances.set(instance.path, instance.nodeId);
    }
    if (project.presets !== undefined) {
      graph.setPresets(project.presets);
    }
    if (project.modulation !== undefined) {
      graph.setModulation(project.modulation);
    }
    if (signal.io !== undefined) {
      graph.setIoLayout(signal.io);
      if (
        signal.inputs !== signal.io.inputs.reduce((sum, b) => sum + b.channels, 0) ||
        signal.outputs !== signal.io.outputs.reduce((sum, b) => sum + b.channels, 0)
      )
        fail('invalid-io', 'I/O channel totals disagree');
    }
    graph.toProject();
    graph.#revision = 0;
    return graph;
  }

  #insert(id, type, node = { id, type, ...PORT_CATALOG[type].args }) {
    const generation = (this.#generations.get(id) ?? 0) + 1;
    this.#generations.set(id, generation);
    this.#nodes.set(id, node);
    this.#nodeParamSpecs.delete(id);
    for (const parameter of nodeParameters(node)) {
      this.#parameters.set(`${id}:${parameter.id}`, {
        nodeId: id,
        id: parameter.id,
        value: parameter.default,
      });
    }
    return new NodeHandle(this, id, generation, type);
  }

  /** Clone document state without decoding immutable sample assets again. */
  fork() {
    const next = new GraphWorkspace();
    next.#nodes = new Map(this.#nodes);
    next.#edges = new Map(this.#edges);
    next.#parameters = new Map(this.#parameters);
    next.#omittedParameters = new Set(this.#omittedParameters);
    next.#endpoints = new Map(this.#endpoints);
    next.#endpointByTarget = new Map(this.#endpointByTarget);
    next.#nodeParamSpecs = new Map(this.#nodeParamSpecs);
    next.#hostBindings = new Map(this.#hostBindings);
    next.#hostAssignments = new Map(this.#hostAssignments);
    next.#explicitHostBindings = this.#explicitHostBindings;
    next.#controls = new Map(this.#controls);
    next.#instances = new Map(this.#instances);
    next.#assets = new Map(this.#assets);
    next.#targets = new Map(this.#targets);
    next.#nodeResources = new Map(this.#nodeResources);
    next.#sampleBindings = new Map(this.#sampleBindings);
    next.#presets = this.#presets.map(copy);
    next.#modulation = this.#modulation ? copy(this.#modulation) : null;
    next.#generations = new Map(this.#generations);
    next.#revision = this.#revision;
    next.#inputSource = this.#inputSource;
    next.#captureSources = this.#captureSources.map(copy);
    next.#defaultCaptureSourceId = this.#defaultCaptureSourceId;
    next.#selectedCaptureSourceId = this.#selectedCaptureSourceId;
    next.#selectedCaptureNodeId = this.#selectedCaptureNodeId;
    next.#sidechainSource = this.#sidechainSource;
    next.#captureWindow = copy(this.#captureWindow);
    next.#io = this.#io;
    return next;
  }

  setSampleAsset(handle, stereo, sourceRate, label = '') {
    this.assertHandle(handle);
    if (!acceptsSampleAsset(this.#nodes.get(handle.id))) {
      fail('invalid-asset-node', 'PCM needs a sample, loop or custom node');
    }
    if (this.#sampleBindings.has(handle.id)) {
      fail('invalid-asset-node', 'Remove the shared sample binding before assigning PCM');
    }
    let asset;
    try {
      asset = encodeSampleAsset(handle.id, stereo, sourceRate, label);
    } catch {
      fail('invalid-asset', 'Sample asset has invalid metadata or PCM');
    }
    this.#assets.set(handle.id, asset);
    this.#revision++;
    return this;
  }

  removeSampleAsset(handle) {
    this.assertHandle(handle);
    if (this.#assets.delete(handle.id)) {
      for (const [target, source] of this.#sampleBindings) {
        if (source === handle.id) this.#sampleBindings.delete(target);
      }
      this.#revision++;
    }
    return this;
  }

  bindSampleAsset(source, target) {
    this.assertHandle(source);
    this.assertHandle(target);
    if (
      !nodeCapabilities(source).supportsSampleSharing ||
      !nodeCapabilities(target).supportsSampleSharing ||
      source.id === target.id ||
      !this.#assets.has(source.id) ||
      this.#assets.has(target.id)
    ) {
      fail('invalid-sample-binding', 'Bind a region with PCM to a distinct unowned region');
    }
    if (this.#sampleBindings.get(target.id) !== source.id) {
      this.#sampleBindings.set(target.id, source.id);
      this.#revision++;
    }
    return this;
  }

  unbindSampleAsset(target) {
    this.assertHandle(target);
    if (this.#sampleBindings.delete(target.id)) this.#revision++;
    return this;
  }

  listSampleBindings() {
    return stable(
      [...this.#sampleBindings]
        .sort((a, b) => a[0] - b[0])
        .map(([nodeId, sourceNodeId]) => ({ sourceNodeId, nodeId })),
    );
  }

  setPresets(presets) {
    if (!Array.isArray(presets)) fail('invalid-presets', 'Presets must be an array');
    const seen = new Set();
    const cleaned = [];
    for (const entry of presets) {
      if (
        !record(entry) ||
        !Object.hasOwn(entry, 'name') ||
        !Object.hasOwn(entry, 'values') ||
        Object.keys(entry).some((key) => !['name', 'values', 'modRoutes'].includes(key))
      )
        fail('invalid-presets', 'Each preset needs { name, values, modRoutes? }');
      if (typeof entry.name !== 'string' || !entry.name.trim() || seen.has(entry.name))
        fail(
          'invalid-presets',
          `Preset needs a unique non-empty name (got ${JSON.stringify(entry.name)})`,
        );
      seen.add(entry.name);
      if (!record(entry.values))
        fail('invalid-presets', `Preset "${entry.name}" values must be an object`);
      const values = {};
      for (const [path, value] of Object.entries(entry.values)) {
        if (!path.startsWith('/') || typeof value !== 'number' || !Number.isFinite(value))
          fail('invalid-presets', `Preset "${entry.name}" has invalid value for ${path}`);
        values[path] = value;
      }
      let modRoutes;
      if (entry.modRoutes !== undefined) {
        if (!Array.isArray(entry.modRoutes))
          fail('invalid-presets', `Preset "${entry.name}" modRoutes must be an array`);
        modRoutes = entry.modRoutes.map((route) => copy(route));
      }
      cleaned.push({
        name: entry.name,
        values,
        ...(modRoutes !== undefined ? { modRoutes } : {}),
      });
    }
    this.#presets = cleaned;
    this.#revision++;
    return this;
  }

  listPresets() {
    return stable(this.#presets.map(copy));
  }

  setModulation(modulation) {
    if (modulation == null) {
      this.#modulation = null;
      this.#revision++;
      return this;
    }
    if (!record(modulation))
      fail('invalid-modulation', 'modulation expects { sources?, routes?, telemetryActive? }');
    const sources = Array.isArray(modulation.sources) ? modulation.sources.map(copy) : [];
    const routes = Array.isArray(modulation.routes) ? modulation.routes.map(copy) : [];
    const telemetryActive =
      modulation.telemetryActive !== undefined ? Boolean(modulation.telemetryActive) : undefined;
    this.#modulation =
      sources.length || routes.length || telemetryActive !== undefined
        ? {
            sources,
            routes,
            ...(telemetryActive !== undefined ? { telemetryActive } : {}),
          }
        : null;
    this.#revision++;
    return this;
  }

  getModulation() {
    return this.#modulation ? stable(copy(this.#modulation)) : null;
  }

  listSampleAssets() {
    return stable([...this.#assets.values()].sort((a, b) => a.nodeId - b.nodeId).map(copy));
  }

  /** Author the partial set a sine bank (target 0) or Main voice bank target plays. */
  partials(handle, set) {
    this.assertHandle(handle);
    const validated = validatePartialTarget(this.#nodes.get(handle.id), {
      nodeId: handle.id,
      target: set?.target ?? 0,
      fundamental: set?.fundamental,
      values:
        set?.values ??
        (set?.partials ?? []).flatMap((partial) =>
          Array.isArray(partial)
            ? partial
            : [
                partial.frequency,
                partial.amplitude,
                partial.phase ?? 0,
                partial.decay ?? partial.decayRate ?? 0,
              ],
        ),
    });
    this.#targets.set(`${handle.id}:${validated.target}`, validated);
    this.#revision++;
    return this;
  }

  removePartials(handle, target = 0) {
    this.assertHandle(handle);
    if (this.#targets.delete(`${handle.id}:${target}`)) this.#revision++;
    return this;
  }

  listPartialTargets() {
    return stable(
      [...this.#targets.values()]
        .sort((a, b) => a.nodeId - b.nodeId || a.target - b.target)
        .map(copy),
    );
  }

  resource(handle, { slot = 0, kind, meta = [], data }) {
    this.assertHandle(handle);
    if (
      !Number.isInteger(slot) ||
      slot < 0 ||
      !Number.isInteger(kind) ||
      kind <= 0 ||
      !Array.isArray(meta) ||
      !Array.isArray(data) ||
      meta.some((v) => typeof v !== 'number' || !Number.isFinite(v)) ||
      data.some((v) => typeof v !== 'number' || !Number.isFinite(v))
    ) {
      fail(
        'invalid-node-resource',
        'resource expects { slot?, kind, meta?, data } with finite numbers',
      );
    }
    this.#nodeResources.set(`${handle.id}:${slot}:${kind}`, {
      nodeId: handle.id,
      slot,
      kind,
      meta: [...meta],
      data: [...data],
    });
    this.#revision++;
    return this;
  }

  listNodeResources() {
    return stable(
      [...this.#nodeResources.values()]
        .sort((a, b) => a.nodeId - b.nodeId || a.slot - b.slot || a.kind - b.kind)
        .map(copy),
    );
  }

  assertHandle(handle) {
    if (
      !(handle instanceof NodeHandle) ||
      handle.graph !== this ||
      this.#generations.get(handle.id) !== handle.generation ||
      this.#nodes.get(handle.id)?.type !== handle.type
    ) {
      fail('stale-handle', 'Node handle does not refer to a current graph instance');
    }
  }

  /** Actual configured ports and parameters, shared by lookup and mutation. */
  describeNode(handle) {
    this.assertHandle(handle);
    const node = this.#nodes.get(handle.id);
    let described = describedNodes.get(node);
    if (!described) {
      described = stable({
        ...copy(node),
        ...copy(nodePorts(node)),
        parameters: copy(nodeParameters(node)),
      });
      describedNodes.set(node, described);
    }
    return described;
  }

  #assertPort(ref, direction) {
    if (
      !(ref instanceof PortRef) ||
      ref.graph !== this ||
      ref.direction !== direction ||
      this.#generations.get(ref.nodeId) !== ref.generation ||
      !this.#nodes.has(ref.nodeId) ||
      nodePorts(this.#nodes.get(ref.nodeId))[direction][ref.index]?.name !== ref.name
    ) {
      fail('stale-port', `Expected a current ${direction} port from this graph`);
    }
  }

  add(type, { id, config = {} } = {}) {
    const spec = getPrimitive(type);
    if (!Number.isInteger(id) || id < 1 || id > 0xffffffff || this.#nodes.has(id)) {
      fail(
        'invalid-id',
        'Node ID must be an unused integer in the unsigned 32-bit node ID format',
        { id },
      );
    }
    if (type === 'output' || id === 1 || id === 3) {
      fail('reserved-boundary', 'Input and output boundary nodes have fixed IDs');
    }
    const base = spec.customSpec
      ? { id, type, customSpec: spec.customSpec }
      : { id, type, ...spec.args };
    const node = configuredNode(type, base, config);
    const handle = this.#insert(id, type, node);
    this.#revision++;
    return handle;
  }

  /** Structural configuration: publish through a graph transaction while running. */
  configure(handle, config) {
    this.assertHandle(handle);
    const previous = this.#nodes.get(handle.id),
      next = configuredNode(handle.type, previous, config);
    if (Object.keys(next).some((key) => next[key] !== previous[key])) {
      if (handle.type === 'mixer') {
        const supported = new Set(nodeParameters(next).map((parameter) => parameter.id));
        if (
          [...this.#edges.values()].some(
            (edge) => edge.to === handle.id && edge.inputPort >= next.a,
          ) ||
          [...this.#endpoints.values(), ...this.#hostBindings.values()].some(
            (entry) => entry.nodeId === handle.id && !supported.has(entry.id),
          )
        ) {
          fail(
            'configuration-in-use',
            'Remove cables and published parameters before removing their ports',
          );
        }
        for (const [key, parameter] of this.#parameters)
          if (parameter.nodeId === handle.id && !supported.has(parameter.id)) {
            this.#parameters.delete(key);
            this.#omittedParameters.delete(key);
          }
        for (const parameter of nodeParameters(next)) {
          const key = `${handle.id}:${parameter.id}`;
          if (!this.#parameters.has(key))
            this.#parameters.set(key, {
              nodeId: handle.id,
              id: parameter.id,
              value: parameter.default,
            });
        }
      }
      this.#nodes.set(handle.id, next);
      this.#nodeParamSpecs.delete(handle.id);
      this.#revision++;
    }
    return this;
  }

  /** Capture rings only; PCM, staging and other kernels add host-specific costs. */
  captureRingBytes(sampleRate) {
    if (
      !Number.isFinite(sampleRate) ||
      sampleRate <= 1 ||
      !Number.isFinite(Math.fround(sampleRate))
    ) {
      fail('invalid-sample-rate', 'Resource preparation requires a finite sample rate');
    }
    let bytes = 0;
    for (const node of this.#nodes.values())
      if (nodeCapabilities(node).captureRing) {
        bytes +=
          Math.max(1, Math.round(Math.fround(Math.fround(sampleRate) * Math.fround(node.a)))) * 8;
        if (!Number.isSafeInteger(bytes))
          fail('resource-size-overflow', 'Capture storage size cannot be represented');
      }
    return bytes;
  }

  find(id) {
    const node = this.#nodes.get(id);
    return node ? new NodeHandle(this, id, this.#generations.get(id), node.type) : undefined;
  }

  connect(from, to) {
    this.#assertPort(from, 'outputs');
    this.#assertPort(to, 'inputs');
    if (from.signal !== to.signal) {
      fail('signal-mismatch', `${from.signal} cannot connect to ${to.signal}`, {
        from: from.nodeId,
        to: to.nodeId,
        node: to.nodeId,
        port: to.name,
        inputPort: to.index,
        expectedSignal: to.signal,
        actualSignal: from.signal,
      });
    }
    const key = `${to.nodeId}:${to.index}`;
    const existing = this.#edges.get(key);
    if (existing) {
      const existingFromNode = this.#nodes.get(existing.from);
      fail('occupied-input', 'Graph input is already connected', {
        to: to.nodeId,
        node: to.nodeId,
        port: to.name,
        inputPort: to.index,
        occupiedBy: {
          nodeId: existing.from,
          nodeType: existingFromNode?.type ?? null,
          outputPort: existing.outputPort,
        },
      });
    }
    const descendants = new Set([to.nodeId]);
    const parentOf = new Map();
    const queue = [to.nodeId];
    for (let i = 0; i < queue.length; i++) {
      for (const edge of this.#edges.values()) {
        // Edges into a cv-feedback node impose no ordering (one-block delay).
        if (
          edge.from === queue[i] &&
          !descendants.has(edge.to) &&
          this.#nodes.get(edge.to)?.type !== 'cv-feedback'
        ) {
          descendants.add(edge.to);
          parentOf.set(edge.to, queue[i]);
          queue.push(edge.to);
        }
      }
    }
    // A cv-feedback node reads its source one block late, so an edge into it
    // closes no cycle; the Rust compiler applies the same exemption.
    if (descendants.has(from.nodeId) && this.#nodes.get(to.nodeId).type !== 'cv-feedback') {
      const pathById = new Map();
      for (const [instPath, instNodeId] of this.#instances) pathById.set(instNodeId, instPath);
      const labelNode = (id) => {
        const instPath = pathById.get(id);
        const type = this.#nodes.get(id)?.type ?? 'node';
        return instPath ? `${instPath.split('/').pop()}#${id}(${type})` : `#${id}(${type})`;
      };
      const chain = [from.nodeId];
      let cursor = from.nodeId;
      while (cursor !== to.nodeId && parentOf.has(cursor)) {
        cursor = parentOf.get(cursor);
        chain.push(cursor);
      }
      chain.reverse();
      chain.push(to.nodeId);
      const pathText = chain.map(labelNode).join(' -> ');
      fail(
        'cycle',
        `Connection ${labelNode(from.nodeId)}.${from.name} -> ${labelNode(to.nodeId)}.${to.name} would create a graph cycle: ${pathText}`,
        { from: from.nodeId, to: to.nodeId, path: chain },
      );
    }
    this.#edges.set(key, {
      from: from.nodeId,
      outputPort: from.index,
      to: to.nodeId,
      inputPort: to.index,
    });
    this.#revision++;
    return this;
  }

  disconnect(to) {
    this.#assertPort(to, 'inputs');
    if (this.#edges.delete(`${to.nodeId}:${to.index}`)) this.#revision++;
    return this;
  }

  remove(handle) {
    this.assertHandle(handle);
    if (
      this.#io &&
      (this.#io.inputBindings.some((b) => b.nodeId === handle.id) ||
        this.#io.outputBindings.some((b) => b?.nodeId === handle.id))
    ) {
      fail('io-in-use', 'Remove host channel bindings before removing this node');
    }
    if (handle.id === 1 || handle.id === 3)
      fail('reserved-boundary', 'Boundary nodes cannot be removed');
    // Preserve named ownership even when opening an older explicit contract.
    for (const [slot, binding] of this.#hostBindings)
      if (binding.nodeId === handle.id) {
        const endpoint = this.listParameters().find(
          (p) => p.nodeId === handle.id && p.id === binding.id,
        );
        if (!this.#hostAssignments.has(slot))
          this.reserveHostSlots([{ slot, ...(endpoint ? { path: endpoint.path } : {}) }]);
      }
    this.#nodes.delete(handle.id);
    this.#nodeParamSpecs.delete(handle.id);
    if (this.#captureSources.some((source) => source.nodeId === handle.id)) {
      this.#captureSources = this.#captureSources.filter((source) => source.nodeId !== handle.id);
      if (
        this.#defaultCaptureSourceId !== null &&
        !this.#captureSources.some((source) => source.id === this.#defaultCaptureSourceId)
      ) {
        this.#defaultCaptureSourceId = this.#captureSources[0]?.id ?? null;
      }
      if (
        this.#selectedCaptureSourceId !== null &&
        !this.#captureSources.some((source) => source.id === this.#selectedCaptureSourceId)
      ) {
        this.#selectedCaptureSourceId = this.#defaultCaptureSourceId;
      }
      this.#selectedCaptureNodeId =
        this.#captureSources.find((source) => source.id === this.#selectedCaptureSourceId)
          ?.nodeId ?? null;
    }
    if (this.#selectedCaptureNodeId === handle.id) this.#selectedCaptureNodeId = null;
    this.#assets.delete(handle.id);
    for (const key of this.#targets.keys()) {
      if (key.startsWith(`${handle.id}:`)) this.#targets.delete(key);
    }
    for (const key of this.#nodeResources.keys()) {
      if (key.startsWith(`${handle.id}:`)) this.#nodeResources.delete(key);
    }
    for (const [target, source] of this.#sampleBindings) {
      if (source === handle.id || target === handle.id) this.#sampleBindings.delete(target);
    }
    for (const key of this.#parameters.keys()) {
      if (key.startsWith(`${handle.id}:`)) {
        this.#parameters.delete(key);
        this.#omittedParameters.delete(key);
      }
    }
    for (const [path, endpoint] of this.#endpoints) {
      if (endpoint.nodeId === handle.id) {
        this.#endpoints.delete(path);
        this.#endpointByTarget.delete(`${endpoint.nodeId}:${endpoint.id}`);
      }
    }
    for (const [slot, binding] of this.#hostBindings) {
      if (binding.nodeId === handle.id) this.#hostBindings.delete(slot);
    }
    for (const [path, nodeId] of this.#instances) {
      if (nodeId === handle.id) this.#instances.delete(path);
    }
    for (const [key, edge] of this.#edges) {
      if (edge.from === handle.id || edge.to === handle.id) this.#edges.delete(key);
    }
    this.#revision++;
    return this;
  }

  parameterValueOf(nodeId, id) {
    const key = `${nodeId}:${id}`;
    return this.#parameters.get(key)?.value;
  }

  #paramSpecFor(nodeId, id) {
    let specs = this.#nodeParamSpecs.get(nodeId);
    if (!specs) {
      const node = this.#nodes.get(nodeId);
      if (!node) return undefined;
      specs = new Map();
      for (const parameter of nodeParameters(node)) {
        specs.set(
          parameter.id,
          parameter.choices
            ? {
                ...parameter,
                choiceSet: new Set(
                  parameter.choiceValues ?? parameter.choices.map((_, index) => index),
                ),
              }
            : parameter,
        );
      }
      this.#nodeParamSpecs.set(nodeId, specs);
    }
    return specs.get(id);
  }

  setParameter(handle, id, value) {
    this.assertHandle(handle);
    const spec = this.#paramSpecFor(handle.id, id);
    if (!spec) {
      const node = this.#nodes.get(handle.id);
      const validMembers = node
        ? nodeParameters(node).map((p) => (p.name ? `${p.name} (#${p.id})` : `#${p.id}`))
        : [];
      fail('invalid-parameter', `Unknown ${handle.type} parameter ${id}`, {
        nodeId: handle.id,
        nodeType: handle.type,
        id,
        value,
        validMembers,
      });
    }
    const paramLabel = spec.name ? `${handle.type}.${spec.name}` : `${handle.type} parameter ${id}`;
    const choiceValues = spec.choices
      ? (spec.choiceValues ?? spec.choices.map((_, index) => index))
      : null;
    if (
      !Number.isFinite(value) ||
      (spec.discrete && !Number.isInteger(value)) ||
      (spec.choices
        ? !Number.isInteger(value) || !spec.choiceSet.has(value)
        : value < spec.min || value > spec.max)
    ) {
      const bounds = { min: spec.min, max: spec.max };
      let message;
      if (spec.choices) {
        const listed = spec.choices
          .map((label, index) => `${choiceValues[index]}:${JSON.stringify(label)}`)
          .join(', ');
        message = `Invalid ${paramLabel} = ${value}; expected one of [${listed}]`;
      } else if (spec.discrete && !Number.isInteger(value)) {
        message = `Invalid ${paramLabel} = ${value}; expected integer in [${spec.min}..${spec.max}]`;
      } else {
        message = `Invalid ${paramLabel} = ${value} out of [${spec.min}..${spec.max}]`;
      }
      fail('invalid-parameter', message, {
        nodeId: handle.id,
        nodeType: handle.type,
        id,
        parameter: spec.name ?? null,
        value,
        ...(spec.discrete ? { discrete: true } : {}),
        bounds,
        ...(spec.choices ? { choices: [...spec.choices], choiceValues: [...choiceValues] } : {}),
      });
    }
    const key = `${handle.id}:${id}`;
    const endpoint = this.#endpointByTarget.get(key);
    if (endpoint && !spec.discrete && !spec.choices && Number.isFinite(value)) {
      const lowTol = Math.max(1e-6, Math.abs(endpoint.min) * 1e-6);
      const highTol = Math.max(1e-6, Math.abs(endpoint.max) * 1e-6);
      if (value < endpoint.min && endpoint.min - value <= lowTol) value = endpoint.min;
      if (value > endpoint.max && value - endpoint.max <= highTol) value = endpoint.max;
    }
    if (endpoint && (value < endpoint.min || value > endpoint.max)) {
      fail(
        'invalid-parameter',
        `Value ${value} exceeds published range [${endpoint.min}..${endpoint.max}] for ${endpoint.path}`,
        {
          nodeId: handle.id,
          nodeType: handle.type,
          id,
          parameter: spec.name ?? null,
          path: endpoint.path,
          value,
          bounds: { min: endpoint.min, max: endpoint.max },
        },
      );
    }
    const wasOmitted = this.#omittedParameters.delete(key);
    if (this.#parameters.get(key).value !== value || wasOmitted) {
      this.#parameters.set(key, { nodeId: handle.id, id, value });
      this.#revision++;
    }
    return this;
  }

  registerParameter(path, handle, id, { min, max, default: defaultValue }) {
    this.assertHandle(handle);
    if (this.#controls.has(path))
      fail('duplicate-endpoint', `Path already belongs to a project control: ${path}`);
    if (
      typeof path !== 'string' ||
      !ENDPOINT_PATH_RE.test(path) ||
      !Number.isInteger(handle.id) ||
      !Number.isInteger(id) ||
      !Number.isFinite(min) ||
      !Number.isFinite(max) ||
      !Number.isFinite(defaultValue) ||
      Math.fround(min) >= Math.fround(max) ||
      defaultValue < min ||
      defaultValue > max
    ) {
      fail('invalid-endpoint', 'Parameter endpoint has an invalid path, shape, or range');
    }
    const target = `${handle.id}:${id}`;
    const node = this.#nodes.get(handle.id);
    const spec = node && this.#paramSpecFor(handle.id, id);
    const param = this.#parameters.get(target);
    if (!spec || !param) {
      fail('invalid-endpoint-target', `Endpoint ${path} targets missing parameter ${target}`);
    }
    if (min < spec.min || max > spec.max) {
      fail(
        'invalid-endpoint-target',
        `Endpoint ${path} range [${min}, ${max}] is outside ${node.type}.${spec.name ?? spec.id} allowed range [${spec.min}, ${spec.max}]`,
      );
    }
    if (
      Math.fround(param.value) < Math.fround(min) ||
      Math.fround(param.value) > Math.fround(max)
    ) {
      fail(
        'invalid-endpoint-target',
        `Endpoint ${path} initial value ${param.value} is outside [${min}, ${max}]`,
      );
    }
    if (spec.discrete && [min, max, defaultValue].some((value) => !Number.isInteger(value))) {
      fail(
        'invalid-endpoint-target',
        `Endpoint ${path} targets discrete parameter ${node.type}.${spec.name ?? spec.id}; min, max, and default must be integers`,
      );
    }
    if (this.#endpoints.has(path) || this.#endpointByTarget.has(target)) {
      fail('duplicate-endpoint', 'Endpoint paths and parameter targets must be unique');
    }
    const endpoint = stable({
      path,
      kind: 'parameter',
      nodeId: handle.id,
      id,
      min,
      max,
      default: defaultValue,
    });
    this.#endpoints.set(path, endpoint);
    this.#endpointByTarget.set(target, endpoint);
    this.#revision++;
    return this;
  }

  findParameter(path) {
    return this.#endpoints.get(path) ?? null;
  }
  listParameters() {
    return stable([...this.#endpoints.values()].sort(comparePath).map(copy));
  }

  registerInstance(path, handle) {
    this.assertHandle(handle);
    if (
      typeof path !== 'string' ||
      !ENDPOINT_PATH_RE.test(path) ||
      !Number.isInteger(handle.id) ||
      !this.#nodes.has(handle.id) ||
      this.#instances.has(path)
    ) {
      fail('invalid-instance', 'Named instance must bind one unique path to one existing node');
    }
    for (const nodeId of this.#instances.values()) {
      if (nodeId === handle.id) {
        fail('invalid-instance', 'Named instance must bind one unique path to one existing node');
      }
    }
    this.#instances.set(path, handle.id);
    this.#revision++;
    return this;
  }

  findInstance(path) {
    const id = this.#instances.get(path);
    return id === undefined ? undefined : this.find(id);
  }

  listInstances() {
    return stable(
      [...this.#instances].map(([path, nodeId]) => ({ path, nodeId })).sort(comparePath),
    );
  }

  unregisterInstance(path) {
    if (this.#instances.delete(path)) this.#revision++;
    return this;
  }

  unregisterParameter(path) {
    const existing = this.#endpoints.get(path);
    if (existing && this.#endpoints.delete(path)) {
      this.#endpointByTarget.delete(`${existing.nodeId}:${existing.id}`);
      this.#revision++;
    }
    return this;
  }

  bindHostSlot(slot, handle, id) {
    this.assertHandle(handle);
    if (
      !Number.isInteger(slot) ||
      slot < 0 ||
      slot > 0xffffffff - 0x01000000 ||
      !Number.isInteger(handle.id) ||
      !Number.isInteger(id)
    ) {
      fail('invalid-host-binding', 'Host binding has invalid fields');
    }
    const target = `${handle.id}:${id}`;
    if (!this.#parameters.has(target) || this.#hostBindings.has(slot)) {
      fail('invalid-host-binding', 'Host slot and graph parameter must each be unique');
    }
    for (const existing of this.#hostBindings.values()) {
      if (existing.nodeId === handle.id && existing.id === id) {
        fail('invalid-host-binding', 'Host slot and graph parameter must each be unique');
      }
    }
    let endpoint = null;
    for (const entry of this.#endpoints.values()) {
      if (entry.nodeId === handle.id && entry.id === id) {
        endpoint = entry;
        break;
      }
    }
    if (endpoint) this.reserveHostSlots([{ slot, path: endpoint.path }]);
    else if (this.#hostAssignments.has(slot))
      fail('reserved-host-slot', 'Automation slot is reserved');
    this.#explicitHostBindings = true;
    this.#hostBindings.set(slot, stable({ slot, nodeId: handle.id, id }));
    this.#revision++;
    return this;
  }

  hostSlotForPath(path) {
    const endpoint = this.findParameter(path);
    if (!endpoint) return null;
    const explicit = [...this.#hostBindings.values()].find(
      (binding) => binding.nodeId === endpoint.nodeId && binding.id === endpoint.id,
    );
    if (explicit) return explicit.slot;
    if (this.#explicitHostBindings) return null;
    const occupied = new Set(this.#hostBindings.keys());
    const targets = new Set(
      [...this.#hostBindings.values()].map((binding) => `${binding.nodeId}:${binding.id}`),
    );
    for (const parameter of this.snapshot().initialParameters) {
      const key = `${parameter.nodeId}:${parameter.id}`;
      if (targets.has(key)) continue;
      let slot = 0;
      while (occupied.has(slot)) slot++;
      if (parameter.nodeId === endpoint.nodeId && parameter.id === endpoint.id) return slot;
      occupied.add(slot);
    }
    return null;
  }

  reserveHostSlots(assignments) {
    const incoming = validateHostAssignments(assignments);
    for (const entry of incoming) {
      const previous = this.#hostAssignments.get(entry.slot);
      if (previous && previous.path !== entry.path)
        fail('reserved-host-slot', `Automation slot belongs to ${previous.path}`);
      if (entry.path !== undefined) {
        for (const existing of this.#hostAssignments.values()) {
          if (existing.path === entry.path && existing.slot !== entry.slot) {
            fail(
              'invalid-host-assignment',
              'Host assignments need unique slots and authored paths',
            );
          }
        }
      }
    }
    for (const entry of incoming) this.#hostAssignments.set(entry.slot, entry);
    this.#explicitHostBindings = true;
    return this;
  }

  listHostAssignments() {
    return stable([...this.#hostAssignments.values()].sort((a, b) => a.slot - b.slot).map(copy));
  }

  listHostBindings() {
    return stable([...this.#hostBindings.values()].sort((a, b) => a.slot - b.slot).map(copy));
  }

  unbindHostSlot(slot) {
    if (this.#hostBindings.has(slot) && !this.#hostAssignments.has(slot)) {
      const binding = this.#hostBindings.get(slot);
      const endpoint = this.listParameters().find(
        (p) => p.nodeId === binding.nodeId && p.id === binding.id,
      );
      this.reserveHostSlots([{ slot, ...(endpoint ? { path: endpoint.path } : {}) }]);
    }
    if (this.#hostBindings.delete(slot)) this.#revision++;
    return this;
  }

  registerControl(path, { min, max, default: defaultValue, discrete = false }) {
    const control = { path, min, max, default: defaultValue, value: defaultValue, discrete };
    const checked = validateProjectControls(
      [...this.#controls.values(), control],
      this.listParameters(),
    );
    this.#controls = new Map(checked.map((entry) => [entry.path, entry]));
    this.#revision++;
    return this;
  }

  setControl(path, value) {
    const previous = this.#controls.get(path);
    if (!previous) fail('unknown-control', `Unknown project control: ${path}`);
    const [next] = validateProjectControls([{ ...previous, value }]);
    if (previous.value !== next.value) {
      this.#controls.set(path, next);
      this.#revision++;
    }
    return this;
  }

  findControl(path) {
    return this.#controls.get(path) ?? null;
  }
  listControls() {
    return stable([...this.#controls.values()].sort(comparePath).map(copy));
  }
  unregisterControl(path) {
    if (this.#controls.delete(path)) this.#revision++;
    return this;
  }

  snapshot() {
    return stable({
      revision: this.#revision,
      nodes: [...this.#nodes.values()].sort((a, b) => a.id - b.id).map(copy),
      connections: [...this.#edges.values()].sort(compareEdge).map(copy),
      initialParameters: [...this.#parameters.values()]
        .sort((a, b) => a.nodeId - b.nodeId || a.id - b.id)
        .map(copy),
      endpoints: this.listParameters(),
      hostBindings: this.listHostBindings(),
      hostAssignments: this.listHostAssignments(),
      controls: this.listControls(),
      instances: this.listInstances(),
    });
  }

  toProject({ inputSource = this.#inputSource } = {}) {
    if (!['external', 'none'].includes(inputSource))
      fail('invalid-input-source', 'Input source must be external or none');
    const graph = this.snapshot();
    if (this.#io) validateIoLayout(this.#io, graph.nodes);
    else {
      if (graph.nodes.filter((n) => n.type === 'input.raw').length !== 1)
        fail('invalid-io', 'Additional input nodes need an explicit I/O layout');
      if (!graph.connections.some((edge) => edge.to === 3))
        fail('unconnected-output', 'Connect an audio source to the output before export');
    }
    return stable({
      format: 'manifold.project',
      schemaVersion: 1,
      projectId: 'manifold.graph-workspace',
      signal: {
        inputs: this.#io ? this.#io.inputs.reduce((sum, b) => sum + b.channels, 0) : 2,
        outputs: this.#io ? this.#io.outputs.reduce((sum, b) => sum + b.channels, 0) : 2,
        ...(!this.#io ? { inputSource } : {}),
        ...(this.#io ? { io: this.#io } : {}),
        ...(this.#idleSleep ? { idleSleep: true } : {}),
        ...(this.#io || this.#sidechainSource === undefined
          ? {}
          : { sidechainSource: this.#sidechainSource }),
        nodes: graph.nodes.map(copy),
        connections: graph.connections.map(copy),
        initialParameters: graph.initialParameters
          .filter((entry) => !this.#omittedParameters.has(`${entry.nodeId}:${entry.id}`))
          .map(copy),
        ...copy(this.#captureWindow),
        ...(this.#captureSources.length
          ? {
              captureSources: this.listCaptureSources(),
              defaultCaptureSourceId: this.#defaultCaptureSourceId,
              selectedCaptureSourceId: this.#selectedCaptureSourceId,
              selectedCaptureNodeId: this.#selectedCaptureNodeId,
            }
          : this.#selectedCaptureNodeId === null
            ? {}
            : {
                selectedCaptureNodeId: this.#selectedCaptureNodeId,
              }),
      },
      ...(graph.endpoints.length ? { endpoints: graph.endpoints.map(copy) } : {}),
      ...(this.#explicitHostBindings || graph.hostBindings.length
        ? { hostBindings: graph.hostBindings.map(copy) }
        : {}),
      ...(graph.hostAssignments.length ? { hostAssignments: graph.hostAssignments.map(copy) } : {}),
      ...(graph.controls.length ? { controls: graph.controls.map(copy) } : {}),
      ...(graph.instances.length ? { instances: graph.instances.map(copy) } : {}),
      ...(this.#assets.size ? { assets: this.listSampleAssets() } : {}),
      ...(this.#targets.size ? { targets: this.listPartialTargets() } : {}),
      ...(this.#nodeResources.size ? { nodeResources: this.listNodeResources() } : {}),
      ...(this.#sampleBindings.size ? { sampleBindings: this.listSampleBindings() } : {}),
      ...(this.#presets.length ? { presets: this.listPresets() } : {}),
      ...(this.#modulation ? { modulation: copy(this.#modulation) } : {}),
    });
  }
}

export function createGraphWorkspace() {
  return new GraphWorkspace();
}
