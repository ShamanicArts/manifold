// The device-facing kit. Composition and custom-view hosts have their own entry points.
export { mountProjectView, mountDeviceView } from './project-view.js';
export { mountCompactSlider } from './compact-slider.js';
export { mountControlPanel } from './control-panel.js';
export {
  MANIFOLD_PALETTE,
  mountDropdown,
  mountToggle,
  mountSegmented,
  mountNumberBox,
  mountButton,
  mountKnob,
  mountXYPad,
  mountMeter,
  mountSettingsPanel,
} from './widgets.js';
