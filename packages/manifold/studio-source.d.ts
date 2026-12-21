/** Read Studio Parameters from Manifold. */
export function readStudioParameters(source: string): { definition: unknown; values: unknown[] };
/** Manifold helper function `exposeStudioParameter` (expose studio parameter). */
export function exposeStudioParameter(source: string, definition: Record<string, unknown>): string;
/** Manifold helper function `editStudioLayout` (edit studio layout). */
export function editStudioLayout(
  source: string,
  layout: Record<string, unknown>[],
  command: Record<string, unknown>,
): string;
