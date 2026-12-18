use clipify_native::media::recorder::{CaptureEngine, RecorderConfig};
fn main() {
    let engine = CaptureEngine::new();
    let mut config = RecorderConfig::default();
    config.output_dir = std::env::temp_dir().join("clipify-fps-test");
    config.buffer_seconds = 20;
    config.height = 1080;
    engine.start(config).unwrap();
    std::thread::sleep(std::time::Duration::from_secs(12));
    println!("stats: {:?}", engine.stats());
    let result = engine.flush_to_disk(None).unwrap();
    println!("file: {:?}", result);
    engine.stop();
}

