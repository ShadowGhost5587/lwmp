use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_RECENT_LINES: usize = 160;
const MAX_LOG_BYTES: u64 = 512 * 1024;

struct DiagState {
    backend: String,
    gl_info: Option<String>,
    mpv_version: Option<String>,
    log_path: Option<PathBuf>,
    log_file: Option<File>,
    recent: VecDeque<String>,
}

static DIAG: OnceLock<Mutex<DiagState>> = OnceLock::new();

fn resolve_log_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .map(|h| PathBuf::from(h).join(".local/state"))
        })
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("lwmp");
    fs::create_dir_all(&dir).ok()?;
    Some(dir.join("lwmp.log"))
}

fn open_rotated_log(path: &PathBuf) -> Option<File> {
    if let Ok(meta) = fs::metadata(path)
        && meta.len() > MAX_LOG_BYTES
    {
        let backup = path.with_extension("log.1");
        let _ = fs::rename(path, backup);
    }
    OpenOptions::new().create(true).append(true).open(path).ok()
}

fn state() -> &'static Mutex<DiagState> {
    DIAG.get_or_init(|| {
        let log_path = resolve_log_path();
        let log_file = log_path.as_ref().and_then(open_rotated_log);
        Mutex::new(DiagState {
            backend: "Unknown".to_string(),
            gl_info: None,
            mpv_version: None,
            log_path,
            log_file,
            recent: VecDeque::with_capacity(MAX_RECENT_LINES),
        })
    })
}

fn timestamp_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn init(backend: &str) {
    if let Ok(mut guard) = state().lock() {
        guard.backend = backend.to_string();
    }
    log(
        "INFO",
        &format!(
            "lwmp {} ({}/{}) started on {}",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            backend
        ),
    );
}

pub fn set_mpv_version(version: &str) {
    let clean = version.trim();
    if clean.is_empty() {
        return;
    }
    if let Ok(mut guard) = state().lock()
        && guard.mpv_version.is_none()
    {
        guard.mpv_version = Some(clean.to_string());
    }
    log("INFO", &format!("libmpv initialized: {clean}"));
}

pub fn set_gl_info_once(vendor: &str, renderer: &str, version: &str) {
    let summary = format!(
        "{} / {} ({})",
        vendor.trim(),
        renderer.trim(),
        version.trim()
    );
    let should_log = if let Ok(mut guard) = state().lock()
        && guard.gl_info.is_none()
    {
        guard.gl_info = Some(summary.clone());
        true
    } else {
        false
    };
    if should_log {
        log("INFO", &format!("OpenGL: {summary}"));
    }
}

pub fn log(level: &str, message: &str) {
    let line = format!("[{}][{level}] {message}", timestamp_secs());
    if let Ok(mut guard) = state().lock() {
        if guard.recent.len() >= MAX_RECENT_LINES {
            guard.recent.pop_front();
        }
        guard.recent.push_back(line.clone());
        if let Some(file) = guard.log_file.as_mut() {
            let _ = writeln!(file, "{line}");
            let _ = file.flush();
        }
    }
    if level == "ERROR" || level == "WARN" {
        eprintln!("{line}");
    }
}

pub fn log_path() -> Option<PathBuf> {
    state().lock().ok().and_then(|g| g.log_path.clone())
}

pub fn recent_report() -> String {
    let Ok(guard) = state().lock() else {
        return "Diagnostics unavailable (lock poisoned)".to_string();
    };
    let mut out = String::new();
    out.push_str(&format!(
        "lwmp {} ({}/{})\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    out.push_str(&format!("Display backend: {}\n", guard.backend));
    out.push_str(&format!(
        "libmpv: {}\n",
        guard.mpv_version.as_deref().unwrap_or("unavailable")
    ));
    out.push_str(&format!(
        "OpenGL: {}\n",
        guard.gl_info.as_deref().unwrap_or("uninitialized")
    ));
    if let Some(path) = &guard.log_path {
        out.push_str(&format!("Log file: {}\n", path.display()));
    }
    out.push_str("--- Recent Log ---\n");
    for line in &guard.recent {
        out.push_str(line);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_report_records_messages_without_panicking() {
        init("test-backend");
        log("INFO", "unit-test-entry");
        let report = recent_report();
        assert!(report.contains("lwmp "));
        assert!(report.contains("unit-test-entry"));
    }
}
