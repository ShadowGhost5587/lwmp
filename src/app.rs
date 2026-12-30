use core::ffi::{CStr, c_void};
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::CreationContext;
use egui::{
    Align, Color32, CornerRadius, CursorIcon, FontId, Key, Layout, Margin, Rect, ResizeDirection,
    RichText, Sense, Stroke, Ui, ViewportCommand, WindowLevel, pos2, vec2,
};
use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};

use crate::diag;
use crate::icons::{
    IconKind, IconSet, draw_iina_emblem, icon_button, osc_play_button, traffic_light_group,
};
use crate::mpv::{MpvPlayer, PlaybackState, PlayerEvent, TrackKind};
use crate::playlist::{
    MEDIA_EXTENSIONS, Playlist, SUBTITLE_EXTENSIONS, format_time, is_supported_media,
    is_supported_subtitle,
};
use crate::session::SavedSession;
use crate::theme::{
    Palette, configure_egui_style, ease_out_cubic, glass_pill_button, lerp_color, modern_slider,
    paint_glass_chrome, paint_liquid_welcome_bg, paint_vertical_gradient, toggle_switch,
    with_alpha,
};
use crate::video_canvas::{
    VideoSurface, make_glass_backdrop_callback, make_paint_callback, make_video_thumb_callback,
};

