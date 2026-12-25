import { fail, stable } from './workspace-validation.js';
import { GraphWorkspace } from './graph-workspace.js';

/** Owns a graph snapshot while a prepared host applies one route at a time. */
export class LiveGraphSession {
  #graph;
  #applyRoute;
  #applyParameter;
  #applyParameterBatch;
  #applyGraph;
  #readPublishedParameters;
  #pending = Promise.resolve();
  #revision = 0;

  constructor(
    graph,
    applyRoute,
    applyParameter = null,
    applyGraph = null,
    applyParameterBatch = null,
    readPublishedParameters = null,
  ) {
    if (!(graph instanceof GraphWorkspace) || typeof applyRoute !== 'function') {
      fail('invalid-live-session', 'Live routing needs an authored graph and a host route adapter');
    }
    if (applyParameter !== null && typeof applyParameter !== 'function') {
      fail('invalid-live-session', 'Parameter adapter must be a function');
    }
    if (applyGraph !== null && typeof applyGraph !== 'function') {
      fail('invalid-live-session', 'Graph publication adapter must be a function');
    }
    if (applyParameterBatch !== null && typeof applyParameterBatch !== 'function') {
      fail('invalid-live-session', 'Parameter batch adapter must be a function');
    }
    if (readPublishedParameters !== null && typeof readPublishedParameters !== 'function') {
      fail('invalid-live-session', 'Published parameter reader must be a function');
    }
    graph.toProject();
    this.#graph = graph.fork();
    this.#applyRoute = applyRoute;
    this.#applyParameter = applyParameter;
    this.#applyGraph = applyGraph;
    this.#applyParameterBatch = applyParameterBatch;
    this.#readPublishedParameters = readPublishedParameters;
  }

  snapshot() {
    return stable({ ...this.#graph.snapshot(), revision: this.#revision });
  }
  toProject() {
    return this.#graph.toProject();
  }
  forkGraph() {
    return this.#graph.fork();
  }
  getModulation() {
    return this.#graph.getModulation();
  }
  setModulation(modulation) {
    this.#graph.setModulation(modulation);
    this.#revision++;
    return this.#graph.toProject();
  }

  /** Save new PCM only after the prepared host accepts the same shared source. */
  sampleAsset(nodeId, stereo, sourceRate, label, applySample) {
    if (typeof applySample !== 'function')
      fail('sample-unavailable', 'Prepared host has no sample adapter');
    return this.#enqueue(async () => {
      const staged = this.#graph.fork();
      const node = staged.find(nodeId);
      if (!node) fail('missing-node', `Sample node ${nodeId} is unavailable`);
      staged.setSampleAsset(node, stereo, sourceRate, label);
      const project = staged.toProject();
      const bindingTargets = staged
        .listSampleBindings()
        .filter((binding) => binding.sourceNodeId === nodeId)
        .map((binding) => binding.nodeId);
      const accepted = await applySample(nodeId, sourceRate, stereo, bindingTargets);
      if (accepted === false)
        fail('host-rejected-sample', 'Prepared host rejected the Sample source');
      this.#graph = staged;
      this.#revision++;
      return project;
    });
  }

