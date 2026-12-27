use manifold_node::TransportState;
use manifold_pack_daw::clip_player::{
    ClipPlayer, PARAM_FADE_MS, PARAM_LOOP_MODE, PARAM_PLAY, PARAM_SPEED,
};
use std::f64::consts::TAU;

#[test]
#[allow(clippy::needless_range_loop)]
fn wave5_clip_player_cubic_resampling_preserves_high_freq_sine_snr() {
    let sr = 48_000.0_f64;
    let src_freq = 3_000.0_f64;
    let speed = 1.37_f64;
    let src_frames = 4096usize;

    let mut interleaved = Vec::with_capacity(src_frames * 2);
    for i in 0..src_frames {
        let s = (TAU * src_freq * i as f64 / sr).sin() as f32;
        interleaved.push(s);
        interleaved.push(s);
    }

    let mut player = ClipPlayer::new(sr as f32);
    assert!(player.load_stereo_interleaved(&interleaved, sr as f32));
    assert!(player.set_parameter(PARAM_FADE_MS, 0.0));
    assert!(player.set_parameter(PARAM_LOOP_MODE, 1.0)); // OneShot
    assert!(player.set_parameter(PARAM_SPEED, speed as f32));
    assert!(player.set_parameter(PARAM_PLAY, 1.0));

    let out_frames = 2048usize;
    let mut out_l = vec![0.0_f32; out_frames];
    let mut out_r = vec![0.0_f32; out_frames];
    player.process_planar(None, TransportState::default(), [&mut out_l, &mut out_r]);

    // Compare interior samples [64..1500] against exact analytical resampled sine.
    let mut sig_pow = 0.0_f64;
    let mut err_pow = 0.0_f64;
    for i in 64..1500 {
        let exact = (TAU * src_freq * (i as f64 * speed) / sr).sin();
        let diff = out_l[i] as f64 - exact;
        sig_pow += exact * exact;
        err_pow += diff * diff;
    }
    let snr_db = 10.0 * (sig_pow / err_pow.max(1e-18)).log10();
    assert!(
        snr_db >= 55.0,
        "ClipPlayer fractional resampling SNR too low (linear interp is ~35 dB, Catmull-Rom cubic is >60 dB): got {snr_db:.2} dB"
    );
}
