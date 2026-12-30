use std::fs;
use std::io::Write;
use std::path::PathBuf;

use crate::playlist::{LoopMode, Playlist, PlaylistItem};

const HEADER: &str = "lwmp-session-v1";

#[derive(Clone, Debug)]
pub struct SavedSession {
    pub playlist: Playlist,
    pub position: f64,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub paused: bool,
}

impl SavedSession {
    pub fn load() -> Option<Self> {
        let content = fs::read_to_string(state_path()?).ok()?;
        let mut lines = content.lines();
        if lines.next()? != HEADER {
            return None;
        }

        let mut playlist = Playlist::default();
        let mut current = None;
        let mut position = 0.0;
        let mut volume = 100.0;
        let mut muted = false;
        let mut speed = 1.0;
        let mut paused = true;
        for line in lines {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key {
                "item" => {
                    if let Some(bytes) = decode_hex(value) {
                        if bytes.is_empty() || bytes.contains(&0) {
                            continue;
                        }
                        use std::os::unix::ffi::OsStringExt;
                        playlist.items.push(PlaylistItem::from_path(PathBuf::from(
                            std::ffi::OsString::from_vec(bytes),
                        )));
                    }
                }
                "current" => current = value.parse::<usize>().ok(),
                "position" => position = finite_number(value).unwrap_or(0.0).max(0.0),
                "volume" => volume = finite_number(value).unwrap_or(100.0).clamp(0.0, 150.0),
                "muted" => muted = value == "1",
                "speed" => speed = finite_number(value).unwrap_or(1.0).clamp(0.25, 4.0),
                "paused" => paused = value != "0",
                "loop" => {
                    playlist.loop_mode = match value {
                        "all" => LoopMode::All,
                        "one" => LoopMode::One,
                        _ => LoopMode::Off,
                    }
                }
                _ => {}
            }
        }
        playlist.current = current.filter(|idx| *idx < playlist.items.len());
        if playlist.items.is_empty() || playlist.current.is_none() {
            return None;
        }
        Some(Self {
            playlist,
            position,
            volume,
            muted,
            speed,
            paused,
        })
    }

    pub fn save(
        playlist: &Playlist,
        position: f64,
        volume: f64,
        muted: bool,
        speed: f64,
        paused: bool,
    ) {
        let Some(path) = state_path() else { return };
        if playlist.items.is_empty() {
            let _ = fs::remove_file(&path);
            return;
        }
        let Some(parent) = path.parent() else { return };
        if fs::create_dir_all(parent).is_err() {
            return;
        }
        use std::os::unix::fs::PermissionsExt;
        if fs::set_permissions(parent, fs::Permissions::from_mode(0o700)).is_err() {
            return;
        }
        let mut data = format!(
            "{HEADER}\ncurrent={}\nposition={:.3}\nvolume={:.2}\nmuted={}\nspeed={:.3}\npaused={}\nloop={}\n",
            playlist.current.unwrap_or(0),
            position.max(0.0),
            volume.clamp(0.0, 150.0),
            u8::from(muted),
            speed.clamp(0.25, 4.0),
            u8::from(paused),
            match playlist.loop_mode {
                LoopMode::Off => "off",
                LoopMode::All => "all",
                LoopMode::One => "one",
            }
        );
        for item in &playlist.items {
            use std::os::unix::ffi::OsStrExt;
            data.push_str("item=");
            for byte in item.path.as_os_str().as_bytes() {
                use std::fmt::Write;
                let _ = write!(data, "{byte:02x}");
            }
            data.push('\n');
        }

        let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
        use std::os::unix::fs::OpenOptionsExt;
        let Ok(mut file) = fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)
        else {
            return;
        };
        if file.write_all(data.as_bytes()).is_ok() && file.sync_all().is_ok() {
            drop(file);
            let _ = fs::rename(tmp, path);
        }
    }
}

fn state_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .map(|h| PathBuf::from(h).join(".local/state"))
        })?;
    Some(base.join("lwmp/session"))
}

fn finite_number(value: &str) -> Option<f64> {
    let value = value.parse::<f64>().ok()?;
    value.is_finite().then_some(value)
}

fn decode_hex(value: &str) -> Option<Vec<u8>> {
    if !value.len().is_multiple_of(2) {
        return None;
    }
    value
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let hi = (pair[0] as char).to_digit(16)?;
            let lo = (pair[1] as char).to_digit(16)?;
            Some(((hi << 4) | lo) as u8)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_save_load_and_clear_roundtrip() {
        let dir = std::env::temp_dir().join(format!("lwmp_session_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create state dir");

        // Test parse/roundtrip via local XDG_STATE_HOME scoped to this unique test
        let prev = std::env::var_os("XDG_STATE_HOME");
        unsafe {
            std::env::set_var("XDG_STATE_HOME", &dir);
        }

        let mut pl = Playlist::default();
        pl.items
            .push(PlaylistItem::from_path(PathBuf::from("/tmp/movie 1.mp4")));
        pl.items
            .push(PlaylistItem::from_path(PathBuf::from("/tmp/movie 2.mkv")));
        pl.current = Some(1);
        pl.loop_mode = LoopMode::All;

        SavedSession::save(&pl, 42.5, 85.0, true, 1.25, false);
        let loaded = SavedSession::load().expect("session should load");
        assert_eq!(loaded.playlist.items.len(), 2);
        assert_eq!(loaded.playlist.current, Some(1));
        assert_eq!(loaded.playlist.loop_mode, LoopMode::All);
        assert!((loaded.position - 42.5).abs() < 0.01);
        assert!((loaded.volume - 85.0).abs() < 0.01);
        assert!(loaded.muted);
        assert!((loaded.speed - 1.25).abs() < 0.01);
        assert!(!loaded.paused);

        let empty = Playlist::default();
        SavedSession::save(&empty, 0.0, 100.0, false, 1.0, true);
        assert!(SavedSession::load().is_none());

        match prev {
            Some(v) => unsafe { std::env::set_var("XDG_STATE_HOME", v) },
            None => unsafe { std::env::remove_var("XDG_STATE_HOME") },
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