  configureCaptureWindow(settings) {
    return this.#enqueue(() => {
      const staged = this.#graph.fork();
      staged.configureCaptureWindow(settings);
      const project = staged.toProject();
      this.#graph = staged;
      this.#revision++;
      return project;
    });
  }

  selectCaptureSource(id) {
    return this.#enqueue(() => {
      const staged = this.#graph.fork();
      staged.selectCaptureSource(id);
      const project = staged.toProject();
      this.#graph = staged;
      this.#revision++;
      return project;
    });
  }

  #enqueue(change) {
    const result = this.#pending.then(async () => {
      if (this.#readPublishedParameters) {
        this.#adoptParameters(await this.#readPublishedParameters(), false);
      }
      const changed = await change();
      if (this.#readPublishedParameters) {
        this.#adoptParameters(await this.#readPublishedParameters(), false);
      }
      return changed?.format === 'manifold.project' ? this.#graph.toProject() : changed;
    });
    this.#pending = result.then(
      () => {},
      () => {},
    );
    return result;
  }

  /** Adopt DSP targets already accepted by this host; never submit audio work.
   * Queue with edits so a host snapshot cannot overwrite a pending transaction.
   * Authored controls, instance paths, routes and script-local state survive.
   */
  adoptPublishedParameters(edits) {
    return this.#enqueue(() => this.#adoptParameters(edits));
  }

  #adoptParameters(edits, returnProject = true) {
    if (!Array.isArray(edits))
      fail('invalid-parameter-snapshot', 'Published parameters must be an array');
    const seen = new Set();
    let changed = false;
    for (const { nodeId, id, value } of edits) {
      const key = `${nodeId}:${id}`;
      if (seen.has(key))
        fail('invalid-parameter-snapshot', `Duplicate published parameter: ${key}`);
      seen.add(key);
      const current = this.#graph.parameterValueOf(nodeId, id);
      if (current === undefined) {
        changed = true;
        break;
      }
      if (current !== value) changed = true;
    }
    if (!changed) return returnProject ? this.#graph.toProject() : null;
    const staged = this.#graph.fork();
    seen.clear();
    for (const { nodeId, id, value } of edits) {
      const key = `${nodeId}:${id}`;
      if (seen.has(key))
        fail('invalid-parameter-snapshot', `Duplicate published parameter: ${key}`);
      seen.add(key);
      const node = staged.find(nodeId);
      if (!node) fail('missing-node', `Published parameter node ${nodeId} is unavailable`);
      staged.setParameter(node, id, value);
    }
    this.#graph = staged;
    this.#revision++;
    return returnProject ? this.#graph.toProject() : null;
  }

  route({ to, input, from = null, output } = {}) {
    return this.#enqueue(() => this.#routeChange({ to, input, from, output }));
  }

  /** Commit one saved project control with the route acknowledged by a prepared host. */
  routeWithControl(route, { path, value } = {}) {
    return this.#enqueue(() => this.#routeChange(route, { path, value }));
  }

  async #routeChange({ to, input, from = null, output } = {}, control = null) {
    const staged = this.#graph.fork();
    if (control) staged.setControl(control.path, control.value);
    const target = staged.find(to);
    if (!target) fail('missing-node', `Target node ${to} is unavailable`);
    const targetPort = target.input(input);
    staged.disconnect(targetPort);
    let sourcePort;
    if (from !== null) {
      const source = staged.find(from);
      if (!source) fail('missing-node', `Source node ${from} is unavailable`);
      sourcePort = source.output(output);
      staged.connect(sourcePort, targetPort);
    }
    staged.toProject();
    const accepted = await this.#applyRoute({
      to,
      inputPort: targetPort.index,
      from,
      outputPort: sourcePort?.index ?? 0,
    });
    if (accepted === false) fail('host-rejected-route', 'Prepared host rejected the route');
    this.#graph = staged;
    this.#revision++;
    return this.#graph.toProject();
  }

  parameter({ nodeId, id, value } = {}) {
    if (!this.#applyParameter)
      fail('parameter-unavailable', 'Prepared host has no parameter adapter');
    return this.#enqueue(() => this.#parameterChange(nodeId, id, value));
  }

  /** Commit a project control and its derived DSP parameter after host acknowledgement. */
  parameterWithControl(parameter, { path, value } = {}) {
    if (!this.#applyParameter)
      fail('parameter-unavailable', 'Prepared host has no parameter adapter');
    return this.#enqueue(() =>
      this.#parameterChange(parameter?.nodeId, parameter?.id, parameter?.value, { path, value }),
    );
  }

  /** Apply a bounded group between blocks and save its control on one host acknowledgement. */
  parametersWithControl(edits, { path, value } = {}) {
    return this.#parameterBatch(edits, { path, value });
  }

  /** Apply direct parameter targets as one acknowledged, bounded group. */
  parameters(edits) {
    return this.#parameterBatch(edits);
  }

  #parameterBatch(edits, control = null) {
    if (!this.#applyParameterBatch)
      fail('batch-unavailable', 'Prepared host has no parameter batch adapter');
    return this.#enqueue(async () => {
      if (!Array.isArray(edits) || edits.length < 1) {
        fail('invalid-parameter-batch', 'Parameter batch must contain at least one edit');
      }
      const staged = this.#graph.fork();
      if (control) staged.setControl(control.path, control.value);
      for (const edit of edits) {
        const node = staged.find(edit.nodeId);
        if (!node) fail('missing-node', `Parameter node ${edit.nodeId} is unavailable`);
        staged.setParameter(node, edit.id, edit.value);
      }
      const project = staged.toProject();
      const accepted = await this.#applyParameterBatch(
        edits.map((edit) => ({
          nodeId: edit.nodeId,
          id: edit.id,
          value: edit.value,
        })),
      );
      if (accepted === false)
        fail('host-rejected-parameter-batch', 'Prepared host rejected the parameter batch');
      this.#graph = staged;
      this.#revision++;
      return project;
    });
  }

  parameterPath(path, value, skipIf = null) {
    if (!this.#applyParameter)
      fail('parameter-unavailable', 'Prepared host has no parameter adapter');
    return this.#enqueue(() => {
      if (skipIf?.()) return this.#graph.toProject();
      const endpoint = this.#graph.findParameter(path);
      if (!endpoint) fail('unknown-parameter-path', `Unknown project parameter: ${path}`);
      if (!Number.isFinite(value) || value < endpoint.min || value > endpoint.max) {
        fail('invalid-parameter', `Invalid project parameter: ${path}`);
      }
      return this.#parameterChange(endpoint.nodeId, endpoint.id, value);
    });
  }

  /**
   * High-frequency control path: validates and pushes a single parameter without
   * cloning the workspace or serializing embedded sample assets on every tick.
   */
  setParameterPathFast(path, value, skipIf = null) {
    if (!this.#applyParameter)
      fail('parameter-unavailable', 'Prepared host has no parameter adapter');
    return this.#enqueue(async () => {
      const endpoint = this.#graph.findParameter(path);
      if (!endpoint) fail('unknown-parameter-path', `Unknown project parameter: ${path}`);
      if (skipIf?.()) return { skipped: true, value };
      if (!Number.isFinite(value) || value < endpoint.min || value > endpoint.max) {
        fail('invalid-parameter', `Invalid project parameter: ${path}`);
      }
      const node = this.#graph.find(endpoint.nodeId);
      if (!node) fail('missing-node', `Parameter node ${endpoint.nodeId} is unavailable`);
      const accepted = await this.#applyParameter({
        nodeId: endpoint.nodeId,
        id: endpoint.id,
        value,
      });
      if (accepted === false)
        fail('host-rejected-parameter', 'Prepared host rejected the parameter');
      this.#graph.setParameter(node, endpoint.id, value);
      this.#revision++;
      return { skipped: false, value };
    });
  }

  /**
   * High-frequency batch control path: pushes a parameter group directly to the
   * audio host without cloning the workspace or copying sample assets.
   */
  setParametersFast(edits) {
    if (!this.#applyParameterBatch)
      fail('batch-unavailable', 'Prepared host has no parameter batch adapter');
    return this.#enqueue(async () => {
      if (!Array.isArray(edits) || edits.length < 1) {
        fail('invalid-parameter-batch', 'Parameter batch must contain at least one edit');
      }
      const resolved = [];
      for (const edit of edits) {
        const node = this.#graph.find(edit.nodeId);
        if (!node) fail('missing-node', `Parameter node ${edit.nodeId} is unavailable`);
        resolved.push({ node, nodeId: edit.nodeId, id: edit.id, value: edit.value });
      }
      const accepted = await this.#applyParameterBatch(
        resolved.map(({ nodeId, id, value }) => ({ nodeId, id, value })),
      );
      if (accepted === false)
        fail('host-rejected-parameter-batch', 'Prepared host rejected the parameter batch');
      for (const { node, id, value } of resolved) {
        this.#graph.setParameter(node, id, value);
      }
      this.#revision++;
      return resolved.map(({ value }) => value);
    });
  }

  async #parameterChange(nodeId, id, value, control = null) {
    const staged = this.#graph.fork();
    if (control) staged.setControl(control.path, control.value);
    const node = staged.find(nodeId);
    if (!node) fail('missing-node', `Parameter node ${nodeId} is unavailable`);
    staged.setParameter(node, id, value);
    const project = staged.toProject();
    const accepted = await this.#applyParameter({ nodeId, id, value });
    if (accepted === false) fail('host-rejected-parameter', 'Prepared host rejected the parameter');
    this.#graph = staged;
    this.#revision++;
    return project;
  }

  transaction(edit) {
    if (!this.#applyGraph)
      fail('structural-unavailable', 'Prepared host has no graph publication adapter');
    if (typeof edit !== 'function') fail('invalid-graph-edit', 'Graph edit must be a function');
    return this.#enqueue(async () => {
      const staged = this.#graph.fork();
      await edit(staged);
      const project = staged.toProject();
      const accepted = await this.#applyGraph(project);
      if (accepted === false)
        fail('host-rejected-graph', 'Prepared host rejected the graph transaction');
      this.#graph = staged;
      this.#revision++;
      return project;
    });
  }
}

export function createLiveGraphSession(
  graph,
  applyRoute,
  applyParameter,
  applyGraph,
  applyParameterBatch,
  readPublishedParameters,
) {
  return new LiveGraphSession(
    graph,
    applyRoute,
    applyParameter,
    applyGraph,
    applyParameterBatch,
    readPublishedParameters,
  );
}
