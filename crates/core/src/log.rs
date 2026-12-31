//! A plain text record of what happened, kept on this computer only.

use serde::Serialize;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub struct Log(Option<File>);

impl Log {
    pub fn open(path: &Path) -> std::io::Result<Log> {
        let mut options = OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(path).map(|f| Log(Some(f)))
    }
    pub fn off() -> Log {
        Log(None)
    }
    pub fn write(&mut self, kind: &str, detail: impl Serialize) {
        let Some(file) = &mut self.0 else { return };
        let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        // A full disk should not stop a task halfway through.
        let _ = writeln!(file, "{}", serde_json::json!({ "at": at, "kind": kind, "detail": detail }));
    }
}

pub fn folder() -> PathBuf {
    let home = PathBuf::from(std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default());
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support/Berkelium Dive")
    } else {
        home.join(".berkelium")
    }
}
