/**
 * Batteries-included Manifold House UI kit: 28 themes, accessible ARIA controls, studio scopes, synth/DAW widgets, and `mountDeviceView`.
 * @module
 */

export { mountProjectView, mountDeviceView } from './project-view.js';
export { mountCompactSlider } from './compact-slider.js';
export type {
  SliderSpec,
  CompactSliderSpec,
  CompactSliderHandle,
  ModulationInput,
  StereoModulationInput,
  ModulationColourOption,
} from './compact-slider.js';
export { mountControlPanel, placeProjectedPanel } from './control-panel.js';
export { mountFilterResponse } from './filter.js';
export { mountKeyboard } from './keyboard.js';
export type { KeyboardScaleMode, KeyboardComponentSpec, KeyboardHandle } from './keyboard.js';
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
export type {
  ThemeCategory,
  ThemeId,
  PalettePair,
  ThemeSurfaces,
  ThemeInk,
  SurfaceKind,
  ResolvedSurfaceInk,
  ResolvedScopeAccent,
  CanvasTagOptions,
  CanvasTagRect,
  ThemeRadii,
  ThemeSpacing,
  ThemeRenderers,
  ManifoldTheme,
  ThemeOverrides,
} from './theme.js';
export {
  KNOB_SIZES,
  registerControlStyle,
  getSvgControlStyle,
  getControlStyle,
  listControlStyles,
} from './control-styles.js';
export type {
  SurfaceInk,
  ScopeAccent,
  KnobSizeToken,
  KnobVariant,
  KnobRing2Spec,
  NormalizedKnobRing2,
  ControlTypography,
  KnobDrawState,
  ControlStyleDrawFn,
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
export type {
  DropdownOption,
  DropdownSpec,
  DropdownHandle,
  ToggleSpec,
  ToggleHandle,
  SegmentedSpec,
  SegmentedHandle,
  RadioSpec,
  RadioHandle,
  NumberBoxSpec,
  NumberBoxHandle,
  ButtonSpec,
  ButtonHandle,
  KnobSpec,
  KnobHandle,
  XYPadSpec,
  XYPadHandle,
  MeterSpec,
  MeterHandle,
  SettingsPanelItem,
  SettingsPanelSpec,
  SettingsPanelHandle,
  TabSpec,
  TabsSpec,
  TabsHandle,
} from './widgets.js';
export {
  mountAdsr,
  mountEq,
  mountLfo,
  mountCurve,
  mountPadGrid,
  mountStepGrid,
} from './dsp-widgets.js';
export type {
  AdsrSpec,
  AdsrHandle,
  EqBand,
  EqSpec,
  EqHandle,
  LfoSpec,
  LfoHandle,
  CurveSpec,
  CurveHandle,
  PadCellState,
  PadGridSpec,
  PadGridHandle,
  StepGridSpec,
  StepGridHandle,
} from './dsp-widgets.js';
export {
  selectNonCollidingTicks,
  mountSpectrum,
  mountVectorscope,
  mountDynamicsHistory,
} from './analysis-widgets.js';
export type {
  SpectrumMode,
  SpectrumRole,
  AxisTickCandidate,
  AxisTickBounds,
  SpectrumPeakLabelsOptions,
  SpectrumSpec,
  SpectrumHandle,
  VectorscopeSpec,
  VectorscopeHandle,
  DynamicsHistorySpec,
  DynamicsFrame,
  DynamicsHistoryHandle,
} from './analysis-widgets.js';
export { dbToFaderNorm, faderNormToDb, mountFader, mountSpatialPanner } from './mixing-widgets.js';
export type {
  FaderSpec,
  FaderHandle,
  SpatialSource,
  SpatialPannerSpec,
  SpatialPannerHandle,
} from './mixing-widgets.js';
export {
  mountModMatrix,
  mountMseg,
  mountWavetableView,
  mountGranularView,
} from './synth-widgets.js';
export type {
  ModRouteRow,
  ModMatrixSpec,
  ModMatrixHandle,
  MsegPoint,
  MsegSpec,
  MsegHandle,
  WavetableViewSpec,
  WavetableViewHandle,
  GrainMarker,
  GranularViewSpec,
  GranularViewHandle,
} from './synth-widgets.js';
export {
  mountPianoRoll,
  mountPatchbay,
  mountPresetBar,
  mountThemeSwitcher,
} from './workflow-widgets.js';
export type {
  PianoRollNote,
  PianoRollSpec,
  PianoRollHandle,
  PatchbayJack,
  PatchbayConnection,
  PatchbaySpec,
  PatchbayHandle,
  PresetItem,
  PresetBarSpec,
  PresetBarHandle,
  ThemeSwitcherEntry,
  ThemeSwitcherSpec,
  ThemeSwitcherHandle,
} from './workflow-widgets.js';
export { mountSampleSlicer, mountKeyzoneMap, mountDrumRack } from './sampler-widgets.js';
export type {
  SampleSlicerSpec,
  SampleSlicerHandle,
  KeyzoneItem,
  KeyzoneMapSpec,
  KeyzoneMapHandle,
  DrumPadSpec,
  DrumRackSpec,
  DrumRackHandle,
} from './sampler-widgets.js';
export { mountOscilloscope, mountLoudnessMeter, mountTransferPlot } from './scope-widgets.js';
export type {
  OscilloscopeSpec,
  OscilloscopeHandle,
  LoudnessMeterSpec,
  LoudnessMeterHandle,
  TransferPlotSpec,
  TransferPlotHandle,
} from './scope-widgets.js';
export {
  computeEuclidean,
  mountHarmonicEditor,
  mountEuclidean,
  mountHarmonicGrid,
  mountChainRack,
} from './generative-widgets.js';
export type {
  HarmonicEditorSpec,
  HarmonicEditorHandle,
  EuclideanRingSpec,
  EuclideanSpec,
  EuclideanHandle,
  HarmonicGridSpec,
  HarmonicGridHandle,
  ChainModuleSpec,
  ChainRackSpec,
  ChainRackHandle,
} from './generative-widgets.js';
export { createBindings } from './bind.js';
export type { BindablePlayer, CreateBindingsOptions, PlayerBindings } from './bind.js';
export { resolvePushLayout, canPlaceStrict, mountGridSurface } from './grid.js';
export type {
  GridPackingMode,
  GridTileRect,
  GridTileSpec,
  GridSurfaceSpec,
  GridSurfaceHandle,
} from './grid.js';
export { mountRack } from './rack.js';
export type { RackHostSpec, RackHostHandle } from './rack.js';
export {
  mountTransportBar,
  mountTimeline,
  mountAutomationCurve,
  mountClipLauncher,
  mountChannelStrip,
  mountBrowser,
} from './daw-widgets.js';
export type {
  TransportBarSpec,
  TransportBarHandle,
  TimelineMarker,
  TimelineClip,
  TimelineTrack,
  TimelineSpec,
  TimelineHandle,
  AutomationPoint,
  AutomationCurveSpec,
  AutomationCurveHandle,
  LauncherClip,
  LauncherScene,
  ClipLauncherSpec,
  ClipLauncherHandle,
  ChannelStripSpec,
  ChannelStripHandle,
  BrowserItem,
  BrowserSpec,
  BrowserHandle,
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
export type {
  ScaleDefinition,
  ScaleKey,
  ChordSetKey,
  ChordPadDescriptor,
  ChordPadsSpec,
  ChordPadsHandle,
  PerformanceDeckSpec,
  PerformanceDeckHandle,
} from './chord-pads.js';
export { buildAuditionBuffer, mountAuditionBar } from './audition-bar.js';
export type {
  AuditionSourceKind,
  AuditionMidiEvent,
  AuditionBarOptions,
  AuditionBarHandle,
} from './audition-bar.js';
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
export type { WheelMode, WheelControllerOptions, SmartUnitParseOptions } from './wheel-control.js';
export type { ContinuousDragHandlers } from './touch-drag.js';
export { ICON_PATHS, listIcons, iconSvg, createIcon, drawIcon } from './icons.js';
export type { IconName, IconOptions } from './icons.js';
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
export type { AnnouncerHandle, FocusModality } from './a11y.js';
export { openContextMenu, attachContextMenu, closeContextMenu } from './context-menu.js';
export type {
  ContextMenuHandle,
  ContextMenuSectionItem,
  ContextMenuSeparatorItem,
  ContextMenuActionItem,
  ContextMenuToggleItem,
  ContextMenuChip,
  ContextMenuChipsItem,
  ContextMenuInlineAction,
  ContextMenuSliderItem,
  ContextMenuItem,
  ContextMenuSpec,
  AttachContextMenuOptions,
} from './context-menu.js';
export { mountPieDial } from './pie-dial.js';
export type { PieDialChangeMeta, PieDialSpec, PieDialHandle } from './pie-dial.js';
export { createModulationSession } from './mod-session.js';
export type {
  ModulationSourceDescriptor,
  ModulationTargetDescriptor,
  ModulationRouteDescriptor,
  ModulationPreviewPayload,
  ModulationActivePreview,
  ModulationSessionAdapter,
  ModulationSessionOptions,
  AttachModSourceOptions,
  ModulationDragState,
  ModulationScrubbingRoute,
  ModulationSessionSnapshot,
  ModulationTargetEntry,
  ModulationSession,
} from './mod-session.js';
export { attachPieModOverlay } from './pie-mod-overlay.js';
export type {
  ModulatableControlHandle,
  PieModOverlayOptions,
  OverlayMenuCoords,
  PieModOverlayHandle,
} from './pie-mod-overlay.js';
export { mountValueCell, mountStepSelector, mountReadoutField } from './value-controls.js';
export type {
  ParameterGestureEndInfo,
  ParameterGestureAdapter,
  ValueControlModRangeOption,
  NumericControlBaseSpec,
  ModulationTargetControlSpec,
  ValueCellSpec,
  ValueCellHandle,
  StepSelectorChoiceObject,
  StepSelectorChoice,
  NormalizedStepSelectorChoice,
  StepSelectorSpec,
  StepSelectorHandle,
  ReadoutFieldSecondarySpec,
  ReadoutFieldSpec,
  ReadoutFieldHandle,
} from './value-controls.js';
export {
  openPopover,
  mountFloatingPanel,
  openPageOverlay,
  mountCategoryPicker,
} from './overlays.js';
export type {
  PopoverPlacement,
  PopoverPointAnchor,
  PopoverDismissOptions,
  PopoverHandle,
  OverlayContent,
  PopoverOptions,
  FloatingPanelAnchor,
  FloatingPanelShape,
  FloatingPanelMaterial,
  FloatingPanelTab,
  FloatingPanelOptions,
  FloatingPanelHandle,
  PageOverlayDismissOptions,
  PageOverlayOptions,
  PageOverlayHandle,
  CategoryPickerItem,
  CategoryPickerGroup,
  CategoryPickerOptions,
  CategoryPickerHandle,
} from './overlays.js';
export { mountSpineSection, mountTabRail, mountScrollRegion } from './layout-primitives.js';
export type {
  LayoutPalette,
  LayoutSlotContent,
  SpineSectionOptions,
  SpineSectionHandle,
  TabRailIndicatorRect,
  TabRailItem,
  TabRailOptions,
  TabRailHandle,
  ScrollRegionOptions,
  ScrollRegionFadeState,
  ScrollRegionHandle,
} from './layout-primitives.js';
export {
  createCanvasBuilder,
  renderManifoldCanvas,
  mountManifoldCanvas,
  resolveCanvasColor,
} from './manifold-canvas.js';
export type {
  CanvasColorToken,
  CanvasPathCmd,
  CanvasCommand,
  CanvasPathBuilder,
  CanvasBuilder,
  CanvasCommandSource,
  RenderManifoldCanvasOptions,
  CanvasPointerInfo,
  ManifoldCanvasSpec,
  ManifoldCanvasHandle,
} from './manifold-canvas.js';
export {
  getGpuMode,
  setGpuMode,
  onGpuModeChange,
  detectGpuCapabilities,
  SHADER_PRESETS,
  mountShaderSurface,
} from './shader-surface.js';
export type {
  GpuMode,
  ShaderBackend,
  GpuCapabilities,
  ShaderAudioFrame,
  ShaderThemeUniforms,
  ShaderFrameContext,
  ShaderSurfaceSpec,
  ShaderSurfaceHandle,
} from './shader-surface.js';
export { MANIFOLD_UI_CSS_URL, PROJECT_VIEW_CSS_URL, injectManifoldStyles } from './styles.js';
export interface WidgetCatalogEntry {
  readonly id: string;
  readonly mount: string;
  readonly kind: 'leaf' | 'parameter' | 'container' | 'composed' | 'shell' | 'browser-canvas';
  readonly category: string;
  readonly surfaceMethod: string | null;
  readonly description: string;
}
export declare const WIDGET_CATALOG: readonly WidgetCatalogEntry[];
export declare const PORTABLE_COMPONENT_TYPES: readonly string[];
export declare const UI_METRICS: Readonly<Record<string, number>>;
export declare const GROUP_PALETTES: readonly string[];
export declare const THEME_SPEC: Readonly<Record<string, unknown>>;
export type { InjectManifoldStylesOptions } from './styles.js';
export {
  MORPH_BANK_SLOT_OWNER,
  compileMorphBank,
  createMorphCompileContextFromSnapshot,
  preflightMorphBankRouteSlots,
  preflightExplicitMorphBankSlots,
  resolveMorphSiteIndex,
} from '../morph-compiler.js';
export type {
  CompiledMorphBank,
  MorphCompileContext,
  MorphCompileControlEntry,
} from '../morph-compiler.js';