type ProcAddrFn = Arc<dyn Fn(&CStr) -> *const c_void + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuickTab {
    Video,
    Audio,
    Subtitles,
    Queue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OverlayPanel {
    None,
    QuickSettings(QuickTab),
}

#[derive(Debug)]
enum DialogResult {
    Media { paths: Vec<PathBuf>, append: bool },
    Folder { path: PathBuf, append: bool },
    Subtitle(PathBuf),
    Cancelled,
}

struct OsdBanner {
    expires_at: Instant,
}

const ASPECT_PRESETS: &[(&str, &str)] = &[
    ("-1", "Auto"),
    ("16:9", "16:9"),
    ("16:10", "16:10"),
    ("4:3", "4:3"),
    ("21:9", "21:9"),
];

const SPEED_PRESETS: &[f64] = &[0.5, 1.0, 1.25, 1.5, 2.0];

// Light Cutefish-dock style Liquid Glass tints
const GLASS_TINT_CARD: [f32; 4] = [0.08, 0.09, 0.12, 0.34];
const GLASS_TINT_PILL: [f32; 4] = [0.09, 0.10, 0.13, 0.28];

pub struct LwmpApp {
    player: Option<MpvPlayer>,
    fallback_state: PlaybackState,
    get_proc_address: Option<ProcAddrFn>,
    raw_display: Option<RawDisplayHandle>,
    surface: Arc<Mutex<Option<VideoSurface>>>,
    icons: IconSet,
    playlist: Playlist,
    panel: OverlayPanel,
    last_panel: OverlayPanel,
    last_quick_tab: QuickTab,
    is_fullscreen: bool,
    always_on_top: bool,
    show_remaining_time: bool,
    show_stats_hud: bool,
    show_shortcuts: bool,
    low_effects: bool,
    last_pointer_activity: Instant,
    last_stats_refresh: Instant,
    last_pos_refresh: Instant,
    panel_toggled_this_frame: bool,
    stats_toggled_this_frame: bool,
    osd: Option<OsdBanner>,
    last_osd_text: String,
    cached_time_key: (i64, i64, bool),
    cached_time_text: String,
    cached_speed_key: i64,
    cached_speed_text: String,
    pending_seek: Option<f64>,
    pending_initial_paths: Vec<PathBuf>,
    startup_frames: u8,
    dialog_rx: Option<Receiver<DialogResult>>,
    init_error: Option<String>,
    playback_error: Option<String>,
    hwdec_retried_for_current: bool,
    consecutive_load_errors: usize,
    pending_restore: Option<SavedSession>,
    pending_play_label: Option<String>,
    last_session_save: Instant,
}

impl LwmpApp {
    fn save_session(&self) {
        if self.pending_restore.is_some() {
            return;
        }
        let state = self.state();
        SavedSession::save(
            &self.playlist,
            if state.has_file { state.position } else { 0.0 },
            state.volume,
            state.muted,
            state.speed,
            state.paused,
        );
    }

    pub fn new(cc: &CreationContext<'_>, initial_paths: Vec<PathBuf>) -> Self {
        configure_egui_style(&cc.egui_ctx);
        let icons = IconSet::new(&cc.egui_ctx);
        let get_proc_address = cc.get_proc_address.clone();
        let raw_display = cc.display_handle().ok().map(|d| d.as_raw());
        let (player, surface_opt, init_error) =
            Self::init_backend(&cc.egui_ctx, get_proc_address.as_ref(), raw_display);
        let restored = if initial_paths.is_empty() {
            SavedSession::load()
        } else {
            None
        };
        let (playlist, pending_restore) = if let Some(saved) = restored {
            (saved.playlist.clone(), Some(saved))
        } else {
            (Playlist::default(), None)
        };

        Self {
            player,
            fallback_state: PlaybackState::default(),
            get_proc_address,
            raw_display,
            surface: Arc::new(Mutex::new(surface_opt)),
            icons,
            playlist,
            panel: OverlayPanel::None,
            last_panel: OverlayPanel::QuickSettings(QuickTab::Video),
            last_quick_tab: QuickTab::Video,
            is_fullscreen: false,
            always_on_top: false,
            show_remaining_time: false,
            show_stats_hud: false,
            show_shortcuts: false,
            low_effects: false,
            last_pointer_activity: Instant::now(),
            last_stats_refresh: Instant::now(),
            last_pos_refresh: Instant::now(),
            panel_toggled_this_frame: false,
            stats_toggled_this_frame: false,
            osd: None,
            last_osd_text: String::new(),
            cached_time_key: (-1, -1, false),
            cached_time_text: "00:00 / 00:00".to_string(),
            cached_speed_key: 100,
            cached_speed_text: "1.0x".to_string(),
            pending_seek: None,
            pending_initial_paths: initial_paths,
            startup_frames: 0,
            dialog_rx: None,
            init_error,
            playback_error: None,
            hwdec_retried_for_current: false,
            consecutive_load_errors: 0,
            pending_restore,
            pending_play_label: None,
            last_session_save: Instant::now(),
        }
    }

    fn init_backend(
        egui_ctx: &egui::Context,
        get_proc_address: Option<&ProcAddrFn>,
        raw_display: Option<RawDisplayHandle>,
    ) -> (Option<MpvPlayer>, Option<VideoSurface>, Option<String>) {
        let player = match MpvPlayer::new(egui_ctx.clone()) {
            Ok(p) => p,
            Err(err) => {
                let msg = format!(
                    "libmpv failed to initialize ({err}). Verify libmpv / mpv libraries are installed."
                );
                diag::log("ERROR", &msg);
                return (None, None, Some(msg));
            }
        };

        let Some(get_proc) = get_proc_address else {
            let msg = "OpenGL function loader (get_proc_address) is unavailable.".to_string();
            diag::log("ERROR", &msg);
            return (Some(player), None, Some(msg));
        };

        match player.create_renderer(egui_ctx.clone(), Arc::clone(get_proc), raw_display) {
            Ok(renderer) => (Some(player), Some(VideoSurface::new(renderer)), None),
            Err(err) => {
                let msg = format!("OpenGL video renderer setup failed ({err}).");
                diag::log("ERROR", &msg);
                (Some(player), None, Some(msg))
            }
        }
    }

    fn retry_backend_init(&mut self, ctx: &egui::Context) {
        if let Ok(mut guard) = self.surface.lock() {
            *guard = None;
        }
        self.player = None;
        let (player, surface_opt, init_error) =
            Self::init_backend(ctx, self.get_proc_address.as_ref(), self.raw_display);
        self.player = player;
        if let Ok(mut guard) = self.surface.lock() {
            *guard = surface_opt;
        }
        self.init_error = init_error;
        if self.init_error.is_none() {
            self.show_osd("Playback engine initialized");
        }
    }

    fn state(&self) -> &PlaybackState {
        self.player
            .as_ref()
            .map_or(&self.fallback_state, |p| &p.state)
    }

    fn try_open_media(&mut self, ctx: &egui::Context, path: &Path, reset_retry: bool) {
        if reset_retry {
            self.hwdec_retried_for_current = false;
        }
        self.playback_error = None;

        let Some(player) = self.player.as_mut() else {
            self.playback_error = Some(
                self.init_error
                    .clone()
                    .unwrap_or_else(|| "Playback backend is unavailable.".to_string()),
            );
            return;
        };

        match player.load_file(path) {
            Ok(()) => {
                self.pending_play_label = path
                    .file_name()
                    .map(|name| format!("Playing: {}", name.to_string_lossy()));
                self.ensure_player_window_size(ctx);
                self.force_video_redraw();
            }
            Err(err) => {
                self.handle_media_failure(ctx, Some(path), &err);
            }
        }
    }

    fn handle_media_failure(&mut self, ctx: &egui::Context, path_hint: Option<&Path>, err: &str) {
        self.pending_play_label = None;
        let current_path = path_hint
            .map(Path::to_path_buf)
            .or_else(|| self.playlist.current_item().map(|i| i.path.clone()));
        let label = current_path
            .as_ref()
            .and_then(|p| p.file_name().and_then(|n| n.to_str()))
            .unwrap_or("media");

        diag::log("ERROR", &format!("Playback failed for '{label}': {err}"));

        let has_rendered = self
            .surface
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.has_rendered_frame()))
            .unwrap_or(false);

        if let (Some(player), Some(path)) = (self.player.as_mut(), current_path.as_ref())
            && player.state.hwdec_enabled
            && !self.hwdec_retried_for_current
            && !has_rendered
            && path.is_file()
        {
            self.hwdec_retried_for_current = true;
            player.set_hwdec_enabled(false);
            diag::log(
                "WARN",
                &format!(
                    "Retrying '{}' in software decode mode after error: {err}",
                    path.display()
                ),
            );
            if player.load_file(path).is_ok() {
                self.pending_play_label = Some(format!("Playing: {label}"));
                self.force_video_redraw();
                self.show_osd("Retrying with software decode");
                return;
            }
        }

        self.pending_restore = None;
        self.consecutive_load_errors += 1;
        if self.playlist.items.len() > 1
            && self.consecutive_load_errors < self.playlist.items.len()
            && self.playlist.has_next()
        {
            self.show_osd(format!("Skipped '{label}': {err}"));
            self.play_next(ctx, false);
            return;
        }

        if let Some(player) = self.player.as_mut() {
            player.stop();
        }
        self.panel = OverlayPanel::None;
        self.restore_welcome_window_size(ctx);
        self.update_window_title(ctx);
        self.save_session();
        self.playback_error = Some(format!("Could not play '{label}': {err}"));
    }

    fn return_to_welcome(&mut self, ctx: &egui::Context) {
        self.pending_play_label = None;
        self.pending_restore = None;
        self.playback_error = None;
        if let Some(player) = self.player.as_mut() {
            player.stop();
        }
        self.panel = OverlayPanel::None;
        self.restore_welcome_window_size(ctx);
        self.update_window_title(ctx);
        self.save_session();
    }

    fn show_osd(&mut self, text: impl Into<String>) {
        self.last_osd_text = text.into();
        self.osd = Some(OsdBanner {
            expires_at: Instant::now() + Duration::from_millis(1600),
        });
    }

    fn force_video_redraw(&self) {
        if let Ok(mut guard) = self.surface.lock()
            && let Some(surf) = guard.as_mut()
        {
            surf.force_redraw();
        }
    }

    fn ensure_player_window_size(&self, ctx: &egui::Context) {
        let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if self.is_fullscreen || is_max {
            return;
        }
        let size = ctx.content_rect().size();
        if size.x < 920.0 || size.y < 520.0 {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(1120.0, 660.0)));
        }
    }

    fn restore_welcome_window_size(&self, ctx: &egui::Context) {
        let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if self.is_fullscreen || is_max {
            return;
        }
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(600.0, 390.0)));
    }

    fn load_playlist_current(&mut self, ctx: &egui::Context) {
        if let Some(item) = self.playlist.current_item().cloned() {
            self.try_open_media(ctx, &item.path, true);
        }
    }

    fn play_next(&mut self, ctx: &egui::Context, from_eof: bool) {
        if from_eof
            && self.playlist.loop_mode == crate::playlist::LoopMode::One
            && self.playlist.current_item().is_some()
        {
            if let Some(player) = self.player.as_mut() {
                player.seek_absolute(0.0);
                player.set_paused(false);
            }
            return;
        }
        if !self.playlist.has_next() {
            if !from_eof {
                self.show_osd("End of playlist");
            }
            return;
        }
        self.pending_restore = None;
        if let Some(item) = self.playlist.advance_next(from_eof).cloned() {
            self.try_open_media(ctx, &item.path, true);
            self.save_session();
        }
    }

    fn play_prev(&mut self, ctx: &egui::Context) {
        if let Some(player) = self.player.as_mut() {
            player.sync_position();
            if player.state.position > 4.0 && !self.playlist.has_prev() {
                player.seek_absolute(0.0);
                return;
            }
        }
        if let Some(item) = self.playlist.step_prev().cloned() {
            self.pending_restore = None;
            self.try_open_media(ctx, &item.path, true);
            self.save_session();
        } else if let Some(player) = self.player.as_mut()
            && player.state.has_file
        {
            player.seek_absolute(0.0);
        }
    }

    fn toggle_quick_settings(&mut self, tab_override: Option<QuickTab>) {
        self.panel_toggled_this_frame = true;
        if let Some(tab) = tab_override {
            if matches!(self.panel, OverlayPanel::QuickSettings(t) if t == tab) {
                self.panel = OverlayPanel::None;
            } else {
                let mode = OverlayPanel::QuickSettings(tab);
                self.panel = mode;
                self.last_panel = mode;
                if tab != QuickTab::Queue {
                    self.last_quick_tab = tab;
                }
            }
            return;
        }
        if matches!(self.panel, OverlayPanel::QuickSettings(_)) {
            self.panel = OverlayPanel::None;
        } else {
            let mode = OverlayPanel::QuickSettings(self.last_quick_tab);
            self.panel = mode;
            self.last_panel = mode;
        }
    }

    fn cycle_aspect_ratio(&mut self) {
        let idx = ASPECT_PRESETS
            .iter()
            .position(|(val, _)| *val == self.state().aspect_override)
            .map(|i| (i + 1) % ASPECT_PRESETS.len())
            .unwrap_or(0);
        let (val, label) = ASPECT_PRESETS[idx];
        if let Some(player) = self.player.as_mut() {
            player.set_aspect_override(val);
        }
        self.show_osd(format!("Aspect Ratio: {label}"));
    }

    fn cycle_speed(&mut self) {
        let cur = self.state().speed;
        let next = SPEED_PRESETS
            .iter()
            .copied()
            .find(|&p| p > cur + 0.05)
            .unwrap_or(0.5);
        if let Some(player) = self.player.as_mut() {
            player.set_speed(next);
        }
        self.show_osd(format!("Speed {}", format_speed(next)));
    }

    fn toggle_always_on_top(&mut self, ctx: &egui::Context) {
        self.always_on_top = !self.always_on_top;
        let level = if self.always_on_top {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        };
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level));
        self.show_osd(if self.always_on_top {
            "Float on Top: On"
        } else {
            "Float on Top: Off"
        });
    }

    fn handle_dropped_paths(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        if self.player.is_none() {
            self.playback_error =
                Some("Cannot open dropped file because libmpv is not initialized.".to_string());
            return;
        }
        let mut media = Vec::new();
        let mut subs = Vec::new();
        let mut fallback_files = Vec::new();

        for p in paths {
            if p.is_file() && is_supported_subtitle(&p) {
                subs.push(p);
            } else if p.is_dir() || is_supported_media(&p) {
                media.push(p);
            } else if p.is_file() {
                fallback_files.push(p);
            } else if !p.exists() {
                self.playback_error = Some(format!("File not found: {}", p.display()));
            }
        }

        let mut last_sub_name = None;
        let mut subtitle_error = None;
        for sub in subs {
            let result = self
                .player
                .as_mut()
                .map(|player| player.add_external_sub(&sub));
            match result {
                Some(Ok(())) => {
                    if let Some(name) = sub.file_name().and_then(|n| n.to_str()) {
                        last_sub_name = Some(name.to_string());
                    }
                }
                Some(Err(err)) => {
                    diag::log("WARN", &format!("External subtitle failed: {err}"));
                    self.playback_error = Some(err.clone());
                    subtitle_error = Some(err);
                }
                None => {}
            }
        }
        if let Some(err) = subtitle_error {
            self.show_osd(format!("Subtitle error: {err}"));
        } else if let Some(name) = last_sub_name {
            self.show_osd(format!("Subtitle queued: {name}"));
        }

        let shift_held = ctx.input(|i| i.modifiers.shift);

        if media.is_empty() && !fallback_files.is_empty() {
            // Allow dragging any single unrecognized media file straight to libmpv
            let first = fallback_files[0].clone();
            self.pending_restore = None;
            self.consecutive_load_errors = 0;
            self.playlist.items.clear();
            self.playlist
                .items
                .push(crate::playlist::PlaylistItem::from_path(first.clone()));
            self.playlist.select(0);
            self.try_open_media(ctx, &first, true);
            self.save_session();
            return;
        }

        if media.is_empty() {
            return;
        }

        let queue_only = self.state().has_file && shift_held;
        if queue_only {
            let (idx, added) = self.playlist.add_paths_counting(&media);
            if added > 0 {
                self.show_osd(format!("Queued {added} item(s)"));
                self.save_session();
            } else if idx.is_some() {
                self.show_osd("Already in queue");
            }
        } else {
            self.pending_restore = None;
            self.consecutive_load_errors = 0;
            if let Some(first) = self.playlist.replace_with(&media).cloned() {
                self.try_open_media(ctx, &first.path, true);
                self.save_session();
            }
        }
    }

    fn poll_dialog(&mut self, ctx: &egui::Context) {
        let Some(rx) = self.dialog_rx.as_ref() else {
            return;
        };
        let res = match rx.try_recv() {
            Ok(res) => res,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.dialog_rx = None;
                return;
            }
        };
        self.dialog_rx = None;
        match res {
            DialogResult::Cancelled => {}
            DialogResult::Media {
                paths,
                append: false,
            } => {
                self.pending_restore = None;
                self.consecutive_load_errors = 0;
                if let Some(item) = self.playlist.replace_with(&paths).cloned() {
                    self.try_open_media(ctx, &item.path, true);
                    self.save_session();
                } else {
                    self.playback_error =
                        Some("No supported media files were selected.".to_string());
                }
            }
            DialogResult::Media {
                paths,
                append: true,
            } => {
                let (idx, added) = self.playlist.add_paths_counting(&paths);
                if let Some(first) = idx {
                    if !self.state().has_file {
                        self.pending_restore = None;
                        self.consecutive_load_errors = 0;
                        self.playlist.select(first);
                        self.load_playlist_current(ctx);
                    } else if added > 0 {
                        self.show_osd(format!("Queued {added} item(s)"));
                    } else {
                        self.show_osd("Already in queue");
                    }
                    self.save_session();
                } else {
                    self.playback_error =
                        Some("No supported media files were selected.".to_string());
                }
            }
            DialogResult::Folder {
                path,
                append: false,
            } => {
                self.pending_restore = None;
                self.consecutive_load_errors = 0;
                if let Some(item) = self.playlist.replace_with(&[path]).cloned() {
                    self.try_open_media(ctx, &item.path, true);
                    self.save_session();
                } else {
                    self.playback_error =
                        Some("No supported media files found in the selected folder.".to_string());
                }
            }
            DialogResult::Folder { path, append: true } => {
                let (idx, added) = self.playlist.add_paths_counting(&[path]);
                if let Some(first) = idx {
                    if !self.state().has_file {
                        self.pending_restore = None;
                        self.consecutive_load_errors = 0;
                        self.playlist.select(first);
                        self.load_playlist_current(ctx);
                    } else if added > 0 {
                        self.show_osd(format!("Queued {added} item(s)"));
                    } else {
                        self.show_osd("Already in queue");
                    }
                    self.save_session();
                } else {
                    self.playback_error =
                        Some("No supported media files found in the selected folder.".to_string());
                }
            }
            DialogResult::Subtitle(sub) => {
                let result = self
                    .player
                    .as_mut()
                    .map(|player| player.add_external_sub(&sub));
                match result {
                    Some(Ok(())) => self.show_osd("Subtitle queued"),
                    Some(Err(err)) => {
                        diag::log("WARN", &format!("External subtitle failed: {err}"));
                        self.playback_error = Some(err.clone());
                        self.show_osd(format!("Subtitle error: {err}"));
                    }
                    None => {}
                }
            }
        }
    }

    fn open_media_dialog(&mut self, ctx: &egui::Context, append: bool) {
        if self.dialog_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.dialog_rx = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let dialog = rfd::FileDialog::new().add_filter("Media", MEDIA_EXTENSIONS);
            let msg = match dialog.pick_files() {
                Some(files) if !files.is_empty() => DialogResult::Media {
                    paths: files,
                    append,
                },
                _ => DialogResult::Cancelled,
            };
            let _ = tx.send(msg);
            ctx.request_repaint();
        });
    }

    fn open_folder_dialog(&mut self, ctx: &egui::Context, append: bool) {
        if self.dialog_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.dialog_rx = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let msg = match rfd::FileDialog::new().pick_folder() {
                Some(folder) => DialogResult::Folder {
                    path: folder,
                    append,
                },
                None => DialogResult::Cancelled,
            };
            let _ = tx.send(msg);
            ctx.request_repaint();
        });
    }

    fn open_sub_dialog(&mut self, ctx: &egui::Context) {
        if self.dialog_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.dialog_rx = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let dialog = rfd::FileDialog::new().add_filter("Subtitles", SUBTITLE_EXTENSIONS);
            let msg = match dialog.pick_file() {
                Some(file) => DialogResult::Subtitle(file),
                None => DialogResult::Cancelled,
            };
            let _ = tx.send(msg);
            ctx.request_repaint();
        });
    }

    fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.is_fullscreen = !self.is_fullscreen;
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.is_fullscreen));
        self.force_video_redraw();
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }

        let (mods, pressed) = ctx.input(|i| {
            let m = i.modifiers;
            let k = |key: Key| i.key_pressed(key);
            (
                m,
                (
                    k(Key::Space) || k(Key::K),
                    k(Key::ArrowLeft),
                    k(Key::ArrowRight),
                    k(Key::J),
                    k(Key::L),
                    k(Key::Home),
                    k(Key::ArrowUp),
                    k(Key::ArrowDown),
                    k(Key::M),
                    k(Key::F) || k(Key::F11) || k(Key::Enter),
                    k(Key::Escape),
                    k(Key::OpenBracket),
                    k(Key::CloseBracket),
                    k(Key::Backspace) || k(Key::Backslash),
                    k(Key::N),
                    k(Key::P),
                    k(Key::R),
                    k(Key::S),
                    k(Key::V),
                    k(Key::Z),
                    k(Key::X),
                    k(Key::Minus),
                    k(Key::Equals) || k(Key::Plus),
                    k(Key::A),
                    k(Key::C),
                    k(Key::B),
                    k(Key::T),
                    k(Key::U),
                    k(Key::D) || k(Key::Tab),
                    k(Key::I),
                    k(Key::O),
                    k(Key::Q) || k(Key::W),
                    k(Key::Period),
                    k(Key::Comma),
                    k(Key::H) || k(Key::Questionmark) || (k(Key::Slash) && m.shift),
                    [
                        k(Key::Num0),
                        k(Key::Num1),
                        k(Key::Num2),
                        k(Key::Num3),
                        k(Key::Num4),
                        k(Key::Num5),
                        k(Key::Num6),
                        k(Key::Num7),
                        k(Key::Num8),
                        k(Key::Num9),
                    ],
                ),
            )
        });

        let (
            play_pause,
            left,
            right,
            j_key,
            l_key,
            home,
            up,
            down,
            m_key,
            fullscreen,
            esc,
            lbracket,
            rbracket,
            reset_speed,
            n_key,
            p_key,
            r_key,
            s_key,
            v_key,
            z_key,
            x_key,
            minus_key,
            plus_key,
            a_key,
            c_key,
            b_key,
            t_key,
            u_key,
            toggle_quick,
            i_key,
            o_key,
            quit_key,
            period,
            comma,
            help_key,
            num_keys,
        ) = pressed;

        let ctrl = mods.ctrl || mods.command || mods.mac_cmd;
        let shift = mods.shift;
        let alt = mods.alt;
        let bare = !ctrl && !alt;

        if ctrl && quit_key {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        if help_key && !ctrl && !alt {
            self.show_shortcuts = !self.show_shortcuts;
            return;
        }
        if esc {
            if self.show_shortcuts {
                self.show_shortcuts = false;
            } else if self.is_fullscreen {
                self.toggle_fullscreen(ctx);
            } else if self.panel != OverlayPanel::None {
                self.panel = OverlayPanel::None;
            }
            return;
        }

        if play_pause && bare {
            let mut osd_label = None;
            if let Some(player) = self.player.as_mut() {
                player.toggle_pause();
                if player.state.has_file {
                    osd_label = Some(if player.state.paused {
                        "Paused"
                    } else {
                        "Playing"
                    });
                }
            }
            self.last_pointer_activity = Instant::now();
            if let Some(label) = osd_label {
                self.show_osd(label);
            }
        }
        if left {
            let delta = if ctrl {
                -30.0
            } else if shift {
                -1.0
            } else {
                -5.0
            };
            if let Some(player) = self.player.as_mut() {
                player.seek_relative(delta);
            }
            self.show_osd(format!("{delta:+.0}s"));
        }
        if right {
            let delta = if ctrl {
                30.0
            } else if shift {
                1.0
            } else {
                5.0
            };
            if let Some(player) = self.player.as_mut() {
                player.seek_relative(delta);
            }
            self.show_osd(format!("{delta:+.0}s"));
        }
        if j_key && bare {
            if let Some(player) = self.player.as_mut() {
                player.seek_relative(-10.0);
            }
            self.show_osd("-10s");
        }
        if l_key && bare {
            if let Some(player) = self.player.as_mut() {
                player.seek_relative(10.0);
            }
            self.show_osd("+10s");
        }
        if home && bare && self.state().has_file {
            if let Some(player) = self.player.as_mut() {
                player.seek_absolute(0.0);
            }
            self.show_osd("Jump to 00:00");
        }
        for (digit, hit) in num_keys.into_iter().enumerate() {
            let st = self.state();
            if hit && bare && st.has_file && st.duration > 0.0 {
                let pct = digit as f64 * 0.1;
                let target = st.duration * pct;
                if let Some(player) = self.player.as_mut() {
                    player.seek_absolute(target);
                }
                self.show_osd(format!("Jump {}% ({})", digit * 10, format_time(target)));
            }
        }

        if up && bare {
            let v = (self.state().volume + 5.0).min(150.0);
            if let Some(player) = self.player.as_mut() {
                player.set_volume(v);
            }
            self.show_osd(format!("Volume {:.0}%", v));
        }
        if down && bare {
            let v = (self.state().volume - 5.0).max(0.0);
            if let Some(player) = self.player.as_mut() {
                player.set_volume(v);
            }
            self.show_osd(format!("Volume {:.0}%", v));
        }
        if m_key && bare {
            let mut now_muted = false;
            if let Some(player) = self.player.as_mut() {
                player.toggle_mute();
                now_muted = player.state.muted;
            }
            self.show_osd(if now_muted { "Muted" } else { "Unmuted" });
        }
        if fullscreen && bare {
            self.toggle_fullscreen(ctx);
        }

        if lbracket && bare {
            let step = if shift { 0.1 } else { 0.25 };
            let sp = (self.state().speed - step).max(0.25);
            if let Some(player) = self.player.as_mut() {
                player.set_speed(sp);
            }
            self.show_osd(format!("Speed {sp:.2}x"));
        }
        if rbracket && bare {
            let step = if shift { 0.1 } else { 0.25 };
            let sp = (self.state().speed + step).min(4.0);
            if let Some(player) = self.player.as_mut() {
                player.set_speed(sp);
            }
            self.show_osd(format!("Speed {sp:.2}x"));
        }
        if reset_speed && bare {
            if let Some(player) = self.player.as_mut() {
                player.set_speed(1.0);
            }
            self.show_osd("Speed 1.00x");
        }

        if n_key && bare {
            self.play_next(ctx, false);
        }
        if p_key && bare {
            self.play_prev(ctx);
        }
        if r_key {
            if ctrl {
                if let Some(player) = self.player.as_mut() {
                    player.reset_video_eq();
                    player.set_aspect_override("-1");
                    player.set_speed(1.0);
                    player.set_video_rotate(0);
                }
                self.show_osd("Reset Video, Aspect, Speed & Rotation");
            } else if bare {
                self.playlist.loop_mode = self.playlist.loop_mode.next();
                self.show_osd(self.playlist.loop_mode.label());
            }
        }

        if s_key {
            if ctrl && shift {
                self.open_sub_dialog(ctx);
            } else if bare
                && !shift
                && let Some(player) = self.player.as_mut()
            {
                let msg = player.cycle_sub_track();
                self.show_osd(msg);
            }
        }
        if v_key && bare {
            let msg = if let Some(player) = self.player.as_mut() {
                player.toggle_sub_visibility();
                if player.state.sub_visibility {
                    if let Some(t) = player
                        .state
                        .tracks
                        .iter()
                        .find(|t| t.kind == TrackKind::Sub && t.selected)
                    {
                        format!("Subtitles: {}", t.display_name())
                    } else {
                        "Subtitles: On".to_string()
                    }
                } else {
                    "Subtitles: Off".to_string()
                }
            } else {
                "Subtitles: Off".to_string()
            };
            self.show_osd(msg);
        }
        if z_key && bare {
            if shift {
                if let Some(player) = self.player.as_mut() {
                    player.set_sub_delay(0.0);
                }
                self.show_osd("Subtitle Delay: 0.0s");
            } else {
                let d = self.state().sub_delay - 0.1;
                if let Some(player) = self.player.as_mut() {
                    player.set_sub_delay(d);
                }
                self.show_osd(format!("Subtitle Delay: {d:+.1}s"));
            }
        }
        if x_key && bare {
            let d = self.state().sub_delay + 0.1;
            if let Some(player) = self.player.as_mut() {
                player.set_sub_delay(d);
            }
            self.show_osd(format!("Subtitle Delay: {d:+.1}s"));
        }
        if minus_key && bare {
            if shift {
                if let Some(player) = self.player.as_mut() {
                    player.set_audio_delay(0.0);
                }
                self.show_osd("Audio Delay: 0.0s");
            } else {
                let d = self.state().audio_delay - 0.1;
                if let Some(player) = self.player.as_mut() {
                    player.set_audio_delay(d);
                }
                self.show_osd(format!("Audio Delay: {d:+.1}s"));
            }
        }
        if plus_key && bare {
            let d = self.state().audio_delay + 0.1;
            if let Some(player) = self.player.as_mut() {
                player.set_audio_delay(d);
            }
            self.show_osd(format!("Audio Delay: {d:+.1}s"));
        }
        if a_key
            && bare
            && let Some(player) = self.player.as_mut()
        {
            let msg = player.cycle_audio_track();
            self.show_osd(msg);
        }
        if c_key && bare {
            self.cycle_aspect_ratio();
        }
        if b_key && bare {
            let next = !self.state().hwdec_enabled;
            if let Some(player) = self.player.as_mut() {
                player.set_hwdec_enabled(next);
                player.refresh_stats();
            }
            self.show_osd(if next {
                "Hardware Decoding: Auto"
            } else {
                "Hardware Decoding: Off (SW)"
            });
        }
        if t_key && !alt {
            self.toggle_always_on_top(ctx);
        }
        if u_key && bare {
            self.show_remaining_time = !self.show_remaining_time;
        }
        if toggle_quick && bare {
            self.toggle_quick_settings(None);
        }
        if i_key && bare {
            self.show_stats_hud = !self.show_stats_hud;
            self.stats_toggled_this_frame = true;
            if self.show_stats_hud
                && let Some(player) = self.player.as_mut()
            {
                player.refresh_stats();
            }
        }
        if o_key {
            if ctrl && shift {
                self.open_folder_dialog(ctx, false);
            } else if !alt {
                self.open_media_dialog(ctx, false);
            }
        }
        if period && bare && self.state().has_file {
            if let Some(player) = self.player.as_mut() {
                player.step_frame(true);
            }
            self.show_osd("Frame +1");
        }
        if comma && bare && self.state().has_file {
            if let Some(player) = self.player.as_mut() {
                player.step_frame(false);
            }
            self.show_osd("Frame -1");
        }
    }

    fn update_window_title(&self, ctx: &egui::Context) {
        let title = if !self.state().has_file {
            "lwmp".to_string()
        } else if let Some(item) = self.playlist.current_item() {
            item.title.clone()
        } else if !self.state().stats.media_title.is_empty() {
            self.state().stats.media_title.clone()
        } else {
            "lwmp".to_string()
        };
        ctx.send_viewport_cmd(ViewportCommand::Title(title));
    }

    fn current_title(&self) -> String {
        self.playlist
            .current_item()
            .map(|i| i.title.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                let mt = &self.state().stats.media_title;
                if mt.is_empty() {
                    None
                } else {
                    Some(mt.clone())
                }
            })
            .unwrap_or_else(|| "lwmp".to_string())
    }

    fn handle_window_resize_edges(&self, ctx: &egui::Context, screen: Rect) -> bool {
        let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if self.is_fullscreen || is_maximized {
            return false;
        }
        let Some(pos) = ctx.pointer_hover_pos() else {
            return false;
        };
        let edge = 5.0;
        let left = (pos.x - screen.left()).abs() <= edge;
        let right = (screen.right() - pos.x).abs() <= edge;
        let top = (pos.y - screen.top()).abs() <= edge;
        let bottom = (screen.bottom() - pos.y).abs() <= edge;

        let dir = match (left, right, top, bottom) {
            (true, _, true, _) => Some((ResizeDirection::NorthWest, CursorIcon::ResizeNorthWest)),
            (_, true, true, _) => Some((ResizeDirection::NorthEast, CursorIcon::ResizeNorthEast)),
            (true, _, _, true) => Some((ResizeDirection::SouthWest, CursorIcon::ResizeSouthWest)),
            (_, true, _, true) => Some((ResizeDirection::SouthEast, CursorIcon::ResizeSouthEast)),
            (true, _, _, _) => Some((ResizeDirection::West, CursorIcon::ResizeWest)),
            (_, true, _, _) => Some((ResizeDirection::East, CursorIcon::ResizeEast)),
            (_, _, true, _) => Some((ResizeDirection::North, CursorIcon::ResizeNorth)),
            (_, _, _, true) => Some((ResizeDirection::South, CursorIcon::ResizeSouth)),
            _ => None,
        };

        if let Some((resize_dir, cursor)) = dir {
            ctx.set_cursor_icon(cursor);
            if ctx.input(|i| i.pointer.primary_pressed()) {
                ctx.send_viewport_cmd(ViewportCommand::BeginResize(resize_dir));
                return true;
            }
        }
        false
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_glass_surface(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        radius: f32,
        tint: [f32; 4],
        solid_fallback: Color32,
        pal: Palette,
        alpha_mul: f32,
    ) {
        if !self.low_effects && alpha_mul > 0.05 {
            painter.add(
                Palette::hud_shadow(false, alpha_mul)
                    .as_shape(rect, CornerRadius::same(radius.round() as u8)),
            );
        }
        if self.state().has_file && !self.low_effects {
            painter.add(make_glass_backdrop_callback(
                rect,
                radius,
                tint,
                alpha_mul,
                Arc::clone(&self.surface),
            ));
        } else {
            painter.rect_filled(
                rect,
                CornerRadius::same(radius.round() as u8),
                with_alpha(solid_fallback, alpha_mul),
            );
        }
        paint_glass_chrome(painter, rect, radius, pal, alpha_mul);
    }

    fn top_capsules(canvas_rect: Rect, is_player_mode: bool, anim_t: f32) -> (Rect, Rect, Rect) {
        let slide_y = if is_player_mode {
            -10.0 * (1.0 - anim_t)
        } else {
            0.0
        };
        let top_y = canvas_rect.top() + 12.0 + slide_y;

        let drag_rect = Rect::from_min_max(
            pos2(canvas_rect.left() + 86.0, canvas_rect.top()),
            pos2(
                (canvas_rect.right() - 98.0).max(canvas_rect.left() + 96.0),
                canvas_rect.top() + 36.0,
            ),
        );

        let left_pill = if is_player_mode {
            Rect::from_min_size(
                pos2(canvas_rect.left() + 16.0, top_y + 26.0),
                vec2(34.0, 34.0),
            )
        } else {
            Rect::NOTHING
        };

        let right_pill = if is_player_mode {
            Rect::from_min_size(pos2(canvas_rect.right() - 90.0, top_y), vec2(74.0, 34.0))
        } else {
            Rect::from_min_size(pos2(canvas_rect.right() - 48.0, top_y), vec2(34.0, 32.0))
        };

        (drag_rect, left_pill, right_pill)
    }

    fn render_top_overlay(
        &mut self,
        ctx: &egui::Context,
        rect: Rect,
        pal: Palette,
        is_player_mode: bool,
        anim_t: f32,
    ) -> bool {
        let alpha = if is_player_mode { anim_t } else { 1.0 };
        let (drag_rect, left_pill, right_pill) = Self::top_capsules(rect, is_player_mode, anim_t);
        let overlay_h = if is_player_mode { 84.0 } else { 42.0 };
        let top_rect = Rect::from_min_size(rect.min, vec2(rect.width(), overlay_h));
        let mut hovered = false;

        egui::Area::new(egui::Id::unique("apple_top_overlay"))
            .order(egui::Order::Foreground)
            .fixed_pos(top_rect.min)
            .show(ctx, |ui| {
                ui.set_max_size(top_rect.size());
                ui.set_opacity(alpha);

                // Invisible window drag bar across top strip
                let drag_resp = ui.interact(
                    drag_rect,
                    egui::Id::unique("top_window_drag"),
                    Sense::click_and_drag(),
                );
                if drag_resp.drag_started() && !self.is_fullscreen {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
                if drag_resp.double_clicked() && !self.is_fullscreen {
                    let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!max));
                }

                // Top-left macOS Traffic Lights
                let tl_rect = Rect::from_min_size(rect.min + vec2(16.0, 12.0), vec2(68.0, 20.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(tl_rect), |ui| {
                    ui.horizontal_centered(|ui| {
                        let (close, min, zoom) = traffic_light_group(ui, self.is_fullscreen, alpha);
                        if close {
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                        if min {
                            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                        }
                        if zoom {
                            self.toggle_fullscreen(ctx);
                        }
                    });
                });

                // Top-right Liquid Glass utility pill
                if is_player_mode {
                    self.paint_glass_surface(
                        ui.painter(),
                        right_pill,
                        17.0,
                        GLASS_TINT_PILL,
                        pal.osc_glass_solid,
                        pal,
                        alpha,
                    );
                }
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(right_pill.shrink2(vec2(6.0, 3.0))),
                    |ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if is_player_mode {
                                if self.panel != OverlayPanel::None {
                                    if icon_button(
                                        ui,
                                        &self.icons,
                                        IconKind::Close,
                                        26.0,
                                        false,
                                        pal.accent,
                                        1.0,
                                        "Close Panel (Esc)",
                                    )
                                    .clicked()
                                    {
                                        self.panel = OverlayPanel::None;
                                        self.panel_toggled_this_frame = true;
                                    }
                                } else if icon_button(
                                    ui,
                                    &self.icons,
                                    IconKind::QuickSettings,
                                    26.0,
                                    false,
                                    pal.accent,
                                    1.0,
                                    "Quick Settings (D / Tab)",
                                )
                                .clicked()
                                {
                                    self.toggle_quick_settings(None);
                                }

                                if icon_button(
                                    ui,
                                    &self.icons,
                                    IconKind::Info,
                                    26.0,
                                    self.show_stats_hud,
                                    pal.accent,
                                    1.0,
                                    "Media Info (I)",
                                )
                                .clicked()
                                {
                                    self.show_stats_hud = !self.show_stats_hud;
                                    self.stats_toggled_this_frame = true;
                                    if self.show_stats_hud
                                        && let Some(player) = self.player.as_mut()
                                    {
                                        player.refresh_stats();
                                    }
                                }
                            } else if icon_button(
                                ui,
                                &self.icons,
                                IconKind::Keyboard,
                                26.0,
                                self.show_shortcuts,
                                pal.accent,
                                1.0,
                                "Keyboard Shortcuts (?)",
                            )
                            .clicked()
                            {
                                self.show_shortcuts = !self.show_shortcuts;
                            }
                        });
                    },
                );

                // Top-left: Glass box ONLY around "<" back button, followed by bare movie name (no details)
                if is_player_mode {
                    self.paint_glass_surface(
                        ui.painter(),
                        left_pill,
                        17.0,
                        GLASS_TINT_PILL,
                        pal.osc_glass_solid,
                        pal,
                        alpha,
                    );
                    let back_resp =
                        ui.interact(left_pill, egui::Id::unique("top_back_btn"), Sense::click());
                    let back_hover = ctx.animate_bool_with_time(
                        egui::Id::unique("top_back_btn_hover"),
                        back_resp.hovered(),
                        0.14,
                    );
                    if back_hover > 0.02 {
                        ui.painter().circle_filled(
                            left_pill.center(),
                            15.5,
                            Color32::from_rgba_unmultiplied(
                                255,
                                255,
                                255,
                                (34.0 * back_hover) as u8,
                            ),
                        );
                        ui.painter().circle_stroke(
                            left_pill.center(),
                            15.5,
                            Stroke::new(
                                1.0,
                                Color32::from_rgba_unmultiplied(
                                    255,
                                    255,
                                    255,
                                    (52.0 * back_hover) as u8,
                                ),
                            ),
                        );
                    }
                    self.icons.paint(
                        ui.painter(),
                        Rect::from_center_size(
                            left_pill.center() - vec2(0.5, 0.0),
                            vec2(16.0, 16.0),
                        ),
                        IconKind::ChevronLeft,
                        Color32::WHITE,
                    );
                    let back_resp = back_resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text("Back to Welcome (Right-click: Open File)");
                    if back_resp.clicked() {
                        self.pending_play_label = None;
                        self.pending_restore = None;
                        if let Some(player) = self.player.as_mut() {
                            player.stop();
                        }
                        self.panel = OverlayPanel::None;
                        self.restore_welcome_window_size(ctx);
                        self.update_window_title(ctx);
                    }
                    if back_resp.secondary_clicked() {
                        self.open_media_dialog(ctx, false);
                    }

                    let title_w = (rect.width() - 240.0).max(120.0);
                    let title_rect = Rect::from_min_size(
                        pos2(left_pill.right() + 12.0, left_pill.top()),
                        vec2(title_w, left_pill.height()),
                    );
                    let title = self.current_title();
                    ui.scope_builder(egui::UiBuilder::new().max_rect(title_rect), |ui| {
                        ui.horizontal_centered(|ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(title)
                                        .size(15.5)
                                        .strong()
                                        .color(pal.text_primary),
                                )
                                .truncate()
                                .selectable(false),
                            );
                        });
                    });
                }

                hovered = ctx.pointer_hover_pos().is_some_and(|p| {
                    tl_rect.contains(p) || right_pill.contains(p) || left_pill.contains(p)
                });
            });

        hovered
    }

    fn render_welcome_view(&mut self, ctx: &egui::Context, ui: &mut Ui, pal: Palette) {
        let rect = ui.available_rect_before_wrap();
        paint_liquid_welcome_bg(ui.painter(), rect);

        // Tight Liquid Glass layout filling the compact opening window with zero blank margins
        let card_rect = Rect::from_min_max(
            pos2(rect.left() + 18.0, rect.top() + 44.0),
            pos2(rect.right() - 18.0, rect.bottom() - 18.0),
        );

        ui.scope_builder(egui::UiBuilder::new().max_rect(card_rect), |ui| {
            let panel_painter = ui.painter();
            if !self.low_effects {
                panel_painter.add(
                    Palette::hud_shadow(false, 1.0).as_shape(card_rect, CornerRadius::same(18)),
                );
            }
            panel_painter.rect_filled(
                card_rect,
                CornerRadius::same(18),
                Color32::from_rgba_unmultiplied(28, 32, 42, 186),
            );
            paint_glass_chrome(panel_painter, card_rect, 18.0, pal, 1.0);

            egui::Frame::NONE
                .inner_margin(Margin::same(22))
                .show(ui, |ui| {
                    let inner_w = (card_rect.width() - 44.0).max(200.0);
                    let left_w = (inner_w * 0.36).clamp(135.0, 195.0);
                    let right_w = (inner_w - left_w - 28.0).max(160.0);
                    let inner_h = (card_rect.height() - 44.0).max(140.0);

                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(left_w);
                            ui.add_space(((inner_h - 154.0).max(0.0)) * 0.44);
                            ui.vertical_centered(|ui| {
                                let (icon_rect, _) =
                                    ui.allocate_exact_size(vec2(82.0, 82.0), Sense::hover());
                                draw_iina_emblem(
                                    ui.painter(),
                                    &self.icons,
                                    icon_rect.center(),
                                    74.0,
                                    pal.accent,
                                );
                                ui.add_space(12.0);
                                ui.label(
                                    RichText::new("lwmp")
                                        .size(22.0)
                                        .strong()
                                        .color(pal.text_primary),
                                );
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new("v0.1.0 · 4K Liquid Glass")
                                        .size(11.0)
                                        .color(pal.text_secondary),
                                );
                            });
                        });

                        ui.add_space(10.0);
                        let sep_x = ui.cursor().left();
                        let sep_top = ui.cursor().top() + 4.0;
                        ui.painter().line_segment(
                            [pos2(sep_x, sep_top), pos2(sep_x, sep_top + inner_h - 8.0)],
                            Stroke::new(1.0, pal.border_subtle),
                        );
                        ui.add_space(16.0);

                        ui.vertical(|ui| {
                            ui.set_width(right_w);
                            ui.add_space(4.0);

                            if welcome_action_row(
                                ui,
                                &self.icons,
                                pal,
                                IconKind::FolderOpen,
                                "Open File…",
                                "O",
                            )
                            .clicked()
                            {
                                self.open_media_dialog(ctx, false);
                            }
                            ui.add_space(7.0);
                            if welcome_action_row(
                                ui,
                                &self.icons,
                                pal,
                                IconKind::Playlist,
                                "Open Folder…",
                                "Ctrl+Shift+O",
                            )
                            .clicked()
                            {
                                self.open_folder_dialog(ctx, false);
                            }
                            ui.add_space(7.0);
                            if welcome_action_row(
                                ui,
                                &self.icons,
                                pal,
                                IconKind::Keyboard,
                                "Keyboard Shortcuts",
                                "?",
                            )
                            .clicked()
                            {
                                self.show_shortcuts = true;
                            }

                            if let Some(err) = self
                                .init_error
                                .clone()
                                .or_else(|| self.playback_error.clone())
                            {
                                ui.add_space(10.0);
                                egui::Frame::NONE
                                    .fill(Color32::from_rgba_unmultiplied(255, 69, 58, 28))
                                    .stroke(Stroke::new(1.0, with_alpha(pal.warning, 0.72)))
                                    .corner_radius(CornerRadius::same(11))
                                    .inner_margin(Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(err)
                                                    .size(11.0)
                                                    .color(pal.text_primary),
                                            )
                                            .wrap(),
                                        );
                                        ui.add_space(6.0);
                                        ui.horizontal(|ui| {
                                            if glass_pill_button(
                                                ui,
                                                "welcome_copy_diag",
                                                "Copy Diagnostics",
                                                false,
                                                pal,
                                                22.0,
                                                10.8,
                                            )
                                            .clicked()
                                            {
                                                ctx.copy_text(diag::recent_report());
                                                self.show_osd("Diagnostics copied");
                                            }
                                            if self.init_error.is_some() {
                                                if glass_pill_button(
                                                    ui,
                                                    "welcome_retry_init",
                                                    "Retry",
                                                    true,
                                                    pal,
                                                    22.0,
                                                    10.8,
                                                )
                                                .clicked()
                                                {
                                                    self.retry_backend_init(ctx);
                                                }
                                            } else if glass_pill_button(
                                                ui,
                                                "welcome_dismiss_err",
                                                "Dismiss",
                                                false,
                                                pal,
                                                22.0,
                                                10.8,
                                            )
                                            .clicked()
                                            {
                                                self.playback_error = None;
                                            }
                                        });
                                    });
                            } else {
                                ui.add_space(16.0);
                                egui::Frame::NONE
                                    .fill(Color32::from_rgba_unmultiplied(10, 132, 255, 22))
                                    .stroke(Stroke::new(1.0, with_alpha(pal.accent, 0.45)))
                                    .corner_radius(CornerRadius::same(12))
                                    .inner_margin(Margin::symmetric(12, 16))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.vertical_centered(|ui| {
                                            ui.label(
                                                RichText::new("Drop any video here to play")
                                                    .size(12.5)
                                                    .strong()
                                                    .color(pal.text_primary),
                                            );
                                            ui.add_space(3.0);
                                            ui.label(
                                                RichText::new("Folders & subtitles also supported")
                                                    .size(10.5)
                                                    .color(pal.text_secondary),
                                            );
                                        });
                                    });
                            }
                        });
                    });
                });
        });
    }

    fn bottom_capsule_rect(canvas_rect: Rect, anim_t: f32) -> Rect {
        let margin_x = 18.0;
        let w = (canvas_rect.width() - margin_x * 2.0).max(320.0);
        let h = 80.0;
        let slide_y = 14.0 * (1.0 - anim_t);
        Rect::from_min_size(
            pos2(
                canvas_rect.center().x - w * 0.5,
                canvas_rect.bottom() - h - 16.0 + slide_y,
            ),
            vec2(w, h),
        )
    }

    fn render_bottom_controls(
        &mut self,
        ctx: &egui::Context,
        canvas_rect: Rect,
        pal: Palette,
        anim_t: f32,
    ) -> bool {
        if canvas_rect.width() < 340.0 || anim_t <= 0.01 {
            return false;
        }
        let bottom_rect = Self::bottom_capsule_rect(canvas_rect, anim_t);
        let mut hovered = false;

        egui::Area::new(egui::Id::unique("apple_bottom_controls"))
            .order(egui::Order::Foreground)
            .fixed_pos(bottom_rect.min)
            .show(ctx, |ui| {
                ui.set_max_size(bottom_rect.size());
                ui.set_opacity(anim_t);
                self.paint_glass_surface(
                    ui.painter(),
                    bottom_rect,
                    20.0,
                    GLASS_TINT_PILL,
                    pal.osc_glass_solid,
                    pal,
                    anim_t,
                );

                egui::Frame::NONE
                    .inner_margin(Margin::symmetric(20, 10))
                    .show(ui, |ui| {
                        ui.set_width((bottom_rect.width() - 40.0).max(200.0));

                        // 1. Full-width glowing Apple Blue scrubber bar
                        let (duration, cur_pos) = {
                            let st = self.state();
                            (st.duration.max(0.0), st.position)
                        };
                        let active_pos = self.pending_seek.unwrap_or(cur_pos);
                        let progress = if duration > 0.0 {
                            (active_pos / duration).clamp(0.0, 1.0) as f32
                        } else {
                            0.0
                        };

                        let (scrub_rect, scrub_resp) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 18.0),
                            Sense::click_and_drag(),
                        );
                        let scrub_hover = ctx.animate_bool_with_time(
                            egui::Id::unique("apple_scrub_hover"),
                            scrub_resp.hovered() || scrub_resp.dragged(),
                            0.14,
                        );
                        let track_h = egui::lerp(4.0..=6.2, scrub_hover);
                        let track_rect = Rect::from_center_size(
                            scrub_rect.center(),
                            vec2(scrub_rect.width(), track_h),
                        );

                        ui.painter().rect_filled(
                            track_rect,
                            track_h * 0.5,
                            Color32::from_rgba_unmultiplied(255, 255, 255, 48),
                        );

                        let fill_w = track_rect.width() * progress;
                        if fill_w > 0.0 {
                            ui.painter().rect_filled(
                                Rect::from_min_size(
                                    track_rect.min,
                                    vec2(fill_w, track_rect.height()),
                                ),
                                track_h * 0.5,
                                pal.accent,
                            );
                        }

                        if duration > 0.0 {
                            let knob_r = egui::lerp(5.2..=7.2, scrub_hover);
                            let knob_x = track_rect.left() + fill_w;
                            ui.painter().circle_filled(
                                pos2(knob_x, track_rect.center().y),
                                knob_r + 3.5 + 2.0 * scrub_hover,
                                with_alpha(pal.accent_glow, 0.45 + 0.35 * scrub_hover),
                            );
                            ui.painter().circle_filled(
                                pos2(knob_x, track_rect.center().y),
                                knob_r,
                                Color32::WHITE,
                            );

                            if let Some(pointer) = scrub_resp.hover_pos() {
                                let ratio = ((pointer.x - track_rect.left()) / track_rect.width())
                                    .clamp(0.0, 1.0);
                                let preview_sec = ratio as f64 * duration;
                                let tip_text = format_time(preview_sec);
                                let tip_pos = pos2(
                                    pointer
                                        .x
                                        .clamp(track_rect.left() + 28.0, track_rect.right() - 28.0),
                                    track_rect.top() - 20.0,
                                );
                                let tip_rect = Rect::from_center_size(tip_pos, vec2(60.0, 22.0));
                                ui.painter().rect_filled(
                                    tip_rect,
                                    CornerRadius::same(7),
                                    pal.surface_elevated,
                                );
                                ui.painter().rect_stroke(
                                    tip_rect,
                                    CornerRadius::same(7),
                                    Stroke::new(1.0, pal.border_strong),
                                    egui::StrokeKind::Middle,
                                );
                                ui.painter().text(
                                    tip_pos,
                                    egui::Align2::CENTER_CENTER,
                                    tip_text,
                                    FontId::monospace(11.0),
                                    pal.text_primary,
                                );
                            }

                            if (scrub_resp.dragged() || scrub_resp.clicked())
                                && let Some(pointer) = scrub_resp.interact_pointer_pos()
                            {
                                let ratio = ((pointer.x - track_rect.left()) / track_rect.width())
                                    .clamp(0.0, 1.0);
                                self.pending_seek = Some(ratio as f64 * duration);
                            }
                            if (scrub_resp.drag_stopped() || scrub_resp.clicked())
                                && let Some(target) = self.pending_seek.take()
                                && let Some(player) = self.player.as_mut()
                            {
                                player.seek_absolute(target);
                            } else if !scrub_resp.dragged() && !scrub_resp.clicked() {
                                self.pending_seek = None;
                            }
                        } else {
                            self.pending_seek = None;
                        }

                        ui.add_space(4.0);

                        // 2. Controls row: Left Timestamp | Center Transport | Right Utilities
                        let row_rect = ui.available_rect_before_wrap();
                        let row_h = 36.0;
                        let total_rect =
                            Rect::from_min_size(row_rect.min, vec2(row_rect.width(), row_h));
                        ui.advance_cursor_after_rect(total_rect);

                        let multi = self.playlist.items.len() > 1;
                        let center_w = if multi { 206.0 } else { 142.0 };
                        let center_rect =
                            Rect::from_center_size(total_rect.center(), vec2(center_w, row_h));

                        let left_w = (center_rect.left() - total_rect.left() - 8.0).max(40.0);
                        let left_rect = Rect::from_min_size(total_rect.min, vec2(left_w, row_h));
                        ui.scope_builder(egui::UiBuilder::new().max_rect(left_rect), |ui| {
                            ui.horizontal_centered(|ui| {
                                let pos_sec = if active_pos.is_finite() && active_pos >= 0.0 {
                                    active_pos.floor() as i64
                                } else {
                                    0
                                };
                                let dur_sec = if duration.is_finite() && duration >= 0.0 {
                                    duration.floor() as i64
                                } else {
                                    0
                                };
                                let key = (pos_sec, dur_sec, self.show_remaining_time);
                                if self.cached_time_key != key {
                                    self.cached_time_key = key;
                                    self.cached_time_text.clear();
                                    use std::fmt::Write;
                                    let _ = write!(
                                        self.cached_time_text,
                                        "{} / ",
                                        format_time(active_pos)
                                    );
                                    if self.show_remaining_time && duration > 0.0 {
                                        let _ = write!(
                                            self.cached_time_text,
                                            "-{}",
                                            format_time((duration - active_pos).max(0.0))
                                        );
                                    } else {
                                        self.cached_time_text.push_str(&format_time(duration));
                                    }
                                }
                                let time_resp = ui.add(
                                    egui::Label::new(
                                        RichText::new(&self.cached_time_text)
                                            .size(12.2)
                                            .monospace()
                                            .color(pal.text_secondary),
                                    )
                                    .sense(Sense::click()),
                                );
                                let time_hover = ctx.animate_bool_with_time(
                                    egui::Id::unique("time_label_hover"),
                                    time_resp.hovered(),
                                    0.12,
                                );
                                if time_hover > 0.02 {
                                    ui.painter().rect_filled(
                                        time_resp.rect.expand2(vec2(6.0, 3.0)),
                                        CornerRadius::same(7),
                                        Color32::from_rgba_unmultiplied(
                                            255,
                                            255,
                                            255,
                                            (24.0 * time_hover) as u8,
                                        ),
                                    );
                                }
                                if time_resp
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .on_hover_text("Click to toggle remaining time (U)")
                                    .clicked()
                                {
                                    self.show_remaining_time = !self.show_remaining_time;
                                }
                            });
                        });

                        ui.scope_builder(egui::UiBuilder::new().max_rect(center_rect), |ui| {
                            ui.horizontal_centered(|ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;
                                if multi
                                    && icon_button(
                                        ui,
                                        &self.icons,
                                        IconKind::Prev,
                                        26.0,
                                        false,
                                        pal.accent,
                                        1.0,
                                        "Previous (P)",
                                    )
                                    .clicked()
                                {
                                    self.play_prev(ctx);
                                }

                                if icon_button(
                                    ui,
                                    &self.icons,
                                    IconKind::SeekBack,
                                    32.0,
                                    false,
                                    pal.accent,
                                    1.0,
                                    "Rewind 10s (J)",
                                )
                                .clicked()
                                {
                                    if let Some(player) = self.player.as_mut() {
                                        player.seek_relative(-10.0);
                                    }
                                    self.show_osd("-10s");
                                }

                                if osc_play_button(ui, &self.icons, self.state().paused, 34.0, 1.0)
                                    .clicked()
                                    && let Some(player) = self.player.as_mut()
                                {
                                    player.toggle_pause();
                                }

                                if icon_button(
                                    ui,
                                    &self.icons,
                                    IconKind::SeekForward,
                                    32.0,
                                    false,
                                    pal.accent,
                                    1.0,
                                    "Forward 10s (L)",
                                )
                                .clicked()
                                {
                                    if let Some(player) = self.player.as_mut() {
                                        player.seek_relative(10.0);
                                    }
                                    self.show_osd("+10s");
                                }

                                if multi
                                    && icon_button(
                                        ui,
                                        &self.icons,
                                        IconKind::Next,
                                        26.0,
                                        false,
                                        pal.accent,
                                        1.0,
                                        "Next (N)",
                                    )
                                    .clicked()
                                {
                                    self.play_next(ctx, false);
                                }
                            });
                        });

                        let right_left = (center_rect.right() + 8.0).min(total_rect.right() - 40.0);
                        let right_w = (total_rect.right() - right_left).max(40.0);
                        let right_rect = Rect::from_min_size(
                            pos2(right_left, total_rect.top()),
                            vec2(right_w, row_h),
                        );
                        ui.scope_builder(egui::UiBuilder::new().max_rect(right_rect), |ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let fs_icon = if self.is_fullscreen {
                                    IconKind::ExitFullscreen
                                } else {
                                    IconKind::Fullscreen
                                };
                                if icon_button(
                                    ui,
                                    &self.icons,
                                    fs_icon,
                                    28.0,
                                    self.is_fullscreen,
                                    pal.accent,
                                    1.0,
                                    "Fullscreen (F)",
                                )
                                .clicked()
                                {
                                    self.toggle_fullscreen(ctx);
                                }

                                let sub_open = matches!(
                                    self.panel,
                                    OverlayPanel::QuickSettings(QuickTab::Subtitles)
                                );
                                if icon_button(
                                    ui,
                                    &self.icons,
                                    IconKind::Subtitles,
                                    28.0,
                                    sub_open,
                                    pal.accent,
                                    1.0,
                                    "Subtitles (V / D)",
                                )
                                .clicked()
                                {
                                    self.toggle_quick_settings(Some(QuickTab::Subtitles));
                                }

                                if icon_button(
                                    ui,
                                    &self.icons,
                                    IconKind::Pip,
                                    28.0,
                                    self.always_on_top,
                                    pal.accent,
                                    1.0,
                                    "Float on Top (T)",
                                )
                                .clicked()
                                {
                                    self.toggle_always_on_top(ctx);
                                }

                                let (speed_val, aspect_override) = {
                                    let st = self.state();
                                    (st.speed, st.aspect_override.clone())
                                };
                                let speed_active = (speed_val - 1.0).abs() > 0.01;
                                let speed_key = (speed_val * 100.0).round() as i64;
                                if self.cached_speed_key != speed_key {
                                    self.cached_speed_key = speed_key;
                                    self.cached_speed_text = format_speed(speed_val);
                                }
                                let aspect_active = aspect_override != "-1";
                                let aspect_text = aspect_button_label(
                                    &aspect_override,
                                    right_rect.width() >= 310.0,
                                );

                                let speed_resp = glass_pill_button(
                                    ui,
                                    "osc_speed_pill",
                                    &self.cached_speed_text,
                                    speed_active,
                                    pal,
                                    24.0,
                                    11.2,
                                )
                                .on_hover_text("Playback Speed ([ / ] · Right-click: 1.0x)");
                                if speed_resp.clicked() {
                                    self.cycle_speed();
                                } else if speed_resp.secondary_clicked() {
                                    if let Some(player) = self.player.as_mut() {
                                        player.set_speed(1.0);
                                    }
                                    self.show_osd("Speed 1.0x");
                                }

                                let aspect_resp = glass_pill_button(
                                    ui,
                                    "osc_aspect_pill",
                                    aspect_text,
                                    aspect_active,
                                    pal,
                                    24.0,
                                    11.2,
                                )
                                .on_hover_text("Aspect Ratio (C · Right-click: Auto)");
                                if aspect_resp.clicked() {
                                    self.cycle_aspect_ratio();
                                } else if aspect_resp.secondary_clicked() {
                                    if let Some(player) = self.player.as_mut() {
                                        player.set_aspect_override("-1");
                                    }
                                    self.show_osd("Aspect Ratio: Auto");
                                }

                                let used_w = 28.0 * 3.0
                                    + 26.0
                                    + speed_resp.rect.width()
                                    + aspect_resp.rect.width()
                                    + 6.0 * 6.0;
                                let slider_w = (right_rect.width() - used_w).clamp(28.0, 84.0);
                                let (vol_rect, vol_resp) = ui.allocate_exact_size(
                                    vec2(slider_w, 18.0),
                                    Sense::click_and_drag(),
                                );
                                let vol_hover = ctx.animate_bool_with_time(
                                    egui::Id::unique("apple_vol_hover"),
                                    vol_resp.hovered() || vol_resp.dragged(),
                                    0.14,
                                );
                                let bar_h = egui::lerp(3.5..=5.0, vol_hover);
                                let v_bar = Rect::from_center_size(
                                    vol_rect.center(),
                                    vec2(slider_w, bar_h),
                                );
                                ui.painter().rect_filled(
                                    v_bar,
                                    bar_h * 0.5,
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 44),
                                );
                                let (cur_muted, cur_vol) = {
                                    let st = self.state();
                                    (st.muted, st.volume)
                                };
                                let v_ratio = if cur_muted {
                                    0.0
                                } else {
                                    (cur_vol / 100.0).clamp(0.0, 1.0) as f32
                                };
                                let fill_w = v_bar.width() * v_ratio;
                                if fill_w > 0.0 {
                                    ui.painter().rect_filled(
                                        Rect::from_min_size(v_bar.min, vec2(fill_w, bar_h)),
                                        bar_h * 0.5,
                                        pal.accent,
                                    );
                                }
                                let knob_x = v_bar.left() + fill_w;
                                let knob_r = egui::lerp(4.6..=6.2, vol_hover);
                                ui.painter().circle_filled(
                                    pos2(knob_x, v_bar.center().y),
                                    knob_r + 2.5,
                                    with_alpha(pal.accent_glow, 0.45),
                                );
                                ui.painter().circle_filled(
                                    pos2(knob_x, v_bar.center().y),
                                    knob_r,
                                    Color32::WHITE,
                                );

                                if (vol_resp.dragged() || vol_resp.clicked())
                                    && let Some(pos) = vol_resp.interact_pointer_pos()
                                    && let Some(player) = self.player.as_mut()
                                {
                                    let r =
                                        ((pos.x - v_bar.left()) / v_bar.width()).clamp(0.0, 1.0);
                                    if player.state.muted {
                                        player.toggle_mute();
                                    }
                                    player.set_volume(r as f64 * 100.0);
                                }
                                vol_resp.on_hover_text(format!("Volume {:.0}%", cur_vol));

                                let vol_icon = if cur_muted || cur_vol <= 0.1 {
                                    IconKind::Muted
                                } else {
                                    IconKind::Volume
                                };
                                if icon_button(
                                    ui,
                                    &self.icons,
                                    vol_icon,
                                    26.0,
                                    cur_muted,
                                    pal.accent,
                                    1.0,
                                    "Mute (M)",
                                )
                                .clicked()
                                    && let Some(player) = self.player.as_mut()
                                {
                                    player.toggle_mute();
                                }
                            });
                        });
                    });

                hovered = ctx
                    .pointer_hover_pos()
                    .is_some_and(|p| bottom_rect.contains(p));
            });

        hovered
    }

    fn popover_rect_for(canvas_rect: Rect, panel: OverlayPanel, anim_t: f32) -> Rect {
        let (w, target_h) = match panel {
            OverlayPanel::QuickSettings(QuickTab::Video | QuickTab::Audio) => (276.0, 442.0),
            OverlayPanel::QuickSettings(QuickTab::Subtitles) => (276.0, 368.0),
            OverlayPanel::QuickSettings(QuickTab::Queue) => (330.0, 442.0),
            OverlayPanel::None => (276.0, 380.0),
        };
        let max_h = (canvas_rect.height() - 166.0).clamp(220.0, target_h);
        let slide_y = -10.0 * (1.0 - anim_t);
        Rect::from_min_size(
            pos2(
                canvas_rect.right() - w - 16.0,
                canvas_rect.top() + 52.0 + slide_y,
            ),
            vec2(w, max_h),
        )
    }

    fn render_floating_panel(
        &mut self,
        ctx: &egui::Context,
        canvas_rect: Rect,
        pal: Palette,
        panel_ease: f32,
    ) -> bool {
        if panel_ease <= 0.01 {
            return false;
        }
        let active_panel = if self.panel != OverlayPanel::None {
            self.panel
        } else {
            self.last_panel
        };
        if active_panel == OverlayPanel::None {
            return false;
        }

        let pop_rect = Self::popover_rect_for(canvas_rect, active_panel, panel_ease);
        let mut hovered = false;

        egui::Area::new(egui::Id::unique("apple_floating_popover"))
            .order(egui::Order::Foreground)
            .fixed_pos(pop_rect.min)
            .show(ctx, |ui| {
                ui.set_max_size(pop_rect.size());
                ui.set_opacity(panel_ease);
                self.paint_glass_surface(
                    ui.painter(),
                    pop_rect,
                    18.0,
                    GLASS_TINT_CARD,
                    pal.sidebar_solid,
                    pal,
                    panel_ease,
                );

                let resp = egui::Frame::NONE
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_min_size(pop_rect.size() - vec2(28.0, 28.0));
                        ui.set_max_size(pop_rect.size() - vec2(28.0, 28.0));
                        match active_panel {
                            OverlayPanel::None => {}
                            OverlayPanel::QuickSettings(tab) => {
                                self.render_quick_settings_popover(ctx, ui, pal, tab, panel_ease);
                            }
                        }
                    })
                    .response;
                hovered = resp.hovered()
                    || ctx
                        .pointer_hover_pos()
                        .is_some_and(|p| pop_rect.contains(p));
            });

        hovered
    }

    fn render_quick_settings_popover(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        pal: Palette,
        active_tab: QuickTab,
        panel_ease: f32,
    ) {
        let target_idx = match active_tab {
            QuickTab::Video => 0.0,
            QuickTab::Audio => 1.0,
            QuickTab::Subtitles => 2.0,
            QuickTab::Queue => 3.0,
        };
        let anim_idx =
            ctx.animate_value_with_time(egui::Id::unique("quick_tab_slide"), target_idx, 0.18);

        let seg_w = ui.available_width();
        let (seg_rect, _) = ui.allocate_exact_size(vec2(seg_w, 30.0), Sense::hover());
        ui.painter().rect_filled(
            seg_rect,
            CornerRadius::same(14),
            Color32::from_rgba_unmultiplied(255, 255, 255, 16),
        );

        let inner_seg = seg_rect.shrink(3.0);
        let tab_w = inner_seg.width() / 4.0;
        let pill_rect = Rect::from_min_size(
            pos2(inner_seg.left() + tab_w * anim_idx, inner_seg.top()),
            vec2(tab_w, inner_seg.height()),
        );
        ui.painter().rect_filled(
            pill_rect,
            CornerRadius::same(12),
            Color32::from_rgba_unmultiplied(255, 255, 255, 42),
        );

        for (i, (tab, label)) in [
            (QuickTab::Video, "Video"),
            (QuickTab::Audio, "Audio"),
            (QuickTab::Subtitles, "Subtitles"),
            (QuickTab::Queue, "Queue"),
        ]
        .into_iter()
        .enumerate()
        {
            let r = Rect::from_min_size(
                pos2(inner_seg.left() + tab_w * i as f32, inner_seg.top()),
                vec2(tab_w, inner_seg.height()),
            );
            let resp = ui
                .interact(r, egui::Id::unique(("quick_tab_btn", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let selected = active_tab == tab;
            let hover_t = ctx.animate_bool_with_time(
                egui::Id::unique(("quick_tab_hover", i)),
                resp.hovered() && !selected,
                0.12,
            );
            if hover_t > 0.02 {
                ui.painter().rect_filled(
                    r,
                    CornerRadius::same(12),
                    Color32::from_rgba_unmultiplied(255, 255, 255, (20.0 * hover_t) as u8),
                );
            }
            ui.painter().text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                label,
                FontId::proportional(11.5),
                if selected {
                    pal.text_primary
                } else {
                    lerp_color(pal.text_secondary, Color32::WHITE, hover_t * 0.75)
                },
            );
            if resp.clicked() {
                if tab != QuickTab::Queue {
                    self.last_quick_tab = tab;
                }
                let mode = OverlayPanel::QuickSettings(tab);
                self.panel = mode;
                self.last_panel = mode;
            }
        }

        ui.add_space(10.0);

        if self.state().has_file && active_tab != QuickTab::Queue {
            let preview_w = ui.available_width();
            let (preview_rect, _) = ui.allocate_exact_size(vec2(preview_w, 108.0), Sense::hover());
            if !self.low_effects {
                ui.painter().add(make_video_thumb_callback(
                    preview_rect,
                    10.0,
                    panel_ease,
                    Arc::clone(&self.surface),
                ));
            } else {
                ui.painter().rect_filled(
                    preview_rect,
                    CornerRadius::same(10),
                    Color32::from_rgb(16, 18, 24),
                );
            }
            ui.painter().rect_stroke(
                preview_rect,
                CornerRadius::same(10),
                Stroke::new(1.0, pal.border_subtle),
                egui::StrokeKind::Inside,
            );
            ui.add_space(10.0);
        }

        if active_tab == QuickTab::Queue {
            self.render_queue(ctx, ui, pal);
        } else {
            egui::ScrollArea::vertical()
                .id_salt("quick_settings_scroll")
                .max_height(ui.available_height())
                .show(ui, |ui| match active_tab {
                    QuickTab::Video => self.render_quick_video(ctx, ui, pal),
                    QuickTab::Audio => self.render_quick_audio(ui, pal),
                    QuickTab::Subtitles => self.render_quick_subtitles(ctx, ui, pal),
                    QuickTab::Queue => {}
                });
        }
    }

    fn render_queue(&mut self, ctx: &egui::Context, ui: &mut Ui, pal: Palette) {
        ui.horizontal(|ui| {
            if glass_pill_button(ui, "queue_add_files", "+ Add Files", false, pal, 25.0, 11.0)
                .clicked()
            {
                self.open_media_dialog(ctx, true);
            }
            if glass_pill_button(ui, "queue_add_folder", "Folder…", false, pal, 25.0, 11.0)
                .clicked()
            {
                self.open_folder_dialog(ctx, true);
            }
            if !self.playlist.items.is_empty()
                && glass_pill_button(ui, "queue_clear", "Clear", false, pal, 25.0, 11.0).clicked()
            {
                self.playlist.items.clear();
                self.playlist.current = None;
                self.return_to_welcome(ctx);
            }
        });
        ui.add_space(7.0);
        let total = self.playlist.items.len();
        let status_label = if total == 0 {
            "Queue is empty — add files, folders, or Shift+Drop".to_string()
        } else {
            format!("{total} item{}", if total == 1 { "" } else { "s" })
        };
        ui.label(RichText::new(status_label).size(10.5).color(pal.text_muted));
        ui.add_space(4.0);

        let mut action: Option<(usize, u8)> = None;
        egui::ScrollArea::vertical()
            .id_salt("queue_list_scroll")
            .max_height(ui.available_height())
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for index in 0..total {
                    let item = &self.playlist.items[index];
                    let is_current = self.playlist.current == Some(index);
                    let title = if is_current {
                        format!("▶ {}", item.title)
                    } else {
                        item.title.clone()
                    };
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 29.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if ui
                                .small_button("×")
                                .on_hover_text("Remove from queue")
                                .clicked()
                            {
                                action = Some((index, 3));
                            }
                            if ui
                                .add_enabled(index + 1 < total, egui::Button::new("↓").small())
                                .on_hover_text("Move down")
                                .clicked()
                            {
                                action = Some((index, 2));
                            }
                            if ui
                                .add_enabled(index > 0, egui::Button::new("↑").small())
                                .on_hover_text("Move up")
                                .clicked()
                            {
                                action = Some((index, 1));
                            }
                            let title_w = ui.available_width().max(60.0);
                            let play = ui
                                .add_sized(
                                    [title_w, 29.0],
                                    egui::Button::new(RichText::new(title).size(11.0).color(
                                        if is_current {
                                            pal.accent
                                        } else {
                                            pal.text_primary
                                        },
                                    ))
                                    .wrap_mode(egui::TextWrapMode::Truncate)
                                    .fill(if is_current {
                                        Color32::from_rgba_unmultiplied(255, 255, 255, 22)
                                    } else {
                                        Color32::TRANSPARENT
                                    }),
                                )
                                .on_hover_text(item.path.display().to_string());
                            if play.clicked() {
                                action = Some((index, 0));
                            }
                        },
                    );
                }
            });

        if let Some((index, kind)) = action {
            match kind {
                0 => {
                    self.pending_restore = None;
                    self.consecutive_load_errors = 0;
                    self.playlist.select(index);
                    self.load_playlist_current(ctx);
                    self.save_session();
                }
                1 if index > 0 => {
                    self.playlist.move_item(index, index - 1);
                    self.save_session();
                }
                2 if index + 1 < self.playlist.items.len() => {
                    self.playlist.move_item(index, index + 1);
                    self.save_session();
                }
                3 => {
                    let removing_current = self.playlist.current == Some(index);
                    self.playlist.remove(index);
                    if removing_current {
                        self.pending_restore = None;
                        self.consecutive_load_errors = 0;
                        if self.playlist.current_item().is_some() {
                            self.load_playlist_current(ctx);
                            self.save_session();
                        } else {
                            self.return_to_welcome(ctx);
                        }
                    } else {
                        self.save_session();
                    }
                }
                _ => {}
            }
        }
    }

    fn render_quick_video(&mut self, ctx: &egui::Context, ui: &mut Ui, pal: Palette) {
        let mut hwdec = self.state().hwdec_enabled;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Hardware Decode")
                    .size(12.5)
                    .color(pal.text_primary),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if toggle_switch(ui, "hwdec_switch", &mut hwdec, pal).changed()
                    && let Some(player) = self.player.as_mut()
                {
                    player.set_hwdec_enabled(hwdec);
                    player.refresh_stats();
                }
            });
        });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Float on Top")
                    .size(12.5)
                    .color(pal.text_primary),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut aot = self.always_on_top;
                if toggle_switch(ui, "aot_switch", &mut aot, pal).changed() {
                    self.toggle_always_on_top(ctx);
                }
            });
        });

        ui.add_space(8.0);
        ui.separator();
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Aspect Ratio")
                    .size(12.5)
                    .color(pal.text_primary),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let aspect_override = self.state().aspect_override.clone();
                let cur_label = ASPECT_PRESETS
                    .iter()
                    .find(|(v, _)| *v == aspect_override)
                    .map(|(_, l)| *l)
                    .unwrap_or("Auto");
                if glass_pill_button(
                    ui,
                    "quick_aspect_btn",
                    &format!("{cur_label}  ›"),
                    aspect_override != "-1",
                    pal,
                    22.0,
                    11.5,
                )
                .on_hover_text("Click to cycle Aspect Ratio (C)")
                .clicked()
                {
                    self.cycle_aspect_ratio();
                }
            });
        });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Speed").size(12.5).color(pal.text_primary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let cur_speed = self.state().speed;
                let speed_active = (cur_speed - 1.0).abs() > 0.01;
                let resp = glass_pill_button(
                    ui,
                    "quick_speed_btn",
                    &format!("{}  ›", format_speed(cur_speed)),
                    speed_active,
                    pal,
                    22.0,
                    11.5,
                )
                .on_hover_text("Click to cycle · Right-click to reset");
                if resp.clicked() {
                    self.cycle_speed();
                }
                if resp.secondary_clicked()
                    && let Some(player) = self.player.as_mut()
                {
                    player.set_speed(1.0);
                }
            });
        });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let cur_rot = self.state().video_rotate;
            let label = if cur_rot == 0 {
                "Rotate".to_string()
            } else {
                format!("Rotate ({cur_rot}°)")
            };
            ui.label(RichText::new(label).size(12.5).color(pal.text_primary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(
                    ui,
                    &self.icons,
                    IconKind::RotateCw,
                    24.0,
                    false,
                    pal.accent,
                    1.0,
                    "Rotate 90° CW",
                )
                .clicked()
                    && let Some(player) = self.player.as_mut()
                {
                    player.rotate_video(90);
                    let rot = player.state.video_rotate;
                    self.show_osd(format!("Rotate {rot}°"));
                }
                if icon_button(
                    ui,
                    &self.icons,
                    IconKind::RotateCcw,
                    24.0,
                    false,
                    pal.accent,
                    1.0,
                    "Rotate 90° CCW",
                )
                .clicked()
                    && let Some(player) = self.player.as_mut()
                {
                    player.rotate_video(-90);
                    let rot = player.state.video_rotate;
                    self.show_osd(format!("Rotate {rot}°"));
                }
            });
        });

        ui.add_space(8.0);
        ui.separator();
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            section_header(ui, pal, "EQUALIZER");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if glass_pill_button(ui, "eq_reset_btn", "Reset", false, pal, 20.0, 11.0).clicked()
                    && let Some(player) = self.player.as_mut()
                {
                    player.reset_video_eq();
                }
            });
        });
        ui.add_space(4.0);
        let (mut br, mut ct, mut sat, mut gm) = {
            let st = self.state();
            (st.brightness, st.contrast, st.saturation, st.gamma)
        };
        if eq_slider(ui, pal, "Brightness", &mut br)
            && let Some(player) = self.player.as_mut()
        {
            player.set_brightness(br.round());
        }
        if eq_slider(ui, pal, "Contrast", &mut ct)
            && let Some(player) = self.player.as_mut()
        {
            player.set_contrast(ct.round());
        }
        if eq_slider(ui, pal, "Saturation", &mut sat)
            && let Some(player) = self.player.as_mut()
        {
            player.set_saturation(sat.round());
        }
        if eq_slider(ui, pal, "Gamma", &mut gm)
            && let Some(player) = self.player.as_mut()
        {
            player.set_gamma(gm.round());
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Low-Effects (No Blur)")
                    .size(12.0)
                    .color(pal.text_secondary),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                toggle_switch(ui, "low_fx_switch", &mut self.low_effects, pal);
            });
        });
    }

    fn render_quick_audio(&mut self, ui: &mut Ui, pal: Palette) {
        section_header(ui, pal, "AUDIO DELAY");
        ui.add_space(4.0);
        let audio_delay = self.state().audio_delay;
        ui.horizontal(|ui| {
            if glass_pill_button(ui, "audio_delay_minus", "-0.1s", false, pal, 22.0, 11.2).clicked()
                && let Some(player) = self.player.as_mut()
            {
                player.set_audio_delay(audio_delay - 0.1);
            }
            ui.label(
                RichText::new(format!("{audio_delay:+.1}s"))
                    .size(12.0)
                    .monospace()
                    .color(pal.text_primary),
            );
            if glass_pill_button(ui, "audio_delay_plus", "+0.1s", false, pal, 22.0, 11.2).clicked()
                && let Some(player) = self.player.as_mut()
            {
                player.set_audio_delay(audio_delay + 0.1);
            }
            if glass_pill_button(ui, "audio_delay_reset", "Reset", false, pal, 22.0, 11.2).clicked()
                && let Some(player) = self.player.as_mut()
            {
                player.set_audio_delay(0.0);
            }
        });

        ui.add_space(10.0);
        section_header(ui, pal, "AUDIO TRACK");
        ui.add_space(4.0);
        let Some(player) = self.player.as_mut() else {
            ui.label(
                RichText::new("No media loaded")
                    .size(12.0)
                    .color(pal.text_muted),
            );
            return;
        };
        if !player.state.has_file {
            ui.label(
                RichText::new("No media loaded")
                    .size(12.0)
                    .color(pal.text_muted),
            );
            return;
        }
        let has_audio = player
            .state
            .tracks
            .iter()
            .any(|t| t.kind == TrackKind::Audio);
        if !has_audio {
            ui.label(
                RichText::new("No audio tracks")
                    .size(12.0)
                    .color(pal.text_muted),
            );
        } else {
            let any_audio = player
                .state
                .tracks
                .iter()
                .any(|t| t.kind == TrackKind::Audio && t.selected);
            let mut next_track: Option<Option<i64>> = None;
            if track_row(ui, pal, "Mute / No Audio", !any_audio).clicked() {
                next_track = Some(None);
            }
            for track in player
                .state
                .tracks
                .iter()
                .filter(|t| t.kind == TrackKind::Audio)
            {
                if track_row(ui, pal, &track.display_name(), track.selected).clicked() {
                    next_track = Some(Some(track.id));
                }
            }
            if let Some(choice) = next_track {
                player.set_audio_track(choice);
            }
        }
    }

    fn render_quick_subtitles(&mut self, ctx: &egui::Context, ui: &mut Ui, pal: Palette) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Show Subtitles (V)")
                    .size(12.5)
                    .color(pal.text_primary),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut sub_vis = self.state().sub_visibility;
                if toggle_switch(ui, "sub_vis_switch", &mut sub_vis, pal).changed()
                    && let Some(player) = self.player.as_mut()
                {
                    player.toggle_sub_visibility();
                }
            });
        });

        ui.add_space(8.0);
        section_header(ui, pal, "DELAY & SCALE");
        ui.add_space(4.0);
        let (sub_delay, sub_scale) = {
            let st = self.state();
            (st.sub_delay, st.sub_scale)
        };
        ui.horizontal(|ui| {
            if glass_pill_button(ui, "sub_delay_minus", "-0.1s", false, pal, 22.0, 11.2).clicked()
                && let Some(player) = self.player.as_mut()
            {
                player.set_sub_delay(sub_delay - 0.1);
            }
            ui.label(
                RichText::new(format!("{sub_delay:+.1}s"))
                    .size(12.0)
                    .monospace()
                    .color(pal.text_primary),
            );
            if glass_pill_button(ui, "sub_delay_plus", "+0.1s", false, pal, 22.0, 11.2).clicked()
                && let Some(player) = self.player.as_mut()
            {
                player.set_sub_delay(sub_delay + 0.1);
            }
            if glass_pill_button(ui, "sub_delay_zero", "0", false, pal, 22.0, 11.2).clicked()
                && let Some(player) = self.player.as_mut()
            {
                player.set_sub_delay(0.0);
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if glass_pill_button(ui, "sub_scale_minus", "-", false, pal, 22.0, 11.5).clicked()
                && let Some(player) = self.player.as_mut()
            {
                player.set_sub_scale(sub_scale - 0.1);
            }
            ui.label(
                RichText::new(format!("{sub_scale:.1}x"))
                    .size(12.0)
                    .monospace()
                    .color(pal.text_primary),
            );
            if glass_pill_button(ui, "sub_scale_plus", "+", false, pal, 22.0, 11.5).clicked()
                && let Some(player) = self.player.as_mut()
            {
                player.set_sub_scale(sub_scale + 0.1);
            }
            if glass_pill_button(ui, "sub_scale_reset", "1.0x", false, pal, 22.0, 11.2).clicked()
                && let Some(player) = self.player.as_mut()
            {
                player.set_sub_scale(1.0);
            }
        });

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            section_header(ui, pal, "TRACKS");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if glass_pill_button(ui, "sub_ext_btn", "+ External…", false, pal, 22.0, 11.2)
                    .clicked()
                {
                    self.open_sub_dialog(ctx);
                }
            });
        });
        ui.add_space(4.0);
        let Some(player) = self.player.as_mut() else {
            ui.label(
                RichText::new("No media loaded")
                    .size(12.0)
                    .color(pal.text_muted),
            );
            return;
        };
        if !player.state.has_file {
            ui.label(
                RichText::new("No media loaded")
                    .size(12.0)
                    .color(pal.text_muted),
            );
            return;
        }
        let sub_vis = player.state.sub_visibility;
        let any_sub = sub_vis
            && player
                .state
                .tracks
                .iter()
                .any(|t| t.kind == TrackKind::Sub && t.selected);
        let mut next_sub: Option<Option<i64>> = None;
        if track_row(ui, pal, "Off", !any_sub).clicked() {
            next_sub = Some(None);
        }
        for track in player
            .state
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Sub)
        {
            if track_row(ui, pal, &track.display_name(), track.selected && sub_vis).clicked() {
                next_sub = Some(Some(track.id));
            }
        }
        if let Some(choice) = next_sub {
            player.set_sub_track(choice);
        }
    }

    fn stats_hud_rect(canvas_rect: Rect, anim_t: f32) -> Rect {
        let slide_y = -8.0 * (1.0 - anim_t);
        Rect::from_min_size(
            pos2(
                canvas_rect.left() + 16.0,
                canvas_rect.top() + 88.0 + slide_y,
            ),
            vec2(278.0, 214.0),
        )
    }

    fn render_stats_hud(&self, ctx: &egui::Context, canvas_rect: Rect, pal: Palette, anim_t: f32) {
        if anim_t <= 0.01 {
            return;
        }
        let s = &self.state().stats;
        let info_rect = Self::stats_hud_rect(canvas_rect, anim_t);
        egui::Area::new(egui::Id::unique("iina_media_info"))
            .order(egui::Order::Foreground)
            .interactable(false)
            .fixed_pos(info_rect.min)
            .show(ctx, |ui| {
                ui.set_max_size(info_rect.size());
                ui.set_opacity(anim_t);
                self.paint_glass_surface(
                    ui.painter(),
                    info_rect,
                    14.0,
                    GLASS_TINT_CARD,
                    pal.osc_glass_solid,
                    pal,
                    anim_t,
                );
                egui::Frame::NONE
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        let hw = if s.hwdec_current.is_empty() || s.hwdec_current == "no" {
                            "Software"
                        } else {
                            &s.hwdec_current
                        };
                        egui::Grid::new("media_info_grid")
                            .num_columns(2)
                            .spacing([14.0, 4.0])
                            .show(ui, |ui| {
                                info_row(ui, pal, "Video", str_or_dash(&s.video_codec));
                                info_row(
                                    ui,
                                    pal,
                                    "Resolution",
                                    &if s.width > 0 && s.height > 0 {
                                        format!("{} × {}", s.width, s.height)
                                    } else {
                                        "—".to_string()
                                    },
                                );
                                info_row(
                                    ui,
                                    pal,
                                    "FPS",
                                    &if s.fps > 0.0 {
                                        format!("{:.2}", s.fps)
                                    } else {
                                        "—".to_string()
                                    },
                                );
                                info_row(
                                    ui,
                                    pal,
                                    "Bitrate",
                                    &if s.video_bitrate_kbps > 1.0 {
                                        format!("{:.0} kbps", s.video_bitrate_kbps)
                                    } else {
                                        "—".to_string()
                                    },
                                );
                                info_row(ui, pal, "Decoder", hw);
                                info_row(ui, pal, "Audio", str_or_dash(&s.audio_codec));
                                info_row(ui, pal, "Dropped", &s.dropped_frames.to_string());
                                info_row(ui, pal, "A/V Sync", &format!("{:+.1} ms", s.av_sync_ms));
                            });
                    });
            });
    }

    fn render_osd(&mut self, ctx: &egui::Context, canvas_rect: Rect, pal: Palette) -> bool {
        let active = match &self.osd {
            Some(osd) if Instant::now() < osd.expires_at => true,
            Some(_) => {
                self.osd = None;
                false
            }
            None => false,
        };
        let osd_anim = ctx.animate_bool_with_time(egui::Id::unique("iina_osd_vis"), active, 0.16);
        let osd_ease = ease_out_cubic(osd_anim);
        if osd_ease <= 0.01 || self.last_osd_text.is_empty() {
            return false;
        }

        let text = self.last_osd_text.clone();
        let approx_w = (text.chars().count() as f32 * 8.6 + 44.0).clamp(120.0, 440.0);
        let osd_size = vec2(approx_w, 34.0);
        let slide_y = 8.0 * (1.0 - osd_ease);
        let osd_rect = Rect::from_center_size(
            pos2(
                canvas_rect.center().x,
                canvas_rect.bottom() - 122.0 + slide_y,
            ),
            osd_size,
        );

        egui::Area::new(egui::Id::unique("iina_osd"))
            .order(egui::Order::Tooltip)
            .interactable(false)
            .fixed_pos(osd_rect.min)
            .show(ctx, |ui| {
                ui.set_max_size(osd_rect.size());
                ui.set_opacity(osd_ease);
                self.paint_glass_surface(
                    ui.painter(),
                    osd_rect,
                    17.0,
                    GLASS_TINT_PILL,
                    pal.osc_glass_solid,
                    pal,
                    osd_ease,
                );
                ui.allocate_ui_with_layout(
                    osd_rect.size(),
                    Layout::centered_and_justified(egui::Direction::LeftToRight),
                    |ui| {
                        ui.label(
                            RichText::new(text)
                                .size(13.0)
                                .strong()
                                .color(pal.text_primary),
                        );
                    },
                );
            });
        if active {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
        true
    }

    fn render_shortcuts_overlay(
        &mut self,
        ctx: &egui::Context,
        screen: Rect,
        pal: Palette,
        anim_t: f32,
    ) {
        if anim_t <= 0.01 {
            return;
        }
        egui::Area::new(egui::Id::unique("iina_shortcuts_backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (bg_rect, bg_resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(
                    bg_rect,
                    0.0,
                    Color32::from_rgba_unmultiplied(0, 0, 0, (150.0 * anim_t) as u8),
                );
                if self.show_shortcuts && bg_resp.clicked() {
                    self.show_shortcuts = false;
                }
            });

        let modal_w = (screen.width() - 40.0).min(636.0);
        let modal_h = (screen.height() - 48.0).min(472.0);
        let slide_y = 14.0 * (1.0 - anim_t);
        let modal_rect =
            Rect::from_center_size(screen.center() + vec2(0.0, slide_y), vec2(modal_w, modal_h));

        egui::Area::new(egui::Id::unique("iina_shortcuts_modal"))
            .order(egui::Order::Tooltip)
            .fixed_pos(modal_rect.min)
            .show(ctx, |ui| {
                ui.set_max_size(modal_rect.size());
                ui.set_opacity(anim_t);
                self.paint_glass_surface(
                    ui.painter(),
                    modal_rect,
                    18.0,
                    GLASS_TINT_CARD,
                    pal.surface_elevated,
                    pal,
                    anim_t,
                );
                egui::Frame::NONE
                    .inner_margin(Margin::same(22))
                    .show(ui, |ui| {
                        ui.set_min_size(vec2(modal_w - 44.0, modal_h - 44.0));
                        ui.set_max_size(vec2(modal_w - 44.0, modal_h - 44.0));
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Keyboard Shortcuts")
                                    .size(16.0)
                                    .strong()
                                    .color(pal.text_primary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if icon_button(
                                    ui,
                                    &self.icons,
                                    IconKind::Close,
                                    24.0,
                                    false,
                                    pal.accent,
                                    1.0,
                                    "Close (Esc)",
                                )
                                .clicked()
                                {
                                    self.show_shortcuts = false;
                                }
                                if glass_pill_button(
                                    ui,
                                    "shortcuts_copy_diag",
                                    "Copy Diagnostics",
                                    false,
                                    pal,
                                    22.0,
                                    10.8,
                                )
                                .on_hover_text("Copy local diagnostic log for troubleshooting")
                                .clicked()
                                {
                                    ctx.copy_text(diag::recent_report());
                                    self.show_osd("Diagnostics copied");
                                }
                            });
                        });
                        ui.add_space(10.0);
                        ui.separator();
                        ui.add_space(10.0);

                        egui::ScrollArea::vertical()
                            .max_height(ui.available_height())
                            .show(ui, |ui| {
                                ui.columns(2, |cols| {
                                    shortcut_group(
                                        &mut cols[0],
                                        pal,
                                        "PLAYBACK & SEEKING",
                                        &[
                                            ("Space / K", "Play / Pause"),
                                            ("Left / Right", "Seek ±5s (Shift ±1s, Ctrl ±30s)"),
                                            ("J / L", "Seek -10s / +10s"),
                                            ("0 – 9 / Home", "Jump to 0% – 90% / Start"),
                                            (", / .", "Step frame backward / forward"),
                                            ("[ / ]", "Speed ±0.25x (Shift ±0.1x)"),
                                            ("Backspace / \\", "Reset speed to 1.0x"),
                                            ("N / P", "Next / Previous in playlist"),
                                            ("R", "Cycle Loop (Off / All / One)"),
                                        ],
                                    );
                                    cols[0].add_space(12.0);
                                    shortcut_group(
                                        &mut cols[0],
                                        pal,
                                        "AUDIO & SUBTITLES",
                                        &[
                                            ("Up / Down", "Volume ±5% (or scroll wheel)"),
                                            ("M", "Mute / Unmute"),
                                            ("A / S", "Cycle Audio / Subtitle track"),
                                            ("V", "Toggle Subtitle visibility"),
                                            ("Z / X", "Sub delay ±0.1s (Shift+Z reset)"),
                                            ("- / =", "Audio delay ±0.1s (Shift+- reset)"),
                                            ("Ctrl+Shift+S", "Load external subtitle"),
                                        ],
                                    );

                                    shortcut_group(
                                        &mut cols[1],
                                        pal,
                                        "VIDEO & WINDOW",
                                        &[
                                            ("F / Enter / F11", "Toggle Fullscreen"),
                                            ("T / Ctrl+T", "Float on Top (Always on Top)"),
                                            ("C", "Cycle Aspect Ratio"),
                                            ("B", "Toggle Hardware Decoding"),
                                            ("Ctrl+R", "Reset Video Eq, Aspect, Speed & Rotate"),
                                            ("U", "Toggle Remaining Time (-MM:SS)"),
                                        ],
                                    );
                                    cols[1].add_space(12.0);
                                    shortcut_group(
                                        &mut cols[1],
                                        pal,
                                        "INTERFACE & FILES",
                                        &[
                                            ("D / Tab", "Toggle Quick Settings"),
                                            ("I", "Toggle Media Info HUD"),
                                            ("O / Ctrl+O", "Open File"),
                                            ("Ctrl+Shift+O", "Open Folder"),
                                            ("? / H", "Toggle Shortcuts Help"),
                                            ("Ctrl+Q / Ctrl+W", "Quit Window"),
                                        ],
                                    );
                                });
                            });
                    });
            });
    }
}

