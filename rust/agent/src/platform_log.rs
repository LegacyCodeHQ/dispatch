//! Bounded, local diagnostics. Only platform operation names, statuses and timings.
//! Never log notification content, paths, repository identifiers or raw errors.
use std::io::Write;
use std::sync::{OnceLock, mpsc};
use std::time::{SystemTime, UNIX_EPOCH};

static LOG: OnceLock<mpsc::SyncSender<String>> = OnceLock::new();

pub fn start(bundle: &str) {
    let Some(home) = std::env::home_dir() else { return };
    let dir = home.join("Library/Logs").join(bundle);
    let (tx, rx) = mpsc::sync_channel::<String>(128);
    if LOG.set(tx).is_err() { return; }
    std::thread::spawn(move || {
        if std::fs::create_dir_all(&dir).is_err() { return; }
        let path = dir.join("platform.log");
        for line in rx {
            if path.metadata().is_ok_and(|m| m.len() >= 256 * 1024)
                && std::fs::rename(&path, dir.join("platform.previous.log")).is_err() {
                continue;
            }
            if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
                let _ = writeln!(file, "{line}");
            }
        }
    });
}

pub fn record(event: &str) {
    if let Some(tx) = LOG.get() {
        let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let _ = tx.try_send(format!("{} pid={} {event}", time.as_millis(), std::process::id()));
    }
}
