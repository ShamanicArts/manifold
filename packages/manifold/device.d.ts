import type { CustomNodeConfig, CustomNodeDefinition, CustomNodeSpec } from './custom-nodes.js';
import type {
  AuthorPrimitive,
  ConstructorConfiguration,
  GraphWorkspace,
  GraphWorkspaceProject,
  ParameterDescription,
  ParameterInput,
} from './graph-workspace.js';
import type { PORT_CATALOG, PrimitiveType, SignalType } from './catalog.generated.js';
import type { NamedParameters } from './parameter-names.generated.js';
import type {
  PresetSwitchValue,
  PresetV2Input,
  ResourceEntryInput,
  ResourcePool,
  SerializedResourcePool,
} from './preset-v2.js';

/** Type definition for Manifold device identity. */
export interface DeviceIdentity {
  readonly id: string;
  readonly name: string;
  /** Opt-in universal zero-CPU idle sleep for bypassed/dry branches and silent finite-tail FX chains. */
  readonly idleSleep?: boolean;
}
/** Type definition for Manifold boundary. */
export interface Boundary<S extends SignalType> {
  readonly signal: S;
}
/** Type definition for Manifold audio bus. */
export interface AudioBus extends Boundary<'audio'> {
  readonly channels: number;
}
/** Exported Manifold binding `audio` (audio). */
export const audio: {
  readonly mono: AudioBus & { readonly channels: 1 };
  readonly stereo: AudioBus & { readonly channels: 2 };
  /** A bus of any width; one and two channels are mono and stereo. */
  channels(count: number): AudioBus;
  /** Channels of several sources as one source. */
  join(...sources: DevicePort<'audio', 'outputs'>[]): DevicePort<'audio', 'outputs'>;
};
/** Exported Manifold binding `midi` (midi). */
export const midi: { readonly events: Boundary<'midi'> };
/** Exported Manifold binding `sawOscillator` (saw oscillator). */
export const sawOscillator: AuthorPrimitive<'oscillator'>;
/** Exported Manifold binding `sineOscillator` (sine oscillator). */
export const sineOscillator: AuthorPrimitive<'oscillator'>;
/** Exported Manifold binding `lowPassFilter` (low pass filter). */
export const lowPassFilter: AuthorPrimitive<'svf'>;
declare const direction: unique symbol;
interface PortReference<S extends SignalType, D extends 'inputs' | 'outputs'> {
  readonly name: string;
  readonly signal: S;
  readonly [direction]: D;
}
/** Audio references have a width and select channels in the order given. */
export type DevicePort<S extends SignalType, D extends 'inputs' | 'outputs'> = PortReference<S, D> &
  (S extends 'audio'
    ? { readonly channels: number; select(...channels: number[]): DevicePort<'audio', D> }
    : unknown);
/** Type definition for Manifold device parameter. */
export interface DeviceParameter extends ParameterDescription {
  readonly name: string;
}
type Parameters<T extends PrimitiveType> = T extends keyof NamedParameters
  ? NamedParameters[T]
  : never;
type Ports<T extends PrimitiveType, D extends 'inputs' | 'outputs'> = T extends 'mixer'
  ? D extends 'inputs'
    ? Readonly<Record<`in-${number}`, DevicePort<'audio', 'inputs'>>>
    : { readonly out: DevicePort<'audio', 'outputs'> }
  : {
      readonly [P in (typeof PORT_CATALOG)[T][D][number] as P['name']]: DevicePort<P['signal'], D>;
    };
/** Type definition for Manifold device processor. */
export interface DeviceProcessor<T extends PrimitiveType> {
  readonly name: string;
  readonly definition: AuthorPrimitive<T>;
  readonly parameters: { readonly [K in Parameters<T>]: DeviceParameter };
  readonly inputs: Ports<T, 'inputs'>;
  readonly outputs: Ports<T, 'outputs'>;
  /** Declare initial state: numbers, choice names ('lowpass', 'saw') or true/false for two-state parameters. Does not mutate a running processor. */
  configure(values: Partial<Record<Parameters<T>, ParameterInput>>): this;
  /** Partial-set data for partial-set and sine-bank processors. */
  partials(set: PartialSetData): this;
  /** Interleaved stereo PCM owned by a sample or loop processor. */
  sample(pcm: Float32Array, options: SampleOptions): this;
  sample(sample: SampleData): this;
  /** Generic typed float resource delivered to CustomNode::receive_resource. */
  resource(spec: {
    readonly slot?: number;
    readonly kind: number;
    readonly meta?: ArrayLike<number>;
    readonly data: ArrayLike<number>;
  }): this;
  /** Custom stereo tap table for earlyReflections (up to 16 taps, room: 'Custom'). */
  tapTable(
    taps: readonly (
      | {
          readonly leftMs?: number;
          readonly rightMs?: number;
          readonly ms?: number;
          readonly gain?: number;
        }
      | readonly [number, number, number]
    )[],
  ): this;
  /** Custom 2D wavetable frames for wavetableOsc (1..256 equal-length single-cycle frames, table: 'Custom'). */
  wavetable(
    frames: readonly ArrayLike<number>[] | { readonly frames: readonly ArrayLike<number>[] },
  ): this;
  /** Custom physical mode table for modalBank (1..16 modes, geometry: 'Custom'). */
  modeTable(
    modes: readonly (
      | {
          readonly ratio: number;
          readonly decay?: number;
          readonly decayMult?: number;
          readonly amp?: number;
          readonly amplitude?: number;
        }
      | readonly [number, number, number]
    )[],
  ): this;
  /** Declarative initial target ranges, routes, and xmods for modMatrix (NODE_RESOURCE.OPAQUE_STATE = 10). */
  modMatrix(spec: {
    readonly targets?: readonly (
      | {
          readonly dst: number;
          readonly span?: number;
          readonly min?: number;
          readonly max?: number;
          readonly base?: number;
        }
      | readonly [number, number, number, number, number?]
    )[];
    readonly routes?: readonly (
      | { readonly src: number; readonly dst: number; readonly depth: number }
      | readonly [number, number, number]
    )[];
    readonly xmods?: readonly (
      | {
          readonly srcA?: number;
          readonly srcB?: number;
          readonly a?: number;
          readonly b?: number;
          readonly depth: number;
        }
      | readonly [number, number, number]
    )[];
  }): this;
}
/** A partial set: up to 32 (frequency, amplitude, phase, decay) rows around a fundamental. */
export interface PartialSetData {
  readonly target?: number;
  readonly fundamental: number;
  readonly values?: readonly number[];
  readonly partials?: readonly (
    | { frequency: number; amplitude: number; phase?: number; decay?: number }
    | readonly number[]
  )[];
}
/** Type definition for Manifold sample data. */
export interface SampleData extends SampleOptions {
  readonly pcm: Float32Array;
}
/** Configuration options for Sample. */
export interface SampleOptions {
  readonly rate: number;
  readonly label?: string;
}
type CustomNames<S extends CustomNodeSpec> = S['parameters'][number]['name'];
type ModulationName<
  S extends CustomNodeSpec,
  P extends S['parameters'][number],
