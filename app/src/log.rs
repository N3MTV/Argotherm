//! Journal : Argotherm.log (cumulé) et Argotherm.session.log (session courante).
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

static DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn init(dir: PathBuf) {
    let _ = std::fs::create_dir_all(&dir);
    let current = dir.join("Argotherm.log");
    if std::fs::metadata(&current).is_ok_and(|m| m.len() > 2 * 1024 * 1024) {
        let _ = std::fs::rename(dir.join("Argotherm.old.log"), dir.join("Argotherm.old2.log"));
        let _ = std::fs::rename(&current, dir.join("Argotherm.old.log"));
    }
    let _ = std::fs::write(dir.join("Argotherm.session.log"), format!("===== SESSION ARGOTHERM V{} =====\r\n", argotherm_core::VERSION));
    let _ = DIR.set(dir);
}

pub fn dir() -> Option<&'static std::path::Path> {
    DIR.get().map(PathBuf::as_path)
}

pub fn write(message: &str) {
    let Some(dir) = DIR.get() else { return };
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) % 86400;
    let line = format!("[{:02}:{:02}:{:02} UTC] {message}\r\n", secs / 3600, secs / 60 % 60, secs % 60);
    for name in ["Argotherm.log", "Argotherm.session.log"] {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(name)) {
            let _ = f.write_all(line.as_bytes());
        }
    }
}
