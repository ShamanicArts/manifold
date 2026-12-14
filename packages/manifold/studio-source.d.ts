export function readStudioParameters(source: string): { definition: unknown; values: unknown[] };
export function exposeStudioParameter(source: string, definition: Record<string, unknown>): string;
export function editStudioLayout(
  source: string,
  layout: Record<string, unknown>[],
  command: Record<string, unknown>,
): string;
