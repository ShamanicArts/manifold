// One persistent control Worker owns preparation and retired Rust handles.
import { PORT_CATALOG } from './catalog.generated.js';
import { decodeSampleAsset } from './sample-assets.js';
import {
  assertCustomMatch,
  getCustomNode,
  registerCustomManifest,
  validateCustomSpec,
} from './custom-nodes.js';
import { packNodeConfig } from './pack-manifest.js';
import { NODE_RESOURCE, applyProjectModulation } from './wasm-bridge.js';
import { instantiateNodeModule } from './wasm-module-imports.js';
let wasm;
const encoder = new TextEncoder();
const decoder = new TextDecoder();

// Dynamic `manifold-node-v1` modules (official packs + user `.wasm` nodes).
// The compiler owns a *shadow* instance of each module: `ext_create` during
// preparation builds a real node here so Rust can validate parameters and read
// back targets, while every accepted mutation is recorded. At handoff the
// shadow is destroyed and the record (type, config, ops) travels with the
// prepared engine so the AudioWorklet builds its own audio instance in
// `onmessage`, before the candidate can be claimed by process().
const nodeModules = []; // index -> { exports, types: Map<typeId, spec> }
const externalTypes = new Map(); // typeId -> module index
const externalSpecs = new Map(); // typeId -> manifest spec
const extRecords = new Map(); // handle -> shadow + replay record, not yet handed off
const handedOff = new Set(); // handles owned by audio instances
let releasedNodes = [];
let nextExtHandle = 1;
let generation = 0;
const shadowMemory = new WeakMap();
function moduleBytes(mod) {
  let view = shadowMemory.get(mod);
  if (!view || view.buffer !== mod.memory.buffer) {
    view = new Uint8Array(mod.memory.buffer);
    shadowMemory.set(mod, view);
  }
  return view;
}
const extImports = {
  ext_create(typePtr, typeLen, cfgPtr, cfgLen, sampleRate, maxFrames) {
    const typeId = decoder.decode(new Uint8Array(wasm.memory.buffer, typePtr, typeLen).slice());
    const config = decoder.decode(new Uint8Array(wasm.memory.buffer, cfgPtr, cfgLen).slice());
    const moduleIndex = externalTypes.get(typeId);
    if (moduleIndex === undefined) return 0;
    const mod = nodeModules[moduleIndex].exports;
    const typeBytes = encoder.encode(typeId);
    const cfgBytes = encoder.encode(config);
    const ptr = mod.manifold_node_buffer(typeBytes.length + cfgBytes.length);
    if (!ptr) return 0;
    const bytes = moduleBytes(mod);
    bytes.set(typeBytes, ptr);
    bytes.set(cfgBytes, ptr + typeBytes.length);
    const local = mod.manifold_node_create(
      ptr,
      typeBytes.length,
      ptr + typeBytes.length,
      cfgBytes.length,
      sampleRate,
      maxFrames,
    );
    if (!local) return 0;
    const handle = nextExtHandle++;
    extRecords.set(handle, {
      mod,
      local,
      generation,
      record: {
        handle,
        module: moduleIndex,
        typeId,
        typeBytes,
        configBytes: cfgBytes,
        sampleRate,
        maxFrames,
        inputs: externalSpecs.get(typeId).inputs.map((port) => port.signal),
        outputs: externalSpecs.get(typeId).outputs.map((port) => port.signal),
        ops: [],
      },
    });
    return handle;
  },
  ext_destroy(handle) {
    const entry = extRecords.get(handle);
    if (entry) {
      entry.mod.manifold_node_destroy(entry.local);
      extRecords.delete(handle);
    } else if (handedOff.delete(handle)) releasedNodes.push(handle);
  },
  // Preparation never renders audio; only the AudioWorklet instance processes.
  // Any queued parameter writes flushed during warm-up still apply & record cleanly.
  ext_process() {},
  ext_process_with_params(
    handle,
    _frames,
    _inPtrs,
    _inPorts,
    _outPtrs,
    _outPorts,
    paramBufPtr,
    paramCount,
  ) {
    if (!paramCount || !paramBufPtr || !wasm) return;
    const entry = extRecords.get(handle);
    if (!entry) return;
    const u32 = new Uint32Array(wasm.memory.buffer);
    const f32 = new Float32Array(wasm.memory.buffer);
    const base = paramBufPtr >>> 2;
    for (let i = 0; i < paramCount; i++) {
      const off = base + (i << 2);
      const id = u32[off];
      const flags = u32[off + 1];
      const left = f32[off + 2];
      if (flags === 1) {
        const right = f32[off + 3];
        const accepted =
          typeof entry.mod.manifold_node_set_parameter_stereo === 'function'
            ? entry.mod.manifold_node_set_parameter_stereo(entry.local, id, left, right)
            : entry.mod.manifold_node_set_parameter(entry.local, id, 0.5 * (left + right));
        if (accepted === 1) entry.record.ops.push([5, id, left, right]);
      } else {
        const accepted = entry.mod.manifold_node_set_parameter(entry.local, id, left);
        if (accepted === 1) entry.record.ops.push([0, id, left]);
      }
    }
  },
  ext_set_parameter(handle, id, value) {
    const entry = extRecords.get(handle);
    if (!entry) return 0;
    const accepted = entry.mod.manifold_node_set_parameter(entry.local, id, value);
    if (accepted === 1) entry.record.ops.push([0, id, value]);
    return accepted;
  },
  ext_set_parameter_stereo(handle, id, left, right) {
    const entry = extRecords.get(handle);
    if (!entry) return 0;
    const accepted =
      typeof entry.mod.manifold_node_set_parameter_stereo === 'function'
        ? entry.mod.manifold_node_set_parameter_stereo(entry.local, id, left, right)
        : entry.mod.manifold_node_set_parameter(entry.local, id, 0.5 * (left + right));
    if (accepted === 1) entry.record.ops.push([5, id, left, right]);
    return accepted;
  },
  ext_parameter_target(handle, id) {
    const entry = extRecords.get(handle);
    return entry ? entry.mod.manifold_node_parameter_target(entry.local, id) : Number.NaN;
  },
  ext_send_event(handle, kind, a, b, c, value) {
    const entry = extRecords.get(handle);
    if (!entry) return;
    entry.mod.manifold_node_send_event(entry.local, kind, a, b, c, value);
    entry.record.ops.push([2, kind, a, b, c, value]);
  },
  ext_drain_midi() {
    return 0;
  },
  ext_reset(handle) {
    const entry = extRecords.get(handle);
    if (!entry) return;
    entry.mod.manifold_node_reset(entry.local);
    entry.record.ops.push([1]);
  },
  ext_meter(handle, band) {
    const entry = extRecords.get(handle);
    return entry ? entry.mod.manifold_node_meter(entry.local, band) : Number.NaN;
  },
  ext_latency(handle) {
    const entry = extRecords.get(handle);
    return entry && typeof entry.mod.manifold_node_latency === 'function'
      ? entry.mod.manifold_node_latency(entry.local) >>> 0
      : 0;
  },
  ext_tail(handle) {
    const entry = extRecords.get(handle);
    if (!entry) return 0;
    if (typeof entry.mod.manifold_node_tail === 'function') {
      return entry.mod.manifold_node_tail(entry.local) >>> 0;
    }
    return typeof entry.mod.manifold_node_latency === 'function'
      ? entry.mod.manifold_node_latency(entry.local) >>> 0
      : 0;
  },
  ext_set_quality_tier(handle, tier) {
    const entry = extRecords.get(handle);
    if (entry && typeof entry.mod.manifold_node_set_quality_tier === 'function') {
      entry.mod.manifold_node_set_quality_tier(tier >>> 0);
    }
  },
  ext_set_transport(handle, playing, tempoBpm, ppq, barStart, tsigNum, tsigDen, valid) {
    const entry = extRecords.get(handle);
    if (entry && typeof entry.mod.manifold_node_set_transport === 'function') {
      entry.mod.manifold_node_set_transport(
        playing,
        tempoBpm,
        ppq,
        barStart,
        tsigNum,
        tsigDen,
        valid,
      );
    }
  },
  ext_receive_resource(handle, slot, kind, metaPtr, metaLen, dataPtr, dataLen) {
    const entry = extRecords.get(handle);
    if (
      !entry ||
      typeof entry.mod.manifold_node_receive_resource !== 'function' ||
      typeof entry.mod.manifold_node_resource_buffer !== 'function'
    )
      return 0;
    const coreF32 = new Float32Array(wasm.memory.buffer);
    const meta = metaLen
      ? coreF32.slice(metaPtr >>> 2, (metaPtr >>> 2) + metaLen)
      : new Float32Array(0);
    const data = dataLen
      ? coreF32.slice(dataPtr >>> 2, (dataPtr >>> 2) + dataLen)
      : new Float32Array(0);
    const mod = entry.mod;
    const total = metaLen + dataLen;
    const dst = mod.manifold_node_resource_buffer(total);
    if (total > 0 && !dst) return 0;
    if (total > 0) {
      const modF32 = new Float32Array(mod.memory.buffer, dst, total);
      if (metaLen) modF32.set(meta, 0);
      if (dataLen) modF32.set(data, metaLen);
    }
    const accepted =
      mod.manifold_node_receive_resource.length === 7
        ? mod.manifold_node_receive_resource(
            entry.local,
            slot,
            kind,
            dst,
            metaLen,
            dst + metaLen * 4,
            dataLen,
          )
        : mod.manifold_node_receive_resource(entry.local, slot, kind, metaLen, dataLen);
    if (accepted === 1) entry.record.ops.push([3, slot, kind, meta, data]);
    return accepted;
  },
  ext_apply_command(handle, opcode, argsPtr, argsLen) {
    const entry = extRecords.get(handle);
    if (
      !entry ||
      typeof entry.mod.manifold_node_apply_command !== 'function' ||
      typeof entry.mod.manifold_node_resource_buffer !== 'function'
    )
      return 0;
    const coreF32 = new Float32Array(wasm.memory.buffer);
    const args = argsLen
      ? coreF32.slice(argsPtr >>> 2, (argsPtr >>> 2) + argsLen)
      : new Float32Array(0);
    const mod = entry.mod;
    const dst = mod.manifold_node_resource_buffer(argsLen);
    if (argsLen > 0 && !dst) return 0;
    if (argsLen > 0) new Float32Array(mod.memory.buffer, dst, argsLen).set(args);
    const accepted =
      mod.manifold_node_apply_command.length === 4
        ? mod.manifold_node_apply_command(entry.local, opcode, dst, argsLen)
        : mod.manifold_node_apply_command(entry.local, opcode, argsLen);
    if (accepted === 1) entry.record.ops.push([4, opcode, args]);
    return accepted;
  },
  ext_export_resource(handle, slot, kind, offset, metaPtr, metaCap, dataPtr, dataCap, outLensPtr) {
    const entry = extRecords.get(handle);
    if (!entry || typeof entry.mod.manifold_node_export_resource !== 'function') return 0;
    const mod = entry.mod;
    if (mod.manifold_node_export_resource(entry.local, slot, kind, offset, metaCap, dataCap) !== 1)
      return 0;
    const metaLen = mod.manifold_node_export_meta_len();
    const dataLen = mod.manifold_node_export_data_len();
    const coreF32 = new Float32Array(wasm.memory.buffer);
    const coreU32 = new Uint32Array(wasm.memory.buffer);
    const srcBase = mod.manifold_node_export_ptr() >>> 2;
    const modF32 = new Float32Array(mod.memory.buffer);
    if (metaCap > 0 && metaLen > 0) {
      coreF32.set(modF32.subarray(srcBase, srcBase + Math.min(metaLen, metaCap)), metaPtr >>> 2);
    }
    if (dataCap > 0 && dataLen > 0) {
      coreF32.set(
        modF32.subarray(srcBase + metaLen, srcBase + metaLen + Math.min(dataLen, dataCap)),
        dataPtr >>> 2,
      );
    }
    coreU32[outLensPtr >>> 2] = metaLen >>> 0;
    coreU32[(outLensPtr >>> 2) + 1] = dataLen >>> 0;
    return 1;
  },
  // Hot-swap state transfer runs only on the audio owner (prepared-processor.js).
  ext_transfer_state() {
    return 0;
  },
};

