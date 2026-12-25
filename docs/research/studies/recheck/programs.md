# Factory program recall across 34 VST3s

A restored sound can have every knob in the correct position and still display the wrong program. In the original [nine study sets](../review.md), all 88 selections reloaded their parameter values at 48 kHz. Looking at the selector separately exposed 54 wrong readbacks. Every non-first selection had reset to zero.

[#119](https://github.com/ShamanicArts/manifold/pull/119) keeps the program number with the controls in the runtime's versioned value bank. State save reads both from the same committed graph. An outgoing callback can finish after a new graph has been staged without relabelling it. The program number updates on successful processing or a valid zero-frame flush. A rejected render leaves the selection unchanged. Loading state restores the display without applying the factory values again.

## Two ways to reproduce the fault

1. Select Porcelain in Belfry, edit a control, save component state, reopen it in a fresh component and synchronize a new controller. Compare program ID, normalized selection and every exposed control separately. The original controller returned the first program even though its controls sounded like edited Porcelain.
2. Stage a replacement while the old graph is still active. Complete a program write to the outgoing graph and save on both sides of publication. The previous implementation of the fix kept one shared selector. A late callback could overwrite the incoming selection. The final test writes to the old bank after admission, then observes the replacement at the next block and separately on stop.

## Native replay

All 34 archived manifests and project packages were checked byte for byte against the original export inputs. The re-exports use [0177bc2d](https://github.com/ShamanicArts/manifold/commit/0177bc2d6efe83adc082de2ca7da849cee3f9721), with native Linux x86-64 editors and the full official DSP pack set. Only the real component and controller were driven. There are 68 distinct stable class IDs across 32 instruments and the two effects Kiln and Lilt.

| Check | Result |
|---|---|
| Original selector, one load and one re-save at 48 kHz | 34 correct, 54 wrong. All original control values matched. |
| New state with a selected factory program | All 88 selections tested at 44.1, 48 and 96 kHz. |
| New state with an edit, then an edit and bypass | Two additional cases per selection per rate. Across all three scenarios, 792 states passed two consecutive reloads each. |
| Earlier builds opening their own states with bypass | 75 refusals among 264 bypass cases, on 11 builds. |
| Revised builds opening old state | All 792 old saves loaded, including those 75. Legacy files have no program metadata, so the selector remains zero. |
| Separate audio host | All 102 rate runs passed. The 48 kHz sweep tested 279 control edits plus the 88 factory parameter sets. |

See [machine-readable measurements](programs.json) for a breakdown by name, set, original failure count and revised build hash. The first-second peak differences in that file use 48 kHz. The [original host table](../host-results.md) reports the maximum across rates. The [five-second callback test](callbacks.md) holds the input and settings fixed for each scheduling comparison. These measures answer different questions.

The old bypass problem involved package state with nested bypass metadata. Belfry, Escapement, Filament, Ternion, Driftwood, Hidebound, Palisade, Turnstile, Umbra, Undertow and Quill each had one refusal per program per rate. The newer adapter already accepted nested bypass. The selector fix preserves that behaviour.

## How to retest

From the combined source, run the adapter regression with the actual package parser, callback heap check, bad metadata, IPC and zero-frame cases.

```sh
cargo test --locked -p manifold-vst3 --no-default-features --features all-packs,export-symbols
```

The private native collection contains the archived graphs, both host sources, build runner and full JSONL output. In a working copy, build each host, then use the following commands. Both hosts use their own Cargo.lock.

```sh
unset CARGO_TARGET_DIR
cargo build --locked --manifest-path Host/Cargo.toml
cargo build --locked --manifest-path ProgramHost/Cargo.toml
python3 rebuild.py --repo /path/to/combined-checkout --recheck
python3 migrate.py /path/to/unpacked-original-sets
python3 audit.py
```

Keep one version of each bundle in a DAW scan path. Back up projects before saving with the revision. Older strict parsers may reject new files that contain the selection field. These tests do not verify a particular DAW, graphical editors, DSP phase recall or real-time scheduling guarantees.
