pub mod ffi;

use core::ffi::{CStr, c_char, c_void};
use std::ffi::CString;
use std::path::Path;
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use raw_window_handle::RawDisplayHandle;

use crate::diag;
use crate::mpv::ffi::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackKind {
    Video,
    Audio,
    Sub,
}

#[derive(Debug, Clone)]
pub struct TrackInfo {
    pub id: i64,
    pub kind: TrackKind,
    pub title: Option<String>,
    pub lang: Option<String>,
    pub codec: Option<String>,
    pub selected: bool,
    pub external: bool,
}

impl TrackInfo {
    pub fn display_name(&self) -> String {
        let mut out = String::with_capacity(32);
        if let Some(title) = &self.title {
            let trimmed = title.trim();
            if !trimmed.is_empty() {
                out.push_str(trimmed);
            }
        }
        if let Some(lang) = &self.lang {
            let trimmed = lang.trim();
            if !trimmed.is_empty() {
                if !out.is_empty() {
                    out.push_str(" [");
                    for ch in trimmed.chars() {
                        for uc in ch.to_uppercase() {
                            out.push(uc);
                        }
                    }
                    out.push(']');
                } else {
                    for ch in trimmed.chars() {
                        for uc in ch.to_uppercase() {
                            out.push(uc);
                        }
                    }
                }
            }
        }
        if let Some(codec) = &self.codec {
            let trimmed = codec.trim();
            if !trimmed.is_empty() {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push('(');
                out.push_str(trimmed);
                out.push(')');
            }
        }
        if self.external {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str("[Ext]");
        }
        if out.is_empty() {
            format!("Track #{}", self.id)
        } else {
            out
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MediaStats {
    pub media_title: String,
    pub video_codec: String,
    pub audio_codec: String,
    pub hwdec_current: String,
    pub width: i64,
    pub height: i64,
    pub fps: f64,
    pub video_bitrate_kbps: f64,
    pub dropped_frames: i64,
    pub av_sync_ms: f64,
}

#[derive(Debug, Clone)]
pub struct PlaybackState {
    pub has_file: bool,
    pub paused: bool,
    pub position: f64,
    pub duration: f64,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub sub_delay: f64,
    pub audio_delay: f64,
    pub sub_scale: f64,
    pub sub_visibility: bool,
    pub hwdec_enabled: bool,
    pub aspect_override: String,
    pub video_rotate: i64,
    pub brightness: f64,
    pub contrast: f64,
    pub saturation: f64,
    pub gamma: f64,
    pub eof_reached: bool,
    pub tracks: Vec<TrackInfo>,
    pub stats: MediaStats,
}

impl Default for PlaybackState {
    fn default() -> Self {
        Self {
            has_file: false,
            paused: true,
            position: 0.0,
            duration: 0.0,
            volume: 100.0,
            muted: false,
            speed: 1.0,
            sub_delay: 0.0,
            audio_delay: 0.0,
            sub_scale: 1.0,
            sub_visibility: true,
            hwdec_enabled: true,
            aspect_override: "-1".to_string(),
            video_rotate: 0,
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            gamma: 0.0,
            eof_reached: false,
            tracks: Vec::new(),
            stats: MediaStats::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum PlayerEvent {
    FileLoaded,
    EndOfFile,
    Error(String),
}

// Property userdata tags
const PROP_PAUSE: u64 = 1;
const PROP_TIME_POS: u64 = 2;
const PROP_DURATION: u64 = 3;
const PROP_VOLUME: u64 = 4;
const PROP_MUTE: u64 = 5;
const PROP_SPEED: u64 = 6;
const PROP_MEDIA_TITLE: u64 = 7;
const PROP_EOF_REACHED: u64 = 8;
const PROP_TRACK_LIST: u64 = 9;
const PROP_SUB_DELAY: u64 = 10;
const PROP_AUDIO_DELAY: u64 = 11;
const PROP_SUB_VIS: u64 = 12;

struct WakeupCtx {
    egui_ctx: egui::Context,
}

unsafe extern "C" fn on_mpv_wakeup(ctx: *mut c_void) {
    if ctx.is_null() {
        return;
    }
    let ctx = unsafe { &*(ctx as *const WakeupCtx) };
    ctx.egui_ctx.request_repaint();
}

pub struct MpvPlayer {
    handle: *mut mpv_handle,
    _wakeup_ctx: Box<WakeupCtx>,
    pub state: PlaybackState,
    eof_notified_for_file: bool,
}

impl MpvPlayer {
    pub fn new(egui_ctx: egui::Context) -> Result<Self, String> {
        let handle = unsafe { mpv_create() };
        if handle.is_null() {
            return Err("mpv_create() returned null".to_string());
        }

        // Core options required before mpv_initialize
        let pre_opts: &[(&CStr, &CStr)] = &[
            (c"vo", c"libmpv"),
            (c"hwdec", c"auto-safe"),
            (c"vd-lavc-threads", c"0"),
            (c"load-scripts", c"no"),
            (c"ytdl", c"no"),
            (c"keep-open", c"yes"),
            (c"idle", c"yes"),
            (c"video-timing-offset", c"0"),
            // Keep memory footprint disciplined on older systems; auto-cache streams only so local seeks are instant
            (c"demuxer-max-bytes", c"64MiB"),
            (c"demuxer-max-back-bytes", c"16MiB"),
            (c"cache", c"auto"),
            (c"hr-seek", c"no"),
            // Respect ICC / clean sRGB output on OpenGL
            (c"icc-profile-auto", c"no"),
            (c"input-default-bindings", c"no"),
            (c"input-vo-keyboard", c"no"),
            (c"osc", c"no"),
            (c"osd-level", c"0"),
            (c"sub-auto", c"fuzzy"),
        ];

        for &(k, v) in pre_opts {
            if let Err(err) = set_option_cstr(handle, k, v) {
                unsafe { mpv_terminate_destroy(handle) };
                return Err(format!(
                    "libmpv option '{}' failed: {err}",
                    k.to_string_lossy()
                ));
            }
        }

        // Builtin-script toggles added in newer libmpv versions (0.38–0.40+);
        // older distro packages (e.g. libmpv 0.37 on Ubuntu 24.04) do not define all of them.
        let optional_pre_opts: &[(&CStr, &CStr)] = &[
            (c"load-auto-profiles", c"no"),
            (c"load-commands", c"no"),
            (c"load-console", c"no"),
            (c"load-context-menu", c"no"),
            (c"load-positioning", c"no"),
            (c"load-select", c"no"),
            (c"load-stats-overlay", c"no"),
        ];

        for &(k, v) in optional_pre_opts {
            if let Err(err) = set_option_cstr(handle, k, v)
                && err != "option not found"
            {
                diag::log(
                    "WARN",
                    &format!(
                        "Optional libmpv option '{}' failed: {err}",
                        k.to_string_lossy()
                    ),
                );
            }
        }
        if std::env::var_os("LWMP_MPV_LOG").is_some() {
            let _ = set_option_cstr(handle, c"terminal", c"yes");
            let _ = set_option_cstr(
                handle,
                c"msg-level",
                c"all=warn,vd=v,vo/libmpv=v,cplayer=info",
            );
        }

        let init_rc = unsafe { mpv_initialize(handle) };
        if init_rc < 0 {
            unsafe { mpv_terminate_destroy(handle) };
            return Err(format!("mpv_initialize failed: {}", mpv_error(init_rc)));
        }

        let wakeup_ctx = Box::new(WakeupCtx { egui_ctx });
        let wakeup_ptr = (&*wakeup_ctx as *const WakeupCtx) as *mut c_void;
        unsafe {
            mpv_set_wakeup_callback(handle, Some(on_mpv_wakeup), wakeup_ptr);
        }

        let player = Self {
            handle,
            _wakeup_ctx: wakeup_ctx,
            state: PlaybackState::default(),
            eof_notified_for_file: false,
        };

        if let Some(ver) = player.get_property_string(c"mpv-version") {
            diag::set_mpv_version(&ver);
        }

        player.observe_all();
        player.apply_high_quality_defaults();

        Ok(player)
    }

    pub fn create_renderer(
        &self,
        egui_ctx: egui::Context,
        get_proc_address: Arc<dyn Fn(&CStr) -> *const c_void + Send + Sync>,
        raw_display: Option<RawDisplayHandle>,
    ) -> Result<MpvRenderer, String> {
        MpvRenderer::new(self.handle, egui_ctx, get_proc_address, raw_display)
    }

    fn observe_all(&self) {
        self.observe(c"pause", PROP_PAUSE, MPV_FORMAT_FLAG);
        self.observe(c"duration", PROP_DURATION, MPV_FORMAT_DOUBLE);
        self.observe(c"volume", PROP_VOLUME, MPV_FORMAT_DOUBLE);
        self.observe(c"mute", PROP_MUTE, MPV_FORMAT_FLAG);
        self.observe(c"speed", PROP_SPEED, MPV_FORMAT_DOUBLE);
        self.observe(c"media-title", PROP_MEDIA_TITLE, MPV_FORMAT_STRING);
        self.observe(c"eof-reached", PROP_EOF_REACHED, MPV_FORMAT_FLAG);
        self.observe(c"track-list", PROP_TRACK_LIST, MPV_FORMAT_NONE);
        self.observe(c"sub-delay", PROP_SUB_DELAY, MPV_FORMAT_DOUBLE);
        self.observe(c"audio-delay", PROP_AUDIO_DELAY, MPV_FORMAT_DOUBLE);
        self.observe(c"sub-visibility", PROP_SUB_VIS, MPV_FORMAT_FLAG);
    }

    pub fn sync_position(&mut self) {
        if self.state.has_file
            && let Some(pos) = self.get_property_double(c"time-pos")
        {
            self.state.position = pos.max(0.0);
        }
    }

    fn observe(&self, name: &CStr, userdata: u64, fmt: mpv_format) {
        unsafe {
            mpv_observe_property(self.handle, userdata, name.as_ptr(), fmt);
        }
    }

    fn apply_high_quality_defaults(&self) {
        let opts: &[(&CStr, &CStr)] = &[
            (c"scale", c"spline36"),
            (c"cscale", c"bilinear"),
            (c"dscale", c"mitchell"),
            (c"deband", c"no"),
            (c"correct-downscaling", c"yes"),
            (c"sigmoid-upscaling", c"no"),
            (c"dither-depth", c"auto"),
            (c"framedrop", c"vo"),
            (c"tone-mapping", c"bt.2390"),
        ];
        for &(k, v) in opts {
            let _ = self.set_property_cstr(k, v);
        }
    }

    pub fn set_hwdec_enabled(&mut self, enabled: bool) {
        self.state.hwdec_enabled = enabled;
        let mode = if enabled { c"auto-safe" } else { c"no" };
        let _ = self.set_property_cstr(c"hwdec", mode);
        diag::log(
            "INFO",
            if enabled {
                "Hardware decoding set to auto-safe"
            } else {
                "Hardware decoding disabled (software fallback)"
            },
        );
    }

    pub fn load_file(&mut self, path: &Path) -> Result<(), String> {
        let Some(s) = path.to_str() else {
            return Err(format!("Invalid UTF-8 path: {}", path.display()));
        };
        let meta = std::fs::metadata(path)
            .map_err(|e| format!("Cannot access '{}': {e}", path.display()))?;
        if !meta.is_file() {
            return Err(format!("Not a readable media file: {}", path.display()));
        }
        std::fs::File::open(path).map_err(|e| format!("Cannot open '{}': {e}", path.display()))?;
        self.load_target(s)
    }

    pub fn load_target(&mut self, target: &str) -> Result<(), String> {
        let ctarget = CString::new(target).map_err(|e| format!("Invalid file path: {e}"))?;
        self.eof_notified_for_file = false;
        self.state.eof_reached = false;
        self.state.position = 0.0;
        self.state.duration = 0.0;
        self.state.tracks.clear();
        self.state.stats = MediaStats::default();
        let _ = self.set_property_cstr(c"vid", c"auto");
        let _ = self.set_property_cstr(c"aid", c"auto");
        self.command_async_cstr(&[c"loadfile", &ctarget, c"replace"])?;
        self.state.has_file = true;
        let _ = self.set_property_flag(c"pause", false);
        diag::log("INFO", &format!("Loading media: {target}"));
        Ok(())
    }

    pub fn stop(&mut self) {
        self.state.has_file = false;
        self.state.paused = true;
        self.state.position = 0.0;
        self.state.duration = 0.0;
        self.state.tracks.clear();
        self.state.stats = MediaStats::default();
        let _ = self.command_async_cstr(&[c"stop"]);
    }

    pub fn toggle_pause(&mut self) {
        if !self.state.has_file {
            return;
        }
        if self.state.eof_reached {
            self.seek_absolute(0.0);
            let _ = self.set_property_flag(c"pause", false);
            self.state.eof_reached = false;
            self.eof_notified_for_file = false;
            return;
        }
        let next = !self.state.paused;
        let _ = self.set_property_flag(c"pause", next);
    }

    pub fn set_paused(&mut self, paused: bool) {
        let _ = self.set_property_flag(c"pause", paused);
    }

    pub fn seek_absolute(&mut self, seconds: f64) {
        let clamped = seconds.max(0.0);
        let arg = format!("{clamped:.3}");
        if let Ok(carg) = CString::new(arg) {
            let _ = self.command_async_cstr(&[c"seek", &carg, c"absolute+keyframes"]);
        }
        self.state.position = clamped;
        if clamped < (self.state.duration - 0.5).max(0.0) {
            self.eof_notified_for_file = false;
            self.state.eof_reached = false;
        }
    }

    pub fn seek_relative(&mut self, delta: f64) {
        let arg = format!("{delta:.3}");
        if let Ok(carg) = CString::new(arg) {
            let _ = self.command_async_cstr(&[c"seek", &carg, c"relative+keyframes"]);
        }
    }

    pub fn set_volume(&mut self, volume: f64) {
        let v = volume.clamp(0.0, 150.0);
        self.state.volume = v;
        let _ = self.set_property_double(c"volume", v);
    }

    pub fn toggle_mute(&mut self) {
        let next = !self.state.muted;
        self.state.muted = next;
        let _ = self.set_property_flag(c"mute", next);
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.state.muted = muted;
        let _ = self.set_property_flag(c"mute", muted);
    }

    pub fn set_speed(&mut self, speed: f64) {
        let s = speed.clamp(0.25, 4.0);
        self.state.speed = s;
        let _ = self.set_property_double(c"speed", s);
    }

    pub fn set_audio_track(&mut self, id: Option<i64>) {
        match id {
            Some(tid) => {
                let _ = self.set_property_int64(c"aid", tid);
            }
            None => {
                let _ = self.set_property_cstr(c"aid", c"no");
            }
        }
        self.refresh_tracks();
    }

    pub fn set_sub_track(&mut self, id: Option<i64>) {
        match id {
            Some(tid) => {
                self.state.sub_visibility = true;
                let _ = self.set_property_flag(c"sub-visibility", true);
                let _ = self.set_property_int64(c"sid", tid);
            }
            None => {
                let _ = self.set_property_cstr(c"sid", c"no");
            }
        }
        self.refresh_tracks();
    }

    pub fn add_external_sub(&mut self, path: &Path) -> Result<(), String> {
        let s = path
            .to_str()
            .ok_or_else(|| format!("Subtitle path is not valid UTF-8: {}", path.display()))?;
        let metadata = std::fs::metadata(path)
            .map_err(|e| format!("Cannot access subtitle '{}': {e}", path.display()))?;
        if !metadata.is_file() {
            return Err(format!("Not a subtitle file: {}", path.display()));
        }
        std::fs::File::open(path)
            .map_err(|e| format!("Cannot open subtitle '{}': {e}", path.display()))?;
        let cs = CString::new(s).map_err(|e| format!("Invalid subtitle path: {e}"))?;
        self.command_async_cstr(&[c"sub-add", &cs, c"select"])
    }

    pub fn cycle_sub_track(&mut self) -> String {
        let mut first_id: Option<i64> = None;
        let mut first_name: Option<String> = None;
        let mut next_after_sel: Option<(i64, String)> = None;
        let mut seen_selected = false;

        if self.state.sub_visibility {
            for t in self
                .state
                .tracks
                .iter()
                .filter(|t| t.kind == TrackKind::Sub)
            {
                if first_id.is_none() {
                    first_id = Some(t.id);
                    first_name = Some(t.display_name());
                }
                if seen_selected {
                    next_after_sel = Some((t.id, t.display_name()));
                    break;
                }
                if t.selected {
                    seen_selected = true;
                }
            }
        } else if let Some(t) = self.state.tracks.iter().find(|t| t.kind == TrackKind::Sub) {
            first_id = Some(t.id);
            first_name = Some(t.display_name());
        }

        let Some(fid) = first_id else {
            return "Subtitles: No Tracks".to_string();
        };

        if let Some((nid, name)) = next_after_sel {
            self.set_sub_track(Some(nid));
            format!("Subtitles: {name}")
        } else if seen_selected {
            self.set_sub_track(None);
            "Subtitles: Off".to_string()
        } else {
            self.set_sub_track(Some(fid));
            format!("Subtitles: {}", first_name.unwrap_or_default())
        }
    }

    pub fn cycle_audio_track(&mut self) -> String {
        let mut first_id: Option<i64> = None;
        let mut first_name: Option<String> = None;
        let mut next_after_sel: Option<(i64, String)> = None;
        let mut seen_selected = false;

        for t in self
            .state
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Audio)
        {
            if first_id.is_none() {
                first_id = Some(t.id);
                first_name = Some(t.display_name());
            }
            if seen_selected {
                next_after_sel = Some((t.id, t.display_name()));
                break;
            }
            if t.selected {
                seen_selected = true;
            }
        }

        let Some(fid) = first_id else {
            return "Audio: No Tracks".to_string();
        };

        let (chosen_id, name) = if let Some((nid, name)) = next_after_sel {
            (Some(nid), Some(name))
        } else if seen_selected {
            (None, None)
        } else {
            (Some(fid), first_name)
        };

        self.set_audio_track(chosen_id);
        match name {
            Some(label) if self.state.muted => format!("Audio: {label} (Muted)"),
            Some(label) => format!("Audio: {label}"),
            None => "Audio: Muted (Off)".to_string(),
        }
    }

    pub fn set_sub_delay(&mut self, delay: f64) {
        self.state.sub_delay = delay;
        let _ = self.set_property_double(c"sub-delay", delay);
    }

    pub fn set_audio_delay(&mut self, delay: f64) {
        self.state.audio_delay = delay;
        let _ = self.set_property_double(c"audio-delay", delay);
    }

    pub fn set_aspect_override(&mut self, ratio: &str) {
        self.state.aspect_override = ratio.to_string();
        let _ = self.set_property_string(c"video-aspect-override", ratio);
    }

    pub fn set_video_rotate(&mut self, deg: i64) {
        let clamped = deg.rem_euclid(360);
        self.state.video_rotate = clamped;
        let _ = self.set_property_int64(c"video-rotate", clamped);
    }

    pub fn rotate_video(&mut self, delta_deg: i64) {
        self.set_video_rotate(self.state.video_rotate + delta_deg);
    }

    pub fn toggle_sub_visibility(&mut self) {
        let next = !self.state.sub_visibility;
        self.state.sub_visibility = next;
        let _ = self.set_property_flag(c"sub-visibility", next);
    }

    pub fn set_sub_scale(&mut self, scale: f64) {
        let s = scale.clamp(0.3, 3.0);
        self.state.sub_scale = s;
        let _ = self.set_property_double(c"sub-scale", s);
    }

    pub fn set_brightness(&mut self, value: f64) {
        let v = value.clamp(-100.0, 100.0);
        self.state.brightness = v;
        let _ = self.set_property_double(c"brightness", v);
    }

    pub fn set_contrast(&mut self, value: f64) {
        let v = value.clamp(-100.0, 100.0);
        self.state.contrast = v;
        let _ = self.set_property_double(c"contrast", v);
    }

    pub fn set_saturation(&mut self, value: f64) {
        let v = value.clamp(-100.0, 100.0);
        self.state.saturation = v;
        let _ = self.set_property_double(c"saturation", v);
    }

    pub fn set_gamma(&mut self, value: f64) {
        let v = value.clamp(-100.0, 100.0);
        self.state.gamma = v;
        let _ = self.set_property_double(c"gamma", v);
    }

    pub fn reset_video_eq(&mut self) {
        self.set_brightness(0.0);
        self.set_contrast(0.0);
        self.set_saturation(0.0);
        self.set_gamma(0.0);
    }

    pub fn step_frame(&mut self, forward: bool) {
        if forward {
            let _ = self.command_async_cstr(&[c"frame-step"]);
        } else {
            let _ = self.command_async_cstr(&[c"frame-back-step"]);
        }
    }

    pub fn poll_events(&mut self) -> Vec<PlayerEvent> {
        let mut out = Vec::new();
        loop {
            let ev_ptr = unsafe { mpv_wait_event(self.handle, 0.0) };
            if ev_ptr.is_null() {
                break;
            }
            let ev = unsafe { &*ev_ptr };
            if ev.event_id == MPV_EVENT_NONE {
                break;
            }

            match ev.event_id {
                MPV_EVENT_START_FILE => {
                    self.eof_notified_for_file = false;
                    self.state.eof_reached = false;
                    self.state.has_file = true;
                }
                MPV_EVENT_FILE_LOADED => {
                    self.state.has_file = true;
                    self.refresh_tracks();
                    self.refresh_stats();
                    diag::log(
                        "INFO",
                        &format!(
                            "File loaded: video={} ({}x{}), audio={}, hwdec={}",
                            if self.state.stats.video_codec.is_empty() {
                                "none"
                            } else {
                                &self.state.stats.video_codec
                            },
                            self.state.stats.width,
                            self.state.stats.height,
                            if self.state.stats.audio_codec.is_empty() {
                                "none"
                            } else {
                                &self.state.stats.audio_codec
                            },
                            if self.state.stats.hwdec_current.is_empty() {
                                "no"
                            } else {
                                &self.state.stats.hwdec_current
                            }
                        ),
                    );
                    out.push(PlayerEvent::FileLoaded);
                }
                MPV_EVENT_VIDEO_RECONFIG | MPV_EVENT_AUDIO_RECONFIG => {
                    self.refresh_stats();
                }
                MPV_EVENT_END_FILE => {
                    if !ev.data.is_null() {
                        let end = unsafe { &*(ev.data as *const mpv_event_end_file) };
                        if end.reason == MPV_END_FILE_REASON_ERROR {
                            let err = mpv_error(end.error);
                            diag::log("ERROR", &format!("libmpv end-file error: {err}"));
                            self.state.has_file = false;
                            self.state.paused = true;
                            out.push(PlayerEvent::Error(err));
                        } else if end.reason == MPV_END_FILE_REASON_EOF
                            && !self.eof_notified_for_file
                        {
                            self.eof_notified_for_file = true;
                            out.push(PlayerEvent::EndOfFile);
                        }
                    }
                }
                MPV_EVENT_PROPERTY_CHANGE if !ev.data.is_null() => {
                    let prop = unsafe { &*(ev.data as *const mpv_event_property) };
                    self.handle_property_change(ev.reply_userdata, prop, &mut out);
                }
                _ => {}
            }
        }
        out
    }

    fn handle_property_change(
        &mut self,
        userdata: u64,
        prop: &mpv_event_property,
        out: &mut Vec<PlayerEvent>,
    ) {
        match userdata {
            PROP_PAUSE if prop.format == MPV_FORMAT_FLAG && !prop.data.is_null() => {
                self.state.paused = unsafe { *(prop.data as *const i32) != 0 };
            }
            PROP_TIME_POS if prop.format == MPV_FORMAT_DOUBLE && !prop.data.is_null() => {
                self.state.position = unsafe { *(prop.data as *const f64) }.max(0.0);
            }
            PROP_DURATION if prop.format == MPV_FORMAT_DOUBLE && !prop.data.is_null() => {
                self.state.duration = unsafe { *(prop.data as *const f64) }.max(0.0);
            }
            PROP_VOLUME if prop.format == MPV_FORMAT_DOUBLE && !prop.data.is_null() => {
                self.state.volume = unsafe { *(prop.data as *const f64) };
            }
            PROP_MUTE if prop.format == MPV_FORMAT_FLAG && !prop.data.is_null() => {
                self.state.muted = unsafe { *(prop.data as *const i32) != 0 };
            }
            PROP_SPEED if prop.format == MPV_FORMAT_DOUBLE && !prop.data.is_null() => {
                self.state.speed = unsafe { *(prop.data as *const f64) };
            }
            PROP_SUB_DELAY if prop.format == MPV_FORMAT_DOUBLE && !prop.data.is_null() => {
                self.state.sub_delay = unsafe { *(prop.data as *const f64) };
            }
            PROP_AUDIO_DELAY if prop.format == MPV_FORMAT_DOUBLE && !prop.data.is_null() => {
                self.state.audio_delay = unsafe { *(prop.data as *const f64) };
            }
            PROP_SUB_VIS if prop.format == MPV_FORMAT_FLAG && !prop.data.is_null() => {
                self.state.sub_visibility = unsafe { *(prop.data as *const i32) != 0 };
            }
            PROP_MEDIA_TITLE if prop.format == MPV_FORMAT_STRING && !prop.data.is_null() => {
                let ptr = unsafe { *(prop.data as *const *const c_char) };
                if !ptr.is_null() {
                    self.state.stats.media_title = unsafe { CStr::from_ptr(ptr) }
                        .to_string_lossy()
                        .into_owned();
                }
            }
            PROP_EOF_REACHED if prop.format == MPV_FORMAT_FLAG && !prop.data.is_null() => {
                let reached = unsafe { *(prop.data as *const i32) != 0 };
                self.state.eof_reached = reached;
                if reached && !self.eof_notified_for_file && self.state.has_file {
                    self.eof_notified_for_file = true;
                    out.push(PlayerEvent::EndOfFile);
                }
            }
            PROP_TRACK_LIST => {
                self.refresh_tracks();
            }
            _ => {}
        }
    }

    pub fn refresh_stats(&mut self) {
        if !self.state.has_file {
            return;
        }
        if let Some(s) = self.get_property_string(c"video-codec") {
            self.state.stats.video_codec = s;
        }
        if let Some(s) = self.get_property_string(c"audio-codec-name") {
            self.state.stats.audio_codec = s;
        }
        self.state.stats.hwdec_current = self
            .get_property_string(c"hwdec-current")
            .unwrap_or_else(|| "no".to_string());
        if let Some(w) = self
            .get_property_int64(c"width")
            .filter(|&w| w > 0)
            .or_else(|| self.get_property_int64(c"video-params/w"))
        {
            self.state.stats.width = w;
        }
        if let Some(h) = self
            .get_property_int64(c"height")
            .filter(|&h| h > 0)
            .or_else(|| self.get_property_int64(c"video-params/h"))
        {
            self.state.stats.height = h;
        }
        if let Some(fps) = self
            .get_property_double(c"estimated-vf-fps")
            .filter(|&f| f > 0.0)
            .or_else(|| self.get_property_double(c"container-fps"))
        {
            self.state.stats.fps = fps;
        }
        if let Some(bps) = self.get_property_double(c"video-bitrate") {
            self.state.stats.video_bitrate_kbps = bps / 1000.0;
        }
        if let Some(dropped) = self.get_property_int64(c"frame-drop-count") {
            self.state.stats.dropped_frames = dropped;
        }
        if let Some(avsync) = self.get_property_double(c"avsync") {
            self.state.stats.av_sync_ms = avsync * 1000.0;
        }
    }

    pub fn refresh_tracks(&mut self) {
        let mut node = mpv_node {
            u: mpv_node_u { int64: 0 },
            format: MPV_FORMAT_NONE,
        };
        let rc = unsafe {
            mpv_get_property(
                self.handle,
                c"track-list".as_ptr(),
                MPV_FORMAT_NODE,
                (&mut node as *mut mpv_node) as *mut c_void,
            )
        };
        if rc < 0 {
            return;
        }

        let mut parsed = Vec::new();
        if node.format == MPV_FORMAT_NODE_ARRAY && !unsafe { node.u.list }.is_null() {
            let list = unsafe { &*node.u.list };
            if list.num > 0 && !list.values.is_null() {
                let items = unsafe { std::slice::from_raw_parts(list.values, list.num as usize) };
                for item in items {
                    if let Some(track) = parse_track_node(item) {
                        parsed.push(track);
                    }
                }
            }
        }
        unsafe { mpv_free_node_contents(&mut node) };
        self.state.tracks = parsed;
    }

    fn command_async_cstr(&self, args: &[&CStr]) -> Result<(), String> {
        let mut ptrs: [*const c_char; 8] = [ptr::null(); 8];
        if args.len() < ptrs.len() {
            for (dst, arg) in ptrs.iter_mut().zip(args.iter()) {
                *dst = arg.as_ptr();
            }
            let rc = unsafe { mpv_command_async(self.handle, 0, ptrs.as_ptr()) };
            return if rc < 0 { Err(mpv_error(rc)) } else { Ok(()) };
        }
        let mut dyn_ptrs: Vec<*const c_char> = args.iter().map(|c| c.as_ptr()).collect();
        dyn_ptrs.push(ptr::null());
        let rc = unsafe { mpv_command_async(self.handle, 0, dyn_ptrs.as_ptr()) };
        if rc < 0 { Err(mpv_error(rc)) } else { Ok(()) }
    }

    fn set_property_cstr(&self, name: &CStr, value: &CStr) -> Result<(), String> {
        let rc = unsafe { mpv_set_property_string(self.handle, name.as_ptr(), value.as_ptr()) };
        if rc < 0 { Err(mpv_error(rc)) } else { Ok(()) }
    }

    fn set_property_string(&self, name: &CStr, value: &str) -> Result<(), String> {
        let cval = CString::new(value).map_err(|e| e.to_string())?;
        let rc = unsafe { mpv_set_property_string(self.handle, name.as_ptr(), cval.as_ptr()) };
        if rc < 0 { Err(mpv_error(rc)) } else { Ok(()) }
    }

    fn set_property_flag(&self, name: &CStr, value: bool) -> Result<(), String> {
        let mut flag: i32 = if value { 1 } else { 0 };
        let rc = unsafe {
            mpv_set_property(
                self.handle,
                name.as_ptr(),
                MPV_FORMAT_FLAG,
                (&mut flag as *mut i32) as *mut c_void,
            )
        };
        if rc < 0 { Err(mpv_error(rc)) } else { Ok(()) }
    }

    fn set_property_double(&self, name: &CStr, mut value: f64) -> Result<(), String> {
        let rc = unsafe {
            mpv_set_property(
                self.handle,
                name.as_ptr(),
                MPV_FORMAT_DOUBLE,
                (&mut value as *mut f64) as *mut c_void,
            )
        };
        if rc < 0 { Err(mpv_error(rc)) } else { Ok(()) }
    }

    fn set_property_int64(&self, name: &CStr, mut value: i64) -> Result<(), String> {
        let rc = unsafe {
            mpv_set_property(
                self.handle,
                name.as_ptr(),
                MPV_FORMAT_INT64,
                (&mut value as *mut i64) as *mut c_void,
            )
        };
        if rc < 0 { Err(mpv_error(rc)) } else { Ok(()) }
    }

    fn get_property_string(&self, name: &CStr) -> Option<String> {
        let ptr = unsafe { mpv_get_property_string(self.handle, name.as_ptr()) };
        if ptr.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { mpv_free(ptr as *mut c_void) };
        Some(s)
    }

    fn get_property_int64(&self, name: &CStr) -> Option<i64> {
        let mut val: i64 = 0;
        let rc = unsafe {
            mpv_get_property(
                self.handle,
                name.as_ptr(),
                MPV_FORMAT_INT64,
                (&mut val as *mut i64) as *mut c_void,
            )
        };
        if rc >= 0 { Some(val) } else { None }
    }

    fn get_property_double(&self, name: &CStr) -> Option<f64> {
        let mut val: f64 = 0.0;
        let rc = unsafe {
            mpv_get_property(
                self.handle,
                name.as_ptr(),
                MPV_FORMAT_DOUBLE,
                (&mut val as *mut f64) as *mut c_void,
            )
        };
        if rc >= 0 { Some(val) } else { None }
    }
}

impl Drop for MpvPlayer {
    fn drop(&mut self) {
        unsafe {
            mpv_set_wakeup_callback(self.handle, None, ptr::null_mut());
            mpv_terminate_destroy(self.handle);
        }
    }
}

struct ProcAddrCtx {
    get_proc_address: Arc<dyn Fn(&CStr) -> *const c_void + Send + Sync>,
}

unsafe extern "C" fn gl_get_proc_address(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    if ctx.is_null() || name.is_null() {
        return ptr::null_mut();
    }
    let ctx = unsafe { &*(ctx as *const ProcAddrCtx) };
    let cname = unsafe { CStr::from_ptr(name) };
    (ctx.get_proc_address)(cname) as *mut c_void
}

struct RenderUpdateCtx {
    egui_ctx: egui::Context,
    needs_render: Arc<AtomicBool>,
}

unsafe extern "C" fn on_mpv_render_update(ctx: *mut c_void) {
    if ctx.is_null() {
        return;
    }
    let ctx = unsafe { &*(ctx as *const RenderUpdateCtx) };
    ctx.needs_render.store(true, Ordering::Release);
    ctx.egui_ctx.request_repaint();
}

pub struct MpvRenderer {
    ctx: *mut mpv_render_context,
    _proc_ctx: Box<ProcAddrCtx>,
    _update_ctx: Box<RenderUpdateCtx>,
    pub needs_render: Arc<AtomicBool>,
}

// SAFETY: MpvRenderer is only invoked on the main thread where the OpenGL context is current,
// and mpv_render_* APIs are explicitly safe when called with the owning GL context active.
unsafe impl Send for MpvRenderer {}
unsafe impl Sync for MpvRenderer {}

impl MpvRenderer {
    fn new(
        mpv: *mut mpv_handle,
        egui_ctx: egui::Context,
        get_proc_address: Arc<dyn Fn(&CStr) -> *const c_void + Send + Sync>,
        raw_display: Option<RawDisplayHandle>,
    ) -> Result<Self, String> {
        let proc_ctx = Box::new(ProcAddrCtx { get_proc_address });
        let mut gl_init = mpv_opengl_init_params {
            get_proc_address: Some(gl_get_proc_address),
            get_proc_address_ctx: (&*proc_ctx as *const ProcAddrCtx) as *mut c_void,
        };

        let mut advanced: i32 = 0;
        let mut params = vec![
            mpv_render_param {
                type_: MPV_RENDER_PARAM_API_TYPE,
                data: MPV_RENDER_API_TYPE_OPENGL.as_ptr() as *mut c_void,
            },
            mpv_render_param {
                type_: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                data: (&mut gl_init as *mut mpv_opengl_init_params) as *mut c_void,
            },
            mpv_render_param {
                type_: MPV_RENDER_PARAM_ADVANCED_CONTROL,
                data: (&mut advanced as *mut i32) as *mut c_void,
            },
        ];

        if let Some(handle) = raw_display {
            match handle {
                RawDisplayHandle::Wayland(wl) => {
                    params.push(mpv_render_param {
                        type_: MPV_RENDER_PARAM_WL_DISPLAY,
                        data: wl.display.as_ptr(),
                    });
                }
                RawDisplayHandle::Xlib(xlib) => {
                    if let Some(display) = xlib.display {
                        params.push(mpv_render_param {
                            type_: MPV_RENDER_PARAM_X11_DISPLAY,
                            data: display.as_ptr(),
                        });
                    }
                }
                _ => {}
            }
        }

        params.push(mpv_render_param {
            type_: MPV_RENDER_PARAM_INVALID,
            data: ptr::null_mut(),
        });

        let mut render_ctx: *mut mpv_render_context = ptr::null_mut();
        let rc = unsafe { mpv_render_context_create(&mut render_ctx, mpv, params.as_mut_ptr()) };
        if rc < 0 || render_ctx.is_null() {
            return Err(format!(
                "mpv_render_context_create failed: {}",
                mpv_error(rc)
            ));
        }

        let needs_render = Arc::new(AtomicBool::new(true));
        let update_ctx = Box::new(RenderUpdateCtx {
            egui_ctx,
            needs_render: Arc::clone(&needs_render),
        });
        let update_ptr = (&*update_ctx as *const RenderUpdateCtx) as *mut c_void;
        unsafe {
            mpv_render_context_set_update_callback(
                render_ctx,
                Some(on_mpv_render_update),
                update_ptr,
            );
        }

        Ok(Self {
            ctx: render_ctx,
            _proc_ctx: proc_ctx,
            _update_ctx: update_ctx,
            needs_render,
        })
    }

    pub fn has_pending_frame(&self) -> bool {
        if !self.needs_render.swap(false, Ordering::AcqRel) {
            return false;
        }
        let flags = unsafe { mpv_render_context_update(self.ctx) };
        (flags & MPV_RENDER_UPDATE_FRAME) != 0
    }

    pub fn render_to_fbo(&self, fbo: i32, width: i32, height: i32, flip_y: bool) {
        let mut fbo_param = mpv_opengl_fbo {
            fbo,
            w: width,
            h: height,
            internal_format: 0,
        };
        let mut flip: i32 = if flip_y { 1 } else { 0 };
        let mut block: i32 = 0;
        let mut params = [
            mpv_render_param {
                type_: MPV_RENDER_PARAM_OPENGL_FBO,
                data: (&mut fbo_param as *mut mpv_opengl_fbo) as *mut c_void,
            },
            mpv_render_param {
                type_: MPV_RENDER_PARAM_FLIP_Y,
                data: (&mut flip as *mut i32) as *mut c_void,
            },
            mpv_render_param {
                type_: MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                data: (&mut block as *mut i32) as *mut c_void,
            },
            mpv_render_param {
                type_: MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];

        unsafe {
            let _ = mpv_render_context_render(self.ctx, params.as_mut_ptr());
        }
    }

    pub fn destroy(&mut self) {
        if !self.ctx.is_null() {
            unsafe {
                mpv_render_context_set_update_callback(self.ctx, None, ptr::null_mut());
                mpv_render_context_free(self.ctx);
            }
            self.ctx = ptr::null_mut();
        }
    }
}

impl Drop for MpvRenderer {
    fn drop(&mut self) {
        self.destroy();
    }
}

fn set_option_cstr(handle: *mut mpv_handle, name: &CStr, value: &CStr) -> Result<(), String> {
    let rc = unsafe { mpv_set_option_string(handle, name.as_ptr(), value.as_ptr()) };
    if rc < 0 { Err(mpv_error(rc)) } else { Ok(()) }
}

fn mpv_error(code: i32) -> String {
    let ptr = unsafe { mpv_error_string(code) };
    if ptr.is_null() {
        format!("mpv error {code}")
    } else {
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned()
    }
}

fn parse_track_node(node: &mpv_node) -> Option<TrackInfo> {
    if node.format != MPV_FORMAT_NODE_MAP || unsafe { node.u.list }.is_null() {
        return None;
    }
    let map = unsafe { &*node.u.list };
    if map.num <= 0 || map.keys.is_null() || map.values.is_null() {
        return None;
    }
    let keys = unsafe { std::slice::from_raw_parts(map.keys, map.num as usize) };
    let vals = unsafe { std::slice::from_raw_parts(map.values, map.num as usize) };

    let mut id: Option<i64> = None;
    let mut kind: Option<TrackKind> = None;
    let mut title: Option<String> = None;
    let mut lang: Option<String> = None;
    let mut codec: Option<String> = None;
    let mut selected = false;
    let mut external = false;

    for (k_ptr, val) in keys.iter().zip(vals.iter()) {
        if k_ptr.is_null() {
            continue;
        }
        let key = unsafe { CStr::from_ptr(*k_ptr) }.to_string_lossy();
        match key.as_ref() {
            "id" if val.format == MPV_FORMAT_INT64 => {
                id = Some(unsafe { val.u.int64 });
            }
            "type" if val.format == MPV_FORMAT_STRING => {
                if let Some(s) = node_str(val) {
                    kind = match s.as_str() {
                        "video" => Some(TrackKind::Video),
                        "audio" => Some(TrackKind::Audio),
                        "sub" => Some(TrackKind::Sub),
                        _ => None,
                    };
                }
            }
            "title" => title = node_str(val),
            "lang" => lang = node_str(val),
            "codec" => codec = node_str(val),
            "selected" if val.format == MPV_FORMAT_FLAG => {
                selected = unsafe { val.u.flag != 0 };
            }
            "external" if val.format == MPV_FORMAT_FLAG => {
                external = unsafe { val.u.flag != 0 };
            }
            _ => {}
        }
    }

    Some(TrackInfo {
        id: id?,
        kind: kind?,
        title,
        lang,
        codec,
        selected,
        external,
    })
}

fn node_str(node: &mpv_node) -> Option<String> {
    if node.format != MPV_FORMAT_STRING {
        return None;
    }
    let ptr = unsafe { node.u.string };
    if ptr.is_null() {
        return None;
    }
    Some(
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn libmpv_initializes_with_high_quality_defaults() {
        let ctx = egui::Context::default();
        let mut player = MpvPlayer::new(ctx).expect("libmpv init");
        assert_eq!(
            player.get_property_string(c"scale").as_deref(),
            Some("spline36")
        );
        assert_eq!(
            player.get_property_string(c"cscale").as_deref(),
            Some("bilinear")
        );
        assert_eq!(player.get_property_string(c"deband").as_deref(), Some("no"));
        player.set_hwdec_enabled(false);
        assert!(!player.state.hwdec_enabled);
        let events = player.poll_events();
        assert!(events.is_empty());
    }

    #[test]
    fn load_file_missing_path_returns_error_without_sticking() {
        let ctx = egui::Context::default();
        let mut player = MpvPlayer::new(ctx).expect("libmpv init");
        let missing = std::env::temp_dir().join("lwmp_definitely_missing_media_12345.mp4");
        let err = player
            .load_file(&missing)
            .expect_err("missing file should return error");
        assert!(err.contains("Cannot access") || err.contains("Cannot open"));
        assert!(!player.state.has_file);
    }

    fn write_test_wav(path: &Path, duration_ms: u32) {
        let sample_rate: u32 = 8000;
        let num_samples = (sample_rate * duration_ms) / 1000;
        let data_bytes = num_samples * 2;
        let riff_size = 36 + data_bytes;
        let mut buf = Vec::with_capacity(44 + data_bytes as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&riff_size.to_le_bytes());
        buf.extend_from_slice(b"WAVE");
        buf.extend_from_slice(b"fmt ");
        buf.extend_from_slice(&16_u32.to_le_bytes());
        buf.extend_from_slice(&1_u16.to_le_bytes());
        buf.extend_from_slice(&1_u16.to_le_bytes());
        buf.extend_from_slice(&sample_rate.to_le_bytes());
        buf.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        buf.extend_from_slice(&2_u16.to_le_bytes());
        buf.extend_from_slice(&16_u16.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_bytes.to_le_bytes());
        buf.resize(44 + data_bytes as usize, 0);
        std::fs::write(path, buf).expect("write test wav");
    }

    #[test]
    fn libmpv_plays_seeks_pauses_and_recovers_on_corrupt_file() {
        let ctx = egui::Context::default();
        let mut player = MpvPlayer::new(ctx).expect("libmpv init");
        let _ = player.set_property_cstr(c"ao", c"null");

        let dir = std::env::temp_dir().join(format!("lwmp_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        let wav_path = dir.join("fixture.wav");
        let bad_path = dir.join("corrupt.mp4");
        write_test_wav(&wav_path, 600);
        std::fs::write(&bad_path, b"NOT_A_VALID_MP4_CONTAINER_PAYLOAD").expect("write corrupt mp4");

        // 1. Play valid generated WAV fixture
        player.load_file(&wav_path).expect("load wav fixture");
        let mut loaded = false;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while std::time::Instant::now() < deadline && !loaded {
            for ev in player.poll_events() {
                if matches!(ev, PlayerEvent::FileLoaded) {
                    loaded = true;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(loaded, "valid WAV fixture should load");
        assert!(player.state.has_file);

        // 2. Exercise play/pause, seek, volume, speed, track cycling, eq reset
        player.set_paused(true);
        player.seek_absolute(0.25);
        player.seek_relative(-0.1);
        player.set_volume(72.0);
        assert_eq!(player.state.volume, 72.0);
        player.toggle_mute();
        assert!(player.state.muted);
        player.set_speed(1.5);
        assert_eq!(player.state.speed, 1.5);
        let _ = player.cycle_audio_track();
        let _ = player.cycle_sub_track();
        player.reset_video_eq();

        // 3. Corrupt file produces Error and clears stuck state
        player.load_file(&bad_path).expect("enqueue corrupt mp4");
        let mut saw_error = false;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while std::time::Instant::now() < deadline && !saw_error {
            for ev in player.poll_events() {
                if matches!(ev, PlayerEvent::Error(_)) {
                    saw_error = true;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(saw_error, "corrupt file should emit PlayerEvent::Error");
        assert!(
            !player.state.has_file,
            "has_file must reset after playback error"
        );

        // 4. Subsequent valid file recovers cleanly
        player.load_file(&wav_path).expect("reload wav after error");
        let mut recovered = false;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while std::time::Instant::now() < deadline && !recovered {
            for ev in player.poll_events() {
                if matches!(ev, PlayerEvent::FileLoaded) {
                    recovered = true;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(
            recovered,
            "player should recover cleanly after a corrupt file"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
