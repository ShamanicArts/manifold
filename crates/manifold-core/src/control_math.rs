//! Scalar control utilities evaluated once per sample: arithmetic, curves,
//! selection, unit conversion, edge detection, triggered ramps and a tempo
//! clock. None of them allocate or block; every parameter is bounded.

fn finite(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

fn high(value: f32) -> bool {
    value >= 0.5
}

/// Arithmetic between two control signals: `out = op(a, b + constant)`.
pub struct CvMath {
    operation: u32,
    constant: f32,
    output: f32,
}

pub const MATH_OPERATIONS: u32 = 8;

impl CvMath {
    pub fn new(operation: u32, constant: f32) -> Self {
        Self {
            operation: operation.min(MATH_OPERATIONS - 1),
            constant: finite(constant),
            output: 0.0,
        }
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.operation as f32),
            1 => Some(self.constant),
            _ => None,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 if value.fract() == 0.0 && (0.0..MATH_OPERATIONS as f32).contains(&value) => {
                self.operation = value as u32
            }
            1 if (-1_000_000.0..=1_000_000.0).contains(&value) => self.constant = value,
            _ => return false,
        }
        true
    }

    pub fn reset(&mut self) {
        self.output = 0.0;
    }

    pub fn process_sample(&mut self, a: f32, b: f32) -> f32 {
        let a = finite(a);
        let b = finite(b) + self.constant;
        self.output = match self.operation {
            0 => a + b,
            1 => a - b,
            2 => a * b,
            3 => {
                if b.abs() > 1e-9 {
                    a / b
                } else {
                    0.0
                }
            }
            4 => a.min(b),
            5 => a.max(b),
            6 => 0.5 * (a + b),
            _ => {
                if b.abs() > 1e-9 {
                    a.rem_euclid(b.abs())
                } else {
                    0.0
                }
            }
        };
        self.output = finite(self.output);
        self.output
    }

    pub fn meter(&self) -> f32 {
        self.output
    }
}

/// Reshapes the magnitude of a control signal in 0..1 while keeping its sign.
pub struct CvCurve {
    shape: u32,
    amount: f32,
    output: f32,
}

pub const CURVE_SHAPES: u32 = 5;

impl CvCurve {
    pub fn new(shape: u32, amount: f32) -> Self {
        Self {
            shape: shape.min(CURVE_SHAPES - 1),
            amount: finite(amount).clamp(0.0, 1.0),
            output: 0.0,
        }
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.shape as f32),
            1 => Some(self.amount),
            _ => None,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 if value.fract() == 0.0 && (0.0..CURVE_SHAPES as f32).contains(&value) => {
                self.shape = value as u32
            }
            1 if (0.0..=1.0).contains(&value) => self.amount = value,
            _ => return false,
        }
        true
    }

    pub fn reset(&mut self) {
        self.output = 0.0;
    }

    pub fn process_sample(&mut self, input: f32) -> f32 {
        let input = finite(input);
        let magnitude = input.abs().min(1.0);
        let shaped = match self.shape {
            0 => magnitude,
            1 => magnitude.powf(1.0 + 3.0 * self.amount),
            2 => magnitude.powf(1.0 / (1.0 + 3.0 * self.amount)),
            3 => {
                let smooth = magnitude * magnitude * (3.0 - 2.0 * magnitude);
                magnitude + (smooth - magnitude) * self.amount
            }
            _ => magnitude + ((1.0 - magnitude) - magnitude) * self.amount,
        };
        self.output = shaped.copysign(input);
        if input == 0.0 {
            self.output = shaped;
        }
        self.output
    }

    pub fn meter(&self) -> f32 {
        self.output
    }
}

/// Routes one of eight control inputs to the output.
pub struct CvSelect {
    index: u32,
    output: f32,
    selected: u32,
}

pub const SELECT_INPUTS: usize = 8;

