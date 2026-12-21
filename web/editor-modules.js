// Bundled offline. Resolve author imports by their declared name and exact version.
import manifold from '../packages/manifold/package.json' with { type: 'json' };
import web from './package.json' with { type: 'json' };

const v = manifold.version;
const mod = (load) => ({ version: v, load });
const panel = mod(() => import('@shamanicarts/manifold/ui/control-panel'));
const diegetic = mod(() => import('@shamanicarts/manifold/ui/diegetic'));
const kit = mod(() => import('@shamanicarts/manifold/ui'));
const theme = mod(() => import('@shamanicarts/manifold/ui/theme'));
const widgets = mod(() => import('@shamanicarts/manifold/ui/widgets'));
const slider = mod(() => import('@shamanicarts/manifold/ui/slider'));
const dropdown = mod(() => import('@shamanicarts/manifold/ui/dropdown'));
const dspWidgets = mod(() => import('@shamanicarts/manifold/ui/dsp-widgets'));
const analysisWidgets = mod(() => import('@shamanicarts/manifold/ui/analysis-widgets'));
const mixingWidgets = mod(() => import('@shamanicarts/manifold/ui/mixing-widgets'));
const synthWidgets = mod(() => import('@shamanicarts/manifold/ui/synth-widgets'));
const workflowWidgets = mod(() => import('@shamanicarts/manifold/ui/workflow-widgets'));
const samplerWidgets = mod(() => import('@shamanicarts/manifold/ui/sampler-widgets'));
const scopeWidgets = mod(() => import('@shamanicarts/manifold/ui/scope-widgets'));
const generativeWidgets = mod(() => import('@shamanicarts/manifold/ui/generative-widgets'));
const dawWidgets = mod(() => import('@shamanicarts/manifold/ui/daw-widgets'));
const chordPads = mod(() => import('@shamanicarts/manifold/ui/chord-pads'));
const grid = mod(() => import('@shamanicarts/manifold/ui/grid'));
const rack = mod(() => import('@shamanicarts/manifold/ui/rack'));
const bind = mod(() => import('@shamanicarts/manifold/ui/bind'));
const compositionView = mod(() => import('@shamanicarts/manifold/ui/composition-view'));
const styles = mod(() => import('@shamanicarts/manifold/ui/styles'));
const icons = mod(() => import('@shamanicarts/manifold/ui/icons'));
const a11y = mod(() => import('@shamanicarts/manifold/ui/a11y'));

export const editorModules = {
  three: { version: web.dependencies.three, load: () => import('three') },
  // Canonical unified @shamanicarts/manifold/ui* specifiers
  '@shamanicarts/manifold/ui': kit,
  '@shamanicarts/manifold/ui/control-panel': panel,
  '@shamanicarts/manifold/ui/diegetic': diegetic,
  '@shamanicarts/manifold/ui/theme': theme,
  '@shamanicarts/manifold/ui/widgets': widgets,
  '@shamanicarts/manifold/ui/slider': slider,
  '@shamanicarts/manifold/ui/dropdown': dropdown,
  '@shamanicarts/manifold/ui/dsp-widgets': dspWidgets,
  '@shamanicarts/manifold/ui/analysis-widgets': analysisWidgets,
  '@shamanicarts/manifold/ui/mixing-widgets': mixingWidgets,
  '@shamanicarts/manifold/ui/synth-widgets': synthWidgets,
  '@shamanicarts/manifold/ui/workflow-widgets': workflowWidgets,
  '@shamanicarts/manifold/ui/sampler-widgets': samplerWidgets,
  '@shamanicarts/manifold/ui/scope-widgets': scopeWidgets,
  '@shamanicarts/manifold/ui/generative-widgets': generativeWidgets,
  '@shamanicarts/manifold/ui/daw-widgets': dawWidgets,
  '@shamanicarts/manifold/ui/chord-pads': chordPads,
  '@shamanicarts/manifold/ui/grid': grid,
  '@shamanicarts/manifold/ui/rack': rack,
  '@shamanicarts/manifold/ui/bind': bind,
  '@shamanicarts/manifold/ui/composition-view': compositionView,
  '@shamanicarts/manifold/ui/styles': styles,
  '@shamanicarts/manifold/ui/icons': icons,
  '@shamanicarts/manifold/ui/a11y': a11y,
  // Backwards-compatible aliases for legacy webView faces
  '@manifold/ui-web': kit,
  '@shamanicarts/manifold-ui-web': kit,
  '@manifold/ui-web/control-panel': panel,
  '@shamanicarts/manifold-ui-web/control-panel': panel,
  '@manifold/ui-web/diegetic': diegetic,
  '@shamanicarts/manifold-ui-web/diegetic': diegetic,
  '@shamanicarts/manifold-ui-web/theme': theme,
  '@shamanicarts/manifold-ui-web/widgets': widgets,
  '@shamanicarts/manifold-ui-web/slider': slider,
  '@shamanicarts/manifold-ui-web/dropdown': dropdown,
  '@shamanicarts/manifold-ui-web/dsp-widgets': dspWidgets,
  '@shamanicarts/manifold-ui-web/analysis-widgets': analysisWidgets,
  '@shamanicarts/manifold-ui-web/mixing-widgets': mixingWidgets,
  '@shamanicarts/manifold-ui-web/synth-widgets': synthWidgets,
  '@shamanicarts/manifold-ui-web/workflow-widgets': workflowWidgets,
  '@shamanicarts/manifold-ui-web/sampler-widgets': samplerWidgets,
  '@shamanicarts/manifold-ui-web/scope-widgets': scopeWidgets,
  '@shamanicarts/manifold-ui-web/generative-widgets': generativeWidgets,
  '@shamanicarts/manifold-ui-web/daw-widgets': dawWidgets,
  '@shamanicarts/manifold-ui-web/chord-pads': chordPads,
  '@shamanicarts/manifold-ui-web/grid': grid,
  '@shamanicarts/manifold-ui-web/rack': rack,
  '@shamanicarts/manifold-ui-web/bind': bind,
  '@shamanicarts/manifold-ui-web/composition-view': compositionView,
};
