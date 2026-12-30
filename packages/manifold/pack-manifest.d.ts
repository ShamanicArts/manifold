/**
 * Dynamic `manifold-node-v1` DSP pack manifest and dependency resolution helpers.
 * @module
 */

/** Contract specification for Node Pack. */
export interface NodePackDescriptor {
  readonly id: string;
  readonly url: URL;
  readonly types: Readonly<Record<string, string>>;
}

/** Constant `PACK_MANIFEST` defining pack manifest for Manifold. */
export const PACK_MANIFEST: Readonly<Record<string, NodePackDescriptor>>;
/** Resolve the official pack id (e.g. `'manifold-fx'`) owning `nodeType`, or `null` for core primitives. */
export function resolvePackId(nodeType: string): string | null;
/** Resolve Pack Type Id for a Manifold graph or package. */
export function resolvePackTypeId(nodeType: string): string | null;
/** Resolve Required Pack Urls for a Manifold graph or package. */
export function resolveRequiredPackUrls(
  graph: { readonly nodes?: readonly { readonly type: string }[] } | null | undefined,
): URL[];
/** Resolve Required Pack Ids for a Manifold graph or package. */
export function resolveRequiredPackIds(
  graph:
    | { readonly nodes?: readonly { readonly type: string; readonly typeId?: string }[] }
    | null
    | undefined,
): string[] | null;
/** Constant `PACK_CONSTRUCTOR_ARGS` defining pack constructor args for Manifold. */
export const PACK_CONSTRUCTOR_ARGS: Readonly<Record<string, readonly string[]>>;
/** Manifold helper function `packNodeConfig` (pack node config). */
export function packNodeConfig(
  node:
    | {
        readonly type: string;
        readonly a?: number;
        readonly b?: number;
        readonly config?: Record<string, number>;
      }
    | null
    | undefined,
): Record<string, number>;
