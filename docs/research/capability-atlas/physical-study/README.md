# Physical experiments after the capability atlas

Run the three scripts in this directory with Node 24. They use only standard modules. The JSON files retain the raw measurements to nine significant figures. Assertions run on unrounded values. All excitations, equations and comparison signals are generated here. No audio assets or external code are required.

```sh
node contact.mjs
node wind.mjs
node surface.mjs
```

For listening, set `STUDY_AUDIO` to an output directory before running. These are stereo comparisons with different material in the left and right channels. Solo each side in turn. The writer centers each channel, fades its last 15 ms, equalizes the channels' RMS and applies a common peak ceiling. Measurement precedes these operations. The separate `STUDY_BENCH=1` flag times the membrane implementations and prints the results without changing their JSON.

## O15 · Can a harder strike be represented by a louder impulse?

The independent JS calculation follows the eight-mode displacement, momentum and divided-difference force equations in [physical.md](../physical.md). An 8 g hammer meets eight 5 g harmonic coordinates at a nominal 110 Hz fundamental. Compression stores cubic potential energy. The point-contact control uses a lossless 48-iteration solve. Its six 48 kHz transfer percentages agree with the atlas to 0.01 percentage point. Energy is checked during contact and at every other sample.

The second calculation gives the hammer a uniform footprint 9% of the string length. Averaging each sine basis function over this interval introduces a sinc factor at the strike point. For mode i the amplitude loss coefficient is ln(1000) × (1 + 0.042 i²) / 1.6 per second. Midpoint velocity gives the exact discrete energy loss 2mσh v_mid². A noninteracting pickup reads modal velocities at 0.317. A separate initial kick distributes the same kinetic energy through the same footprint, with no hammer present. This keeps the total injected energy and geometry fixed while changing the contact law.

| Point along string | Speed m/s | Finite contact ms | Peak force N | Modal energy fraction at 50 ms | Distance to kick |
|---:|---:|---:|---:|---:|---:|
| 0.50 | 0.1 | 7.354 | 0.767 | 0.198 | 0.202 |
| 0.50 | 1 | 1.563 | 12.880 | 0.241 | 0.424 |
| 0.50 | 3 | 0.438 | 51.578 | 0.279 | 0.472 |
| 0.22 | 0.1 | 6.063 | 0.446 | 0.423 | 0.798 |
| 0.22 | 1 | 1.500 | 9.513 | 0.432 | 0.763 |
| 0.22 | 3 | 0.438 | 39.774 | 0.431 | 0.795 |

Distance is the Euclidean distance between the square roots of the two sets of modal energy shares at 50 ms. This factors out overall level. The center strike cancels mode six. The kick's distribution stays fixed when speed changes. The contact's distribution changes substantially even where the overall transfer changes little.

Across 44.1, 48 and 96 kHz, peak relative balance errors were 5.33 × 10⁻¹⁵ without loss and 8.44 × 10⁻¹⁵ including dissipated work. Stored energy never increased in the lossy run. Limiting bisection to twelve rounds raised worst force residual to 0.00657 N and relative energy imbalance to 2.77 × 10⁻⁵. Those numbers bound these fixtures only. The `impact` WAV pairs play finite contact on the left and the equal-energy kick on the right. The exported `simulateContact` function also returns the instantaneous force history for downstream preparation.

## O17 · Can one vent switch registers at fixed bore length?

[reed.mjs](reed.mjs) propagates signed pressure waves along two opposite directions in each of two cylindrical sections. The one-way length is fixed at 66 samples at 48 kHz. Radiation uses an inverted 0.965 return through a one-pole 4 kHz low-pass, with 0.995 propagation gain on each path. The predicted fundamental including the low-frequency filter delay is 179.84 Hz.

Pressure is normalized to closure and characteristic impedance is one. Write the pressure difference as d, aperture as a and incident pressure as blowing pressure minus twice the returning wave. The open law solves d + a(1 − d) sign(d) √|d| = incident. For d from zero to one the minimum slope is 1 − a, positive for this fixture's a = 0.56. Negative d also gives a positive slope. At incident ≥ 1 the flow closes. Thirty bisections test the open branch. At the vent, junction pressure equals twice the sum of incoming waves divided by 2 + Y. Subtract each incoming wave to obtain its return. The lost wave power must equal Y times the squared junction pressure.

