export type WheelMode = 'always' | 'focus' | 'off';

export interface WheelControllerOptions {
  mode?: WheelMode;
  discrete?: boolean;
  idleMs?: number;
  detentPx?: number;
  isDisabled?: () => boolean;
  onStep?: (steps: number, precisionScale: number, event: WheelEvent) => void;
  onGestureStart?: () => void;
  onGestureEnd?: () => void;
}

export interface SmartUnitParseOptions {
  unit?: string;
  min?: number;
  max?: number;
}

export declare const WHEEL_GESTURE_IDLE_MS: number;
export declare const WHEEL_NOTCH_PX: number;
export declare const WHEEL_DISCRETE_DETENT_PX: number;

export declare function wheelPrecisionScale(event?: {
  ctrlKey?: boolean;
  metaKey?: boolean;
  shiftKey?: boolean;
  altKey?: boolean;
}): number;

export declare function normalizeWheelPixels(event?: {
  deltaY?: number;
  deltaMode?: number;
}): number;

export declare function createWheelController(
  element: EventTarget | null | undefined,
  options?: WheelControllerOptions,
): () => void;

export declare function parseSmartUnitValue(
  raw: string | number | null | undefined,
  options?: SmartUnitParseOptions,
): number | null;
