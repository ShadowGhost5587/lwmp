mod app;
mod diag;
mod icons;
mod mpv;
mod playlist;
mod session;
mod theme;
mod video_canvas;

use std::path::PathBuf;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let mut use_x11 = std::env::var_os("LWMP_X11").is_some_and(|v| !v.is_empty() && v != "0");
    let mut print_version = false;
    let mut print_diagnostics = false;
    let mut initial_paths: Vec<PathBuf> = Vec::new();

    for arg in std::env::args_os().skip(1) {
        if arg == "--x11" {
            use_x11 = true;
        } else if arg == "--version" || arg == "-V" {
            print_version = true;
        } else if arg == "--diagnostics" {
            print_diagnostics = true;
        } else {
            initial_paths.push(PathBuf::from(arg));
        }
    }

    if print_version {
        println!("lwmp {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    let wayland_active = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
    let x11_available = std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty());
    let backend_label = if cfg!(target_os = "linux") && use_x11 && x11_available {
        "Linux X11/XWayland (GLX)"
    } else if wayland_active {
        "Linux Wayland (EGL)"
    } else if x11_available {
        "Linux X11"
    } else {
        std::env::consts::OS
    };

    diag::init(backend_label);

    if print_diagnostics {
        match mpv::MpvPlayer::new(egui::Context::default()) {
            Ok(_) => diag::log("INFO", "Headless libmpv smoke check passed"),
            Err(err) => {
                diag::log(
                    "ERROR",
                    &format!("Headless libmpv smoke check failed: {err}"),
                );
                eprint!("{}", diag::recent_report());
                std::process::exit(1);
            }
        }
        print!("{}", diag::recent_report());
        return Ok(());
    }

    let initial_size = if initial_paths.is_empty() {
        [600.0, 390.0]
    } else {
        [1120.0, 660.0]
    };

    let mut native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("lwmp")
            .with_inner_size(initial_size)
            .with_min_inner_size([540.0, 360.0])
            .with_decorations(false)
            .with_drag_and_drop(true),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    // Prefer native Wayland/EGL when available so libmpv gets zero-copy VA-API DMA-BUF;
    // opt into X11/XWayland via `--x11` or `LWMP_X11=1` (needed for _NET_WM_STATE_ABOVE).
    #[cfg(target_os = "linux")]
    if use_x11 && x11_available {
        native_options.event_loop_builder = Some(Box::new(|builder| {
            use winit::platform::x11::EventLoopBuilderExtX11;
            EventLoopBuilderExtX11::with_x11(builder);
        }));
    }

    let res = eframe::run_native(
        "lwmp",
        native_options,
        Box::new(move |cc| Ok(Box::new(app::LwmpApp::new(cc, initial_paths)))),
    );
    if let Err(ref err) = res {
        diag::log("ERROR", &format!("eframe exited with error: {err}"));
    }
    res
}
