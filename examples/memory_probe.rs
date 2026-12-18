use clipify_native::media::recorder::{CaptureEngine, RecorderConfig};
fn main() {
    let engine = CaptureEngine::new();
    let mut cfg = RecorderConfig::default();
    cfg.audio_tracks.clear();
    cfg.height = 1080;
    cfg.bitrate_kbps = 9000;
    cfg.target_fps = 60;
    cfg.buffer_seconds = 160;
    if std::env::args().any(|a| a == "--full") {
        let path = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap())
            .join("Clipify Native/settings.json");
        let p: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        cfg.audio_tracks = serde_json::from_value(p["cfg"]["audio_tracks"].clone()).unwrap();
        println!("tracks {}", cfg.audio_tracks.len());
        engine.start(cfg).unwrap();
        for _ in 0..9 {
            std::thread::sleep(std::time::Duration::from_secs(20));
            let s = engine.stats();
            println!("ring {:.1}s / {} frames, dropped {}, buffer {} MiB, RSS {} MiB, resets {}, audio error {}",s.buffered_seconds,s.ring_frames,s.dropped_frames,s.ring_bytes>>20,s.process_rss_bytes>>20,s.device_resets,s.audio_error.is_some());
        }
        engine.stop();
        return;
    }
    let stress = std::env::args().any(|a| a == "--stress");
    for round in 1..=if stress { 20 } else { 4 } {
        engine.start(cfg.clone()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(if stress {
            950
        } else {
            5000
        }));
        let s = engine.stats();
        println!(
            "round {round}: frames {} dropped {} buffer {} MiB RSS {} MiB",
            s.ring_frames,
            s.dropped_frames,
            s.ring_bytes >> 20,
            s.process_rss_bytes >> 20
        );
        assert!(s.ring_frames > 0);
        engine.stop();
        std::thread::sleep(std::time::Duration::from_millis(if stress {
            100
        } else {
            1000
        }));
        println!("stopped RSS {} MiB", engine.stats().process_rss_bytes >> 20);
    }
}
