/**
 * Static and graph-aware source validator for Manifold Device scripts.
 * @module
 */

/** Single source validation finding returned by `inspectDeviceSource`. */
export interface SourceLintIssue {
  code:
    | 'syntax-error'
    | 'magic-choice-number'
    | 'duplicate-group-title'
    | 'silent-control-slice'
    | 'loop-control-declaration'
    | 'orphaned-controls'
    | 'graph-node-budget'
    | 'narrow-control-range'
    | 'crowded-row'
    | 'region-selector-all-off'
    | 'donut-as-knob';
  severity: 'error' | 'warn';
  line: number;
  column: number;
  message: string;
  suggestion: string;
}

/** Options accepted by `inspectDeviceSource`. */
export interface DeviceSourceInspectOptions {
  project?: { signal?: { nodes?: readonly unknown[] } } | null;
  view?: readonly { type?: string; path?: string }[] | null;
  maxNodes?: number;
}

/** Structured report returned by `inspectDeviceSource`. */
export interface DeviceSourceReport {
  source: 'device-source';
  score: number;
  ok: boolean;
  errorCount: number;
  warningCount: number;
  issues: SourceLintIssue[];
}

/** Inspect a Manifold Device ES module source for common authoring smells. */
export function inspectDeviceSource(
  source: string,
  options?: DeviceSourceInspectOptions,
): DeviceSourceReport;
