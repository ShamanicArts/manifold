# Custom Rust DSP Nodes Reference

Users can author external Rust DSP nodes without editing Manifold core, compile them into a custom prepared Wasm engine or native plug-in registry, and wire them directly inside JS/TS `Device` declarations.

## 1. Rust Side (`CustomNode` + `CustomNodeFactory`)

Implement `CustomNode` and `CustomNodeFactory` from `manifold-core::custom_node`:
- Allocate all scratch buffers inside `prepare(...)` — `process(...)` must remain lock-free and allocation-free.
- Register the factory in a native `NodeRegistry`, or export `manifold_register_custom_nodes` calling `manifold_web::register_custom_node_factory` for a custom prepared Wasm build.
- Export `CustomNodeSpec::to_json()` (single node) or `NodeRegistry::manifest_json()` (multi-node bundle).

## 2. JavaScript / TypeScript Device Authoring

```js
import { createEffect, defineCustomNode, registerCustomManifest, getCustomNode } from '@shamanicarts/manifold';

// spec is the JSON object from CustomNodeSpec::to_json().
const tapeSat = defineCustomNode(spec);

const fx = createEffect({ id: 'warm', name: 'Warm' });
const sat = fx.add('sat', tapeSat).configure({ drive: 2.8 });
fx.connect(fx.inputs.audio, sat.inputs.audio);
fx.connect(sat.outputs.out, fx.outputs.audio);

const drive = fx.control('drive', sat.parameters.drive);
fx.present((ui) => ui.control(drive));

const projectJson = fx.toProjectJson();
```

For multi-node registries:
- Call `registerCustomManifest(manifestJson)` with the parsed object from `NodeRegistry::manifest_json()`.
- Look up definitions with `getCustomNode(typeId)` or `listCustomNodes()`.
- In the browser, pass `preparedWasmUrl` pointing to your custom-compiled prepared engine to `startEffect`, `startInstrument`, or `BrowserDeviceHost` (requires cross-origin isolation COOP/COEP).

See `docs/custom-nodes.md` and `examples/custom-tape-saturator/` in the Manifold repository for a full end-to-end crate and test.
