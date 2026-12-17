import { defineConfig } from "vite";
import { resolve } from "node:path";
import { existsSync, readFileSync } from "node:fs";
import { liveProjectBridge } from './live-project-bridge.js';
import { pluginExportBridge } from './plugin-export-bridge.js';

function manifoldRuntimeAssets() {
  const runtimeDir = resolve(import.meta.dirname, '../packages/manifold/runtime');
  const assets = new Map([
    ['/manifold.wasm', { file: resolve(runtimeDir, 'manifold.wasm'), name: 'manifold.wasm', mime: 'application/wasm' }],
    ['/manifold-prepared.wasm', { file: resolve(runtimeDir, 'manifold-prepared.wasm'), name: 'manifold-prepared.wasm', mime: 'application/wasm' }],
    // Every modular pack built by scripts/build-wasm.sh.
    ...['fx', 'synth', 'spectral', 'main', 'sampler', 'looper', 'tape', 'analysis'].map((pack) => [`/packs/manifold-${pack}.wasm`, {
      file: resolve(runtimeDir, `packs/manifold-${pack}.wasm`),
      name: `packs/manifold-${pack}.wasm`,
      mime: 'application/wasm',
    }]),
  ]);
  const serve = (request, response, next) => {
    const pathname = request.url?.split('?')[0];
    const asset = pathname && assets.get(pathname);
    if (!asset || !existsSync(asset.file)) return next();
    response.setHeader('Content-Type', asset.mime);
    response.setHeader('Cross-Origin-Resource-Policy', 'same-origin');
    response.end(readFileSync(asset.file));
  };
  return {
    name: 'manifold-runtime-assets',
    configureServer(server) { server.middlewares.use(serve); },
    configurePreviewServer(server) { server.middlewares.use(serve); },
    generateBundle() {
      for (const asset of assets.values()) {
        if (!existsSync(asset.file)) continue;
        this.emitFile({ type: 'asset', fileName: asset.name, source: readFileSync(asset.file) });
      }
    },
  };
}

function crossOriginIsolation() {
  const headers = (request, response, next) => {
    const path = request.url?.split('?')[0];
    if (
      path === '/' ||
      path === '/index.html' ||
      path?.includes('prepared-compiler')
    ) {
      response.setHeader('Cross-Origin-Opener-Policy', 'same-origin');
      response.setHeader('Cross-Origin-Embedder-Policy', 'require-corp');
    }
    next();
  };
  return {
    name: 'cross-origin-isolation',
    configureServer(server) { server.middlewares.use(headers); },
    configurePreviewServer(server) { server.middlewares.use(headers); },
  };
}

const allowedHosts = process.env.MANIFOLD_ALLOWED_HOSTS
  ? process.env.MANIFOLD_ALLOWED_HOSTS.split(',').map((h) => h.trim()).filter(Boolean)
  : undefined;

export default defineConfig({
  plugins: [manifoldRuntimeAssets(), crossOriginIsolation(), pluginExportBridge(), liveProjectBridge()],
  server: {
    ...(allowedHosts ? { allowedHosts } : {}),
    fs: {
      allow: [
        resolve(import.meta.dirname),
        resolve(import.meta.dirname, '../skills'),
        resolve(import.meta.dirname, '../packages/manifold'),
        resolve(import.meta.dirname, '../packages/manifold-ui-web'),
      ].filter(existsSync),
    },
  },
  preview: { ...(allowedHosts ? { allowedHosts } : {}) },
  build: {
    target: 'es2022',
    rollupOptions: {
      input: Object.fromEntries(
        Object.entries({
          index: resolve(import.meta.dirname, "index.html"),
        }).filter(([, path]) => existsSync(path)),
      ),
    },
  },
});
