//! Moving delay lines should follow the input timeline, including after leading silence.
use manifold_pack_fx::{diffuser, fdn_tank, reverb, shimmer};

fn render(
    input: &[f32],
    blocks: &[usize],
    mut process: impl FnMut([&[f32]; 2], [&mut [f32]; 2]),
) -> Vec<f32> {
    let mut left = vec![0.0; input.len()];
    let mut right = left.clone();
    let mut start = 0;
    for &block in blocks.iter().cycle() {
        if start == input.len() {
            break;
        }
        let end = (start + block).min(input.len());
        process(
            [&input[start..end]; 2],
            [&mut left[start..end], &mut right[start..end]],
        );
        start = end;
    }
    left.extend(right);
    left
}

#[test]
fn modulation_survives_irregular_callbacks_and_silent_lead_in() {
    for rate in [44100.0, 48000.0, 96000.0] {
        let first = (0.06 * rate) as usize + 1;
        let signal: Vec<f32> = (0..rate as usize)
            .map(|i| {
                if i < first {
                    0.0
                } else {
                    0.18 * (0.053 * i as f32).cos() + 0.10 * (0.387 * i as f32).sin()
                }
            })
            .collect();
        for id in ["room", "tank", "shimmer", "diffuser"] {
            let run = |blocks: &[usize]| match id {
                "room" => {
                    let mut fx = reverb::Reverb::new(rate, [0.75, 0.51, 0.18, 0.88, 1.0]);
                    render(&signal, blocks, |x, y| fx.process_planar(x, y))
                }
                "tank" => {
                    let mut fx = fdn_tank::FdnTank::new(rate, fdn_tank::DEFAULTS);
                    render(&signal, blocks, |x, y| fx.process_planar(x, None, y, None))
                }
                "shimmer" => {
                    let mut fx = shimmer::Shimmer::new(rate, shimmer::DEFAULTS);
                    render(&signal, blocks, |x, y| fx.process_planar(x, y))
                }
                _ => {
                    let mut fx = diffuser::Diffuser::new(rate, diffuser::DEFAULTS);
                    render(&signal, blocks, |x, y| fx.process_planar(x, y))
                }
            };
            let fixed = run(&[128]);
            assert!(fixed.iter().any(|x| x.abs() > 0.01));
            for blocks in [&[47, 128, 97, 512, 64, 11, 251][..], &[13][..]] {
                let uneven = run(blocks);
                let mut peak = 0.0f32;
                for (&x, &y) in fixed.iter().zip(&uneven) {
                    assert!(x.is_finite() && y.is_finite());
                    peak = peak.max((x - y).abs());
                }
                // Delay interpolation is still evaluated in SIMD-sized chunks.
                assert!(peak < 0.0005, "{id} at {rate} Hz, {blocks:?}: {peak}");
            }
        }
    }
}

#[test]
fn feedback_insert_can_wake_before_the_main_input() {
    let mut params = fdn_tank::DEFAULTS;
    params[10] = 0.5;
    let mut fx = fdn_tank::FdnTank::new(48000.0, params);
    let mut input = [0.0; 4096];
    input[3600] = 0.25;
    let mut feedback = [0.0; 4096];
    feedback[41] = -0.4;
    let mut left = [f32::NAN; 4096];
    let mut right = left;
    let mut send_l = left;
    let mut send_r = left;
    fx.process_planar(
        [&input; 2],
        Some([&[0.0; 4096], &feedback]),
        [&mut left, &mut right],
        Some([&mut send_l, &mut send_r]),
    );
    for lane in [&left, &right, &send_l, &send_r] {
        assert!(lane[..41].iter().all(|&s| s == 0.0));
        assert!(lane.iter().all(|s| s.is_finite()));
    }
    assert!(
        send_r[..3600]
            .iter()
            .chain(&send_l[..3600])
            .any(|x| x.abs() > 1e-5)
    );
}
