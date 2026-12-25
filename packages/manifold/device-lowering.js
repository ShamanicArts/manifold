import { GraphWorkspace } from './graph-workspace.js';
import { graphCanvasId } from './audio-graphs.js';
import {
  devices,
  fail,
  inputNodeName,
  isDefaultPair,
  isInputLane,
  lanesOf,
  ordered,
  references,
} from './device-ports.js';
import { createViewCollector, networkHandler, presenter } from './device-live.js';
import { lowerDeviceModulation } from './device-modulation.js';

/** Containers are authoring structure; the existing flat GraphWorkspace owns execution. */
export function lowerDevice(device, { previous } = {}) {
  const state = devices.get(device);
  if (!state) fail('Expected a Device declaration');
  if (previous) GraphWorkspace.fromProject(previous);
  const graph = new GraphWorkspace();
  const oldIds = new Map((previous?.instances ?? []).map((i) => [i.path, i.nodeId]));
  const occupied = new Set([1, 3, ...(previous?.signal.nodes ?? []).map((n) => n.id)]);
  let nextId = 4;
  const allocate = (path) => {
    if (oldIds.has(path)) return oldIds.get(path);
    while (occupied.has(nextId)) nextId++;
    const id = nextId++;
    if (id > 0xffffffff) fail('Device node identity capacity exceeded');
    occupied.add(id);
    return id;
  };
  const contexts = [],
    declarations = [],
    definitions = new Map();
  function expand(value, path, parent = null, instance = null, ancestors = []) {
    if (ancestors.includes(value)) fail('A Device cannot contain itself recursively');
    const state = devices.get(value);
    if (definitions.has(state.id) && definitions.get(state.id) !== value)
      fail('Different Device definitions need distinct IDs');
    definitions.set(state.id, value);
    const context = {
      state,
      path,
      parent,
      instance,
      children: new Map(),
      handles: new Map(),
      inputs: new Map(),
      outputs: new Map(),
    };
    contexts.push(context);
    if (parent) {
      for (const ref of [...state.inputs.values(), ...state.outputs.values()])
        if (references.get(ref).signal === 'audio' && references.get(ref).channels !== 2)
          fail('A Device used inside another Device has stereo audio boundaries');
      if (state.connections.some((e) => references.get(e.from).lanes || references.get(e.to).lanes))
        fail('Select and join channels on the outer Device');
    }
    for (const [key, node] of ordered(state.nodes)) {
      if (node.device)
        context.children.set(
          node,
          expand(node.device, `${path}/processors/${key}`, context, node, [...ancestors, value]),
        );
      else
        declarations.push({
          context,
          node,
          path: `${path}/processors/${key}`,
          type: node.definition.type,
          config: node.definition.customSpec ? { ...node.config, ...node.values } : node.config,
        });
    }
    if (!parent) {
      for (const [key, ref] of ordered(state.inputs))
        if (references.get(ref).signal !== 'audio' || references.get(ref).channels === 2)
          declarations.push({
            context,
            ref,
            path: `${path}/inputs/${key}`,
            type: ref.signal === 'audio' ? 'input.raw' : 'midi-input',
          });
      for (const [key, ref] of ordered(state.outputs))
        if (references.get(ref).signal === 'midi')
          declarations.push({
            context,
            ref,
            output: true,
            path: `${path}/outputs/${key}`,
            type: 'midi-output',
          });
    }
    return context;
  }
  const root = expand(device, `/device/${state.id}`);
  // Device input channels reach processors and outputs through input nodes,
  // two channels each. A whole stereo input has its own; any other selection
  // gets one named after the channels it carries.
  const isRootOutput = (ref) =>
    lanesOf(ref).every((l) => references.get(l.ref).boundary === 'outputs');
  const outputPairs = (lanes) => {
    const carried = lanes.filter(isInputLane),
      pairs = [];
    for (let i = 0; i < carried.length; i += 2) pairs.push([carried[i], carried[i + 1] ?? null]);
    return pairs;
  };
  const selected = new Map();
  const needInputNode = (pair) => {
    if (isDefaultPair(pair)) return;
    const name = inputNodeName(pair);
    if (!selected.has(name)) {
      selected.set(name, { pair, handle: null });
      declarations.push({
        context: root,
        selection: name,
        path: `${root.path}/inputs/${name}`,
        type: 'input.raw',
      });
    }
  };
  for (const edge of root.state.connections) {
    if (references.get(edge.from).signal !== 'audio') continue;
    const lanes = lanesOf(edge.from);
    if (isRootOutput(edge.to)) outputPairs(lanes).forEach(needInputNode);
    else if (lanes.some(isInputLane)) {
      if (!lanes.every(isInputLane))
        fail(
          'A processor input takes channels from Device inputs or one processor output, not both',
        );
      needInputNode(lanes);
    }
  }
  const inputNode = (pair) =>
    isDefaultPair(pair) ? root.inputs.get(pair[0].ref) : selected.get(inputNodeName(pair)).handle;
  // Scope feedback-send / feedback-return bus IDs per nested Device context so
  // multiple sub-devices (e.g. parallel reverb/delay engines or poly voices)
  // never collide on bus 0 when flattened into one GraphWorkspace.
  const scopedBusIds = new Map();
  let nextScopedBusId = 0;
  const resolveBusId = (context, localBusId) => {
    const key = `${context.path}#${Math.round(Number(localBusId) || 0)}`;
    if (!scopedBusIds.has(key)) {
      if (nextScopedBusId > 63) fail('Device exceeded the 64 simultaneous feedback bus limit');
      scopedBusIds.set(key, nextScopedBusId++);
    }
    return scopedBusIds.get(key);
  };
  for (const declaration of declarations.sort((a, b) =>
    a.path < b.path ? -1 : a.path > b.path ? 1 : 0,
  )) {
    const rawConfig = declaration.config ?? {};
    const config =
      declaration.type === 'feedback-send' || declaration.type === 'feedback-return'
        ? { ...rawConfig, busId: resolveBusId(declaration.context, rawConfig.busId) }
        : rawConfig;
    const handle = graph.add(declaration.type, {
      id: allocate(declaration.path),
      config,
    });
    graph.registerInstance(declaration.path, handle);
    if (declaration.node) {
      declaration.context.handles.set(declaration.node, handle);
      for (const [name, value] of Object.entries(declaration.node.values))
        handle.parameter(name).set(value);
      for (const set of declaration.node.partials) graph.partials(handle, set);
      for (const res of declaration.node.resources ?? []) graph.resource(handle, res);
      if (declaration.node.sample) {
        const { pcm, rate, label } = declaration.node.sample;
        graph.setSampleAsset(handle, pcm, rate, label);
      }
    } else if (declaration.selection) selected.get(declaration.selection).handle = handle;
    else if (declaration.output) declaration.context.outputs.set(declaration.ref, handle);
    else declaration.context.inputs.set(declaration.ref, handle);
  }
  const incoming = (context, ref) =>
    context.state.connections.find((edge) => edge.to === ref)?.from;
  function source(context, ref, visiting = new Set()) {
    if (!ref) return null;
    const token = context.path + ':' + context.state.connections.findIndex((e) => e.from === ref);
    if (visiting.has(token)) fail('Recursive Device boundary connection');
    const trail = new Set([...visiting, token]);
    const data = references.get(ref);
    if (data.lanes) {
      const [a, b] = data.lanes;
      if (data.lanes.every(isInputLane)) return inputNode(data.lanes).output('out');
      if (data.lanes.length === 2 && a.ref === b.ref && a.channel === 0 && b.channel === 1)
        return source(context, a.ref, trail);
      fail(
        'Selected processor channels can feed Device outputs; a processor input takes a whole output',
      );
    }
    if (data.boundary === 'inputs') {
      if (!context.parent) return context.inputs.get(ref).output('out');
      const edge = context.parent.state.connections.find((e) => {
        const to = references.get(e.to);
        return to.node === context.instance && to.name === data.key;
      });
      return source(context.parent, edge?.from, trail);
    }
    if (data.node?.device) {
      const child = context.children.get(data.node);
      return source(child, incoming(child, child.state.outputs.get(data.name)), trail);
    }
    return context.handles.get(data.node).output(data.name);
  }
  function parameter(context, target) {
    if (target.node.device) {
      const child = context.children.get(target.node);
      return parameter(child, child.state.controls.get(target.parameter).target);
    }
    return context.handles.get(target.node).parameter(target.parameter);
  }
  function parameterInput(context, target) {
    if (target.node.device) {
      const child = context.children.get(target.node);
      return parameterInput(child, child.state.controls.get(target.parameter).target);
    }
    return context.handles.get(target.node).parameterInput(target.parameter);
  }
  const wiredParameters = new Set();
  for (const context of contexts) {
    for (const edge of context.state.connections) {
      const to = references.get(edge.to);
      if (to.controlTarget) {
        const from = source(context, edge.from);
        if (from) {
          const targetParam = parameter(context, to.controlTarget);
          wiredParameters.add(targetParam.node.id + ':' + targetParam.description.id);
          graph.connect(from, parameterInput(context, to.controlTarget));
        }
        continue;
      }
      if (to.boundary === 'outputs' && to.signal === 'midi' && !context.parent) {
        const from = source(context, edge.from);
        if (from) graph.connect(from, context.outputs.get(edge.to).input('midi'));
        continue;
      }
      if (to.boundary || to.lanes || to.node.device) continue;
      const from = source(context, edge.from);
      if (from) {
        const input = context.handles.get(to.node).input(to.name);
        if (input.parameter !== undefined) {
          wiredParameters.add(input.nodeId + ':' + input.parameter);
        }
        graph.connect(from, input);
      }
    }
  }
  // Host buses come in the order the author declared them.
  const audioInputs = [...state.inputs].filter(([, ref]) => ref.signal === 'audio');
  const outputs = [...state.outputs].filter(([, ref]) => ref.signal === 'audio');
  const busIndex = (ref) => audioInputs.findIndex(([, input]) => input === ref);
  const declared = (ref) => references.get(ref);
  // Every output channel names the processor channel it plays, or silence.
  const outputChannels = new Map(
    outputs.map(([, ref]) => [ref, Array(declared(ref).channels).fill(null)]),
  );
  for (const edge of root.state.connections) {
    if (references.get(edge.from).signal !== 'audio' || !isRootOutput(edge.to)) continue;
    const lanes = lanesOf(edge.from),
      targets = lanesOf(edge.to),
      carried = new Map();
    for (const pair of outputPairs(lanes))
      pair.forEach(
        (lane, channel) => lane && carried.set(lane, { node: inputNode(pair), channel }),
      );
    lanes.forEach((lane, index) => {
      const target = targets[index];
      if (carried.has(lane)) {
        const { node, channel } = carried.get(lane);
        outputChannels.get(target.ref)[target.channel] = {
          nodeId: node.id,
          outputPort: 0,
          channel,
        };
      } else {
        const from = source(root, lane.ref);
        outputChannels.get(target.ref)[target.channel] = from
          ? { nodeId: from.nodeId, outputPort: from.index, channel: lane.channel }
          : null;
      }
    });
  }
  graph.setIoLayout({
    version: 1,
    inputs: audioInputs.map(([id, ref]) => ({
      id,
      name: declared(ref).label,
      channels: declared(ref).channels,
      optional: declared(ref).optional,
    })),
    outputs: outputs.map(([id, ref]) => ({
      id,
      name: declared(ref).label,
      channels: declared(ref).channels,
      optional: false,
    })),
    inputBindings: [
      { nodeId: graph.input.id, channels: [null, null] },
      ...audioInputs
        .filter(([, ref]) => declared(ref).channels === 2)
        .map(([, ref]) => ({
          nodeId: root.inputs.get(ref).id,
          channels: [0, 1].map((channel) => ({ bus: busIndex(ref), channel })),
        })),
      ...[...selected.values()].map(({ pair, handle }) => ({
        nodeId: handle.id,
        channels: pair.map((lane) =>
          lane ? { bus: busIndex(lane.ref), channel: lane.channel } : null,
        ),
      })),
    ],
    outputBindings: outputs.flatMap(([, ref]) => outputChannels.get(ref)),
  });
  const assignments = new Map(
    (previous?.hostAssignments ?? [])
      .filter((a) => a.path !== undefined)
      .map((a) => [a.path, a.slot]),
  );
  for (const endpoint of previous?.endpoints ?? []) {
    const binding = previous.hostBindings?.find(
      (b) => b.nodeId === endpoint.nodeId && b.id === endpoint.id,
    );
    if (binding && !assignments.has(endpoint.path)) assignments.set(endpoint.path, binding.slot);
  }
  const anonymousSlots = new Set(
    (previous?.hostAssignments ?? []).filter((a) => a.path === undefined).map((a) => a.slot),
  );
  for (const binding of previous?.hostBindings ?? [])
    if (![...assignments.values()].includes(binding.slot)) anonymousSlots.add(binding.slot);
  graph.reserveHostSlots(
    [...assignments]
      .map(([path, slot]) => ({ slot, path }))
      .concat([...anonymousSlots].map((slot) => ({ slot }))),
  );
  const oldSlots = assignments;
  const usedSlots = new Set([
    ...assignments.values(),
    ...anonymousSlots,
    ...(previous?.hostBindings ?? []).map((b) => b.slot),
  ]);
  const view = [],
    exposed = new Set();
  // Outer controls deliberately promote an inner parameter. Automatic inner
  // controls fill the remaining targets, without duplicate automation bindings.
  for (const context of contexts) {
    const controlPrefix =
      context === root ? '' : context.path.slice(root.path.length).replaceAll('/processors/', '/');
    for (const [key, { target, control }] of ordered(context.state.controls)) {
      const targetParameter = parameter(context, target);
      const targetKey = targetParameter.node.id + ':' + targetParameter.description.id;
      if (exposed.has(targetKey)) continue;
      // Do not auto-promote an inner child control whose target is already driven
      // by an outer wire or macro (leaving a dead knob in the host/UI).
      if (context !== root && wiredParameters.has(targetKey)) continue;
      exposed.add(targetKey);
      const initial = context.instance?.values[key] ?? control.default;
      const path = `${controlPrefix}/${key}`;
      const definition = { ...control, path, default: initial };
      targetParameter.expose(definition);
      const previousEndpoint = previous?.endpoints?.find((endpoint) => endpoint.path === path);
      const intentionallyUnbound =
        previousEndpoint &&
        Object.hasOwn(previous, 'hostBindings') &&
        !previous.hostBindings.some(
          (binding) =>
            binding.nodeId === previousEndpoint.nodeId && binding.id === previousEndpoint.id,
        );
      let slot = oldSlots.get(path);
      if (slot === undefined) {
        slot = 0;
        while (usedSlots.has(slot)) slot++;
      }
      if (!intentionallyUnbound) {
        usedSlots.add(slot);
        graph.bindHostSlot(slot, targetParameter.node, targetParameter.description.id);
      }
      const choices = targetParameter.description.choices ?? control.choices;
      const choiceValues = targetParameter.description.choiceValues ?? control.choiceValues;
      view.push({
        order: [
          contexts.indexOf(context),
          context.state.face.findIndex((entry) => entry.control === key),
        ],
        id: controlPrefix ? path : control.id,
        type: 'parameter',
        path,
        label: control.label,
        ...(control.description ? { description: control.description } : {}),
        ...(typeof control.valueFormatter === 'function'
          ? { valueFormatter: control.valueFormatter }
          : {}),
        ...(control.discrete ? { discrete: true } : {}),
        ...(choices
          ? {
              choices: [...choices],
              choiceValues: choices.map((_, index) => choiceValues?.[index] ?? index),
              disabledChoices: choices.flatMap((_, index) => {
                const value = choiceValues?.[index] ?? index;
                return value < control.min || value > control.max ? [index] : [];
              }),
            }
          : {}),
        ...(control.unit ? { unit: control.unit } : {}),
        ...(control.group ? { group: control.group } : {}),
        ...(control.scale && control.scale !== 'linear' ? { scale: control.scale } : {}),
        ...(control.widget ? { widget: control.widget } : {}),
        ...(control.palette ? { palette: control.palette } : {}),
        ...(control.style ? { style: { ...control.style } } : {}),
      });
    }
  }
  root.state.face.forEach((entry, index) => {
    if (entry.label)
      view.push({
        order: [0, index],
        ...entry.label,
        type: 'label',
        label: entry.label.text,
        text: undefined,
      });
  });
  for (const entry of view) delete entry.text;
  // Host slots are allocated in stable key order above; the face follows the
  // order the author declared the controls and labels in.
  view.sort((a, b) => a.order[0] - b.order[0] || a.order[1] - b.order[1]);
  for (const entry of view) delete entry.order;
  for (const context of contexts)
    if (context !== root && context.state.network) fail('Declare networking on the outer Device');
  const { loweredPresets } = lowerDeviceModulation(contexts, root, graph, {
    source,
    parameter,
  });
  if (loweredPresets.length) graph.setPresets(loweredPresets);
  if (root.state.idleSleep) graph.setIdleSleep(true);
  const project = graph.toProject();
  const layout = contexts.flatMap((context) =>
    context.state.layout.map(({ key, ...position }) => ({
      path: `${context.path}/processors/${key}`,
      ...position,
    })),
  );
  const hierarchy = contexts.map((context) => ({
    path: context.path,
    scope: context.parent?.path === root.path ? '' : (context.parent?.path ?? ''),
    root: context === root,
    definition: context.state.id,
    label: context.state.name,
    inputs: ordered(context.state.inputs).map(([name, ref]) => ({ name, signal: ref.signal })),
    outputs: ordered(context.state.outputs).map(([name, ref]) => ({ name, signal: ref.signal })),
    nodes: ordered(context.state.nodes).map(([key, node]) => ({
      key,
      path: `${context.path}/processors/${key}`,
      id: node.device
        ? graphCanvasId(`${context.path}/processors/${key}`)
        : context.handles.get(node).id,
      definition: node.device ? devices.get(node.device).id : null,
    })),
    edges: context.state.connections
      .map((edge) => {
        // Channel routes to Device outputs are drawn from the output bindings.
        const endpoint = (ref) => {
          const data = references.get(ref);
          if (data.lanes)
            return data.lanes.length === 2 && data.lanes.every(isInputLane)
              ? { boundary: 'inputs', name: inputNodeName(data.lanes) }
              : null;
          if (data.boundary)
            return data.channels === undefined || data.channels === 2
              ? { boundary: data.boundary, name: data.key }
              : null;
          if (data.controlTarget)
            return {
              key: data.controlTarget.node.key,
              direction: 'inputs',
              name: data.controlTarget.parameter,
            };
          return { key: data.node.key, direction: data.direction, name: data.name };
        };
        return { from: endpoint(edge.from), to: endpoint(edge.to) };
      })
      .filter((edge) => edge.from && edge.to),
  }));
  // A device with a MIDI input is playable from Studio's on-screen keyboard;
  // its notes reach the device's midi-input node through event.send.
  if (!state.paint && [...root.state.inputs.values()].some((ref) => ref.signal === 'midi')) {
    view.push({ id: 'keyboard', type: 'keyboard', firstNote: 48, noteCount: 25, group: 'Play' });
  }
  const paintFn = state.paint ? presenter(device, state.paint, view) : null;
  let authoredView = view;
  if (paintFn) {
    // Evaluate device.present(ui, live) against initial parameters so static
    // consumers (toPresentation, manifold package, manifold export, native egui)
    // render the exact same authored face as live browser mountDeviceView.
    const collected = [];
    paintFn(createViewCollector(collected), { graph: project });
    authoredView = collected;
  }
  return {
    graph,
    project,
    view: authoredView,
    editorGraph: {
      deviceHierarchy: hierarchy,
      layout,
      groups: contexts.flatMap((context) =>
        context.state.groups.map(({ keys, ...group }) => ({
          ...group,
          id: context.path + '/' + group.id,
          paths: keys.map((key) => `${context.path}/processors/${key}`),
        })),
      ),
    },
    network: state.network ? structuredClone(state.network) : null,
    ...(state.onNetwork ? { onNetwork: networkHandler(device, state.onNetwork, view) } : {}),
    ...(paintFn ? { paint: paintFn } : {}),
    ...(state.theme ? { theme: structuredClone(state.theme) } : {}),
    ...(state.webView ? { webView: structuredClone(state.webView) } : {}),
    identity: Object.freeze({ id: state.id, name: state.name }),
  };
}