impl eframe::App for LwmpApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.panel_toggled_this_frame = false;
        self.stats_toggled_this_frame = false;
        let ctx = ui.ctx().clone();
        if !self.pending_initial_paths.is_empty() {
            if self.startup_frames >= 2 {
                let paths = std::mem::take(&mut self.pending_initial_paths);
                self.consecutive_load_errors = 0;
                if let Some(first) = self.playlist.replace_with(&paths).cloned() {
                    self.try_open_media(&ctx, &first.path, true);
                } else {
                    self.restore_welcome_window_size(&ctx);
                    self.playback_error = Some(format!(
                        "No supported readable media found in {} path(s).",
                        paths.len()
                    ));
                }
            } else {
                self.startup_frames += 1;
                ctx.request_repaint();
            }
        } else if self.startup_frames < 2 {
            self.startup_frames += 1;
            if self.startup_frames == 2
                && self.pending_restore.is_some()
                && let Some(item) = self.playlist.current_item().cloned()
            {
                self.try_open_media(&ctx, &item.path, true);
            } else if self.startup_frames < 2 {
                ctx.request_repaint();
            }
        }
        self.poll_dialog(&ctx);

        let events = self
            .player
            .as_mut()
            .map(MpvPlayer::poll_events)
            .unwrap_or_default();
        for ev in events {
            match ev {
                PlayerEvent::FileLoaded => {
                    self.consecutive_load_errors = 0;
                    self.playback_error = None;
                    if let Some(saved) = self.pending_restore.take()
                        && let Some(player) = self.player.as_mut()
                    {
                        player.set_volume(saved.volume);
                        player.set_muted(saved.muted);
                        player.set_speed(saved.speed);
                        if saved.position > 0.0 {
                            player.seek_absolute(saved.position);
                        }
                        player.set_paused(saved.paused);
                        if saved.paused {
                            self.pending_play_label =
                                Some(format!("Restored: {} (Paused)", self.current_title()));
                        }
                    }
                    if let Some(label) = self.pending_play_label.take() {
                        self.show_osd(label);
                    }
                    self.update_window_title(&ctx);
                }
                PlayerEvent::EndOfFile => {
                    self.play_next(&ctx, true);
                }
                PlayerEvent::Error(err) => {
                    self.handle_media_failure(&ctx, None, &err);
                }
            }
        }

        if self.show_stats_hud
            && self.state().has_file
            && self.last_stats_refresh.elapsed() >= Duration::from_millis(750)
        {
            if let Some(player) = self.player.as_mut() {
                player.refresh_stats();
            }
            self.last_stats_refresh = Instant::now();
        }

        if self.last_session_save.elapsed() >= Duration::from_secs(2) {
            self.save_session();
            self.last_session_save = Instant::now();
        }

        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if !dropped.is_empty() {
            self.handle_dropped_paths(&ctx, dropped);
        }

        let screen_rect = ctx.content_rect();
        let resizing = self.handle_window_resize_edges(&ctx, screen_rect);
        if !resizing {
            self.handle_shortcuts(&ctx);
        }

        let (pointer_moved, hovering_files, shift_held, scroll_y) = ctx.input(|i| {
            let moved = i.pointer.delta().length_sq() > 0.25 || i.pointer.any_pressed();
            let hovered_files = !i.raw.hovered_files.is_empty();
            let scroll = i.smooth_scroll_delta.y;
            (moved, hovered_files, i.modifiers.shift, scroll)
        });
        if pointer_moved || hovering_files {
            self.last_pointer_activity = Instant::now();
        }

        let pal = Palette::iina_dark(self.low_effects);

        let panel_open = self.panel != OverlayPanel::None;
        let panel_anim =
            ctx.animate_bool_with_time(egui::Id::unique("apple_popover_anim"), panel_open, 0.20);
        let panel_ease = ease_out_cubic(panel_anim);

        let (has_file, is_paused) = {
            let st = self.state();
            (st.has_file, st.paused)
        };
        let idle_elapsed = self.last_pointer_activity.elapsed();
        let hud_visible = !has_file
            || is_paused
            || panel_open
            || self.show_shortcuts
            || idle_elapsed < Duration::from_millis(2400);

        let hud_anim =
            ctx.animate_bool_with_time(egui::Id::unique("apple_hud_anim"), hud_visible, 0.22);
        let hud_ease = ease_out_cubic(hud_anim);

        if (hud_ease > 0.01 || self.pending_seek.is_some())
            && has_file
            && self.last_pos_refresh.elapsed() >= Duration::from_millis(120)
        {
            if let Some(player) = self.player.as_mut() {
                player.sync_position();
            }
            self.last_pos_refresh = Instant::now();
        }

        let shortcuts_anim = ctx.animate_bool_with_time(
            egui::Id::unique("iina_shortcuts_anim"),
            self.show_shortcuts,
            0.18,
        );
        let shortcuts_ease = ease_out_cubic(shortcuts_anim);

        let stats_open = self.show_stats_hud && has_file;
        let stats_anim =
            ctx.animate_bool_with_time(egui::Id::unique("iina_stats_anim"), stats_open, 0.18);
        let stats_ease = ease_out_cubic(stats_anim);

        let osd_active = self
            .osd
            .as_ref()
            .is_some_and(|o| Instant::now() < o.expires_at);
        let blur_needed = !self.low_effects
            && (hud_ease > 0.01
                || panel_ease > 0.01
                || stats_ease > 0.01
                || osd_active
                || shortcuts_ease > 0.01);
        if let Ok(mut guard) = self.surface.lock()
            && let Some(surf) = guard.as_mut()
        {
            surf.set_blur_needed(blur_needed);
        }

        let panel_open_before = self.panel != OverlayPanel::None;
        let stats_open_before = self.show_stats_hud && has_file;

        let central_resp = egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(if has_file {
                pal.bg_canvas
            } else {
                pal.bg_welcome
            }))
            .show(ui, |ui| {
                let canvas_rect = ui.available_rect_before_wrap();

                if has_file && self.init_error.is_none() {
                    ui.painter()
                        .add(make_paint_callback(canvas_rect, Arc::clone(&self.surface)));

                    if hud_ease > 0.01 {
                        let top_vignette =
                            Rect::from_min_size(canvas_rect.min, vec2(canvas_rect.width(), 96.0));
                        paint_vertical_gradient(
                            ui.painter(),
                            top_vignette,
                            Color32::from_rgba_unmultiplied(0, 0, 0, (120.0 * hud_ease) as u8),
                            Color32::TRANSPARENT,
                        );
                        let bot_vignette = Rect::from_min_size(
                            pos2(canvas_rect.left(), canvas_rect.bottom() - 128.0),
                            vec2(canvas_rect.width(), 128.0),
                        );
                        paint_vertical_gradient(
                            ui.painter(),
                            bot_vignette,
                            Color32::TRANSPARENT,
                            Color32::from_rgba_unmultiplied(0, 0, 0, (175.0 * hud_ease) as u8),
                        );
                    }

                    let interact = ui.interact(
                        canvas_rect,
                        egui::Id::unique("video_canvas_interact"),
                        Sense::click(),
                    );
                    let active_panel = if self.panel != OverlayPanel::None {
                        self.panel
                    } else {
                        self.last_panel
                    };
                    let (drag_rect, left_pill, right_pill) =
                        Self::top_capsules(canvas_rect, true, hud_ease);
                    let osc_rect = Self::bottom_capsule_rect(canvas_rect, hud_ease);

                    let over_hud = ctx.pointer_interact_pos().is_some_and(|p| {
                        let in_top = hud_ease > 0.05
                            && (drag_rect.contains(p)
                                || left_pill.contains(p)
                                || right_pill.contains(p)
                                || p.y <= canvas_rect.top() + 36.0
                                    && p.x <= canvas_rect.left() + 88.0);
                        let in_bottom = hud_ease > 0.05 && osc_rect.contains(p);
                        let in_pop = panel_ease > 0.05
                            && Self::popover_rect_for(canvas_rect, active_panel, panel_ease)
                                .contains(p);
                        let in_stats = stats_ease > 0.05
                            && Self::stats_hud_rect(canvas_rect, stats_ease).contains(p);
                        in_top || in_bottom || in_pop || in_stats
                    });
                    if interact.double_clicked() && !resizing && !over_hud {
                        self.toggle_fullscreen(&ctx);
                    } else if interact.clicked()
                        && !resizing
                        && !over_hud
                        && !panel_open_before
                        && !stats_open_before
                        && let Some(player) = self.player.as_mut()
                    {
                        player.toggle_pause();
                    }

                    if interact.hovered() && scroll_y.abs() > 1.0 && !ctx.egui_wants_pointer_input()
                    {
                        let v = (self.state().volume + (scroll_y as f64) * 0.15).clamp(0.0, 150.0);
                        if let Some(player) = self.player.as_mut() {
                            player.set_volume(v);
                        }
                        self.show_osd(format!("Volume {:.0}%", v));
                    }
                } else {
                    self.render_welcome_view(&ctx, ui, pal);
                }

                canvas_rect
            });

        let canvas_rect = central_resp.inner;

        let mut any_hud_hovered = false;
        let player_ui_mode = has_file && self.init_error.is_none();
        if !player_ui_mode || hud_ease > 0.01 {
            let top_hovered =
                self.render_top_overlay(&ctx, canvas_rect, pal, player_ui_mode, hud_ease);
            let bot_hovered = if player_ui_mode {
                self.render_bottom_controls(&ctx, canvas_rect, pal, hud_ease)
            } else {
                false
            };
            any_hud_hovered = top_hovered || bot_hovered;
        }

        if panel_ease > 0.01 && player_ui_mode {
            let pop_hovered = self.render_floating_panel(&ctx, canvas_rect, pal, panel_ease);
            any_hud_hovered |= pop_hovered;
        }

        if any_hud_hovered {
            self.last_pointer_activity = Instant::now();
        } else if player_ui_mode && !is_paused && !panel_open && !self.show_shortcuts {
            if hud_visible {
                let remaining = Duration::from_millis(2450).saturating_sub(idle_elapsed);
                ctx.request_repaint_after(remaining);
            } else if hud_ease <= 0.01 {
                ctx.set_cursor_icon(CursorIcon::None);
            }
        }

        if stats_ease > 0.01 && player_ui_mode {
            self.render_stats_hud(&ctx, canvas_rect, pal, stats_ease);
        }

        // Click anywhere outside an open panel to dismiss it (skipping drags started inside
        // or clicks on the toggle button itself).
        if player_ui_mode {
            let (outside_click, click_pos, press_origin) = ctx.input(|i| {
                (
                    i.pointer.primary_clicked() || i.pointer.secondary_clicked(),
                    i.pointer.interact_pos(),
                    i.pointer.press_origin(),
                )
            });
            let clicked_outside = |rect: Rect| {
                outside_click
                    && click_pos.is_some_and(|p| !rect.contains(p))
                    && press_origin.is_none_or(|orig| !rect.contains(orig))
            };
            if self.panel != OverlayPanel::None && !self.panel_toggled_this_frame {
                let pop_rect = Self::popover_rect_for(canvas_rect, self.panel, panel_ease.max(1.0));
                if clicked_outside(pop_rect) {
                    self.panel = OverlayPanel::None;
                }
            }
            if self.show_stats_hud && !self.stats_toggled_this_frame {
                let info_rect = Self::stats_hud_rect(canvas_rect, stats_ease.max(1.0));
                if clicked_outside(info_rect) {
                    self.show_stats_hud = false;
                }
            }
        }

        self.render_osd(&ctx, canvas_rect, pal);

        self.render_shortcuts_overlay(&ctx, screen_rect, pal, shortcuts_ease);

        if hovering_files {
            egui::Area::new(egui::Id::unique("iina_drop_overlay"))
                .order(egui::Order::Tooltip)
                .interactable(false)
                .fixed_pos(canvas_rect.min)
                .show(&ctx, |ui| {
                    let painter = ui.painter();
                    painter.rect_filled(
                        canvas_rect,
                        0.0,
                        Color32::from_rgba_unmultiplied(8, 12, 22, 165),
                    );
                    let inset = canvas_rect.shrink(18.0);
                    painter.rect_stroke(
                        inset,
                        CornerRadius::same(18),
                        Stroke::new(2.0, pal.accent),
                        egui::StrokeKind::Inside,
                    );
                    let pill = Rect::from_center_size(canvas_rect.center(), vec2(320.0, 56.0));
                    self.paint_glass_surface(
                        painter,
                        pill,
                        18.0,
                        GLASS_TINT_CARD,
                        pal.surface_elevated,
                        pal,
                        1.0,
                    );
                    let drop_msg = if shift_held && has_file {
                        "Drop to queue next"
                    } else {
                        "Drop video or subtitle to play now"
                    };
                    painter.text(
                        pill.center(),
                        egui::Align2::CENTER_CENTER,
                        drop_msg,
                        FontId::proportional(15.0),
                        pal.text_primary,
                    );
                });
        }

        if !self.is_fullscreen {
            ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("iina_window_outline"),
            ))
            .rect_stroke(
                screen_rect,
                CornerRadius::ZERO,
                Stroke::new(1.0, pal.border_subtle),
                egui::StrokeKind::Inside,
            );
        }
    }

    fn on_exit(&mut self, gl: Option<&glow::Context>) {
        self.save_session();
        if let Ok(mut guard) = self.surface.lock()
            && let Some(mut surf) = guard.take()
        {
            surf.destroy(gl);
        }
    }
}

