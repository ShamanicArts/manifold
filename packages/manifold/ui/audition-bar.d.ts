/**
 * Interactive audition transport and note-trigger bar for testing Manifold instruments and effects.
 * @module
 */

/** Type definition for Manifold UI audition source kind. */
export type AuditionSourceKind =
  | 'break'
  | 'chords'
  | 'vocal'
  | 'acid'
  | 'tone'
  | 'noise'
  | 'file'
  | 'mic';

/** Typed protocol payload for audition midi event. */
export interface AuditionMidiEvent {
  type: 'noteOn' | 'noteOff';
  note: number;
  velocity: number;
  channel: number;
}

/** Configuration options for Audition Bar. */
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

/** Live control handle for Audition Bar. */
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

/** Manifold UI helper function `buildAuditionBuffer` (build audition buffer). */
export function buildAuditionBuffer(
  ctx: BaseAudioContext,
  kind: Exclude<AuditionSourceKind, 'file' | 'mic'>,
  bpm?: number,
): AudioBuffer;

/** Mount a Manifold Audition Bar widget into a DOM container. */
export function mountAuditionBar(
  container: HTMLElement,
  options?: AuditionBarOptions,
): AuditionBarHandle;