/** Load one compiled node module at a runtime-assigned index; returns its manifest. */
async function loadNodeModule(index, module) {
  if (nodeModules[index]) return nodeModules[index].manifest;
  const mod = (await instantiateNodeModule(module)).exports;
  if (mod.manifold_node_abi_version?.() !== 1)
    throw new Error('Incompatible Manifold node module ABI (expected manifold-node-v1)');
  const length = mod.manifold_node_manifest_len();
  const ptr = length ? mod.manifold_node_buffer(length) : 0;
  if (!ptr || mod.manifold_node_manifest_copy(ptr, length) !== length)
    throw new Error('Failed to read node module manifest');
  const bytes = new Uint8Array(mod.memory.buffer, ptr, length).slice();
  const manifest = JSON.parse(decoder.decode(bytes));
  const specs = manifest.nodes ?? [];
  for (const spec of specs) {
    const existingIndex = externalTypes.get(spec.typeId);
    if (existingIndex !== undefined && existingIndex !== index) {
      throw new Error(`Cannot override already-registered custom node typeId "${spec.typeId}"`);
    }
  }
  const corePtr = wasm.manifold_custom_buffer(length);
  if (!corePtr) throw new Error('Node module manifest upload failed');
  new Uint8Array(wasm.memory.buffer, corePtr, length).set(bytes);
  if (wasm.manifold_register_external_node(corePtr, length) !== 1)
    throw new Error('manifold-prepared.wasm rejected node module manifest');
  for (const spec of specs) {
    externalTypes.set(spec.typeId, index);
    externalSpecs.set(spec.typeId, spec);
  }
  nodeModules[index] = { exports: mod, manifest };
  return manifest;
}

