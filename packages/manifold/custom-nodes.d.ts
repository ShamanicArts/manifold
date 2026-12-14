import type { ParameterDescription } from './graph-workspace.js';

export interface CustomPortSpec {
  readonly name: string;
  readonly signal: 'audio' | 'control' | 'midi';
}

export interface CustomParamSpec extends ParameterDescription {
  readonly name: string;
  readonly unit: string;
}

export interface CustomNodeSpec {
  readonly schemaVersion: 1;
  readonly typeId: string;
  readonly displayName: string;
  readonly version: string;
  readonly inputs: readonly CustomPortSpec[];
  readonly outputs: readonly CustomPortSpec[];
  readonly parameters: readonly CustomParamSpec[];
}

export interface CustomNodeManifest {
  readonly schemaVersion: 1;
  readonly nodes: readonly CustomNodeSpec[];
}

export type CustomNodeConfig = Readonly<Record<string, number>>;
declare const registered: unique symbol;
export type CustomTypeId = string & { readonly [registered]: true };
export interface CustomNodeDefinition<S extends CustomNodeSpec = CustomNodeSpec> {
  readonly type: S['typeId'] & CustomTypeId;
  readonly label: string;
  readonly category: string;
  readonly description: string;
  readonly customSpec: S;
  readonly inputs: readonly (CustomPortSpec & { readonly parameter?: number })[];
  readonly outputs: S['outputs'];
  readonly parameters: S['parameters'];
}

/** Register immutable authoring metadata. The prepared host supplies the matching DSP factory. */
export function defineCustomNode<const S extends CustomNodeSpec>(spec: S): CustomNodeDefinition<S>;
export const registerCustomNode: typeof defineCustomNode;
export function getCustomNode(typeId: string): CustomNodeDefinition | undefined;
export function listCustomNodes(): readonly CustomNodeDefinition[];
export function registerCustomManifest(
  manifest: CustomNodeManifest,
): readonly CustomNodeDefinition[];
