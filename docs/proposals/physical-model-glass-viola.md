# Physical-Modelled Instrument Pilot: Glass Viola (`#63`)

**Package ID:** `arts.shamanic.manifold.glass-viola` (`1.0.0`)  
**Authoring Source:** `examples/native-devices/glass-viola.mjs`  
**Canonical Fixture:** `crates/manifold-project-js/tests/fixtures/glass-viola.manifold.json`  
**Failure Fixture:** `crates/manifold-project-js/tests/fixtures/glass-viola-unsafe-refusal.manifold.json` (out-of-range `bowForce = 999.0`, refused at parse/prepare before activation)

## 1. Physical Model Specification

Glass Viola is a second original physical-modelling instrument distinct from Koto Harp (`#48`, plucked string):

1. **Helmholtz Stick-Slip Bowed String (`manifold/bowed-string`):**
   - Split nut-side / bridge-side fractional delay waveguides around `bowPosition` (`0.06..0.42`), stepped internally at **2x oversampling** and decimated via a 110 dB Kaiser half-band FIR (`Decimator2x`) to suppress high-register aliasing.
   - Julius Smith STK Friedlander bow-hair friction table (`bowForce`, `bowVelocity`) plus deterministic rosin micro-noise excitation (`rng = 0x9E37_79B9`, restored on `reset()`).
   - Bridge 1-pole lowpass damping (`brightness`) with exact 2x phase-delay compensation + low-register Helmholtz flattening compensation.
   - 3-mode wooden body formant resonator (`280 Hz` air cavity, `510 Hz` main wood, `1450 Hz` bridge hill) + smooth vibrato.
   - **Pitch & Energy Safety:** MIDI notes clamp to `[32.0, 4200.0] Hz` (delay clamped `[16.0, 3800.0]` samples at 2x rate), waveguide injection clamped `[-2.0, 2.0]`, soft-clipped output via `fast_tanh`, denormal flushing, and automatic quiet-state sleep.
   - **Emergency Silence & Reset:** `EventKind::Panic` and `CC 120` (All Sound Off) immediately silence bow excitation and clear waveguide/resonator energy (`reset()`); `AllNotesOff` and `CC 123` lift the bow gate cleanly so energy decays to silence. `reset()` restores `rng`, `vib_phase`, `midi_vel`, and delay/resonator state for bit-exact seek determinism.
2. **Sympathetic Acoustic Chamber (`manifold/modal-bank`):**
   - Tuned modal resonator bank (`Plate` / `String` / `Tube` / `Bell` / etc.) coupled behind the bowed waveguide with bounded `chamberDamping` (`0.15..3.5 s`) and `chamberMix` (`0.0..0.75`).
3. **Tone & Safe Output Staging (`manifold/analog-filter` + `gain`):**
   - `Ladder24` lowpass tone shaper with fixed safe resonance (`0.14`, well below self-oscillation) and exposed `toneCutoff` (`350..14000 Hz`, log), followed by `outputLevel` (`0.0..1.25`).

## 2. Exposed Controls & Safe Parameter Limits

| Group | Semantic Path | Unit | Safe Range | Role |
|---|---|---|---|---|
| Bow Excitation | `/bowForce` | — | `0.8 .. 6.5` | Stick-slip friction slope |
| Bow Excitation | `/bowVelocity` | — | `0.05 .. 0.95` | Continuous bow speed / drive |
| Bow Excitation | `/bowPosition` | — | `0.06 .. 0.42` | Bridge-to-fingerboard bow contact point |
| Bow Excitation | `/vibratoRate` | `Hz` | `1.0 .. 8.5` | Expressive vibrato frequency |
| Bow Excitation | `/vibratoDepth` | — | `0.0 .. 0.65` | Vibrato depth (semitones scale) |
| Damping & Body | `/brightness` | — | `0.05 .. 0.95` | Bridge reflection damping |
| Damping & Body | `/bodyResonance` | — | `0.0 .. 1.0` | 3-mode wooden body formant mix |
| Damping & Body | `/chamberGeometry` | — | discrete (`ModalBank`) | Sympathetic modal chamber geometry |
| Damping & Body | `/chamberDamping` | `s` | `0.15 .. 3.5` | Sympathetic chamber decay time |
| Damping & Body | `/chamberMix` | — | `0.0 .. 0.75` | Sympathetic chamber wet blend |
| Damping & Body | `/toneCutoff` | `Hz` | `350 .. 14000` | Post-chamber lowpass cutoff (log) |
| Damping & Body | `/outputLevel` | — | `0.0 .. 1.25` | Master output trim |

## 3. Presets & Replay

- **`Concert Glass Viola`** — warm expressive bowed midrange (`Plate` sympathetic chamber)
- **`Sul Ponticello Cello`** — edgy near-bridge bowing (`bowPosition = 0.08`, stronger force/velocity, `String` chamber)

```sh
cargo test -p manifold-project-js --test physical_model_glass_viola -- --nocapture
```
