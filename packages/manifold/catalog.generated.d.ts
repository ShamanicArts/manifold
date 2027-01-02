/**
 * Generated port, signal, configuration, and parameter catalog for all Manifold DSP primitives.
 * @module
 */
// Generated from manifold-core graph metadata. Run scripts/update-port-catalog.sh.
/** Canonical port, configuration, and parameter metadata keyed by DSP primitive type. */
export declare const PORT_CATALOG: {
  /** Triggerable percussive attack/decay envelope with shaped curve and optional loop. (Pack: core · Category: Modulation & CV) */
  readonly "ad-envelope": {
    readonly code: 113;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }, { readonly name: "level"; readonly signal: "control" }, { readonly name: "endOfAttack"; readonly signal: "control" }, { readonly name: "endOfCycle"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Generates a control envelope with attack, decay, sustain and release. (Pack: core · Category: Modulation & CV) */
  readonly "adsr": {
    readonly code: 12;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }, { readonly name: "level"; readonly signal: "control" }, { readonly name: "endOfAttack"; readonly signal: "control" }, { readonly name: "endOfCycle"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Schroeder allpass: phase dispersion without changing level. (Pack: manifold-fx · Category: Filters & EQ) */
  readonly "allpass": {
    readonly code: 94;
    readonly args: { readonly a: 10; };
    readonly configuration: { readonly "maxDelayMs": { readonly argument: "a"; readonly min: 0.1; readonly max: 2000; readonly default: 10 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Multi-topology zero-delay-feedback nonlinear analog and creative filter (Ladder24, Diode303, SallenKey, SemMorph, CombPlus, CombMinus, Formant, RingMod) with bass compensation, audio-rate FM, and optional 2x/4x oversampling. (Pack: manifold-fx · Category: Filters & EQ) */
  readonly "analog-filter": {
    readonly code: 126;
    readonly args: { readonly a: 1; };
    readonly configuration: { readonly "oversample": { readonly argument: "a"; readonly min: 1; readonly max: 8; readonly default: 1 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "fm"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsStereoParams: true; readonly transfersLiveState: true };
  };
  /** Scales, inverts and offsets a control signal. (Pack: core · Category: Modulation & CV) */
  readonly "attenuverter-bias": {
    readonly code: 31;
    readonly args: { readonly a: 1; readonly b: 0; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Uses an audio signal to modulate another signal's frequency. (Pack: core · Category: Shape & FX) */
  readonly "audio-fm": {
    readonly code: 71;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "carrier"; readonly signal: "audio" }, { readonly name: "modulator"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Selects one of two audio inputs with a click-free crossfade. (Pack: core · Category: Mix & routing) */
  readonly "audio-switch": {
    readonly code: 87;
    readonly args: { readonly a: 0; };
    readonly configuration: { readonly "select": { readonly argument: "a"; readonly min: 0; readonly max: 1; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "in-1"; readonly signal: "audio" }, { readonly name: "in-2"; readonly signal: "audio" }, { readonly name: "select"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Synchronizes one audio oscillator to another signal. (Pack: core · Category: Shape & FX) */
  readonly "audio-sync": {
    readonly code: 72;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "carrier"; readonly signal: "audio" }, { readonly name: "modulator"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Zero-latency stereo passthrough probe capturing a lock-free 1024-frame stereo ring buffer and live RMS, peak, and stereo phase correlation meters for inter-stage UI scopes. (Pack: core · Category: Routing & Analysis · Meters: 0: rmsL (linear), 1: rmsR (linear), 2: peakL (linear), 3: peakR (linear), 4: correlation (-1..+1)) */
  readonly "audio-tap": {
    readonly code: 131;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Host-PPQ breakpoint automation lane supporting linear, exponential, S-curve, and step segments, quantized A/B pattern banks (patternSlot), and sample-accurate bar-deadline arrival with glide/atStart/atEnd edges. (Pack: manifold-daw · Category: DAW & Mixing) */
  readonly "automation-lane": {
    readonly code: 145;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "phase"; readonly signal: "control" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "cv"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Atomic stereo 2nd-order RBJ biquad filter (Lowpass, Highpass, Bandpass, Notch, Peak, LowShelf, HighShelf, Allpass) with stereo parameter modulation. (Pack: manifold-fx · Category: Filters & EQ) */
  readonly "biquad": {
    readonly code: 169;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsStereoParams: true; readonly transfersLiveState: true };
  };
  /** Reduces sample precision and rate, with optional XOR or gate processing. (Pack: manifold-fx · Category: Shape & FX) */
  readonly "bit-crusher": {
    readonly code: 44;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "sidechain"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsStereoParams: true };
  };
  /** Physical-modeling Helmholtz stick-slip bowed string waveguide with nut/bridge reflection filters, wooden body formant resonators, and expressive vibrato. (Pack: manifold-synth · Category: Sources) */
  readonly "bowed-string": {
    readonly code: 151;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "exciter"; readonly signal: "audio" }, { readonly name: "gate"; readonly signal: "control" }, { readonly name: "pitchHz"; readonly signal: "control" }, { readonly name: "pressure"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsPanic: true };
  };
  /** Cascadeable 8-stereo-input summing bus with per-channel gain, constant-power pan, click-free mute, solo-in-place, master dB fader, and peak/RMS metering. (Pack: manifold-daw · Category: DAW & Mixing · Meters: 0: peakL, 1: peakR, 2: rmsL, 3: rmsR) */
  readonly "bus-mixer": {
    readonly code: 142;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "ch1"; readonly signal: "audio" }, { readonly name: "ch2"; readonly signal: "audio" }, { readonly name: "ch3"; readonly signal: "audio" }, { readonly name: "ch4"; readonly signal: "audio" }, { readonly name: "ch5"; readonly signal: "audio" }, { readonly name: "ch6"; readonly signal: "audio" }, { readonly name: "ch7"; readonly signal: "audio" }, { readonly name: "ch8"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }, { readonly name: "parameter:16"; readonly signal: "control"; readonly parameter: 16 }, { readonly name: "parameter:17"; readonly signal: "control"; readonly parameter: 17 }, { readonly name: "parameter:18"; readonly signal: "control"; readonly parameter: 18 }, { readonly name: "parameter:19"; readonly signal: "control"; readonly parameter: 19 }, { readonly name: "parameter:20"; readonly signal: "control"; readonly parameter: 20 }, { readonly name: "parameter:21"; readonly signal: "control"; readonly parameter: 21 }, { readonly name: "parameter:22"; readonly signal: "control"; readonly parameter: 22 }, { readonly name: "parameter:23"; readonly signal: "control"; readonly parameter: 23 }, { readonly name: "parameter:24"; readonly signal: "control"; readonly parameter: 24 }, { readonly name: "parameter:25"; readonly signal: "control"; readonly parameter: 25 }, { readonly name: "parameter:26"; readonly signal: "control"; readonly parameter: 26 }, { readonly name: "parameter:27"; readonly signal: "control"; readonly parameter: 27 }, { readonly name: "parameter:28"; readonly signal: "control"; readonly parameter: 28 }, { readonly name: "parameter:29"; readonly signal: "control"; readonly parameter: 29 }, { readonly name: "parameter:30"; readonly signal: "control"; readonly parameter: 30 }, { readonly name: "parameter:31"; readonly signal: "control"; readonly parameter: 31 }, { readonly name: "parameter:32"; readonly signal: "control"; readonly parameter: 32 }];
    readonly outputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Complete console channel strip: input trim, phase invert, HPF, 3-band EQ, constant-power pan, dB fader, click-free mute, pre/post Aux A & B sends, and live peak/RMS/clip meters. (Pack: manifold-daw · Category: DAW & Mixing · Meters: 0: peakL, 1: peakR, 2: rmsL, 3: rmsR, 4: clipped (0|1)) */
  readonly "channel-strip": {
    readonly code: 141;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }];
    readonly outputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "auxA"; readonly signal: "audio" }, { readonly name: "auxB"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Nonlinear chaotic attractor audio oscillator & West-Coast CV generator (Lorenz, Rössler, Chua double-scroll, and Benjolin Rungler shift-register). (Pack: manifold-synth · Category: Sources) */
  readonly "chaos-osc": {
    readonly code: 153;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "sync"; readonly signal: "control" }, { readonly name: "excite"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }, { readonly name: "cv"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Diatonic, modal & extended harmonic chord generator (Triads, 7ths, 9ths, Sus4, Quartal, Drop-2, PowerOct) with smooth automatic voice-leading and clean NoteOff tracking. (Pack: manifold-compose · Category: MIDI & Composition) */
  readonly "chord-engine": {
    readonly code: 157;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }];
    readonly outputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Layers modulated delays to thicken audio, with voice count and stereo spread. (Pack: manifold-fx · Category: Shape & FX) */
  readonly "chorus": {
    readonly code: 35;
    readonly args: { readonly a: 0.6; readonly b: 0.45; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "modCv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsStereoParams: true };
  };
  /** Host-PPQ quantized stereo PCM clip launcher with beat-synced loop region, BPM tempo-warp ratio, de-click boundary crossfades, and one-shot/loop/reverse playback. (Pack: manifold-daw · Category: DAW & Mixing · Meters: 0: playheadNorm (0..1), 1: playing (0|1), 2: peak) */
  readonly "clip-player": {
    readonly code: 143;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "gate"; readonly signal: "control" }, { readonly name: "phase"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }];
    readonly outputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "phase"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly acceptsPcmAsset: true };
  };
  /** A tempo clock with a phase ramp, a tick trigger and a gate per musical division. (Pack: core · Category: Modulation & CV) */
  readonly "clock": {
    readonly code: 89;
    readonly args: { readonly a: 120; readonly b: 2; };
    readonly configuration: { readonly "division": { readonly argument: "b"; readonly min: 0; readonly max: 9; readonly default: 2 }; readonly "tempo": { readonly argument: "a"; readonly min: 20; readonly max: 300; readonly default: 120 }; };
    readonly inputs: readonly [{ readonly name: "reset"; readonly signal: "control" }, { readonly name: "tempo"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }];
    readonly outputs: readonly [{ readonly name: "phase"; readonly signal: "control" }, { readonly name: "tick"; readonly signal: "control" }, { readonly name: "gate"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Comb filter with feedforward and feedback delay paths. (Pack: manifold-fx · Category: Filters & EQ) */
  readonly "comb": {
    readonly code: 93;
    readonly args: { readonly a: 50; };
    readonly configuration: { readonly "maxDelayMs": { readonly argument: "a"; readonly min: 0.1; readonly max: 2000; readonly default: 50 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Stereo/sidechain dynamics compressor with threshold, ratio, attack/release, soft knee, makeup gain, wet mix, sidechain HPF/LPF, and optional config.lookaheadMs (0..10 ms) with automatic PDC reporting. (Pack: manifold-fx · Category: Dynamics · Meters: 0: gainReductionDb (dB, <= 0)) */
  readonly "compressor": {
    readonly code: 24;
    readonly args: { readonly a: 0; };
    readonly configuration: { readonly "lookaheadMs": { readonly argument: "a"; readonly min: 0; readonly max: 10; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "sidechain"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Produces a constant-valued audio signal for offsets and signal calculations. (Pack: core · Category: Sources & voices) */
  readonly "constant": {
    readonly code: 2;
    readonly args: { readonly a: 0; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** A control value any host route can set: OSC or UDP/TCP messages addressed to this node's path, scripts, or the knob. Smoothed. (Pack: core · Category: Network & clock) */
  readonly "control-input": {
    readonly code: 107;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Emits a constant control value, for triggers, gates and numbers. (Pack: core · Category: Modulation & CV) */
  readonly "control-value": {
    readonly code: 82;
    readonly args: { readonly a: 0; };
    readonly configuration: { readonly "value": { readonly argument: "a"; readonly min: -1000000; readonly max: 1000000; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Uniform-partitioned FFT stereo impulse-response convolver accepting user STEREO_PCM IRs plus 4 built-in studio IRs (ConcertHall, StudioPlate, SpringTank, GuitarCab4x12). (Pack: manifold-fx · Category: Space & Reverb) */
  readonly "convolver": {
    readonly code: 148;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly acceptsPcmAsset: true };
  };
  /** 4-stereo-input equal-power A/B/C/D stem & DAW monitor controller with Dim (-20 dB), Mono Sum check, Solo-Side check, output trim, and click-free mute. (Pack: manifold-daw · Category: DAW & Mixing) */
  readonly "crossfade-router": {
    readonly code: 147;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "a"; readonly signal: "audio" }, { readonly name: "b"; readonly signal: "audio" }, { readonly name: "c"; readonly signal: "audio" }, { readonly name: "d"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }];
    readonly outputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Blends two audio sources with an equal power curve. (Pack: core · Category: Mix & routing) */
  readonly "crossfader": {
    readonly code: 8;
    readonly args: { readonly a: 0; readonly b: 1; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "a"; readonly signal: "audio" }, { readonly name: "b"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Compares control signals and emits the result. (Pack: core · Category: Modulation & CV) */
  readonly "cv-compare": {
    readonly code: 68;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "gate"; readonly signal: "control" }, { readonly name: "trig"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Converts control values between dB, linear, MIDI note, Hz, semitones, ratio, ms and polarity. (Pack: core · Category: Modulation & CV) */
  readonly "cv-convert": {
    readonly code: 88;
    readonly args: { readonly a: 0; };
    readonly configuration: { readonly "mode": { readonly argument: "a"; readonly min: 0; readonly max: 9; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Reshapes a control signal with exponential, logarithmic, S or inverted curves. (Pack: core · Category: Modulation & CV) */
  readonly "cv-curve": {
    readonly code: 85;
    readonly args: { readonly a: 0; readonly b: 1; };
    readonly configuration: { readonly "amount": { readonly argument: "b"; readonly min: 0; readonly max: 1; readonly default: 1 }; readonly "shape": { readonly argument: "a"; readonly min: 0; readonly max: 4; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** One-block control delay exempt from graph ordering: the explicit way to feed a value back upstream, such as an envelope level into a voice allocator. (Pack: core · Category: Modulation & CV) */
  readonly "cv-feedback": {
    readonly code: 97;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "cv"; readonly signal: "control" }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Adds, subtracts, multiplies, divides, limits or averages two control signals. (Pack: core · Category: Modulation & CV) */
  readonly "cv-math": {
    readonly code: 84;
    readonly args: { readonly a: 0; readonly b: 0; };
    readonly configuration: { readonly "constant": { readonly argument: "b"; readonly min: -1000000; readonly max: 1000000; readonly default: 0 }; readonly "operation": { readonly argument: "a"; readonly min: 0; readonly max: 7; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "a"; readonly signal: "control" }, { readonly name: "b"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Blends control signals together. (Pack: core · Category: Modulation & CV) */
  readonly "cv-mix": {
    readonly code: 33;
    readonly args: { readonly a: 1; readonly b: 0.5; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "in-1"; readonly signal: "control" }, { readonly name: "in-2"; readonly signal: "control" }, { readonly name: "in-3"; readonly signal: "control" }, { readonly name: "in-4"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Snaps continuous CV (semitones/MIDI or Hz) to the nearest degree of a musical scale (Chromatic, Major, Minor, Dorian, Phrygian, Pentatonic, Harmonic Minor, Whole Tone). (Pack: manifold-synth · Category: Modulation & CV) */
  readonly "cv-quantizer": {
    readonly code: 163;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "in"; readonly signal: "control" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }, { readonly name: "changed"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Maps a control signal into a chosen range. (Pack: core · Category: Modulation & CV) */
  readonly "cv-range": {
    readonly code: 69;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Routes one of eight control inputs to the output. (Pack: core · Category: Modulation & CV) */
  readonly "cv-select": {
    readonly code: 86;
    readonly args: { readonly a: 0; };
    readonly configuration: { readonly "select": { readonly argument: "a"; readonly min: 0; readonly max: 7; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "in-1"; readonly signal: "control" }, { readonly name: "in-2"; readonly signal: "control" }, { readonly name: "in-3"; readonly signal: "control" }, { readonly name: "in-4"; readonly signal: "control" }, { readonly name: "in-5"; readonly signal: "control" }, { readonly name: "in-6"; readonly signal: "control" }, { readonly name: "in-7"; readonly signal: "control" }, { readonly name: "in-8"; readonly signal: "control" }, { readonly name: "select"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Removes DC offset from stereo audio with a one-pole high-pass blocker. (Pack: core · Category: Shape & FX) */
  readonly "dc-blocker": {
    readonly code: 110;
    readonly args: { readonly a: 20; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Causal neural DDSP control decoder emitting block-interpolated SignalKind::Partials (up to 32 anti-aliased harmonics) alongside synchronized 65-band overlap-add filtered noise, driven by MIDI, CV, or causal MPM audio tracking. (Pack: manifold-neural · Category: Neural Audio · Meters: 0: f0Hz, 1: loudness (0..1), 2: voicedGate (0|1)) */
  readonly "ddsp-voice": {
    readonly code: 199;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "pitch"; readonly signal: "control" }, { readonly name: "loudness"; readonly signal: "control" }, { readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }];
    readonly outputs: readonly [{ readonly name: "partials"; readonly signal: "partials" }, { readonly name: "noise"; readonly signal: "audio" }, { readonly name: "f0Out"; readonly signal: "control" }, { readonly name: "loudnessOut"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Short modulatable stereo fractional delay line for plucks, flangers, and Haas width. (Pack: core · Category: Time & space) */
  readonly "delay": {
    readonly code: 112;
    readonly args: { readonly a: 200; };
    readonly configuration: { readonly "maxDelayMs": { readonly argument: "a"; readonly min: 1; readonly max: 2000; readonly default: 200 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Atomic CV-addressed fractional circular delay and scrub buffer with Varispeed (cubic Hermite) and Crossfade modes, stereo parameter modulation, and ring freeze. (Pack: manifold-fx · Category: Time & Space) */
  readonly "delay-tap": {
    readonly code: 177;
    readonly args: { readonly a: 2000; };
    readonly configuration: { readonly "maxDelayMs": { readonly argument: "a"; readonly min: 10; readonly max: 8000; readonly default: 2000 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsStereoParams: true; readonly transfersLiveState: true };
  };
  /** 2-8 stage modulated 4-channel Hadamard scattering diffuser for transient smearing and lush reverb clouds. (Pack: manifold-fx · Category: Time & Space) */
  readonly "diffuser": {
    readonly code: 123;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  /** Adds nonlinear saturation with drive and wet mix controls. (Pack: manifold-fx · Category: Shape & FX) */
  readonly "distortion": {
    readonly code: 17;
    readonly args: { readonly a: 2; readonly b: 0.7; };
    readonly configuration: { readonly "oversample": { readonly argument: "a"; readonly min: 1; readonly max: 8; readonly default: 2 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsStereoParams: true; readonly transfersLiveState: true };
  };
  /** 16-tap stereo geometric early reflections generator with 6 room models, pre-delay, wall damping, and stereo width. (Pack: manifold-fx · Category: Time & Space) */
  readonly "early-reflections": {
    readonly code: 124;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  /** Turns threshold crossings into rise and fall triggers and a state gate. (Pack: core · Category: Modulation & CV) */
  readonly "edge-detector": {
    readonly code: 91;
    readonly args: { readonly a: 0.5; readonly b: 0; };
    readonly configuration: { readonly "holdMs": { readonly argument: "b"; readonly min: 0; readonly max: 1000; readonly default: 0 }; readonly "threshold": { readonly argument: "a"; readonly min: -1; readonly max: 1; readonly default: 0.5 }; };
    readonly inputs: readonly [{ readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "rise"; readonly signal: "control" }, { readonly name: "fall"; readonly signal: "control" }, { readonly name: "state"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Turns audio level into a control signal, with attack, release and peak or RMS detection. (Pack: core · Category: Modulation & CV) */
  readonly "envelope-control": {
    readonly code: 23;
    readonly args: { readonly a: 10; readonly b: 120; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Passes audio through while measuring its level. Use Audio envelope when you need a connectable control output. (Pack: core · Category: Sound analysis) */
  readonly "envelope-follower": {
    readonly code: 22;
    readonly args: { readonly a: 10; readonly b: 120; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Shapes audio with eight configurable EQ bands. (Pack: manifold-spectral · Category: Filters & EQ · Meters: 0..63: magnitudeResponseDb (20 Hz..20 kHz log-spaced)) */
  readonly "eq8": {
    readonly code: 36;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }, { readonly name: "parameter:16"; readonly signal: "control"; readonly parameter: 16 }, { readonly name: "parameter:17"; readonly signal: "control"; readonly parameter: 17 }, { readonly name: "parameter:18"; readonly signal: "control"; readonly parameter: 18 }, { readonly name: "parameter:19"; readonly signal: "control"; readonly parameter: 19 }, { readonly name: "parameter:20"; readonly signal: "control"; readonly parameter: 20 }, { readonly name: "parameter:21"; readonly signal: "control"; readonly parameter: 21 }, { readonly name: "parameter:22"; readonly signal: "control"; readonly parameter: 22 }, { readonly name: "parameter:23"; readonly signal: "control"; readonly parameter: 23 }, { readonly name: "parameter:24"; readonly signal: "control"; readonly parameter: 24 }, { readonly name: "parameter:25"; readonly signal: "control"; readonly parameter: 25 }, { readonly name: "parameter:26"; readonly signal: "control"; readonly parameter: 26 }, { readonly name: "parameter:27"; readonly signal: "control"; readonly parameter: 27 }, { readonly name: "parameter:28"; readonly signal: "control"; readonly parameter: 28 }, { readonly name: "parameter:29"; readonly signal: "control"; readonly parameter: 29 }, { readonly name: "parameter:30"; readonly signal: "control"; readonly parameter: 30 }, { readonly name: "parameter:31"; readonly signal: "control"; readonly parameter: 31 }, { readonly name: "parameter:32"; readonly signal: "control"; readonly parameter: 32 }, { readonly name: "parameter:33"; readonly signal: "control"; readonly parameter: 33 }, { readonly name: "parameter:34"; readonly signal: "control"; readonly parameter: 34 }, { readonly name: "parameter:35"; readonly signal: "control"; readonly parameter: 35 }, { readonly name: "parameter:36"; readonly signal: "control"; readonly parameter: 36 }, { readonly name: "parameter:37"; readonly signal: "control"; readonly parameter: 37 }, { readonly name: "parameter:38"; readonly signal: "control"; readonly parameter: 38 }, { readonly name: "parameter:39"; readonly signal: "control"; readonly parameter: 39 }, { readonly name: "parameter:40"; readonly signal: "control"; readonly parameter: 40 }, { readonly name: "parameter:41"; readonly signal: "control"; readonly parameter: 41 }, { readonly name: "parameter:42"; readonly signal: "control"; readonly parameter: 42 }, { readonly name: "parameter:43"; readonly signal: "control"; readonly parameter: 43 }, { readonly name: "parameter:44"; readonly signal: "control"; readonly parameter: 44 }, { readonly name: "parameter:45"; readonly signal: "control"; readonly parameter: 45 }, { readonly name: "parameter:46"; readonly signal: "control"; readonly parameter: 46 }, { readonly name: "parameter:47"; readonly signal: "control"; readonly parameter: 47 }, { readonly name: "parameter:48"; readonly signal: "control"; readonly parameter: 48 }, { readonly name: "parameter:49"; readonly signal: "control"; readonly parameter: 49 }, { readonly name: "parameter:50"; readonly signal: "control"; readonly parameter: 50 }, { readonly name: "parameter:51"; readonly signal: "control"; readonly parameter: 51 }, { readonly name: "parameter:52"; readonly signal: "control"; readonly parameter: 52 }, { readonly name: "parameter:53"; readonly signal: "control"; readonly parameter: 53 }, { readonly name: "parameter:54"; readonly signal: "control"; readonly parameter: 54 }, { readonly name: "parameter:55"; readonly signal: "control"; readonly parameter: 55 }, { readonly name: "parameter:56"; readonly signal: "control"; readonly parameter: 56 }, { readonly name: "parameter:57"; readonly signal: "control"; readonly parameter: 57 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  /** Bjorklund Euclidean rhythm generator (E(k, n)) synced to host PPQ with rotation, accents, swing, and MIDI + Gate/Velocity CV. Seed zero replays the original chance stream on reset. Positive seeds repeat decisions by grid step. (Pack: manifold-compose · Category: MIDI & Composition) */
  readonly "euclidean-seq": {
    readonly code: 154;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "trigger"; readonly signal: "control" }, { readonly name: "reset"; readonly signal: "control" }, { readonly name: "select"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }];
    readonly outputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "gate"; readonly signal: "control" }, { readonly name: "velocity"; readonly signal: "control" }, { readonly name: "phase"; readonly signal: "control" }, { readonly name: "step"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Advance an index on rising edges and pulse on wrap. Reset wins simultaneous edges. (Pack: manifold-compose · Category: MIDI & Composition) */
  readonly "event-counter": {
    readonly code: 175;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "clock"; readonly signal: "control" }, { readonly name: "reset"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "index"; readonly signal: "control" }, { readonly name: "wrap"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  /** Generates pitched audio with unison, sync, shaping and additive modes. (Pack: core · Category: Sources & voices) */
  readonly "extended-oscillator": {
    readonly code: 73;
    readonly args: { readonly a: 220; readonly b: 0; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "sync"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }, { readonly name: "parameter:16"; readonly signal: "control"; readonly parameter: 16 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** 8-channel Jot FDN reverb tank with Hadamard/Householder/Plate topologies, 3-band RT60 damping, 8-phase mod, freeze, and open stereo insert loop. (Pack: manifold-fx · Category: Time & Space) */
  readonly "fdn-tank": {
    readonly code: 125;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "insert"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }, { readonly name: "parameter:16"; readonly signal: "control"; readonly parameter: 16 }, { readonly name: "parameter:17"; readonly signal: "control"; readonly parameter: 17 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }, { readonly name: "send"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  /** DAG-safe cubic-Hermite audio feedback bus reader (block-size invariant, >=0.75 ms delay). (Pack: core · Category: Time & Space) */
  readonly "feedback-return": {
    readonly code: 121;
    readonly args: { readonly a: 0; readonly b: 2000; };
    readonly configuration: { readonly "busId": { readonly argument: "a"; readonly min: 0; readonly max: 63; readonly default: 0 }; readonly "maxDelayMs": { readonly argument: "b"; readonly min: 10; readonly max: 5000; readonly default: 2000 }; };
    readonly inputs: readonly [{ readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** DAG-safe sample-accurate audio feedback bus writer with DC blocker, soft drive, and freeze. (Pack: core · Category: Time & Space) */
  readonly "feedback-send": {
    readonly code: 120;
    readonly args: { readonly a: 0; readonly b: 2000; };
    readonly configuration: { readonly "busId": { readonly argument: "a"; readonly min: 0; readonly max: 63; readonly default: 0 }; readonly "maxDelayMs": { readonly argument: "b"; readonly min: 10; readonly max: 5000; readonly default: 2000 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Sample-stepped single-sample feedback loop (1-sample z^-1 to 4096-sample waveguide) with TPT damping and soft saturation. (Pack: core · Category: Filters & EQ) */
  readonly "feedback-zone": {
    readonly code: 119;
    readonly args: { readonly a: 2048; };
    readonly configuration: { readonly "maxDelaySamples": { readonly argument: "a"; readonly min: 1; readonly max: 4096; readonly default: 2048 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Passes audio through and measures a 32-band logarithmic FFT spectrum readable via readMeters(key, 32). Always active even when wired as a side-branch tap. (Pack: manifold-spectral · Category: Sound analysis · Meters: 0..63: bandMagnitude (log-spaced), 64: peakHz) */
  readonly "fft-spectrum": {
    readonly code: 28;
    readonly args: { readonly a: 0.45; readonly b: -72; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Multiplies audio by a fixed gain factor. (Pack: core · Category: Mix & routing) */
  readonly "fixed-gain": {
    readonly code: 67;
    readonly args: { readonly a: 4; };
    readonly configuration: { readonly "gain": { readonly argument: "a"; readonly min: -4; readonly max: 4; readonly default: 4 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Composable thru-zero linear PM / Yamaha TX81Z FM operator with 8 waveforms, ratio/fixed tuning, DX7 2-sample averaged self-PM feedback, and hard sync. (Pack: manifold-synth · Category: Sources) */
  readonly "fm-operator": {
    readonly code: 130;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "pm"; readonly signal: "audio" }, { readonly name: "sync"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  /** Dual-band max-rE First-Order Ambisonics headphone binaural decoder with Woodworth spherical-head ITD, contralateral head-shadowing ILD, and elevation/front-back pinna cues. (Pack: manifold-spatial · Category: Spatial & Ambisonics) */
  readonly "foa-binaural": {
    readonly code: 136;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "foa"; readonly signal: "ambisonics" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Dual-band max-rE First-Order Ambisonics speaker & virtual-microphone decoder (Stereo Cardioid, Blumlein, Mid-Side, Quad, and 5.1 Surround). (Pack: manifold-spatial · Category: Spatial & Ambisonics) */
  readonly "foa-decoder": {
    readonly code: 137;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "foa"; readonly signal: "ambisonics" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "rear"; readonly signal: "audio" }, { readonly name: "centerLfe"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** First-Order Ambisonics (ACN/SN3D) 3D encoder with azimuth, elevation, stereo spread, inverse-distance rolloff, air absorption, and smooth Doppler delay. (Pack: manifold-spatial · Category: Spatial & Ambisonics) */
  readonly "foa-encoder": {
    readonly code: 134;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "foa"; readonly signal: "ambisonics" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Cascadeable 4-bus First-Order Ambisonics soundfield mixer with smoothed per-bus gains and master trim. (Pack: manifold-spatial · Category: Spatial & Ambisonics) */
  readonly "foa-mixer": {
    readonly code: 138;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "a"; readonly signal: "ambisonics" }, { readonly name: "b"; readonly signal: "ambisonics" }, { readonly name: "c"; readonly signal: "ambisonics" }, { readonly name: "d"; readonly signal: "ambisonics" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "foa"; readonly signal: "ambisonics" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** True 3D First-Order Ambisonics 8-line Jot-RT60 FDN reverb with cube-vertex directional early reflections, Walsh-Hadamard mixing, damping, and optional tail swirl. (Pack: manifold-spatial · Category: Spatial & Ambisonics) */
  readonly "foa-reverb": {
    readonly code: 139;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "foa"; readonly signal: "ambisonics" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }];
    readonly outputs: readonly [{ readonly name: "foa"; readonly signal: "ambisonics" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Energy-preserving 3D Euler soundfield rotator (yaw, pitch, roll) on First-Order Ambisonics buses for head-tracking, VR cameras, and spatial motion. (Pack: manifold-spatial · Category: Spatial & Ambisonics) */
  readonly "foa-rotator": {
    readonly code: 135;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "foa"; readonly signal: "ambisonics" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "foa"; readonly signal: "ambisonics" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Shapes audio with vowel resonances, pitch shift, resonance and drive. (Pack: manifold-fx · Category: Filters & EQ) */
  readonly "formant-filter": {
    readonly code: 46;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsStereoParams: true };
  };
  /** Arms a commit of a bar count and fires it when that time has elapsed. (Pack: manifold-looper · Category: Looping) */
  readonly "forward-commit-scheduler": {
    readonly code: 81;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "arm"; readonly signal: "control" }, { readonly name: "clear"; readonly signal: "control" }, { readonly name: "tempo"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "armed"; readonly signal: "control" }, { readonly name: "fire"; readonly signal: "control" }, { readonly name: "progress"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  /** Shifts every frequency by a fixed number of hertz with a dry/wet mix. (Pack: manifold-fx · Category: Shape & FX) */
  readonly "frequency-shift": {
    readonly code: 95;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Changes audio level with a live gain parameter. (Pack: core · Category: Mix & routing) */
  readonly "gain": {
    readonly code: 3;
    readonly args: { readonly a: 0.7; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Calibrated CV-in to CV-out dynamics transfer curve (DownwardComp, UpwardComp, Expander, Hysteretic Gate, Limiter) decoupled from any detector or crossover. (Pack: manifold-fx · Category: Dynamics & Shaping) */
  readonly "gain-computer": {
    readonly code: 170;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "level"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "gain"; readonly signal: "control" }, { readonly name: "gainDb"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Resynthesizes audio as overlapping grains. (Pack: manifold-spectral · Category: Time & spectral) */
  readonly "granulator": {
    readonly code: 51;
    readonly args: { readonly a: 0; readonly b: 0; };
    readonly configuration: { readonly "immediateFirstGrain": { readonly argument: "b"; readonly min: 0; readonly max: 1; readonly default: 0 }; readonly "resetSeed": { readonly argument: "a"; readonly min: 0; readonly max: 16777215; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }, { readonly name: "cloudActivity"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly acceptsPcmAsset: true; readonly supportsAtomicParameterCommit: true; readonly transfersState: true };
  };
  /** Shared 88-key modal keyboard with finite hammer contact, sympathetic bridge coupling, variable dampers, sostenuto and soft pedal. (Pack: manifold-synth · Category: Sources) */
  readonly "hammer-bank": {
    readonly code: 191;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "exciter"; readonly signal: "audio" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "pitchNote"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsNoteOccurrenceId: true; readonly supportsPanic: true; readonly transfersLiveState: true };
  };
  /** F0-locked Hilbert SSB harmonic overtone ratio shifter and pitch-tracked phase/frequency modulation mangler. (Pack: manifold-spectral · Category: Spectral & Additive) */
  readonly "harmonic-fm-shifter": {
    readonly code: 166;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "detectedHz"; readonly signal: "control" }, { readonly name: "harmonicsCv"; readonly signal: "control" }, { readonly name: "ratioCv"; readonly signal: "control" }, { readonly name: "fmCv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** 12-pole phase-difference allpass Hilbert network outputting an exact 90-degree stereo analytic pair (inPhase, quadrature) with continuous phaseDeg rotation. (Pack: manifold-fx · Category: Spectral & Additive) */
  readonly "hilbert-transform": {
    readonly code: 171;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "inPhase"; readonly signal: "audio" }, { readonly name: "quadrature"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsStereoParams: true; readonly transfersLiveState: true };
  };
  /** Reads the audio supplied to the device by its host. (Pack: core · Category: Sources & voices) */
  readonly "input.raw": {
    readonly code: 0;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Reads an auxiliary host audio input for sidechain processing. (Pack: core · Category: Sources & voices) */
  readonly "input.sidechain": {
    readonly code: 65;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Main's keytrack: a voice frequency becomes a wave frequency, a sample speed ratio and a semitone offset by mode (wave, sample, both) around a root note. (Pack: core · Category: Modulation & CV) */
  readonly "keytrack": {
    readonly code: 103;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "pitch"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "frequency"; readonly signal: "control" }, { readonly name: "ratio"; readonly signal: "control" }, { readonly name: "semitones"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Generates a repeating low frequency modulation signal. (Pack: core · Category: Modulation & CV) */
  readonly "lfo": {
    readonly code: 14;
    readonly args: { readonly a: 2; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }, { readonly name: "inv"; readonly signal: "control" }, { readonly name: "uni"; readonly signal: "control" }, { readonly name: "phase"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Limits audio peaks to a threshold, with release, makeup gain and soft clipping. When softClip > 0, the post-limiter tanh knee rounds peaks below thresholdDb by 20*log10(1 - 0.75*softClip*(1 - tanh(1))) (approx. -0.33 dB at default softClip=0.2, -0.51 dB at 0.32, -1.71 dB at 1.0); set softClip=0 for an exact thresholdDb brickwall ceiling. Place any dcBlocker BEFORE a brickwall limiter (never after), as IIR phase rotation on hard-clipped sub buses can cause >+1 dB peak overshoot. (Pack: manifold-fx · Category: Dynamics · Meters: 0: gainReductionDb (dB, <= 0)) */
  readonly "limiter": {
    readonly code: 25;
    readonly args: { readonly a: 2; readonly b: 1; };
    readonly configuration: { readonly "lookaheadMs": { readonly argument: "a"; readonly min: 0; readonly max: 10; readonly default: 2 }; readonly "truePeak": { readonly argument: "b"; readonly min: 0; readonly max: 1; readonly default: 1 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Crossfades linearly between two audio inputs. (Pack: core · Category: Mix & routing) */
  readonly "linear-blend": {
    readonly code: 5;
    readonly args: { readonly a: 0.5; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "a"; readonly signal: "audio" }, { readonly name: "b"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** The host's Ableton Link session as phase, beat and bar ticks, a gate, tempo and play state, run at audio rate between snapshots. (Pack: core · Category: Network & clock) */
  readonly "link-clock": {
    readonly code: 108;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "phase"; readonly signal: "control" }, { readonly name: "beat"; readonly signal: "control" }, { readonly name: "bar"; readonly signal: "control" }, { readonly name: "gate"; readonly signal: "control" }, { readonly name: "tempo"; readonly signal: "control" }, { readonly name: "playing"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Records, plays and overdubs a live audio loop. (Pack: manifold-looper · Category: Time & spectral) */
  readonly "loop-capture": {
    readonly code: 20;
    readonly args: { readonly a: 2; readonly b: 1; };
    readonly configuration: { readonly "capacitySeconds": { readonly argument: "a"; readonly min: 0;  readonly default: 2 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly acceptsPcmAsset: true; readonly captureRing: true; readonly transfersState: true };
  };
  /** Captures audio continuously and plays a committed loop with speed, direction, overdub and seek. (Pack: manifold-looper · Category: Looping · Meters: 0: positionSamples, 1: bars, 2: playing (0|1), 3: lengthSamples, 4: pending, 5: canUndo (0|1), 6: pendingAction (0=idle,1=play,2=stop,3=mute,4=clear)) */
  readonly "loop-layer": {
    readonly code: 74;
    readonly args: { readonly a: 30; };
    readonly configuration: { readonly "capacitySeconds": { readonly argument: "a"; readonly min: 0;  readonly default: 30 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "commit"; readonly signal: "control" }, { readonly name: "play"; readonly signal: "control" }, { readonly name: "stop"; readonly signal: "control" }, { readonly name: "clear"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }, { readonly name: "position"; readonly signal: "control" }, { readonly name: "bars"; readonly signal: "control" }, { readonly name: "playing"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly acceptsPcmAsset: true; readonly loopLayer: true; readonly transfersState: true };
  };
  /** Broadcast ITU-R BS.1770-4 / EBU R128 loudness meter measuring K-weighted Momentary/Short-Term/Integrated LUFS, 4x oversampled True Peak dBTP, Stereo Correlation, and Crest Factor. (Pack: manifold-daw · Category: DAW & Mixing · Meters: 0: momentaryLufs, 1: shortTermLufs, 2: integratedLufs, 3: truePeakDbtp, 4: correlation (-1..+1), 5: peakL, 6: peakR, 7: crestDb) */
  readonly "loudness-meter": {
    readonly code: 146;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Combines the voices used by the authored Main instrument. (Pack: manifold-main · Category: Sources & voices) */
  readonly "main-voice-bank": {
    readonly code: 64;
    readonly args: { readonly a: 9; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }, { readonly name: "parameter:16"; readonly signal: "control"; readonly parameter: 16 }, { readonly name: "parameter:17"; readonly signal: "control"; readonly parameter: 17 }, { readonly name: "parameter:18"; readonly signal: "control"; readonly parameter: 18 }, { readonly name: "parameter:19"; readonly signal: "control"; readonly parameter: 19 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly acceptsPcmAsset: true; readonly partialTargetSlots: 2; readonly supportsPanic: true; readonly transfersState: true };
  };
  /** First-order Markov-chain generative melody composer with tonic gravity, stepwise/leap bias, rest probability, phrase memory, and custom 8x8 transition matrix uploads. (Pack: manifold-compose · Category: MIDI & Composition) */
  readonly "markov-melody": {
    readonly code: 158;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "trigger"; readonly signal: "control" }, { readonly name: "reset"; readonly signal: "control" }, { readonly name: "select"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }];
    readonly outputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "pitchCv"; readonly signal: "control" }, { readonly name: "gate"; readonly signal: "control" }, { readonly name: "phase"; readonly signal: "control" }, { readonly name: "step"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Physical Chladni modal drum & percussion synthesizer driven by 12 Bessel-function membrane modes, impact tension pitch drop, radial strike position, and snare wire rattle. (Pack: manifold-synth · Category: Sources) */
  readonly "membrane-drum": {
    readonly code: 152;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "exciter"; readonly signal: "audio" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "pitchHz"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Zero-crossing-anchored dual-head stereo micro-looper with continuous signed speed (forward/reverse), Hann overlap crossfade, stereo modulation, freeze hold, and optional config.keepHistoryWarm for muted sends under idleSleep. (Pack: manifold-fx · Category: Time & Space) */
  readonly "micro-looper": {
    readonly code: 178;
    readonly args: { readonly a: 0.6; readonly b: 0; };
    readonly configuration: { readonly "keepHistoryWarm": { readonly argument: "b"; readonly min: 0; readonly max: 1; readonly default: 0 }; readonly "maxLoopSeconds": { readonly argument: "a"; readonly min: 0.6; readonly max: 4; readonly default: 0.6 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsStereoParams: true; readonly transfersLiveState: true };
  };
  /** Scala & non-Western microtonal pitch mapper (12-TET, 5-Limit Just, Pythagorean, 19-TET, 24-TET Maqam, 31-TET, Bohlen-Pierce, Slendro, plus custom cent tables) outputting MPE MIDI + exact freqHz CV. (Pack: manifold-compose · Category: MIDI & Composition) */
  readonly "microtonal-mapper": {
    readonly code: 159;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "freqHz"; readonly signal: "control" }, { readonly name: "gate"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Encodes stereo to mid/side with width, or decodes mid/side back to stereo. (Pack: manifold-fx · Category: Mix & routing) */
  readonly "mid-side": {
    readonly code: 83;
    readonly args: { readonly a: 0; readonly b: 1; };
    readonly configuration: { readonly "mode": { readonly argument: "a"; readonly min: 0; readonly max: 1; readonly default: 0 }; readonly "width": { readonly argument: "b"; readonly min: 0; readonly max: 2; readonly default: 1 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Composable 32-note arpeggiator with orthogonal direction/octave/latch/sync modes, glitch-free bypass, external trigger & select CV seams, and step phase/index outputs. (Pack: core · Category: MIDI) */
  readonly "midi-arpeggiator": {
    readonly code: 59;
    readonly args: { readonly a: 8; readonly b: 0; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "select"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "midi" }, { readonly name: "phase"; readonly signal: "control" }, { readonly name: "step"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** The MIDI pitch wheel as a smoothed −1–1 control signal. (Pack: core · Category: Modulation & CV) */
  readonly "midi-bend": {
    readonly code: 106;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** One MIDI controller number (any or one channel) as a smoothed 0–1 control signal. (Pack: core · Category: Modulation & CV) */
  readonly "midi-cc": {
    readonly code: 105;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Splits one MIDI stream into a matching channel output and an other output. (Pack: core · Category: MIDI) */
  readonly "midi-channel-split": {
    readonly code: 117;
    readonly args: { readonly a: 0; };
    readonly configuration: { readonly "channel": { readonly argument: "a"; readonly min: 0; readonly max: 15; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "match"; readonly signal: "midi" }, { readonly name: "other"; readonly signal: "midi" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Host-PPQ synced MIDI pattern with configurable 1/8 (default) or 1/16 MPC swingGrid (preserving swung legato note durations), transpose, velocity/gate scaling, live note editing, and 2..16 quantized patternSlot banks. (Pack: manifold-daw · Category: DAW & Mixing) */
  readonly "midi-clip": {
    readonly code: 144;
    readonly args: { readonly a: 2; };
    readonly configuration: { readonly "slots": { readonly argument: "a"; readonly min: 2; readonly max: 16; readonly default: 2 }; };
    readonly inputs: readonly [{ readonly name: "phase"; readonly signal: "control" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }];
    readonly outputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "phase"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Receives host MIDI notes and sends them along MIDI connections. (Pack: core · Category: MIDI) */
  readonly "midi-input": {
    readonly code: 54;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "midi" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Merges up to four MIDI inputs with reference-counted note tracking. (Pack: core · Category: MIDI) */
  readonly "midi-merge": {
    readonly code: 116;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "in-1"; readonly signal: "midi" }, { readonly name: "in-2"; readonly signal: "midi" }, { readonly name: "in-3"; readonly signal: "midi" }, { readonly name: "in-4"; readonly signal: "midi" }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "midi" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Passes notes inside or outside a chosen pitch range while tracking held notes. (Pack: core · Category: MIDI) */
  readonly "midi-note-filter": {
    readonly code: 56;
    readonly args: { readonly a: 36; readonly b: 96; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "midi" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Splits a MIDI keyboard around a split note into low and high outputs. (Pack: core · Category: MIDI) */
  readonly "midi-note-split": {
    readonly code: 118;
    readonly args: { readonly a: 60; };
    readonly configuration: { readonly "splitNote": { readonly argument: "a"; readonly min: 0; readonly max: 127; readonly default: 60 }; };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "low"; readonly signal: "midi" }, { readonly name: "high"; readonly signal: "midi" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Routes processed MIDI events back to the host MIDI output port. (Pack: core · Category: MIDI) */
  readonly "midi-output": {
    readonly code: 115;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }];
    readonly outputs: readonly [];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Moves incoming notes onto a musical scale with a chosen root and direction. (Pack: core · Category: MIDI) */
  readonly "midi-scale-quantizer": {
    readonly code: 57;
    readonly args: { readonly a: 0; readonly b: 1; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "midi" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Selects one of two MIDI inputs and releases held notes cleanly on switch. (Pack: core · Category: MIDI) */
  readonly "midi-switch": {
    readonly code: 109;
    readonly args: { readonly a: 0; };
    readonly configuration: { readonly "select": { readonly argument: "a"; readonly min: 0; readonly max: 1; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "in-1"; readonly signal: "midi" }, { readonly name: "in-2"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "midi" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Shifts incoming MIDI note pitches. (Pack: core · Category: MIDI) */
  readonly "midi-transpose": {
    readonly code: 55;
    readonly args: { readonly a: 0; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "midi" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Reshapes note velocity with amount, curve and offset. (Pack: core · Category: MIDI) */
  readonly "midi-velocity-mapper": {
    readonly code: 58;
    readonly args: { readonly a: 1; readonly b: 0; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "midi" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Mixes multiple audio inputs with level and pan controls. (Pack: core · Category: Mix & routing) */
  readonly "mixer": {
    readonly code: 9;
    readonly args: { readonly a: 32; readonly b: 1; };
    readonly configuration: { readonly "inputs": { readonly argument: "a"; readonly min: 1;  readonly default: 32 }; };
    readonly inputs: readonly [{ readonly name: "in-1"; readonly signal: "audio" }, { readonly name: "in-2"; readonly signal: "audio" }, { readonly name: "in-3"; readonly signal: "audio" }, { readonly name: "in-4"; readonly signal: "audio" }, { readonly name: "in-5"; readonly signal: "audio" }, { readonly name: "in-6"; readonly signal: "audio" }, { readonly name: "in-7"; readonly signal: "audio" }, { readonly name: "in-8"; readonly signal: "audio" }, { readonly name: "in-9"; readonly signal: "audio" }, { readonly name: "in-10"; readonly signal: "audio" }, { readonly name: "in-11"; readonly signal: "audio" }, { readonly name: "in-12"; readonly signal: "audio" }, { readonly name: "in-13"; readonly signal: "audio" }, { readonly name: "in-14"; readonly signal: "audio" }, { readonly name: "in-15"; readonly signal: "audio" }, { readonly name: "in-16"; readonly signal: "audio" }, { readonly name: "in-17"; readonly signal: "audio" }, { readonly name: "in-18"; readonly signal: "audio" }, { readonly name: "in-19"; readonly signal: "audio" }, { readonly name: "in-20"; readonly signal: "audio" }, { readonly name: "in-21"; readonly signal: "audio" }, { readonly name: "in-22"; readonly signal: "audio" }, { readonly name: "in-23"; readonly signal: "audio" }, { readonly name: "in-24"; readonly signal: "audio" }, { readonly name: "in-25"; readonly signal: "audio" }, { readonly name: "in-26"; readonly signal: "audio" }, { readonly name: "in-27"; readonly signal: "audio" }, { readonly name: "in-28"; readonly signal: "audio" }, { readonly name: "in-29"; readonly signal: "audio" }, { readonly name: "in-30"; readonly signal: "audio" }, { readonly name: "in-31"; readonly signal: "audio" }, { readonly name: "in-32"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }, { readonly name: "parameter:16"; readonly signal: "control"; readonly parameter: 16 }, { readonly name: "parameter:17"; readonly signal: "control"; readonly parameter: 17 }, { readonly name: "parameter:18"; readonly signal: "control"; readonly parameter: 18 }, { readonly name: "parameter:19"; readonly signal: "control"; readonly parameter: 19 }, { readonly name: "parameter:20"; readonly signal: "control"; readonly parameter: 20 }, { readonly name: "parameter:21"; readonly signal: "control"; readonly parameter: 21 }, { readonly name: "parameter:22"; readonly signal: "control"; readonly parameter: 22 }, { readonly name: "parameter:23"; readonly signal: "control"; readonly parameter: 23 }, { readonly name: "parameter:24"; readonly signal: "control"; readonly parameter: 24 }, { readonly name: "parameter:25"; readonly signal: "control"; readonly parameter: 25 }, { readonly name: "parameter:26"; readonly signal: "control"; readonly parameter: 26 }, { readonly name: "parameter:27"; readonly signal: "control"; readonly parameter: 27 }, { readonly name: "parameter:28"; readonly signal: "control"; readonly parameter: 28 }, { readonly name: "parameter:29"; readonly signal: "control"; readonly parameter: 29 }, { readonly name: "parameter:30"; readonly signal: "control"; readonly parameter: 30 }, { readonly name: "parameter:31"; readonly signal: "control"; readonly parameter: 31 }, { readonly name: "parameter:32"; readonly signal: "control"; readonly parameter: 32 }, { readonly name: "parameter:33"; readonly signal: "control"; readonly parameter: 33 }, { readonly name: "parameter:34"; readonly signal: "control"; readonly parameter: 34 }, { readonly name: "parameter:35"; readonly signal: "control"; readonly parameter: 35 }, { readonly name: "parameter:36"; readonly signal: "control"; readonly parameter: 36 }, { readonly name: "parameter:37"; readonly signal: "control"; readonly parameter: 37 }, { readonly name: "parameter:38"; readonly signal: "control"; readonly parameter: 38 }, { readonly name: "parameter:39"; readonly signal: "control"; readonly parameter: 39 }, { readonly name: "parameter:40"; readonly signal: "control"; readonly parameter: 40 }, { readonly name: "parameter:41"; readonly signal: "control"; readonly parameter: 41 }, { readonly name: "parameter:42"; readonly signal: "control"; readonly parameter: 42 }, { readonly name: "parameter:43"; readonly signal: "control"; readonly parameter: 43 }, { readonly name: "parameter:44"; readonly signal: "control"; readonly parameter: 44 }, { readonly name: "parameter:45"; readonly signal: "control"; readonly parameter: 45 }, { readonly name: "parameter:46"; readonly signal: "control"; readonly parameter: 46 }, { readonly name: "parameter:47"; readonly signal: "control"; readonly parameter: 47 }, { readonly name: "parameter:48"; readonly signal: "control"; readonly parameter: 48 }, { readonly name: "parameter:49"; readonly signal: "control"; readonly parameter: 49 }, { readonly name: "parameter:50"; readonly signal: "control"; readonly parameter: 50 }, { readonly name: "parameter:51"; readonly signal: "control"; readonly parameter: 51 }, { readonly name: "parameter:52"; readonly signal: "control"; readonly parameter: 52 }, { readonly name: "parameter:53"; readonly signal: "control"; readonly parameter: 53 }, { readonly name: "parameter:54"; readonly signal: "control"; readonly parameter: 54 }, { readonly name: "parameter:55"; readonly signal: "control"; readonly parameter: 55 }, { readonly name: "parameter:56"; readonly signal: "control"; readonly parameter: 56 }, { readonly name: "parameter:57"; readonly signal: "control"; readonly parameter: 57 }, { readonly name: "parameter:58"; readonly signal: "control"; readonly parameter: 58 }, { readonly name: "parameter:59"; readonly signal: "control"; readonly parameter: 59 }, { readonly name: "parameter:60"; readonly signal: "control"; readonly parameter: 60 }, { readonly name: "parameter:61"; readonly signal: "control"; readonly parameter: 61 }, { readonly name: "parameter:62"; readonly signal: "control"; readonly parameter: 62 }, { readonly name: "parameter:63"; readonly signal: "control"; readonly parameter: 63 }, { readonly name: "parameter:64"; readonly signal: "control"; readonly parameter: 64 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Cubic-Hermite stereo modulated delay with Crossfade/Tape varispeed modes, host tempo sync, ping-pong, damping, saturation, and freeze. (Pack: manifold-fx · Category: Time & Space) */
  readonly "mod-delay": {
    readonly code: 122;
    readonly args: { readonly a: 5000; };
    readonly configuration: { readonly "maxDelayMs": { readonly argument: "a"; readonly min: 10; readonly max: 5000; readonly default: 5000 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "insert"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }, { readonly name: "parameter:16"; readonly signal: "control"; readonly parameter: 16 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }, { readonly name: "send"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  /** Sparse zero-allocation 8-source x 16-target CV modulation matrix with source-to-source cross-mod, per-target base/span/clamp, anti-click output smoothing, and 24-band live UI telemetry. (Pack: manifold-synth · Category: Control & Modulation · Meters: 0..7: effSrc[0..7] (post-xmod source), 8..23: out[0..15] (final target output)) */
  readonly "mod-matrix": {
    readonly code: 168;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "src-1"; readonly signal: "control" }, { readonly name: "src-2"; readonly signal: "control" }, { readonly name: "src-3"; readonly signal: "control" }, { readonly name: "src-4"; readonly signal: "control" }, { readonly name: "src-5"; readonly signal: "control" }, { readonly name: "src-6"; readonly signal: "control" }, { readonly name: "src-7"; readonly signal: "control" }, { readonly name: "src-8"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }, { readonly name: "parameter:16"; readonly signal: "control"; readonly parameter: 16 }];
    readonly outputs: readonly [{ readonly name: "out-1"; readonly signal: "control" }, { readonly name: "out-2"; readonly signal: "control" }, { readonly name: "out-3"; readonly signal: "control" }, { readonly name: "out-4"; readonly signal: "control" }, { readonly name: "out-5"; readonly signal: "control" }, { readonly name: "out-6"; readonly signal: "control" }, { readonly name: "out-7"; readonly signal: "control" }, { readonly name: "out-8"; readonly signal: "control" }, { readonly name: "out-9"; readonly signal: "control" }, { readonly name: "out-10"; readonly signal: "control" }, { readonly name: "out-11"; readonly signal: "control" }, { readonly name: "out-12"; readonly signal: "control" }, { readonly name: "out-13"; readonly signal: "control" }, { readonly name: "out-14"; readonly signal: "control" }, { readonly name: "out-15"; readonly signal: "control" }, { readonly name: "out-16"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  /** 16-mode physical-modeling resonator bank (String, Bar, Bell, Membrane, Plate, Tube, or custom modeTable) with nodal strike position and continuous inharmonicity morph. (Pack: manifold-fx · Category: Time & Space) */
  readonly "modal-bank": {
    readonly code: 128;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsStereoParams: true; readonly transfersLiveState: true };
  };
  /** Applies gain controlled by an incoming CV signal. (Pack: core · Category: Modulation & CV) */
  readonly "modulated-gain": {
    readonly code: 15;
    readonly args: { readonly a: 0.5; readonly b: 0.4; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Filters audio while CV moves the cutoff frequency. (Pack: core · Category: Filters & EQ) */
  readonly "modulated-svf": {
    readonly code: 16;
    readonly args: { readonly a: 2000; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Multi-segment envelope and host-transport-synced custom curve LFO (up to 16 curved breakpoints with sustain hold, loop points, built-in presets, and runtime breakpoint uploads). (Pack: manifold-synth · Category: Modulation & CV · Meters: 0: phase (0..1), 1: out (0..1 or -1..+1 when bipolar)) */
  readonly "mseg": {
    readonly code: 133;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "gate"; readonly signal: "control" }, { readonly name: "phase"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  /** Phase-coherent 3-band Linkwitz-Riley (LR4) multiband upward and downward compressor (OTT sound-design expansion + mastering dynamics). (Pack: manifold-fx · Category: Dynamics & Shaping · Meters: 0: lowGrDb (dB), 1: midGrDb (dB), 2: highGrDb (dB)) */
  readonly "multiband-dynamics": {
    readonly code: 149;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsAtomicParameterCommit: true };
  };
  /** Phase-coherent 3-band Linkwitz-Riley 4th-order (LR4, 24 dB/oct) stereo crossover outputting flat-summing low, mid, and high bands. (Pack: manifold-fx · Category: Filters & EQ) */
  readonly "multiband-split": {
    readonly code: 161;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "low"; readonly signal: "audio" }, { readonly name: "mid"; readonly signal: "audio" }, { readonly name: "high"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  /** Repeats audio through up to eight taps, each with its own time, gain and pan. (Pack: manifold-fx · Category: Time & spectral) */
  readonly "multitap-delay": {
    readonly code: 41;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }, { readonly name: "parameter:16"; readonly signal: "control"; readonly parameter: 16 }, { readonly name: "parameter:17"; readonly signal: "control"; readonly parameter: 17 }, { readonly name: "parameter:18"; readonly signal: "control"; readonly parameter: 18 }, { readonly name: "parameter:19"; readonly signal: "control"; readonly parameter: 19 }, { readonly name: "parameter:20"; readonly signal: "control"; readonly parameter: 20 }, { readonly name: "parameter:21"; readonly signal: "control"; readonly parameter: 21 }, { readonly name: "parameter:22"; readonly signal: "control"; readonly parameter: 22 }, { readonly name: "parameter:23"; readonly signal: "control"; readonly parameter: 23 }, { readonly name: "parameter:24"; readonly signal: "control"; readonly parameter: 24 }, { readonly name: "parameter:25"; readonly signal: "control"; readonly parameter: 25 }, { readonly name: "parameter:26"; readonly signal: "control"; readonly parameter: 26 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Snaps a take length to the nearest legal musical division at a tempo. (Pack: manifold-looper · Category: Looping) */
  readonly "musical-quantizer": {
    readonly code: 79;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "frames"; readonly signal: "control" }, { readonly name: "tempo"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "frames"; readonly signal: "control" }, { readonly name: "bars"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Zero-allocation real-time neural amp & nonlinear saturator supporting NAM v0.5-v0.7 WaveNet/LSTM, AIDA-X GRU, GuitarML Proteus, and compact MFNN binary hot-swap with automatic sample-rate adaptation and built-in MIT starter models. (Pack: manifold-neural · Category: Neural Audio · Meters: 0: outputRmsDb, 1: modelActive (0|1), 2: modelSampleRateHz, 3: latencySamples) */
  readonly "neural-amp": {
    readonly code: 197;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "cond1"; readonly signal: "control" }, { readonly name: "cond2"; readonly signal: "control" }, { readonly name: "cond3"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly transfersLiveState: true; readonly transfersState: true };
  };
  /** Ultra-low-latency (<10 ms) decoupled AmpSlice onset gate + 28-feature causal DS-MicroTCN classifier emitting percussion MIDI triggers, 4-shot live cosine prototype calibration, and 1-Euro-filtered continuous MorphBank (x, y) timbre coordinates. (Pack: manifold-neural · Category: Neural Audio · Meters: 0: classId (0=None,1=Kick,2=Snare,3=ClosedHat,4=OpenHat), 1: confidence (0..1), 2: morphX (-1..+1), 3: morphY (-1..+1), 4: onsetEnvelopeDb, 5: calibratedCount) */
  readonly "neural-classifier": {
    readonly code: 200;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "morphX"; readonly signal: "control" }, { readonly name: "morphY"; readonly signal: "control" }, { readonly name: "onsetGate"; readonly signal: "control" }, { readonly name: "classId"; readonly signal: "control" }, { readonly name: "confidence"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Zero-allocation 4x4 control regressor and audio-rate SIREN/MLP waveshaper with lock-free MFNN hot-swap and built-in starter presets. (Pack: manifold-neural · Category: Neural Audio · Meters: 0: y0, 1: y1, 2: y2, 3: y3) */
  readonly "neural-mlp": {
    readonly code: 198;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "x0"; readonly signal: "control" }, { readonly name: "x1"; readonly signal: "control" }, { readonly name: "x2"; readonly signal: "control" }, { readonly name: "x3"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }, { readonly name: "y0"; readonly signal: "control" }, { readonly name: "y1"; readonly signal: "control" }, { readonly name: "y2"; readonly signal: "control" }, { readonly name: "y3"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly transfersLiveState: true; readonly transfersState: true };
  };
  /** 12-voice lock-free real-time neural one-shot sampler with 24-tap sinc transposition, 8-take Reload-Every-Hit lookahead ring, RIFF 24-bit WAV + DFRM recipe recall (slot 0 MNS1 state, slot 1 GenerationRequest JSON/status, slot 2 raw DFRM WAV), and optional native Drumform GGML generation backend. (Pack: manifold-neural · Category: Neural Audio · Meters: 0: outputPeak, 1: readyUnheardTakes (0..8), 2: activeVoices (0..12), 3: genStatus (0=Idle,1=Generating,2=Ready,3=Error), 4: genVersion) */
  readonly "neural-sampler": {
    readonly code: 201;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsNoteOccurrenceId: true; readonly supportsPanic: true; readonly transfersLiveState: true; readonly transfersState: true };
  };
  /** Generates colored noise as an audio source. Polarity: color = 0.0 is bright white noise (16 kHz lowpass), color = 1.0 is dark filtered noise (600 Hz lowpass). stereoSpread = 0.0 outputs bit-exact mono (L == R), 1.0 (default) outputs independent stereo noise. (Pack: core · Category: Sources & voices) */
  readonly "noise": {
    readonly code: 13;
    readonly args: { readonly a: 0.08; readonly b: 0.5; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Stereo noise gate and expander with attack, hold, release, range floor, and sidechain key. (Pack: manifold-fx · Category: Shape & FX · Meters: 0: gainReductionDb (dB, <= 0)) */
  readonly "noise-gate": {
    readonly code: 114;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "sidechain"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Generates basic pitched waveforms with frequency and level control. (Pack: core · Category: Sources & voices) */
  readonly "oscillator": {
    readonly code: 11;
    readonly args: { readonly a: 220; readonly b: 0.4; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "sync"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Sends the connected audio to the device output. (Pack: core · Category: Mix & routing) */
  readonly "output": {
    readonly code: 7;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "in"; readonly signal: "audio" }];
    readonly outputs: readonly [];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Positions stereo audio left-to-right with equal-power or linear law and CV modulation. (Pack: core · Category: Mix & routing) */
  readonly "panner": {
    readonly code: 111;
    readonly args: { readonly a: 0; readonly b: 0; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Re-weights the first eight partials by a classic waveform's harmonic series. (Pack: manifold-spectral · Category: Partials) */
  readonly "partial-drive": {
    readonly code: 100;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "partials"; readonly signal: "partials" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "partials" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Morphs between two partial sets by position, depth and curve; an unplugged side passes the other through. (Pack: manifold-spectral · Category: Partials) */
  readonly "partial-morph": {
    readonly code: 101;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "a"; readonly signal: "partials" }, { readonly name: "b"; readonly signal: "partials" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "partials" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** An authored partial set (frequency, amplitude, phase, decay rows around a fundamental) published on a partials port. (Pack: manifold-spectral · Category: Partials) */
  readonly "partial-set": {
    readonly code: 98;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "partials" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly partialTargetSlots: 1 };
  };
  /** Spectral stretch and tilt of a partial set, with optional ratio normalisation; Main's Add shaping as a node. (Pack: manifold-spectral · Category: Partials) */
  readonly "partial-shape": {
    readonly code: 99;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "partials"; readonly signal: "partials" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "partials" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Shifts pitch or stretches time in the spectral domain. (Pack: manifold-spectral · Category: Time & spectral) */
  readonly "phase-vocoder": {
    readonly code: 62;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly transfersState: true };
  };
  /** Sweeps six or twelve all-pass stages to create moving notches in the sound. (Pack: manifold-fx · Category: Shape & FX) */
  readonly "phaser": {
    readonly code: 34;
    readonly args: { readonly a: 0.4; readonly b: 0.7; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "modCv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsStereoParams: true };
  };
  /** Shapes audio gain from a control envelope relative to a chosen reference level. (Pack: core · Category: Modulation & CV) */
  readonly "phrase-gain": {
    readonly code: 63;
    readonly args: { readonly a: 1; readonly b: 0.2; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Real-time normalized YIN monophonic fundamental pitch (F0) tracker with portamento glide, outputting freqHz, midiNote, confidence, and voiced gate CV. (Pack: manifold-spectral · Category: Routing & Analysis · Meters: 0: freqHz, 1: midiNote, 2: confidence (0..1), 3: voicedGate (0|1)) */
  readonly "pitch-detector": {
    readonly code: 164;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "freqHz"; readonly signal: "control" }, { readonly name: "midiNote"; readonly signal: "control" }, { readonly name: "confidence"; readonly signal: "control" }, { readonly name: "gate"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Main's FM/Sync motion: modulates a sample speed and a wave frequency against each other, or retriggers the sample at the wave frequency; frequency, speed, sync, retrigger and play outputs. (Pack: core · Category: Modulation & CV) */
  readonly "pitch-motion": {
    readonly code: 104;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "frequency"; readonly signal: "control" }, { readonly name: "speed"; readonly signal: "control" }, { readonly name: "position"; readonly signal: "control" }, { readonly name: "gate"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }];
    readonly outputs: readonly [{ readonly name: "frequency"; readonly signal: "control" }, { readonly name: "speed"; readonly signal: "control" }, { readonly name: "sync"; readonly signal: "control" }, { readonly name: "retrigger"; readonly signal: "control" }, { readonly name: "play"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Shifts audio pitch using overlapping delay windows, with feedback and wet mix. (Pack: manifold-fx · Category: Time & spectral) */
  readonly "pitch-shifter": {
    readonly code: 49;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Unified pitch-synchronous granular / TD-PSOLA vocal and synth mangler with independent Pitch, Formant, Smooth Grains, Alternator, Smear, and exact MIDI pitch-locking. (Pack: manifold-spectral · Category: Spectral & Additive) */
  readonly "pitch-sync-mangler": {
    readonly code: 165;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "detectedHz"; readonly signal: "control" }, { readonly name: "pitchCv"; readonly signal: "control" }, { readonly name: "formantCv"; readonly signal: "control" }, { readonly name: "targetMidiCv"; readonly signal: "control" }, { readonly name: "midiLockCv"; readonly signal: "control" }, { readonly name: "altCv"; readonly signal: "control" }, { readonly name: "smearCv"; readonly signal: "control" }, { readonly name: "altRateCv"; readonly signal: "control" }, { readonly name: "confidenceCv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Passes audio while a playing gate is high, with a short fade. (Pack: manifold-looper · Category: Looping) */
  readonly "playback-gate": {
    readonly code: 75;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "playing"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Physical-modeling digital waveguide string with pick-position comb excitation, analytical T60 decay, brightness damping, allpass stiffness dispersion, and continuous stick-slip bow pressure. (Pack: manifold-synth · Category: Sources) */
  readonly "plucked-string": {
    readonly code: 132;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "exciter"; readonly signal: "audio" }, { readonly name: "gate"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsAtomicParameterCommit: true; readonly transfersLiveState: true };
  };
  /** Generates a pitched pulse wave with adjustable width. (Pack: core · Category: Sources & voices) */
  readonly "pulse-oscillator": {
    readonly code: 70;
    readonly args: { readonly a: 220; readonly b: 0.4; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "sync"; readonly signal: "audio" }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Stereo double-precision sine/cosine quadrature oscillator supporting signed frequency (-20 kHz to +20 kHz, including 0 Hz static hold) for SSB shifters and barberpole modulation. (Pack: manifold-synth · Category: Sources) */
  readonly "quadrature-osc": {
    readonly code: 172;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "sin"; readonly signal: "audio" }, { readonly name: "cos"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsStereoParams: true; readonly transfersLiveState: true };
  };
  /** A triggered 0 to 1 ramp over a duration; one-shot, looping or free-running. (Pack: core · Category: Modulation & CV) */
  readonly "ramp": {
    readonly code: 90;
    readonly args: { readonly a: 1000; readonly b: 0; };
    readonly configuration: { readonly "durationMs": { readonly argument: "a"; readonly min: 1; readonly max: 600000; readonly default: 1000 }; readonly "mode": { readonly argument: "b"; readonly min: 0; readonly max: 2; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "trigger"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }, { readonly name: "done"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Exposes a record mode as gates for tempo inference, retrospective commit and forward scheduling. (Pack: manifold-looper · Category: Looping) */
  readonly "record-mode-policy": {
    readonly code: 78;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "tempo"; readonly signal: "control" }, { readonly name: "retrospective"; readonly signal: "control" }, { readonly name: "forward"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Arms recording and reports the finished take length in frames. (Pack: manifold-looper · Category: Looping) */
  readonly "record-state": {
    readonly code: 77;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "record"; readonly signal: "control" }, { readonly name: "stop"; readonly signal: "control" }];
    readonly outputs: readonly [{ readonly name: "recording"; readonly signal: "control" }, { readonly name: "recorded"; readonly signal: "control" }, { readonly name: "take"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  /** Route a strike to matching MIDI layers by key, velocity and articulation. Group alternate takes across linked mics. Release follows the original selection. (Pack: manifold-sampler · Category: MIDI & Composition) */
  readonly "region-selector": {
    readonly code: 176;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }, { readonly name: "parameter:16"; readonly signal: "control"; readonly parameter: 16 }, { readonly name: "parameter:17"; readonly signal: "control"; readonly parameter: 17 }, { readonly name: "parameter:18"; readonly signal: "control"; readonly parameter: 18 }, { readonly name: "parameter:19"; readonly signal: "control"; readonly parameter: 19 }, { readonly name: "parameter:20"; readonly signal: "control"; readonly parameter: 20 }, { readonly name: "parameter:21"; readonly signal: "control"; readonly parameter: 21 }, { readonly name: "parameter:22"; readonly signal: "control"; readonly parameter: 22 }, { readonly name: "parameter:23"; readonly signal: "control"; readonly parameter: 23 }, { readonly name: "parameter:24"; readonly signal: "control"; readonly parameter: 24 }, { readonly name: "parameter:25"; readonly signal: "control"; readonly parameter: 25 }, { readonly name: "parameter:26"; readonly signal: "control"; readonly parameter: 26 }, { readonly name: "parameter:27"; readonly signal: "control"; readonly parameter: 27 }, { readonly name: "parameter:28"; readonly signal: "control"; readonly parameter: 28 }, { readonly name: "parameter:29"; readonly signal: "control"; readonly parameter: 29 }, { readonly name: "parameter:30"; readonly signal: "control"; readonly parameter: 30 }, { readonly name: "parameter:31"; readonly signal: "control"; readonly parameter: 31 }, { readonly name: "parameter:32"; readonly signal: "control"; readonly parameter: 32 }, { readonly name: "parameter:33"; readonly signal: "control"; readonly parameter: 33 }, { readonly name: "parameter:34"; readonly signal: "control"; readonly parameter: 34 }, { readonly name: "parameter:35"; readonly signal: "control"; readonly parameter: 35 }, { readonly name: "parameter:36"; readonly signal: "control"; readonly parameter: 36 }, { readonly name: "parameter:37"; readonly signal: "control"; readonly parameter: 37 }, { readonly name: "parameter:38"; readonly signal: "control"; readonly parameter: 38 }, { readonly name: "parameter:39"; readonly signal: "control"; readonly parameter: 39 }, { readonly name: "parameter:40"; readonly signal: "control"; readonly parameter: 40 }, { readonly name: "parameter:41"; readonly signal: "control"; readonly parameter: 41 }, { readonly name: "parameter:42"; readonly signal: "control"; readonly parameter: 42 }, { readonly name: "parameter:43"; readonly signal: "control"; readonly parameter: 43 }, { readonly name: "parameter:44"; readonly signal: "control"; readonly parameter: 44 }, { readonly name: "parameter:45"; readonly signal: "control"; readonly parameter: 45 }, { readonly name: "parameter:46"; readonly signal: "control"; readonly parameter: 46 }, { readonly name: "parameter:47"; readonly signal: "control"; readonly parameter: 47 }, { readonly name: "parameter:48"; readonly signal: "control"; readonly parameter: 48 }, { readonly name: "parameter:49"; readonly signal: "control"; readonly parameter: 49 }, { readonly name: "parameter:50"; readonly signal: "control"; readonly parameter: 50 }, { readonly name: "parameter:51"; readonly signal: "control"; readonly parameter: 51 }, { readonly name: "parameter:52"; readonly signal: "control"; readonly parameter: 52 }, { readonly name: "parameter:53"; readonly signal: "control"; readonly parameter: 53 }, { readonly name: "parameter:54"; readonly signal: "control"; readonly parameter: 54 }, { readonly name: "parameter:55"; readonly signal: "control"; readonly parameter: 55 }, { readonly name: "parameter:56"; readonly signal: "control"; readonly parameter: 56 }, { readonly name: "parameter:57"; readonly signal: "control"; readonly parameter: 57 }, { readonly name: "parameter:58"; readonly signal: "control"; readonly parameter: 58 }];
    readonly outputs: readonly [{ readonly name: "region1"; readonly signal: "midi" }, { readonly name: "region2"; readonly signal: "midi" }, { readonly name: "region3"; readonly signal: "midi" }, { readonly name: "region4"; readonly signal: "midi" }, { readonly name: "region5"; readonly signal: "midi" }, { readonly name: "region6"; readonly signal: "midi" }, { readonly name: "region7"; readonly signal: "midi" }, { readonly name: "region8"; readonly signal: "midi" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsAtomicParameterCommit: true; readonly supportsNoteExpression: true; readonly supportsNoteExpressionId: true; readonly supportsNoteOccurrenceId: true; readonly supportsPanic: true; readonly supportsPolyPressure: true; readonly transfersLiveState: true };
  };
  /** Emphasizes a tuned frequency with adjustable gain and resonance. (Pack: manifold-fx · Category: Filters & EQ) */
  readonly "resonator": {
    readonly code: 60;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Keeps a rolling audio history for later capture. (Pack: manifold-looper · Category: Time & spectral) */
  readonly "retrospective-capture": {
    readonly code: 66;
    readonly args: { readonly a: 30; readonly b: 0; };
    readonly configuration: { readonly "capacitySeconds": { readonly argument: "a"; readonly min: 0;  readonly default: 30 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly captureRing: true; readonly transfersState: true };
  };
  /** Adds a stereo room tail with size, damping, freeze, and independent wet and dry levels. Note: internal dry gain is 2.0 * dry (dry = 0.50 is exact 0 dB unity; dry = 1.0 boosts +6.02 dB). (Pack: manifold-fx · Category: Time & spectral) */
  readonly "reverb": {
    readonly code: 40;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  /** Replays overlapping sections of audio backwards, with feedback, tempo sync, stereo spread, and wet mix. Pass { config: { keepHistoryWarm: true } } when placing behind a gated/muted parallel send under idleSleep: true. (Pack: manifold-fx · Category: Time & spectral) */
  readonly "reverse-delay": {
    readonly code: 47;
    readonly args: { readonly a: 0; };
    readonly configuration: { readonly "keepHistoryWarm": { readonly argument: "a"; readonly min: 0; readonly max: 1; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Multiplies audio by an internal carrier or external modulator bus to create sidebands. Note: enabled = "Off" hard-mutes output to 0.0 (gate, NOT dry bypass); automate wetMix = 0 for dry bypass. spread is in degrees (0..180 deg). (Pack: core · Category: Shape & FX) */
  readonly "ring-modulator": {
    readonly code: 42;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "carrier"; readonly signal: "audio" }, { readonly name: "modulator"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Samples or tracks a control signal on trigger events. (Pack: core · Category: Modulation & CV) */
  readonly "sample-hold": {
    readonly code: 32;
    readonly args: { readonly a: 0; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "cv"; readonly signal: "control" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Plays a prepared sample instrument from note events. (Pack: manifold-sampler · Category: Sources & voices · Meters: 0: activeVoices, 1..N: voicePlayheadNorm (-1 when idle)) */
  readonly "sample-instrument": {
    readonly code: 27;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly acceptsPcmAsset: true; readonly transfersState: true };
  };
  /** Plays an addressed region of prepared sample audio. (Pack: manifold-sampler · Category: Sources & voices · Meters: 0: playheadNorm (0..1), 1: playing (0|1)) */
  readonly "sample-region": {
    readonly code: 26;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }, { readonly name: "position"; readonly signal: "control" }, { readonly name: "playing"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly acceptsPcmAsset: true; readonly supportsSampleSharing: true; readonly transfersState: true };
  };
  /** Multi-slice sample chopper with monophonic/group choke, per-slice reverse/pitch/gain, live cue commands, transient auto-slicing and directional end/wrap counts. MIDI footprint is 2 * sliceCount notes: [baseNote .. baseNote + sliceCount - 1] trigger forward slices and [baseNote + sliceCount .. baseNote + 2 * sliceCount - 1] trigger reverse slices (space multiple slicers on a shared MIDI bus by at least 2 * sliceCount semitones). (Pack: manifold-sampler · Category: Sources & voices · Meters: 0: playheadNorm (0..1), 1: activeSlice (-1 when idle), 2: activeVoices, 3: peak) */
  readonly "sample-slicer": {
    readonly code: 160;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "speed"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }, { readonly name: "position"; readonly signal: "control" }, { readonly name: "active-slice"; readonly signal: "control" }, { readonly name: "end-forward"; readonly signal: "control" }, { readonly name: "end-reverse"; readonly signal: "control" }, { readonly name: "wrap-forward"; readonly signal: "control" }, { readonly name: "wrap-reverse"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly acceptsPcmAsset: true; readonly supportsSampleSharing: true; readonly transfersState: true };
  };
  /** Sine bank with a local table of partials, sampled every 16 frames independently of host callback size. (Pack: manifold-spectral · Category: Partials) */
  readonly "scanned-bank": {
    readonly code: 192;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "position"; readonly signal: "control" }, { readonly name: "sync"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly partialTargetSlots: 128 };
  };
  /** Per-sample hysteretic CV comparator with configurable high/low thresholds and refractory blanking window, outputting gate, rise, and fall triggers. (Pack: manifold-synth · Category: Control & Modulation) */
  readonly "schmitt-trigger": {
    readonly code: 173;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "gate"; readonly signal: "control" }, { readonly name: "rise"; readonly signal: "control" }, { readonly name: "fall"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Adds pitched, modulated delay feedback for a sustained shimmering tail. (Pack: manifold-fx · Category: Time & spectral) */
  readonly "shimmer": {
    readonly code: 50;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsAtomicParameterCommit: true; readonly supportsStereoParams: true };
  };
  /** Reports RMS, peak, pitch and pitch clarity of audio as control signals. (Pack: core · Category: Sound analysis) */
  readonly "signal-analysis": {
    readonly code: 92;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "rms"; readonly signal: "control" }, { readonly name: "peak"; readonly signal: "control" }, { readonly name: "pitch"; readonly signal: "control" }, { readonly name: "clarity"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Plays an authored partial set as a bank of sines with unison, detune, spread, drive and sync; a single sine until partials are authored. (Pack: manifold-spectral · Category: Sources & voices) */
  readonly "sine-bank": {
    readonly code: 61;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "sync"; readonly signal: "audio" }, { readonly name: "partials"; readonly signal: "partials" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly partialTargetSlots: 1; readonly transfersState: true };
  };
  /** Smooths rising and falling audio samples independently. (Pack: core · Category: Shape & FX) */
  readonly "slew-audio": {
    readonly code: 29;
    readonly args: { readonly a: 64; readonly b: 64; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Smooths changes in a control signal over time. (Pack: core · Category: Modulation & CV) */
  readonly "slew-control": {
    readonly code: 30;
    readonly args: { readonly a: 16; readonly b: 16; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "cv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** All-in-one 3D stereo/binaural object panner with azimuth, elevation, distance attenuation, air absorption, acoustic occlusion lowpass, and Doppler delay. (Pack: manifold-spatial · Category: Spatial & Ambisonics) */
  readonly "spatial-panner": {
    readonly code: 140;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }];
    readonly outputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Measures stereo spectral centroid, spread, rolloff, flatness, flux and crest. Holds control values between hops and emits one-sample tick and novelty pulses. (Pack: manifold-spectral · Category: Routing & Analysis) */
  readonly "spectral-features": {
    readonly code: 194;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "centroidHz"; readonly signal: "control" }, { readonly name: "spreadHz"; readonly signal: "control" }, { readonly name: "rolloffHz"; readonly signal: "control" }, { readonly name: "flatness"; readonly signal: "control" }, { readonly name: "flux"; readonly signal: "control" }, { readonly name: "valid"; readonly signal: "control" }, { readonly name: "tick"; readonly signal: "control" }, { readonly name: "crest"; readonly signal: "control" }, { readonly name: "novelty"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Phase-coherent 512-point 4x Hann COLA STFT spectral freezer and bin-persistence smear with brightness tilt and latency-compensated dry/wet mix. (Pack: manifold-spectral · Category: Spectral & Additive) */
  readonly "spectral-freeze": {
    readonly code: 179;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Attenuates overlapping programme frequencies using a stereo key and a shared gain per bin. Retains programme phase with 2048 samples of fixed latency, including at zero amount. (Pack: manifold-spectral · Category: Spectral & Additive) */
  readonly "spectral-mask": {
    readonly code: 195;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "key"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Dual-character click-free pre-chain smear morphing continuously from rising-zero-crossing pitch-locked micro-loop (morph 0) to phase-coherent 512-pt 4x Hann STFT spectral time-blur (morph 1), with infinite Freeze hold. (Pack: manifold-spectral · Category: Spectral & Additive) */
  readonly "spectral-smear": {
    readonly code: 167;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "detectedHz"; readonly signal: "control" }, { readonly name: "smearCv"; readonly signal: "control" }, { readonly name: "morphCv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Passes audio through and measures eight frequency bands readable via readMeters(key, 8). Always active even when wired as a side-branch tap. (Pack: manifold-spectral · Category: Sound analysis · Meters: 0..N: bandMagnitude (dB/norm)) */
  readonly "spectrum-analyzer": {
    readonly code: 21;
    readonly args: { readonly a: 1; readonly b: 0.85; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** 16-step polymetric MIDI + 1V/oct CV sequencer with Forward/Reverse/Pendulum/Random directions, live step editing, swing, transpose, and built-in patterns. (Pack: manifold-compose · Category: MIDI & Composition) */
  readonly "step-sequencer": {
    readonly code: 155;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "trigger"; readonly signal: "control" }, { readonly name: "reset"; readonly signal: "control" }, { readonly name: "select"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }];
    readonly outputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "pitchCv"; readonly signal: "control" }, { readonly name: "gate"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Step sequencer with a one-frame attack output independent of the sustained gate. (Pack: manifold-compose · Category: MIDI & Composition) */
  readonly "step-sequencer-v2": {
    readonly code: 174;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "trigger"; readonly signal: "control" }, { readonly name: "reset"; readonly signal: "control" }, { readonly name: "select"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }];
    readonly outputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "pitchCv"; readonly signal: "control" }, { readonly name: "gate"; readonly signal: "control" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "phase"; readonly signal: "control" }, { readonly name: "step"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Repeats left and right audio with independent timing, feedback, filtering and tempo sync. (Pack: manifold-fx · Category: Time & spectral) */
  readonly "stereo-delay": {
    readonly code: 18;
    readonly args: { readonly a: 250; readonly b: 375; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsStereoParams: true };
  };
  /** Independent and linked stereo envelopes with sample-rate hold, peak or power smoothing and linear amplitude outputs. (Pack: manifold-fx · Category: Dynamics & Shaping) */
  readonly "stereo-detector": {
    readonly code: 196;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "left"; readonly signal: "control" }, { readonly name: "right"; readonly signal: "control" }, { readonly name: "linked"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Adjusts the perceived width of a stereo signal. (Pack: manifold-fx · Category: Mix & routing · Meters: 0: correlation (-1..+1)) */
  readonly "stereo-widener": {
    readonly code: 38;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  /** Repeats short rhythmic fragments using a gate, probability and eight-step pattern. Pass { config: { keepHistoryWarm: true } } when placing behind a gated/muted parallel send under idleSleep: true. (Pack: manifold-fx · Category: Time & spectral) */
  readonly "stutter": {
    readonly code: 48;
    readonly args: { readonly a: 0; };
    readonly configuration: { readonly "keepHistoryWarm": { readonly argument: "a"; readonly min: 0; readonly max: 1; readonly default: 0 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "trigger"; readonly signal: "control" }, { readonly name: "gate"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Adds two audio signals together. (Pack: core · Category: Mix & routing) */
  readonly "sum2": {
    readonly code: 4;
    readonly args: { readonly a: 1; readonly b: 1; };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "a"; readonly signal: "audio" }, { readonly name: "b"; readonly signal: "audio" }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Filters audio with selectable modes, cutoff and resonance. (Pack: core · Category: Filters & EQ) */
  readonly "svf": {
    readonly code: 6;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Infers a tempo and bar count from a first take near a target tempo. (Pack: manifold-looper · Category: Looping) */
  readonly "tempo-inference": {
    readonly code: 80;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "take"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }];
    readonly outputs: readonly [{ readonly name: "tempo"; readonly signal: "control" }, { readonly name: "bars"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  /** A table of partial frames (targets 0..N) swept by a position input with smoothing, contrast and speed; Main's temporal resynthesis driven by any playhead. (Pack: manifold-spectral · Category: Partials) */
  readonly "temporal-resynth": {
    readonly code: 102;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "position"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "partials" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly partialTargetSlots: 128 };
  };
  /** Shapes lows, mids and highs, with mid-band Q, output gain and wet mix. (Pack: manifold-spectral · Category: Filters & EQ) */
  readonly "three-band-eq": {
    readonly code: 45;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Signed sine oscillator with separate stereo audio inputs for linear FM, phase, rising-edge sync and amplitude. Choose independent or averaged PM. Four substeps per frame and 18 frames of fixed latency. (Pack: manifold-synth · Category: Sources) */
  readonly "through-zero-osc": {
    readonly code: 190;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "fm"; readonly signal: "audio" }, { readonly name: "pm"; readonly signal: "audio" }, { readonly name: "sync"; readonly signal: "audio" }, { readonly name: "am"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  /** Real-time varispeed time-curve scrub, Vinyl Brake / Tape Stop, Half-Time, and tempo-synced Reverse buffer FX. (Pack: manifold-fx · Category: Time & Space) */
  readonly "time-shaper": {
    readonly code: 162;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "timeCv"; readonly signal: "control" }, { readonly name: "stopCv"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Emphasizes or softens attacks and sustains without changing the input routing. (Pack: manifold-fx · Category: Dynamics · Meters: 0: envelopeDelta (-1..+1)) */
  readonly "transient-shaper": {
    readonly code: 43;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Play, pause and stop triggers into a playing gate, a state value and a reset trigger. (Pack: manifold-looper · Category: Looping) */
  readonly "transport-state": {
    readonly code: 76;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "play"; readonly signal: "control" }, { readonly name: "pause"; readonly signal: "control" }, { readonly name: "stop"; readonly signal: "control" }];
    readonly outputs: readonly [{ readonly name: "playing"; readonly signal: "control" }, { readonly name: "state"; readonly signal: "control" }, { readonly name: "reset"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  /** West-Coast 16-bit probabilistic shift-register melody loop (lock from pure random to repeating loop) quantized to 8 musical scales with MIDI + Pitch/Gate CV. Select a fixed byte, active width or endpoint-inclusive pitch tap. (Pack: manifold-compose · Category: MIDI & Composition) */
  readonly "turing-machine": {
    readonly code: 156;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "trigger"; readonly signal: "control" }, { readonly name: "reset"; readonly signal: "control" }, { readonly name: "select"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }];
    readonly outputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "pitchCv"; readonly signal: "control" }, { readonly name: "gate"; readonly signal: "control" }, { readonly name: "phase"; readonly signal: "control" }, { readonly name: "step"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Pressure-driven single reed and variable register vent with two bidirectional bore sections and frequency-dependent bell reflection. (Pack: manifold-synth · Category: Sources) */
  readonly "vented-reed": {
    readonly code: 193;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "pitchHz"; readonly signal: "control" }, { readonly name: "gate"; readonly signal: "control" }, { readonly name: "blow"; readonly signal: "control" }, { readonly name: "register"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly transfersLiveState: true };
  };
  /** 20-band stereo channel vocoder with independent carrier and modulator inputs, continuous formant shift, unvoiced sibilance bypass, and bandwidth control. (Pack: manifold-spectral · Category: Spectral & Additive) */
  readonly "vocoder": {
    readonly code: 150;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "carrier"; readonly signal: "audio" }, { readonly name: "modulator"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Owns polyphonic notes: MIDI in, a gate, note, pitch and velocity control lane per voice out; feed each envelope level back so releasing voices are stolen last. (Pack: core · Category: Sources & voices) */
  readonly "voice-allocator": {
    readonly code: 96;
    readonly args: { readonly a: 8; };
    readonly configuration: { readonly "voices": { readonly argument: "a"; readonly min: 1;  readonly default: 8 }; };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "level-1"; readonly signal: "control" }, { readonly name: "level-2"; readonly signal: "control" }, { readonly name: "level-3"; readonly signal: "control" }, { readonly name: "level-4"; readonly signal: "control" }, { readonly name: "level-5"; readonly signal: "control" }, { readonly name: "level-6"; readonly signal: "control" }, { readonly name: "level-7"; readonly signal: "control" }, { readonly name: "level-8"; readonly signal: "control" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "gate-1"; readonly signal: "control" }, { readonly name: "note-1"; readonly signal: "control" }, { readonly name: "pitch-1"; readonly signal: "control" }, { readonly name: "velocity-1"; readonly signal: "control" }, { readonly name: "gate-2"; readonly signal: "control" }, { readonly name: "note-2"; readonly signal: "control" }, { readonly name: "pitch-2"; readonly signal: "control" }, { readonly name: "velocity-2"; readonly signal: "control" }, { readonly name: "gate-3"; readonly signal: "control" }, { readonly name: "note-3"; readonly signal: "control" }, { readonly name: "pitch-3"; readonly signal: "control" }, { readonly name: "velocity-3"; readonly signal: "control" }, { readonly name: "gate-4"; readonly signal: "control" }, { readonly name: "note-4"; readonly signal: "control" }, { readonly name: "pitch-4"; readonly signal: "control" }, { readonly name: "velocity-4"; readonly signal: "control" }, { readonly name: "gate-5"; readonly signal: "control" }, { readonly name: "note-5"; readonly signal: "control" }, { readonly name: "pitch-5"; readonly signal: "control" }, { readonly name: "velocity-5"; readonly signal: "control" }, { readonly name: "gate-6"; readonly signal: "control" }, { readonly name: "note-6"; readonly signal: "control" }, { readonly name: "pitch-6"; readonly signal: "control" }, { readonly name: "velocity-6"; readonly signal: "control" }, { readonly name: "gate-7"; readonly signal: "control" }, { readonly name: "note-7"; readonly signal: "control" }, { readonly name: "pitch-7"; readonly signal: "control" }, { readonly name: "velocity-7"; readonly signal: "control" }, { readonly name: "gate-8"; readonly signal: "control" }, { readonly name: "note-8"; readonly signal: "control" }, { readonly name: "pitch-8"; readonly signal: "control" }, { readonly name: "velocity-8"; readonly signal: "control" }, { readonly name: "pressure-1"; readonly signal: "control" }, { readonly name: "slide-1"; readonly signal: "control" }, { readonly name: "pressure-2"; readonly signal: "control" }, { readonly name: "slide-2"; readonly signal: "control" }, { readonly name: "pressure-3"; readonly signal: "control" }, { readonly name: "slide-3"; readonly signal: "control" }, { readonly name: "pressure-4"; readonly signal: "control" }, { readonly name: "slide-4"; readonly signal: "control" }, { readonly name: "pressure-5"; readonly signal: "control" }, { readonly name: "slide-5"; readonly signal: "control" }, { readonly name: "pressure-6"; readonly signal: "control" }, { readonly name: "slide-6"; readonly signal: "control" }, { readonly name: "pressure-7"; readonly signal: "control" }, { readonly name: "slide-7"; readonly signal: "control" }, { readonly name: "pressure-8"; readonly signal: "control" }, { readonly name: "slide-8"; readonly signal: "control" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Renders a playable synth voice from note events. (Pack: core · Category: Sources & voices) */
  readonly "voice-synth": {
    readonly code: 10;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "midi"; readonly signal: "midi" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
  };
  /** Transforms waveform shape with selectable curves and drive. (Pack: manifold-fx · Category: Shape & FX) */
  readonly "wave-shaper": {
    readonly code: 37;
    readonly args: { readonly a: 2; };
    readonly configuration: { readonly "oversample": { readonly argument: "a"; readonly min: 1; readonly max: 8; readonly default: 2 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsStereoParams: true; readonly transfersLiveState: true };
  };
  /** West-Coast multi-stage wavefolder (Buchla, Serge, Chebyshev, Asymmetric) with symmetry even/odd harmonic tilt, DC blocker, damping, and optional 2x/4x oversampling. (Pack: manifold-fx · Category: Shape & FX) */
  readonly "wavefolder": {
    readonly code: 127;
    readonly args: { readonly a: 2; };
    readonly configuration: { readonly "oversample": { readonly argument: "a"; readonly min: 1; readonly max: 8; readonly default: 2 }; };
    readonly inputs: readonly [{ readonly name: "audio"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsAtomicParameterCommit: true; readonly transfersLiveState: true };
  };
  /** Bandlimited octave-mipmapped 2D wavetable oscillator with 8 built-in banks + custom wavetable upload, 10 phase/AM warp modes, 8-voice stereo unison with blend and stack modes, and audio-rate PM/AM. (Pack: manifold-synth · Category: Sources) */
  readonly "wavetable-osc": {
    readonly code: 129;
    readonly args: {  };
    readonly configuration: {  };
    readonly inputs: readonly [{ readonly name: "pm"; readonly signal: "audio" }, { readonly name: "parameter:0"; readonly signal: "control"; readonly parameter: 0 }, { readonly name: "parameter:1"; readonly signal: "control"; readonly parameter: 1 }, { readonly name: "parameter:2"; readonly signal: "control"; readonly parameter: 2 }, { readonly name: "parameter:3"; readonly signal: "control"; readonly parameter: 3 }, { readonly name: "parameter:4"; readonly signal: "control"; readonly parameter: 4 }, { readonly name: "parameter:5"; readonly signal: "control"; readonly parameter: 5 }, { readonly name: "parameter:6"; readonly signal: "control"; readonly parameter: 6 }, { readonly name: "parameter:7"; readonly signal: "control"; readonly parameter: 7 }, { readonly name: "parameter:8"; readonly signal: "control"; readonly parameter: 8 }, { readonly name: "parameter:9"; readonly signal: "control"; readonly parameter: 9 }, { readonly name: "parameter:10"; readonly signal: "control"; readonly parameter: 10 }, { readonly name: "parameter:11"; readonly signal: "control"; readonly parameter: 11 }, { readonly name: "parameter:12"; readonly signal: "control"; readonly parameter: 12 }, { readonly name: "parameter:13"; readonly signal: "control"; readonly parameter: 13 }, { readonly name: "parameter:14"; readonly signal: "control"; readonly parameter: 14 }, { readonly name: "parameter:15"; readonly signal: "control"; readonly parameter: 15 }];
    readonly outputs: readonly [{ readonly name: "out"; readonly signal: "audio" }];
    readonly parameters: readonly { readonly id: number; readonly min: number; readonly max: number; readonly default: number; readonly discrete: boolean; readonly name?: string; readonly label?: string; readonly unit?: string; readonly description?: string; readonly choices?: readonly string[]; readonly choiceValues?: readonly number[] }[];
    readonly capabilities: { readonly supportsStereoParams: true; readonly transfersLiveState: true };
  };
};
/** Union of every built-in and official pack Manifold DSP primitive identifier. */
export type PrimitiveType = keyof typeof PORT_CATALOG;
/** Signal domain carried by a Manifold graph port. */
export type SignalType = "audio" | "control" | "midi" | "partials" | "ambisonics";
/** Static port contract descriptor emitted by `manifold-core`. */
export interface PortDescription { readonly name: string; readonly signal: SignalType; readonly parameter?: number; }
/** Full catalog contract entry for a Manifold DSP primitive. */
export type PrimitiveDescription = typeof PORT_CATALOG[PrimitiveType];