> = P['name'] extends S['inputs'][number]['name'] ? `parameter:${P['id']}` : P['name'];

/** Type definition for Manifold custom device processor. */
export interface CustomDeviceProcessor<S extends CustomNodeSpec = CustomNodeSpec> {
  readonly name: string;
  readonly definition: CustomNodeDefinition<S>;
  readonly parameters: { readonly [K in CustomNames<S>]: DeviceParameter };
  readonly inputs: {
    readonly [P in S['inputs'][number] as P['name']]: DevicePort<P['signal'], 'inputs'>;
  } & {
    readonly [P in S['parameters'][number] as ModulationName<S, P>]: DevicePort<
      'control',
      'inputs'
    >;
  };
  readonly outputs: {
    readonly [P in S['outputs'][number] as P['name']]: DevicePort<P['signal'], 'outputs'>;
  };
  configure(values: Partial<Record<CustomNames<S>, ParameterInput>>): this;
  /** A partial set delivered to the node's receive_resource port (target is the resource slot). */
  partials(set: PartialSetData): this;
  /** Interleaved stereo PCM delivered to the node's receive_resource port. */
  sample(pcm: Float32Array, options: SampleOptions): this;
  sample(sample: SampleData): this;
  /** Generic typed float resource delivered to CustomNode::receive_resource. */
  resource(spec: {
    readonly slot?: number;
    readonly kind: number;
    readonly meta?: ArrayLike<number>;
    readonly data: ArrayLike<number>;
  }): this;
}

/** Type definition for Manifold control scale. */
export type ControlScale = 'linear' | 'log' | 'exp';
/** Type definition for Manifold portable style. */
export interface PortableStyle {
  readonly accent?: string;
  readonly background?: string;
  readonly text?: string;
  readonly border?: string;
  readonly radius?: number;
  readonly padding?: number;
  readonly gap?: number;
  readonly height?: number;
  readonly minHeight?: number;
  readonly width?: number;
  readonly fontSize?: number;
  readonly fontWeight?: string;
  readonly align?: 'start' | 'center' | 'end' | 'stretch';
  readonly opacity?: number;
}
/** Type definition for Manifold device theme overrides. */
export interface DeviceThemeOverrides {
  readonly base?: string;
  readonly id?: string;
  readonly mode?: 'dark' | 'light';
  readonly light?: boolean;
  readonly canvas?: string;
  readonly panel?: string;
  readonly panelAlt?: string;
  readonly well?: string;
  readonly control?: string;
  readonly controlHover?: string;
  readonly controlActive?: string;
  readonly border?: string;
  readonly borderStrong?: string;
  readonly grid?: string;
  readonly text?: string;
  readonly textMuted?: string;
  readonly textDim?: string;
  readonly accent?: string;
  readonly accentAlt?: string;
  readonly accentInk?: string;
  readonly radius?: number;
  readonly cardRadius?: number;
  readonly controlRadius?: number;
  readonly wellRadius?: number;
  readonly gutter?: number;
  readonly cardPad?: number;
  readonly controlGap?: number;
  readonly controlHeight?: number;
  readonly trackStyle?: 'tinted' | 'recessed' | 'grooved';
  readonly toggleStyle?: 'led' | 'switch' | 'fill';
  readonly surfaces?: Readonly<Record<string, string>>;
  readonly ink?: Readonly<Record<string, string>>;
  readonly radii?: Readonly<Record<string, number>>;
  readonly spacing?: Readonly<Record<string, number>>;
  readonly palette?: Readonly<
    Record<
      string,
      string | { readonly colour?: string; readonly color?: string; readonly bg?: string }
    >
  >;
}
/** Configuration options for Device Control. */
export interface DeviceControlOptions {
  readonly label?: string;
  /** Accessible description spoken by screen readers and exposed in tooltips/AccessKit. */
  readonly description?: string;
  /** Optional custom value formatter for browser UI readouts and `aria-valuetext`. */
  readonly valueFormatter?: (value: number) => string;
  readonly min?: number;
  readonly max?: number;
  /** A number, a choice name or true/false for two-state parameters. */
  readonly default?: ParameterInput;
  readonly unit?: string;
  readonly group?: string;
  readonly scale?: ControlScale;
  readonly widget?: 'slider' | 'knob' | 'fader' | 'toggle' | 'segmented' | 'numberbox' | 'dropdown';
  readonly palette?: string;
  readonly style?: PortableStyle;
}
/** Type definition for Manifold device control. */
export interface DeviceControl extends DeviceControlOptions {
  readonly label: string;
  readonly min: number;
  readonly max: number;
  readonly default: number;
  readonly scale: ControlScale;
  readonly id: string;
  readonly path: string;
  readonly parameter: DeviceParameter;
  /** Whole-number values only. */
  readonly discrete: boolean;
  /** Choice names when the parameter has them; setControl and configure accept them case-insensitively. */
  readonly choices?: readonly string[];
  /** The numeric value of each choice, in the same order. */
  readonly choiceValues?: readonly number[];
}
type ReversePorts<P, D extends 'inputs' | 'outputs'> = {
  readonly [K in keyof P]: P[K] extends DevicePort<infer S, any> ? DevicePort<S, D> : never;
};
/** Live control handle for Device. */
export interface DeviceInstance<I, O> {
  readonly name: string;
  readonly definition: Device<I, O>;
  readonly inputs: ReversePorts<I, 'inputs'>;
  readonly outputs: ReversePorts<O, 'outputs'>;
  readonly controls: Readonly<Record<string, DeviceControl>>;
  readonly parameters: Readonly<Record<string, DeviceControl>>;
  configure(values: Record<string, ParameterInput>): this;
}
/** A processor or nested Device used as a whole; its one matching port is resolved. */
export type DeviceNode =
  | DeviceProcessor<any>
  | CustomDeviceProcessor<any>
  | DeviceInstance<any, any>;