fn welcome_action_row(
    ui: &mut Ui,
    icons: &IconSet,
    pal: Palette,
    icon: IconKind,
    label: &str,
    shortcut: &str,
) -> egui::Response {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 38.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let hover_t = ui.ctx().animate_bool_with_time(
            ui.scope_id().with(("welcome_row", label)),
            resp.hovered(),
            0.14,
        );
        let fill = if resp.is_pointer_button_down_on() {
            pal.accent_soft
        } else {
            lerp_color(
                Color32::from_rgba_unmultiplied(255, 255, 255, 12),
                Color32::from_rgba_unmultiplied(255, 255, 255, 32),
                hover_t,
            )
        };
        ui.painter().rect_filled(rect, CornerRadius::same(11), fill);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(11),
            Stroke::new(
                1.0,
                lerp_color(pal.border_subtle, pal.border_strong, hover_t),
            ),
            egui::StrokeKind::Inside,
        );

        let icon_rect =
            Rect::from_center_size(pos2(rect.left() + 19.0, rect.center().y), vec2(16.0, 16.0));
        icons.paint(
            ui.painter(),
            icon_rect,
            icon,
            lerp_color(pal.text_primary, pal.accent, hover_t),
        );

        ui.painter().text(
            pos2(rect.left() + 38.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.0),
            pal.text_primary,
        );

        ui.painter().text(
            pos2(rect.right() - 12.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            shortcut,
            FontId::monospace(11.0),
            pal.text_muted,
        );
    }
    resp
}

