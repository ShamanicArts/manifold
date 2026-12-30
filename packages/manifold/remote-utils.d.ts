/**
 * Headless Remote viewport fitting and dependency-free QR code matrix encoding.
 * @module
 */

/** Metrics reported by `createRemoteViewportFit`. */
export interface RemoteViewportMetrics {
  readonly scale: number;
  readonly rotated: boolean;
  readonly offsetX: number;
  readonly offsetY: number;
  readonly viewportWidth: number;
  readonly viewportHeight: number;
  readonly dpr: number;
}

/** Options for `createRemoteViewportFit`. */
export interface RemoteViewportFitOptions {
  readonly width: number;
  readonly height: number;
  readonly orientation?: 'landscape' | 'portrait' | 'auto';
  readonly touchAction?: string | null;
  readonly padding?: number;
  readonly dprAware?: boolean;
  readonly maxScale?: number;
  readonly minScale?: number;
  readonly viewport?: (() => { width: number; height: number; dpr?: number }) | null;
  readonly onResize?: ((metrics: RemoteViewportMetrics) => void) | null;
}

/** Controller handle returned by `createRemoteViewportFit`. */
export interface RemoteViewportFitHandle {
  update(): RemoteViewportMetrics;
  getScale(): number;
  isRotated(): boolean;
  dispose(): void;
}

/** Fit a fixed-dimension plugin face inside a mobile/tablet viewport without transform double-shrink. */
export function createRemoteViewportFit(
  element: HTMLElement,
  options: RemoteViewportFitOptions,
): RemoteViewportFitHandle;

export type QrErrorCorrectionLevel = 'L' | 'M' | 'Q' | 'H';

/** Raw QR code matrix returned by `encodeQrMatrix`. */
export interface QrMatrix {
  readonly size: number;
  readonly version: number;
  readonly ecc: QrErrorCorrectionLevel;
  /** Row-major `size * size` module array (`1` = dark, `0` = light). */
  readonly modules: Uint8Array;
  isDark(x: number, y: number): boolean;
}

/** Encode a UTF-8 string or byte array into an ISO/IEC 18004 QR code module matrix (Versions 1..10). */
export function encodeQrMatrix(
  text: string | Uint8Array,
  options?: { readonly ecc?: QrErrorCorrectionLevel },
): QrMatrix;