impl CvSelect {
    pub fn new(index: u32) -> Self {
        Self {
            index: index.min(SELECT_INPUTS as u32 - 1),
            output: 0.0,
            selected: 0,
        }
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        (id == 0).then_some(self.index as f32)
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if id != 0 || !value.is_finite() || value.fract() != 0.0 {
            return false;
        }
        if !(0.0..SELECT_INPUTS as f32).contains(&value) {
            return false;
        }
        self.index = value as u32;
        true
    }

    pub fn reset(&mut self) {
        self.output = 0.0;
    }

    pub fn process_sample(&mut self, inputs: [f32; SELECT_INPUTS], select: f32) -> f32 {
        let requested = finite(select).round() + self.index as f32;
        self.selected = requested.clamp(0.0, SELECT_INPUTS as f32 - 1.0) as u32;
        self.output = finite(inputs[self.selected as usize]);
        self.output
    }

    pub fn selected(&self) -> u32 {
        self.selected
    }

    pub fn meter(&self) -> f32 {
        self.output
    }
}

/// Unit conversion between the scalings musicians use for control values.
pub struct CvConvert {
    mode: u32,
    output: f32,
}

pub const CONVERT_MODES: u32 = 10;

pub fn convert(mode: u32, input: f32) -> f32 {
    let input = finite(input);
    let value = match mode {
        0 => 10f32.powf(input.clamp(-200.0, 200.0) / 20.0),
        1 => {
            if input.abs() <= 1e-6 {
                -120.0
            } else {
                (20.0 * input.abs().log10()).max(-120.0)
            }
        }
        2 => 440.0 * 2f32.powf((input.clamp(-200.0, 400.0) - 69.0) / 12.0),
        3 => {
            if input > 0.0 {
                69.0 + 12.0 * (input / 440.0).log2()
            } else {
                0.0
            }
        }
        4 => 2f32.powf(input.clamp(-240.0, 240.0) / 12.0),
        5 => {
            if input > 0.0 {
                12.0 * input.log2()
            } else {
                0.0
            }
        }
        6 | 7 => {
            if input > 0.0 {
                1000.0 / input
            } else {
                0.0
            }
        }
        8 => 0.5 * (input + 1.0),
        _ => 2.0 * input - 1.0,
    };
    finite(value)
}

impl CvConvert {
    pub fn new(mode: u32) -> Self {
        Self {
            mode: mode.min(CONVERT_MODES - 1),
            output: 0.0,
        }
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        (id == 0).then_some(self.mode as f32)
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if id != 0 || !value.is_finite() || value.fract() != 0.0 {
            return false;
        }
        if !(0.0..CONVERT_MODES as f32).contains(&value) {
            return false;
        }
        self.mode = value as u32;
        true
    }

    pub fn reset(&mut self) {
        self.output = 0.0;
    }

    pub fn process_sample(&mut self, input: f32) -> f32 {
        self.output = convert(self.mode, input);
        self.output
    }

    pub fn meter(&self) -> f32 {
        self.output
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EdgeOutput {
    pub rise: f32,
    pub fall: f32,
    pub state: f32,
}

/// Turns threshold crossings of a control signal into rise and fall triggers
/// and a state gate. A hold time stretches each trigger into a pulse.
pub struct EdgeDetector {
    sample_rate: f32,
    threshold: f32,
    hold_ms: f32,
    above: bool,
    rise_remaining: u32,
    fall_remaining: u32,
    last: EdgeOutput,
}

impl EdgeDetector {
    pub fn new(sample_rate: f32, threshold: f32, hold_ms: f32) -> Self {
        Self {
            sample_rate: if sample_rate > 1.0 {
                sample_rate
            } else {
                44_100.0
            },
            threshold: finite(threshold).clamp(-1.0, 1.0),
            hold_ms: finite(hold_ms).clamp(0.0, 1000.0),
            above: false,
            rise_remaining: 0,
            fall_remaining: 0,
            last: EdgeOutput::default(),
        }
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.threshold),
            1 => Some(self.hold_ms),
            _ => None,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 if (-1.0..=1.0).contains(&value) => self.threshold = value,
            1 if (0.0..=1000.0).contains(&value) => self.hold_ms = value,
            _ => return false,
        }
        true
    }

