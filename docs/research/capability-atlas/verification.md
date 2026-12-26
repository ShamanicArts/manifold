# Verification ledger

**Read [the sixth checkpoint](latest.md) for the follow-up with the declared compiler and rebuilt Wasm.** The chapters are frozen to their stated revisions so their line references remain meaningful. Use this page first for triage. A green row means the **particular witness** changed as expected. It gives no general warranty about other routes, hosts, or an unpublished fix. No product code was modified by this research branch.

## Five snapshots and a release boundary

| Reference | What was checked |
|---|---|
| [A · v0.2.50 · a4fb43f8](https://github.com/ShamanicArts/manifold/commit/a4fb43f8a12717906d6989b78d689845373996e7) | Pinned release tree, catalog, individual kernels, native adapters, packaged Wasm, JS, 218/218 web tests on Node 24 |
| [B · 23f02f1](https://github.com/ShamanicArts/manifold/commit/23f02f1db4d60350ca111c5443b8d45dad9be8ee) | Includes [PC-018](https://github.com/ShamanicArts/manifold/commit/4549469e73c55dc2fb5bc999838cd52eeb1e7efb) plus PC-017 visual layer. Reproduced routing, live preview, serialization and widget behaviour |
| [C · ff50613](https://github.com/ShamanicArts/manifold/commit/ff50613c72f763eb68b90e7f0ff47d976dd88231) | Ran the same route, telemetry and live browser traces after order and latch changes |
| [D · 2d097de](https://github.com/ShamanicArts/manifold/commit/2d097de250364236af65bed9b99326e737c52608) | Native allocation, tail and VST3 replay, plus browser telemetry, routing, circuit and physical traces |
| [E · 44a4c69](https://github.com/ShamanicArts/manifold/commit/44a4c69d503372d3bb8b976d1f45078b5283b4b6) | Full web suite in disposable archive, stock Chromium both modes, graph, pack, circuit and physical replay. 228/228 web tests and 6/6 modulation-table subset |

The branch starts at A. **A feature in B–E does not automatically exist in the tagged package.** A new build can update the packaged Wasm independently of a native build. Keep the [module identities](inventory.md) with any comparison. Initial native probe results used the available Linux Rust 1.98.1 toolchain. When Cargo needed it, the diagnostic runs used `--ignore-rust-version` with a locked tree. The workspace requests 1.99.1. These are research runs outside the declared compiler floor, not a release gate. JS probes used Node 22.23.4 or 24. The original full-suite run on 22 had seven failures in the confined execution tests. Repeating the suite on supported Node 24 passed. No macOS, Windows, embedded hardware, commercial plug-in internals or listening panel was tested.

## Results that changed

| Witness | Original observation | Independent replay | Interpretation |
|---|---|---|---|
| [M3 bank geometry](runtime.md) | A returned 16 of 64 meter IDs and requested tap 116 then 216 | B–E returned 64/64 and tap 900 twice | Corrected before the live route follow-up. Publisher test has a simulated Wasm source |
| [M1 route permutation](runtime.md) | B yielded gains 1.5 and 3 on identical routes inserted in opposite orders | C/D/E both 2.25. Controls with both spans 2 or both 8 stayed at 1.5 or 3 | Mixed linear span witness corrected |
| [M2 unrelated automation split](runtime.md) | B first differed at frame 31 | C/D/E maximum absolute difference zero, with and without modulation | Corrected on this 19 Hz fixture |
| [Wired effective value](interaction.md) | B/C prepared reported 2,3,2 versus actual 1.25,2.25,1.25 | D prepared agrees. E both modes agree on the active edits | Post-wire observation repaired, independent of worklet envelope |
| [Async worklet export](interaction.md) | B/C/D stock worklet null. B and D in-memory success-envelope control produces data | E stock returns data and matches wired and unwired gain | Retire the diagnostic response adapter on E |
| [Project persistence](interaction.md) | Through D, set then save yielded no committed route | E saved [], [.125], [.125], [.125], [] while live values included [.25] during preview | Saves the committed amount in both modes. Reopen into fresh voices remains a separate test |
| [Destroy / remount](interaction.md) | Old and new callbacks 1/1 | E old/new 0/1, two simultaneous gesture grouping still shares origin | Single-key regression corrected. Multi-pointer policy open |
| [P01 same channel/key](performance.md) | A both allocator gates fell to zero | D after releasing 101 leaves gates [0,1] | Correct for this allocator input. Does not fix devices ignoring NoteOnId |
| [H2 two serial 64-frame tails](hosts.md) | A declared 64 and PlanTail omitted frame 128 | D declares 128, writes 129 frames, taps at 0,64,128. Fixed reference writes 193 | Corrected in this graph. Quiet detector still stopped at frame count 9 with only the direct impulse |
| [H7 bypass](hosts.md) | A first left endpoints and final pair were zero | D final sample [0.42,−0.25] matches input, first left block from .00175 to .112 | Explicit route fixed for the tested Linux VST3 adapter |

**Other checks on D.** H1 impulses remain at 0 and 37. H3 still writes 12 contiguous frames after the forced loss of four. H5's second cache identity still fails verification after deleting the first. H6 showed zero process and calling-thread allocation counts in 30 launches this time. That last result is compatible with intermittent interference. It is not proof of zero allocations under all conditions. Explicitly built CLAP self-host ran three tests including a 0.1782469 peak. P05 still emitted [0] at both repeat settings. The 24-EDO probe still paired an attack on 75 with a release on 81. See [performance](performance.md).

**Other checks on E.** The [physical](physical.md) and [circuit](circuits.md) harnesses returned identical diagnostic text on A, D and E (42 and 51 lines respectively). Moving a typed note onset to frame 0 and testing it first still produced silence for the bowed string and drum while legacy events produced 0.414413 and 0.244087 peaks. The allocator fix alone is insufficient. The two-touch gesture probe still merged independent paths on first release. The numeric keyboard step remained 499.6 Hz from 100 Hz.

## Count the boundary correctly

* [inventory.mjs](inventory.mjs) indexes 164 default catalog shapes. Removing input.raw, input.sidechain, midi-input and output leaves 160 entries from listPrimitives. There are 950 parameter sockets, 234 discrete, 31 configurable shapes, 58 web widgets, 43 convenience surface methods, 29 portable types and 28 themes. A prepared shape can differ. The [raw catalog](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/packages/manifold/catalog.generated.js) and [UI spec](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/packages/manifold/ui-spec.json) are separate from DSP code.
* [surface.mjs](surface.mjs) actually lowers and renders one 8,192-frame fixture per listed type at 48 kHz and 26 stock engine presets from [effects](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/packages/manifold/engines.js) and [synths](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/packages/manifold/synth-engines.js). A and E returned identical JSON. 98 cases use the first audio output, 42 route the first control output to gain, 19 pass audio independently of a node without either output, one tests the MIDI boundary via [output declaration](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/packages/manifold/device-lowering.js#L78-L99). Direct `add` of midi-output is rejected. All 186 renders returned finite, correctly sized output. The independent pass-through proves loadability only. A nonzero peak is not a musical test, and a silent oscillator waiting for MIDI is not a failed factory.
* [packs.mjs](packs.mjs) instantiates the packaged binaries and reads their **own** manifests through [the node ABI](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-node/src/node_abi.rs#L865-L941). 11 pack files include one separate analysis worker. Ten node modules advertise 95 factories, 94 mapped and one explicitly loaded tape deck. All 95 constructed with catalog arguments or empty config. On 699 manifest parameters, min, max and default produced 2,097 attempts. 2,095 accepted with finite target readback, three clamped or state-dependent and two rejected. No metadata differences on compared ID, min, max, default or discrete fields at tolerance 1e−5 × max(1, magnitudes). All 475 process calls (1,31,32,127,128 frames each, one new instance per factory, zero inputs across five successive sizes after restoring defaults) succeeded with finite inspected audio/control/FOA/partials outputs. The check does not interpret generated MIDI, initialize sample assets or prove that every parameter changes sound. A and E JSON was byte-identical.

| The five exceptions | Why it matters to a device builder |
|---|---|
| [Allpass](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/allpass.rs#L37-L89) 2,000 ms → 10 and [comb](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-fx/src/comb.rs#L40-L84) 2,000 → 50 | Runtime range depends on prepared storage. Set maxDelayMs at construction. Derive effective controls from the instance |
| [Phase vocoder FFT order](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-spectral/src/pack.rs#L615-L649) rejected 9 and 12 after creation | [Pack configuration](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/packages/manifold/pack-manifest.js#L228-L251) routes initial FFT order into preparation. Mark prepare-only parameters and require an explicit swap |
| [Loop capture play](https://github.com/ShamanicArts/manifold/blob/a4fb43f8a12717906d6989b78d689845373996e7/crates/manifold-pack-looper/src/loop_capture.rs#L192-L226) 1 → 0 | An empty loop cannot play. Distinguish accepted request from resulting state |

These distinct cases suggest three metadata additions before treating every socket as an automatable control: effective prepared bounds, update class (continuous, event, preparation), and state predicate with visible rejection reason. The compressor counterexample in [effects](effects.md) shows why exact readback alone cannot replace a timed measurement.

## Replay without touching a working branch

Use an isolated clone or detached worktrees. Fetch the five audited objects if the clone is shallow. The research checkout contains A's engine plus the packet. Install the repository's locked web and package dependencies there to resolve Playwright and markdown-it, and install the matching Chromium for browser checks. Use the supported Node version for the full suite.

```sh
d=docs/research/capability-atlas
node "$d/inventory.mjs" --summary
node "$d/inventory.mjs" --html > /tmp/manifold-ports.html
node "$d/packs.mjs" > /tmp/manifold-packs.json
node "$d/surface.mjs" > /tmp/manifold-surface.json
node "$d/telemetry.mjs"         # A should display 16/64
python3 "$d/check.py"          # requires pinned git objects
# The other scripts have chapter-specific preparation and evidence limits.
git worktree add --detach ../atlas-review-1225 23f02f1db4d60350ca111c5443b8d45dad9be8ee
git worktree add --detach ../atlas-44a4c69 44a4c69d503372d3bb8b976d1f45078b5283b4b6
for w in ../atlas-review-1225 ../atlas-44a4c69; do
  mkdir -p "$w/$d"
  cp "$d/routes.mjs" "$d/telemetry.mjs" "$w/$d/"
  node "$w/$d/routes.mjs"
  node "$w/$d/telemetry.mjs" --strict
  ATLAS_ROOT="$w" node "$d/browser-probe.mjs"
done
ATLAS_ROOT=../atlas-review-1225 node "$d/browser-probe.mjs" --adapt-response
```

For D only, substitute `revision=2d097de250364236af65bed9b99326e737c52608` for the release revision line of a temporary copy of [host-probes.sh](host-probes.sh) and [performance-probes.sh](performance-probes.sh). In the latter, replace the transport extraction range `137,230p` with `163,256p`. Those 94 source lines were compared for equality. Recheck locations before any later replay. The harnesses report observations that intentionally include failing behaviours. A zero exit is not a clean bill of health.

The full web suite was run with `node --test web/tests/*.test.js`. Use a disposable tree because export tests may write fixtures. The link checker verifies local destinations and source line bounds using Git. A valid range can still be a bad citation. Review claims and context, particularly negative claims. Optional `--external` checks HTTP HEAD only. Rate limits, timeouts, redirects and servers refusing HEAD can give inconclusive results. No link count is a count of independent experiments.

### Single-command replay on another revision

[replay.py](replay.py) runs the probes from this research branch against a trusted local commit. It extracts the engine into temporary storage, selects modulation probes when the implementation exists, and records per-probe stdout, stderr, exit status and hashes under the new output directory. For a full native run the harness needs Cargo's dependency cache, the repository's toolchain and Linux development prerequisites. The browser option needs the research checkout's Playwright installation. Leave out both flags for a faster smoke pass using Node, Python and rustc. Treat stale fixture extraction or a nonzero build exit as a harness problem to investigate before making an audio claim.

```sh
python3 docs/research/capability-atlas/replay.py a4fb43f8 /tmp/atlas-release --native
python3 docs/research/capability-atlas/replay.py 44a4c69 /tmp/atlas-candidate --native --browser
```

The two counterfactual source experiments and the browser response adaptation are intentionally separate commands. Run them only on the revisions named in their chapters. The portable reader can be tested with [verify-reader.mjs](verify-reader.mjs) followed by the path to the generated HTML. The test loads every view at phone and desktop widths, checks internal destinations, applies a decision filter, searches across that filter and opens the linked source.
