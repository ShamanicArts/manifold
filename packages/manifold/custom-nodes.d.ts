import type { ParameterDescription } from './graph-workspace.js';

/** Contract specification for Custom Port. */
export interface CustomPortSpec {
  readonly name: string;
  readonly signal: 'audio' | 'control' | 'midi';
}

/** Contract specification for Custom Param. */
export interface CustomParamSpec extends ParameterDescription {
  readonly name: string;
  readonly unit: string;
}

/** Contract specification for Custom Node. */
export interface CustomNodeSpec {
  readonly schemaVersion: 1;
  readonly typeId: string;
  readonly displayName: string;
  readonly version: string;
  readonly inputs: readonly CustomPortSpec[];
  readonly outputs: readonly CustomPortSpec[];
  readonly parameters: readonly CustomParamSpec[];
}

/** Type definition for Manifold custom node manifest. */
export interface CustomNodeManifest {
  readonly schemaVersion: 1;
  readonly nodes: readonly CustomNodeSpec[];
}

/** Configuration options for Custom Node. */
export type CustomNodeConfig = Readonly<Record<string, number>>;
declare const registered: unique symbol;
/** Type definition for Manifold custom type id. */
export type CustomTypeId = string & { readonly [registered]: true };
/** Contract specification for Custom Node. */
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
/** Exported Manifold binding `registerCustomNode` (register custom node). */
export const registerCustomNode: typeof defineCustomNode;
/** Read Custom Node from Manifold. */
export function getCustomNode(typeId: string): CustomNodeDefinition | undefined;
/** List available Custom Nodes. */
export function listCustomNodes(): readonly CustomNodeDefinition[];
/** Register Custom Manifest with Manifold. */
export function registerCustomManifest(
  manifest: CustomNodeManifest,
): readonly CustomNodeDefinition[];