    pub fn reset(&mut self) {
        self.above = false;
        self.rise_remaining = 0;
        self.fall_remaining = 0;
        self.last = EdgeOutput::default();
    }

    fn hold_samples(&self) -> u32 {
        ((self.hold_ms * 0.001 * self.sample_rate).round() as u32).max(1)
    }

    pub fn process_sample(&mut self, input: f32) -> EdgeOutput {
        let above = finite(input) >= self.threshold;
        if above && !self.above {
            self.rise_remaining = self.hold_samples();
        } else if !above && self.above {
            self.fall_remaining = self.hold_samples();
        }
        self.above = above;
        let rise = self.rise_remaining > 0;
        let fall = self.fall_remaining > 0;
        self.rise_remaining = self.rise_remaining.saturating_sub(1);
        self.fall_remaining = self.fall_remaining.saturating_sub(1);
        self.last = EdgeOutput {
            rise: f32::from(rise),
            fall: f32::from(fall),
            state: f32::from(above),
        };
        self.last
    }

    pub fn last(&self) -> EdgeOutput {
        self.last
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RampOutput {
    pub value: f32,
    pub done: f32,
}

/// A triggered linear ramp from 0 to 1 over a duration. One-shot ramps hold
/// at 1, looping ramps wrap, free-running ramps loop from the first sample.
pub struct Ramp {
    sample_rate: f32,
    duration_ms: f32,
    mode: u32,
    position: f64,
    running: bool,
    trigger_high: bool,
    last: RampOutput,
}

pub const RAMP_MODES: u32 = 3;

impl Ramp {
    pub fn new(sample_rate: f32, duration_ms: f32, mode: u32) -> Self {
        let mode = mode.min(RAMP_MODES - 1);
        Self {
            sample_rate: if sample_rate > 1.0 {
                sample_rate
            } else {
                44_100.0
            },
            duration_ms: finite(duration_ms).clamp(1.0, 600_000.0),
            mode,
            position: 0.0,
            running: mode == 2,
            trigger_high: false,
            last: RampOutput::default(),
        }
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.duration_ms),
            1 => Some(self.mode as f32),
            _ => None,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 if (1.0..=600_000.0).contains(&value) => self.duration_ms = value,
            1 if value.fract() == 0.0 && (0.0..RAMP_MODES as f32).contains(&value) => {
                self.mode = value as u32;
                if self.mode == 2 {
                    self.running = true;
                }
            }
            _ => return false,
        }
        true
    }

    pub fn reset(&mut self) {
        self.position = 0.0;
        self.running = self.mode == 2;
        self.trigger_high = false;
        self.last = RampOutput::default();
    }

    pub fn process_sample(&mut self, trigger: f32) -> RampOutput {
        let trigger_high = high(finite(trigger));
        if trigger_high && !self.trigger_high {
            self.position = 0.0;
            self.running = true;
        }
        self.trigger_high = trigger_high;
        let mut done = 0.0;
        let value = (self.position as f32).clamp(0.0, 1.0);
        if self.running {
            let step = 1000.0_f64 / (f64::from(self.duration_ms) * f64::from(self.sample_rate));
            self.position += step;
            if self.mode == 0 {
                if self.position >= 1.0 - 0.25 * step {
                    done = 1.0;
                    self.position = 1.0;
                    self.running = false;
                }
            } else if self.position >= 1.0 - (1e-9_f64).min(0.25 * step) {
                done = 1.0;
                self.position -= 1.0;
            }
        }
        self.last = RampOutput { value, done };
        self.last
    }

