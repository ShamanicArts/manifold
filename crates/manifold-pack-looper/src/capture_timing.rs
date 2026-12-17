//! Frame decisions used by the sample-synth capture control path.
//! Canonical pure timing helpers live in `manifold_node::protocol::looper`.

pub use manifold_node::protocol::looper::{
    free_frames_from_offsets, manual_negative_offset_frames, retrospective_frames, samples_per_bar,
    samples_per_bar_at_meter,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_transport_fallback_and_bar_rounding() {
        assert_eq!(
            samples_per_bar(Some(48_000.0), 48_000.0, 120.0),
            Some(48_000.0)
        );
        assert_eq!(samples_per_bar(None, 48_000.0, 120.0), Some(96_000.0));
        assert_eq!(
            samples_per_bar(None, 48_000.0, 95.0),
            Some(48_000.0 * 240.0 / 95.0)
        );
        assert_eq!(retrospective_frames(48_000.0, 1.0), Some(48_000));
        assert_eq!(retrospective_frames(96_000.0, 0.0625), Some(6_000));
        assert_eq!(retrospective_frames(10.0, 0.25), Some(3));
        assert_eq!(retrospective_frames(96_000.0, 17.0), Some(1_632_000));
        assert_eq!(
            samples_per_bar_at_meter(48_000.0, 90.0, 3, 4),
            Some(96_000.0)
        );
        assert_eq!(
            samples_per_bar_at_meter(48_000.0, 120.0, 7, 8),
            Some(84_000.0)
        );
    }

    #[test]
    fn old_lua_free_capture_trace() {
        // Main/ui/tests/test_sample_synth_capture.lua: start/stop, equal, wrap.
        assert_eq!(free_frames_from_offsets(12, 37, 100), Some(25));
        assert_eq!(free_frames_from_offsets(50, 50, 100), Some(1));
        assert_eq!(free_frames_from_offsets(98, 5, 100), Some(7));
        assert_eq!(manual_negative_offset_frames(-48), Some(48));
        assert_eq!(manual_negative_offset_frames(0), None);
    }
}
