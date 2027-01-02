// Shared human and agent descriptions. Ports and numeric contracts come from Rust.
export const NODE_METADATA = {
  'input.sidechain': {
    category: 'Sources & voices',
    description: 'Reads an auxiliary host audio input for sidechain processing.',
  },
  oscillator: {
    category: 'Sources & voices',
    description: 'Generates basic pitched waveforms with frequency and level control.',
  },
  'extended-oscillator': {
    category: 'Sources & voices',
    description: 'Generates pitched audio with unison, sync, shaping and additive modes.',
  },
  'pulse-oscillator': {
    category: 'Sources & voices',
    description: 'Generates a pitched pulse wave with adjustable width.',
  },
  noise: {
    category: 'Sources & voices',
    description:
      'Generates colored noise as an audio source. Polarity: color = 0.0 is bright white noise (16 kHz lowpass), color = 1.0 is dark filtered noise (600 Hz lowpass). stereoSpread = 0.0 outputs bit-exact mono (L == R), 1.0 (default) outputs independent stereo noise.',
  },
  'midi-input': {
    category: 'MIDI',
    description: 'Receives host MIDI notes and sends them along MIDI connections.',
  },
  'voice-synth': {
    category: 'Sources & voices',
    description: 'Renders a playable synth voice from note events.',
  },
  'sample-instrument': {
    category: 'Sources & voices',
    description: 'Plays a prepared sample instrument from note events.',
  },
  'sample-region': {
    category: 'Sources & voices',
    description: 'Plays an addressed region of prepared sample audio.',
  },
  'sample-slicer': {
    category: 'Sources & voices',
    description:
      'Multi-slice sample chopper with monophonic/group choke, per-slice reverse/pitch/gain, live cue commands, transient auto-slicing and directional end/wrap counts. MIDI footprint is 2 * sliceCount notes: [baseNote .. baseNote + sliceCount - 1] trigger forward slices and [baseNote + sliceCount .. baseNote + 2 * sliceCount - 1] trigger reverse slices (space multiple slicers on a shared MIDI bus by at least 2 * sliceCount semitones).',
  },
  'sine-bank': {
    category: 'Sources & voices',
    description:
      'Plays an authored partial set as a bank of sines with unison, detune, spread, drive and sync; a single sine until partials are authored.',
  },
  'main-voice-bank': {
    category: 'Sources & voices',
    description: 'Combines the voices used by the authored Main instrument.',
  },
  adsr: {
    category: 'Modulation & CV',
    description: 'Generates a control envelope with attack, decay, sustain and release.',
  },
  lfo: {
    category: 'Modulation & CV',
    description: 'Generates a repeating low frequency modulation signal.',
  },
  'modulated-gain': {
    category: 'Modulation & CV',
    description: 'Applies gain controlled by an incoming CV signal.',
  },
  'slew-control': {
    category: 'Modulation & CV',
    description: 'Smooths changes in a control signal over time.',
  },
  'attenuverter-bias': {
    category: 'Modulation & CV',
    description: 'Scales, inverts and offsets a control signal.',
  },
  'sample-hold': {
    category: 'Modulation & CV',
    description: 'Samples or tracks a control signal on trigger events.',
  },
  'cv-mix': {
    category: 'Modulation & CV',
    description: 'Blends control signals together.',
  },
  'cv-compare': {
    category: 'Modulation & CV',
    description: 'Compares control signals and emits the result.',
  },
  'cv-range': {
    category: 'Modulation & CV',
    description: 'Maps a control signal into a chosen range.',
  },
  'control-value': {
    category: 'Modulation & CV',
    description: 'Emits a constant control value, for triggers, gates and numbers.',
  },
  'cv-math': {
    category: 'Modulation & CV',
    description: 'Adds, subtracts, multiplies, divides, limits or averages two control signals.',
  },
  'cv-curve': {
    category: 'Modulation & CV',
    description: 'Reshapes a control signal with exponential, logarithmic, S or inverted curves.',
  },
  'cv-select': {
    category: 'Modulation & CV',
    description: 'Routes one of eight control inputs to the output.',
  },
  'cv-convert': {
    category: 'Modulation & CV',
    description:
      'Converts control values between dB, linear, MIDI note, Hz, semitones, ratio, ms and polarity.',
  },
  clock: {
    category: 'Modulation & CV',
    description: 'A tempo clock with a phase ramp, a tick trigger and a gate per musical division.',
  },
  ramp: {
    category: 'Modulation & CV',
    description: 'A triggered 0 to 1 ramp over a duration; one-shot, looping or free-running.',
  },
  'edge-detector': {
    category: 'Modulation & CV',
    description: 'Turns threshold crossings into rise and fall triggers and a state gate.',
  },
  'signal-analysis': {
    category: 'Sound analysis',
    description: 'Reports RMS, peak, pitch and pitch clarity of audio as control signals.',
  },
  'mid-side': {
    category: 'Mix & routing',
    description: 'Encodes stereo to mid/side with width, or decodes mid/side back to stereo.',
  },
  'audio-switch': {
    category: 'Mix & routing',
    description: 'Selects one of two audio inputs with a click-free crossfade.',
  },
  'midi-switch': {
    category: 'MIDI',
    description: 'Selects one of two MIDI inputs and releases held notes cleanly on switch.',
  },
  'midi-output': {
    category: 'MIDI',
    description: 'Routes processed MIDI events back to the host MIDI output port.',
  },
  'midi-merge': {
    category: 'MIDI',
    description: 'Merges up to four MIDI inputs with reference-counted note tracking.',
  },
  'midi-channel-split': {
    category: 'MIDI',
    description: 'Splits one MIDI stream into a matching channel output and an other output.',
  },
  'midi-note-split': {
    category: 'MIDI',
    description: 'Splits a MIDI keyboard around a split note into low and high outputs.',
  },
  'feedback-zone': {
    category: 'Filters & EQ',
    description:
      'Sample-stepped single-sample feedback loop (1-sample z^-1 to 4096-sample waveguide) with TPT damping and soft saturation.',
  },
  comb: {
    category: 'Filters & EQ',
    description: 'Comb filter with feedforward and feedback delay paths.',
  },
  allpass: {
    category: 'Filters & EQ',
    description: 'Schroeder allpass: phase dispersion without changing level.',
  },
  'frequency-shift': {
    category: 'Shape & FX',
    description: 'Shifts every frequency by a fixed number of hertz with a dry/wet mix.',
  },
  'cv-feedback': {
    category: 'Modulation & CV',
    description:
      'One-block control delay exempt from graph ordering: the explicit way to feed a value back upstream, such as an envelope level into a voice allocator.',
  },
  'partial-set': {
    category: 'Partials',
    description:
      'An authored partial set (frequency, amplitude, phase, decay rows around a fundamental) published on a partials port.',
  },
  'partial-shape': {
    category: 'Partials',
    description:
      "Spectral stretch and tilt of a partial set, with optional ratio normalisation; Main's Add shaping as a node.",
  },
  'partial-drive': {
    category: 'Partials',
    description: "Re-weights the first eight partials by a classic waveform's harmonic series.",
  },
  'partial-morph': {
    category: 'Partials',
    description:
      'Morphs between two partial sets by position, depth and curve; an unplugged side passes the other through.',
  },
  'scanned-bank': {
    category: 'Partials',
    description:
      'Sine bank with a local table of partials, sampled every 16 frames independently of host callback size.',
  },
  'temporal-resynth': {
    category: 'Partials',
    description:
      "A table of partial frames (targets 0..N) swept by a position input with smoothing, contrast and speed; Main's temporal resynthesis driven by any playhead.",
  },
  'midi-cc': {
    category: 'Modulation & CV',
    description:
      'One MIDI controller number (any or one channel) as a smoothed 0–1 control signal.',
  },
  'midi-bend': {
    category: 'Modulation & CV',
    description: 'The MIDI pitch wheel as a smoothed −1–1 control signal.',
  },
  'control-input': {
    category: 'Network & clock',
    description:
      "A control value any host route can set: OSC or UDP/TCP messages addressed to this node's path, scripts, or the knob. Smoothed.",
  },
  'link-clock': {
    category: 'Network & clock',
    description:
      "The host's Ableton Link session as phase, beat and bar ticks, a gate, tempo and play state, run at audio rate between snapshots.",
  },
  keytrack: {
    category: 'Modulation & CV',
    description:
      "Main's keytrack: a voice frequency becomes a wave frequency, a sample speed ratio and a semitone offset by mode (wave, sample, both) around a root note.",
  },
  'pitch-motion': {
    category: 'Modulation & CV',
    description:
      "Main's FM/Sync motion: modulates a sample speed and a wave frequency against each other, or retriggers the sample at the wave frequency; frequency, speed, sync, retrigger and play outputs.",
  },
  'voice-allocator': {
    category: 'Sources & voices',
    description:
      'Owns polyphonic notes: MIDI in, a gate, note, pitch and velocity control lane per voice out; feed each envelope level back so releasing voices are stolen last.',
  },
  'loop-layer': {
    category: 'Looping',
    description:
      'Captures audio continuously and plays a committed loop with speed, direction, overdub and seek.',
  },
  'playback-gate': {
    category: 'Looping',
    description: 'Passes audio while a playing gate is high, with a short fade.',
  },
  'transport-state': {
    category: 'Looping',
    description:
      'Play, pause and stop triggers into a playing gate, a state value and a reset trigger.',
  },
  'record-state': {
    category: 'Looping',
    description: 'Arms recording and reports the finished take length in frames.',
  },
  'record-mode-policy': {
    category: 'Looping',
    description:
      'Exposes a record mode as gates for tempo inference, retrospective commit and forward scheduling.',
  },
  'musical-quantizer': {
    category: 'Looping',
    description: 'Snaps a take length to the nearest legal musical division at a tempo.',
  },
  'tempo-inference': {
    category: 'Looping',
    description: 'Infers a tempo and bar count from a first take near a target tempo.',
  },
  'forward-commit-scheduler': {
    category: 'Looping',
    description: 'Arms a commit of a bar count and fires it when that time has elapsed.',
  },
  gain: {
    category: 'Mix & routing',
    description: 'Changes audio level with a live gain parameter.',
  },
  'fixed-gain': {
    category: 'Mix & routing',
    description: 'Multiplies audio by a fixed gain factor.',
  },
  sum2: {
    category: 'Mix & routing',
    description: 'Adds two audio signals together.',
  },
  mixer: {
    category: 'Mix & routing',
    description: 'Mixes multiple audio inputs with level and pan controls.',
  },
  crossfader: {
    category: 'Mix & routing',
    description: 'Blends two audio sources with an equal power curve.',
  },
  'stereo-widener': {
    category: 'Mix & routing',
    description: 'Adjusts the perceived width of a stereo signal.',
  },
  'midi-transpose': {
    category: 'MIDI',
    description: 'Shifts incoming MIDI note pitches.',
  },
  svf: {
    category: 'Filters & EQ',
    description: 'Filters audio with selectable modes, cutoff and resonance.',
  },
  'modulated-svf': {
    category: 'Filters & EQ',
    description: 'Filters audio while CV moves the cutoff frequency.',
  },
  eq8: {
    category: 'Filters & EQ',
    description: 'Shapes audio with eight configurable EQ bands.',
  },
  'phase-vocoder': {
    category: 'Time & spectral',
    description: 'Shifts pitch or stretches time in the spectral domain.',
  },
  granulator: {
    category: 'Time & spectral',
    description: 'Resynthesizes audio as overlapping grains.',
  },
  'loop-capture': {
    category: 'Time & spectral',
    description: 'Records, plays and overdubs a live audio loop.',
  },
  'retrospective-capture': {
    category: 'Time & spectral',
    description: 'Keeps a rolling audio history for later capture.',
  },
  'wave-shaper': {
    category: 'Shape & FX',
    description: 'Transforms waveform shape with selectable curves and drive.',
  },
  distortion: {
    category: 'Shape & FX',
    description: 'Adds nonlinear saturation with drive and wet mix controls.',
  },
  'ring-modulator': {
    category: 'Shape & FX',
    description:
      'Multiplies audio by an internal carrier or external modulator bus to create sidebands. Note: enabled = "Off" hard-mutes output to 0.0 (gate, NOT dry bypass); automate wetMix = 0 for dry bypass. spread is in degrees (0..180 deg).',
  },
  'audio-fm': {
    category: 'Shape & FX',
    description: "Uses an audio signal to modulate another signal's frequency.",
  },
  'audio-sync': {
    category: 'Shape & FX',
    description: 'Synchronizes one audio oscillator to another signal.',
  },
  'input.raw': {
    category: 'Sources & voices',
    description: 'Reads the audio supplied to the device by its host.',
  },
  output: {
    category: 'Mix & routing',
    description: 'Sends the connected audio to the device output.',
  },
  compressor: {
    category: 'Dynamics',
    description:
      'Stereo/sidechain dynamics compressor with threshold, ratio, attack/release, soft knee, makeup gain, wet mix, sidechain HPF/LPF, and optional config.lookaheadMs (0..10 ms) with automatic PDC reporting.',
  },
  limiter: {
    category: 'Dynamics',
    description:
      'Limits audio peaks to a threshold, with release, makeup gain and soft clipping. When softClip > 0, the post-limiter tanh knee rounds peaks below thresholdDb by 20*log10(1 - 0.75*softClip*(1 - tanh(1))) (approx. -0.33 dB at default softClip=0.2, -0.51 dB at 0.32, -1.71 dB at 1.0); set softClip=0 for an exact thresholdDb brickwall ceiling. Place any dcBlocker BEFORE a brickwall limiter (never after), as IIR phase rotation on hard-clipped sub buses can cause >+1 dB peak overshoot.',
  },
  'stereo-delay': {
    category: 'Time & spectral',
    description:
      'Repeats left and right audio with independent timing, feedback, filtering and tempo sync.',
  },
  phaser: {
    category: 'Shape & FX',
    description: 'Sweeps six or twelve all-pass stages to create moving notches in the sound.',
  },
  chorus: {
    category: 'Shape & FX',
    description: 'Layers modulated delays to thicken audio, with voice count and stereo spread.',
  },
  reverb: {
    category: 'Time & spectral',
    description:
      'Adds a stereo room tail with size, damping, freeze, and independent wet and dry levels. Note: internal dry gain is 2.0 * dry (dry = 0.50 is exact 0 dB unity; dry = 1.0 boosts +6.02 dB).',
  },
  'multitap-delay': {
    category: 'Time & spectral',
    description: 'Repeats audio through up to eight taps, each with its own time, gain and pan.',
  },
  'transient-shaper': {
    category: 'Dynamics',
    description: 'Emphasizes or softens attacks and sustains without changing the input routing.',
  },
  'bit-crusher': {
    category: 'Shape & FX',
    description: 'Reduces sample precision and rate, with optional XOR or gate processing.',
  },
  'three-band-eq': {
    category: 'Filters & EQ',
    description: 'Shapes lows, mids and highs, with mid-band Q, output gain and wet mix.',
  },
  'formant-filter': {
    category: 'Filters & EQ',
    description: 'Shapes audio with vowel resonances, pitch shift, resonance and drive.',
  },
  resonator: {
    category: 'Filters & EQ',
    description: 'Emphasizes a tuned frequency with adjustable gain and resonance.',
  },
  'reverse-delay': {
    category: 'Time & spectral',
    description:
      'Replays overlapping sections of audio backwards, with feedback, tempo sync, stereo spread, and wet mix. Pass { config: { keepHistoryWarm: true } } when placing behind a gated/muted parallel send under idleSleep: true.',
  },
  stutter: {
    category: 'Time & spectral',
    description:
      'Repeats short rhythmic fragments using a gate, probability and eight-step pattern. Pass { config: { keepHistoryWarm: true } } when placing behind a gated/muted parallel send under idleSleep: true.',
  },
  'pitch-shifter': {
    category: 'Time & spectral',
    description: 'Shifts audio pitch using overlapping delay windows, with feedback and wet mix.',
  },
  shimmer: {
    category: 'Time & spectral',
    description: 'Adds pitched, modulated delay feedback for a sustained shimmering tail.',
  },
  'spectrum-analyzer': {
    category: 'Sound analysis',
    description:
      'Passes audio through and measures eight frequency bands readable via readMeters(key, 8). Always active even when wired as a side-branch tap.',
  },
  'fft-spectrum': {
    category: 'Sound analysis',
    description:
      'Passes audio through and measures a 32-band logarithmic FFT spectrum readable via readMeters(key, 32). Always active even when wired as a side-branch tap.',
  },
  'envelope-follower': {
    category: 'Sound analysis',
    description:
      'Passes audio through while measuring its level. Use Audio envelope when you need a connectable control output.',
  },
  'envelope-control': {
    category: 'Modulation & CV',
    description:
      'Turns audio level into a control signal, with attack, release and peak or RMS detection.',
  },
  'midi-note-filter': {
    category: 'MIDI',
    description: 'Passes notes inside or outside a chosen pitch range while tracking held notes.',
  },
  'midi-scale-quantizer': {
    category: 'MIDI',
    description: 'Moves incoming notes onto a musical scale with a chosen root and direction.',
  },
  'midi-velocity-mapper': {
    category: 'MIDI',
    description: 'Reshapes note velocity with amount, curve and offset.',
  },
  'midi-arpeggiator': {
    category: 'MIDI',
    description:
      'Composable 32-note arpeggiator with orthogonal direction/octave/latch/sync modes, glitch-free bypass, external trigger & select CV seams, and step phase/index outputs.',
  },
  constant: {
    category: 'Sources & voices',
    description: 'Produces a constant-valued audio signal for offsets and signal calculations.',
  },
  'linear-blend': {
    category: 'Mix & routing',
    description: 'Crossfades linearly between two audio inputs.',
  },
  'slew-audio': {
    category: 'Shape & FX',
    description: 'Smooths rising and falling audio samples independently.',
  },
  'phrase-gain': {
    category: 'Modulation & CV',
    description: 'Shapes audio gain from a control envelope relative to a chosen reference level.',
  },
  'dc-blocker': {
    category: 'Shape & FX',
    description: 'Removes DC offset from stereo audio with a one-pole high-pass blocker.',
  },
  panner: {
    category: 'Mix & routing',
    description:
      'Positions stereo audio left-to-right with equal-power or linear law and CV modulation.',
  },
  delay: {
    category: 'Time & space',
    description:
      'Short modulatable stereo fractional delay line for plucks, flangers, and Haas width.',
  },
  'ad-envelope': {
    category: 'Modulation & CV',
    description:
      'Triggerable percussive attack/decay envelope with shaped curve and optional loop.',
  },
  'noise-gate': {
    category: 'Shape & FX',
    description:
      'Stereo noise gate and expander with attack, hold, release, range floor, and sidechain key.',
  },
  'feedback-send': {
    category: 'Time & Space',
    description:
      'DAG-safe sample-accurate audio feedback bus writer with DC blocker, soft drive, and freeze.',
  },
  'feedback-return': {
    category: 'Time & Space',
    description:
      'DAG-safe cubic-Hermite audio feedback bus reader (block-size invariant, >=0.75 ms delay).',
  },
  'mod-delay': {
    category: 'Time & Space',
    description:
      'Cubic-Hermite stereo modulated delay with Crossfade/Tape varispeed modes, host tempo sync, ping-pong, damping, saturation, and freeze.',
  },
  diffuser: {
    category: 'Time & Space',
    description:
      '2-8 stage modulated 4-channel Hadamard scattering diffuser for transient smearing and lush reverb clouds.',
  },
  'early-reflections': {
    category: 'Time & Space',
    description:
      '16-tap stereo geometric early reflections generator with 6 room models, pre-delay, wall damping, and stereo width.',
  },
  'fdn-tank': {
    category: 'Time & Space',
    description:
      '8-channel Jot FDN reverb tank with Hadamard/Householder/Plate topologies, 3-band RT60 damping, 8-phase mod, freeze, and open stereo insert loop.',
  },
  'analog-filter': {
    category: 'Filters & EQ',
    description:
      'Multi-topology zero-delay-feedback nonlinear analog and creative filter (Ladder24, Diode303, SallenKey, SemMorph, CombPlus, CombMinus, Formant, RingMod) with bass compensation, audio-rate FM, and optional 2x/4x oversampling.',
  },
  wavefolder: {
    category: 'Shape & FX',
    description:
      'West-Coast multi-stage wavefolder (Buchla, Serge, Chebyshev, Asymmetric) with symmetry even/odd harmonic tilt, DC blocker, damping, and optional 2x/4x oversampling.',
  },
  'modal-bank': {
    category: 'Time & Space',
    description:
      '16-mode physical-modeling resonator bank (String, Bar, Bell, Membrane, Plate, Tube, or custom modeTable) with nodal strike position and continuous inharmonicity morph.',
  },
  'wavetable-osc': {
    category: 'Sources',
    description:
      'Bandlimited octave-mipmapped 2D wavetable oscillator with 8 built-in banks + custom wavetable upload, 10 phase/AM warp modes, 8-voice stereo unison with blend and stack modes, and audio-rate PM/AM.',
  },
  'fm-operator': {
    category: 'Sources',
    description:
      'Composable thru-zero linear PM / Yamaha TX81Z FM operator with 8 waveforms, ratio/fixed tuning, DX7 2-sample averaged self-PM feedback, and hard sync.',
  },
  'audio-tap': {
    category: 'Routing & Analysis',
    description:
      'Zero-latency stereo passthrough probe capturing a lock-free 1024-frame stereo ring buffer and live RMS, peak, and stereo phase correlation meters for inter-stage UI scopes.',
  },
  'plucked-string': {
    category: 'Sources',
    description:
      'Physical-modeling digital waveguide string with pick-position comb excitation, analytical T60 decay, brightness damping, allpass stiffness dispersion, and continuous stick-slip bow pressure.',
  },
  mseg: {
    category: 'Modulation & CV',
    description:
      'Multi-segment envelope and host-transport-synced custom curve LFO (up to 16 curved breakpoints with sustain hold, loop points, built-in presets, and runtime breakpoint uploads).',
  },
  'foa-encoder': {
    category: 'Spatial & Ambisonics',
    description:
      'First-Order Ambisonics (ACN/SN3D) 3D encoder with azimuth, elevation, stereo spread, inverse-distance rolloff, air absorption, and smooth Doppler delay.',
  },
  'foa-rotator': {
    category: 'Spatial & Ambisonics',
    description:
      'Energy-preserving 3D Euler soundfield rotator (yaw, pitch, roll) on First-Order Ambisonics buses for head-tracking, VR cameras, and spatial motion.',
  },
  'foa-binaural': {
    category: 'Spatial & Ambisonics',
    description:
      'Dual-band max-rE First-Order Ambisonics headphone binaural decoder with Woodworth spherical-head ITD, contralateral head-shadowing ILD, and elevation/front-back pinna cues.',
  },
  'foa-decoder': {
    category: 'Spatial & Ambisonics',
    description:
      'Dual-band max-rE First-Order Ambisonics speaker & virtual-microphone decoder (Stereo Cardioid, Blumlein, Mid-Side, Quad, and 5.1 Surround).',
  },
  'foa-mixer': {
    category: 'Spatial & Ambisonics',
    description:
      'Cascadeable 4-bus First-Order Ambisonics soundfield mixer with smoothed per-bus gains and master trim.',
  },
  'foa-reverb': {
    category: 'Spatial & Ambisonics',
    description:
      'True 3D First-Order Ambisonics 8-line Jot-RT60 FDN reverb with cube-vertex directional early reflections, Walsh-Hadamard mixing, damping, and optional tail swirl.',
  },
  'spatial-panner': {
    category: 'Spatial & Ambisonics',
    description:
      'All-in-one 3D stereo/binaural object panner with azimuth, elevation, distance attenuation, air absorption, acoustic occlusion lowpass, and Doppler delay.',
  },
  'channel-strip': {
    category: 'DAW & Mixing',
    description:
      'Complete console channel strip: input trim, phase invert, HPF, 3-band EQ, constant-power pan, dB fader, click-free mute, pre/post Aux A & B sends, and live peak/RMS/clip meters.',
  },
  'bus-mixer': {
    category: 'DAW & Mixing',
    description:
      'Cascadeable 8-stereo-input summing bus with per-channel gain, constant-power pan, click-free mute, solo-in-place, master dB fader, and peak/RMS metering.',
  },
  'clip-player': {
    category: 'DAW & Mixing',
    description:
      'Host-PPQ quantized stereo PCM clip launcher with beat-synced loop region, BPM tempo-warp ratio, de-click boundary crossfades, and one-shot/loop/reverse playback.',
  },
  'midi-clip': {
    category: 'DAW & Mixing',
    description:
      'Host-PPQ synced MIDI pattern with configurable 1/8 (default) or 1/16 MPC swingGrid (preserving swung legato note durations), transpose, velocity/gate scaling, live note editing, and 2..16 quantized patternSlot banks.',
  },
  'automation-lane': {
    category: 'DAW & Mixing',
    description:
      'Host-PPQ breakpoint automation lane supporting linear, exponential, S-curve, and step segments, quantized A/B pattern banks (patternSlot), and sample-accurate bar-deadline arrival with glide/atStart/atEnd edges.',
  },
  'loudness-meter': {
    category: 'DAW & Mixing',
    description:
      'Broadcast ITU-R BS.1770-4 / EBU R128 loudness meter measuring K-weighted Momentary/Short-Term/Integrated LUFS, 4x oversampled True Peak dBTP, Stereo Correlation, and Crest Factor.',
  },
  'crossfade-router': {
    category: 'DAW & Mixing',
    description:
      '4-stereo-input equal-power A/B/C/D stem & DAW monitor controller with Dim (-20 dB), Mono Sum check, Solo-Side check, output trim, and click-free mute.',
  },
  convolver: {
    category: 'Space & Reverb',
    description:
      'Uniform-partitioned FFT stereo impulse-response convolver accepting user STEREO_PCM IRs plus 4 built-in studio IRs (ConcertHall, StudioPlate, SpringTank, GuitarCab4x12).',
  },
  'multiband-dynamics': {
    category: 'Dynamics & Shaping',
    description:
      'Phase-coherent 3-band Linkwitz-Riley (LR4) multiband upward and downward compressor (OTT sound-design expansion + mastering dynamics).',
  },
  vocoder: {
    category: 'Spectral & Additive',
    description:
      '20-band stereo channel vocoder with independent carrier and modulator inputs, continuous formant shift, unvoiced sibilance bypass, and bandwidth control.',
  },
  'bowed-string': {
    category: 'Sources',
    description:
      'Physical-modeling Helmholtz stick-slip bowed string waveguide with nut/bridge reflection filters, wooden body formant resonators, and expressive vibrato.',
  },
  'hammer-bank': {
    category: 'Sources',
    description:
      'Shared 88-key modal keyboard with finite hammer contact, sympathetic bridge coupling, variable dampers, sostenuto and soft pedal.',
  },
  'vented-reed': {
    category: 'Sources',
    description:
      'Pressure-driven single reed and variable register vent with two bidirectional bore sections and frequency-dependent bell reflection.',
  },
  'membrane-drum': {
    category: 'Sources',
    description:
      'Physical Chladni modal drum & percussion synthesizer driven by 12 Bessel-function membrane modes, impact tension pitch drop, radial strike position, and snare wire rattle.',
  },
  'chaos-osc': {
    category: 'Sources',
    description:
      'Nonlinear chaotic attractor audio oscillator & West-Coast CV generator (Lorenz, Rössler, Chua double-scroll, and Benjolin Rungler shift-register).',
  },
  'euclidean-seq': {
    category: 'MIDI & Composition',
    description:
      'Bjorklund Euclidean rhythm generator (E(k, n)) synced to host PPQ with rotation, accents, swing, and MIDI + Gate/Velocity CV. Seed zero replays the original chance stream on reset. Positive seeds repeat decisions by grid step.',
  },
  'step-sequencer': {
    category: 'MIDI & Composition',
    description:
      '16-step polymetric MIDI + 1V/oct CV sequencer with Forward/Reverse/Pendulum/Random directions, live step editing, swing, transpose, and built-in patterns.',
  },
  'step-sequencer-v2': {
    category: 'MIDI & Composition',
    description: 'Step sequencer with a one-frame attack output independent of the sustained gate.',
  },
  'event-counter': {
    category: 'MIDI & Composition',
    description:
      'Advance an index on rising edges and pulse on wrap. Reset wins simultaneous edges.',
  },
  'region-selector': {
    category: 'MIDI & Composition',
    description:
      'Route a strike to matching MIDI layers by key, velocity and articulation. Group alternate takes across linked mics. Release follows the original selection.',
  },
  'turing-machine': {
    category: 'MIDI & Composition',
    description:
      'West-Coast 16-bit probabilistic shift-register melody loop (lock from pure random to repeating loop) quantized to 8 musical scales with MIDI + Pitch/Gate CV. Select a fixed byte, active width or endpoint-inclusive pitch tap.',
  },
  'chord-engine': {
    category: 'MIDI & Composition',
    description:
      'Diatonic, modal & extended harmonic chord generator (Triads, 7ths, 9ths, Sus4, Quartal, Drop-2, PowerOct) with smooth automatic voice-leading and clean NoteOff tracking.',
  },
  'markov-melody': {
    category: 'MIDI & Composition',
    description:
      'First-order Markov-chain generative melody composer with tonic gravity, stepwise/leap bias, rest probability, phrase memory, and custom 8x8 transition matrix uploads.',
  },
  'microtonal-mapper': {
    category: 'MIDI & Composition',
    description:
      'Scala & non-Western microtonal pitch mapper (12-TET, 5-Limit Just, Pythagorean, 19-TET, 24-TET Maqam, 31-TET, Bohlen-Pierce, Slendro, plus custom cent tables) outputting MPE MIDI + exact freqHz CV.',
  },
  'multiband-split': {
    category: 'Filters & EQ',
    description:
      'Phase-coherent 3-band Linkwitz-Riley 4th-order (LR4, 24 dB/oct) stereo crossover outputting flat-summing low, mid, and high bands.',
  },
  'time-shaper': {
    category: 'Time & Space',
    description:
      'Real-time varispeed time-curve scrub, Vinyl Brake / Tape Stop, Half-Time, and tempo-synced Reverse buffer FX.',
  },
  'cv-quantizer': {
    category: 'Modulation & CV',
    description:
      'Snaps continuous CV (semitones/MIDI or Hz) to the nearest degree of a musical scale (Chromatic, Major, Minor, Dorian, Phrygian, Pentatonic, Harmonic Minor, Whole Tone).',
  },
  'pitch-detector': {
    category: 'Routing & Analysis',
    description:
      'Real-time normalized YIN monophonic fundamental pitch (F0) tracker with portamento glide, outputting freqHz, midiNote, confidence, and voiced gate CV.',
  },
  'pitch-sync-mangler': {
    category: 'Spectral & Additive',
    description:
      'Unified pitch-synchronous granular / TD-PSOLA vocal and synth mangler with independent Pitch, Formant, Smooth Grains, Alternator, Smear, and exact MIDI pitch-locking.',
  },
  'harmonic-fm-shifter': {
    category: 'Spectral & Additive',
    description:
      'F0-locked Hilbert SSB harmonic overtone ratio shifter and pitch-tracked phase/frequency modulation mangler.',
  },
  'spectral-smear': {
    category: 'Spectral & Additive',
    description:
      'Dual-character click-free pre-chain smear morphing continuously from rising-zero-crossing pitch-locked micro-loop (morph 0) to phase-coherent 512-pt 4x Hann STFT spectral time-blur (morph 1), with infinite Freeze hold.',
  },
  'mod-matrix': {
    category: 'Control & Modulation',
    description:
      'Sparse zero-allocation 8-source x 16-target CV modulation matrix with source-to-source cross-mod, per-target base/span/clamp, anti-click output smoothing, and 24-band live UI telemetry.',
  },
  biquad: {
    category: 'Filters & EQ',
    description:
      'Atomic stereo 2nd-order RBJ biquad filter (Lowpass, Highpass, Bandpass, Notch, Peak, LowShelf, HighShelf, Allpass) with stereo parameter modulation.',
  },
  'stereo-detector': {
    category: 'Dynamics & Shaping',
    description:
      'Independent and linked stereo envelopes with sample-rate hold, peak or power smoothing and linear amplitude outputs.',
  },
  'gain-computer': {
    category: 'Dynamics & Shaping',
    description:
      'Calibrated CV-in to CV-out dynamics transfer curve (DownwardComp, UpwardComp, Expander, Hysteretic Gate, Limiter) decoupled from any detector or crossover.',
  },
  'hilbert-transform': {
    category: 'Spectral & Additive',
    description:
      '12-pole phase-difference allpass Hilbert network outputting an exact 90-degree stereo analytic pair (inPhase, quadrature) with continuous phaseDeg rotation.',
  },
  'quadrature-osc': {
    category: 'Sources',
    description:
      'Stereo double-precision sine/cosine quadrature oscillator supporting signed frequency (-20 kHz to +20 kHz, including 0 Hz static hold) for SSB shifters and barberpole modulation.',
  },
  'through-zero-osc': {
    category: 'Sources',
    description:
      'Signed sine oscillator with separate stereo audio inputs for linear FM, phase, rising-edge sync and amplitude. Choose independent or averaged PM. Four substeps per frame and 18 frames of fixed latency.',
  },
  'schmitt-trigger': {
    category: 'Control & Modulation',
    description:
      'Per-sample hysteretic CV comparator with configurable high/low thresholds and refractory blanking window, outputting gate, rise, and fall triggers.',
  },
  'delay-tap': {
    category: 'Time & Space',
    description:
      'Atomic CV-addressed fractional circular delay and scrub buffer with Varispeed (cubic Hermite) and Crossfade modes, stereo parameter modulation, and ring freeze.',
  },
  'micro-looper': {
    category: 'Time & Space',
    description:
      'Zero-crossing-anchored dual-head stereo micro-looper with continuous signed speed (forward/reverse), Hann overlap crossfade, stereo modulation, freeze hold, and optional config.keepHistoryWarm for muted sends under idleSleep.',
  },
  'spectral-features': {
    category: 'Routing & Analysis',
    description:
      'Measures stereo spectral centroid, spread, rolloff, flatness, flux and crest. Holds control values between hops and emits one-sample tick and novelty pulses.',
    analysis: Object.freeze({
      window: 'periodic-hann',
      windowFrames: 2048,
      hopFrames: 512,
      firstTickFrame: 2047,
      centerAgeFrames: 1023,
      channelPolicy: 'mean-stereo-power',
    }),
  },
  'spectral-mask': {
    category: 'Spectral & Additive',
    description:
      'Attenuates overlapping programme frequencies using a stereo key and a shared gain per bin. Retains programme phase with 2048 samples of fixed latency, including at zero amount.',
  },
  'spectral-freeze': {
    category: 'Spectral & Additive',
    description:
      'Phase-coherent 512-point 4x Hann COLA STFT spectral freezer and bin-persistence smear with brightness tilt and latency-compensated dry/wet mix.',
  },
  'neural-amp': {
    category: 'Neural Audio',
    description:
      'Zero-allocation real-time neural amp & nonlinear saturator supporting NAM v0.5-v0.7 WaveNet/LSTM, AIDA-X GRU, GuitarML Proteus, and compact MFNN binary hot-swap with automatic sample-rate adaptation and built-in MIT starter models.',
  },
  'neural-mlp': {
    category: 'Neural Audio',
    description:
      'Zero-allocation 4x4 control regressor and audio-rate SIREN/MLP waveshaper with lock-free MFNN hot-swap and built-in starter presets.',
  },
  'ddsp-voice': {
    category: 'Neural Audio',
    description:
      'Causal neural DDSP control decoder emitting block-interpolated SignalKind::Partials (up to 32 anti-aliased harmonics) alongside synchronized 65-band overlap-add filtered noise, driven by MIDI, CV, or causal MPM audio tracking.',
  },
  'neural-classifier': {
    category: 'Neural Audio',
    description:
      'Ultra-low-latency (<10 ms) decoupled AmpSlice onset gate + 28-feature causal DS-MicroTCN classifier emitting percussion MIDI triggers, 4-shot live cosine prototype calibration, and 1-Euro-filtered continuous MorphBank (x, y) timbre coordinates.',
  },
  'neural-sampler': {
    category: 'Neural Audio',
    description:
      '12-voice lock-free real-time neural one-shot sampler with 24-tap sinc transposition, 8-take Reload-Every-Hit lookahead ring, RIFF 24-bit WAV + DFRM recipe recall (slot 0 MNS1 state, slot 1 GenerationRequest JSON/status, slot 2 raw DFRM WAV), and optional native Drumform GGML generation backend.',
  },
};

