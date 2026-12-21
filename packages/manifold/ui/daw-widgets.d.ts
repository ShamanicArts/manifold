/**
 * DAW UI widgets: transport bar, timeline, automation curves, clip launcher, channel strips, and media browser.
 * @module
 */

/** Contract specification for Transport Bar. */
export interface TransportBarSpec {
  playing?: boolean;
  recording?: boolean;
  loop?: boolean;
  metronome?: boolean;
  bpm?: number;
  timeSig?: string;
  beat?: number;
  lufs?: number | null;
  peakDb?: number | null;
  status?: string;
  onPlayToggle?: (playing: boolean) => void;
  onStop?: () => void;
  onRecordToggle?: (recording: boolean) => void;
  onLoopToggle?: (loop: boolean) => void;
  onMetronomeToggle?: (enabled: boolean) => void;
  onBpmChange?: (bpm: number) => void;
  onTimeSigChange?: (timeSig: string) => void;
}

/** Live control handle for Transport Bar. */
export interface TransportBarHandle {
  setPlaying(playing: boolean): void;
  setBeat(beat: number): void;
  setBpm(bpm: number): void;
  setTimeSig(timeSig: string): void;
  setTelemetry(t?: { lufs?: number | null; peakDb?: number | null; status?: string }): void;
  getState(): Record<string, unknown>;
  destroy(): void;
}

/** Type definition for Manifold UI timeline marker. */
export interface TimelineMarker {
  beat: number;
  name: string;
  palette?: string;
}

/** Type definition for Manifold UI timeline clip. */
export interface TimelineClip {
  id: string;
  name: string;
  startBeat: number;
  lengthBeats: number;
  palette?: string;
  notes?: ReadonlyArray<{ beat: number; duration?: number; note: number; velocity?: number }>;
  peaks?: readonly number[];
}

/** Type definition for Manifold UI timeline track. */
export interface TimelineTrack {
  id: string;
  name: string;
  subtitle?: string;
  kind?: 'midi' | 'audio';
  palette?: string;
  muted?: boolean;
  solo?: boolean;
  armed?: boolean;
  clips?: readonly TimelineClip[];
}

/** Contract specification for Timeline. */
export interface TimelineSpec {
  height?: number;
  totalBeats?: number;
  beatsPerBar?: number;
  loopStart?: number;
  loopEnd?: number;
  loopEnabled?: boolean;
  playhead?: number;
  selectedTrackId?: string;
  selectedClipId?: string;
  tracks: readonly TimelineTrack[];
  markers?: readonly TimelineMarker[];
  onSeek?: (beat: number) => void;
  onLoopChange?: (startBeat: number, endBeat: number) => void;
  onMarkerClick?: (marker: TimelineMarker, shiftKey: boolean) => void;
  onSelectTrack?: (trackId: string) => void;
  onSelectClip?: (trackId: string, clip: TimelineClip) => void;
  onOpenClip?: (trackId: string, clip: TimelineClip) => void;
  onClipMove?: (trackId: string, clipId: string, startBeat: number) => void;
  onClipResize?: (trackId: string, clipId: string, lengthBeats: number) => void;
  onTrackToggle?: (trackId: string, kind: 'mute' | 'solo' | 'arm', value: boolean) => void;
}

/** Live control handle for Timeline. */
export interface TimelineHandle {
  setPlayhead(beat: number): void;
  setTracks(tracks: readonly TimelineTrack[]): void;
  updateClipNotes(
    trackId: string,
    clipId: string,
    notes: ReadonlyArray<{ beat: number; duration?: number; note: number; velocity?: number }>,
  ): void;
  setTrackState(
    trackId: string,
    patch: Partial<Pick<TimelineTrack, 'muted' | 'solo' | 'armed'>>,
  ): void;
  setLoop(start: number, end: number, enabled?: boolean): void;
  paint(): void;
  destroy(): void;
}

/** Type definition for Manifold UI automation point. */
export interface AutomationPoint {
  beat: number;
  value: number;
  curve?: number;
}

/** Contract specification for Automation Curve. */
export interface AutomationCurveSpec {
  title?: string;
  height?: number;
  lengthBeats?: number;
  minOut?: number;
  maxOut?: number;
  unit?: string;
  palette?: string;
  points?: readonly AutomationPoint[];
  onChange?: (points: AutomationPoint[], commandArgs: number[]) => void;
}

/** Live control handle for Automation Curve. */
export interface AutomationCurveHandle {
  setPlayhead(beat: number): void;
  setPoints(points: readonly AutomationPoint[]): void;
  getPoints(): AutomationPoint[];
  toCommandArgs(): number[];
  paint(): void;
  destroy(): void;
}

