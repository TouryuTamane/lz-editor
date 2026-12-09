use eframe::egui::{self, Color32, FontDefinitions, FontId, Vec2};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

// --- Font Size Constants ---
pub const DEFAULT_FONT_SIZE: f32 = 16.0;
pub const MIN_FONT_SIZE: f32 = 10.0;
pub const MAX_FONT_SIZE: f32 = 36.0;

// --- Startup Window Size (Cols x Rows) Constants ---
pub const DEFAULT_WINDOW_COLS: u32 = 80;
pub const DEFAULT_WINDOW_ROWS: u32 = 24;
pub const MIN_WINDOW_COLS: u32 = 40;
pub const MAX_WINDOW_COLS: u32 = 300;
pub const MIN_WINDOW_ROWS: u32 = 10;
pub const MAX_WINDOW_ROWS: u32 = 120;

pub const WINDOW_SIZE_PRESETS: &[(u32, u32)] = &[(80, 24), (80, 30), (100, 36), (120, 40)];

// --- Shared Editor Chrome Geometry Constants ---
pub const MENU_BAR_HEIGHT: f32 = 24.0;
pub const STATUS_BAR_HEIGHT: f32 = 30.0;
pub const FKEY_BAR_HEIGHT: f32 = 34.0;
/// Additional vertical chrome consumed by egui TopBottomPanel strokes/separators across the 3 bars.
pub const PANEL_CHROME_EXTRA_HEIGHT: f32 = 4.0;
pub const EDITOR_TOP_PAD: f32 = 6.0;
pub const EDITOR_SCROLLBAR_W: f32 = 12.0;

pub fn calc_line_height(font_size: f32) -> f32 {
    (font_size * 1.45).round().max(font_size + 4.0)
}

pub fn calc_gutter_font_size(font_size: f32) -> f32 {
    (font_size * 0.875).max(9.0)
}

pub fn calc_gutter_pad(font_size: f32) -> f32 {
    (font_size * 1.1).clamp(14.0, 28.0)
}

pub fn calc_gutter_width(font_size: f32, gutter_text_w: f32) -> f32 {
    (gutter_text_w + calc_gutter_pad(font_size)).max(48.0)
}

pub fn calc_left_pad(font_size: f32) -> f32 {
    (font_size * 0.625).clamp(8.0, 18.0)
}

/// Calculate the exact window inner size (logical pixels) so that the editor body
/// displays `cols` half-width columns by `rows` lines at `font_size`, accounting for
/// the top menu bar, status bar, bottom function key bar, line-number gutter, padding,
/// and vertical scrollbar.
pub fn calc_window_inner_size(
    font_size: f32,
    cols: u32,
    rows: u32,
    half_char_w: f32,
    gutter_text_w: f32,
) -> Vec2 {
    let font_size = sanitize_font_size(font_size);
    let cols = cols.clamp(MIN_WINDOW_COLS, MAX_WINDOW_COLS);
    let rows = rows.clamp(MIN_WINDOW_ROWS, MAX_WINDOW_ROWS);

    let line_height = calc_line_height(font_size);
    let gutter_w = calc_gutter_width(font_size, gutter_text_w);
    let left_pad = calc_left_pad(font_size);

    let body_w = (cols as f32 * half_char_w).ceil();
    let width = (gutter_w + left_pad * 2.0 + body_w + EDITOR_SCROLLBAR_W).ceil();
    let height = (MENU_BAR_HEIGHT
        + STATUS_BAR_HEIGHT
        + FKEY_BAR_HEIGHT
        + PANEL_CHROME_EXTRA_HEIGHT
        + EDITOR_TOP_PAD * 2.0
        + (rows as f32 * line_height))
        .ceil();

    Vec2::new(width, height)
}

