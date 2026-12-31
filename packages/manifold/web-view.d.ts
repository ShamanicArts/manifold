/** Type definition for Manifold presentation control. */
export interface PresentationControl {
  path: string;
  x: number;
  y: number;
  width: number;
  id?: string;
  label?: string;
  accent?: string;
  compact?: { x: number; y: number; width: number };
}
/** Type definition for Manifold web view. */
export interface WebView {
  version: 1;
  source: string;
  dependencies: Record<string, string>;
  width?: number;
  height?: number;
  resizable?: boolean;
  preserveAspectRatio?: boolean;
  minWidth?: number;
  minHeight?: number;
  maxWidth?: number;
  maxHeight?: number;
  role?: 'visual' | 'instrument';
  layout?: PresentationControl[];
}
/** Validate Web View. */
export function validateWebView(value: WebView | null | undefined): WebView | null;
/** Manifold helper function `replaceWebViewSource` (replace web view source). */
export function replaceWebViewSource(projectSource: string, viewSource: string): string;
/** Manifold helper function `replacePresentationLayout` (replace presentation layout). */
export function replacePresentationLayout(
  projectSource: string,
  layout: PresentationControl[],
): string;
