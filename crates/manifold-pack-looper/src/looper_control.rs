//! Control-rate looper logic: transport and record state, record-mode policy,
//! musical quantization, tempo inference, forward-commit scheduling and the
//! smoothed playback gate. Each kernel is a per-sample state machine over
//! control signals so it can be composed with any loop layer in the graph.
//!
//! Ported from the legacy `TransportStateNode`, `RecordStateNode`,
//! `RecordModePolicyNode`, `Quantizer`, `ForwardCommitSchedulerNode` and
//! `PlaybackStateGateNode`, and Main's tempo inference in `looper_baseline.lua`.

/// Bar lengths Main's first-loop inference chooses between.
pub const LEGAL_BARS: [f32; 9] = [0.0625, 0.125, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0];

pub const MIN_TEMPO: f32 = 20.0;
pub const MAX_TEMPO: f32 = 300.0;

/// Samples in one bar of 4/4 at `tempo` beats per minute.
pub fn samples_per_bar(sample_rate: f32, tempo: f32) -> f32 {
    sample_rate * 240.0 / tempo.clamp(MIN_TEMPO, MAX_TEMPO)
}

fn high(value: f32) -> bool {
    value >= 0.5
}

/// Rising-edge detector over a control signal.
#[derive(Clone, Copy, Debug, Default)]
pub struct Edge {
    was_high: bool,
}