/// Measure actual half-width character advance width and 3-digit gutter text width
/// from the loaded fonts in `ctx`, then compute the corresponding window inner size.
pub fn calc_window_inner_size_with_ctx(
    ctx: &egui::Context,
    font_size: f32,
    cols: u32,
    rows: u32,
) -> Vec2 {
    let font_size = sanitize_font_size(font_size);
    let (half_char_w, gutter_text_w) = ctx.fonts(|f| {
        let font_id = FontId::monospace(font_size);
        let sample_cols = 80usize;
        let sample_w = f
            .layout_no_wrap("0".repeat(sample_cols), font_id, Color32::WHITE)
            .size()
            .x;
        let half_w = (sample_w / sample_cols as f32).max(font_size * 0.5);

        let gutter_font_id = FontId::monospace(calc_gutter_font_size(font_size));
        let gw = f
            .layout_no_wrap("999".to_string(), gutter_font_id, Color32::WHITE)
            .size()
            .x;
        (half_w, gw)
    });

    calc_window_inner_size(font_size, cols, rows, half_char_w, gutter_text_w)
}

/// Measure exact startup window inner size before `eframe::run_native` using the
/// already-loaded `FontDefinitions` (zero duplicate font file I/O).
pub fn measure_window_inner_size_for_fonts(
    font_defs: &FontDefinitions,
    font_size: f32,
    cols: u32,
    rows: u32,
) -> Vec2 {
    let ctx = egui::Context::default();
    ctx.set_fonts(font_defs.clone());
    let mut size = Vec2::ZERO;
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        size = calc_window_inner_size_with_ctx(ctx, font_size, cols, rows);
    });
    size
}

pub fn sanitize_font_size(size: f32) -> f32 {
    if !size.is_finite() {
        return DEFAULT_FONT_SIZE;
    }
    size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE).round()
}

// --- Display & Behavior Option Defaults ---
pub const DEFAULT_SHOW_NEWLINE: bool = true;
pub const DEFAULT_SHOW_WHITESPACE: bool = true;
pub const DEFAULT_SHOW_LINE_NUMBERS: bool = true;
pub const DEFAULT_WORD_WRAP: bool = false;
pub const DEFAULT_RESIDENT_MODE: bool = false;

#[derive(Debug, Clone, PartialEq)]
pub struct AppConfig {
    pub base_font_size: f32,
    pub window_cols: u32,
    pub window_rows: u32,
    pub show_newline: bool,
    pub show_whitespace: bool,
    pub show_line_numbers: bool,
    pub word_wrap: bool,
    pub resident_mode: bool,
    pub def_files: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            base_font_size: DEFAULT_FONT_SIZE,
            window_cols: DEFAULT_WINDOW_COLS,
            window_rows: DEFAULT_WINDOW_ROWS,
            show_newline: DEFAULT_SHOW_NEWLINE,
            show_whitespace: DEFAULT_SHOW_WHITESPACE,
            show_line_numbers: DEFAULT_SHOW_LINE_NUMBERS,
            word_wrap: DEFAULT_WORD_WRAP,
            resident_mode: DEFAULT_RESIDENT_MODE,
            def_files: Vec::new(),
        }
    }
}

impl AppConfig {
    pub fn sanitize(&mut self) {
        self.base_font_size = sanitize_font_size(self.base_font_size);
        self.window_cols = self.window_cols.clamp(MIN_WINDOW_COLS, MAX_WINDOW_COLS);
        self.window_rows = self.window_rows.clamp(MIN_WINDOW_ROWS, MAX_WINDOW_ROWS);
        self.def_files.retain(|p| !p.trim().is_empty());
    }

