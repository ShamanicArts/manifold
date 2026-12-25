/** A cell owns its locks until their exclusive expiry. Higher priority, then latest start wins. */
export interface TrackerLock {
  readonly target: string;
  readonly value: number;
  readonly duration: number;
  readonly priority?: number;
}
export interface TrackerCell {
  readonly id: string;
  readonly kind: 'attack' | 'tie' | 'control' | 'release' | 'rest';
  readonly enabled?: boolean;
  /** Signed displacement in ticks relative to the logical row. */
  readonly offset?: number;
  readonly instrument?: string;
  readonly note?: number;
  readonly velocity?: number;
  /** End this note after the given number of ticks. */
  readonly cut?: number;
  /** 1–16 attacks. Explicit zero reuses the last nonzero value. */
  readonly retrigger?: number;
  readonly locks?: readonly TrackerLock[];
}
export interface TrackerSpec {
  readonly instruments: readonly string[];
  readonly rows: readonly (readonly (TrackerCell | null)[])[];
  readonly rowsPerBeat?: number;
  readonly ticksPerRow?: number;
  readonly automation?: Readonly<
    Record<string, readonly { readonly tick: number; readonly value: number }[]>
  >;
}
export interface TrackerNote {
  readonly id: string;
  readonly column: number;
  readonly row: number;
  readonly repeat: number;
  readonly instrument: string;
  readonly note: number;
  readonly velocity: number;
  readonly tick: number;
  readonly endTick: number;
}
export interface TrackerMemory {
  readonly instrument?: string;
  readonly note?: number;
  readonly velocity: number;
  readonly retrigger: number;
}
export interface TrackerControl {
  readonly type: 'control';
  readonly tick: number;
  readonly target: string;
  readonly value: number;
  readonly owner: string | null;
}
export type TrackerEvent =
  | TrackerControl
  | {
      readonly type: 'memory';
      readonly id: string;
      readonly tick: number;
      readonly column: number;
      readonly memory: TrackerMemory;
    }
  | { readonly type: 'attack' | 'release'; readonly tick: number; readonly note: TrackerNote };
export interface TrackerPattern {
  readonly ticksPerBeat: number;
  readonly endTick: number;
  readonly lengthBeats: number;
  readonly notes: readonly TrackerNote[];
  readonly events: readonly TrackerEvent[];
  readonly locks: readonly {
    readonly id: string;
    readonly column: number;
    readonly tick: number;
    readonly endTick: number;
    readonly target: string;
    readonly value: number;
    readonly priority: number;
  }[];
  /** Restore the state after operations at tick. */
  stateAt(tick: number): {
    memory: Partial<Record<number, TrackerMemory>>;
    active: TrackerNote[];
    controls: Partial<Record<string, TrackerControl>>;
  };
  /** Half-open tick window. Include endTick+1 to collect terminal releases. */
  eventsBetween(start: number, stop: number): TrackerEvent[];
  /** Five-word note tuples compatible with MIDI Clip command 1. */
  midiNotes(instrument: string): number[];
}
export function compileTracker(spec: TrackerSpec): TrackerPattern;

export interface TrackerResource {
  readonly slot: 0 | 1 | 2;
  readonly kind: number;
  readonly meta: number[];
  readonly data: number[];
}

/** Both slots are validated together before playback. The launch grid is in quarter-note beats. */
export function trackerBank(
  a: TrackerPattern,
  b: TrackerPattern,
  options: { readonly instrument: string; readonly quantum?: number },
): TrackerResource;
/** Upload to a running MIDI Clip to update only the inactive slot. */
export function trackerSlot(
  pattern: TrackerPattern,
  options: { readonly instrument: string; readonly slot: 'A' | 'B' },
): TrackerResource;
