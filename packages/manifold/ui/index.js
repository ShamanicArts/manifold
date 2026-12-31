// @ts-self-types="./index.d.ts"
// The device-facing Manifold UI kit (zero acorn / bundler dependencies).
// Composition and custom-view hosts also have dedicated entry points.
export { mountProjectView, mountDeviceView } from './project-view.js';
export { mountCompactSlider } from './compact-slider.js';
export { mountControlPanel, placeProjectedPanel } from './control-panel.js';
export { mountFilterResponse } from './filter.js';
export { mountKeyboard } from './keyboard.js';
export {
  THEME_PRESETS,
  createTheme,
  registerTheme,
  listThemes,
  setDefaultTheme,
  applyTheme,
  resolveTheme,
  onThemeChange,
  writeCssTokens,
  resolveSurfaceInk,
  resolveScopeAccent,
  resolvePalettePair,
  drawCanvasTag,
  isLightColor,
  contrastInk,
} from './theme.js';
export {
  KNOB_SIZES,
  registerControlStyle,
  getSvgControlStyle,
  getControlStyle,
  listControlStyles,
} from './control-styles.js';
export {
  MANIFOLD_PALETTE,
  mountDropdown,
  mountToggle,
  mountSegmented,
  mountRadio,
  mountNumberBox,
  mountButton,
  mountKnob,
  mountXYPad,
  mountMeter,
  mountSettingsPanel,
  mountTabs,
} from './widgets.js';
export {
  mountAdsr,
  mountEq,
  mountLfo,
  mountCurve,
  mountPadGrid,
  mountStepGrid,
} from './dsp-widgets.js';
export {
  selectNonCollidingTicks,
  mountSpectrum,
  mountVectorscope,
  mountDynamicsHistory,
} from './analysis-widgets.js';
export { dbToFaderNorm, faderNormToDb, mountFader, mountSpatialPanner } from './mixing-widgets.js';
export {
  mountModMatrix,
  mountMseg,
  mountWavetableView,
  mountGranularView,
} from './synth-widgets.js';
export {
  mountPianoRoll,
  mountPatchbay,
  mountPresetBar,
  mountThemeSwitcher,
} from './workflow-widgets.js';
export { mountSampleSlicer, mountKeyzoneMap, mountDrumRack } from './sampler-widgets.js';
export { mountOscilloscope, mountLoudnessMeter, mountTransferPlot } from './scope-widgets.js';
export {
  computeEuclidean,
  mountHarmonicEditor,
  mountEuclidean,
  mountHarmonicGrid,
  mountChainRack,
} from './generative-widgets.js';
export { createBindings } from './bind.js';
export { resolvePushLayout, canPlaceStrict, mountGridSurface } from './grid.js';
export { mountRack } from './rack.js';
export {
  mountTransportBar,
  mountTimeline,
  mountAutomationCurve,
  mountClipLauncher,
  mountChannelStrip,
  mountBrowser,
} from './daw-widgets.js';
export {
  NOTE_NAMES,
  MUSIC_SCALES,
  CHORD_SETS,
  parseRootNote,
  buildScaleChordPads,
  mountChordPads,
  mountPerformanceDeck,
} from './chord-pads.js';
export { buildAuditionBuffer, mountAuditionBar } from './audition-bar.js';
export { enableTouchSurface, bindContinuousDrag } from './touch-drag.js';
export {
  WHEEL_GESTURE_IDLE_MS,
  WHEEL_NOTCH_PX,
  WHEEL_DISCRETE_DETENT_PX,
  wheelPrecisionScale,
  normalizeWheelPixels,
  createWheelController,
  parseSmartUnitValue,
} from './wheel-control.js';
export { ICON_PATHS, listIcons, iconSvg, createIcon, drawIcon } from './icons.js';
export {
  createAnnouncer,
  getSharedAnnouncer,
  bindDialogFocus,
  installFocusModalityTracker,
  getFocusModality,
  focusWithoutRing,
  blurAfterPointerActivation,
  blurUnrelatedActiveElement,
  prefersReducedMotion,
  onReducedMotionChange,
} from './a11y.js';
export { openContextMenu, attachContextMenu, closeContextMenu } from './context-menu.js';
export { mountPieDial } from './pie-dial.js';
export { createModulationSession } from './mod-session.js';
export { attachPieModOverlay } from './pie-mod-overlay.js';
export { mountValueCell, mountStepSelector, mountReadoutField } from './value-controls.js';
export {
  openPopover,
  mountFloatingPanel,
  openPageOverlay,
  mountCategoryPicker,
} from './overlays.js';
export { mountSpineSection, mountTabRail, mountScrollRegion } from './layout-primitives.js';
export {
  createCanvasBuilder,
  renderManifoldCanvas,
  mountManifoldCanvas,
  resolveCanvasColor,
} from './manifold-canvas.js';
export {
  getGpuMode,
  setGpuMode,
  onGpuModeChange,
  detectGpuCapabilities,
  SHADER_PRESETS,
  mountShaderSurface,
} from './shader-surface.js';
export { MANIFOLD_UI_CSS_URL, PROJECT_VIEW_CSS_URL, injectManifoldStyles } from './styles.js';
export {
  WIDGET_CATALOG,
  PORTABLE_COMPONENT_TYPES,
  UI_METRICS,
  GROUP_PALETTES,
  THEME_SPEC,
} from './ui-spec.generated.js';
export {
  MORPH_BANK_SLOT_OWNER,
  preflightMorphBankRouteSlots,
  preflightExplicitMorphBankSlots,
} from '../device-modulation.js';
export {
  compileMorphBank,
  createMorphCompileContextFromSnapshot,
  resolveMorphSiteIndex,
} from '../morph-compiler.js';
