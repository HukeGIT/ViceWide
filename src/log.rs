//! Minimal zero-dependency logger: mirrors messages to stderr (LMB play.log.err),
//! writes a fresh vicewide.log next to dxgi.dll on each launch, and retains an
//! in-memory buffer for the overlay's "Copy Diagnostics" button.
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::sys::dll_dir;

const LOG_NAME: &str = "vicewide.log";
const MAX_LINES: usize = 256;

struct State {
    file: Option<File>,
    lines: Vec<String>,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| {
        let path = dll_dir().join(LOG_NAME);
        let file = File::create(&path)
            .ok()
            .or_else(|| OpenOptions::new().create(true).append(true).open(&path).ok());
        Mutex::new(State {
            file,
            lines: Vec::with_capacity(64),
        })
    })
}

fn timestamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let h = (secs / 3600) % 24;
    let m = (secs / 60) % 60;
    let s = secs % 60;
    format!("{h:02}:{m:02}:{s:02}Z")
}

/// Record a diagnostic line to stderr, vicewide.log, and the in-memory ring buffer.
pub fn info(msg: &str) {
    let line = format!("[{}] vicewide: {msg}", timestamp());
    eprintln!("{line}");
    if let Ok(mut st) = state().lock() {
        if let Some(f) = st.file.as_mut() {
            let _ = writeln!(f, "{line}");
            let _ = f.flush();
        }
        if st.lines.len() >= MAX_LINES {
            st.lines.remove(0);
        }
        st.lines.push(line);
    }
}

/// Snapshot of recent log lines for Copy Diagnostics.
#[allow(dead_code)]
pub fn snapshot() -> String {
    state()
        .lock()
        .map(|st| st.lines.join("\n"))
        .unwrap_or_default()
}
