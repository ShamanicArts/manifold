import type { LiveProjectRuntime, LiveRequest } from '@shamanicarts/manifold/live-project';
import type { Device } from '@shamanicarts/manifold';
import type { StartedDevice, StartedInstrument } from '@shamanicarts/manifold/browser';
export function mountProjectView(
  element: HTMLElement,
  runtime: LiveProjectRuntime,
  options?: {
    request?: (command: LiveRequest) => Promise<unknown>;
    onError?: (error: Error) => void;
  },
): { paint(): void; destroy(): void };
/** Mount a started Device's live face: its present(ui, live) drawing, or its declared controls
 *  by group. Reads player.values, writes through player.setControl, follows player.onControl,
 *  and plays an instrument's keyboard through noteOn/noteOff. No LiveProjectRuntime needed. */
export function mountDeviceView(
  element: HTMLElement,
  device: Device<any, any>,
  player: StartedDevice | StartedInstrument,
  options?: { onError?: (error: Error) => void },
): { update(): void; dispose(): void };
