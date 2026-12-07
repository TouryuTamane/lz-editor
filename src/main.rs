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
use ipc::{BoundIpcListener, CliArgs};
use std::sync::Arc;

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
    let start_hidden = cli.daemon && !cli.toggle;
    let initial_files = cli.files;
    let force_resident = cli.daemon;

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
            Ok(Box::new(LzEditorApp::new(
                cc,
                initial_files,
                config,
                font_defs,
                bound_ipc,
                force_resident,
                start_hidden,
            )))
        }),
    )
}
