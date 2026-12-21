/**
 * Programmatic CSS stylesheet loader (`injectManifoldStyles`) for JSR/bundler-free browser setups.
 * @module
 */

/** Constant `MANIFOLD_UI_CSS_URL` defining manifold ui css url for Manifold. */
export declare const MANIFOLD_UI_CSS_URL: URL | null;
/** Constant `PROJECT_VIEW_CSS_URL` defining project view css url for Manifold. */
export declare const PROJECT_VIEW_CSS_URL: URL | null;

/** Configuration options for Inject Manifold Styles. */
export interface InjectManifoldStylesOptions {
  /** Target Document (defaults to globalThis.document). */
  document?: Document | null;
  /** Also attach `project-view.css` for `mountDeviceView` / `mountProjectView` (default: true). */
  projectView?: boolean;
}

/** Inject Manifold Styles into the active document. */
export function injectManifoldStyles(options?: InjectManifoldStylesOptions): HTMLLinkElement[];
