export type AuditionSourceKind =
  | 'break'
  | 'chords'
  | 'vocal'
  | 'acid'
  | 'tone'
  | 'noise'
  | 'file'
  | 'mic';

export interface AuditionMidiEvent {
  type: 'noteOn' | 'noteOff';
  note: number;
  velocity: number;
  channel: number;
}

export interface AuditionBarOptions {
  label?: string;
  sources?: AuditionSourceKind[];
  defaultSource?: AuditionSourceKind;
  bpm?: number;
  level?: number;
  showMidiChords?: boolean;
  onBypassChange?: (bypassed: boolean) => void;
  onMidi?: (event: AuditionMidiEvent) => void;
  onSourceChange?: (source: AuditionSourceKind) => void;
  /** Runs inside the trusted Play button `click` gesture before starting audio (never touch pointerdown).
   *  May boot an AudioContext / BrowserDeviceHost; returning an AudioContext auto-attaches if not yet attached. */
  onBeforePlay?: () => void | AudioContext | Promise<void | AudioContext>;
}

export interface AuditionBarHandle {
  readonly element: HTMLElement;
  attach(audioContext: AudioContext, targetNode?: AudioNode | null): GainNode;
  start(): void;
  stop(): void;
  setSource(source: AuditionSourceKind): void;
  setBpm(bpm: number): void;
  getState(): {
    source: AuditionSourceKind;
    bpm: number;
    level: number;
    playing: boolean;
    bypassed: boolean;
  };
  dispose(): void;
}

export function buildAuditionBuffer(
  ctx: BaseAudioContext,
  kind: Exclude<AuditionSourceKind, 'file' | 'mic'>,
  bpm?: number,
): AudioBuffer;

export function mountAuditionBar(
  container: HTMLElement,
  options?: AuditionBarOptions,
): AuditionBarHandle;
