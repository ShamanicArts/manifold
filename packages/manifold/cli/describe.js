// `manifold describe` and `manifold packs`: primitive and pack catalog listings.
import { stat } from 'node:fs/promises';
import { relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describePrimitive, listPrimitives } from '../creative.js';
import { PACK_MANIFEST } from '../pack-manifest.js';
import { PKG_DIR } from './shared.js';

export function cmdDescribe(positionals, flags) {
  if (flags.help) {
    console.log(
      'Usage: manifold describe [primitive | list] [--json]\n  Inspect exact ports, parameters, [min..max], defaults, and choices for any built-in primitive.',
    );
    return 0;
  }
  const target = positionals[0] ?? 'list';
  if (target === 'list') {
    const all = listPrimitives();
    if (flags.json) {
      console.log(
        JSON.stringify(
          all.map((p) => ({
            type: p.type,
            exportName: p.exportName,
            label: p.label,
            pack: p.pack,
            category: p.category,
            role: p.role,
            description: p.description,
            meters: p.meters,
            ...(p.audition ? { audition: p.audition } : {}),
            inputs: p.inputs,
            outputs: p.outputs,
            parameters: p.parameters,
          })),
          null,
          2,
        ),
      );
      return 0;
    }
    console.log(`Manifold primitives (${all.length}):\n`);
    for (const p of all) {
      const ins =
        (p.inputs ?? [])
          .filter((i) => i.parameter === undefined || i.parameter === null)
          .map((i) => `${i.name}:${i.signal}`)
          .join(', ') || 'none';
      const outs = (p.outputs ?? []).map((o) => `${o.name}:${o.signal}`).join(', ') || 'none';
      console.log(
        `  ${p.exportName.padEnd(24)} (${p.type.padEnd(22)})  in:[${ins}]  out:[${outs}]`,
      );
    }
    console.log(
      "\nRun 'manifold describe <name>' (e.g. 'manifold describe modulatedSvf') for parameter ranges, mod inputs, and meters.",
    );
    return 0;
  }

  const spec = describePrimitive(target);
  const meters = spec.meters ?? [];
  if (flags.json) {
    console.log(JSON.stringify(spec, null, 2));
    return 0;
  }
  const paramById = new Map((spec.parameters ?? []).map((p) => [p.id, p]));
  const signalInputs = (spec.inputs ?? []).filter(
    (p) => p.parameter === undefined || p.parameter === null,
  );
  const paramInputs = (spec.inputs ?? []).filter(
    (p) => p.parameter !== undefined && p.parameter !== null,
  );
  console.log(`${spec.label} — export: ${spec.exportName}  (type: '${spec.type}')`);
  console.log(`  Pack:    ${spec.pack}  |  Category: ${spec.category}  |  Role: ${spec.role}`);
  if (spec.description) {
    console.log(`  Summary: ${spec.description}`);
  }
  console.log(
    `  Inputs:  ${signalInputs.map((p) => `${p.name} (${p.signal})`).join(', ') || 'none'}`,
  );
  if (paramInputs.length) {
    const modList = paramInputs.map((p) => {
      if (p.name.startsWith('parameter:')) {
        const paramName = paramById.get(p.parameter)?.name;
        return paramName ? `${p.name} (${paramName})` : p.name;
      }
      return p.name;
    });
    console.log(`  Mod in:  ${modList.join(', ')} (control)`);
  }
  console.log(
    `  Outputs: ${(spec.outputs ?? []).map((p) => `${p.name} (${p.signal})`).join(', ') || 'none'}`,
  );
  if (meters.length) {
    console.log(`  Meters:  ${meters.join(', ')}`);
  }
  if (spec.configuration && Object.keys(spec.configuration).length) {
    console.log('  Config:');
    for (const [k, field] of Object.entries(spec.configuration)) {
      console.log(
        `    ${k}: min=${field.min}${field.max === undefined ? '' : ` max=${field.max}`} default=${field.default}`,
      );
    }
  }
  console.log('  Parameters:');
  if (!(spec.parameters ?? []).length) {
    console.log('    (none)');
  } else {
    for (const p of spec.parameters) {
      const choices = p.choices
        ? `  choices=[${p.choices.map((c, i) => `${p.choiceValues?.[i] ?? i}:${c}`).join(', ')}]`
        : '';
      const unit = p.unit ? ` (${p.unit})` : '';
      const desc = p.description ? ` — ${p.description}` : '';
      const kind = p.discrete ? 'int ' : '';
      console.log(
        `    ${(p.name ?? `#${p.id}`).padEnd(18)} [${kind}${p.min}..${p.max}, def ${p.default}]  ${p.label ?? ''}${unit}${choices}${desc}`,
      );
    }
  }
  console.log(`\n  import { createEffect, ${spec.exportName} } from '@shamanicarts/manifold';`);
  return 0;
}

