// Paths and MIME types shared by the manifold CLI commands.
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import pkgMeta from '../package.json' with { type: 'json' };

export const PKG_URL = new URL('..', import.meta.url);
export const PKG_IS_REMOTE = PKG_URL.protocol !== 'file:';
export const PKG_DIR = PKG_IS_REMOTE
  ? null
  : resolve(dirname(fileURLToPath(import.meta.url)), '..');
export const PKG_META = pkgMeta;
export const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.wasm': 'application/wasm',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.wav': 'audio/wav',
};