/** Verified `meter(band)` telemetry contracts across core and official pack nodes. */
export const NODE_METERS = Object.freeze({
  'audio-tap': Object.freeze([
    '0: rmsL (linear)',
    '1: rmsR (linear)',
    '2: peakL (linear)',
    '3: peakR (linear)',
    '4: correlation (-1..+1)',
  ]),
  compressor: Object.freeze(['0: gainReductionDb (dB, <= 0)']),
  limiter: Object.freeze(['0: gainReductionDb (dB, <= 0)']),
  'noise-gate': Object.freeze(['0: gainReductionDb (dB, <= 0)']),
  'transient-shaper': Object.freeze(['0: envelopeDelta (-1..+1)']),
  'stereo-widener': Object.freeze(['0: correlation (-1..+1)']),
  'multiband-dynamics': Object.freeze(['0: lowGrDb (dB)', '1: midGrDb (dB)', '2: highGrDb (dB)']),
  mseg: Object.freeze(['0: phase (0..1)', '1: out (0..1 or -1..+1 when bipolar)']),
  'mod-matrix': Object.freeze([
    '0..7: effSrc[0..7] (post-xmod source)',
    '8..23: out[0..15] (final target output)',
  ]),
  'channel-strip': Object.freeze([
    '0: peakL',
    '1: peakR',
    '2: rmsL',
    '3: rmsR',
    '4: clipped (0|1)',
  ]),
  'bus-mixer': Object.freeze(['0: peakL', '1: peakR', '2: rmsL', '3: rmsR']),
  'loudness-meter': Object.freeze([
    '0: momentaryLufs',
    '1: shortTermLufs',
    '2: integratedLufs',
    '3: truePeakDbtp',
    '4: correlation (-1..+1)',
    '5: peakL',
    '6: peakR',
    '7: crestDb',
  ]),
  'clip-player': Object.freeze(['0: playheadNorm (0..1)', '1: playing (0|1)', '2: peak']),
  'sample-region': Object.freeze(['0: playheadNorm (0..1)', '1: playing (0|1)']),
  'sample-instrument': Object.freeze(['0: activeVoices', '1..N: voicePlayheadNorm (-1 when idle)']),
  'sample-slicer': Object.freeze([
    '0: playheadNorm (0..1)',
    '1: activeSlice (-1 when idle)',
    '2: activeVoices',
    '3: peak',
  ]),
  'loop-layer': Object.freeze([
    '0: positionSamples',
    '1: bars',
    '2: playing (0|1)',
    '3: lengthSamples',
    '4: pending',
    '5: canUndo (0|1)',
    '6: pendingAction (0=idle,1=play,2=stop,3=mute,4=clear)',
  ]),
  'fft-spectrum': Object.freeze(['0..63: bandMagnitude (log-spaced)', '64: peakHz']),
  'spectrum-analyzer': Object.freeze(['0..N: bandMagnitude (dB/norm)']),
  eq8: Object.freeze(['0..63: magnitudeResponseDb (20 Hz..20 kHz log-spaced)']),
  'pitch-detector': Object.freeze([
    '0: freqHz',
    '1: midiNote',
    '2: confidence (0..1)',
    '3: voicedGate (0|1)',
  ]),
  'stream-player': Object.freeze(['0: peak', '1: playheadNorm (0..1)', '2: underruns']),
  'stream-recorder': Object.freeze(['0: peak', '1: recording (0|1)', '2: overruns']),
  'neural-amp': Object.freeze([
    '0: outputRmsDb',
    '1: modelActive (0|1)',
    '2: modelSampleRateHz',
    '3: latencySamples',
  ]),
  'neural-mlp': Object.freeze(['0: y0', '1: y1', '2: y2', '3: y3']),
  'ddsp-voice': Object.freeze(['0: f0Hz', '1: loudness (0..1)', '2: voicedGate (0|1)']),
  'neural-classifier': Object.freeze([
    '0: classId (0=None,1=Kick,2=Snare,3=ClosedHat,4=OpenHat)',
    '1: confidence (0..1)',
    '2: morphX (-1..+1)',
    '3: morphY (-1..+1)',
    '4: onsetEnvelopeDb',
    '5: calibratedCount',
  ]),
  'neural-sampler': Object.freeze([
    '0: outputPeak',
    '1: readyUnheardTakes (0..8)',
    '2: activeVoices (0..12)',
    '3: genStatus (0=Idle,1=Generating,2=Ready,3=Error)',
    '4: genVersion',
  ]),
});