    pub fn config_dir() -> Option<PathBuf> {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            if !xdg.is_empty() {
                return Some(PathBuf::from(xdg).join("lz-editor"));
            }
        }
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config").join("lz-editor"))
    }

    pub fn default_path() -> Option<PathBuf> {
        Self::config_dir().map(|dir| dir.join("config.toml"))
    }

    /// Resolve a `.def` path from `config.toml`, expanding leading `~/` and falling back to
    /// `config_dir` for relative paths when not found relative to the current directory.
    pub fn resolve_def_path(raw: &str, config_dir: Option<&Path>) -> PathBuf {
        let trimmed = raw.trim();
        if let Some(rest) = trimmed
            .strip_prefix("~/")
            .or_else(|| trimmed.strip_prefix("~\\"))
        {
            if let Some(home) = std::env::var_os("HOME") {
                return PathBuf::from(home).join(rest);
            }
        }
        let path = PathBuf::from(trimmed);
        if path.is_absolute() || path.exists() {
            return path;
        }
        if let Some(dir) = config_dir {
            let candidate = dir.join(&path);
            if candidate.exists() {
                return candidate;
            }
        }
        path
    }

    pub fn display_path(path: Option<&Path>) -> String {
        let Some(p) = path else {
            return "~/.config/lz-editor/config.toml".to_string();
        };
        if let Some(home) = std::env::var_os("HOME") {
            let home_path = PathBuf::from(home);
            if let Ok(rel) = p.strip_prefix(&home_path) {
                return format!("~/{}", rel.display());
            }
        }
        p.display().to_string()
    }

    pub fn load() -> Self {
        match Self::default_path() {
            Some(path) => Self::load_from_path(&path),
            None => Self::default(),
        }
    }

    pub fn load_from_path(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(content) => Self::from_toml(&content),
            Err(_) => Self::default(),
        }
    }

    pub fn save_to_path(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut sanitized = self.clone();
        sanitized.sanitize();
        let toml_text = sanitized.to_toml();

        // Atomic write via sibling temp file when possible
        let tmp_path = path.with_extension("toml.tmp");
        if fs::write(&tmp_path, &toml_text).is_ok() {
            if fs::rename(&tmp_path, path).is_ok() {
                return Ok(());
            }
            let _ = fs::remove_file(&tmp_path);
        }
        fs::write(path, toml_text)
    }

    pub fn to_toml(&self) -> String {
        let mut s = self.clone();
        s.sanitize();
        let mut out = format!(
            "# LZ Editor configuration file\n\
             \n\
             [editor]\n\
             base_font_size = {:.1}\n\
             show_newline = {}\n\
             show_whitespace = {}\n\
             show_line_numbers = {}\n\
             word_wrap = {}\n\
             resident_mode = {}\n\
             \n\
             [window]\n\
             cols = {}\n\
             rows = {}\n",
            s.base_font_size,
            s.show_newline,
            s.show_whitespace,
            s.show_line_numbers,
            s.word_wrap,
            s.resident_mode,
            s.window_cols,
            s.window_rows
        );
        if !s.def_files.is_empty() {
            let formatted: Vec<String> = s
                .def_files
                .iter()
                .map(|p| format!("\"{}\"", p.replace('\\', "\\\\").replace('"', "\\\"")))
                .collect();
            out.push_str(&format!("\n[macro]\ndef_files = [{}]\n", formatted.join(", ")));
        }
        out
    }

    pub fn from_toml(input: &str) -> Self {
        let mut cfg = Self::default();
        let mut section = String::new();

        for raw_line in input.lines() {
            let line = strip_toml_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].trim().to_ascii_lowercase();
                continue;
            }
            let Some((raw_key, raw_val)) = line.split_once('=') else {
                continue;
            };
            let key = raw_key.trim().to_ascii_lowercase();
            let val = raw_val.trim();

            match (section.as_str(), key.as_str()) {
                ("" | "editor", "base_font_size" | "font_size") => {
                    if let Ok(v) = val.parse::<f32>() {
                        cfg.base_font_size = v;
                    }
                }
                ("" | "editor" | "display", "show_newline") => {
                    if let Ok(v) = val.parse::<bool>() {
                        cfg.show_newline = v;
                    }
                }
                ("" | "editor" | "display", "show_whitespace") => {
                    if let Ok(v) = val.parse::<bool>() {
                        cfg.show_whitespace = v;
                    }
                }
                ("" | "editor" | "display", "show_line_numbers") => {
                    if let Ok(v) = val.parse::<bool>() {
                        cfg.show_line_numbers = v;
                    }
                }
                ("" | "editor" | "display", "word_wrap") => {
                    if let Ok(v) = val.parse::<bool>() {
                        cfg.word_wrap = v;
                    }
                }
                ("" | "editor" | "tsr" | "app", "resident_mode" | "tsr_mode") => {
                    if let Ok(v) = val.parse::<bool>() {
                        cfg.resident_mode = v;
                    }
                }
                ("" | "window", "cols" | "window_cols") => {
                    if let Ok(v) = val.parse::<u32>() {
                        cfg.window_cols = v;
                    }
                }
                ("" | "window", "rows" | "window_rows") => {
                    if let Ok(v) = val.parse::<u32>() {
                        cfg.window_rows = v;
                    }
                }
                ("" | "editor" | "macro" | "vz", "def_files") => {
                    if let Some(items) = parse_toml_string_array(val) {
                        cfg.def_files = items;
                    } else if let Some(single) = parse_toml_string_literal(val) {
                        cfg.def_files = vec![single];
                    }
                }
                ("" | "editor" | "macro" | "vz", "def_file") => {
                    if let Some(single) = parse_toml_string_literal(val) {
                        cfg.def_files.push(single);
                    }
                }
                _ => {}
            }
        }

        cfg.sanitize();
        cfg
    }
}