impl Edge {
    pub fn rose(&mut self, value: f32) -> bool {
        let now = high(value);
        let rose = now && !self.was_high;
        self.was_high = now;
        rose
    }
    pub fn fell(&mut self, value: f32) -> bool {
        let now = high(value);
        let fell = !now && self.was_high;
        self.was_high = now;
        fell
    }
    pub fn high(&self) -> bool {
        self.was_high
    }
    pub fn reset(&mut self) {
        self.was_high = false;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum TransportMode {
    Stopped = 0,
    Playing = 1,
    Paused = 2,
}

/// Play/pause/stop state machine with section-relative Beat-1 Phase Origin Reset.
/// Stop asks the player to reset its playhead by emitting a one-sample `reset` trigger.
pub const CMD_RESET_PHASE_ORIGIN: u32 = 1;
pub const CMD_SET_BEATS_PER_BAR: u32 = 2;

#[derive(Clone, Copy, Debug)]
pub struct TransportState {
    state: TransportMode,
    play: Edge,
    pause: Edge,
    stop: Edge,
    phase_origin_ppq: f64,
    beats_per_bar: f64,
    last_ppq: f64,
    pending_origin_capture: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransportOutput {
    /// 1 while playing.
    pub playing: f32,
    /// 0 stopped, 1 playing, 2 paused.
    pub state: f32,
    /// 1 on the sample a stop was accepted.
    pub reset: f32,
}

impl Default for TransportState {
    fn default() -> Self {
        Self::new()
    }
}

impl TransportState {
    pub fn new() -> Self {
        Self {
            state: TransportMode::Stopped,
            play: Edge::default(),
            pause: Edge::default(),
            stop: Edge::default(),
            phase_origin_ppq: 0.0,
            beats_per_bar: 4.0,
            last_ppq: 0.0,
            pending_origin_capture: false,
        }
    }
    pub fn state(&self) -> TransportMode {
        self.state
    }
    pub fn set_state(&mut self, state: TransportMode) {
        self.state = state;
    }
    pub fn phase_origin_ppq(&self) -> f64 {
        self.phase_origin_ppq
    }
    pub fn beats_per_bar(&self) -> f64 {
        self.beats_per_bar
    }
    pub fn relative_ppq(&self) -> f64 {
        (self.last_ppq - self.phase_origin_ppq).max(0.0)
    }
    pub fn bar_phase(&self) -> f32 {
        let bpb = self.beats_per_bar.max(0.25);
        ((self.relative_ppq() / bpb).rem_euclid(1.0)) as f32
    }
    /// Set Beat-1 phase origin explicitly (section-relative Launch Q, independent of host bar 1).
    pub fn reset_phase_origin_at(&mut self, ppq: f64) -> bool {
        if !ppq.is_finite() || ppq < 0.0 {
            return false;
        }
        self.phase_origin_ppq = ppq;
        self.pending_origin_capture = false;
        true
    }
    /// Arm Beat-1 phase origin capture on the next observed transport PPQ.
    pub fn request_phase_origin_reset(&mut self) {
        self.pending_origin_capture = true;
    }
    pub fn set_beats_per_bar(&mut self, bpb: f64) -> bool {
        if !bpb.is_finite() || !(0.25..=64.0).contains(&bpb) {
            return false;
        }
        self.beats_per_bar = bpb;
        true
    }
    /// Observe host transport PPQ at block start (zero locks/allocs).
    pub fn observe_transport_ppq(&mut self, ppq: f64) {
        if !ppq.is_finite() {
            return;
        }
        self.last_ppq = ppq;
        if self.pending_origin_capture {
            self.phase_origin_ppq = ppq.max(0.0);
            self.pending_origin_capture = false;
        }
    }
    pub fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        match opcode {
            CMD_RESET_PHASE_ORIGIN => {
                if args.is_empty() {
                    self.request_phase_origin_reset();
                    true
                } else if args.len() == 1 {
                    self.reset_phase_origin_at(f64::from(args[0]))
                } else {
                    false
                }
            }
            CMD_SET_BEATS_PER_BAR => args.len() == 1 && self.set_beats_per_bar(f64::from(args[0])),
            _ => false,
        }
    }
    pub fn reset(&mut self) {
        *self = Self::new();
    }
    /// Later edges in the same sample win in the order play, pause, stop, so a
    /// simultaneous play and stop leaves the transport stopped.
    pub fn process_sample(&mut self, play: f32, pause: f32, stop: f32) -> TransportOutput {
        let mut reset = false;
        if self.play.rose(play) {
            self.state = TransportMode::Playing;
        }
        if self.pause.rose(pause) {
            self.state = TransportMode::Paused;
        }
        if self.stop.rose(stop) {
            self.state = TransportMode::Stopped;
            reset = true;
        }
        TransportOutput {
            playing: f32::from(self.state == TransportMode::Playing),
            state: self.state as u32 as f32,
            reset: f32::from(reset),
        }
    }
}

/// Record arm/disarm with a sample-accurate take length. The `take` output
/// carries the recorded duration in frames for exactly one sample when
/// recording stops, so a policy node can turn it into a commit.
#[derive(Clone, Copy, Debug, Default)]
pub struct RecordState {
    recording: bool,
    recorded: u64,
    start: Edge,
    stop: Edge,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RecordOutput {
    /// 1 while recording.
    pub recording: f32,
    /// Frames recorded so far in the live take.
    pub recorded: f32,
    /// Frames in the finished take on the sample recording stopped, else 0.
    pub take: f32,
}

impl RecordState {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn recording(&self) -> bool {
        self.recording
    }
    pub fn recorded(&self) -> u64 {
        self.recorded
    }
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    /// `record` toggles on each rising edge; `stop` ends a take explicitly.
    pub fn process_sample(&mut self, record: f32, stop: f32) -> RecordOutput {
        let mut take = 0.0;
        if self.start.rose(record) {
            if self.recording {
                take = self.recorded as f32;
                self.recording = false;
            } else {
                self.recording = true;
                self.recorded = 0;
            }
        }
        if self.stop.rose(stop) && self.recording {
            take = self.recorded as f32;
            self.recording = false;
        }
        if self.recording {
            self.recorded += 1;
        }
        RecordOutput {
            recording: f32::from(self.recording),
            recorded: self.recorded as f32,
            take,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum RecordMode {
    FirstLoop = 0,
    Free = 1,
    Traditional = 2,
    Retrospective = 3,
}

impl RecordMode {
    pub fn from_index(index: u32) -> Self {
        match index {
            0 => Self::FirstLoop,
            1 => Self::Free,
            2 => Self::Traditional,
            _ => Self::Retrospective,
        }
    }
    /// Traditional and Retrospective commit from the rolling capture ring
    /// instead of a recorded span.
    pub fn uses_retrospective_commit(self) -> bool {
        matches!(self, Self::Traditional | Self::Retrospective)
    }
    /// Traditional arms a forward commit while no loop plays.
    pub fn schedules_forward_commit_when_idle(self) -> bool {
        self == Self::Traditional
    }
    /// First Loop infers tempo from the take instead of quantizing to one.
    pub fn infers_tempo(self) -> bool {
        self == Self::FirstLoop
    }
}

/// Exposes the record mode as gates so a graph can route a take to tempo
/// inference, quantization or forward scheduling without scripting.
#[derive(Clone, Copy, Debug)]
pub struct RecordModePolicy {
    mode: RecordMode,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PolicyOutput {
    pub infers_tempo: f32,
    pub retrospective: f32,
    pub forward: f32,
}

impl RecordModePolicy {
    pub fn new(mode: u32) -> Self {
        Self {
            mode: RecordMode::from_index(mode),
        }
    }
    pub fn mode(&self) -> RecordMode {
        self.mode
    }
    pub fn set_mode(&mut self, mode: f32) -> bool {
        if !mode.is_finite() {
            return false;
        }
        self.mode = RecordMode::from_index(mode.round().clamp(0.0, 3.0) as u32);
        true
    }
    pub fn output(&self) -> PolicyOutput {
        PolicyOutput {
            infers_tempo: f32::from(self.mode.infers_tempo()),
            retrospective: f32::from(self.mode.uses_retrospective_commit()),
            forward: f32::from(self.mode.schedules_forward_commit_when_idle()),
        }
    }
}

/// Musical divisions of one 4/4 bar, as fractions of a bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Division {
    Bar = 0,
    Half = 1,
    Quarter = 2,
    Eighth = 3,
    Sixteenth = 4,
    Triplet = 5,
    Dotted = 6,
}

impl Division {
    pub const ALL: [Division; 7] = [
        Self::Bar,
        Self::Half,
        Self::Quarter,
        Self::Eighth,
        Self::Sixteenth,
        Self::Triplet,
        Self::Dotted,
    ];
    /// Legacy default: straight divisions down to a sixteenth.
    pub const STRAIGHT: u32 = 0b1_1111;
    pub fn bars(self) -> f32 {
        match self {
            Self::Bar => 1.0,
            Self::Half => 0.5,
            Self::Quarter => 0.25,
            Self::Eighth => 0.125,
            Self::Sixteenth => 0.0625,
            Self::Triplet => 1.0 / 3.0,
            Self::Dotted => 1.5,
        }
    }
    pub fn bit(self) -> u32 {
        1 << self as u32
    }
}

/// Quantize a duration in frames to the nearest multiple of the legal division
/// that lies closest to it. Mirrors `Quantizer::quantizeToNearestLegal`, with
/// whole-frame grids and a one-frame minimum so a tiny take never collapses.
#[derive(Clone, Copy, Debug)]
pub struct MusicalQuantizer {
    allowed: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quantized {
    pub frames: usize,
    pub bars: f32,
}

impl MusicalQuantizer {
    pub fn new(allowed: u32) -> Self {
        Self {
            allowed: if allowed & 0x7f == 0 {
                Division::STRAIGHT
            } else {
                allowed & 0x7f
            },
        }
    }
    pub fn allowed(&self) -> u32 {
        self.allowed
    }
    pub fn set_allowed(&mut self, mask: f32) -> bool {
        if !mask.is_finite() || mask < 0.0 {
            return false;
        }
        let mask = mask.round() as u32 & 0x7f;
        if mask == 0 {
            return false;
        }
        self.allowed = mask;
        true
    }
    pub fn division_frames(samples_per_bar: f32, division: Division) -> usize {
        (samples_per_bar * division.bars()).trunc().max(1.0) as usize
    }
    pub fn quantize(&self, frames: f32, samples_per_bar: f32) -> Quantized {
        if !frames.is_finite() || !samples_per_bar.is_finite() || samples_per_bar <= 0.0 {
            return Quantized {
                frames: 0,
                bars: 0.0,
            };
        }
        let frames = frames.max(0.0);
        let mut best = Quantized {
            frames: frames.round() as usize,
            bars: frames / samples_per_bar,
        };
        let mut best_distance = f32::INFINITY;
        for division in Division::ALL {
            if self.allowed & division.bit() == 0 {
                continue;
            }
            let grid = Self::division_frames(samples_per_bar, division) as f32;
            let candidate = (frames / grid).round() * grid;
            let distance = (candidate - frames).abs();
            if distance < best_distance {
                best_distance = distance;
                best = Quantized {
                    frames: candidate as usize,
                    bars: candidate / samples_per_bar,
                };
            }
        }
        if best.frames == 0 {
            best.frames = 1;
            best.bars = 1.0 / samples_per_bar;
        }
        best
    }
}

/// Main's first-loop inference: pick the legal bar count whose implied tempo
/// is closest to the target, preferring more bars on a tie.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InferredTempo {
    pub tempo: f32,
    pub bars: f32,
}

pub fn infer_tempo(frames: f32, sample_rate: f32, target_bpm: f32) -> Option<InferredTempo> {
    if !frames.is_finite() || frames <= 0.0 || !sample_rate.is_finite() || sample_rate <= 0.0 {
        return None;
    }
    let target = if target_bpm.is_finite() {
        target_bpm.clamp(MIN_TEMPO, MAX_TEMPO)
    } else {
        120.0
    };
    let minutes = frames / sample_rate / 60.0;
    let bars = LEGAL_BARS
        .into_iter()
        .min_by(|a, b| {
            let da = (a * 4.0 / minutes - target).abs();
            let db = (b * 4.0 / minutes - target).abs();
            da.total_cmp(&db).then_with(|| b.total_cmp(a))
        })
        .unwrap();
    Some(InferredTempo {
        tempo: (bars * 4.0 / minutes).clamp(MIN_TEMPO, MAX_TEMPO),
        bars,
    })
}

pub const CMD_TEMPO_DOUBLE: u32 = 1;
pub const CMD_TEMPO_HALVE: u32 = 2;
pub const CMD_TEMPO_SET: u32 = 3;

/// Holds the last inferred tempo and bar count; a new take re-infers.
/// Supports non-destructive `x2` / `/2` octave tempo flips (`BPM decider` pattern)
/// that emit updated tempo requests via the control output wire.
#[derive(Clone, Copy, Debug)]
pub struct TempoInference {
    sample_rate: f32,
    target_bpm: f32,
    tempo: f32,
    bars: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempoOutput {
    pub tempo: f32,
    /// Bars of the last take, only non-zero on the sample it was inferred.
    pub bars: f32,
}

impl TempoInference {
    pub fn new(sample_rate: f32, target_bpm: f32) -> Self {
        Self {
            sample_rate,
            target_bpm: target_bpm.clamp(MIN_TEMPO, MAX_TEMPO),
            tempo: target_bpm.clamp(MIN_TEMPO, MAX_TEMPO),
            bars: 0.0,
        }
    }
    pub fn tempo(&self) -> f32 {
        self.tempo
    }
    pub fn target_bpm(&self) -> f32 {
        self.target_bpm
    }
    pub fn set_target_bpm(&mut self, bpm: f32) -> bool {
        if !bpm.is_finite() {
            return false;
        }
        self.target_bpm = bpm.clamp(MIN_TEMPO, MAX_TEMPO);
        true
    }
    pub fn restore(&mut self, tempo: f32) -> bool {
        if !tempo.is_finite() {
            return false;
        }
        self.tempo = tempo.clamp(MIN_TEMPO, MAX_TEMPO);
        true
    }
    /// Octave flip `x2` (doubles inferred tempo and bar count within legal BPM bounds).
    pub fn double_tempo(&mut self) -> bool {
        let next = self.tempo * 2.0;
        if next > MAX_TEMPO {
            return false;
        }
        self.tempo = next;
        if self.bars > 0.0 {
            self.bars *= 2.0;
        }
        true
    }
    /// Octave flip `/2` (halves inferred tempo and bar count within legal BPM bounds).
    pub fn halve_tempo(&mut self) -> bool {
        let next = self.tempo * 0.5;
        if next < MIN_TEMPO {
            return false;
        }
        self.tempo = next;
        if self.bars > 0.0 {
            self.bars *= 0.5;
        }
        true
    }
    pub fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        match opcode {
            CMD_TEMPO_DOUBLE => args.is_empty() && self.double_tempo(),
            CMD_TEMPO_HALVE => args.is_empty() && self.halve_tempo(),
            CMD_TEMPO_SET => args.len() == 1 && self.restore(args[0]),
            _ => false,
        }
    }
    /// `take` is a finished-take length in frames, or 0 for no event.
    pub fn process_sample(&mut self, take: f32) -> TempoOutput {
        let mut bars = 0.0;
        if take > 0.0
            && let Some(inferred) = infer_tempo(take, self.sample_rate, self.target_bpm)
        {
            self.tempo = inferred.tempo;
            self.bars = inferred.bars;
            bars = inferred.bars;
        }
        TempoOutput {
            tempo: self.tempo,
            bars,
        }
    }
    pub fn last_bars(&self) -> f32 {
        self.bars
    }
    /// Forget the last take; the inferred tempo is retained.
    pub fn reset(&mut self) {
        self.bars = 0.0;
    }
}

/// Arm a commit of `bars` and fire it once that many bars have elapsed.
#[derive(Clone, Copy, Debug, Default)]
pub struct ForwardCommitScheduler {
    armed: Option<Armed>,
    arm: Edge,
    clear: Edge,
}

#[derive(Clone, Copy, Debug)]
struct Armed {
    bars: f32,
    wait: f64,
    elapsed: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SchedulerOutput {
    /// 1 while armed.
    pub armed: f32,
    /// Bars committed, on the sample the scheduler fires, else 0.
    pub fire: f32,
    /// Elapsed fraction of the armed wait, 0 when idle.
    pub progress: f32,
}

impl ForwardCommitScheduler {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn armed(&self) -> Option<f32> {
        self.armed.map(|a| a.bars)
    }
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn arm(&mut self, bars: f32, samples_per_bar: f32) -> bool {
        if !bars.is_finite()
            || bars <= 0.0
            || !samples_per_bar.is_finite()
            || samples_per_bar <= 0.0
        {
            return false;
        }
        self.armed = Some(Armed {
            bars,
            wait: bars as f64 * samples_per_bar as f64,
            elapsed: 0.0,
        });
        true
    }
    pub fn clear(&mut self) {
        self.armed = None;
    }
    /// `arm` carries the bar count and arms on its rising edge; `clear`
    /// disarms on its rising edge. The wait is measured from the arm sample.
    pub fn process_sample(
        &mut self,
        arm: f32,
        clear: f32,
        samples_per_bar: f32,
    ) -> SchedulerOutput {
        if self.clear.rose(clear) {
            self.armed = None;
        }
        if self.arm.rose(f32::from(arm > 0.0)) {
            self.arm(arm, samples_per_bar);
        }
        let mut fire = 0.0;
        let mut progress = 0.0;
        if let Some(job) = self.armed.as_mut() {
            job.elapsed += 1.0;
            if job.elapsed >= job.wait {
                fire = job.bars;
                self.armed = None;
            } else {
                progress = (job.elapsed / job.wait) as f32;
            }
        }
        SchedulerOutput {
            armed: f32::from(self.armed.is_some()),
            fire,
            progress,
        }
    }
}

/// Smoothed gain that passes audio while `playing` is high and not muted.
/// 10 ms one-pole smoothing, as in `PlaybackStateGateNode`.
#[derive(Clone, Copy, Debug)]
pub struct PlaybackGate {
    gain: f32,
    coefficient: f32,
    muted: bool,
}

impl PlaybackGate {
    pub fn new(sample_rate: f32) -> Self {
        let sample_rate = if sample_rate > 1.0 {
            sample_rate
        } else {
            44_100.0
        };
        let coefficient = (1.0 - (-1.0 / (0.01 * sample_rate)).exp()).clamp(0.0001, 1.0);
        Self {
            gain: 0.0,
            coefficient,
            muted: false,
        }
    }
    pub fn gain(&self) -> f32 {
        self.gain
    }
    pub fn muted(&self) -> bool {
        self.muted
    }
    pub fn set_muted(&mut self, muted: f32) -> bool {
        if !muted.is_finite() {
            return false;
        }
        self.muted = high(muted);
        true
    }
    pub fn reset(&mut self) {
        self.gain = 0.0;
    }
    /// Snap the gain to the current target, for preparation.
    pub fn settle(&mut self, playing: bool) {
        self.gain = f32::from(playing && !self.muted);
    }
    pub fn process_sample(&mut self, input: [f32; 2], playing: f32) -> [f32; 2] {
        let target = f32::from(high(playing) && !self.muted);
        self.gain += (target - self.gain) * self.coefficient;
        [input[0] * self.gain, input[1] * self.gain]
    }
    pub fn process_planar(&mut self, input: [&[f32]; 2], playing: &[f32], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        for frame in 0..in_l.len() {
            let [l, r] = self.process_sample([in_l[frame], in_r[frame]], playing[frame]);
            out_l[frame] = l;
            out_r[frame] = r;
        }
    }
}

/// The `musical-quantizer` graph node. Input 0 is a take length in frames
/// (an event: non-zero for one sample); input 1 is a tempo in bpm, with the
/// tempo parameter used while that input is zero or unconnected. Outputs
/// the quantized frames and bars on the sample the take arrives.
#[derive(Clone, Copy, Debug)]
pub struct MusicalQuantizerNode {
    quantizer: MusicalQuantizer,
    sample_rate: f32,
    tempo: f32,
    last: Quantized,
}

impl MusicalQuantizerNode {
    pub fn new(sample_rate: f32, divisions: u32) -> Self {
        Self {
            quantizer: MusicalQuantizer::new(divisions),
            sample_rate,
            tempo: 120.0,
            last: Quantized {
                frames: 0,
                bars: 0.0,
            },
        }
    }
    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        match id {
            0 => self.quantizer.set_allowed(value),
            1 => {
                if !value.is_finite() {
                    return false;
                }
                self.tempo = value.clamp(MIN_TEMPO, MAX_TEMPO);
                true
            }
            _ => false,
        }
    }
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.quantizer.allowed() as f32),
            1 => Some(self.tempo),
            _ => None,
        }
    }
    pub fn last(&self) -> Quantized {
        self.last
    }
    pub fn reset(&mut self) {
        self.last = Quantized {
            frames: 0,
            bars: 0.0,
        };
    }
    pub fn process_sample(&mut self, frames: f32, tempo: f32) -> Quantized {
        if frames <= 0.0 {
            return Quantized {
                frames: 0,
                bars: 0.0,
            };
        }
        let tempo = if tempo > 0.0 { tempo } else { self.tempo };
        self.last = self
            .quantizer
            .quantize(frames, samples_per_bar(self.sample_rate, tempo));
        self.last
    }
}

/// The `forward-commit-scheduler` graph node. Inputs: `arm` (bars; arms on
/// its rise above zero), `clear` trigger and a tempo in bpm with the tempo
/// parameter as fallback.
#[derive(Clone, Copy, Debug)]
pub struct ForwardCommitSchedulerNode {
    scheduler: ForwardCommitScheduler,
    sample_rate: f32,
    tempo: f32,
}

impl ForwardCommitSchedulerNode {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            scheduler: ForwardCommitScheduler::new(),
            sample_rate,
            tempo: 120.0,
        }
    }
    pub fn scheduler(&self) -> &ForwardCommitScheduler {
        &self.scheduler
    }
    pub fn set_tempo(&mut self, tempo: f32) -> bool {
        if !tempo.is_finite() {
            return false;
        }
        self.tempo = tempo.clamp(MIN_TEMPO, MAX_TEMPO);
        true
    }
    pub fn tempo(&self) -> f32 {
        self.tempo
    }
    pub fn reset(&mut self) {
        self.scheduler.reset();
    }
    pub fn process_sample(&mut self, arm: f32, clear: f32, tempo: f32) -> SchedulerOutput {
        let tempo = if tempo > 0.0 { tempo } else { self.tempo };
        self.scheduler
            .process_sample(arm, clear, samples_per_bar(self.sample_rate, tempo))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_edges_drive_state_and_stop_emits_a_reset() {
        let mut transport = TransportState::new();
        let idle = transport.process_sample(0.0, 0.0, 0.0);
        assert_eq!(idle.playing, 0.0);
        let playing = transport.process_sample(1.0, 0.0, 0.0);
        assert_eq!(
            (playing.playing, playing.state, playing.reset),
            (1.0, 1.0, 0.0)
        );
        // Holding play high is not a new edge.
        let held = transport.process_sample(1.0, 1.0, 0.0);
        assert_eq!(held.state, 2.0);
        let stopped = transport.process_sample(1.0, 1.0, 1.0);
        assert_eq!(
            (stopped.playing, stopped.state, stopped.reset),
            (0.0, 0.0, 1.0)
        );
        let after = transport.process_sample(1.0, 1.0, 1.0);
        assert_eq!(after.reset, 0.0, "reset lasts one sample");
        assert_eq!(transport.process_sample(0.0, 0.0, 0.0).state, 0.0);
        assert_eq!(transport.process_sample(1.0, 0.0, 0.0).state, 1.0);
    }

    #[test]
    fn record_state_counts_the_take_and_reports_it_once() {
        let mut record = RecordState::new();
        assert_eq!(record.process_sample(0.0, 0.0).recording, 0.0);
        let first = record.process_sample(1.0, 0.0);
        assert_eq!(
            (first.recording, first.recorded, first.take),
            (1.0, 1.0, 0.0)
        );
        for _ in 0..98 {
            record.process_sample(1.0, 0.0);
        }
        let last = record.process_sample(0.0, 0.0);
        assert_eq!(last.recorded, 100.0);
        let done = record.process_sample(1.0, 0.0);
        assert_eq!((done.recording, done.take), (0.0, 100.0));
        assert_eq!(record.process_sample(0.0, 0.0).take, 0.0);
        // Explicit stop ends a take; a stop while idle is nothing.
        record.process_sample(1.0, 0.0);
        record.process_sample(1.0, 0.0);
        assert_eq!(record.process_sample(1.0, 1.0).take, 2.0);
        assert_eq!(record.process_sample(0.0, 0.0).take, 0.0);
        assert_eq!(record.process_sample(0.0, 1.0).take, 0.0);
    }

    #[test]
    fn record_mode_policy_matches_the_legacy_gates() {
        let policy = RecordModePolicy::new(0);
        assert_eq!(
            policy.output(),
            PolicyOutput {
                infers_tempo: 1.0,
                retrospective: 0.0,
                forward: 0.0
            }
        );
        let mut policy = RecordModePolicy::new(1);
        assert_eq!(
            policy.output(),
            PolicyOutput {
                infers_tempo: 0.0,
                retrospective: 0.0,
                forward: 0.0
            }
        );
        assert!(policy.set_mode(2.0));
        assert_eq!(
            policy.output(),
            PolicyOutput {
                infers_tempo: 0.0,
                retrospective: 1.0,
                forward: 1.0
            }
        );
        assert!(policy.set_mode(9.0));
        assert_eq!(policy.mode(), RecordMode::Retrospective);
        assert_eq!(
            policy.output(),
            PolicyOutput {
                infers_tempo: 0.0,
                retrospective: 1.0,
                forward: 0.0
            }
        );
        assert!(!policy.set_mode(f32::NAN));
    }

    #[test]
    fn quantizer_snaps_to_the_nearest_legal_grid() {
        let quantizer = MusicalQuantizer::new(Division::STRAIGHT);
        let spb = 16_000.0; // 1 bar at 120 bpm, 8 kHz
        // Main's free-mode case: 5,888 frames lands on the 1/8-bar grid.
        assert_eq!(
            quantizer.quantize(5_888.0, spb),
            Quantized {
                frames: 6_000,
                bars: 0.375
            }
        );
        assert_eq!(quantizer.quantize(16_100.0, spb).frames, 16_000);
        assert_eq!(
            quantizer.quantize(3.0, spb).frames,
            1,
            "a tiny take keeps one frame"
        );
        let triplets = MusicalQuantizer::new(Division::Triplet.bit());
        let third = MusicalQuantizer::division_frames(spb, Division::Triplet);
        assert_eq!(third, 5_333);
        assert_eq!(triplets.quantize(10_900.0, spb).frames, third * 2);
        let dotted = MusicalQuantizer::new(Division::Dotted.bit() | Division::Bar.bit());
        assert_eq!(dotted.quantize(23_000.0, spb).frames, 24_000);
        assert_eq!(
            MusicalQuantizer::new(0).allowed(),
            Division::STRAIGHT,
            "empty mask falls back"
        );
        assert_eq!(quantizer.quantize(100.0, 0.0).frames, 0);
    }

    #[test]
    fn tempo_inference_matches_main_first_loop() {
        let inferred = infer_tempo(16_000.0, 8_000.0, 120.0).unwrap();
        assert_eq!(inferred.bars, 1.0);
        assert!((inferred.tempo - 120.0).abs() < 1e-3);
        // Two seconds at a 60 bpm target reads as half a bar.
        let slow = infer_tempo(16_000.0, 8_000.0, 60.0).unwrap();
        assert_eq!(slow.bars, 0.5);
        assert!((slow.tempo - 60.0).abs() < 1e-3);
        assert!(infer_tempo(0.0, 8_000.0, 120.0).is_none());
        let mut node = TempoInference::new(8_000.0, 120.0);
        assert_eq!(
            node.process_sample(0.0),
            TempoOutput {
                tempo: 120.0,
                bars: 0.0
            }
        );
        let out = node.process_sample(16_000.0);
        assert_eq!(out.bars, 1.0);
        assert_eq!(node.process_sample(0.0).bars, 0.0, "bars is an event");
        assert!((node.tempo() - 120.0).abs() < 1e-3);
    }

    #[test]
    fn scheduler_fires_after_the_armed_bars_and_clear_disarms() {
        let mut scheduler = ForwardCommitScheduler::new();
        let spb = 100.0;
        let armed = scheduler.process_sample(0.5, 0.0, spb);
        assert_eq!(armed.armed, 1.0);
        assert_eq!(scheduler.armed(), Some(0.5));
        let mut fired = None;
        for sample in 1..100 {
            let out = scheduler.process_sample(0.5, 0.0, spb);
            if out.fire > 0.0 {
                fired = Some((sample, out.fire));
                break;
            }
            assert!(out.progress > 0.0 && out.progress < 1.0);
        }
        assert_eq!(fired, Some((49, 0.5)), "50 samples after arming");
        assert_eq!(scheduler.armed(), None);
        // Re-arm needs a fresh edge.
        assert_eq!(scheduler.process_sample(0.5, 0.0, spb).armed, 0.0);
        scheduler.process_sample(0.0, 0.0, spb);
        assert_eq!(scheduler.process_sample(2.0, 0.0, spb).armed, 1.0);
        assert_eq!(scheduler.process_sample(2.0, 1.0, spb).armed, 0.0);
        assert!(!scheduler.arm(0.0, spb));
    }

    #[test]
    fn playback_gate_ramps_over_ten_milliseconds() {
        let mut gate = PlaybackGate::new(48_000.0);
        let first = gate.process_sample([1.0, 1.0], 1.0);
        assert!(first[0] > 0.0 && first[0] < 0.01);
        for _ in 0..480 {
            gate.process_sample([1.0, 1.0], 1.0);
        }
        assert!(gate.gain() > 0.6 && gate.gain() < 0.7, "{}", gate.gain());
        for _ in 0..4_800 {
            gate.process_sample([1.0, 1.0], 1.0);
        }
        assert!(gate.gain() > 0.9999);
        assert!(gate.set_muted(1.0));
        for _ in 0..4_800 {
            gate.process_sample([1.0, 1.0], 1.0);
        }
        assert!(gate.gain() < 1e-4);
        gate.settle(true);
        assert_eq!(gate.gain(), 0.0, "muted settles closed");
        assert!(gate.set_muted(0.0));
        gate.settle(true);
        assert_eq!(gate.gain(), 1.0);
    }

    #[test]
    fn quantizer_and_scheduler_nodes_fall_back_to_their_tempo_parameter() {
        let mut quantizer = MusicalQuantizerNode::new(8_000.0, Division::STRAIGHT);
        assert_eq!(quantizer.process_sample(0.0, 0.0).frames, 0);
        assert_eq!(
            quantizer.process_sample(5_888.0, 0.0).frames,
            6_000,
            "120 bpm parameter"
        );
        assert_eq!(
            quantizer.process_sample(5_888.0, 60.0).frames,
            6_000,
            "60 bpm: 1/16 bar grid is 2,000"
        );
        assert!(quantizer.set_parameter(1, 240.0));
        assert_eq!(quantizer.process_sample(5_888.0, 0.0).frames, 6_000);
        assert_eq!(quantizer.last().bars, 0.75);
        let mut scheduler = ForwardCommitSchedulerNode::new(8_000.0);
        assert!(scheduler.set_tempo(240.0)); // 8,000 frames per bar
        scheduler.process_sample(0.0625, 0.0, 0.0); // 500 frames
        let mut fired_at = None;
        for sample in 1..600 {
            if scheduler.process_sample(0.0625, 0.0, 0.0).fire > 0.0 {
                fired_at = Some(sample);
                break;
            }
        }
        assert_eq!(fired_at, Some(499));
    }

    #[test]
    fn tempo_inference_octave_flips_preserve_musical_duration_and_respect_bounds() {
        let mut node = TempoInference::new(8_000.0, 120.0);
        let out = node.process_sample(16_000.0); // 1 bar at 120 BPM
        assert!((out.tempo - 120.0).abs() < 1e-3);
        assert_eq!(out.bars, 1.0);

        assert!(node.apply_command(CMD_TEMPO_DOUBLE, &[]));
        assert!((node.tempo() - 240.0).abs() < 1e-3);
        assert!((node.last_bars() - 2.0).abs() < 1e-3);
        // Doubling past MAX_TEMPO (300) is rejected cleanly.
        assert!(!node.apply_command(CMD_TEMPO_DOUBLE, &[]));
        assert!((node.tempo() - 240.0).abs() < 1e-3);

        assert!(node.apply_command(CMD_TEMPO_HALVE, &[]));
        assert!((node.tempo() - 120.0).abs() < 1e-3);
        assert!((node.last_bars() - 1.0).abs() < 1e-3);

        assert!(node.apply_command(CMD_TEMPO_HALVE, &[]));
        assert!((node.tempo() - 60.0).abs() < 1e-3);
        assert!((node.last_bars() - 0.5).abs() < 1e-3);
    }

    #[test]
    fn transport_state_beat1_phase_origin_reset_isolates_section_phase_from_host_bar1() {
        let mut tr = TransportState::new();
        tr.observe_transport_ppq(13.5);
        assert!((tr.relative_ppq() - 13.5).abs() < 1e-6);

        // Request live origin capture on the next observed PPQ (mid-song Beat 1 reset).
        assert!(tr.apply_command(CMD_RESET_PHASE_ORIGIN, &[]));
        tr.observe_transport_ppq(17.25);
        assert!((tr.phase_origin_ppq() - 17.25).abs() < 1e-6);
        assert!((tr.relative_ppq() - 0.0).abs() < 1e-6);
        assert!((tr.bar_phase() - 0.0).abs() < 1e-6);

        // Two beats later in 4/4 -> bar_phase == 0.5
        tr.observe_transport_ppq(19.25);
        assert!((tr.relative_ppq() - 2.0).abs() < 1e-6);
        assert!((tr.bar_phase() - 0.5).abs() < 1e-6);

        // Explicit origin + 3/4 time signature.
        assert!(tr.apply_command(CMD_SET_BEATS_PER_BAR, &[3.0]));
        assert!(tr.apply_command(CMD_RESET_PHASE_ORIGIN, &[20.0]));
        tr.observe_transport_ppq(21.5);
        assert!((tr.bar_phase() - 0.5).abs() < 1e-6);
    }
}
