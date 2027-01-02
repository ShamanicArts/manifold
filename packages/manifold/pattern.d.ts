/**
 * Compositional Pattern & Structural Drop DSL (`@shamanicarts/manifold/pattern`).
 * @module
 */

export const SAMPLE_NOTE_MAP: Readonly<Record<string, number>>;

export interface SourceSpan {
  readonly start: number;
  readonly end: number;
}

export interface ParsedMini {
  readonly source: string;
  readonly ast: Readonly<Record<string, unknown>>;
}

export interface MiniEvent {
  readonly raw: string;
  readonly startCycle: number;
  readonly durationCycle: number;
  readonly prob: number;
  readonly velScale: number;
  readonly accent: boolean;
  readonly cycle: number;
  readonly sourceSpan: SourceSpan;
}

export interface TimedPatternEvent {
  readonly type: 'note' | 'sample';
  readonly beat: number;
  readonly timeSeconds: number;
  readonly durationBeats: number;
  readonly durationSeconds: number;
  readonly note: number | null;
  readonly sample: string | null;
  readonly velocity: number;
  readonly prob: number;
  readonly accent: boolean;
  readonly cycle: number;
  readonly sourceSpan: SourceSpan;
}

export interface MidiClipResourceOverlay {
  readonly slot: 1 | 2;
  readonly kind: 10;
  readonly meta: Float32Array;
  readonly data: Float32Array;
}

export interface CompiledMidiClipBank {
  readonly lengthBeats: number;
  readonly quantum: number;
  readonly notes: TimedPatternEvent[];
  readonly words: Float32Array;
  readonly commandOpcode: 1;
  readonly commandArgs: Float32Array;
  resourceOverlay(slot: 0 | 1): MidiClipResourceOverlay;
}

export interface CompiledMidiClipAB {
  readonly slot: 0;
  readonly kind: 10;
  readonly meta: Float32Array;
  readonly data: Float32Array;
  readonly bankA: CompiledMidiClipBank;
  readonly bankB: CompiledMidiClipBank;
}

export interface AutomationLanePoint {
  readonly beat: number;
  readonly value: number;
  readonly curve: number;
  readonly sourceSpan?: SourceSpan;
}

export interface CompiledAutomationLane {
  readonly paramPath: string;
  readonly lengthBeats: number;
  readonly points: AutomationLanePoint[];
  readonly words: Float32Array;
  readonly commandOpcode: 1;
  readonly commandArgs: Float32Array;
}

export interface CompiledAutomationLaneAB {
  readonly slot: 0;
  readonly kind: 10;
  readonly meta: Float32Array;
  readonly data: Float32Array;
}

export interface PatternLockOptions {
  curve?: 'linear' | 'glide' | 'exp' | 'scurve' | 'step' | number;
  min?: number;
  max?: number;
  cycles?: number;
}

export interface PatternCompileOptions {
  bpm?: number;
  beatsPerBar?: number;
  cycles?: number;
  quantum?: number;
}

export interface Pattern {
  readonly kind: 'pattern';
  readonly lengthBars: number;
  readonly beatsPerBar: number;
  bars(n: number): Pattern;
  fast(factor: number): Pattern;
  slow(factor: number): Pattern;
  rev(): Pattern;
  transpose(semitones: number): Pattern;
  scale(scaleSpec: string | readonly number[], mode?: string): Pattern;
  swing(amount?: number, gridBeats?: number): Pattern;
  vel(valueOrMini: number | string): Pattern;
  gate(ratioOrMini: number | string): Pattern;
  prob(p: number): Pattern;
  every(n: number, transformFn: (pattern: Pattern) => Pattern): Pattern;
  lock(paramPath: string, miniStr: string, opts?: PatternLockOptions): Pattern;
  toTimedEvents(opts?: PatternCompileOptions): TimedPatternEvent[];
  toMidiClipBank(opts?: PatternCompileOptions): CompiledMidiClipBank;
  toAutomationLanes(opts?: PatternCompileOptions): CompiledAutomationLane[];
}

export interface NotePatternOptions {
  bars?: number;
  beatsPerBar?: number;
  velocity?: number;
}

export interface SamplePatternOptions extends NotePatternOptions {
  noteMap?: Record<string, number>;
}

export interface DropClipOptions {
  bars?: number;
  beatsPerBar?: number;
  mode?: 'oneshot' | 'loop';
}

