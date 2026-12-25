/**
 * Zero-browser deterministic UI layout solver, semantic SVG wireframe generator, and accessibility/faceplate auditor.
 * @module
 */

/** Type definition for Manifold ui hint. */
export interface UiHint {
  code: string;
  severity: 'info' | 'warn';
  nodeId: string;
  message: string;
  suggestion: string;
}

/** Structured output returned by Device Ui. */
export interface DeviceUiReport {
  source: 'device-present';
  hasPresentFace: boolean;
  score: number;
  metrics: {
    viewport: { width: number; height: number };
    contentHeight: number;
    fitsViewport: boolean;
    areaPct: {
      header: number;
      visualizers: number;
      controls: number;
      deck: number;
      text: number;
      deadVoid: number;
    };
    columnImbalanceRatio: number;
    controlCount: number;
    groupCount: number;
    visualizerCount: number;
    textNodeCount: number;
    proseWordCount: number;
    controlsStartY: number | null;
  };
  hints: UiHint[];
  svg: string;
}

/** Structured output returned by Html Ui. */
export interface HtmlUiReport {
  source: 'html-static';
  score: number;
  metrics: {
    viewport: { width: number; height: number };
    proseBlockCount: number;
    proseWordCount: number;
    bulletListCount: number;
    hasFooter: boolean;
    rawHtmlControlCount: number;
    a11yIssueCount: number;
    mountedWidgets: Record<string, number>;
  };
  hints: UiHint[];
  svg: string;
}

/** Configuration options for Ui Inspect. */
export interface UiInspectOptions {
  width?: number;
  height?: number;
}

/** Inspect and validate Device Ui. */
export function inspectDeviceUi(lowered: unknown, options?: UiInspectOptions): DeviceUiReport;
/** Inspect and validate Html Ui. */
export function inspectHtmlUi(htmlSource: string, options?: UiInspectOptions): HtmlUiReport;
export { inspectDeviceSource } from './source-lint.js';
export type {
  DeviceSourceInspectOptions,
  DeviceSourceReport,
  SourceLintIssue,
} from './source-lint.js';
