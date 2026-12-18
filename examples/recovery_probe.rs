use clipify_native::media::recorder::{CaptureEngine, RecorderConfig};
fn main() {
    let engine = CaptureEngine::new();
    let mut cfg = RecorderConfig::default();
    cfg.audio_tracks.clear();
    cfg.height = 1080;
    cfg.target_fps = 60;
    cfg.buffer_seconds = 25;
    engine.start(cfg).unwrap();
    for i in 0..2 {
        if i == 1 {
            engine.simulate_device_loss();
        }
        std::thread::sleep(std::time::Duration::from_secs(13));
        let s = engine.stats();
        println!(
            "{} resets, {} frames, {} seconds, {:?}",
            s.device_resets, s.ring_frames, s.buffered_seconds, s.last_error
        );
        assert_eq!(s.device_resets, i);
        assert!(s.buffered_seconds > 10.0);
    }
    for reset in 2..=6 {
        engine.simulate_device_loss();
        std::thread::sleep(std::time::Duration::from_secs(2));
        let s = engine.stats();
        println!(
            "reset {reset}: {} frames, {:?}",
            s.ring_frames, s.last_error
        );
        assert_eq!(s.device_resets, reset);
        assert!(s.ring_frames > 0);
    }
    engine.stop();
}