    pub fn last(&self) -> RampOutput {
        self.last
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClockOutput {
    pub phase: f32,
    pub tick: f32,
    pub gate: f32,
}

/// Beats per cycle for each clock division choice.
pub const CLOCK_DIVISIONS: [f32; 10] = [
    4.0,
    2.0,
    1.0,
    0.5,
    0.25,
    0.125,
    2.0 / 3.0,
    1.0 / 3.0,
    1.0 / 6.0,
    0.75,
];

/// A tempo clock: a phase ramp per division cycle, a one-sample tick at each
/// cycle start and a gate for the first part of the cycle. Supports optional
/// classic odd-step swing and DAW host transport PPQ phase-lock.
pub struct Clock {
    sample_rate: f32,
    tempo: f32,
    division: u32,
    running: bool,
    pulse_width: f32,
    swing: f32,
    sync_host: bool,
    /// Continuous 2-step pair phase in `[0.0, 2.0)` so even/odd swing stays beat-locked.
    pair_phase: f64,
    in_odd_step: bool,
    reset_high: bool,
    pending_tick: bool,
    last: ClockOutput,
}

impl Clock {
    pub fn new(sample_rate: f32, tempo: f32, division: u32) -> Self {
        Self {
            sample_rate: if sample_rate > 1.0 {
                sample_rate
            } else {
                44_100.0
            },
            tempo: finite(tempo).clamp(20.0, 300.0),
            division: division.min(CLOCK_DIVISIONS.len() as u32 - 1),
            running: true,
            pulse_width: 0.5,
            swing: 0.0,
            sync_host: false,
            pair_phase: 0.0,
            in_odd_step: false,
            reset_high: false,
            pending_tick: true,
            last: ClockOutput::default(),
        }
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.tempo),
            1 => Some(self.division as f32),
            2 => Some(f32::from(self.running)),
            3 => Some(self.pulse_width),
            4 => Some(self.swing),
            5 => Some(f32::from(self.sync_host)),
            _ => None,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 if (20.0..=300.0).contains(&value) => self.tempo = value,
            1 if value.fract() == 0.0 && (0.0..CLOCK_DIVISIONS.len() as f32).contains(&value) => {
                self.division = value as u32
            }
            2 if value == 0.0 || value == 1.0 => self.running = value == 1.0,
            3 if (0.05..=0.95).contains(&value) => self.pulse_width = value,
            4 if (0.0..=0.75).contains(&value) => self.swing = value,
            5 if value == 0.0 || value == 1.0 => self.sync_host = value == 1.0,
            _ => return false,
        }
        true
    }

    pub fn sync_host_enabled(&self) -> bool {
        self.sync_host
    }

    /// Lock clock tempo and (while playing) 2-step phase to the DAW host transport.
    pub fn apply_host_transport(&mut self, transport: manifold_node::TransportState) {
        if !self.sync_host || !transport.valid {
            return;
        }
        if transport.tempo_bpm.is_finite() && transport.tempo_bpm > 0.0 {
            self.tempo = (transport.tempo_bpm as f32).clamp(20.0, 300.0);
        }
        if transport.playing && transport.ppq_position.is_finite() {
            let beats = f64::from(CLOCK_DIVISIONS[self.division as usize]);
            let next_pair = (transport.ppq_position / beats).rem_euclid(2.0);
            let split = 1.0 + f64::from(self.swing) * 0.5;
            let next_odd = next_pair >= split;
            // Fire a tick if we landed right on a step boundary after a seek or start
            let step_dist = if next_odd {
                next_pair - split
            } else {
                next_pair
            };
            if step_dist < 1e-6 {
                self.pending_tick = true;
            }
            self.pair_phase = next_pair;
            self.in_odd_step = next_odd;
        }
    }

    pub fn reset(&mut self) {
        self.pair_phase = 0.0;
        self.in_odd_step = false;
        self.reset_high = false;
        self.pending_tick = true;
        self.last = ClockOutput::default();
    }

    pub fn cycle_seconds(&self, tempo: f32) -> f32 {
        CLOCK_DIVISIONS[self.division as usize] * 60.0 / tempo
    }

