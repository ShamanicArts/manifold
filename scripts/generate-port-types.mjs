import { PORT_CATALOG } from '../packages/manifold/catalog.generated.js';
import { NODE_METADATA, NODE_METERS } from '../packages/manifold/node-metadata.js';
import { resolvePackId } from '../packages/manifold/pack-manifest.js';

const escapeJsDoc = (text) => String(text ?? '').replaceAll('*/', '*\\/');

const ids = Object.keys(PORT_CATALOG).sort();
console.log('/**');
console.log(
  ' * Generated port, signal, configuration, and parameter catalog for all Manifold DSP primitives.',
);
console.log(' * @module');
console.log(' */');
console.log('// Generated from manifold-core graph metadata. Run scripts/update-port-catalog.sh.');
console.log(
  '/** Canonical port, configuration, and parameter metadata keyed by DSP primitive type. */',
);
console.log('export declare const PORT_CATALOG: {');
for (const id of ids) {
  const spec = PORT_CATALOG[id];
  const meta = NODE_METADATA[id];
  const pack = resolvePackId(id) ?? 'core';
  const meters = NODE_METERS[id];
  const docParts = [];
  if (meta?.description) docParts.push(escapeJsDoc(meta.description));
  const tags = [`Pack: ${pack}`];
  if (meta?.category) tags.push(`Category: ${escapeJsDoc(meta.category)}`);
  if (meters?.length) tags.push(`Meters: ${escapeJsDoc(meters.join(', '))}`);
  docParts.push(`(${tags.join(' · ')})`);
  console.log(`  /** ${docParts.join(' ')} */`);
  console.log(`  readonly ${JSON.stringify(id)}: {`);
  console.log(`    readonly code: ${spec.code};`);
  console.log(
    `    readonly args: { ${Object.entries(spec.args)
      .map(([key, value]) => `readonly ${key}: ${value};`)
      .join(' ')} };`,
  );
  console.log(
    `    readonly configuration: { ${Object.entries(spec.configuration)
      .map(
        ([key, field]) =>
          `readonly ${JSON.stringify(key)}: { readonly argument: ${JSON.stringify(field.argument)}; readonly min: ${field.min}; ${field.max === undefined ? '' : `readonly max: ${field.max};`} readonly default: ${field.default} };`,
      )
      .join(' ')} };`,
  );
  for (const direction of ['inputs', 'outputs']) {
    const ports = spec[direction].map(
      (port) =>
        `{ readonly name: ${JSON.stringify(port.name)}; readonly signal: ${JSON.stringify(port.signal)}${port.parameter === undefined ? '' : `; readonly parameter: ${port.parameter}`} }`,
    );
    console.log(`    readonly ${direction}: readonly [${ports.join(', ')}];`);
  }
  console.log(
    '    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];',
  );
  if (spec.capabilities) {
    const capFields = Object.entries(spec.capabilities)
      .map(
        ([key, value]) =>
          `readonly ${key}: ${typeof value === 'number' ? value : value ? 'true' : 'false'}`,
      )
      .join('; ');
    console.log(`    readonly capabilities: { ${capFields} };`);
  }
  console.log('  };');
}
console.log('};');
console.log('/** Union of every built-in and official pack Manifold DSP primitive identifier. */');
console.log('export type PrimitiveType = keyof typeof PORT_CATALOG;');
console.log('/** Signal domain carried by a Manifold graph port. */');
console.log('export type SignalType = "audio" | "control" | "midi" | "partials" | "ambisonics";');
console.log('/** Static port contract descriptor emitted by `manifold-core`. */');
console.log(
  'export interface PortDescription { readonly name: string; readonly signal: SignalType; readonly parameter?: number; }',
);
console.log('/** Full catalog contract entry for a Manifold DSP primitive. */');
console.log('export type PrimitiveDescription = typeof PORT_CATALOG[PrimitiveType];');
