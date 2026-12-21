// @ts-self-types="./styles.d.ts"
// Portable stylesheet loader for @shamanicarts/manifold-ui-web.
// Works across JSR, Deno, Bun, Vite, and plain browser ESM without CSS import syntax.

export const MANIFOLD_UI_CSS_URL = new URL('./manifold-ui.css', import.meta.url);
export const PROJECT_VIEW_CSS_URL = new URL('./project-view.css', import.meta.url);

function ensureLink(doc, id, href) {
  const existing = doc.getElementById(id);
  if (existing) return existing;
  const link = doc.createElement('link');
  link.id = id;
  link.rel = 'stylesheet';
  link.href = href;
  (doc.head ?? doc.documentElement).appendChild(link);
  return link;
}

/**
 * Idempotently attach Manifold House CSS (`manifold-ui.css` and optionally `project-view.css`)
 * to `document.head` via `<link rel="stylesheet">`.
 */
export function injectManifoldStyles(options = {}) {
  const { document: doc = globalThis.document, projectView = true } = options;
  if (!doc) return [];
  const links = [ensureLink(doc, 'manifold-ui-css', MANIFOLD_UI_CSS_URL.href)];
  if (projectView) {
    links.push(ensureLink(doc, 'manifold-project-view-css', PROJECT_VIEW_CSS_URL.href));
  }
  return links;
}