fn parse_toml_string_literal(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        let mut out = String::new();
        let mut chars = s[1..s.len() - 1].chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('r') => out.push('\r'),
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => break,
                }
            } else {
                out.push(ch);
            }
        }
        return Some(out);
    }
    if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') {
        return Some(s[1..s.len() - 1].to_string());
    }
    None
}

fn parse_toml_string_array(raw: &str) -> Option<Vec<String>> {
    let s = raw.trim();
    if !(s.starts_with('[') && s.ends_with(']')) {
        return None;
    }
    let inner = s[1..s.len() - 1].trim();
    if inner.is_empty() {
        return Some(Vec::new());
    }
    let mut items = Vec::new();
    let mut cur = String::new();
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for ch in inner.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_double => {
                cur.push(ch);
                escaped = true;
            }
            '"' if !in_single => {
                in_double = !in_double;
                cur.push(ch);
            }
            '\'' if !in_double => {
                in_single = !in_single;
                cur.push(ch);
            }
            ',' if !in_double && !in_single => {
                if let Some(parsed) = parse_toml_string_literal(&cur) {
                    items.push(parsed);
                }
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() {
        if let Some(parsed) = parse_toml_string_literal(&cur) {
            items.push(parsed);
        }
    }
    Some(items)
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_double => escaped = true,
            '"' if !in_single => in_double = !in_double,
            '\'' if !in_double => in_single = !in_single,
            '#' if !in_double && !in_single => return &line[..idx],
            _ => {}
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_default_and_toml_roundtrip() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.base_font_size, 16.0);
        assert_eq!(cfg.window_cols, 80);
        assert_eq!(cfg.window_rows, 24);
        assert!(cfg.show_newline);
        assert!(cfg.show_whitespace);
        assert!(!cfg.word_wrap);
        assert!(!cfg.resident_mode);

        let toml = cfg.to_toml();
        assert!(toml.contains("base_font_size = 16.0"));
        assert!(toml.contains("show_newline = true"));
        assert!(toml.contains("show_whitespace = true"));
        assert!(toml.contains("word_wrap = false"));
        assert!(toml.contains("resident_mode = false"));
        assert!(toml.contains("cols = 80"));
        assert!(toml.contains("rows = 24"));

        let parsed = AppConfig::from_toml(&toml);
        assert_eq!(parsed, cfg);
    }

    #[test]
    fn test_config_parse_comments_clamping_and_unknown_keys() {
        let raw = r#"
            # user comment
            [editor]
            base_font_size = 22.0 # custom size
            show_newline = false
            show_whitespace = false
            word_wrap = true
            resident_mode = true
            unknown_key = "ignored"

            [window]
            cols = 120
            rows = 40

            [future_section]
            enabled = true
        "#;
        let cfg = AppConfig::from_toml(raw);
        assert_eq!(cfg.base_font_size, 22.0);
        assert!(!cfg.show_newline);
        assert!(!cfg.show_whitespace);
        assert!(cfg.word_wrap);
        assert!(cfg.resident_mode);
        assert_eq!(cfg.window_cols, 120);
        assert_eq!(cfg.window_rows, 40);

        // Out-of-range values are clamped cleanly
        let extreme = "[editor]\nbase_font_size = 999.0\n[window]\ncols = 5\nrows = 999\n";
        let clamped = AppConfig::from_toml(extreme);
        assert_eq!(clamped.base_font_size, MAX_FONT_SIZE);
        assert_eq!(clamped.window_cols, MIN_WINDOW_COLS);
        assert_eq!(clamped.window_rows, MAX_WINDOW_ROWS);
        // Omitted display options keep their defaults
        assert!(clamped.show_newline);
        assert!(clamped.show_whitespace);
        assert!(!clamped.word_wrap);
        assert!(!clamped.resident_mode);

        let too_small = "[editor]\nbase_font_size = 1.0\n";
        assert_eq!(AppConfig::from_toml(too_small).base_font_size, MIN_FONT_SIZE);
    }

    #[test]
    fn test_config_save_and_load_file_roundtrip() {
        let dir = std::env::temp_dir().join(format!("lz_editor_cfg_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("nested").join("config.toml");

        // Missing file falls back to defaults without error
        assert_eq!(AppConfig::load_from_path(&path), AppConfig::default());

        let custom = AppConfig {
            base_font_size: 20.0,
            window_cols: 100,
            window_rows: 36,
            show_newline: false,
            show_whitespace: true,
            show_line_numbers: false,
            word_wrap: true,
            resident_mode: true,
            def_files: vec![
                "~/.config/lz-editor/VZ.DEF".to_string(),
                "/opt/vz/CUSTOM.DEF".to_string(),
            ],
        };
        custom.save_to_path(&path).expect("save_to_path should succeed");
        assert!(path.exists());

        let loaded = AppConfig::load_from_path(&path);
        assert_eq!(loaded, custom);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_config_def_files_parse_and_resolve() {
        let toml = r#"
[macro]
def_files = ["VZ.DEF", '~/extra.def']
def_file = "/abs/third.def"
"#;
        let cfg = AppConfig::from_toml(toml);
        assert_eq!(
            cfg.def_files,
            vec!["VZ.DEF", "~/extra.def", "/abs/third.def"]
        );

        // Relative path resolves inside config_dir when present there
        let tmp = std::env::temp_dir().join(format!("lz_editor_def_res_{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp);
        let in_cfg_dir = tmp.join("CUSTOM_ONLY_IN_CFG.DEF");
        fs::write(&in_cfg_dir, "* C\n").expect("write dummy def");
        let resolved = AppConfig::resolve_def_path("CUSTOM_ONLY_IN_CFG.DEF", Some(&tmp));
        assert_eq!(resolved, in_cfg_dir);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_window_size_calculation_scales_monotonically() {
        let defs = FontDefinitions::default();
        let s_80x24 = measure_window_inner_size_for_fonts(&defs, 16.0, 80, 24);
        let s_80x30 = measure_window_inner_size_for_fonts(&defs, 16.0, 80, 30);
        let s_120x40 = measure_window_inner_size_for_fonts(&defs, 16.0, 120, 40);
        let s_big_font = measure_window_inner_size_for_fonts(&defs, 24.0, 80, 24);

        assert_eq!(s_80x24.x, s_80x30.x);
        assert!(s_80x30.y > s_80x24.y);
        assert!(s_120x40.x > s_80x24.x);
        assert!(s_120x40.y > s_80x30.y);
        assert!(s_big_font.x > s_80x24.x);
        assert!(s_big_font.y > s_80x24.y);
    }
}