fn track_row(ui: &mut Ui, pal: Palette, label: &str, selected: bool) -> egui::Response {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let hover_t = ui.ctx().animate_bool_with_time(
            ui.scope_id().with(("track_row_hover", label)),
            resp.hovered(),
            0.12,
        );
        let fill = if selected {
            lerp_color(
                pal.accent_soft,
                Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), 82),
                hover_t,
            )
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, (28.0 * hover_t) as u8)
        };
        if fill.a() > 0 {
            ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
        }
        if selected {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(7),
                Stroke::new(1.0, with_alpha(pal.accent, 0.72 + 0.28 * hover_t)),
                egui::StrokeKind::Inside,
            );
        } else if hover_t > 0.02 {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(7),
                Stroke::new(
                    1.0,
                    Color32::from_rgba_unmultiplied(255, 255, 255, (38.0 * hover_t) as u8),
                ),
                egui::StrokeKind::Inside,
            );
        }
        let text_col = if selected {
            pal.text_primary
        } else {
            lerp_color(pal.text_secondary, Color32::WHITE, hover_t * 0.8)
        };
        let truncated = truncate_chars_cow(label, 30);
        ui.painter().text(
            pos2(rect.left() + 10.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            truncated.as_ref(),
            FontId::proportional(12.0),
            text_col,
        );
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn eq_slider(ui: &mut Ui, pal: Palette, label: &str, val: &mut f64) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.add_sized(
            vec2(72.0, 20.0),
            egui::Label::new(RichText::new(label).size(11.8).color(pal.text_secondary)),
        );
        if modern_slider(ui, label, val, -100.0, 100.0, pal) {
            changed = true;
        }
    });
    changed
}

