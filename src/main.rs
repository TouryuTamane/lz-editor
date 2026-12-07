mod app;
mod buffer;
mod config;
mod dialog;
mod filer;
mod fonts;
mod icon;
mod ipc;
mod markdown;
mod print;
mod search;
mod tray;

use app::LzEditorApp;
use config::AppConfig;
use eframe::egui;
use ipc::{BoundIpcListener, CliArgs, IpcCommand};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tray::{TrayCommand, TrayHandle};

fn main() -> eframe::Result<()> {
    let cli = CliArgs::parse(std::env::args().skip(1));

    if cli.show_help {
        print!("{}", ipc::cli_help_text());
        return Ok(());
    }
    if cli.show_version {
        println!("lz-editor {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    // Single-instance check via Unix domain socket
    let socket_path = ipc::default_socket_path();
    let cwd = std::env::current_dir().ok();
    let forward_cmds = cli.to_ipc_commands(cwd.as_deref());
    if ipc::try_send_commands(&socket_path, &forward_cmds).unwrap_or(false) {
        return Ok(());
    }

    // Bind socket before launching GUI so concurrent launches forward to this instance
    let bound_ipc = BoundIpcListener::bind(socket_path).ok();

    // Optional X11 / XWayland fallback for Wayland compositors (e.g. Mutter) that block auto-raise
    if cli.x11 {
        std::env::set_var("WINIT_UNIX_BACKEND", "x11");
    }

    let config = AppConfig::load();
    let (font_defs, _loaded_font) = fonts::build_japanese_fonts();
    let initial_size = config::measure_window_inner_size_for_fonts(
        &font_defs,
        config.base_font_size,
        config.window_cols,
        config.window_rows,
    );

    // `-z` / `--daemon` starts hidden in background; `--toggle` on cold start opens visible.
    let mut start_hidden = cli.daemon && !cli.toggle;
    let mut initial_files = cli.files;
    let force_resident = cli.daemon;
    let mut open_new_buffer_on_start = false;

    let shared_egui_ctx: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));
    let ipc_ctx = Arc::clone(&shared_egui_ctx);
    let ipc_handle = bound_ipc.map(|listener| {
        listener.spawn(move || {
            if let Ok(guard) = ipc_ctx.lock() {
                if let Some(ctx) = guard.as_ref() {
                    ctx.request_repaint();
                }
            }
        })
    });

    let mut tray_handle: Option<TrayHandle> = None;

    // When launched with `-z` / `--daemon`, stay completely headless (no OS window created at all)
    // with only the system tray icon and Unix IPC listener until the user asks to show/open.
    if start_hidden {
        tray_handle = TrayHandle::spawn(Arc::clone(&shared_egui_ctx)).ok();
        if tray_handle.is_some() || ipc_handle.is_some() {
            let mut should_launch_gui = false;
            while !should_launch_gui {
                if let Some(handle) = &tray_handle {
                    while let Some(cmd) = handle.try_recv() {
                        match cmd {
                            TrayCommand::Toggle => {
                                should_launch_gui = true;
                            }
                            TrayCommand::NewBuffer => {
                                open_new_buffer_on_start = true;
                                should_launch_gui = true;
                            }
                            TrayCommand::ForceQuit => {
                                if let Some(mut h) = tray_handle.take() {
                                    h.shutdown();
                                }
                                return Ok(());
                            }
                        }
                    }
                }
                if let Some(handle) = &ipc_handle {
                    while let Some(cmd) = handle.try_recv() {
                        match cmd {
                            IpcCommand::Open(path) => {
                                initial_files.push(path);
                            }
                            IpcCommand::Show | IpcCommand::Toggle => {
                                should_launch_gui = true;
                            }
                        }
                    }
                }
                if !should_launch_gui {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            // User requested the window; launch GUI visible immediately.
            start_hidden = false;
        }
    }

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("lz-editor")
            .with_title("LZ Editor")
            .with_icon(Arc::new(icon::build_app_icon()))
            .with_inner_size([initial_size.x, initial_size.y])
            .with_min_inner_size([400.0, 300.0])
            .with_visible(!start_hidden),
        ..Default::default()
    };

    eframe::run_native(
        "LZ Editor",
        native_options,
        Box::new(move |cc| {
            if let Ok(mut guard) = shared_egui_ctx.lock() {
                *guard = Some(cc.egui_ctx.clone());
            }
            Ok(Box::new(LzEditorApp::new(
                cc,
                initial_files,
                config,
                font_defs,
                ipc_handle,
                tray_handle,
                shared_egui_ctx,
                force_resident,
                start_hidden,
                open_new_buffer_on_start,
            )))
        }),
    )
}
