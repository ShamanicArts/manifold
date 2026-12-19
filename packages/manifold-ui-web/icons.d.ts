export type IconName =
  | 'play'
  | 'pause'
  | 'stop'
  | 'record'
  | 'loop'
  | 'metronome'
  | 'dice'
  | 'lock'
  | 'unlock'
  | 'snowflake'
  | 'sun'
  | 'moon'
  | 'sliders'
  | 'scissors'
  | 'headphones'
  | 'undo'
  | 'redo'
  | 'chevron-down'
  | 'chevron-up'
  | 'chevron-left'
  | 'chevron-right'
  | 'close'
  | 'settings'
  | 'power'
  | 'eye'
  | 'eye-off'
  | 'layers'
  | 'volume'
  | 'mute'
  | 'midi'
  | 'folder'
  | 'download'
  | 'upload'
  | 'plus'
  | 'minus'
  | 'grip'
  | 'maximize'
  | 'minimize'
  | 'collapse'
  | 'expand'
  | 'search'
  | 'waveform'
  | 'keyboard'
  | 'speaker'
  | 'check'
  | 'warning'
  | 'spark'
  | 'shuffle'
  | 'trash'
  | 'copy'
  | 'pin'
  | 'external';

export interface IconOptions {
  size?: number;
  strokeWidth?: number;
  className?: string;
  title?: string;
  ariaHidden?: boolean;
}

export declare const ICON_PATHS: Readonly<Record<IconName, readonly string[]>>;
export declare function listIcons(): IconName[];
export declare function iconSvg(name: IconName | string, options?: IconOptions): string;
export declare function createIcon(name: IconName | string, options?: IconOptions): SVGSVGElement;
export declare function drawIcon(
  ctx: CanvasRenderingContext2D,
  name: IconName | string,
  x: number,
  y: number,
  size: number,
  color: string,
  strokeWidth?: number,
): boolean;
