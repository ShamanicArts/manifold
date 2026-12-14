import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createEffect, svf } from '@shamanicarts/manifold';
import {
  createDevicePackage,
  saveProjectPackage,
  readProjectPackage,
} from '@shamanicarts/manifold/package';
import { mountCustomView } from '@shamanicarts/manifold-ui-web/custom-view';
import { pluginRuntime } from '../src/plugin-runtime.js';
import orbit from '../../packages/manifold/examples/orbit.js';

test('packaging Orbit and reopening a saved package retains the authored layout and imports', async () => {
  const directory = mkdtempSync(join(tmpdir(), 'manifold-orbit-'));
  const example = fileURLToPath(
    new URL('../../packages/manifold/examples/orbit.js', import.meta.url),
  );
  const cli = fileURLToPath(new URL('../../packages/manifold/cli.js', import.meta.url));
  let original;
  try {
    execFileSync(process.execPath, [cli, 'package', example, '--out', directory]);
    const manifest = JSON.parse(readFileSync(join(directory, 'export.json'), 'utf8'));
    original = await readProjectPackage(readFileSync(join(directory, manifest.package), 'utf8'));
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
  const saved = saveProjectPackage(original, original.state);
  const reopened = await readProjectPackage(JSON.stringify(saved));
  assert.deepEqual(reopened.presentation.webView, orbit.toPresentation().webView);
  const plain = await createDevicePackage(original.state);
  assert.equal(plain.presentation, undefined);
  await assert.rejects(
    readProjectPackage({
      ...plain,
      presentation: { view: [], webView: { version: 1, source: 'export default (' } },
    }),
  );
});

test('packaged custom view follows host automation and writes the host slot in normalized units', async () => {
  const d = createEffect({ id: 'sweep', name: 'Sweep' });
  const filter = d.add('filter', svf);
  d.control('hz', filter.parameters.cutoff, { min: 100, max: 1100, default: 400 });
  d.chain(d.inputs.audio, filter, d.outputs.audio);
  d.webView({
    role: 'instrument',
    source: `export default function sweep(){return {mount(el,api){
  el.move=(hz)=>api.set('/hz',hz);
  return {update(){el.hz=api.value('/hz')},dispose(){}};
 }}}`,
  });
  const { presentation, state } = await createDevicePackage(d);
  const sent = [];
  const host = pluginRuntime(
    { presentation, endpoints: state.endpoints, initialParameters: state.signal.initialParameters },
    (event) => sent.push(event),
  );
  const endpoint = state.endpoints.find((ep) => ep.path === '/hz');
  const automate = (normalized) =>
    host.receive({
      nodes: state.signal.nodes,
      controls: [
        {
          id: 91,
          nodeId: endpoint.nodeId,
          parameterId: endpoint.id,
          min: 100,
          max: 1100,
          normalized,
        },
      ],
    });
  automate(0.25);
  const el = { style: {}, replaceChildren() {} };
  const mounted = await mountCustomView(el, presentation.webView, host);
  assert.equal(el.hz, 350);
  await el.move(600);
  assert.deepEqual(sent, [
    { kind: 'gesture-begin', id: 91 },
    { kind: 'parameter', id: 91, value: 0.5 },
    { kind: 'gesture-end', id: 91 },
  ]);
  assert.equal(el.hz, 350, 'wait for host acceptance');
  automate(0.5);
  assert.equal(el.hz, 600);
  await assert.rejects(
    host.request({
      operation: 'parameter.batch',
      edits: [
        { path: '/hz', value: 900 },
        { path: '/missing', value: 8 },
      ],
    }),
  );
  assert.equal(sent.length, 3);
  mounted.dispose();
  automate(0.75);
  assert.equal(el.hz, 600);
});