fn section_header(ui: &mut Ui, pal: Palette, title: &str) {
    ui.label(
        RichText::new(title)
            .size(10.5)
            .strong()
            .color(pal.text_muted),
    );
}

fn info_row(ui: &mut Ui, pal: Palette, label: &str, value: &str) {
    ui.label(RichText::new(label).size(11.5).color(pal.text_secondary));
    ui.add(
        egui::Label::new(
            RichText::new(value)
                .size(11.5)
                .monospace()
                .color(pal.text_primary),
        )
        .truncate(),
    );
    ui.end_row();
}

fn shortcut_group(ui: &mut Ui, pal: Palette, title: &str, rows: &[(&str, &str)]) {
    section_header(ui, pal, title);
    ui.add_space(6.0);
    for &(key, desc) in rows {
        ui.horizontal(|ui| {
            egui::Frame::NONE
                .fill(pal.control_fill)
                .stroke(Stroke::new(1.0, pal.border_subtle))
                .corner_radius(CornerRadius::same(5))
                .inner_margin(Margin::symmetric(6, 2))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(key)
                            .size(11.0)
                            .monospace()
                            .color(pal.text_primary),
                    );
                });
            ui.label(RichText::new(desc).size(11.5).color(pal.text_secondary));
        });
        ui.add_space(2.0);
    }
}

