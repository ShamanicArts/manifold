import { defineConfig } from "vite";
import { resolve } from "node:path";
import { existsSync } from "node:fs";
import { liveProjectBridge } from './live-project-bridge.js';
import { pluginExportBridge } from './plugin-export-bridge.js';

function crossOriginIsolation() {
  const headers = (request, response, next) => {
    const path = request.url?.split('?')[0];
    if (
      path === '/' ||
      path === '/index.html' ||
      path?.includes('graph-worker') ||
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
  plugins: [crossOriginIsolation(), pluginExportBridge(), liveProjectBridge()],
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
