export interface QrMatrix {
  readonly version: number;
  readonly size: number;
  readonly mask: number;
  readonly modules: readonly Uint8Array[];
}

export interface QrSvgOptions {
  readonly size?: number;
  readonly fg?: string;
  readonly bg?: string;
  readonly quietZone?: number;
}

export function encodeQrMatrix(text: string): QrMatrix;
export function renderQrSvg(text: string, options?: QrSvgOptions): string;

export type PluginSettingsTabId = 'audio' | 'midi' | 'network' | 'ui';

export interface PluginSettingsOptions {
  readonly title?: string;
  readonly initialTab?: PluginSettingsTabId;
  readonly qualityMode?: string;
  readonly midiStatus?: string;
  readonly currentTheme?: string;
  readonly networkStatus?: Record<string, unknown>;
  readonly onClose?: () => void;
  readonly onQualityModeChange?: (mode: string) => void;
  readonly onConnectMidi?: () => Promise<string | void> | string | void;
  readonly onMidiPanic?: () => void;
  readonly onConfigureNetwork?: (
    config: Record<string, unknown>,
  ) => Promise<Record<string, unknown> | void> | Record<string, unknown> | void;
  readonly onThemeChange?: (themeId: string) => void;
  readonly renderAudioExtras?: (container: HTMLElement) => void;
}

export interface PluginSettingsHandle {
  readonly element: HTMLElement;
  setTab(id: PluginSettingsTabId): void;
  update(patch?: {
    readonly networkStatus?: Record<string, unknown>;
    readonly qualityMode?: string;
    readonly midiStatus?: string;
  }): void;
  destroy(): void;
}

export function mountPluginSettings(
  container: HTMLElement,
  options?: PluginSettingsOptions,
): PluginSettingsHandle;