fn aspect_button_label(ratio: &str, wide: bool) -> &'static str {
    if wide {
        match ratio {
            "16:9" => "Aspect: 16:9",
            "16:10" => "Aspect: 16:10",
            "4:3" => "Aspect: 4:3",
            "21:9" => "Aspect: 21:9",
            _ => "Aspect: Auto",
        }
    } else {
        match ratio {
            "16:9" => "AR: 16:9",
            "16:10" => "AR: 16:10",
            "4:3" => "AR: 4:3",
            "21:9" => "AR: 21:9",
            _ => "AR: Auto",
        }
    }
}

fn truncate_chars_cow(s: &str, max_chars: usize) -> Cow<'_, str> {
    if let Some((byte_idx, _)) = s.char_indices().nth(max_chars) {
        let mut out = String::with_capacity(byte_idx + 3);
        out.push_str(&s[..byte_idx]);
        out.push('…');
        Cow::Owned(out)
    } else {
        Cow::Borrowed(s)
    }
}

fn str_or_dash(s: &str) -> &str {
    if s.trim().is_empty() { "—" } else { s }
}

fn format_speed(speed: f64) -> String {
    let rounded = (speed * 100.0).round() / 100.0;
    if ((rounded * 10.0) - (rounded * 10.0).round()).abs() < 0.05 {
        format!("{rounded:.1}x")
    } else {
        format!("{rounded:.2}x")
    }
}

#[cfg(test)]
mod tests {
    use super::format_speed;

    #[test]
    fn speed_formatting_is_compact() {
        assert_eq!(format_speed(1.0), "1.0x");
        assert_eq!(format_speed(1.25), "1.25x");
        assert_eq!(format_speed(1.5), "1.5x");
        assert_eq!(format_speed(2.0), "2.0x");
    }
}