/** Type definition for Manifold UI launcher clip. */
export interface LauncherClip {
  id: string;
  name: string;
  palette?: string;
  preset?: number;
  notes?: ReadonlyArray<{ beat: number; duration?: number; note: number; velocity?: number }>;
}

/** Type definition for Manifold UI launcher scene. */
export interface LauncherScene {
  id?: string;
  name: string;
  clips: readonly (LauncherClip | null)[];
}

/** Contract specification for Clip Launcher. */
export interface ClipLauncherSpec {
  tracks: readonly { id: string; name: string; subtitle?: string; palette?: string }[];
  scenes: readonly LauncherScene[];
  playingSlots?: Record<number, number>;
  onSelectTrack?: (trackId: string, trackIndex: number) => void;
  onLaunchClip?: (trackIndex: number, sceneIndex: number, clip: LauncherClip) => void;
  onStopTrack?: (trackIndex: number) => void;
  onLaunchScene?: (sceneIndex: number, scene: LauncherScene) => void;
}

/** Live control handle for Clip Launcher. */
export interface ClipLauncherHandle {
  setPhase(phase01: number): void;
  setPlayingSlot(trackIndex: number, sceneIndex: number | null): void;
  paint(): void;
  destroy(): void;
}

/** Contract specification for Channel Strip. */
export interface ChannelStripSpec {
  kind?: 'track' | 'return' | 'group' | 'master';
  name?: string;
  subtitle?: string;
  ioLabel?: string;
  palette?: string;
  faderDb?: number;
  faderHeight?: number;
  pan?: number;
  hpfHz?: number;
  auxASend?: number;
  auxBSend?: number | null;
  auxPreFader?: boolean;
  mute?: boolean;
  solo?: boolean;
  armed?: boolean;
  phaseInvert?: boolean;
  inserts?: readonly { name: string; active?: boolean }[];
  onSelect?: () => void;
  onFaderChange?: (db: number) => void;
  onPanChange?: (pan: number) => void;
  onHpfChange?: (hz: number) => void;
  onAuxAChange?: (send: number) => void;
  onAuxBChange?: (send: number) => void;
  onAuxPreChange?: (preFader: boolean) => void;
  onMuteChange?: (muted: boolean) => void;
  onSoloChange?: (solo: boolean) => void;
  onArmChange?: (armed: boolean) => void;
  onPhaseChange?: (inverted: boolean) => void;
  onInsertToggle?: (index: number, active: boolean, name: string) => void;
}

/** Live control handle for Channel Strip. */
export interface ChannelStripHandle {
  setLevel(left: number, right?: number): void;
  setMute(muted: boolean): void;
  setSolo(solo: boolean): void;
  setFaderDb(db: number): void;
  paint(): void;
  destroy(): void;
}

/** Type definition for Manifold UI browser item. */
export interface BrowserItem {
  id: string;
  name: string;
  category?: string;
  badge?: string;
  subtitle?: string;
}

/** Contract specification for Browser. */
export interface BrowserSpec {
  title?: string;
  placeholder?: string;
  height?: number;
  categories?: readonly string[];
  selectedId?: string | null;
  items: readonly BrowserItem[];
  onSelect?: (item: BrowserItem) => void;
  onInsert?: (item: BrowserItem) => void;
}

/** Live control handle for Browser. */
export interface BrowserHandle {
  setItems(items: readonly BrowserItem[]): void;
  setQuery(query: string): void;
  setCategory(category: string): void;
  destroy(): void;
}

/** Mount a Manifold Transport Bar widget into a DOM container. */
export function mountTransportBar(
  element: HTMLElement,
  spec?: TransportBarSpec,
): TransportBarHandle;
/** Mount a Manifold Timeline widget into a DOM container. */
export function mountTimeline(element: HTMLElement, spec: TimelineSpec): TimelineHandle;
/** Mount a Manifold Automation Curve widget into a DOM container. */
export function mountAutomationCurve(
  element: HTMLElement,
  spec?: AutomationCurveSpec,
): AutomationCurveHandle;
/** Mount a Manifold Clip Launcher widget into a DOM container. */
export function mountClipLauncher(element: HTMLElement, spec: ClipLauncherSpec): ClipLauncherHandle;
/** Mount a Manifold Channel Strip widget into a DOM container. */
export function mountChannelStrip(
  element: HTMLElement,
  spec?: ChannelStripSpec,
): ChannelStripHandle;
/** Mount a Manifold Browser widget into a DOM container. */
export function mountBrowser(element: HTMLElement, spec: BrowserSpec): BrowserHandle;
