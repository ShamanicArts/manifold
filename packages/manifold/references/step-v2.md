# Step V2 and AttackGate for Rust

Keep a sustained gate open while retriggering a second envelope on each attack. `manifold_pack_compose::AttackGate` records a pending strike independently of the held state. Set the events for one sample, then call `tick()` once.

```rust
use manifold_pack_compose::AttackGate;

let mut lane = AttackGate::default();
lane.attack();
assert_eq!(lane.tick(), (true, true));
assert_eq!(lane.tick(), (false, true));
lane.attack();
lane.release();
assert_eq!(lane.tick(), (true, false));
```

A single lane produces one pulse if multiple strikes arrive on the same frame. Preserve simultaneous attacks with separate lanes or an event stream.

Register `manifold_pack_compose::pack::step_sequencer_v2_factory()` explicitly in a custom Rust registry to use `manifold/step-sequencer-v2`. The first three ports match the legacy `manifold/step-sequencer`. The fourth is a one-sample `trigger` control output. In a direct Rust sequencer, call `process_block_with_triggers` for the same timing.

Use `CMD_SET_STEPS` for a live pattern or `OPAQUE_STATE` resource slot 0 with metadata `[1.0]` for initial state. Supply 1–16 rows containing pitch, velocity, gate fraction, probability and ratchet count. The row `[72.0, 96.0, 0.95, 1.0, 4.0]` requests four attacks per swung cell. Probability is drawn once per cell. The legacy sequencer remains single-attack.

At 48 kHz, 120 BPM and swing 0.75, the first two sixteenths span 8,025 and 3,975 frames. With gate fraction 0.95 and one strike per cell, two seconds produce 16 attacks but only nine rising gate edges. Count the trigger output for reliable strikes. If an oversized callback fills the MIDI queue, meter 0 reports dropped attacks and the sequencer reserves slots for releases. Trigger timing continues independently.
