use std::path::{Path, PathBuf};

pub const MEDIA_EXTENSIONS: &[&str] = &[
    "mp4", "mkv", "webm", "mov", "avi", "m4v", "ts", "mts", "m2ts", "flv", "wmv", "mpg", "mpeg",
    "ogv", "3gp", "3g2", "vob", "rmvb", "rm", "divx", "f4v", "m2v", "asf", "mp3", "flac", "opus",
    "ogg", "oga", "wav", "m4a", "m4b", "mka", "aac", "alac", "aiff", "ape", "wv",
];

pub const SUBTITLE_EXTENSIONS: &[&str] = &["srt", "ass", "ssa", "vtt", "sub", "idx", "sup"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopMode {
    Off,
    All,
    One,
}

impl LoopMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Loop: Off",
            Self::All => "Loop: All",
            Self::One => "Loop: One",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistItem {
    pub path: PathBuf,
    pub title: String,
}

impl PlaylistItem {
    pub fn from_path(path: PathBuf) -> Self {
        let title = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToString::to_string)
            .unwrap_or_else(|| path.display().to_string());
        Self { path, title }
    }
}

#[derive(Debug, Clone)]
pub struct Playlist {
    pub items: Vec<PlaylistItem>,
    pub current: Option<usize>,
    pub loop_mode: LoopMode,
    pub auto_advance: bool,
}

impl Default for Playlist {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            current: None,
            loop_mode: LoopMode::Off,
            auto_advance: true,
        }
    }
}

impl Playlist {
    pub fn current_item(&self) -> Option<&PlaylistItem> {
        self.current.and_then(|idx| self.items.get(idx))
    }

    pub fn add_paths(&mut self, paths: &[PathBuf]) -> Option<usize> {
        self.add_paths_counting(paths).0
    }

    /// Expands media paths/folders, appends new unique items, and returns
    /// `(index_of_first_matching_or_added_item, newly_added_count)`.
    pub fn add_paths_counting(&mut self, paths: &[PathBuf]) -> (Option<usize>, usize) {
        let mut expanded = Vec::new();
        for p in paths {
            collect_media_paths(p, &mut expanded);
        }
        if expanded.is_empty() {
            return (None, 0);
        }
        let first_added = self.items.len();
        for p in &expanded {
            if !self.items.iter().any(|existing| &existing.path == p) {
                self.items.push(PlaylistItem::from_path(p.clone()));
            }
        }
        let added_count = self.items.len() - first_added;
        if added_count > 0 {
            (Some(first_added), added_count)
        } else {
            // All expanded paths were already in the queue; return index of first expanded match
            let idx = expanded
                .first()
                .and_then(|p| self.items.iter().position(|item| &item.path == p));
            (idx, 0)
        }
    }

    pub fn replace_with(&mut self, paths: &[PathBuf]) -> Option<&PlaylistItem> {
        self.items.clear();
        self.current = None;
        if let Some(idx) = self.add_paths(paths) {
            self.current = Some(idx);
            self.current_item()
        } else {
            None
        }
    }

    pub fn select(&mut self, index: usize) -> Option<&PlaylistItem> {
        if index < self.items.len() {
            self.current = Some(index);
            self.items.get(index)
        } else {
            None
        }
    }

    pub fn has_next(&self) -> bool {
        let Some(cur) = self.current else {
            return false;
        };
        match self.loop_mode {
            LoopMode::Off | LoopMode::One => cur + 1 < self.items.len(),
            LoopMode::All => !self.items.is_empty(),
        }
    }

    pub fn has_prev(&self) -> bool {
        let Some(cur) = self.current else {
            return false;
        };
        match self.loop_mode {
            LoopMode::Off | LoopMode::One => cur > 0,
            LoopMode::All => !self.items.is_empty(),
        }
    }

    pub fn advance_next(&mut self, from_eof: bool) -> Option<&PlaylistItem> {
        let cur = self.current?;
        if self.items.is_empty() {
            return None;
        }
        if from_eof && self.loop_mode == LoopMode::One {
            return self.items.get(cur);
        }
        if from_eof && !self.auto_advance {
            return None;
        }
        if cur + 1 < self.items.len() {
            self.current = Some(cur + 1);
            return self.items.get(cur + 1);
        }
        if self.loop_mode == LoopMode::All {
            self.current = Some(0);
            return self.items.first();
        }
        None
    }

    pub fn step_prev(&mut self) -> Option<&PlaylistItem> {
        let cur = self.current?;
        if self.items.is_empty() {
            return None;
        }
        if cur > 0 {
            self.current = Some(cur - 1);
            return self.items.get(cur - 1);
        }
        if self.loop_mode == LoopMode::All {
            let last = self.items.len() - 1;
            self.current = Some(last);
            return self.items.get(last);
        }
        None
    }

    pub fn remove(&mut self, index: usize) -> Option<PlaylistItem> {
        if index >= self.items.len() {
            return None;
        }
        let had_current = self.current.is_some();
        let current_path = self.current_item().map(|item| item.path.clone());
        let removed = self.items.remove(index);
        self.current = current_path
            .and_then(|path| self.items.iter().position(|item| item.path == path))
            .or_else(|| {
                had_current
                    .then(|| self.items.len().checked_sub(1).map(|last| index.min(last)))
                    .flatten()
            });
        Some(removed)
    }

