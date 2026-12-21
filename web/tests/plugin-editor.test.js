import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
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
import { mountCustomView } from '@shamanicarts/manifold/ui/custom-view';
import { pluginRuntime } from '../src/plugin-runtime.js';

test('packaging a custom-WebView Device and reopening a saved package retains the authored layout and imports', async () => {
  const directory = mkdtempSync(join(tmpdir(), 'manifold-webview-pkg-'));
  const fixturePath = join(directory, 'custom-face.mjs');
  const expectedWebView = {
    version: 1,
    role: 'instrument',
    height: 360,
    dependencies: { '@shamanicarts/manifold/ui/control-panel': '0.2.38' },
    layout: [{ path: '/cutoff', x: 4, y: 12, width: 40, label: 'Cutoff' }],
    source: `import { mountControlPanel } from '@shamanicarts/manifold/ui/control-panel';
export default function createView() {
  return {
    mount(el, api) {
      const panel = mountControlPanel(el, api, { layout: api.layout() });
      return { update() { panel.update(); }, dispose() { panel.dispose(); } };
    },
  };
}`,
  };
  writeFileSync(
    fixturePath,
    `import { createEffect, svf } from '@shamanicarts/manifold';
const fx = createEffect({ id: 'custom-face', name: 'Custom Face' });
const filter = fx.add('filter', svf);
fx.control('cutoff', filter.parameters.cutoff, { min: 100, max: 8000, default: 1200 });
fx.chain(fx.inputs.audio, filter, fx.outputs.audio);
fx.webView(${JSON.stringify({
      role: expectedWebView.role,
      height: expectedWebView.height,
      dependencies: expectedWebView.dependencies,
      layout: expectedWebView.layout,
      source: expectedWebView.source,
    })});
export default fx;
`,
  );
  const cli = fileURLToPath(new URL('../../packages/manifold/cli.js', import.meta.url));
  const outDir = join(directory, 'out');
  let original;
  try {
    execFileSync(process.execPath, [cli, 'package', fixturePath, '--out', outDir]);
    const manifest = JSON.parse(readFileSync(join(outDir, 'export.json'), 'utf8'));
    original = await readProjectPackage(readFileSync(join(outDir, manifest.package), 'utf8'));
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
  const saved = saveProjectPackage(original, original.state);
  const reopened = await readProjectPackage(JSON.stringify(saved));
  assert.deepEqual(reopened.presentation.webView, expectedWebView);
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
