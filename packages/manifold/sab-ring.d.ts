export declare const SAB_CMD: Readonly<{
  readonly SET_PARAM: 1;
  readonly NOTE_ON: 2;
  readonly NOTE_OFF: 3;
  readonly CONTROL_CHANGE: 4;
  readonly PITCH_BEND: 5;
  readonly ALL_NOTES_OFF: 6;
}>;

export interface SharedControlMeters {
  readonly rms: number;
  readonly peak: number;
  readonly latencySamples: number;
  readonly processedCount: number;
  readonly droppedCount: number;
}

export interface SharedControlRingWriter {
  readonly buffer: SharedArrayBuffer;
  readonly capacity: number;
  setParameter(nodeId: number, paramId: number, value: number): boolean;
  noteOn(nodeId: number, channel: number, note: number, velocity: number): boolean;
  noteOff(nodeId: number, channel: number, note: number): boolean;
  controlChange(nodeId: number, channel: number, controller: number, value: number): boolean;
  pitchBend(nodeId: number, channel: number, value14: number): boolean;
  allNotesOff(nodeId: number): boolean;
  readMeters(): SharedControlMeters;
}

export interface SharedControlRingReader {
  drain(onCommand: (cmd: number, nodeId: number, arg1: number, arg2: number) => void): number;
  writeMeters(rms: number, peak: number, latencySamples: number): void;
}

export declare function createSharedControlRing(capacity?: number): SharedControlRingWriter | null;
export declare function attachSharedControlRing(buffer: SharedArrayBuffer): SharedControlRingReader;
