/**
 * Live `mountDeviceView` and `mountProjectView` presentation renderers matching Manifold native `egui` faces 1:1.
 * @module
 */

import type { LiveProjectRuntime, LiveRequest } from '../live-project.js';
import type { Device } from '../index.js';
import type { StartedDevice, StartedInstrument } from '../browser.js';
/** Mount a Manifold Project View widget into a DOM container. */
export function mountProjectView(
  element: HTMLElement,
  runtime: LiveProjectRuntime,
  options?: {
    request?: (command: LiveRequest) => Promise<unknown>;
    onError?: (error: Error) => void;
  },
): { paint(): void; destroy(): void };
import type { GpuMode } from './shader-surface.js';
/** Mount a started Device's live face: its present(ui, live) drawing, or its declared controls
 *  by group. Reads player.values, writes through player.setControl, follows player.onControl,
 *  and plays an instrument's keyboard through noteOn/noteOff. No LiveProjectRuntime needed. */
export function mountDeviceView(
  element: HTMLElement,
  device: Device<any, any>,
  player: StartedDevice | StartedInstrument,
  options?: { onError?: (error: Error) => void; theme?: string; gpu?: GpuMode },
): { update(): void; dispose(): void };
