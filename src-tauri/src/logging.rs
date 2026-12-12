//! Small local log with bounded disk use. No telemetry or background upload.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Mutex;

use log::{Level, LevelFilter, Log, Metadata, Record};

const MAX_BYTES: u64 = 2 * 1024 * 1024;
const BACKUPS: usize = 2;

pub fn log_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Clipify")
        .join("logs")
}

fn running_marker() -> PathBuf {
    log_dir().join("running.marker")
}

/// A leftover marker means the previous process ended without Tauri's Exit event.
pub fn mark_running() -> bool {
    let path = running_marker();
    let unclean_exit = path.exists();
    if let Err(e) = fs::write(
        &path,
        format!(
            "pid={} started={}\n",
            std::process::id(),
            chrono::Local::now().to_rfc3339()
        ),
    ) {
        log::warn!("Could not write running marker: {e}");
        return false;
    }
    if unclean_exit {
        log::warn!(
            "Previous Clipify launch ended unexpectedly; opening without automatic recording"
        );
    }
    unclean_exit
}

pub fn mark_clean_exit() {
    if let Err(e) = fs::remove_file(running_marker()) {
        if e.kind() != io::ErrorKind::NotFound {
            log::warn!("Could not remove running marker: {e}");
        }
    }
}

struct LogFile {
    file: Option<File>,
    size: u64,
}

struct FileLogger {
    path: PathBuf,
    inner: Mutex<LogFile>,
}

impl FileLogger {
    fn new(path: PathBuf) -> io::Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let size = file.metadata()?.len();
        Ok(Self {
            path,
            inner: Mutex::new(LogFile {
                file: Some(file),
                size,
            }),
        })
    }

    fn backup_path(&self, index: usize) -> PathBuf {
        self.path.with_file_name(format!("clipify.{index}.log"))
    }

    fn rotate(&self, state: &mut LogFile) -> io::Result<()> {
        state.file.take(); // Windows cannot rename an open file.
        let oldest = self.backup_path(BACKUPS);
        if oldest.exists() {
            fs::remove_file(oldest)?;
        }
        for index in (1..BACKUPS).rev() {
            let from = self.backup_path(index);
            if from.exists() {
                fs::rename(from, self.backup_path(index + 1))?;
            }
        }
        if self.path.exists() {
            fs::rename(&self.path, self.backup_path(1))?;
        }
        state.file = Some(
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.path)?,
        );
        state.size = 0;
        Ok(())
    }

    fn append(&self, level: Level, target: &str, message: &str) -> io::Result<()> {
        let timestamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f%:z");
        let line = format!("{timestamp} [{level}] [{target}] {message}\n");
        let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if state.size + line.len() as u64 > MAX_BYTES {
            self.rotate(&mut state)?;
        }
        let file = state
            .file
            .as_mut()
            .ok_or_else(|| io::Error::other("log file unavailable"))?;
        file.write_all(line.as_bytes())?;
        if level == Level::Error {
            file.sync_data()?;
        }
        state.size += line.len() as u64;
        Ok(())
    }
}

impl Log for FileLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.level() <= Level::Debug
    }

    fn log(&self, record: &Record<'_>) {
        if self.enabled(record.metadata()) {
            let _ = self.append(record.level(), record.target(), &record.args().to_string());
        }
    }

    fn flush(&self) {
        let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(file) = state.file.as_mut() {
            let _ = file.flush();
        }
    }
}

pub fn init() -> Result<(), String> {
    let logger = FileLogger::new(log_dir().join("clipify.log")).map_err(|e| e.to_string())?;
    log::set_boxed_logger(Box::new(logger)).map_err(|e| e.to_string())?;
    log::set_max_level(LevelFilter::Debug);

    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "non-string panic payload".to_string());
        let location = info
            .location()
            .map(|loc| format!("{}:{}", loc.file(), loc.line()))
            .unwrap_or_else(|| "unknown location".to_string());
        let report = format!("unhandled panic at {location}: {message}");
        log::error!("{report}");
        let _ = OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_dir().join("crash.log"))
            .and_then(|mut file| {
                writeln!(file, "{} {report}", chrono::Local::now().to_rfc3339())?;
                file.sync_data()
            });
        previous_hook(info);
    }));

    log::info!(
        "Clipify {} started; logs: {}",
        env!("CARGO_PKG_VERSION"),
        log_dir().display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotates_without_exceeding_limit() {
        let dir = std::env::temp_dir().join(format!("clipify-log-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let logger = FileLogger::new(dir.join("clipify.log")).unwrap();
        for _ in 0..3 {
            logger
                .append(Level::Info, "test", &"x".repeat(1_100_000))
                .unwrap();
        }
        assert!(dir.join("clipify.log").metadata().unwrap().len() <= MAX_BYTES);
        assert!(dir.join("clipify.1.log").exists());
        drop(logger);
        fs::remove_dir_all(dir).unwrap();
    }
}
