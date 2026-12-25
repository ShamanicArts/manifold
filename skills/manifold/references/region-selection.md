# Sample region selection in Rust

Use `manifold_pack_sampler::region_selector::RegionSelector` for prepared maps. Construct the map off the audio thread. Match key, velocity and articulation at attack and retain the chosen key-up samples until the same occurrence is released. An articulation edit then affects only later strikes. Cancel an owner on a voice steal.

A table holds 512 rows, each phase up to eight layers and the selector up to 64 active notes. Separate playback owns the samples, envelopes and voice allocation. Keep assets for active strikes alive until release or cancellation.

Native hosts can register `manifold_pack_sampler::pack::region_selector_factory()` on their own registry. Its eight named MIDI outputs are stable region lanes. A release destination receives an on/off pair on the same sample. Choose one-shot playback for that layer. Region gain scales outgoing note velocity, which requires a velocity-sensitive receiver. Meter bands 0, 1 and 2 report active notes, rejected attacks and queue overflow.

## Linked takes

Set `takeCount` between 1 and 8. The default of 1 preserves all matching layers. With 3 takes, lanes 1/4/7 are take A, 2/5/8 are take B, and 3/6 are take C. Connect several players to the same output for extra microphone views. Set lanes 1–3 to Attack and 4–6 to Release for paired key-up recordings.

Choose `takeDomain` from `Instrument` (default), `Key` and `Articulation`. Each cursor advances once per accepted onset. Missing attack takes are skipped. A map with only matching release lanes rotates those instead. A new selection cannot change an older note's release. Panic silences owners without rewinding, while reset and project reload restart every cycle. Compatible live node transfers keep both owners and cursors. The Rust utility can also snapshot cursors independently.
