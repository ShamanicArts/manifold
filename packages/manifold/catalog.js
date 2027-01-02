// @ts-self-types="./catalog.d.ts"
// Public @shamanicarts/manifold/catalog entrypoint: combines the Rust-generated
// numeric port/parameter contract (catalog.generated.js) with JS display names
// and discrete choice labels from WORKSPACE_TYPES so PORT_CATALOG and
// `manifold lint` agree on every discrete choice parameter (e.g. reverb.freeze,
// shimmer.freeze).
import { PORT_CATALOG as RAW_PORT_CATALOG } from './catalog.generated.js';
import { WORKSPACE_TYPES } from './workspace-types.js';

export const PORT_CATALOG = Object.freeze(
  Object.fromEntries(
    Object.entries(RAW_PORT_CATALOG).map(([id, spec]) => {
      const wsParams = new Map((WORKSPACE_TYPES[id]?.parameters ?? []).map((p) => [p.id, p]));
      const parameters = Object.freeze(
        spec.parameters.map((param) => {
          const ws = wsParams.get(param.id);
          if (!ws) return param;
          return Object.freeze({
            ...param,
            name: ws.name,
            label: ws.label,
            ...(ws.unit ? { unit: ws.unit } : {}),
            ...(ws.description ? { description: ws.description } : {}),
            ...(ws.choices ? { choices: Object.freeze([...ws.choices]) } : {}),
            ...(ws.choiceValues ? { choiceValues: Object.freeze([...ws.choiceValues]) } : {}),
          });
        }),
      );
      return [id, Object.freeze({ ...spec, parameters })];
    }),
  ),
);
