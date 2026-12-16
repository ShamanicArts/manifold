export interface NodePackDescriptor {
  readonly id: string;
  readonly url: URL;
  readonly types: Readonly<Record<string, string>>;
}

export const PACK_MANIFEST: Readonly<Record<string, NodePackDescriptor>>;
export function resolvePackTypeId(nodeType: string): string | null;
export function resolveRequiredPackUrls(
  graph: { readonly nodes?: readonly { readonly type: string }[] } | null | undefined,
): URL[];
export function resolveRequiredPackIds(
  graph:
    | { readonly nodes?: readonly { readonly type: string; readonly typeId?: string }[] }
    | null
    | undefined,
): string[] | null;
export const PACK_CONSTRUCTOR_ARGS: Readonly<Record<string, readonly string[]>>;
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
