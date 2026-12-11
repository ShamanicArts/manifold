//! Independent MIT Link peer for interactive interoperability review. No Manifold API.
use ablink::{Beats, Link};
use std::{
    thread,
    time::{Duration, Instant},
};
fn main() {
    let tempo = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(180.);
    let seconds = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(30_u64);
    let link = Link::new(tempo);
    link.set_enabled(true);
    let start = Instant::now();
    let mut published = false;
    while start.elapsed() < Duration::from_secs(seconds) {
        let now = link.now();
        let mut state = link.capture_session_state();
        if link.num_peers() > 0 && !published {
            state.set_tempo(tempo, now);
            state.set_is_playing(true, now);
            link.commit_session_state(state);
            published = true;
            state = link.capture_session_state();
        }
        println!(
            "{}",
            serde_json::json!({"peers":link.num_peers(),"tempo":state.tempo(),"phase":state.phase_at_time(now, Beats::from_f64(4.)).to_f64(),"playing":state.is_playing()})
        );
        thread::sleep(Duration::from_millis(500));
    }
    link.set_enabled(false);
}
