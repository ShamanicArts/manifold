// The same static renderer ships with every device. Bundle as a single classic
// script so the WebView's private URL scheme never needs module fetches.
import { build } from 'esbuild';
import { copyFile, writeFile } from 'node:fs/promises';
import { editorModules } from './editor-modules.js';
await build({
  entryPoints: ['src/plugin-editor.js'],
  bundle: true,
  format: 'iife',
  target: 'es2022',
  minify: true,
  outfile: 'dist/editor/editor.js',
});
await copyFile('plugin.html', 'dist/editor/index.html');
await writeFile(
  'dist/editor/modules.json',
  JSON.stringify(
    Object.fromEntries(Object.entries(editorModules).map(([name, { version }]) => [name, version])),
  ),
);
