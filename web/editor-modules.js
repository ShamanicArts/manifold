// Bundled offline. Resolve author imports by their declared name and exact version.
import manifold from '../packages/manifold/package.json' with { type: 'json' };
import web from './package.json' with { type: 'json' };

const v = manifold.version;
const mod = (load) => ({ version: v, load });
const panel = mod(() => import('@shamanicarts/manifold/ui/control-panel'));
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
const looperWidgets = mod(() => import('@shamanicarts/manifold/ui/looper-widgets'));
const chordPads = mod(() => import('@shamanicarts/manifold/ui/chord-pads'));
const grid = mod(() => import('@shamanicarts/manifold/ui/grid'));
const rack = mod(() => import('@shamanicarts/manifold/ui/rack'));
const bind = mod(() => import('@shamanicarts/manifold/ui/bind'));
const styles = mod(() => import('@shamanicarts/manifold/ui/styles'));
const icons = mod(() => import('@shamanicarts/manifold/ui/icons'));
const a11y = mod(() => import('@shamanicarts/manifold/ui/a11y'));
const contextMenu = mod(() => import('@shamanicarts/manifold/ui/context-menu'));
const pieDial = mod(() => import('@shamanicarts/manifold/ui/pie-dial'));
const modSession = mod(() => import('@shamanicarts/manifold/ui/mod-session'));
const pieModOverlay = mod(() => import('@shamanicarts/manifold/ui/pie-mod-overlay'));
const controlStyles = mod(() => import('@shamanicarts/manifold/ui/control-styles'));
const valueControls = mod(() => import('@shamanicarts/manifold/ui/value-controls'));
const overlays = mod(() => import('@shamanicarts/manifold/ui/overlays'));
const layoutPrimitives = mod(() => import('@shamanicarts/manifold/ui/layout-primitives'));

export const editorModules = {
  three: { version: web.dependencies.three, load: () => import('three') },
  // Canonical unified @shamanicarts/manifold/ui* specifiers
  '@shamanicarts/manifold/ui': kit,
  '@shamanicarts/manifold/ui/control-panel': panel,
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
  '@shamanicarts/manifold/ui/looper': looperWidgets,
  '@shamanicarts/manifold/ui/looper-widgets': looperWidgets,
  '@shamanicarts/manifold/ui/chord-pads': chordPads,
  '@shamanicarts/manifold/ui/grid': grid,
  '@shamanicarts/manifold/ui/rack': rack,
  '@shamanicarts/manifold/ui/bind': bind,
  '@shamanicarts/manifold/ui/styles': styles,
  '@shamanicarts/manifold/ui/icons': icons,
  '@shamanicarts/manifold/ui/a11y': a11y,
  '@shamanicarts/manifold/ui/context-menu': contextMenu,
  '@shamanicarts/manifold/ui/pie-dial': pieDial,
  '@shamanicarts/manifold/ui/mod-session': modSession,
  '@shamanicarts/manifold/ui/pie-mod-overlay': pieModOverlay,
  '@shamanicarts/manifold/ui/control-styles': controlStyles,
  '@shamanicarts/manifold/ui/value-controls': valueControls,
  '@shamanicarts/manifold/ui/overlays': overlays,
  '@shamanicarts/manifold/ui/layout-primitives': layoutPrimitives,
};
