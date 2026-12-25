# Host-side OSC timing

Use a running Manifold service bridge. The host owns the socket and its clock.
A Device can declare a network handler with `defineNetwork`. The live Device
evaluator exposes only that declaration.

```js
import { HostServices } from '@shamanicarts/manifold/host-services';

const host = new HostServices();
const input = await host.bindOsc('127.0.0.1:0', { latePolicy: 'dispatch' });
const timeTag = { seconds: 0, fractional: 1 };
await host.sendOscBundle(input.id, input.address, timeTag, [
  { path: '/tone', args: [330] },
  { path: '/gate', args: [true] },
]);
const batch = await host.poll();
```

Keep polling on the control worker. Use `await host.close()` when done.
The immediate tag above can be replaced by two unsigned 32-bit NTP words.
For example, a quarter second after a whole second uses `fractional: 1073741824`.
Use the same wall-time reference on sender and receiver. The worker anchors its
clock when the session starts and uses monotonic elapsed time thereafter.

- The worker accepts deadlines up to 60 seconds ahead. At most 128 messages
  can wait, with up to 64 messages and eight levels per datagram.
- Choose `latePolicy: 'drop'` to discard groups already late on receipt. The
  default dispatches them on the current poll. Watch `batch.dropped`.
- Equal-timetag messages arrive together in wire order as ordinary `osc`
  events. Check `event.bundle` for `id`, `index`, `count`, `seconds`,
  `fractional` and `late`. Nested immediate bundles inherit the parent time.
- Worker polls control dispatch timing. Separate graph requests may become
  audible at different times. To apply a chord as one action, combine its
  complete group into one host request before sending it to DSP.
- Closing a socket cancels its outstanding deadlines.