    pub fn process_sample(&mut self, reset: f32, tempo_in: f32) -> ClockOutput {
        let reset_high = high(finite(reset));
        if reset_high && !self.reset_high {
            self.pair_phase = 0.0;
            self.in_odd_step = false;
            self.pending_tick = true;
        }
        self.reset_high = reset_high;
        let tempo = if tempo_in > 0.0 && tempo_in.is_finite() {
            tempo_in.clamp(20.0, 300.0)
        } else {
            self.tempo
        };
        // Split point of a 2-step pair: 1.0 when straight, up to 1.375 at 0.75 swing.
        let split = 1.0 + f64::from(self.swing) * 0.5;
        let local_phase = if self.pair_phase < split {
            (self.pair_phase / split) as f32
        } else {
            ((self.pair_phase - split) / (2.0 - split)) as f32
        };
        let phase = local_phase.clamp(0.0, 1.0);
        let tick = self.running && self.pending_tick;
        let gate = self.running && phase < self.pulse_width;
        if self.running {
            self.pending_tick = false;
            let increment = 1.0 / (self.cycle_seconds(tempo) as f64 * self.sample_rate as f64);
            self.pair_phase += increment;
            if self.pair_phase >= 2.0 {
                self.pair_phase -= 2.0;
                self.in_odd_step = false;
                self.pending_tick = true;
            } else if !self.in_odd_step && self.pair_phase >= split {
                self.in_odd_step = true;
                self.pending_tick = true;
            }
        }
        self.last = ClockOutput {
            phase,
            tick: f32::from(tick),
            gate: f32::from(gate),
        };
        self.last
    }

