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

use app::{LzEditorApp, ResidentSession};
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

    let initial_config = AppConfig::load();
    let (font_defs, _loaded_font) = fonts::build_japanese_fonts();

    // `-z` / `--daemon` starts hidden in background; `--toggle` on cold start opens visible.
    let mut wait_headless = cli.daemon && !cli.toggle;
    let mut pending_files = cli.files;
    let force_resident = cli.daemon;
    let mut open_new_buffer_on_start = false;
    let mut confirm_quit_on_start = false;

    let shared_egui_ctx: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));
    let ipc_ctx = Arc::clone(&shared_egui_ctx);
    let mut ipc_handle = bound_ipc.map(|listener| {
        listener.spawn(move || {
            if let Ok(guard) = ipc_ctx.lock() {
                if let Some(ctx) = guard.as_ref() {
                    ctx.request_repaint();
                }
            }
        })
    });

    let mut tray_handle: Option<TrayHandle> = None;
    let mut session: Option<ResidentSession> = None;

    // Resident lifecycle loop:
    // Headless standby (no OS window, only tray + IPC) <-> Fresh native GUI window.
    // Destroying and recreating the native window on hide/show guarantees GNOME/Wayland
    // always maps the window cleanly to the foreground on 2nd, 3rd, ... toggles.
    loop {
        if wait_headless {
            if let Some(ref mut s) = session {
                if ipc_handle.is_none() {
                    ipc_handle = s.take_ipc_handle();
                }
                if tray_handle.is_none() {
                    tray_handle = s.take_tray_handle();
                }
            }
            if tray_handle.is_none() {
                tray_handle = TrayHandle::spawn(Arc::clone(&shared_egui_ctx)).ok();
            }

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
                                    let has_dirty = session
                                        .as_ref()
                                        .map(|s| s.has_any_dirty_buffer())
                                        .unwrap_or(false);
                                    if has_dirty {
                                        confirm_quit_on_start = true;
                                        should_launch_gui = true;
                                    } else {
                                        if let Some(mut h) = tray_handle.take() {
                                            h.shutdown();
                                        }
                                        return Ok(());
                                    }
                                }
                            }
                        }
                    }
                    if let Some(handle) = &ipc_handle {
                        while let Some(cmd) = handle.try_recv() {
                            match cmd {
                                IpcCommand::Open(path) => {
                                    pending_files.push(path);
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
            }
        }

        let cur_config = session
            .as_ref()
            .map(|s| s.config().clone())
            .unwrap_or_else(|| initial_config.clone());
        let initial_size = config::measure_window_inner_size_for_fonts(
            &font_defs,
            cur_config.base_font_size,
            cur_config.window_cols,
            cur_config.window_rows,
        );

        let native_options = eframe::NativeOptions {
            run_and_return: true,
            viewport: egui::ViewportBuilder::default()
                .with_app_id("lz-editor")
                .with_title("LZ Editor")
                .with_icon(Arc::new(icon::build_app_icon()))
                .with_inner_size([initial_size.x, initial_size.y])
                .with_min_inner_size([400.0, 300.0])
                .with_visible(true),
            ..Default::default()
        };

        let return_slot: Arc<Mutex<Option<ResidentSession>>> = Arc::new(Mutex::new(None));
        let return_slot_for_app = Arc::clone(&return_slot);
        let shared_ctx_for_app = Arc::clone(&shared_egui_ctx);
        let fonts_for_app = font_defs.clone();
        let files_for_app = std::mem::take(&mut pending_files);
        let session_for_app = session.take();
        let ipc_for_app = ipc_handle.take();
        let tray_for_app = tray_handle.take();
        let new_buf_flag = std::mem::take(&mut open_new_buffer_on_start);
        let quit_modal_flag = std::mem::take(&mut confirm_quit_on_start);

        eframe::run_native(
            "LZ Editor",
            native_options,
            Box::new(move |cc| {
                if let Ok(mut guard) = shared_ctx_for_app.lock() {
                    *guard = Some(cc.egui_ctx.clone());
                }
                let app = if let Some(prev) = session_for_app {
                    LzEditorApp::from_resident_session(
                        cc,
                        prev,
                        fonts_for_app,
                        files_for_app,
                        ipc_for_app,
                        tray_for_app,
                        shared_ctx_for_app,
                        return_slot_for_app,
                        new_buf_flag,
                        quit_modal_flag,
                    )
                } else {
                    LzEditorApp::new(
                        cc,
                        files_for_app,
                        cur_config,
                        fonts_for_app,
                        ipc_for_app,
                        tray_for_app,
                        shared_ctx_for_app,
                        return_slot_for_app,
                        force_resident,
                        new_buf_flag,
                        quit_modal_flag,
                    )
                };
                Ok(Box::new(app))
            }),
        )?;

        if let Ok(mut guard) = shared_egui_ctx.lock() {
            *guard = None;
        }

        if let Some(returned) = return_slot.lock().ok().and_then(|mut g| g.take()) {
            session = Some(returned);
            wait_headless = true;
            continue;
        }

        break;
    }

    Ok(())
}
