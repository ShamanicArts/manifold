// Bundled offline. Resolve author imports by their declared name and exact version.
import ui from '../packages/manifold-ui-web/package.json' with { type: 'json' };
import web from './package.json' with { type: 'json' };

const v = ui.version;
const mod = (load) => ({ version: v, load });
const panel = mod(() => import('@shamanicarts/manifold-ui-web/control-panel'));
const diegetic = mod(() => import('@shamanicarts/manifold-ui-web/diegetic'));
const kit = mod(() => import('@shamanicarts/manifold-ui-web'));

export const editorModules = {
  three: { version: web.dependencies.three, load: () => import('three') },
  '@manifold/ui-web': kit,
  '@shamanicarts/manifold-ui-web': kit,
  '@manifold/ui-web/control-panel': panel,
  '@shamanicarts/manifold-ui-web/control-panel': panel,
  '@manifold/ui-web/diegetic': diegetic,
  '@shamanicarts/manifold-ui-web/diegetic': diegetic,
  '@shamanicarts/manifold-ui-web/theme': mod(() => import('@shamanicarts/manifold-ui-web/theme')),
  '@shamanicarts/manifold-ui-web/widgets': mod(() => import('@shamanicarts/manifold-ui-web/widgets')),
  '@shamanicarts/manifold-ui-web/slider': mod(() => import('@shamanicarts/manifold-ui-web/slider')),
  '@shamanicarts/manifold-ui-web/dropdown': mod(() =>
    import('@shamanicarts/manifold-ui-web/dropdown'),
  ),
  '@shamanicarts/manifold-ui-web/dsp-widgets': mod(() =>
    import('@shamanicarts/manifold-ui-web/dsp-widgets'),
  ),
  '@shamanicarts/manifold-ui-web/analysis-widgets': mod(() =>
    import('@shamanicarts/manifold-ui-web/analysis-widgets'),
  ),
  '@shamanicarts/manifold-ui-web/mixing-widgets': mod(() =>
    import('@shamanicarts/manifold-ui-web/mixing-widgets'),
  ),
  '@shamanicarts/manifold-ui-web/synth-widgets': mod(() =>
    import('@shamanicarts/manifold-ui-web/synth-widgets'),
  ),
  '@shamanicarts/manifold-ui-web/workflow-widgets': mod(() =>
    import('@shamanicarts/manifold-ui-web/workflow-widgets'),
  ),
  '@shamanicarts/manifold-ui-web/sampler-widgets': mod(() =>
    import('@shamanicarts/manifold-ui-web/sampler-widgets'),
  ),
  '@shamanicarts/manifold-ui-web/scope-widgets': mod(() =>
    import('@shamanicarts/manifold-ui-web/scope-widgets'),
  ),
  '@shamanicarts/manifold-ui-web/generative-widgets': mod(() =>
    import('@shamanicarts/manifold-ui-web/generative-widgets'),
  ),
  '@shamanicarts/manifold-ui-web/daw-widgets': mod(() =>
    import('@shamanicarts/manifold-ui-web/daw-widgets'),
  ),
  '@shamanicarts/manifold-ui-web/chord-pads': mod(() =>
    import('@shamanicarts/manifold-ui-web/chord-pads'),
  ),
  '@shamanicarts/manifold-ui-web/grid': mod(() => import('@shamanicarts/manifold-ui-web/grid')),
  '@shamanicarts/manifold-ui-web/rack': mod(() => import('@shamanicarts/manifold-ui-web/rack')),
  '@shamanicarts/manifold-ui-web/bind': mod(() => import('@shamanicarts/manifold-ui-web/bind')),
  '@shamanicarts/manifold-ui-web/composition-view': mod(() =>
    import('@shamanicarts/manifold-ui-web/composition-view'),
  ),
};