A pressure ramp reaches 0.46 after one third of a second. The 0.24 soft control never crosses the 0.05 AC RMS onset threshold. With the vent shut, the fundamental projection during 0.88–1.13 s is 0.555. Opening a shunt of 0.6 at one third of the tube length takes 28.6 ms from 0.6 s. Fundamental magnitude falls below 0.000001 and the third rises to 0.538 during the same window. The vent closes by 1.23 s and the third remains at 0.543 during 1.36–1.6 s. The falling pressure crosses the release criterion around 0.317. The harder 0.69 ramp also changes register. The vented 0.46 run's largest flow residual was 5.23 × 10⁻¹⁰ or less and shunt power residual was below 10⁻¹⁵.

Restarting the tube at the first vent movement gives a 0.487 AC RMS difference over the next 40 ms. Moving the vent to sample 14 instead of 22 suppresses the measured first and third bands yet retains 0.384 AC RMS. That residual is a different oscillation regime. A second experiment closes the aperture and raises pressure to 1.38 while the remaining bore motion decays. Reopening the aperture at that pressure leaves the boundary closed throughout 1.00–1.16 s. Returning to 0.46 brings the fundamental back. Differential pressure matters because an existing oscillation can reopen the reed.

The `reed-vent` pair compares a closed vent to vent movement. `reed-restart` compares preserving the wave memory to clearing it at 0.6 s. `reed-closure` compares uninterrupted flow to the closure gesture. These are quasi-static reed and resistive vent tests. Dynamic reed inertia, moving valves and real hole radiation need further work. The native `ventedReed` implementation uses a bounded polynomial solve and fractional delays in place of this slower comparison solver.

## O18 · Which spatial features survive a fixed arithmetic budget?

[surface.mjs](surface.mjs) strikes a normalized square membrane with fixed edges and samples velocity with an independently positioned Gaussian pickup. The nominal lowest mode is 196 Hz. The damping time to −60 dB is 0.83 s. The dense 47 × 47 interior grid uses a centered five-point scheme with Courant number 0.2772, safely below 1/√2. A 12 × 12 grid is the low-cost control. Reconstructing all 144 coarse modes reproduces the first 100 ms of the coarse grid to within 3 × 10⁻¹² relative RMS error. Interchanging strike and pickup verifies reciprocity.

Each coarse grid site costs three neighbor additions, three products, two combining operations and two pickup operations. Each projected mode costs three recurrence operations and two pickup operations. The small grid and 288 lowest modes each cost 1,440 scalar arithmetic operations per sample in this accounting. Both use the same final velocity difference. Projection setup, memory access, indexing and loop control are excluded. The JSON also tests 144 modes for equal state count. Projection onto the fine grid's eigenvectors preserves the signed strike and pickup factors. The last two geometries narrow the standard deviations from 0.05 and 0.04 to 0.014.

| Gesture | Small grid vs dense | 288 discrete modes vs dense | 144 discrete modes vs dense | 288 continuous modes vs continuous reference |
|---|---:|---:|---:|---:|
| Center strike | 1.062 | 0.00040 | 0.0155 | 0.00035 |
| Move strike only | 1.163 | 0.00037 | 0.0135 | 0.00042 |
| Move pickup only | 1.134 | 0.00031 | 0.0145 | 0.00032 |
| Move both | 1.221 | 0.00049 | 0.0167 | 0.00041 |
| Narrow, distant | 1.515 | 0.332 | 0.466 | 0.327 |
| Narrow, nearby | 1.521 | 0.318 | 0.543 | 0.337 |

The score is error RMS divided by reference RMS over 500 ms. It can exceed one when phase drifts. An independent 2,209-mode continuous comparison uses ideal membrane frequencies and exact damped recurrences. Gaussian projections extend the integrals beyond the edges, at least 4.6 standard deviations from the contact. Matching the discrete membrane closely does not establish physical accuracy. For example, the dense grid itself differs from the continuous reference by 0.731 on the center strike. The continuous reduction still shows the narrow-contact penalty. The `membrane-grid` and `membrane-modes` pairs place the dense grid on the left and the indicated reduction on the right.

In one loaded Linux Node 24 run with six simultaneous responses, 1,280 timed batches of 128 frames took median / p99 / maximum 0.502 / 4.64 / 8.75 ms for the small grid and 0.322 / 4.67 / 37.48 ms for the projected model. Both exceeded a 2.67 ms deadline at p99. A previous run reached 61.1 and 43.6 ms maxima. These are offline JS wall times on a shared host. They include scheduling jitter and exclude preparation. They cannot establish native or mobile callback performance.

For static contacts of ordinary width, retain a signed modal projection. For narrow brushes or sharp localized impacts, compare additional modes or a localized higher-resolution model. Recomputing weights for continuously moving geometry and coupled nonlinear contact forces remains outside this budget.
