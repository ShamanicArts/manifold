# Performance primitives and regression probes

[Authoring examples and parameter ranges](../skills/manifold/references/performance-primitives.md) cover the public interfaces. This note records which signal paths were tested, how they failed and the ceilings imposed by bounded real-time storage.

## What changed

| Need | Library implementation | Graph or host |
| --- | --- | --- |
| Retrigger without closing a sustaining envelope | `manifold_pack_compose::AttackGate` | `stepSequencerV2` (174) adds a trigger port. Original Step signatures are preserved. |
| Advance on attacks with arbitrary timing | `manifold_pack_compose::EventCounter` | `eventCounter` (175) exposes index and wrap. A live state transfer preserves edge history. |
| Move a single finger on a repeated key | `EventKind::NoteExpressionId`, note router, allocator and voice handling | Scoped event tag 12, typed host sends, transforms, split and plug-in adapters |
| Remember key, velocity and articulation at the strike | `manifold_pack_sampler::region_selector::RegionSelector` | `regionSelector` (176) has eight fixed MIDI outputs, including optional release destinations. |

Step V2 also implements 1–4 ratchets per accepted cell, which makes it possible to exercise the first two primitives at higher event densities without changing the legacy node.

## Evidence and reproduction

Run from the repository root with the workspace toolchain, web dependencies and checked-in Wasm artifacts. After changing Rust, rebuild with `./scripts/build-wasm.sh` and `./scripts/build-prepared-wasm.sh` before comparing browser results.

```sh
cargo test -p manifold-pack-compose --test step_v2 --test event_counter
cargo test -p manifold-core --test scoped_expression
cargo test -p manifold-pack-sampler
node --test web/tests/step-trigger.test.js web/tests/region-selector.test.js web/tests/prepared-dynamic-packs.test.js
```

### A trigger lane fixes a measurable loss

At 48 kHz, 120 BPM, sixteenths, swing 0.75 and gate fraction 0.95, two seconds contain **16 attacks and nine rising gate edges**. A rising-edge detector on the gate misses seven retriggers. Step V2 supplies all 16 on its separate output, and 64 with four ratchets. Subdividing a short and a long cell into equal absolute durations would place the interior attacks incorrectly. The first two cells produce frames 0, 2007, 4013, 6019, 8025, 9019, 10013 and 11007.

The initial block clock put one boundary at frame 8026 with one partition and 8025 with another. The V2 clock uses frame position and a bounded floating-point boundary tolerance. Native tests change chunking and exercise tempo integrals and loop wrap. The Wasm probe crosses five rates, four ratchet counts, three block sizes and two clocks, for 120 cases. The saved-device test also compares the actual rendered tracks after JSON round trip. These are CV frame checks. External MIDI scheduling through arbitrary hosts requires separate verification.

### MIDI saturation has a defined cost

In `overload_keeps_cv_running_and_reserves_midi_ends` an already-held note precedes an artificial 95,999-frame callback. With 64 MIDI slots the sequencer emits one previous release and 31 complete pairs, drops 32 attacks and leaves no unmatched attack. All 63 CV pulses arrive. Read meter 0 to detect missed MIDI attacks. This is a stress case, not an estimate of normal live drop rates. Split very large offline jobs into smaller render calls.

### One key, two owners

Send two attacks at frame 13 to region 3, transpose the input key from 60 to 69 and feed a voice synth. Bend one note up 12 semitones. The test measures 440 and 880 Hz simultaneously, releases the unbent note and verifies that only 880 Hz remains. A stale brightness message must leave 2640 Hz absent. A live brightness message must add that harmonic. The final release must reach silence.

The tests use actual Wasm in a simulated browser/worklet harness. Prepared mode uses adjacent IDs above the integer precision of f32. Regular mode uses IDs sharing the same low byte and exercises reverse insertion and queue compaction across blocks. Both reject malformed expression data. In the prepared case the Rust callback allocation and processing failure counters stay at zero. This does not measure a physical controller, browser scheduler jitter, a real DAW or speaker latency.

### Release selection survives editing

The saved and live device tests reject out-of-range velocities, keys and articulations. They render the body on frames 111–126, edit articulation on frame 180, then render the originally selected release on frames 271–286. The sampler pack ABI test drives 10,000 cycles with two overlapping owners each, including zero typed velocity, stale input and a release layer. The probe checks 70,000 input events and 110,000 expected outputs. Held, rejection and overflow meters end at zero with unchanged Wasm memory size. Stable memory size alone does not prove zero allocation.

## Compatibility boundaries

- The graph codes are additive. New devices need a matching runtime, packs, catalog and browser adapter. A legacy Step device keeps its three original outputs.
- The occurrence-aware ABI uses typed on/off tags 9/10. Expression tag 12 encodes `a = channel | (note << 8)`, `b = expression_id`, `c = note_id` and `d = value`. Keep IDs in integer lanes. Tuning uses selector 2, brightness 5 and pressure 6. The compact MIDI trace retains the selector but omits ID and expression value, so it cannot be used for lossless replay.
- Rust users matching `EventKind` exhaustively must handle the new variant. Exhaustive `NodeCapabilities` literals need `supports_note_expression_id` or a default tail such as `..NodeCapabilities::NONE`. Advertise support only where ownership is preserved.
- Use a unique nonnegative ID per active strike across merged buses. Do not recycle it while stale messages might be delivered. One-to-one transforms and tested splits retain ownership. Anonymous overlaps and generated descendants of chords or arpeggiators have no automatic parent/child identity guarantee.
- Region selection does not implement sample streaming, resampling or note-off velocity. A release layer uses captured attack metadata. A consumer which ignores velocity cannot express a velocity-scaled gain. Do not merge duplicate layered occurrences onto a single ID-keyed receiver without a deliberate policy for them.