export interface DropRampOptions {
  curve?: 'linear' | 'glide' | 'exp' | 'scurve' | number;
  startBeat?: number;
  endBeat?: number;
}

export interface DropClip {
  readonly kind: 'drop-clip';
  readonly name: string;
  readonly bars: number;
  readonly beatsPerBar: number;
  readonly mode: string;
  readonly actions: readonly Readonly<Record<string, unknown>>[];
  ramp(paramPath: string, from: number, to: number, opts?: DropRampOptions): DropClip;
  atStart(paramPath: string, value: number): DropClip;
  atEnd(paramPath: string, value: number): DropClip;
  pattern(pat: Pattern): DropClip;
  toAutomationLanes(): CompiledAutomationLane[];
  toMidiClipBank(opts?: PatternCompileOptions): CompiledMidiClipBank | null;
}

export type ArriveSpec =
  | 'nextBar'
  | `+${number}bar`
  | `+${number}bars`
  | { bars: number }
  | { bar: number }
  | { ppq: number }
  | { ms: number };

export type EdgeCurveKind = 'glide' | 'linear' | 'exp' | 'scurve' | 'atStart' | 'atEnd';

export interface TransitionSpec {
  arrive?: ArriveSpec;
  preset?: string | null;
  beatsPerBar?: number;
  edges?: Record<string, EdgeCurveKind>;
}

export interface CompiledDeadlineCommand {
  readonly paramPath: string;
  readonly edge: EdgeCurveKind;
  readonly targetNorm: number;
  readonly commandOpcode: 2;
  readonly commandArgs: Float32Array;
}

export interface BarDeadlineTransition {
  readonly kind: 'bar-deadline-transition';
  readonly name: string;
  readonly preset: string | null;
  readonly arrive: Readonly<{ mode: number; value: number; ms: number | null }>;
  readonly beatsPerBar: number;
  readonly edges: Readonly<Record<string, EdgeCurveKind>>;
  resolveEdgeFor(paramPath: string): EdgeCurveKind;
  compileDeadlineCommands(targets: Record<string, number>): CompiledDeadlineCommand[];
}

export function parseNoteToken(token: string | number): number | null;
export function bjorklund(pulses: number, steps: number, rotation?: number): boolean[];
export function parseMini(source: string): ParsedMini;
export function evaluateMiniAst(
  ast: Readonly<Record<string, unknown>>,
  cycles?: number,
): MiniEvent[];

export interface RawPatternNoteEvent {
  readonly beat: number;
  readonly duration?: number;
  readonly durationBeats?: number;
  readonly note: number | string;
  readonly velocity?: number;
  readonly prob?: number;
  readonly accent?: boolean;
}

export interface EventPatternOptions {
  readonly lengthBeats?: number;
  readonly bars?: number;
  readonly beatsPerBar?: number;
}

export interface CompiledMidiClipBankV3 {
  readonly slot: 0;
  readonly kind: 10;
  readonly version: 3;
  readonly quantum: number;
  readonly slotCount: number;
  readonly meta: Float32Array;
  readonly data: Float32Array;
  readonly banks: CompiledMidiClipBank[];
}

export function note(miniStr: string, opts?: NotePatternOptions): Pattern;
export function s(miniStr: string, opts?: SamplePatternOptions): Pattern;
export function events(
  noteList: readonly RawPatternNoteEvent[],
  opts?: EventPatternOptions,
): Pattern;
export function stack(...patterns: Array<Pattern | readonly Pattern[]>): Pattern;
export function cat(...patterns: Array<Pattern | readonly Pattern[]>): Pattern;
export function toMidiClipAB(
  patternA: Pattern,
  patternB: Pattern,
  opts?: PatternCompileOptions,
): CompiledMidiClipAB;
export function toMidiClipBankV3(
  patterns: readonly (Pattern | CompiledMidiClipBank)[],
  opts?: PatternCompileOptions,
): CompiledMidiClipBankV3;
export function toAutomationLaneAB(
  laneA: CompiledAutomationLane,
  laneB: CompiledAutomationLane,
  opts?: { quantum?: number },
): CompiledAutomationLaneAB;
export function clip(name: string, opts?: DropClipOptions): DropClip;
export function transition(name: string, spec?: TransitionSpec): BarDeadlineTransition;