/**
 * Lightweight audition hints for primitives whose defaults are silent until
 * excited by a gate, trigger, PCM sample, or carrier signal.
 */
export const NODE_AUDITION_HINTS = Object.freeze({
  'plucked-string': Object.freeze({
    excitation: 'gate',
    sweetSpot: Object.freeze({ decaySec: 2.2, brightness: 0.72, stiffness: 0.12 }),
    pairsWith: Object.freeze(['voice-allocator', 'reverb']),
  }),
  'bowed-string': Object.freeze({
    excitation: 'gate',
    sweetSpot: Object.freeze({ bowPressure: 0.55, bowVelocity: 0.65, bowPosition: 0.18 }),
    pairsWith: Object.freeze(['voice-allocator', 'early-reflections']),
  }),
  'membrane-drum': Object.freeze({
    excitation: 'trigger',
    sweetSpot: Object.freeze({ pitchHz: 140, decaySec: 0.45, tension: 0.35 }),
    pairsWith: Object.freeze(['clock', 'compressor']),
  }),
  'hammer-bank': Object.freeze({
    excitation: 'trigger',
    sweetSpot: Object.freeze({ frequency: 220, hardness: 0.6, decaySec: 1.8 }),
    pairsWith: Object.freeze(['voice-allocator', 'modal-bank']),
  }),
  'vented-reed': Object.freeze({
    excitation: 'gate',
    sweetSpot: Object.freeze({ breathPressure: 0.65, reedStiffness: 0.45 }),
    pairsWith: Object.freeze(['voice-allocator', 'reverb']),
  }),
  'sample-region': Object.freeze({
    excitation: 'sample+trigger',
    pairsWith: Object.freeze(['clock', 'svf']),
  }),
  'sample-instrument': Object.freeze({
    excitation: 'sample+midi',
    pairsWith: Object.freeze(['midi-input', 'reverb']),
  }),
  'sample-slicer': Object.freeze({
    excitation: 'sample+midi',
    pairsWith: Object.freeze(['midi-input', 'compressor']),
  }),
  granulator: Object.freeze({
    excitation: 'audio',
    sweetSpot: Object.freeze({ grainSizeMs: 85, density: 14, mix: 0.85 }),
    pairsWith: Object.freeze(['extended-oscillator', 'reverb']),
  }),
  convolver: Object.freeze({
    excitation: 'audio+ir',
    sweetSpot: Object.freeze({ mix: 0.45 }),
    pairsWith: Object.freeze(['extended-oscillator']),
  }),
  vocoder: Object.freeze({
    excitation: 'carrier+modulator',
    sweetSpot: Object.freeze({ mix: 1.0 }),
    pairsWith: Object.freeze(['extended-oscillator', 'noise']),
  }),
  adsr: Object.freeze({
    excitation: 'gate',
    sweetSpot: Object.freeze({ attack: 0.01, decay: 0.18, sustain: 0.6, release: 0.25 }),
    pairsWith: Object.freeze(['oscillator', 'modulated-gain']),
  }),
  mseg: Object.freeze({
    excitation: 'gate',
    sweetSpot: Object.freeze({ rateHz: 1.5 }),
    pairsWith: Object.freeze(['modulated-svf', 'wavetable-osc']),
  }),
});
