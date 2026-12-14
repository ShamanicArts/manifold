export declare function imagePixelPoint(
  x: number,
  y: number,
  imageWidth: number,
  imageHeight: number,
  worldWidth: number,
  worldHeight: number,
): { x: number; y: number };
export declare function imagePixelRect(
  x: number,
  y: number,
  width: number,
  height: number,
  imageWidth: number,
  imageHeight: number,
  worldWidth: number,
  worldHeight: number,
): { x: number; y: number; width: number; height: number };
export declare function followTelemetry(
  current: number,
  target: number,
  elapsedSeconds: number,
  responsePerSecond: number,
): number;
