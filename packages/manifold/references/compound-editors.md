# Envelope points and patch cables without dragging

Give each browser widget a separate HTML container in `editor`. Keep that
container outside the canvas element. The same editor works with a keyboard,
a touch screen, or a pointer. Omitting it keeps the canvas-only layout.

```js
import { mountMseg, mountPatchbay } from '@shamanicarts/manifold/ui';

const shape = mountMseg(document.querySelector('#curve'), {
  editor: document.querySelector('#points'),
  points: [{ x: 0, y: 0 }, { x: 0.25, y: 1 }, { x: 1, y: 0 }],
  onChange(points) {
    saveEnvelope(points, shape.toResourceData());
  },
});
const patch = mountPatchbay(document.querySelector('#cables'), {
  editor: document.querySelector('#routing'),
  jacks: [
    { id: 'env', label: 'Envelope', signal: 'cv', direction: 'out' },
    { id: 'lfo', label: 'LFO', signal: 'cv', direction: 'out' },
    { id: 'pitch', label: 'Pitch', signal: 'cv', direction: 'in' },
  ],
  connections: [],
  onChange(cables) { saveRouting(cables); },
});
```

Implement `saveEnvelope` and `saveRouting` in the host. Each successful panel
action sends one copied state to `onChange`. Store it as a single undo step.
Restore host state with `setPoints` or `setConnections` without another change
callback. Validate signal compatibility in your routing code. These widgets
edit the visual model and leave graph mutation to the host.

## Edit a point

Select a point. Enter a time and level from 0 to 1 and an incoming curve
from −1 to 1. Press Enter or choose **Apply point** to commit together.
Escape discards the draft. Selecting a different point also discards it.
The first and last time positions are fixed. The first point has no incoming
segment. Edited times honor grid snapping and must stay at least 0.015 away
from adjacent points. Invalid edits leave the whole envelope unchanged.

**Add point** inserts between the selected point and its successor, or in
the last segment when the final point is selected. Choose **Remove point**
for an interior breakpoint. There is room for 16 points. The generated
resource uses the engine's outgoing curve convention.

## Patch one input

Choose a source and destination, then **Connect**. The status line names
the current source before **Replace cable** changes an occupied input.
**Disconnect input** clears only the selected destination. Other destinations
fed by the same output stay connected.

Call `shape.destroy()` and `patch.destroy()` when unmounting. Each widget
removes its own editor controls and listeners. Existing container content
stays in place. Style the panel under `.mf-widget-editor`.
