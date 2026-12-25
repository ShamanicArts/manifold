# W04 · Six loudspeaker feeds through the Linux VST3 processor

**The speaker decoder loses four outputs at 2,049 frames on revision 0431b687.** The VST3 processor returns success and keeps producing front left and right. The same 4,096-frame callback on an unprocessed six-channel route stays exact. Revision 87feac17 fixes the decoder. Both projection choices then reproduce the full reference waveform across all six channels at every tested rate and callback size.

## What the host accepts

A graph can expose six channels in the order L, R, C, LFE, Ls, Rs. The adapter projects a six-channel logical bus into six mono buses. To preserve speaker names, author six named mono outputs or three stereo pairs. Route the decoder outputs explicitly in the order `audio`, `centerLfe`, `rear`. The adapter exposes the first port as main and the remainder as auxiliary. A DAW that ignores auxiliary buses can therefore miss speakers.

| Graph output | Host buses | Accepted speaker masks in port order |
|---|---|---|
| Six-channel logical bus | Six numbered mono buses | 1, 2, 4, 8, 16, 32 |
| Six named mono outputs | L, R, C, LFE, Ls, Rs | 1, 2, 4, 8, 16, 32 |
| Three stereo pairs | L / R, C / LFE, Ls / Rs | 3, 12, 48 |

The host changes the default arrangements, reads all masks back, and verifies preservation after two rejected requests. A single packed `k51` bus (mask 63) is rejected. A correct bus count with an incorrect width is also rejected. The adapter in `crates/manifold-vst3/src/graph_io.rs` negotiates by channel count, with explicit authored order and routing. There is no automatic reorder by speaker mask.

## Measurements

Each revision ran 33 independent host processes. At each of 44.1, 48 and 96 kHz, the wire fixture runs three times and each decoder fixture four times. The uneven callback loop is 47, 128, 97, 512, 64, 11 and 251 frames. Fixed schedules end with a partial block where needed.

| 48 kHz schedule | Centre before | Centre after | LFE 60 Hz before | LFE 60 Hz after | Max difference vs uneven, before / after |
|---|---:|---:|---:|---:|---:|
| Uneven | 0.1768 | 0.1768 | 0.124758 | 0.124758 | 0 / 0 |
| 2,048 | 0.1768 | 0.1768 | 0.124758 | 0.124758 | 0 / 0 |
| 2,049 | 0 | 0.1768 | 0 | 0.124758 | 0.1768 / 0 |
| 4,096 | 0 | 0.1768 | 0 | 0.124758 | 0.1768 / 0 |

- The wire fixture sends one isolated 0.25 impulse per input. Every output reproduces the intended channel and every other output stays silent. With input 3 deactivated and its sample pointer null, only the corresponding route disappears.
- The decoder receives five 0.25 impulses in turn, encoded at +30°, −30°, 0°, +110° and −110°. Each has its maximum on the intended speaker. FOA decoding also sends energy to other speakers. A brief low-level input first settles spatial smoothing.
- LFE is the filtered omnidirectional signal. The table gives the magnitude of its impulse-response projection at 60 Hz for the centre source. At 48 kHz the 1 kHz projection was 0.00002572. LFE does not represent a sixth independent direction.
- The original `crates/manifold-pack-spatial/src/pack.rs` adapter gated both secondary output pairs on a 2,048-frame scratch limit. The fix stages 256 frames at a time in 4 KiB of bounded stack storage and carries decoder and filter history across slices.
- The separate shipped Wasm check calls the spatial pack ABI directly. At 48 kHz the fixed quad and 5.1 outputs at 2,048, 2,049 and 4,096 frames exactly matched 128-frame rendering.

## Reproduce

Use Linux x86-64, Node 24, Python 3, a Rust toolchain supporting edition 2024 and two trusted Manifold checkouts. Install the package's JS dependencies with `npm --prefix packages/manifold ci` in each checkout. The dynamic spatial pack is already in each revision. From this directory run the two commands below. Each expects its own result, including the dropped channels in the first run.

```sh
W04_OUT="$PWD/old" bash run.sh /path/to/0431b687 --baseline
W04_OUT="$PWD/new" bash run.sh /path/to/87feac17
```

The runner uses `createDevicePackage` and `createPluginExportManifest` and builds only the VST3 adapter and spatial pack for each test project. The standalone host links the VST3 API and Linux loader and opens the actual exported shared libraries. Each trial creates a processor, enumerates ports, negotiates layouts, activates audio, renders float32 samples, checks every output for non-finite values and terminates the module. The process calls use offline scheduling and the real-time API. This check does not exercise a DAW, a hardware interface, an editor or real-time deadlines.

Temporary build and PCM files are cleaned on exit. An absolute `W04_TARGET` can optionally retain a dedicated build cache. `W04_OUT` is an optional absolute folder for the full per-run JSON. The included measurement table records both revisions at all three rates.