/** What a chain stage may be: a port, a processor or a nested Device. */
export type DeviceStage = DevicePort<SignalType, 'inputs' | 'outputs'> | DeviceNode;
/** Reduction mode for multi-lane (polyphonic) modulation sources. */
export type ModReduction =
  | 'first'
  | 'last'
  | 'newest'
  | 'maxAbs'
  | 'max-abs'
  | 'average'
  | 'avg'
  | 'max'
  | 'min';
/** Scaling mode when applying additive modulation onto a parameter's base value. */
export type ModScale = 'linear' | 'log';
/** Options for `device.modSource(...)` and `voice.modSource(...)`. */
export interface ModSourceOptions {
  readonly label?: string;
  readonly bipolar?: boolean;
  readonly colour?: string;
  readonly color?: string;
  readonly reduction?: ModReduction;
}
/** Frozen descriptor returned by `device.modSource(...)`. */
export interface ModSourceDescriptor {
  readonly key: string;
  readonly label: string;
  readonly bipolar: boolean;
  readonly reduction: ModReduction;
  readonly colour?: string;
}
/** Options for `device.modRoute(...)` and `voice.modRoute(...)`. */
export interface ModRouteOptions {
  readonly id?: string;
  readonly amount: number;
  readonly bipolar?: boolean;
  readonly stereo?: boolean;
  readonly bypass?: boolean;
  readonly power?: number;
  readonly scale?: ModScale;
  readonly min?: number;
  readonly max?: number;
  readonly aux?: string | ModSourceDescriptor | null;
  readonly auxAmount?: number;
}
/** Preset-level modulation route descriptor. */
export interface PresetModRoute extends ModRouteOptions {
  readonly src: string | ModSourceDescriptor;
  readonly dst: DeviceParameter | DeviceControl | string;
}
/** Type definition for Manifold device preset (v1 or PresetV2). */
export interface DevicePreset {
  readonly schemaVersion?: 2;
  readonly name: string;
  readonly category?: string;
  readonly tags?: readonly string[];
  readonly values: Readonly<Record<string, number>>;
  readonly switches?: Readonly<Record<string, number | string>>;
  readonly modRoutes?: readonly Record<string, unknown>[];
  readonly resources?: Readonly<Record<string, string>>;
}
/** Options for `device.preset(...)` (supports v1 modRoutes and PresetV2 fields). */
export interface DevicePresetOptions {
  readonly category?: string;
  readonly tags?: readonly string[];
  readonly modRoutes?: readonly PresetModRoute[];
  readonly switches?: Readonly<Record<string, PresetSwitchValue>>;
  readonly resources?: Readonly<Record<string, ResourceEntryInput | string>>;
  readonly pool?: ResourcePool | null;
}
/** Project JSON object returned by `device.toProject()` (includes `resourcePool` when PresetV2 resources exist). */
export type DeviceProject = GraphWorkspaceProject & {
  readonly resourcePool?: SerializedResourcePool;
};
/** Type definition for Manifold device validation warning. */
export interface DeviceValidationWarning {
  readonly code: 'disconnected-node' | 'disconnected-control';
  readonly nodeId: number;
  readonly type?: string;
  readonly path: string | null;
  readonly message: string;
}
/** Structured output returned by Device Validation. */
export interface DeviceValidationResult {
  readonly valid: boolean;
  readonly error?: string;
  readonly warnings: readonly DeviceValidationWarning[];
}
/** Type definition for Manifold macro target ref. */
export type MacroTargetRef = DeviceParameter | DeviceControl;
/** Type definition for Manifold macro target. */
export type MacroTarget =
  | readonly [MacroTargetRef, ParameterInput, ParameterInput]
  | {
      readonly target: MacroTargetRef;
      readonly from: ParameterInput;
      readonly to: ParameterInput;
    };