/** Hand this preparation's live shadows to the audio owner as replayable records.
 * Shadows left by an earlier failed preparation stay here until Rust drops them. */
function handOffNodeRecords() {
  const records = [];
  for (const [handle, entry] of extRecords) {
    if (entry.generation !== generation) continue;
    entry.mod.manifold_node_destroy(entry.local);
    records.push(entry.record);
    handedOff.add(handle);
    extRecords.delete(handle);
  }
  return records;
}

function addExternalNode(nodeId, typeId, config) {
  const type = encoder.encode(typeId);
  const bytes = encoder.encode(JSON.stringify(config ?? {}));
  const ptr = wasm.manifold_custom_buffer(type.length + bytes.length);
  if (!ptr) throw new Error('Custom node upload failed');
  const memory = new Uint8Array(wasm.memory.buffer, ptr, type.length + bytes.length);
  memory.set(type);
  memory.set(bytes, type.length);
  return wasm.manifold_graph_custom_node(nodeId, ptr, type.length, ptr + type.length, bytes.length);
}

function addGraphNode(node, initialParameters) {
  const packType = `manifold/${node.type}`;
  if (!node.customSpec && externalTypes.has(packType)) {
    return addExternalNode(node.id, packType, packNodeConfig(node, initialParameters));
  }
  if (externalTypes.has(node.type)) {
    // An authored spec must describe exactly the node the loaded module exports.
    if (node.customSpec)
      assertCustomMatch(
        validateCustomSpec(externalSpecs.get(node.type)),
        validateCustomSpec(node.customSpec),
      );
    return addExternalNode(node.id, node.type, node.config ?? {});
  }
  if (node.customSpec) return addCustomNode(node);
  const entry = PORT_CATALOG[node.type];
  if (!entry)
    throw new Error(
      `Node type "${node.type}" is not loaded; pass its .wasm module in { modules: [...] }`,
    );
  return wasm.manifold_graph_node(node.id, entry.code, node.a ?? 0, node.b ?? 0);
}

