mod app;
mod buffer;
mod config;
mod dialog;
mod filer;
mod fonts;
mod icon;
mod markdown;
mod search;

use app::LzEditorApp;
use config::AppConfig;
use eframe::egui;
use std::path::PathBuf;
use std::sync::Arc;

fn main() -> eframe::Result<()> {
    let initial_file = std::env::args_os().nth(1).map(PathBuf::from);
    let config = AppConfig::load();
    let (font_defs, _loaded_font) = fonts::build_japanese_fonts();
    let initial_size = config::measure_window_inner_size_for_fonts(
        &font_defs,
        config.base_font_size,
        config.window_cols,
        config.window_rows,
    );

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("lz-editor")
            .with_title("LZ Editor")
            .with_icon(Arc::new(icon::build_app_icon()))
            .with_inner_size([initial_size.x, initial_size.y])
            .with_min_inner_size([400.0, 300.0]),
        ..Default::default()
    };

    eframe::run_native(
        "LZ Editor",
        native_options,
        Box::new(move |cc| {
            Ok(Box::new(LzEditorApp::new(
                cc,
                initial_file,
                config,
                font_defs,
            )))
        }),
    )
}
