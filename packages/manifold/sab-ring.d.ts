/** Constant `SAB_CMD` defining sab cmd for Manifold. */
export declare const SAB_CMD: Readonly<{
  readonly SET_PARAM: 1;
  readonly NOTE_ON: 2;
  readonly NOTE_OFF: 3;
  readonly CONTROL_CHANGE: 4;
  readonly PITCH_BEND: 5;
  readonly ALL_NOTES_OFF: 6;
}>;

/** Type definition for Manifold shared control meters. */
export interface SharedControlMeters {
  readonly rms: number;
  readonly peak: number;
  readonly latencySamples: number;
  readonly processedCount: number;
  readonly droppedCount: number;
}

/** Type definition for Manifold shared control ring writer. */
export interface SharedControlRingWriter {
  readonly buffer: SharedArrayBuffer;
  readonly capacity: number;
  freeSlots(): number;
  setParameter(nodeId: number, paramId: number, value: number): boolean;
  setParameters(
    updates: readonly { readonly nodeId: number; readonly id: number; readonly value: number }[],
  ): boolean;
  noteOn(nodeId: number, channel: number, note: number, velocity: number): boolean;
  noteOff(nodeId: number, channel: number, note: number): boolean;
  controlChange(nodeId: number, channel: number, controller: number, value: number): boolean;
  pitchBend(nodeId: number, channel: number, value14: number): boolean;
  allNotesOff(nodeId: number): boolean;
  readMeters(): SharedControlMeters;
}

/** Type definition for Manifold shared control ring reader. */
export interface SharedControlRingReader {
  drain(onCommand: (cmd: number, nodeId: number, arg1: number, arg2: number) => void): number;
  writeMeters(rms: number, peak: number, latencySamples: number): void;
}

/** Create a new Shared Control Ring instance. */
export declare function createSharedControlRing(capacity?: number): SharedControlRingWriter | null;
/** Manifold helper function `attachSharedControlRing` (attach shared control ring). */
export declare function attachSharedControlRing(buffer: SharedArrayBuffer): SharedControlRingReader;
