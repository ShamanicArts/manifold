/**
 * Authoritative versioned reflection snapshot for Manifold primitives, config-dependent
 * port/parameter resolution, Device/poly host I/O contracts, and `present()` UI widget signatures.
 * @module
 */

import type { AuthorPrimitive } from './graph-workspace.js';
import type { PrimitiveType } from './catalog.generated.js';
import type { CustomNodeDefinition } from './custom-nodes.js';

export declare const REFLECTION_SCHEMA_VERSION: 1;

/** Built-in primitive alias map (export name -> canonical primitive type). */
export declare const PRIMITIVE_ALIASES: Readonly<Record<string, string>>;

/** Verified `meter(band)` telemetry contracts keyed by primitive type. */
export declare const NODE_METERS: Readonly<Record<string, readonly string[]>>;

export interface ReflectionPort {
  readonly index: number;
  readonly name: string;
  readonly signal: 'audio' | 'control' | 'midi' | 'partials' | 'ambisonics';
  readonly parameter?: number;
}

export interface ReflectionParameterPreparedBounds {
  readonly min: number;
  readonly max: number;
  readonly default: number;
  readonly parameterUpdate: string;
  readonly capacityUpdate: string;
  readonly capacityField: string;
}

export interface ReflectionParameter {
  readonly id: number;
  readonly name?: string;
  readonly label?: string;
  readonly min: number;
  readonly max: number;
  readonly default: number;
  readonly discrete?: true;
  readonly choices?: readonly string[];
  readonly choiceValues?: readonly number[];
  readonly unit?: string;
  readonly prepared?: ReflectionParameterPreparedBounds;
}

export interface ReflectionConfigRule {
  readonly kind: 'dynamic-arity' | 'prepared-max-bound';
  readonly configKey: string;
  readonly inputs?: string;
  readonly outputs?: string;
  readonly parameters?: string;
  readonly affectedParameters?: readonly string[];
  readonly minFloor?: number;
}

export interface ReflectionConfigField {
  readonly min: number;
  readonly max?: number;
  readonly default: number;
  readonly unit?: string;
}

export interface ReflectionPrimitive {
  readonly type: string;
  readonly exportName: string;
  readonly label: string;
  readonly category: string;
  readonly description: string;
  readonly inputs: readonly ReflectionPort[];
  readonly outputs: readonly ReflectionPort[];
  readonly parameters: readonly ReflectionParameter[];
  readonly configuration: Readonly<Record<string, ReflectionConfigField>>;
  readonly configRule?: ReflectionConfigRule;
  readonly meters: readonly string[];
}

export interface ConfiguredReflectionPrimitive extends ReflectionPrimitive {
  readonly config: Readonly<Record<string, unknown>>;
}

export interface ReflectionWidgetArg {
  readonly name: string;
  readonly type?: string;
  readonly kind?: string;
  readonly required: boolean;
  readonly values?: readonly string[];
  readonly itemFields?: readonly ReflectionWidgetArg[];
}

export interface ReflectionWidgetContract {
  readonly name: string;
  readonly category: 'layout' | 'control' | 'dsp' | 'telemetry' | 'composed';
  readonly signature: string;
  readonly args: readonly ReflectionWidgetArg[];
  readonly overloads?: readonly (readonly ReflectionWidgetArg[])[];
  readonly optionFields?: readonly ReflectionWidgetArg[];
}

export interface ReflectionDeviceFactoryContract {
  readonly inputs: readonly {
    readonly name: string;
    readonly signal: 'audio' | 'control' | 'midi' | 'partials' | 'ambisonics';
    readonly channels?: number;
  }[];
  readonly outputs: readonly {
    readonly name: string;
    readonly signal: 'audio' | 'control' | 'midi' | 'partials' | 'ambisonics';
    readonly channels?: number;
  }[];
}

export interface ReflectionDeviceContracts {
  readonly factories: Readonly<{
    readonly createDevice: ReflectionDeviceFactoryContract;
    readonly createEffect: ReflectionDeviceFactoryContract;
    readonly createInstrument: ReflectionDeviceFactoryContract;
  }>;
  readonly poly: Readonly<{
    readonly inputs: readonly { readonly name: string; readonly signal: 'midi' }[];
    readonly defaultOutputs: readonly {
      readonly name: string;
      readonly signal: 'audio';
      readonly channels: number;
    }[];
    readonly voiceInputs: readonly { readonly name: string; readonly signal: 'control' }[];
    readonly externalInputSignals: readonly ('control' | 'audio' | 'partials')[];
    readonly voiceCountRange: Readonly<{ readonly min: number; readonly max: number }>;
    readonly outputBusRange: Readonly<{ readonly min: number; readonly max: number }>;
    readonly voiceMethods: readonly string[];
    readonly voiceProperties: readonly string[];
    readonly options: readonly string[];
  }>;
  readonly controlWidgets: readonly string[];
  readonly controlScales: readonly string[];
  readonly controlOptions: readonly string[];
  readonly signals: readonly ('audio' | 'control' | 'midi' | 'partials' | 'ambisonics')[];
}

export interface ReflectionSnapshot {
  readonly schemaVersion: 1;
  readonly schemaHash: string;
  readonly primitives: readonly ReflectionPrimitive[];
  readonly aliases: Readonly<Record<string, string>>;
  readonly parameterAliases: Readonly<Record<string, readonly string[]>>;
  readonly deviceContracts: ReflectionDeviceContracts;
  readonly uiWidgets: readonly ReflectionWidgetContract[];
}

export interface ReflectionSnapshotOptions {
  /** Include dynamically registered custom nodes (default `true`). */
  readonly includeCustomNodes?: boolean;
}

/** Canonical contract list for every method exposed on `present((ui, live) => ...)`'s `ui` surface. */
export declare const PRESENT_WIDGET_CONTRACTS: readonly ReflectionWidgetContract[];

/**
 * Resolve exact ports, parameters, and prepared bounds for a primitive under a specific
 * constructor `config` (e.g. `mixer` with `{ inputs: 6 }`, `voice-allocator` with `{ voices: 8 }`,
 * or `mod-delay` with `{ maxDelayMs: 500 }`).
 */
export function describeConfiguredPrimitive<T extends PrimitiveType = PrimitiveType>(
  typeOrDefinition: T | AuthorPrimitive<T> | CustomNodeDefinition | string,
  config?: Readonly<Record<string, unknown>>,
): ConfiguredReflectionPrimitive;

/**
 * Return a deterministic, versioned full reflection snapshot of Manifold's primitives,
 * port/signal/parameter/meter contracts, config-dependent arity rules, Device/poly host I/O
 * contracts, and `present()` UI widget signatures, tagged with a deterministic 128-bit `schemaHash`.
 */
export function getReflectionSnapshot(options?: ReflectionSnapshotOptions): ReflectionSnapshot;
