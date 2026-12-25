# Manifold host networking

Native host services, separate from DSP and the audio callback. `ServiceHost`
uses a bounded worker queue; Rust UI/control callers use `submit` and poll its
receiver. `request` is the blocking convenience for bridge/CLI callers. Dropping
all handles releases that session's sockets, query clients and Link peer.

The native creator consumes the same editable `network` declaration and
`onNetwork(event, accepted)` mapping as the browser. Graph mutations and replies
wait for the ordinary runtime/audio acknowledgement. Network configuration is
saved in `liveAuthoring.network`; operating-system handles are never saved.

## Running the example

Start the local service bridge and web preview (`cargo run --release -p manifold-services -- 127.0.0.1:4180` and `npm --prefix web run preview -- --port 4174`), then run [`packages/manifold/examples/network-instrument.js`](../../packages/manifold/examples/network-instrument.js) with `manifold preview`.

Start audio, then Connect networking. Actual TCP, UDP, OSC and OSCQuery addresses
appear. Use `examples/network-controller.py` with the desired address to change
`/network/tone` or `/network/volume`. Edit the visible `onNetwork` mapping and Apply
while playing. Retained/egui show the same accepted targets. Enable Link to join a
real SDK session; Follow tempo changes the core LFO rate. Start/stop sync maps the
session's play state to a separate smoothed core gain gate, preserving Volume.

## Running independently

```sh
cargo run --release -p manifold-services -- 127.0.0.1:4180
npm --prefix web run preview -- --port 4174
```

The included Vite adapter proxies `/__manifold/services` to the local bridge. An
external application can provide its own HTTP route or transport:

```js
import { HostServices } from '@shamanicarts/manifold/host-services';

const network = new HostServices({ endpoint: '/my-service-bridge' });
const socket = await network.bindUdp('127.0.0.1:0');
await network.sendUdp(socket.id, '127.0.0.1:9000', new Uint8Array([1, 2, 3]));
const { events, dropped } = await network.poll();
await network.close();
```

`ProjectServices` attaches these services to a `LiveProjectRuntime` and supplies
JSON message framing, endpoint publication and accepted replies. It is portable
JS with a replaceable request transport; native PsychoScript creator projects use the
host's declaration/event adapter. Imperative PsychoScript socket calls are not yet
injected into its `host` object. The low-level byte API works independently of
JSON and OSC. TCP reads are stream chunks; UDP events preserve datagrams and peer
addresses. The example explicitly uses newline-framed JSON for TCP.

## Wire contract

POST `/__manifold/services` with `{session, command:{operation,...}}`. Replies are
`{result}` or `{error}`. An explicit `session.close` closes browser resources;
unresponsive browser sessions expire after 15 seconds. Native sessions follow
host lifetime. Up to 16 bridge sessions, 32 sockets/session, 16 KiB payloads,
128 pending events/session and 32 queued service jobs are supported. Event drops
and TCP write backpressure are visible. Addresses use IP:port, including bracketed
IPv6. Name resolution and encrypted raw socket transports are not implemented.

Operations: `capabilities`, `session.inspect`, `events.poll`, `udp.bind`,
`udp.send`, `tcp.listen`, `tcp.connect`, `tcp.write`, `socket.close`, `osc.bind`,
`osc.send`, `osc.sendBundle`, `endpoints.publish`, `oscQuery.start`, `oscQuery.stop`,
`link.configure` and `link.inspect`. Typed JS definitions describe their arguments.
TCP writes acknowledge queue admission, not remote receipt; example response
messages separately confirm accepted graph changes.

OSC messages use `rosc`. The worker accepts at most 64 messages and eight levels
per datagram. Equal-timetag messages within a datagram retain their wire order.
Each group reaches the poll queue together, or the worker drops the whole group
and increments `dropped` by its message count. The separate schedule holds at most
128 messages up to 60 seconds ahead. Inspect its depth with `session.inspect`
(`scheduledOsc`). Closing the input socket cancels its pending groups.

Use `osc.bind` with `latePolicy` set to `dispatch` (default) or `drop`. This applies
at receipt. The worker releases scheduled messages on the first poll at or after
the deadline, using the session's initial wall clock advanced by monotonic elapsed
time. Immediate tags inherit an enclosing deadline. An earlier explicit nested
deadline rejects the datagram. Use NTP seconds and fractional words to preserve
all bits across JSON. The tag `{ seconds: 0, fractional: 1 }` means immediate.
Each bundled `osc` event includes `bundle` with the effective words, group ID,
zero-based index, count and a late-at-receipt flag. Graph updates remain separate
requests. Audio-sample alignment requires the receiving host's own scheduler.

OSCQuery supplies HTTP trees, HOST_INFO,
attributes and binary OSC value notifications through WebSocket LISTEN/IGNORE;
PATH_CHANGED reports changes to the published endpoint set. Automatic mDNS
advertisement and legacy custom dynamic query handlers remain open.

Link uses `ablink`, an independent MIT implementation of the Link protocol, with
no GPL SDK dependency even in tests or examples. The integration test and
`link-peer` example run a second MIT `ablink` peer to verify discovery, tempo,
and start/stop synchronisation.
The current graph example demonstrates tempo and play-state orchestration.
Displayed beat/phase is a control-side SDK snapshot. The LFO phase is not locked
to Link phase; this is not sample-accurate quantized launch or a shared DAW/Link
clock authority. Those are the remaining transport slice. Plug-in service
adapters, broader legacy subscriptions/output-target persistence and complete
legacy service fidelity remain open.
