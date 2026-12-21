export declare const MANIFOLD_UI_CSS_URL: URL | null;
export declare const PROJECT_VIEW_CSS_URL: URL | null;

export interface InjectManifoldStylesOptions {
  /** Target Document (defaults to globalThis.document). */
  document?: Document | null;
  /** Also attach `project-view.css` for `mountDeviceView` / `mountProjectView` (default: true). */
  projectView?: boolean;
}

export function injectManifoldStyles(options?: InjectManifoldStylesOptions): HTMLLinkElement[];