async function wasmSize(url) {
  if (url.protocol !== 'file:') return null;
  try {
    return (await stat(fileURLToPath(url))).size;
  } catch {
    return null;
  }
}

function wasmDisplayPath(url) {
  if (PKG_DIR && url.protocol === 'file:') {
    return relative(PKG_DIR, fileURLToPath(url));
  }
  return url.href;
}

function packPrimitive(p) {
  return {
    type: p.type,
    exportName: p.exportName,
    inputs: (p.inputs ?? [])
      .filter((port) => port.parameter === undefined || port.parameter === null)
      .map((port) => ({ name: port.name, signal: port.signal })),
    outputs: (p.outputs ?? []).map((port) => ({ name: port.name, signal: port.signal })),
    parameterCount: (p.parameters ?? []).length,
  };
}

/** Core manifold.wasm + every manifold-node-v1 pack, with what each contributes. */
async function packInventory() {
  const primitives = listPrimitives();
  const packed = new Set(Object.values(PACK_MANIFEST).flatMap((pack) => Object.keys(pack.types)));
  const coreUrl = new URL('../runtime/manifold.wasm', import.meta.url);
  const entries = [
    {
      id: 'core',
      wasm: wasmDisplayPath(coreUrl),
      bytes: await wasmSize(coreUrl),
      primitives: primitives.filter((p) => !packed.has(p.type)).map(packPrimitive),
    },
  ];
  for (const pack of Object.values(PACK_MANIFEST)) {
    entries.push({
      id: pack.id,
      wasm: wasmDisplayPath(pack.url),
      bytes: await wasmSize(pack.url),
      primitives: primitives
        .filter((p) => p.type in pack.types)
        .map((p) => ({ ...packPrimitive(p), typeId: pack.types[p.type] })),
    });
  }
  return entries;
}

const kib = (bytes) => (bytes === null ? 'missing' : `${(bytes / 1024).toFixed(1)} KiB`);

export async function cmdPacks(positionals, flags) {
  if (flags.help) {
    console.log(
      'Usage: manifold packs [core | <pack-id>] [--json]\n  List core manifold.wasm and the manifold-node-v1 .wasm packs loaded on demand, or every primitive in one of them.',
    );
    return 0;
  }
  const inventory = await packInventory();
  const target = positionals[0];
  if (target === undefined) {
    if (flags.json) {
      console.log(
        JSON.stringify(
          inventory.map(({ primitives, ...entry }) => ({
            ...entry,
            primitiveCount: primitives.length,
            ...(entry.id === 'core' ? {} : { primitives: primitives.map((p) => p.exportName) }),
          })),
          null,
          2,
        ),
      );
      return 0;
    }
    for (const entry of inventory) {
      const label =
        entry.id === 'core'
          ? 'core (always loaded)'
          : entry.primitives.length
            ? `${entry.id} (loaded when a graph uses it)`
            : `${entry.id} (standalone pack module; load explicitly by URL)`;
      console.log(
        `${label}\n  ${entry.wasm}  ${kib(entry.bytes)}  ${entry.primitives.length} primitives`,
      );
      if (entry.id !== 'core' && entry.primitives.length) {
        console.log(`  ${entry.primitives.map((p) => p.exportName).join(', ')}`);
      }
    }
    console.log(
      "\nRun 'manifold packs <id>' (e.g. 'manifold packs manifold-fx' or 'manifold packs core') for ports.",
    );
    return 0;
  }
  const entry = inventory.find((item) => item.id === target);
  if (!entry) {
    throw new Error(
      `Unknown pack '${target}'. Known: ${inventory.map((item) => item.id).join(', ')}`,
    );
  }
  if (flags.json) {
    console.log(JSON.stringify(entry, null, 2));
    return 0;
  }
  console.log(
    `${entry.id} — ${entry.wasm}  ${kib(entry.bytes)}  ${entry.primitives.length} primitives\n`,
  );
  for (const p of entry.primitives) {
    const ins = p.inputs.map((port) => `${port.name}:${port.signal}`).join(', ') || 'none';
    const outs = p.outputs.map((port) => `${port.name}:${port.signal}`).join(', ') || 'none';
    console.log(
      `  ${p.exportName.padEnd(24)} (${p.type.padEnd(22)})  in:[${ins}]  out:[${outs}]  params:${p.parameterCount}`,
    );
  }
  return 0;
}
