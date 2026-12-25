# Event Counter for Rust

Use `manifold_pack_compose::EventCounter` to count discrete strikes, divide an irregular clock or address a repeating sequence. Its index starts at zero and reports the position **after** each advance. For a zero-based sequence, read `index()` before advancing to play the current position.

```rust
use manifold_pack_compose::EventCounter;

let mut third = EventCounter::new(3);
assert_eq!(third.advance(), (1, false));
assert_eq!(third.advance(), (2, false));
assert_eq!(third.advance(), (0, true));
```

Use `advance()` for discrete events or `tick(clock_high, reset_high)` for sampled gates. A held clock counts once. A rising reset wins a simultaneous clock edge. A sustained reset does not inhibit future edges. `reset()` clears the count and edge detectors while keeping the length and stride.

Both length and stride are bounded to 1–65,536. Changing the length readdresses the existing index modulo the new length. Even a stride that crosses several periods produces one wrap per event.

For a custom Rust graph, explicitly register `manifold_pack_compose::pack::event_counter_factory()` on the host registry. The factory declares `manifold/event-counter` with `clock` and `reset` control inputs, `index` and `wrap` outputs and integer `length` and `step` parameters. Only finite samples at or above 0.5 are high. The index holds between events and wrap lasts one frame. Live transfer preserves the previous clock and reset levels while adopting the destination parameters.