    pub fn last(&self) -> ClockOutput {
        self.last
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn math_operations_cover_arithmetic_and_bounds() {
        let mut add = CvMath::new(0, 0.5);
        assert_eq!(add.process_sample(1.0, 2.0), 3.5);
        let mut divide = CvMath::new(3, 0.0);
        assert_eq!(divide.process_sample(1.0, 0.0), 0.0);
        assert_eq!(divide.process_sample(1.0, 4.0), 0.25);
        let mut max = CvMath::new(5, 0.0);
        assert_eq!(max.process_sample(-1.0, 0.25), 0.25);
        let mut modulo = CvMath::new(7, 0.0);
        assert_eq!(modulo.process_sample(5.5, 2.0), 1.5);
        assert!(!add.set_parameter(0, 1.5));
        assert!(add.set_parameter(0, 6.0));
        assert_eq!(add.process_sample(1.0, -1.0), 0.25);
    }

    #[test]
    fn curves_keep_sign_and_endpoints() {
        let mut exponential = CvCurve::new(1, 1.0);
        assert_eq!(exponential.process_sample(0.0), 0.0);
        assert_eq!(exponential.process_sample(1.0), 1.0);
        assert!(exponential.process_sample(0.5) < 0.1);
        assert!(exponential.process_sample(-0.5) > -0.1 && exponential.process_sample(-0.5) < 0.0);
        let mut logarithmic = CvCurve::new(2, 1.0);
        assert!(logarithmic.process_sample(0.5) > 0.8);
        let mut inverted = CvCurve::new(4, 1.0);
        assert_eq!(inverted.process_sample(0.25), 0.75);
        let mut linear = CvCurve::new(0, 1.0);
        assert_eq!(linear.process_sample(0.3), 0.3);
    }

    #[test]
    fn select_routes_by_index_and_control() {
        let mut select = CvSelect::new(1);
        let vals = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
        assert_eq!(select.process_sample(vals, 0.0), 2.0);
        assert_eq!(select.process_sample(vals, 2.0), 4.0);
        assert_eq!(select.process_sample(vals, 6.0), 8.0);
        assert_eq!(select.process_sample(vals, 15.0), 8.0);
        assert_eq!(select.process_sample(vals, -5.0), 1.0);
        assert!(select.set_parameter(0, 7.0));
        assert!(!select.set_parameter(0, 8.0));
        assert_eq!(select.process_sample(vals, 0.0), 8.0);
    }

    #[test]
    fn conversions_round_trip() {
        assert!((convert(0, -6.0206) - 0.5).abs() < 1e-4);
        assert!((convert(1, 0.5) + 6.0206).abs() < 1e-3);
        assert!((convert(2, 69.0) - 440.0).abs() < 1e-3);
        assert!((convert(3, 880.0) - 81.0).abs() < 1e-4);
        assert!((convert(4, 12.0) - 2.0).abs() < 1e-6);
        assert!((convert(5, 0.5) + 12.0).abs() < 1e-4);
        assert_eq!(convert(6, 500.0), 2.0);
        assert_eq!(convert(7, 2.0), 500.0);
        assert_eq!(convert(8, -1.0), 0.0);
        assert_eq!(convert(9, 1.0), 1.0);
        assert_eq!(convert(3, 0.0), 0.0);
        assert_eq!(convert(1, 0.0), -120.0);
    }

    #[test]
    fn edges_fire_once_per_crossing_and_can_hold() {
        let mut edge = EdgeDetector::new(1000.0, 0.5, 0.0);
        let first = edge.process_sample(1.0);
        assert_eq!(
            first,
            EdgeOutput {
                rise: 1.0,
                fall: 0.0,
                state: 1.0
            }
        );
        assert_eq!(edge.process_sample(1.0).rise, 0.0);
        let fall = edge.process_sample(0.0);
        assert_eq!(
            fall,
            EdgeOutput {
                rise: 0.0,
                fall: 1.0,
                state: 0.0
            }
        );
        assert_eq!(edge.process_sample(0.0).fall, 0.0);
        let mut held = EdgeDetector::new(1000.0, 0.5, 3.0);
        assert_eq!(held.process_sample(1.0).rise, 1.0);
        assert_eq!(held.process_sample(1.0).rise, 1.0);
        assert_eq!(held.process_sample(1.0).rise, 1.0);
        assert_eq!(held.process_sample(1.0).rise, 0.0);
    }

    #[test]
    fn ramp_runs_to_one_then_holds_or_loops() {
        let mut ramp = Ramp::new(1000.0, 4.0, 0);
        assert_eq!(ramp.process_sample(0.0).value, 0.0);
        ramp.process_sample(1.0);
        let values: Vec<f32> = (0..5).map(|_| ramp.process_sample(1.0).value).collect();
        assert!((values[0] - 0.25).abs() < 1e-6 && (values[3] - 1.0).abs() < 1e-6);
        assert_eq!(values[4], 1.0);
        let mut looped = Ramp::new(1000.0, 4.0, 1);
        looped.process_sample(1.0);
        let done: Vec<f32> = (0..8).map(|_| looped.process_sample(1.0).done).collect();
        assert_eq!(done.iter().sum::<f32>(), 2.0);
        let mut free = Ramp::new(1000.0, 4.0, 2);
        assert!(free.process_sample(0.0).value == 0.0);
        assert!(free.process_sample(0.0).value > 0.0);
    }

    #[test]
    fn ramp_f64_phase_reaches_exact_endpoint_without_stalling() {
        // 1000 ms @ 48 kHz = 48_000 samples: done fires on sample 47_999, value hits 1.0 on 48_000.
        let mut ramp = Ramp::new(48_000.0, 1000.0, 0);
        let mut first_one = None;
        let mut done_at = None;
        for i in 0..48_005 {
            let out = ramp.process_sample(1.0);
            if done_at.is_none() && out.done > 0.5 {
                done_at = Some(i);
            }
            if first_one.is_none() && out.value >= 1.0 {
                first_one = Some(i);
            }
        }
        assert_eq!(done_at, Some(47_999));
        assert_eq!(first_one, Some(48_000));

        // 600_000 ms @ 192 kHz = 115_200_000 samples: verify step is not rounded to zero past 0.25.
        let mut long_ramp = Ramp::new(192_000.0, 600_000.0, 0);
        long_ramp.process_sample(1.0);
        long_ramp.position = 0.25;
        let before = long_ramp.position;
        long_ramp.process_sample(1.0);
        assert!(
            long_ramp.position > before,
            "long ramp stalled at {}",
            long_ramp.position
        );
        // Advancing from 10 samples before completion finishes cleanly and raises done.
        let step = 1000.0_f64 / (600_000.0_f64 * 192_000.0_f64);
        long_ramp.position = 1.0 - 10.0 * step;
        let mut completed = false;
        for _ in 0..12 {
            if long_ramp.process_sample(1.0).done > 0.5 {
                completed = true;
                break;
            }
        }
        assert!(completed, "600s @ 192kHz ramp must reach done");
        assert_eq!(long_ramp.process_sample(1.0).value, 1.0);

        // Free-running fractional periods must preserve signed phase debt across 10,000 wraps
        // without drifting early (48.1875 -> 481875, 48.375 -> 483750, 48.75 -> 487500).
        for (period_frames, expected_10k) in [
            (48.0_f32, 480_000_usize),
            (48.1875_f32, 481_875_usize),
            (48.375_f32, 483_750_usize),
            (48.75_f32, 487_500_usize),
        ] {
            let duration_ms = period_frames * 1000.0 / 48_000.0;
            let mut free_ramp = Ramp::new(48_000.0, duration_ms, 2);
            let mut wraps = 0usize;
            let mut frames = 0usize;
            while wraps < 10_000 && frames < expected_10k + 100 {
                let out = free_ramp.process_sample(0.0);
                assert!((0.0..=1.0).contains(&out.value));
                frames += 1;
                if out.done > 0.5 {
                    wraps += 1;
                }
            }
            assert_eq!(
                (wraps, frames),
                (10_000, expected_10k),
                "free-run period {period_frames} drifted across 10,000 wraps"
            );
        }
    }

    #[test]
    fn clock_ticks_once_per_cycle_and_follows_tempo_input() {
        // 120 bpm quarter notes at 1 kHz: a 500 sample cycle.
        let mut clock = Clock::new(1000.0, 120.0, 2);
        let mut ticks = 0;
        let mut gate = 0;
        for _ in 0..1000 {
            let out = clock.process_sample(0.0, 0.0);
            ticks += out.tick as u32;
            gate += out.gate as u32;
        }
        assert_eq!(ticks, 2);
        assert_eq!(gate, 500);
        // Reset restarts the cycle and re-ticks.
        clock.process_sample(1.0, 0.0);
        assert_eq!(clock.last().tick, 1.0);
        assert_eq!(clock.last().phase, 0.0);
        // A tempo input of 240 halves the cycle: after the reset tick, three
        // more cycle starts fall inside the next 1000 samples.
        let mut fast = 0;
        for _ in 0..1000 {
            fast += clock.process_sample(1.0, 240.0).tick as u32;
        }
        assert_eq!(fast, 3);
        clock.set_parameter(2, 0.0);
        let held = clock.process_sample(1.0, 0.0).phase;
        assert_eq!(clock.process_sample(1.0, 0.0).phase, held);
    }

    #[test]
    fn clock_swing_delays_odd_steps_and_host_transport_locks_ppq_phase() {
        // 120 BPM quarter notes at 1 kHz = 500 samples/step, 1000 samples per 2-step pair.
        // With swing = 0.5, split = 1.25 => odd step fires at sample 625 instead of 500,
        // and next even step returns dead-on at sample 1000.
        let mut clock = Clock::new(1000.0, 120.0, 2);
        assert!(clock.set_parameter(4, 0.5));
        let mut tick_samples = Vec::new();
        for i in 0..1050 {
            if clock.process_sample(0.0, 0.0).tick > 0.5 {
                tick_samples.push(i);
            }
        }
        assert_eq!(tick_samples, vec![0, 625, 1000]);

        // Host transport sync locks phase to ppq_position.
        assert!(clock.set_parameter(4, 0.0));
        assert!(clock.set_parameter(5, 1.0));
        let tr = manifold_node::TransportState {
            valid: true,
            playing: true,
            tempo_bpm: 150.0,
            ppq_position: 2.5,
            bar_start_ppq: 0.0,
            time_sig_num: 4,
            time_sig_den: 4,
        };
        clock.apply_host_transport(tr);
        let out = clock.process_sample(0.0, 0.0);
        assert!(
            (out.phase - 0.5).abs() < 1e-4,
            "expected 0.5 phase, got {}",
            out.phase
        );
    }
}
