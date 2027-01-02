# Removing a stereo route interrupts the right filter channel

**A live graph edit can move a centred signal even when the route has no frequency modulation to apply.** On a 250 Hz ladder filter with no FM cable, removing the only stereo route to `fmDepth` caused the first right output sample to fall to 0.000000 while the left stayed at 0.199997 at 1×. A 100 Hz tone reproduced the imbalance. The same edit with a mono route preserved channel equality.

This is a follow-up to [the circuit tests](circuits.md). [The native graph probe](stereo-probe.rs) produced identical 16-line output at [2d097de](https://github.com/ShamanicArts/manifold/tree/2d097de250364236af65bed9b99326e737c52608) and [44a4c69](https://github.com/ShamanicArts/manifold/tree/44a4c69d503372d3bb8b976d1f45078b5283b4b6). The original v0.2.50 baseline lacks this graph modulation API. This test exercises the Rust execution plan directly. Browser and hardware playback remain untested.

## Reproduction

Compile `InputRaw → manifold/analog-filter → Output` at 48 kHz, 128 frames, resonance zero. Feed both channels identical DC or a continuous cosine of amplitude 0.2. Process 16 blocks, then route a constant 1 to parameter 6 with amount 0.05 over the linear range [−1, 1]. The probe checks the effective depths of +0.1 and −0.1 for stereo, +0.1 on both channels for mono. Leave the FM port disconnected throughout. Process 16 more blocks, remove the route live and measure the next block. No reset or recompilation occurs during these edits.

| Oversampling | Peak absolute L−R after stereo removal, DC | Peak absolute L−R after stereo removal, 100 Hz |
|---|---:|---:|
| 1× | 0.199997 | 0.102848 |
| 2× | 0.213264 | 0.085697 |
| 4× | 0.207700 | 0.081053 |
| 8× | 0.214511 | 0.080001 |

Every pre-removal block and every mono control passed a peak difference below 0.000001. At 2× and above the first sample still matched to six decimal places. Inspect the full block to catch the later divergence. These values measure instantaneous channel difference. Duration and perceived loudness require separate tests.

## Where the state goes

1. [The graph](https://github.com/ShamanicArts/manifold/blob/44a4c69d503372d3bb8b976d1f45078b5283b4b6/crates/manifold-core/src/graph/mod.rs#L1330-L1344) restores a target's base on last-route removal. [The modulation table](https://github.com/ShamanicArts/manifold/blob/44a4c69d503372d3bb8b976d1f45078b5283b4b6/crates/manifold-core/src/graph/modulation.rs#L1113-L1129) calls the stereo setter with equal values.
2. [The FX wrapper](https://github.com/ShamanicArts/manifold/blob/44a4c69d503372d3bb8b976d1f45078b5283b4b6/crates/manifold-pack-fx/src/pack/filters.rs#L253-L280) copies state into a second filter on entering split mode. Equal values clear the relevant mask bit. When the last bit clears there is no corresponding transfer of the active right history back.
3. [During the split](https://github.com/ShamanicArts/manifold/blob/44a4c69d503372d3bb8b976d1f45078b5283b4b6/crates/manifold-pack-fx/src/pack/filters.rs#L160-L250), the primary filter processes zeros for its right input. The second filter supplies the audible right channel. Merging selects the primary filter's decayed right history. [The cutoff calculation](https://github.com/ShamanicArts/manifold/blob/44a4c69d503372d3bb8b976d1f45078b5283b4b6/crates/manifold-pack-fx/src/analog_filter.rs#L389-L423) multiplies depth by the FM signal, so the disconnected port isolates that change of state ownership.

A candidate repair keeps each channel's history and smoother alive when targets converge. Keeping split processing until reset is a simple reference with a CPU cost. For an optimized merge, preserve the active right filter state and wait until the two parameter trajectories agree. Test a second route that remains active, asymmetric inputs and a genuine stereo cutoff sweep against a continuously split reference. In those cases left and right can legitimately differ.

## Run from this directory

Use either linked revision for the crate paths and a cached Cargo registry. The run used Rust 1.98.1. To make the measured fault fail a regression job, append `-- --check` to the Cargo command. That mode intentionally fails on both tested revisions.

```sh
(
set -eu
root=$(git rev-parse --show-toplevel)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir "$work/src"
cat >"$work/Cargo.toml" <<END
[package]
name = "stereo-checks"
version = "0.1.0"
edition = "2024"
[dependencies]
manifold-core = { path = "$root/crates/manifold-core" }
manifold-node = { path = "$root/crates/manifold-node" }
manifold-pack-fx = { path = "$root/crates/manifold-pack-fx", default-features = false }
END
cp stereo-probe.rs "$work/src/main.rs"
cd "$work"
cargo run --release --offline
)
```
