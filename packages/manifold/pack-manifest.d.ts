export interface NodePackDescriptor {
  readonly id: string;
  readonly url: URL;
  readonly types: Readonly<Record<string, string>>;
}

export const PACK_MANIFEST: Readonly<Record<string, NodePackDescriptor>>;
export function resolvePackTypeId(nodeType: string): string | null;
export function resolveRequiredPackUrls(graph: { readonly nodes?: readonly { readonly type: string }[] } | null | undefined): URL[];
