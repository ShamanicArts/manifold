// Authoring handles a GraphWorkspace hands out: nodes, their ports and named
// parameters. Each validates against the graph that created it.
import { fail, resolveParameterValue } from './workspace-validation.js';

export class PortRef {
  constructor(graph, id, generation, direction, index, description) {
    Object.defineProperty(this, 'graph', { value: graph });
    this.nodeId = id;
    this.generation = generation;
    this.direction = direction;
    this.index = index;
    this.name = description.name;
    this.signal = description.signal;
    Object.freeze(this);
  }
}

/** A named authoring reference; all validation still uses the shared graph contract. */
export class ParameterRef {
  constructor(node, name) {
    Object.defineProperty(this, 'node', { value: node });
    this.name = name;
    Object.freeze(this);
  }

  get description() {
    const description = this.node.graph
      .describeNode(this.node)
      .parameters.find((p) => p.name === this.name);
    if (!description)
      fail('unknown-parameter', `${this.node.type} has no named parameter ${this.name}`);
    return description;
  }

  set(value) {
    const description = this.description;
    this.node.graph.setParameter(
      this.node,
      description.id,
      resolveParameterValue(description, value, `${this.node.type}.${this.name}`),
    );
    return this;
  }

  setPrepared(value) {
    const description = this.description;
    const range = description.prepared;
    if (!range) fail('invalid-parameter', 'Parameter has no prepared capacity contract');
    if (!Number.isFinite(value) || value < range.min || value > range.max)
      fail(
        'invalid-parameter',
        `Requested value ${value} exceeds prepared range [${range.min}, ${range.max}]. Reprepare with ${range.capacityField}.`,
      );
    return this.set(value);
  }

  expose({ path, min, max, default: initial }) {
    const id = this.description.id;
    // Validate the complete declaration on a candidate before changing this graph.
    const candidate = this.node.graph.fork();
    const node = candidate.find(this.node.id);
    candidate.setParameter(node, id, initial);
    candidate.registerParameter(path, node, id, { min, max, default: initial });
    this.node.graph.setParameter(this.node, id, initial);
    this.node.graph.registerParameter(path, this.node, id, { min, max, default: initial });
    return this;
  }
}

export class NodeHandle {
  constructor(graph, id, generation, type) {
    Object.defineProperty(this, 'graph', { value: graph });
    this.id = id;
    this.generation = generation;
    this.type = type;
    Object.freeze(this);
  }

  #port(direction, name) {
    this.graph.assertHandle(this);
    const ports = this.graph.describeNode(this)[direction];
    const index = ports.findIndex((port) => port.name === name);
    if (index < 0)
      fail('unknown-port', `${this.type} has no ${direction} port ${name}`, {
        nodeId: this.id,
        direction,
        name,
      });
    return new PortRef(this.graph, this.id, this.generation, direction, index, ports[index]);
  }

  input(name) {
    return this.#port('inputs', name);
  }
  parameterInput(name) {
    this.graph.assertHandle(this);
    const described = this.graph.describeNode(this);
    const param = described.parameters.find((p) => p.name === name);
    if (!param) {
      fail('unknown-parameter', `${this.type} has no named parameter ${name}`);
    }
    const index = described.inputs.findIndex((port) => port.parameter === param.id);
    if (index < 0) {
      fail('unknown-port', `${this.type} has no control input for parameter ${name}`, {
        nodeId: this.id,
        direction: 'inputs',
        name,
      });
    }
    return new PortRef(
      this.graph,
      this.id,
      this.generation,
      'inputs',
      index,
      described.inputs[index],
    );
  }
  output(name) {
    return this.#port('outputs', name);
  }

  parameter(name) {
    const names = this.graph
      .describeNode(this)
      .parameters.map((p) => p.name)
      .filter(Boolean);
    if (!names.includes(name))
      fail(
        'unknown-parameter',
        `${this.type} has no named parameter ${name}; available: ${names.join(', ') || 'numeric parameters only'}`,
      );
    return new ParameterRef(this, name);
  }
}
