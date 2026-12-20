export interface UiHint {
  code: string;
  severity: 'info' | 'warn';
  nodeId: string;
  message: string;
  suggestion: string;
}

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

export interface UiInspectOptions {
  width?: number;
  height?: number;
}

export function inspectDeviceUi(lowered: unknown, options?: UiInspectOptions): DeviceUiReport;
export function inspectHtmlUi(htmlSource: string, options?: UiInspectOptions): HtmlUiReport;
