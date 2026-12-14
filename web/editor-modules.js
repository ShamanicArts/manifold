// Bundled offline. Resolve author imports by their declared name and exact version.
import ui from '../packages/manifold-ui-web/package.json' with { type: 'json' };
import web from './package.json' with { type: 'json' };
const panel = {
  version: ui.version,
  load: () => import('@shamanicarts/manifold-ui-web/control-panel'),
};
const diegetic = {
  version: ui.version,
  load: () => import('@shamanicarts/manifold-ui-web/diegetic'),
};
export const editorModules = {
  three: { version: web.dependencies.three, load: () => import('three') },
  '@manifold/ui-web/control-panel': panel,
  '@shamanicarts/manifold-ui-web/control-panel': panel,
  '@manifold/ui-web/diegetic': diegetic,
  '@shamanicarts/manifold-ui-web/diegetic': diegetic,
};