function discoverCustomNodes() {
  if (wasm.manifold_register_custom_nodes && wasm.manifold_register_custom_nodes() !== 1) {
    throw new Error('Custom factory registration failed');
  }
  if (!wasm.manifold_custom_registry_manifest_len) return undefined;
  const length = wasm.manifold_custom_registry_manifest_len();
  const ptr = wasm.manifold_custom_buffer(length);
  if (!ptr || wasm.manifold_custom_registry_manifest_copy(ptr, length) !== length) {
    throw new Error('Custom registry manifest copy failed');
  }
  // TextDecoder needs an unshared view in some browsers.
  const bytes = new Uint8Array(wasm.memory.buffer, ptr, length).slice();
  const manifest = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes));
  registerCustomManifest(manifest);
  return manifest;
}

function addCustomNode(node) {
  const definition = getCustomNode(node.type);
  if (!definition || !wasm.manifold_graph_custom_node) {
    throw new Error(`No prepared Wasm factory for ${node.type}`);
  }
  assertCustomMatch(definition.customSpec, validateCustomSpec(node.customSpec));
  const type = encoder.encode(node.type);
  const config = encoder.encode(JSON.stringify(node.config));
  const length = type.length + config.length;
  const ptr = wasm.manifold_custom_buffer(length);
  if (!ptr) throw new Error('Custom node upload failed');
  const bytes = new Uint8Array(wasm.memory.buffer, ptr, length);
  bytes.set(type);
  bytes.set(config, type.length);
  return wasm.manifold_graph_custom_node(
    node.id,
    ptr,
    type.length,
    ptr + type.length,
    config.length,
  );
}