    pub fn move_item(&mut self, from: usize, to: usize) -> bool {
        if from >= self.items.len() || to >= self.items.len() || from == to {
            return false;
        }
        let current_path = self.current_item().map(|item| item.path.clone());
        let item = self.items.remove(from);
        self.items.insert(to, item);
        self.current =
            current_path.and_then(|path| self.items.iter().position(|item| item.path == path));
        true
    }
}

pub fn is_supported_media(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| MEDIA_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

pub fn is_supported_subtitle(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| SUBTITLE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn collect_media_paths(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_file() {
        if is_supported_media(path) {
            out.push(path.to_path_buf());
        }
    } else if path.is_dir()
        && let Ok(entries) = std::fs::read_dir(path)
    {
        let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        children.sort();
        for child in children {
            if child.is_file() && is_supported_media(&child) {
                out.push(child);
            }
        }
    }
}

pub fn format_time(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "00:00".to_string();
    }
    let total = seconds.floor() as u64;
    let hrs = total / 3600;
    let mins = (total % 3600) / 60;
    let secs = total % 60;
    if hrs > 0 {
        format!("{hrs}:{mins:02}:{secs:02}")
    } else {
        format!("{mins:02}:{secs:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_time_handles_minutes_and_hours() {
        assert_eq!(format_time(0.0), "00:00");
        assert_eq!(format_time(65.8), "01:05");
        assert_eq!(format_time(3661.0), "1:01:01");
        assert_eq!(format_time(-5.0), "00:00");
    }

    #[test]
    fn playlist_navigation_and_loop_modes() {
        let mut pl = Playlist {
            items: vec![
                PlaylistItem::from_path(PathBuf::from("/tmp/a.mp4")),
                PlaylistItem::from_path(PathBuf::from("/tmp/b.mkv")),
            ],
            current: Some(0),
            ..Default::default()
        };

        assert!(pl.has_next());
        assert!(!pl.has_prev());

        let next = pl.advance_next(true).expect("advances to b");
        assert_eq!(next.title, "b.mkv");
        assert!(pl.advance_next(true).is_none());

        pl.loop_mode = LoopMode::All;
        let wrapped = pl.advance_next(true).expect("wraps to a");
        assert_eq!(wrapped.title, "a.mp4");

        pl.loop_mode = LoopMode::One;
        let repeated = pl.advance_next(true).expect("repeats a");
        assert_eq!(repeated.title, "a.mp4");
    }

    #[test]
    fn playlist_step_prev_and_dedup_work() {
        let dir = std::env::temp_dir().join(format!("lwmp_pl_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create temp playlist test dir");
        let a = dir.join("clip_a.mp4");
        let b = dir.join("clip_b.mkv");
        std::fs::write(&a, b"a").expect("write dummy clip_a");
        std::fs::write(&b, b"b").expect("write dummy clip_b");

        let mut pl = Playlist::default();
        assert_eq!(pl.add_paths(&[a.clone(), b.clone(), a.clone()]), Some(0));
        assert_eq!(pl.items.len(), 2);

        pl.select(0);
        assert!(pl.step_prev().is_none());

        pl.loop_mode = LoopMode::All;
        let wrapped_prev = pl.step_prev().expect("wraps to end");
        assert_eq!(wrapped_prev.path, b);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn queue_move_remove_and_folder_dedup_preserve_state() {
        let dir = std::env::temp_dir().join(format!("lwmp_pl_queue_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create temp queue test dir");
        let a = dir.join("01_alpha.mp4");
        let b = dir.join("02_beta.mkv");
        let c = dir.join("03_gamma.webm");
        std::fs::write(&a, b"a").expect("write a");
        std::fs::write(&b, b"b").expect("write b");
        std::fs::write(&c, b"c").expect("write c");

        let mut pl = Playlist::default();
        assert_eq!(
            pl.add_paths_counting(std::slice::from_ref(&dir)),
            (Some(0), 3)
        );
        // Re-adding the same folder returns index Some(0) and 0 new items instead of None
        assert_eq!(
            pl.add_paths_counting(std::slice::from_ref(&dir)),
            (Some(0), 0)
        );

        // Unselected queue remove does not fabricate current selection
        assert!(pl.current.is_none());
        pl.remove(0);
        assert!(pl.current.is_none());

        // Moving current track keeps current pointing to the moved item
        pl.select(0);
        assert!(pl.move_item(0, 1));
        assert_eq!(pl.current, Some(1));
        assert_eq!(
            pl.current_item().map(|i| i.path.as_path()),
            Some(b.as_path())
        );

        // LoopMode::One does not report has_next on the last track
        pl.loop_mode = LoopMode::One;
        assert!(!pl.has_next());
        assert!(pl.has_prev());

        // Removing the current item selects the remaining item, then None when empty
        pl.remove(1);
        assert_eq!(pl.current, Some(0));
        pl.remove(0);
        assert!(pl.current.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn media_extension_filtering_works() {
        assert!(is_supported_media(Path::new("movie.4k.MKV")));
        assert!(is_supported_media(Path::new("clip.mp4")));
        assert!(!is_supported_media(Path::new("notes.txt")));
        assert!(is_supported_subtitle(Path::new("subs.ASS")));
    }
}