/** Type definition for Manifold mix stage. */
export type MixStage =
  | DeviceStage
  | readonly [DeviceStage, number?, number?]
  | { readonly stage: DeviceStage; readonly gain?: number; readonly pan?: number };
/** Type definition for Manifold expose entry. */
export type ExposeEntry =
  | DeviceParameter
  | DeviceControl
  | readonly [DeviceParameter | DeviceControl, DeviceControlOptions];
/** Type definition for Manifold poly voice scope. */
export interface PolyVoiceScope {
  readonly index: number;
  readonly number: number;
  readonly voices: number;
  readonly inputs: {
    readonly gate: DevicePort<'control', 'outputs'>;
    readonly note: DevicePort<'control', 'outputs'>;
    readonly pitch: DevicePort<'control', 'outputs'>;
    readonly velocity: DevicePort<'control', 'outputs'>;
    readonly pressure: DevicePort<'control', 'outputs'>;
    readonly slide: DevicePort<'control', 'outputs'>;
    readonly [extraInput: string]: DevicePort<'control', 'outputs'>;
  };
  readonly outputs: {
    readonly audio: DevicePort<'audio', 'inputs'>;
    readonly [outName: string]: DevicePort<'audio', 'inputs'>;
  };
  add: Device['add'];
  connect: Device['connect'];
  chain: Device['chain'];
  mix: Device['mix'];
  wetDry: Device['wetDry'];
  modulate: Device['modulate'];
  /** Register a per-voice modulation source (auto-lowers 1:1 per voice and reduced multi-lane summary for FX/UI). */
  modSource(
    key: string,
    outputPort: DevicePort<'control', 'outputs'> | DeviceNode,
    options?: ModSourceOptions,
  ): Readonly<{ readonly key: string; readonly voiceKey: string; readonly voiceIndex: number }>;
  /** Declare a per-voice additive modulation route in the core ModulationTable. */
  modRoute(
    src: string | ModSourceDescriptor | { readonly key: string },
    dst: DeviceParameter | DeviceControl | string,
    options: ModRouteOptions,
  ): Device;
  /** Feed this voice's envelope level back to the allocator via cvFeedback for quietest-release stealing. */
  level(envLevelPort: DevicePort<'control', 'outputs'>): DeviceProcessor<'cv-feedback'>;
  control(
    name: string,
    parameter: DeviceParameter,
    options?: DeviceControlOptions,
  ): DeviceParameter;
  expose<M extends Record<string, ExposeEntry>>(
    map: M,
  ): Readonly<{ [K in keyof M]: DeviceParameter }>;
  expose<M extends Record<string, ExposeEntry>>(
    group: string,
    map: M,
  ): Readonly<{ [K in keyof M]: DeviceParameter }>;
}
/** Configuration options for Feedback Loop. */
export interface FeedbackLoopOptions {
  readonly busId?: number;
  readonly delayMs?: number;
  readonly delayRightMs?: number;
  readonly maxDelayMs?: number;
  readonly feedback?: number;
  readonly cross?: number;
  readonly drive?: number;
  readonly freeze?: ParameterInput;
  readonly dcBlock?: ParameterInput;
  readonly mix?: number;
}
/** Live control handle for Feedback Loop. */
export interface FeedbackLoopHandle {
  readonly busId: number;
  readonly output: DevicePort<'audio', 'outputs'>;
  readonly wet: DevicePort<'audio', 'outputs'>;
  readonly send: DeviceProcessor<'feedback-send'>;
  readonly ret: DeviceProcessor<'feedback-return'>;
  readonly fbGain: DeviceProcessor<'gain'>;
  readonly sum: DeviceProcessor<'sum2'>;
  readonly blend: DeviceProcessor<'linear-blend'>;
  readonly parameters: {
    readonly delayMs: DeviceParameter;
    readonly delayRightMs: DeviceParameter;
    readonly cross: DeviceParameter;
    readonly feedback: DeviceParameter;
    readonly drive: DeviceParameter;
    readonly freeze: DeviceParameter;
    readonly dcBlock: DeviceParameter;
    readonly mix: DeviceParameter;
  };
}
/** Type definition for Manifold device. */
export interface Device<I = Record<never, never>, O = Record<never, never>> extends DeviceIdentity {
  readonly inputs: Readonly<I>;
  readonly outputs: Readonly<O>;
  readonly controls: Readonly<Record<string, DeviceControl>>;
  readonly presets: readonly DevicePreset[];
  /** Deduplicated content-addressed resource pool populated by PresetV2 declarations. */
  readonly resourcePool: ResourcePool;
  input(
    name: string,
    kind: AudioBus,
    options?: { name?: string; optional?: boolean },
  ): DevicePort<'audio', 'outputs'>;
  input(name: string, kind: Boundary<'midi'>): DevicePort<'midi', 'outputs'>;
  output(name: string, kind: AudioBus, options?: { name?: string }): DevicePort<'audio', 'inputs'>;
  /** Lower to a detached, portable project object (embedding deduplicated `resourcePool` when PresetV2 resources exist). */
  toProject(): DeviceProject;
  /** Serialize the detached, portable graph, including inline custom specs and any PresetV2 resource pool. */
  toProjectJson(): string;
  /** Serializable face for a package, separate from graph/preset state. */
  toPresentation(): Pick<ReturnType<typeof lowerDevice>, 'view' | 'webView'>;
  /** Lower and check for disconnected processors or controls targeting disconnected nodes. */
  validate(): DeviceValidationResult;
  /** options: constructor `config` plus initial parameter values, e.g. { cutoff: 1400, mode: 'lowpass' }. Name may be omitted to auto-derive a deterministic key. */
  add<S extends CustomNodeSpec>(
    name: string,
    definition: CustomNodeDefinition<S>,
    options?: { config?: CustomNodeConfig } & Partial<Record<CustomNames<S>, ParameterInput>>,
  ): CustomDeviceProcessor<S>;
  add<S extends CustomNodeSpec>(
    definition: CustomNodeDefinition<S>,
    options?: { config?: CustomNodeConfig } & Partial<Record<CustomNames<S>, ParameterInput>>,
  ): CustomDeviceProcessor<S>;
  add<T extends PrimitiveType>(
    name: string,
    definition: AuthorPrimitive<T>,
    options?: { config?: ConstructorConfiguration<NoInfer<T>> } & Partial<
      Record<Parameters<NoInfer<T>>, ParameterInput>
    >,
  ): DeviceProcessor<T>;
  add<T extends PrimitiveType>(
    definition: AuthorPrimitive<T>,
    options?: { config?: ConstructorConfiguration<NoInfer<T>> } & Partial<
      Record<Parameters<NoInfer<T>>, ParameterInput>
    >,
  ): DeviceProcessor<T>;
  /** initial: values for the nested Device's declared controls. */
  add<I, O>(
    name: string,
    definition: Device<I, O>,
    initial?: Record<string, ParameterInput>,
  ): DeviceInstance<I, O>;
  add<I, O>(
    definition: Device<I, O>,
    initial?: Record<string, ParameterInput>,
  ): DeviceInstance<I, O>;
  group(
    id: string,
    instances: readonly (
      | DeviceProcessor<any>
      | CustomDeviceProcessor<any>
      | DeviceInstance<any, any>
    )[],
    options: { label: string },
  ): this;
  place(
    instance: DeviceProcessor<any> | CustomDeviceProcessor<any> | DeviceInstance<any, any>,
    position: { x: number; y: number; space?: 'world' },
  ): this;
  control(
    name: string,
    parameter: DeviceParameter | DeviceControl,
    options?: DeviceControlOptions,
  ): DeviceControl;
  /** Batch-expose controls, optionally under a shared group heading. */
  expose<M extends Record<string, ExposeEntry>>(
    map: M,
  ): Readonly<{ [K in keyof M]: DeviceControl }>;
  expose<M extends Record<string, ExposeEntry>>(
    group: string,
    map: M,
  ): Readonly<{ [K in keyof M]: DeviceControl }>;
  /** Multi-target macro control lowering purely to controlValue + cvMath in Rust. */
  macro(
    name: string,
    targets: readonly MacroTarget[],
    options?: DeviceControlOptions,
  ): DeviceControl;
  /** Declare a validated factory preset (v1 or PresetV2) stored in Device.presets and project JSON. */
  preset(
    name: string,
    valuesOrV2:
      | Readonly<Record<string, ParameterInput | readonly PresetModRoute[]>>
      | Omit<PresetV2Input, 'name'>,
    options?: DevicePresetOptions,
  ): this;
  preset(preset: PresetV2Input, options?: Pick<DevicePresetOptions, 'pool'>): this;
  /** Register a named modulation source in the core ModulationTable (keeps source live against dead-node pruning). */
  modSource(
    key: string,
    outputPort: DevicePort<'control', 'outputs'> | DeviceNode,
    options?: ModSourceOptions,
  ): ModSourceDescriptor;
  /** Declare an additive modulation route in the core ModulationTable (supports poly() fanout & 1:1 voice pairing). */
  modRoute(
    src: string | ModSourceDescriptor,
    dst: DeviceParameter | DeviceControl | string,
    options: ModRouteOptions,
  ): this;
  /** Mix 2+ audio stages through a configured mixer node. Name may be omitted. */
  mix(
    name: string,
    stages: readonly MixStage[],
    options?: { readonly masterLevel?: number },
  ): DeviceProcessor<'mixer'>;
  mix(
    stages: readonly MixStage[],
    options?: { readonly masterLevel?: number },
  ): DeviceProcessor<'mixer'>;
  /** Parallel dry/wet blend around one or more wet stages. Name may be omitted. */
  wetDry(
    name: string,
    source: DeviceStage,
    wetStages: DeviceStage | readonly DeviceStage[],
    options?: { readonly mix?: number },
  ): DeviceProcessor<'linear-blend'>;
  wetDry(
    source: DeviceStage,
    wetStages: DeviceStage | readonly DeviceStage[],
    options?: { readonly mix?: number },
  ): DeviceProcessor<'linear-blend'>;
  /** Insert a zero-latency stereo audio probe (`audioTap`) whose live waveform and meters can be inspected by `player.readTap(key)`. */
  tap(name?: string): DeviceProcessor<'audio-tap'>;
  /** DAG-safe sample-accurate audio feedback loop around an arbitrary inner FX subgraph. */
  feedbackLoop(
    name: string,
    source: DeviceStage,
    options?: FeedbackLoopOptions,
    buildInner?: (loopIn: DeviceProcessor<'sum2'>, device: this) => DeviceStage,
  ): FeedbackLoopHandle;
  feedbackLoop(
    name: string,
    source: DeviceStage,
    buildInner: (loopIn: DeviceProcessor<'sum2'>, device: this) => DeviceStage,
  ): FeedbackLoopHandle;
  feedbackLoop(
    source: DeviceStage,
    options?: FeedbackLoopOptions,
    buildInner?: (loopIn: DeviceProcessor<'sum2'>, device: this) => DeviceStage,
  ): FeedbackLoopHandle;
  feedbackLoop(
    source: DeviceStage,
    buildInner: (loopIn: DeviceProcessor<'sum2'>, device: this) => DeviceStage,
  ): FeedbackLoopHandle;
  /** Scale and bias a control signal into a modulation input via attenuverterBias. Name may be omitted. */
  modulate(
    name: string,
    source: DevicePort<'control', 'outputs'>,
    target: DevicePort<'control', 'inputs'>,
    options?: { readonly amount?: number; readonly bias?: number },
  ): DeviceProcessor<'attenuverter-bias'>;
  modulate(
    source: DevicePort<'control', 'outputs'>,
    target: DevicePort<'control', 'inputs'>,
    options?: { readonly amount?: number; readonly bias?: number },
  ): DeviceProcessor<'attenuverter-bias'>;
  /** Build an N-voice polyphonic sub-device with voiceAllocator, mixer, and ganged controls. Name may be omitted. */
  poly(
    name: string,
    voices: number,
    buildVoice: (voice: PolyVoiceScope, index: number) => void,
    options?: {
      readonly name?: string;
      readonly bendRange?: number;
      readonly mpeMode?: number;
      readonly mpeBendRange?: number;
      readonly voiceMode?: 'Poly' | 'Mono' | 'Legato' | 0 | 1 | 2;
      readonly glideMs?: number;
      readonly gain?: number;
      readonly inputs?:
        | readonly string[]
        | Readonly<
            Record<
              string,
              | 'control'
              | 'partials'
              | AudioBus
              | DevicePort<'control' | 'audio' | 'partials', 'outputs'>
            >
          >;
      readonly outputs?: readonly string[];
    },
  ): DeviceInstance<
    {
      readonly midi: DevicePort<'midi', 'outputs'>;
      readonly [extraInput: string]: DevicePort<
        'midi' | 'control' | 'audio' | 'partials',
        'outputs'
      >;
    },
    {
      readonly audio: DevicePort<'audio', 'inputs'>;
      readonly [outName: string]: DevicePort<'audio', 'inputs'>;
    }
  > & {
    readonly voiceCount: number;
    voiceKey(index: number, processorName: string): string;
    voiceKeys(processorName: string): string[];
  };
  poly(
    voices: number,
    buildVoice: (voice: PolyVoiceScope, index: number) => void,
    options?: {
      readonly name?: string;
      readonly bendRange?: number;
      readonly mpeMode?: number;
      readonly mpeBendRange?: number;
      readonly voiceMode?: 'Poly' | 'Mono' | 'Legato' | 0 | 1 | 2;
      readonly glideMs?: number;
      readonly gain?: number;
      readonly inputs?:
        | readonly string[]
        | Readonly<
            Record<
              string,
              | 'control'
              | 'partials'
              | AudioBus
              | DevicePort<'control' | 'audio' | 'partials', 'outputs'>
            >
          >;
      readonly outputs?: readonly string[];
    },
  ): DeviceInstance<
    {
      readonly midi: DevicePort<'midi', 'outputs'>;
      readonly [extraInput: string]: DevicePort<
        'midi' | 'control' | 'audio' | 'partials',
        'outputs'
      >;
    },
    {
      readonly audio: DevicePort<'audio', 'inputs'>;
      readonly [outName: string]: DevicePort<'audio', 'inputs'>;
    }
  > & {
    readonly voiceCount: number;
    voiceKey(index: number, processorName: string): string;
    voiceKeys(processorName: string): string[];
  };
  network(
    settings: {
      readonly tcp?: string;
      readonly udp?: string;
      readonly osc?: string;
      readonly oscQuery?: string;
      readonly link?: Readonly<Record<string, number | boolean>>;
    },
    onEvent?: (event: NetworkEvent, live: LiveValues) => NetworkChanges | null,
  ): this;
  /** A heading or text on the face, placed among the controls in declaration order. */
  label(
    id: string,
    text: string,
    options?: {
      readonly group?: string;
      readonly fontSize?: number;
      readonly style?: DeviceControlOptions['style'];
    },
  ): this;
  /** A face drawn every frame from accepted values. */
  present(paint: (ui: DeviceSurface, live: LiveValues) => void): this;
  /** Default House UI theme (preset string or custom token override object) applied identically by browser and native renderers. */
  theme(themeOrOverrides: string | DeviceThemeOverrides): this;
  /** A custom web face: a module whose default export creates the view. */
  webView(view: {
    readonly source: string;
    readonly dependencies?: Readonly<Record<string, string>>;
    readonly width?: number;
    readonly height?: number;
    readonly role?: string;
    readonly layout?: readonly unknown[];
  }): this;
  connect<S extends SignalType>(
    from: DevicePort<S, 'outputs'>,
    to: DevicePort<NoInfer<S>, 'inputs'>,
  ): this;
  /** Processors and nested Devices resolve to their one matching audio, MIDI or partials port
   *  (the main inputs.audio / inputs.midi / outputs.out when there are several). Throws when ambiguous. */
  connect(from: DeviceNode, to: DeviceNode | DevicePort<SignalType, 'inputs'>): this;
  connect(from: DevicePort<SignalType, 'outputs'>, to: DeviceNode): this;
  /** Connect each stage to the next, e.g. fx.chain(fx.inputs.audio, drive, filter, fx.outputs.audio).
   *  All links are made or none. */
  chain(...stages: DeviceStage[]): this;
}
/** Accepted values, read by control reference. */
export interface LiveValues {
  value(control: DeviceControl): number;
  control(path: string): DeviceControl | null;
}
/** Type definition for Manifold device surface. */
export interface DeviceSurface {
  // Compositional layout containers
  group(
    label: string,
    build: (ui: DeviceSurface) => void,
    options?: Readonly<{
      readonly columns?: number;
      readonly gap?: number;
      readonly palette?: string;
      readonly span?: 'full' | number;
      readonly landmark?: string;
      readonly description?: string;
      readonly style?: PortableStyle;
      readonly [key: string]: unknown;
    }>,
  ): void;
  row(build: (ui: DeviceSurface) => void, options?: Readonly<Record<string, unknown>>): void;
  column(build: (ui: DeviceSurface) => void, options?: Readonly<Record<string, unknown>>): void;
  grid(build: (ui: DeviceSurface) => void, options?: Readonly<Record<string, unknown>>): void;
  tabs(
    tabs: readonly {
      readonly id?: string;
      readonly label: string;
      readonly build: (ui: DeviceSurface) => void;
    }[],
    options?: Readonly<Record<string, unknown>>,
  ): void;
  // Leaf value controls
  control(control: DeviceControl, options?: Readonly<Record<string, unknown>>): void;
  slider(control: DeviceControl, options?: Readonly<Record<string, unknown>>): void;
  /** 270° rotary pot knob, or 360° continuous rotary encoder via `{ mode: 'encoder', wrap?, detents?, turns? }`. */
  knob(control: DeviceControl, options?: Readonly<Record<string, unknown>>): void;
  /** 360° continuous rotary encoder knob (shorthand for `knob(control, { mode: 'encoder', ...options })`). */
  encoder(control: DeviceControl, options?: Readonly<Record<string, unknown>>): void;
  fader(control: DeviceControl, options?: Readonly<Record<string, unknown>>): void;
  toggle(control: DeviceControl, options?: Readonly<Record<string, unknown>>): void;
  segmented(control: DeviceControl, options?: Readonly<Record<string, unknown>>): void;
  numberbox(control: DeviceControl, options?: Readonly<Record<string, unknown>>): void;
  dropdown(control: DeviceControl, options?: Readonly<Record<string, unknown>>): void;
  xypad(
    xControl: DeviceControl | string,
    yControl: DeviceControl | string,
    options?: Readonly<Record<string, unknown>>,
  ): void;
  // Leaf DSP / playable / telemetry primitives
  adsr(options: {
    readonly attack?: DeviceControl | string;
    readonly decay?: DeviceControl | string;
    readonly sustain?: DeviceControl | string;
    readonly release?: DeviceControl | string;
    readonly id?: string;
    readonly label?: string;
    readonly group?: string;
    readonly palette?: string;
    readonly height?: number;
    readonly style?: PortableStyle;
  }): void;
  eq(options?: Readonly<Record<string, unknown>>): void;
  spatialPanner(options?: Readonly<Record<string, unknown>>): void;
  stepGrid(options?: Readonly<Record<string, unknown>>): void;
  scope(options?: Readonly<Record<string, unknown>>): void;
  spectrum(options?: Readonly<Record<string, unknown>>): void;
  vectorscope(options?: Readonly<Record<string, unknown>>): void;
  loudness(options?: Readonly<Record<string, unknown>>): void;
  meter(options?: Readonly<Record<string, unknown>>): void;
  button(options?: Readonly<Record<string, unknown>>): void;
  label(
    text: string,
    options?: {
      readonly id?: string;
      readonly group?: string;
      readonly fontSize?: number;
      readonly style?: PortableStyle;
    },
  ): void;
  curve(options: Readonly<Record<string, unknown>>): void;
  scrollRegion(
    build: (ui: DeviceSurface) => void,
    options?: Readonly<Record<string, unknown>>,
  ): void;
  valueCell(control: DeviceControl, options?: Readonly<Record<string, unknown>>): void;
  stepSelector(control: DeviceControl, options?: Readonly<Record<string, unknown>>): void;
  readoutField(control: DeviceControl, options?: Readonly<Record<string, unknown>>): void;
  canvas(options?: Readonly<Record<string, unknown>>): void;
  webSlot(options?: Readonly<Record<string, unknown>>): void;
  qualityBadge(options?: Readonly<Record<string, unknown>>): void;
  networkStatus(options?: Readonly<Record<string, unknown>>): void;
  keyboard(options?: Readonly<Record<string, unknown>>): void;
  filterResponse(id?: string): void;
  wavetable(options?: {
    readonly id?: string;
    readonly label?: string;
    readonly morph?: DeviceControl | string;
    readonly morphPath?: string;
    readonly table?: DeviceControl | string;
    readonly tablePath?: string;
    readonly warp?: DeviceControl | string;
    readonly warpPath?: string;
    readonly palette?: string;
    readonly height?: number;
    readonly markDrawn?: boolean;
    readonly style?: PortableStyle;
  }): void;
  timeline(options?: {
    readonly id?: string;
    readonly label?: string;
    readonly seek?: DeviceControl | string;
    readonly seekPath?: string;
    readonly totalBeats?: number;
    readonly beatsPerBar?: number;
    readonly loopStart?: number;
    readonly loopEnd?: number;
    readonly loopEnabled?: boolean;
    readonly height?: number;
    readonly tracks?: readonly {
      readonly id?: string;
      readonly name?: string;
      readonly kind?: string;
      readonly palette?: string;
      readonly mute?: DeviceControl | string;
      readonly mutePath?: string;
      readonly arm?: DeviceControl | string;
      readonly armPath?: string;
      readonly clipName?: string;
    }[];
    readonly style?: PortableStyle;
  }): void;
  waveform(options?: {
    readonly id?: string;
    readonly label?: string;
    readonly seek?: DeviceControl | string;
    readonly seekPath?: string;
    readonly palette?: string;
    readonly height?: number;
    readonly style?: PortableStyle;
  }): void;
  euclidean(options?: {
    readonly id?: string;
    readonly label?: string;
    readonly steps?: DeviceControl | string | number;
    readonly stepsPath?: string;
    readonly pulses?: DeviceControl | string | number;
    readonly pulsesPath?: string;
    readonly rotation?: DeviceControl | string | number;
    readonly rotationPath?: string;
    readonly palette?: string;
    readonly height?: number;
    readonly markDrawn?: boolean;
    readonly style?: PortableStyle;
  }): void;
  granular(options?: {
    readonly id?: string;
    readonly label?: string;
    readonly position?: DeviceControl | string;
    readonly positionPath?: string;
    readonly spray?: DeviceControl | string;
    readonly sprayPath?: string;
    readonly size?: DeviceControl | string;
    readonly sizePath?: string;
    readonly regionStart?: DeviceControl | string;
    readonly regionStartPath?: string;
    readonly regionEnd?: DeviceControl | string;
    readonly regionEndPath?: string;
    readonly palette?: string;
    readonly height?: number;
    readonly markDrawn?: boolean;
    readonly style?: PortableStyle;
  }): void;
  dynamicsHistory(options?: {
    readonly id?: string;
    readonly label?: string;
    readonly threshold?: DeviceControl | string;
    readonly thresholdPath?: string;
    readonly ratio?: DeviceControl | string;
    readonly ratioPath?: string;
    readonly makeup?: DeviceControl | string;
    readonly makeupPath?: string;
    readonly palette?: string;
    readonly height?: number;
    readonly style?: PortableStyle;
  }): void;
  // Composed House widgets (derived once from the leaf primitives above)
  chordPads(options?: Readonly<Record<string, unknown>>): void;
  performanceDeck(options?: Readonly<Record<string, unknown>>): void;
  channelStrip(options?: Readonly<Record<string, unknown>>): void;
  transportBar(options?: Readonly<Record<string, unknown>>): void;
  macroBar(controls: readonly unknown[], options?: Readonly<Record<string, unknown>>): void;
  drumPads(pads: readonly unknown[], options?: Readonly<Record<string, unknown>>): void;
  lfoView(options?: Readonly<Record<string, unknown>>): void;
  transferPlot(options?: Readonly<Record<string, unknown>>): void;
  modMatrix(rows: readonly unknown[], options?: Readonly<Record<string, unknown>>): void;
  clipLauncher(options?: Readonly<Record<string, unknown>>): void;
  harmonicGrid(options?: Readonly<Record<string, unknown>>): void;
  chainRack(modules: readonly unknown[], options?: Readonly<Record<string, unknown>>): void;
  automationCurve(options?: Readonly<Record<string, unknown>>): void;
}
/** Typed protocol payload for network event. */
export type NetworkEvent = Readonly<Record<string, unknown>> & { readonly type: string };
/** Type definition for Manifold network changes. */
export interface NetworkChanges {
  readonly set?: readonly (readonly [DeviceControl, number])[];
  readonly reply?: unknown;
}
/** Create a new Device instance. */
export function createDevice(identity: DeviceIdentity): Device;
/** Create a new Effect instance. */
export function createEffect(
  identity: DeviceIdentity,
): Device<{ audio: DevicePort<'audio', 'outputs'> }, { audio: DevicePort<'audio', 'inputs'> }>;
/** Create a new Instrument instance. */
export function createInstrument(
  identity: DeviceIdentity,
): Device<{ midi: DevicePort<'midi', 'outputs'> }, { audio: DevicePort<'audio', 'inputs'> }>;
/** Manifold helper function `isDevice` (is device). */
export function isDevice(value: unknown): value is Device;
/** A detached expert draft in the existing contract. No live DSP state is owned here. */
export function lowerDevice(
  device: Device,
  options?: { previous?: GraphWorkspaceProject },
): {
  graph: GraphWorkspace;
  project: GraphWorkspaceProject;
  identity: Readonly<DeviceIdentity>;
  webView?: import('./web-view.js').WebView;
  view: { id: string; type: 'parameter'; path: string; label: string; unit?: string }[];
};