const handles = new Set();
self.onmessage = async ({ data }) => {
  try {
    if (data.type === 'init') {
      const coreMod = data.module ?? (await WebAssembly.compile(data.bytes));
      const envImports = {
        memory: data.memory,
        manifold_allocation_probe() {},
      };
      wasm = (
        await WebAssembly.instantiate(coreMod, {
          env: envImports,
          './env': envImports,
          manifold_ext: extImports,
          './manifold_ext': extImports,
        })
      ).exports;
      if (
        wasm.memory !== data.memory ||
        wasm.manifold_version?.() !== 5 ||
        wasm.manifold_prepared_version?.() !== 5
      )
        throw new Error('Incompatible shared prepared graph module');
      const tls = wasm.manifold_prepared_allocate(wasm.__tls_size.value, wasm.__tls_align.value);
      if (!tls) throw new Error('Compiler TLS allocation failed');
      wasm.__wasm_init_tls(tls);
      const stack = wasm.manifold_prepared_allocate(1048576, 16);
      if (!stack) throw new Error('Compiler stack allocation failed');
      wasm.__stack_pointer.value = stack + 1048576;
      postMessage({ type: 'initialized', customManifest: discoverCustomNodes() });
    } else if (data.type === 'load-modules') {
      const manifests = await Promise.all(
        data.modules.map(async ({ index, module, bytes }) => ({
          index,
          manifest: await loadNodeModule(index, module ?? (await WebAssembly.compile(bytes))),
        })),
      );
      postMessage({ type: 'modules-loaded', requestId: data.requestId, manifests });
    } else if (data.type === 'prepare') {
      const started = performance.now();
      const graph = data.project.signal;
      generation++;
      if (
        !wasm ||
        wasm.manifold_graph_begin(graph.nodes.length, graph.connections.length) !== 1 ||
        wasm.manifold_graph_patchable(1) !== 1
      )
        throw new Error('Graph capacity exceeded');
      for (const node of graph.nodes) {
        if (addGraphNode(node, graph.initialParameters) !== 1) {
          throw new Error(`Rust rejected node ${node.id}`);
        }
      }
      for (const edge of graph.connections) {
        if (
          wasm.manifold_graph_edge_ports(
            edge.from,
            edge.outputPort ?? 0,
            edge.to,
            edge.inputPort,
          ) !== 1
        ) {
          throw new Error('Rust rejected edge');
        }
      }
      if (graph.io) {
        const bytes = new TextEncoder().encode(JSON.stringify(graph.io));
        if (wasm.manifold_graph_io_begin?.(bytes.length) !== 1)
          throw new Error('I/O layout upload unavailable');
        new Uint8Array(wasm.memory.buffer, wasm.manifold_graph_io_ptr(), bytes.length).set(bytes);
        if (wasm.manifold_graph_io_commit() !== 1) throw new Error('Rust rejected I/O layout');
      }
      const later = [];
      for (const parameter of graph.initialParameters ?? []) {
        if (
          wasm.manifold_graph_initial_parameter(parameter.nodeId, parameter.id, parameter.value) !==
          1
        )
          later.push(parameter);
      }
      if (data.project.modulation) {
        applyProjectModulation(wasm, data.project.modulation);
      }
      if (wasm.manifold_prepare(data.sampleRate, 2048) !== 1)
        throw new Error('Rust rejected graph preparation');
      if (graph.idleSleep && typeof wasm.manifold_set_idle_sleep === 'function') {
        wasm.manifold_set_idle_sleep(1);
      }
      for (const parameter of later) {
        if (
          wasm.manifold_set_node_parameter(parameter.nodeId, parameter.id, parameter.value) !== 1
        ) {
          throw new Error('Rust rejected initial parameter');
        }
      }
      if (wasm.manifold_graph_reset_processing() !== 1)
        throw new Error('Initial graph state reset failed');
      for (const asset of data.project.assets ?? []) {
        const { nodeId, stereo, sourceRate } = decodeSampleAsset(asset);
        const ptr = wasm.manifold_resource_begin(
          nodeId,
          0,
          NODE_RESOURCE.STEREO_PCM,
          1,
          stereo.length,
        );
        if (!ptr) throw new Error('Sample asset preparation failed');
        const view = new Float32Array(wasm.memory.buffer, ptr, 1 + stereo.length);
        view[0] = sourceRate;
        view.set(stereo, 1);
        if (wasm.manifold_resource_commit() !== 1) throw new Error('Loop asset loading failed');
        // Loading a stopped take clears transport. Restore all authored
        // controls afterward, in declared parameter order.
        for (const parameter of graph.initialParameters.filter(
          (p) =>
            p.nodeId === nodeId &&
            graph.nodes.find((node) => node.id === nodeId).type === 'loop-capture',
        )) {
          if (wasm.manifold_set_node_parameter(nodeId, parameter.id, parameter.value) !== 1)
            throw new Error('Loop transport restoration failed');
        }
      }
      for (const target of data.project.targets ?? []) {
        const ptr = wasm.manifold_resource_begin(
          target.nodeId,
          target.target ?? 0,
          NODE_RESOURCE.PARTIAL_SET,
          1,
          target.values.length,
        );
        if (!ptr) throw new Error('Partial set preparation failed');
        const view = new Float32Array(wasm.memory.buffer, ptr, 1 + target.values.length);
        view[0] = target.fundamental;
        view.set(target.values, 1);
        if (wasm.manifold_resource_commit() !== 1) throw new Error('Partial set loading failed');
      }
      for (const res of data.project.nodeResources ?? []) {
        const meta = res.meta ?? [];
        const payload = res.data ?? [];
        const ptr = wasm.manifold_resource_begin(
          res.nodeId,
          res.slot ?? 0,
          res.kind,
          meta.length,
          payload.length,
        );
        if (!ptr) throw new Error('Node resource preparation failed');
        const view = new Float32Array(wasm.memory.buffer, ptr, meta.length + payload.length);
        if (meta.length) view.set(meta, 0);
        if (payload.length) view.set(payload, meta.length);
        if (wasm.manifold_resource_commit() !== 1) throw new Error('Node resource loading failed');
      }
      for (const binding of data.project.sampleBindings ?? []) {
        if (
          wasm.manifold_resource_export(
            binding.sourceNodeId,
            0,
            NODE_RESOURCE.STEREO_PCM,
            0,
            0,
            0,
          ) !== 1
        ) {
          throw new Error('Sample binding failed');
        }
        const metaLen = wasm.manifold_resource_export_meta_len();
        const dataLen = wasm.manifold_resource_export_data_len();
        if (
          !dataLen ||
          wasm.manifold_resource_export(
            binding.sourceNodeId,
            0,
            NODE_RESOURCE.STEREO_PCM,
            0,
            metaLen,
            dataLen,
          ) !== 1
        ) {
          throw new Error('Sample binding failed');
        }
        const srcBase = wasm.manifold_resource_export_ptr() >>> 2;
        const exported = new Float32Array(wasm.memory.buffer).slice(
          srcBase,
          srcBase + metaLen + dataLen,
        );
        const dstPtr = wasm.manifold_resource_begin(
          binding.nodeId,
          0,
          NODE_RESOURCE.STEREO_PCM,
          metaLen,
          dataLen,
        );
        if (!dstPtr) throw new Error('Sample binding failed');
        new Float32Array(wasm.memory.buffer, dstPtr, metaLen + dataLen).set(exported);
        if (wasm.manifold_resource_commit() !== 1) throw new Error('Sample binding failed');
      }
      for (const node of graph.nodes.filter((node) => node.type === 'retrospective-capture')) {
        const frames = wasm.manifold_get_node_meter(node.id, 13);
        const argPtr = wasm.manifold_command_args(1);
        if (!Number.isFinite(frames) || !argPtr)
          throw new Error('Capture staging preparation failed');
        new Float32Array(wasm.memory.buffer, argPtr, 1)[0] = frames;
        if (wasm.manifold_command(node.id, 1, 1) !== 1)
          throw new Error('Capture staging preparation failed');
      }
      const handle = wasm.manifold_prepared_take();
      if (!handle) throw new Error('Missing prepared engine');
      handles.add(handle);
      try {
        if (wasm.manifold_prepared_identity_begin(handle) !== 1)
          throw new Error('Identity preparation failed');
        for (const pair of data.identity ?? []) {
          if (wasm.manifold_prepared_identity(handle, pair.nextId, pair.previousId) !== 1)
            throw new Error('Identity table exceeded capacity');
        }
        for (const parameter of data.inheritance ?? []) {
          if (
            wasm.manifold_prepared_inherit(
              handle,
              parameter.nextId,
              parameter.id,
              parameter.previousId,
            ) !== 1
          )
            throw new Error('Parameter inheritance exceeded capacity');
        }
        for (const loop of data.loops ?? []) {
          if (wasm.manifold_prepared_state_identity(handle, loop.nextId, loop.previousId) !== 1)
            throw new Error('State identity preparation failed');
          for (const parameter of loop.parameters) {
            if (
              wasm.manifold_prepared_state_meta(
                handle,
                loop.nextId,
                parameter.id,
                parameter.value,
                Number(parameter.inherit),
              ) !== 1
            )
              throw new Error('State meta preparation failed');
          }
        }
        for (const pair of data.resources ?? []) {
          if (wasm.manifold_prepared_resource_identity(handle, pair.nextId, pair.previousId) !== 1)
            throw new Error('Resource identity exceeded capacity');
        }
        const values = new Float32Array(data.parameterBank, 4);
        for (let index = 0; index < graph.initialParameters.length; index++) {
          const parameter = graph.initialParameters[index];
          const value = wasm.manifold_prepared_parameter_target(
            handle,
            parameter.nodeId,
            parameter.id,
          );
          if (!Number.isFinite(value))
            throw new Error(`DSP target readback unavailable: ${parameter.nodeId}/${parameter.id}`);
          values[index] = value;
        }
      } catch (error) {
        handles.delete(handle);
        wasm.manifold_prepared_release(handle);
        throw error;
      }
      const nodeInstances = handOffNodeRecords();
      // No compiler access to this engine follows until an explicit retire.
      postMessage({
        type: 'prepared',
        requestId: data.requestId,
        handle,
        nodeInstances,
        inputPtr: wasm.manifold_prepared_input_ptr(handle),
        outputPtr: wasm.manifold_prepared_output_ptr(handle),
        preparationMs: performance.now() - started,
        memoryBytes: wasm.memory.buffer.byteLength,
      });
    } else if (data.type === 'retire') {
      if (!handles.delete(data.handle)) throw new Error('Invalid retired handle');
      releasedNodes = [];
      wasm.manifold_prepared_release(data.handle);
      postMessage({ type: 'retired', requestId: data.requestId, releasedNodes });
    } else if (data.type === 'close') {
      for (const handle of handles) wasm.manifold_prepared_release(handle);
      handles.clear();
      postMessage({ type: 'closed', requestId: data.requestId });
      self.close();
    }
  } catch (error) {
    postMessage({
      type: 'error',
      requestId: data.type === 'init' ? 'initialized' : data.requestId,
      message: String(error),
    });
  }
};
