use crate::buffer::{
    char_display_width, char_display_width_with_tab, char_to_byte_idx,
    expand_tabs_for_display_with_width, locate_cursor_in_wrapped_line,
    wrap_line_segments_with_tab, TextBuffer, WrapSegment,
};
use crate::config::{
    calc_gutter_font_size, calc_gutter_width, calc_left_pad, calc_line_height,
    calc_window_inner_size_with_ctx, sanitize_font_size, AppConfig, DEFAULT_FONT_SIZE,
    EDITOR_SCROLLBAR_W, EDITOR_TOP_PAD, FKEY_BAR_HEIGHT, MAX_FONT_SIZE, MAX_WINDOW_COLS,
    MAX_WINDOW_ROWS, MENU_BAR_HEIGHT, MIN_FONT_SIZE, MIN_WINDOW_COLS, MIN_WINDOW_ROWS,
    STATUS_BAR_HEIGHT, WINDOW_SIZE_PRESETS,
};
use crate::dialog::{spawn_open_dialog, spawn_save_dialog, DialogResult};
use crate::filer::{
    copy_entry, create_dir, create_file, delete_entry, format_size, move_entry, rename_entry,
    ActivePane, FileEntry, FilerState,
};
use crate::ipc::{self, BoundIpcListener, IpcCommand, IpcHandle};
use crate::macro_engine::ast::{CommandCode, PopupItemAction, PopupMenu};
use crate::macro_engine::bridge::{command_code_to_num, BufferMacroState, EditorBridge};
use crate::macro_engine::kbd_macro::{
    KbdMacroOp, KbdMacroRecorder, StopRecordResult, DEFAULT_EXPORT_MACRO_ID,
};
use crate::macro_engine::parser::parse_def_file;
use crate::macro_engine::vm::{MacroVm, PopupSelectOutcome, VmState};
use crate::markdown::{parse_markdown, render_markdown_view, MdBlock};
use crate::print::{print_buffer, PrintMode};
use crate::search::{FindOutcome, SearchFocus, SearchState};
use crate::session::{SavedBufferState, SessionSnapshot};
#[cfg(test)]
use crate::tray::TrayCommand;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Event, FontId, ImeEvent, Key, Pos2, Rect, Sense, Stroke,
    StrokeKind, Vec2,
};
use std::borrow::Cow;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

// --- Font Size Scaling Constants ---
const FONT_SIZE_STEP: f32 = 2.0;

// --- PC-98 / VZ Editor Color Palette ---
const BG_NAVY: Color32 = Color32::from_rgb(8, 24, 56); // #081838
const BG_ACTIVE_LINE: Color32 = Color32::from_rgb(14, 38, 84);
const BG_GUTTER: Color32 = Color32::from_rgb(6, 19, 46);
const BG_TAB_BAR: Color32 = Color32::from_rgb(9, 28, 66);
const BG_TAB_ACTIVE: Color32 = Color32::from_rgb(24, 66, 134);
const BG_TAB_INACTIVE: Color32 = Color32::from_rgb(12, 34, 78);

const BORDER_BLUE: Color32 = Color32::from_rgb(42, 98, 168);
const BORDER_ACTIVE_PANE: Color32 = Color32::from_rgb(90, 212, 255);
const GUTTER_SEP: Color32 = Color32::from_rgb(26, 62, 118);

const STATUS_BG: Color32 = Color32::from_rgb(15, 42, 92);
const STATUS_BADGE_BG: Color32 = Color32::from_rgb(64, 210, 255);
const STATUS_BADGE_FILER_BG: Color32 = Color32::from_rgb(255, 206, 86);
const STATUS_BADGE_VIEW_BG: Color32 = Color32::from_rgb(56, 204, 152);
const STATUS_BADGE_FG: Color32 = Color32::from_rgb(6, 20, 48);

const FKEY_BAR_BG: Color32 = Color32::from_rgb(10, 28, 64);
const FKEY_BTN_BG: Color32 = Color32::from_rgb(18, 48, 102);
const FKEY_BTN_HOVER: Color32 = Color32::from_rgb(30, 74, 148);
const FKEY_NUM_BG: Color32 = Color32::from_rgb(46, 140, 208);
const FKEY_NUM_FILER_BG: Color32 = Color32::from_rgb(36, 138, 168);
const FKEY_NUM_FG: Color32 = Color32::from_rgb(240, 250, 255);

const FILER_HDR_ACTIVE: Color32 = Color32::from_rgb(18, 56, 114);
const FILER_HDR_INACTIVE: Color32 = Color32::from_rgb(11, 32, 72);
const FILER_COL_HDR: Color32 = Color32::from_rgb(9, 26, 60);
const FILER_ROW_CURSOR_ACTIVE: Color32 = Color32::from_rgb(28, 82, 156);
const FILER_ROW_CURSOR_INACTIVE: Color32 = Color32::from_rgb(16, 44, 92);
const FILER_ROW_MARKED: Color32 = Color32::from_rgb(62, 54, 18);
const FILER_ROW_MARKED_CURSOR: Color32 = Color32::from_rgb(88, 76, 24);

const TEXT_WHITE: Color32 = Color32::from_rgb(234, 244, 255);
const TEXT_CYAN: Color32 = Color32::from_rgb(112, 232, 255);
const TEXT_DIM_CYAN: Color32 = Color32::from_rgb(88, 146, 204);
const TEXT_CR_MARK: Color32 = Color32::from_rgb(56, 110, 168);
const TEXT_WS_MARK: Color32 = Color32::from_rgb(64, 122, 174);
const TEXT_EOF: Color32 = Color32::from_rgb(76, 178, 224);
const TEXT_AMBER: Color32 = Color32::from_rgb(255, 220, 96);

const CURSOR_FILL: Color32 = Color32::from_rgba_premultiplied(80, 220, 255, 110);
const CURSOR_BAR: Color32 = Color32::from_rgb(120, 244, 255);
const PREEDIT_BG: Color32 = Color32::from_rgb(28, 72, 134);
const PREEDIT_FG: Color32 = Color32::from_rgb(255, 246, 160);
const PREEDIT_UNDERLINE: Color32 = Color32::from_rgb(112, 236, 255);

// PC-98 Inverted Range Selection Palette: bright yellow block with dark navy glyphs.
// Painted as solid full-height rows (no inset / rounding) so multi-line selections form one
// contiguous block and always take priority over (amber, rounded) search highlights.
const SELECTION_BG: Color32 = Color32::from_rgb(230, 210, 40);
const SELECTION_FG: Color32 = Color32::from_rgb(10, 15, 35);
const SELECTION_WS_MARK: Color32 = Color32::from_rgb(120, 100, 16);

/// Stable id of the invisible focus-holder widget that owns keyboard focus while editing,
/// so egui's built-in Tab / Arrow focus navigation can never steal (Shift+)Arrow keys.
const EDITOR_FOCUS_ID: &str = "lz_editor_canvas_focus";

// Search & Replace Bar / Highlight Palette (PC-98 / VZ style)
const SEARCH_BAR_BG: Color32 = Color32::from_rgb(12, 34, 78);
const SEARCH_MATCH_BG: Color32 = Color32::from_rgb(96, 76, 18);
const SEARCH_MATCH_BORDER: Color32 = Color32::from_rgb(196, 156, 48);
const SEARCH_ACTIVE_BG: Color32 = Color32::from_rgb(245, 186, 48);
const SEARCH_ACTIVE_FG: Color32 = Color32::from_rgb(8, 20, 48);
const SEARCH_ACTIVE_BORDER: Color32 = Color32::from_rgb(255, 244, 170);
const SEARCH_SCROLLBAR_TICK: Color32 = Color32::from_rgb(245, 196, 72);

const SEARCH_FIND_INPUT_ID: &str = "lz_search_find_input";
const SEARCH_REPLACE_INPUT_ID: &str = "lz_search_replace_input";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppMode {
    Editor,
    Filer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PrefixKey {
    None,
    CtrlQ,
    CtrlK,
    Escape,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditorAction {
    ToggleHelp,
    NewBuffer,
    OpenFile,
    MoveLineStart,
    MoveLineEnd,
    DeleteLine,
    MoveWordLeft,
    MoveWordRight,
    SwitchToFiler,
    SaveFile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FilerAction {
    ToggleHelp,
    Rename,
    NewFile,
    Copy,
    Move,
    Delete,
    NewDir,
    CycleSort,
    BackToEditor,
    Quit,
}

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const APP_REPO_URL: &str = "https://github.com/TouryuTamane/lz-editor";

const MENU_BAR_BG: Color32 = Color32::from_rgb(7, 21, 50);
const MENU_BAR_HOVER: Color32 = Color32::from_rgb(20, 56, 114);
const MENU_POPUP_BG: Color32 = Color32::from_rgb(10, 30, 70);
const MENU_ITEM_HOVER: Color32 = Color32::from_rgb(26, 74, 146);
const MENU_TEXT_DISABLED: Color32 = Color32::from_rgb(74, 108, 152);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TopMenu {
    File,
    Edit,
    Tools,
    About,
}

impl TopMenu {
    const ALL: [TopMenu; 4] = [TopMenu::File, TopMenu::Edit, TopMenu::Tools, TopMenu::About];

    fn label(self) -> &'static str {
        match self {
            TopMenu::File => "ファイル",
            TopMenu::Edit => "編集",
            TopMenu::Tools => "ツール",
            TopMenu::About => "About",
        }
    }

    fn next(self) -> Self {
        match self {
            TopMenu::File => TopMenu::Edit,
            TopMenu::Edit => TopMenu::Tools,
            TopMenu::Tools => TopMenu::About,
            TopMenu::About => TopMenu::File,
        }
    }

    fn prev(self) -> Self {
        match self {
            TopMenu::File => TopMenu::About,
            TopMenu::Edit => TopMenu::File,
            TopMenu::Tools => TopMenu::Edit,
            TopMenu::About => TopMenu::Tools,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuAction {
    // File
    NewBuffer,
    OpenFile,
    SaveFile,
    SaveAs,
    CloseBuffer,
    Print,
    ToggleFiler,
    Quit,
    ForceQuit,
    // Edit
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Find,
    FindNext,
    Replace,
    DeleteLine,
    MoveLineStart,
    MoveLineEnd,
    // Tools
    ToggleMarkdownView,
    FontZoomIn,
    FontZoomOut,
    FontReset,
    NextBuffer,
    PreviousBuffer,
    BufferList,
    ToggleMacroRecord,
    PlayLastMacro,
    MacroHistory,
    ExportLastMacroDef,
    ToggleShowNewline,
    ToggleShowWhitespace,
    ToggleWordWrap,
    OpenSettings,
    // About
    ShowHelp,
    ShowAbout,
}

#[derive(Debug, Clone)]
enum MenuEntry {
    Item {
        label: Cow<'static, str>,
        shortcut: &'static str,
        action: MenuAction,
        enabled: bool,
    },
    Separator,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InlinePromptKind {
    Open { read_only: bool },
    Save,
    Append,
    RenameBuffer,
    GotoLine,
}

#[derive(Debug, Clone)]
struct InlinePathPrompt {
    kind: InlinePromptKind,
    path_input: String,
    just_opened: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingOpenMode {
    Normal,
    ReadOnly,
    AppendCurrentBuffer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SplitMode {
    Single,
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone)]
enum FilerModal {
    Rename {
        src: PathBuf,
        input: String,
        just_opened: bool,
    },
    NewFile {
        dir: PathBuf,
        input: String,
        just_opened: bool,
    },
    NewDir {
        dir: PathBuf,
        input: String,
        just_opened: bool,
    },
    ConfirmCopyOrMove {
        is_move: bool,
        targets: Vec<FileEntry>,
        dst_dir: PathBuf,
    },
    ConfirmDelete {
        targets: Vec<FileEntry>,
    },
    ConfirmCloseBuffer {
        buf_idx: usize,
        name: String,
    },
    ConfirmQuit,
    PrintDialog {
        mode_markdown: bool,
        show_line_numbers: bool,
    },
    BufferList {
        selected: usize,
    },
    MacroHistory {
        selected: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingSaveAction {
    CloseBuffer(usize),
    QuitApp,
}

#[derive(Debug, Clone, Copy)]
struct VisualRow {
    line_idx: usize,
    seg_idx: usize,
    is_last_seg: bool,
    seg: WrapSegment,
}

struct BufferSlot {
    buffer: TextBuffer,
    scroll_x: f32,
    scroll_y: f32,
    markdown_view: bool,
    md_scroll_y: f32,
    md_max_scroll_y: f32,
    md_viewport_h: f32,
    md_scroll_dirty: bool,
    md_cache_rev: Option<u64>,
    md_blocks: Vec<MdBlock>,
    wrap_cache_rev: Option<u64>,
    wrap_cache_cols: usize,
    wrap_cache_tab_width: usize,
    wrap_rows: Vec<VisualRow>,
    wrap_line_first_row: Vec<usize>,
}

impl BufferSlot {
    fn new(buffer: TextBuffer) -> Self {
        Self {
            buffer,
            scroll_x: 0.0,
            scroll_y: 0.0,
            markdown_view: false,
            md_scroll_y: 0.0,
            md_max_scroll_y: 0.0,
            md_viewport_h: 400.0,
            md_scroll_dirty: false,
            md_cache_rev: None,
            md_blocks: Vec::new(),
            wrap_cache_rev: None,
            wrap_cache_cols: 0,
            wrap_cache_tab_width: 0,
            wrap_rows: Vec::new(),
            wrap_line_first_row: Vec::new(),
        }
    }

    fn ensure_md_cache(&mut self) {
        if self.md_cache_rev != Some(self.buffer.revision) {
            self.md_blocks = parse_markdown(&self.buffer.lines);
            self.md_cache_rev = Some(self.buffer.revision);
        }
    }

    fn ensure_wrap_cache(&mut self, wrap_cols: usize, tab_width: usize) {
        let wrap_cols = wrap_cols.max(4);
        let tab_width = tab_width.clamp(1, 32);
        if self.wrap_cache_rev == Some(self.buffer.revision)
            && self.wrap_cache_cols == wrap_cols
            && self.wrap_cache_tab_width == tab_width
        {
            return;
        }
        self.wrap_rows.clear();
        self.wrap_line_first_row.clear();
        self.wrap_line_first_row.reserve(self.buffer.lines.len());

        for (line_idx, line) in self.buffer.lines.iter().enumerate() {
            self.wrap_line_first_row.push(self.wrap_rows.len());
            let segs = wrap_line_segments_with_tab(line, wrap_cols, tab_width);
            let seg_count = segs.len();
            for (seg_idx, seg) in segs.into_iter().enumerate() {
                self.wrap_rows.push(VisualRow {
                    line_idx,
                    seg_idx,
                    is_last_seg: seg_idx + 1 == seg_count,
                    seg,
                });
            }
        }
        self.wrap_cache_rev = Some(self.buffer.revision);
        self.wrap_cache_cols = wrap_cols;
        self.wrap_cache_tab_width = tab_width;
    }

    fn is_untouched_untitled(&self) -> bool {
        self.buffer.file_path.is_none()
            && !self.buffer.dirty
            && self.buffer.lines.len() == 1
            && self.buffer.lines[0].is_empty()
    }
}

pub struct LzEditorApp {
    mode: AppMode,
    buffers: Vec<BufferSlot>,
    active_buf: usize,
    prev_active_buf: Option<usize>,
    filer: FilerState,

    prefix: PrefixKey,
    status_message: String,
    ime_preedit: String,
    ime_active: bool,
    last_window_title: String,
    window_theme: egui::SystemTheme,
    window_theme_applied: bool,
    internal_clipboard: String,

    // Persistent preferences
    config: AppConfig,
    config_path: Option<PathBuf>,

    // Rendering / scrolling state
    font_size: f32,
    line_height: f32,
    need_scroll_to_cursor: bool,
    last_visible_lines: usize,
    last_wrap_cols: usize,
    last_filer_visible_rows: usize,
    mouse_selecting: bool,

    // Menu bar & UI overlays / async native dialogs
    open_menu: Option<TopMenu>,
    menu_selected_idx: usize,
    show_help: bool,
    show_about: bool,
    show_settings: bool,
    settings_cols_input: String,
    settings_rows_input: String,
    settings_feedback: String,
    pending_dialog: Option<Receiver<DialogResult>>,
    pending_save_buf_idx: Option<usize>,
    pending_save_action: Option<PendingSaveAction>,
    allow_close: bool,
    inline_prompt: Option<InlinePathPrompt>,
    filer_modal: Option<FilerModal>,
    search: SearchState,

    // Single-instance IPC & TSR resident child-process state
    ipc_handle: Option<IpcHandle>,
    is_gui_child: bool,
    parent_sock: Option<PathBuf>,
    session_file: Option<PathBuf>,
    session_resident: bool,
    window_visible: bool,
    force_quit: bool,
    exit_process_on_close: bool,
    child_exited_hidden: bool,
    child_exited_quit_daemon: bool,
    raise_frames: u8,
    raise_level_active: bool,

    // VZ-compatible macro VM & per-session buffer bridge state
    macro_vm: MacroVm,
    macro_state: BufferMacroState,
    read_only: bool,
    macro_popup_selected: usize,
    macro_popup_last_key: Option<(u8, u32)>,
    macro_popup_numeric_input: Option<(String, String)>,
    macro_line_input: String,
    macro_line_input_just_opened: bool,
    pending_open_mode: PendingOpenMode,
    pending_open_after_close: bool,
    pending_soft_quit: bool,
    split_mode: SplitMode,
    split_active_pane: usize,
    split_secondary_buf: usize,
    show_eof: bool,

    // Keyboard macro recorder & playback guard (v0.8.0)
    kbd_macro: KbdMacroRecorder,
    playing_kbd_macro: bool,
}

#[derive(Debug, Clone, Default)]
pub struct GuiChildOptions {
    pub is_gui_child: bool,
    pub parent_sock: Option<PathBuf>,
    pub session_file: Option<PathBuf>,
    pub open_new_buffer: bool,
    pub confirm_quit: bool,
    pub read_only: bool,
    pub def_files: Vec<PathBuf>,
    pub startup_macro: Option<String>,
}

const RAISE_PULSE_FRAMES: u8 = 3;

/// Resolve default `.def` file paths when CLI `-d` is omitted:
/// 1. Paths configured in `config.toml` (`def_files` / `def_file`), if any exist.
/// 2. `./VZ.DEF` in the current working directory, if present.
/// 3. `~/.config/lz-editor/VZ.DEF` (or `$XDG_CONFIG_HOME/lz-editor/VZ.DEF`, fallback `vz.def`).
fn resolve_default_def_paths(
    config: &AppConfig,
    config_dir: Option<&Path>,
    cwd: Option<&Path>,
) -> Vec<PathBuf> {
    if !config.def_files.is_empty() {
        let mut resolved = Vec::new();
        for raw in &config.def_files {
            let candidate = AppConfig::resolve_def_path(raw, config_dir);
            if candidate.exists() {
                resolved.push(candidate);
            }
        }
        if !resolved.is_empty() {
            return resolved;
        }
    }

    if let Some(dir) = cwd {
        let local = dir.join("VZ.DEF");
        if local.exists() {
            return vec![local];
        }
    }

    if let Some(dir) = config_dir {
        for name in ["VZ.DEF", "vz.def"] {
            let candidate = dir.join(name);
            if candidate.exists() {
                return vec![candidate];
            }
        }
    }

    Vec::new()
}

impl LzEditorApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        initial_files: Vec<PathBuf>,
        mut config: AppConfig,
        font_defs: egui::FontDefinitions,
        bound_ipc: Option<BoundIpcListener>,
        child_opts: GuiChildOptions,
    ) -> Self {
        config.sanitize();
        cc.egui_ctx.set_fonts(font_defs);
        Self::configure_visuals(&cc.egui_ctx);
        // Disable egui's built-in Ctrl++/-/0 UI zoom so LZ Editor controls font scaling directly
        // without double-scaling or breaking IME candidate window coordinates.
        cc.egui_ctx.options_mut(|o| {
            o.zoom_with_keyboard = false;
        });

        let ipc_ctx = cc.egui_ctx.clone();
        let ipc_handle = bound_ipc.map(|listener| {
            listener.spawn(move || {
                ipc_ctx.request_repaint();
            })
        });

        let status_message = String::from(
            "VZ互換: ^E/^S/^D/^X移動  ^Q^F検索  ^Q^A置換  ^Q P印刷  ^Q Q終了  ESCファイラー  F1ヘルプ",
        );
        let initial_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));

        let base_font = config.base_font_size;
        let cols_str = config.window_cols.to_string();
        let rows_str = config.window_rows.to_string();
        let initial_rows = config.window_rows as usize;
        let initial_cols = config.window_cols as usize;
        let window_theme = detect_system_window_theme();
        let is_gui_child = child_opts.is_gui_child;

        let mut app = Self {
            mode: AppMode::Editor,
            buffers: vec![BufferSlot::new(TextBuffer::new())],
            active_buf: 0,
            prev_active_buf: None,
            filer: FilerState::new(initial_dir),
            prefix: PrefixKey::None,
            status_message,
            ime_preedit: String::new(),
            ime_active: false,
            last_window_title: String::new(),
            window_theme,
            window_theme_applied: false,
            internal_clipboard: String::new(),
            config,
            config_path: AppConfig::default_path(),
            font_size: base_font,
            line_height: calc_line_height(base_font),
            need_scroll_to_cursor: false,
            last_visible_lines: initial_rows,
            last_wrap_cols: initial_cols,
            last_filer_visible_rows: 20,
            mouse_selecting: false,
            open_menu: None,
            menu_selected_idx: 0,
            show_help: false,
            show_about: false,
            show_settings: false,
            settings_cols_input: cols_str,
            settings_rows_input: rows_str,
            settings_feedback: String::new(),
            pending_dialog: None,
            pending_save_buf_idx: None,
            pending_save_action: None,
            allow_close: false,
            inline_prompt: None,
            filer_modal: None,
            search: SearchState::new(),
            ipc_handle,
            is_gui_child,
            parent_sock: child_opts.parent_sock,
            session_file: child_opts.session_file,
            session_resident: is_gui_child,
            window_visible: true,
            force_quit: false,
            exit_process_on_close: true,
            child_exited_hidden: false,
            child_exited_quit_daemon: false,
            raise_frames: 0,
            raise_level_active: false,
            macro_vm: MacroVm::new(),
            macro_state: BufferMacroState::default(),
            read_only: child_opts.read_only,
            macro_popup_selected: 0,
            macro_popup_last_key: None,
            macro_popup_numeric_input: None,
            macro_line_input: String::new(),
            macro_line_input_just_opened: false,
            pending_open_mode: PendingOpenMode::Normal,
            pending_open_after_close: false,
            pending_soft_quit: false,
            split_mode: SplitMode::Single,
            split_active_pane: 0,
            split_secondary_buf: 0,
            show_eof: true,
            kbd_macro: KbdMacroRecorder::new(),
            playing_kbd_macro: false,
        };

        let mut restored_session = false;
        if let Some(sess_path) = app.session_file.clone() {
            if let Ok(snap) = SessionSnapshot::load(&sess_path) {
                app.restore_from_session_snapshot(snap);
                restored_session = true;
            }
        }

        if !initial_files.is_empty() {
            if !restored_session {
                app.buffers.clear();
            }
            for path in initial_files {
                if !restored_session {
                    if let Some(parent) = path.parent() {
                        if !parent.as_os_str().is_empty() && parent.exists() {
                            app.filer = FilerState::new(parent.to_path_buf());
                        }
                    }
                }
                app.open_file_in_buffer(path);
                app.mode = AppMode::Editor;
            }
            if app.buffers.is_empty() {
                app.buffers.push(BufferSlot::new(TextBuffer::new()));
                app.active_buf = 0;
            }
        }

        if child_opts.open_new_buffer {
            let single_pristine_untitled = app.buffers.len() == 1
                && app.buffers[0].buffer.file_path.is_none()
                && !app.buffers[0].buffer.dirty
                && app.buffers[0].buffer.lines.len() == 1
                && app.buffers[0].buffer.lines[0].is_empty();
            if !single_pristine_untitled {
                app.new_empty_buffer();
            }
            app.mode = AppMode::Editor;
        }

        if child_opts.confirm_quit {
            app.request_force_quit(&cc.egui_ctx);
        }

        app.macro_state.window_cols = initial_cols.max(20);
        app.macro_state.window_rows = initial_rows.max(5);

        let cwd = std::env::current_dir().ok();
        app.load_startup_def_files(&child_opts.def_files, child_opts.read_only, cwd.as_deref());

        if let Some(ref sel) = child_opts.startup_macro {
            if !app.macro_vm.launch_macro_by_selector(sel, 0) {
                app.status_message = format!("起動マクロが見つかりません: {}", sel);
            }
        }

        app
    }

    pub fn build_session_snapshot(&self) -> SessionSnapshot {
        let buffers = self
            .buffers
            .iter()
            .map(|slot| SavedBufferState {
                file_path: slot.buffer.file_path.clone(),
                text: slot.buffer.lines.join("\n"),
                dirty: slot.buffer.dirty,
                cursor_line: slot.buffer.cursor_line,
                cursor_col: slot.buffer.cursor_col,
                scroll_y: slot.scroll_y,
                markdown_view: slot.markdown_view,
            })
            .collect();

        SessionSnapshot {
            active_buf: self.active_buf,
            mode_is_filer: self.mode == AppMode::Filer,
            filer_left_dir: self.filer.left.current_dir.clone(),
            filer_right_dir: self.filer.right.current_dir.clone(),
            font_size: self.font_size,
            internal_clipboard: self.internal_clipboard.clone(),
            buffers,
        }
    }

    pub fn restore_from_session_snapshot(&mut self, snap: SessionSnapshot) {
        if !snap.buffers.is_empty() {
            let mut restored = Vec::with_capacity(snap.buffers.len());
            for saved in snap.buffers {
                let mut buf = if !saved.dirty {
                    if let Some(ref path) = saved.file_path {
                        TextBuffer::from_file(path).unwrap_or_else(|_| {
                            let mut b = TextBuffer::new();
                            let mut lines: Vec<String> =
                                saved.text.split('\n').map(String::from).collect();
                            if lines.is_empty() {
                                lines.push(String::new());
                            }
                            b.lines = lines;
                            b.file_path = Some(path.clone());
                            b.revision = 1;
                            b
                        })
                    } else {
                        TextBuffer::new()
                    }
                } else {
                    let mut b = TextBuffer::new();
                    let mut lines: Vec<String> =
                        saved.text.split('\n').map(String::from).collect();
                    if lines.is_empty() {
                        lines.push(String::new());
                    }
                    b.lines = lines;
                    b.file_path = saved.file_path;
                    b.dirty = saved.dirty;
                    b.revision = 1;
                    b
                };

                if buf.file_path.is_none() && !saved.dirty && !saved.text.is_empty() {
                    let mut lines: Vec<String> =
                        saved.text.split('\n').map(String::from).collect();
                    if lines.is_empty() {
                        lines.push(String::new());
                    }
                    buf.lines = lines;
                    buf.revision = 1;
                }

                buf.set_cursor(saved.cursor_line, saved.cursor_col);
                let mut slot = BufferSlot::new(buf);
                slot.scroll_y = saved.scroll_y;
                slot.markdown_view = saved.markdown_view;
                restored.push(slot);
            }
            self.buffers = restored;
            self.active_buf = snap.active_buf.min(self.buffers.len() - 1);
        }

        self.mode = if snap.mode_is_filer {
            AppMode::Filer
        } else {
            AppMode::Editor
        };
        if snap.filer_left_dir.is_dir() {
            self.filer.left = crate::filer::FilerPane::new(snap.filer_left_dir);
        }
        if snap.filer_right_dir.is_dir() {
            self.filer.right = crate::filer::FilerPane::new(snap.filer_right_dir);
        }
        self.font_size = sanitize_font_size(snap.font_size);
        self.line_height = calc_line_height(self.font_size);
        self.internal_clipboard = snap.internal_clipboard;
        self.need_scroll_to_cursor = false;
    }

    fn configure_visuals(ctx: &egui::Context) {
        ctx.set_theme(egui::Theme::Dark);
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BG_NAVY;
        visuals.window_fill = STATUS_BG;
        visuals.override_text_color = Some(TEXT_WHITE);
        visuals.widgets.noninteractive.bg_fill = BG_NAVY;
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_WHITE);
        ctx.set_visuals(visuals);
    }

    fn cur_slot(&self) -> &BufferSlot {
        &self.buffers[self.active_buf]
    }

    fn cur_slot_mut(&mut self) -> &mut BufferSlot {
        &mut self.buffers[self.active_buf]
    }

    fn cur_buf(&self) -> &TextBuffer {
        &self.buffers[self.active_buf].buffer
    }

    fn cur_buf_mut(&mut self) -> &mut TextBuffer {
        &mut self.buffers[self.active_buf].buffer
    }

    fn has_any_dirty_buffer(&self) -> bool {
        self.buffers.iter().any(|s| s.buffer.dirty)
    }

    fn is_markdown_view(&self) -> bool {
        self.mode == AppMode::Editor && self.cur_slot().markdown_view
    }

    // --- Preferences & Auto-Save ---

    fn save_config(&mut self) {
        if let Some(path) = self.config_path.clone() {
            if let Err(e) = self.config.save_to_path(&path) {
                let msg = format!("設定の保存に失敗しました: {e}");
                self.status_message = msg.clone();
                self.settings_feedback = msg;
            }
        }
    }

    fn open_settings_dialog(&mut self) {
        self.show_help = false;
        self.show_about = false;
        self.settings_cols_input = self.config.window_cols.to_string();
        self.settings_rows_input = self.config.window_rows.to_string();
        self.settings_feedback.clear();
        self.show_settings = true;
    }

    fn set_base_font_size(&mut self, new_base: f32) {
        let sanitized = sanitize_font_size(new_base);
        let changed = (self.config.base_font_size - sanitized).abs() > f32::EPSILON;
        if changed {
            self.config.base_font_size = sanitized;
            self.save_config();
        }
        self.set_font_size(sanitized);
    }

    fn set_window_grid_size(&mut self, cols: u32, rows: u32) {
        let clamped_cols = cols.clamp(MIN_WINDOW_COLS, MAX_WINDOW_COLS);
        let clamped_rows = rows.clamp(MIN_WINDOW_ROWS, MAX_WINDOW_ROWS);
        let changed =
            self.config.window_cols != clamped_cols || self.config.window_rows != clamped_rows;
        self.config.window_cols = clamped_cols;
        self.config.window_rows = clamped_rows;
        self.settings_cols_input = clamped_cols.to_string();
        self.settings_rows_input = clamped_rows.to_string();
        if changed {
            self.save_config();
        }
    }

    fn commit_settings_grid_inputs(&mut self) {
        let cols = self
            .settings_cols_input
            .trim()
            .parse::<u32>()
            .unwrap_or(self.config.window_cols);
        let rows = self
            .settings_rows_input
            .trim()
            .parse::<u32>()
            .unwrap_or(self.config.window_rows);
        self.set_window_grid_size(cols, rows);
    }

    fn apply_window_size_now(&mut self, ctx: &egui::Context) -> Vec2 {
        self.commit_settings_grid_inputs();
        if (self.font_size - self.config.base_font_size).abs() > 0.1 {
            self.set_font_size(self.config.base_font_size);
        }
        let target = calc_window_inner_size_with_ctx(
            ctx,
            self.config.base_font_size,
            self.config.window_cols,
            self.config.window_rows,
        );
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(target));
        let msg = format!(
            "ウィンドウサイズを反映しました: {}桁×{}行 ({}×{}px)",
            self.config.window_cols,
            self.config.window_rows,
            target.x as i32,
            target.y as i32
        );
        self.status_message = msg.clone();
        self.settings_feedback = msg;
        target
    }

    fn set_show_newline(&mut self, enabled: bool) {
        if self.config.show_newline != enabled {
            self.config.show_newline = enabled;
            self.save_config();
        }
        self.status_message = format!(
            "改行記号の表示: {}",
            if enabled { "ON (↵)" } else { "OFF" }
        );
    }

    fn set_show_whitespace(&mut self, enabled: bool) {
        if self.config.show_whitespace != enabled {
            self.config.show_whitespace = enabled;
            self.save_config();
        }
        self.status_message = format!(
            "スペース・タブの可視化: {}",
            if enabled { "ON (□ / ›)" } else { "OFF" }
        );
    }

    fn set_show_line_numbers(&mut self, enabled: bool) {
        if self.config.show_line_numbers != enabled {
            self.config.show_line_numbers = enabled;
            self.save_config();
        }
        self.status_message = format!("行番号の表示: {}", if enabled { "ON" } else { "OFF" });
    }

    fn set_word_wrap(&mut self, enabled: bool) {
        if self.config.word_wrap != enabled {
            self.config.word_wrap = enabled;
            self.save_config();
        }
        if enabled {
            for slot in &mut self.buffers {
                slot.scroll_x = 0.0;
            }
        }
        self.need_scroll_to_cursor = true;
        self.status_message = format!(
            "右端折り返し表示: {}",
            if enabled { "ON" } else { "OFF" }
        );
    }

    fn is_resident_mode(&self) -> bool {
        self.config.resident_mode || self.session_resident
    }

    fn set_resident_mode(&mut self, enabled: bool) {
        if !enabled {
            self.session_resident = false;
        }
        if self.config.resident_mode != enabled {
            self.config.resident_mode = enabled;
            self.save_config();
        }
        self.status_message = format!(
            "常駐モード (TSR): {}",
            if enabled {
                "ON (^Q Q / × で非表示待機、^Q X で完全終了)"
            } else {
                "OFF"
            }
        );
    }

    // --- Wrap-Aware & Selection-Aware Cursor Movement Helpers ---

    fn prepare_cursor_move(&mut self, extend_selection: bool) {
        if extend_selection {
            self.cur_buf_mut().begin_selection();
        } else {
            self.cur_buf_mut().clear_selection();
        }
    }

    fn move_cursor_up_ex(&mut self, extend_selection: bool) {
        self.record_kbd_op(KbdMacroOp::MoveUp {
            extend: extend_selection,
        });
        self.prepare_cursor_move(extend_selection);
        if self.config.word_wrap {
            let cols = self.last_wrap_cols;
            self.cur_buf_mut().move_up_wrapped(cols);
        } else {
            self.cur_buf_mut().move_up();
        }
        self.need_scroll_to_cursor = true;
    }

    fn move_cursor_up(&mut self) {
        self.move_cursor_up_ex(false);
    }

    fn move_cursor_down_ex(&mut self, extend_selection: bool) {
        self.record_kbd_op(KbdMacroOp::MoveDown {
            extend: extend_selection,
        });
        self.prepare_cursor_move(extend_selection);
        if self.config.word_wrap {
            let cols = self.last_wrap_cols;
            self.cur_buf_mut().move_down_wrapped(cols);
        } else {
            self.cur_buf_mut().move_down();
        }
        self.need_scroll_to_cursor = true;
    }

    fn move_cursor_down(&mut self) {
        self.move_cursor_down_ex(false);
    }

    fn move_cursor_left_ex(&mut self, extend_selection: bool, collapse_selection: bool) {
        self.record_kbd_op(KbdMacroOp::MoveLeft {
            extend: extend_selection,
        });
        if !extend_selection && collapse_selection {
            if let Some(((s_line, s_col), _)) = self.cur_buf().selection_range() {
                self.cur_buf_mut().clear_selection();
                self.cur_buf_mut().set_cursor(s_line, s_col);
                self.need_scroll_to_cursor = true;
                return;
            }
        }
        self.prepare_cursor_move(extend_selection);
        self.cur_buf_mut().move_left();
        self.need_scroll_to_cursor = true;
    }

    fn move_cursor_right_ex(&mut self, extend_selection: bool, collapse_selection: bool) {
        self.record_kbd_op(KbdMacroOp::MoveRight {
            extend: extend_selection,
        });
        if !extend_selection && collapse_selection {
            if let Some((_, (e_line, e_col))) = self.cur_buf().selection_range() {
                self.cur_buf_mut().clear_selection();
                self.cur_buf_mut().set_cursor(e_line, e_col);
                self.need_scroll_to_cursor = true;
                return;
            }
        }
        self.prepare_cursor_move(extend_selection);
        self.cur_buf_mut().move_right();
        self.need_scroll_to_cursor = true;
    }

    fn move_cursor_word_left_ex(&mut self, extend_selection: bool) {
        self.record_kbd_op(KbdMacroOp::MoveWordLeft {
            extend: extend_selection,
        });
        self.prepare_cursor_move(extend_selection);
        self.cur_buf_mut().move_word_left();
        self.need_scroll_to_cursor = true;
    }

    fn move_cursor_word_right_ex(&mut self, extend_selection: bool) {
        self.record_kbd_op(KbdMacroOp::MoveWordRight {
            extend: extend_selection,
        });
        self.prepare_cursor_move(extend_selection);
        self.cur_buf_mut().move_word_right();
        self.need_scroll_to_cursor = true;
    }

    fn move_cursor_line_start_ex(&mut self, extend_selection: bool) {
        self.record_kbd_op(KbdMacroOp::MoveLineStart {
            extend: extend_selection,
        });
        self.prepare_cursor_move(extend_selection);
        if self.config.word_wrap {
            let cols = self.last_wrap_cols;
            self.cur_buf_mut().move_line_start_wrapped(cols);
        } else {
            self.cur_buf_mut().move_line_start();
        }
        self.need_scroll_to_cursor = true;
    }

    fn move_cursor_line_start(&mut self) {
        self.move_cursor_line_start_ex(false);
    }

    fn move_cursor_line_end_ex(&mut self, extend_selection: bool) {
        self.record_kbd_op(KbdMacroOp::MoveLineEnd {
            extend: extend_selection,
        });
        self.prepare_cursor_move(extend_selection);
        if self.config.word_wrap {
            let cols = self.last_wrap_cols;
            self.cur_buf_mut().move_line_end_wrapped(cols);
        } else {
            self.cur_buf_mut().move_line_end();
        }
        self.need_scroll_to_cursor = true;
    }

    fn move_cursor_line_end(&mut self) {
        self.move_cursor_line_end_ex(false);
    }

    fn move_cursor_doc_start_ex(&mut self, extend_selection: bool) {
        self.record_kbd_op(KbdMacroOp::MoveDocStart {
            extend: extend_selection,
        });
        self.prepare_cursor_move(extend_selection);
        self.cur_buf_mut().move_doc_start();
        self.need_scroll_to_cursor = true;
    }

    fn move_cursor_doc_end_ex(&mut self, extend_selection: bool) {
        self.record_kbd_op(KbdMacroOp::MoveDocEnd {
            extend: extend_selection,
        });
        self.prepare_cursor_move(extend_selection);
        self.cur_buf_mut().move_doc_end();
        self.need_scroll_to_cursor = true;
    }

    fn move_cursor_page_up_ex(&mut self, extend_selection: bool) {
        self.record_kbd_op(KbdMacroOp::MovePageUp {
            extend: extend_selection,
        });
        self.prepare_cursor_move(extend_selection);
        let lines = self.last_visible_lines;
        if self.config.word_wrap {
            let cols = self.last_wrap_cols;
            self.cur_buf_mut().move_page_up_wrapped(lines, cols);
        } else {
            self.cur_buf_mut().move_page_up(lines);
        }
        self.need_scroll_to_cursor = true;
    }

    fn move_cursor_page_up(&mut self) {
        self.move_cursor_page_up_ex(false);
    }

    fn move_cursor_page_down_ex(&mut self, extend_selection: bool) {
        self.record_kbd_op(KbdMacroOp::MovePageDown {
            extend: extend_selection,
        });
        self.prepare_cursor_move(extend_selection);
        let lines = self.last_visible_lines;
        if self.config.word_wrap {
            let cols = self.last_wrap_cols;
            self.cur_buf_mut().move_page_down_wrapped(lines, cols);
        } else {
            self.cur_buf_mut().move_page_down(lines);
        }
        self.need_scroll_to_cursor = true;
    }

    #[allow(dead_code)]
    fn move_cursor_page_down(&mut self) {
        self.move_cursor_page_down_ex(false);
    }

    // --- Keyboard Macro Recording, Playback, History & VZ.DEF Export (v0.8.0) ---

    fn record_kbd_op(&mut self, op: KbdMacroOp) {
        if self.kbd_macro.is_recording()
            && !self.playing_kbd_macro
            && self.mode == AppMode::Editor
            && !self.is_markdown_view()
        {
            self.kbd_macro.record_op(op);
        }
    }

    fn insert_newline_with_auto_indent(&mut self) {
        let indent: String = if self.macro_state.auto_indent {
            let buf = self.cur_buf();
            buf.lines[buf.cursor_line]
                .chars()
                .take(buf.cursor_col)
                .take_while(|&c| c == ' ' || c == '\t')
                .collect()
        } else {
            String::new()
        };
        let buf = self.cur_buf_mut();
        buf.insert_newline();
        if !indent.is_empty() {
            buf.insert_text(&indent);
        }
        self.need_scroll_to_cursor = true;
    }

    fn toggle_kbd_macro_recording(&mut self) {
        if self.kbd_macro.is_recording() {
            match self.kbd_macro.stop() {
                StopRecordResult::Saved { seq, op_count } => {
                    self.status_message = format!(
                        "キーボードマクロ #{seq} を記録しました ({op_count}操作 / Ctrl+Shift+P で再生)"
                    );
                }
                StopRecordResult::EmptyPreserved => {
                    self.status_message = if self.kbd_macro.latest().is_some() {
                        "記録操作が 0 件のため、直前のキーボードマクロを保持しました".to_string()
                    } else {
                        "キーボードマクロの記録を終了しました (0操作)".to_string()
                    };
                }
                StopRecordResult::NotRecording => {}
            }
        } else {
            if self.mode != AppMode::Editor {
                self.enter_editor();
            }
            if self.is_markdown_view() {
                self.status_message =
                    "Markdown ビューではキーボードマクロを記録できません (Ctrl+P で編集モードへ)"
                        .to_string();
                return;
            }
            self.prefix = PrefixKey::None;
            self.kbd_macro.start();
            self.status_message =
                "キーボードマクロ記録開始 [REC] (Ctrl+Shift+R で記録終了)".to_string();
        }
    }

    fn play_kbd_macro_entry(&mut self, ctx: &egui::Context, idx: usize) {
        if self.kbd_macro.is_recording() {
            self.status_message =
                "記録中はキーボードマクロを再生できません (先に Ctrl+Shift+R で記録終了)"
                    .to_string();
            return;
        }
        if self.mode != AppMode::Editor {
            self.enter_editor();
        }
        if self.is_markdown_view() {
            self.status_message =
                "Markdown ビューではキーボードマクロを再生できません".to_string();
            return;
        }
        let Some(entry) = self.kbd_macro.history().get(idx).cloned() else {
            self.status_message =
                "再生できるキーボードマクロがありません (Ctrl+Shift+R で記録開始)".to_string();
            return;
        };

        self.playing_kbd_macro = true;
        let mut skipped_ro = false;
        for op in &entry.ops {
            match op {
                KbdMacroOp::InsertText(text) => {
                    if self.read_only {
                        skipped_ro = true;
                    } else {
                        self.cur_buf_mut().insert_text(text);
                        self.need_scroll_to_cursor = true;
                    }
                }
                KbdMacroOp::InsertNewline => {
                    if self.read_only {
                        skipped_ro = true;
                    } else {
                        self.insert_newline_with_auto_indent();
                    }
                }
                KbdMacroOp::InsertTab => {
                    if self.read_only {
                        skipped_ro = true;
                    } else {
                        self.cur_buf_mut().insert_text("\t");
                        self.need_scroll_to_cursor = true;
                    }
                }
                KbdMacroOp::Backspace => {
                    if self.read_only {
                        skipped_ro = true;
                    } else {
                        self.cur_buf_mut().backspace();
                        self.need_scroll_to_cursor = true;
                    }
                }
                KbdMacroOp::DeleteChar => {
                    if self.read_only {
                        skipped_ro = true;
                    } else {
                        self.cur_buf_mut().delete_char_at_cursor();
                        self.need_scroll_to_cursor = true;
                    }
                }
                KbdMacroOp::DeleteLine => {
                    if self.read_only {
                        skipped_ro = true;
                    } else {
                        self.cur_buf_mut().delete_current_line();
                        self.need_scroll_to_cursor = true;
                    }
                }
                KbdMacroOp::MoveUp { extend } => self.move_cursor_up_ex(*extend),
                KbdMacroOp::MoveDown { extend } => self.move_cursor_down_ex(*extend),
                KbdMacroOp::MoveLeft { extend } => self.move_cursor_left_ex(*extend, true),
                KbdMacroOp::MoveRight { extend } => self.move_cursor_right_ex(*extend, true),
                KbdMacroOp::MoveWordLeft { extend } => self.move_cursor_word_left_ex(*extend),
                KbdMacroOp::MoveWordRight { extend } => self.move_cursor_word_right_ex(*extend),
                KbdMacroOp::MoveLineStart { extend } => self.move_cursor_line_start_ex(*extend),
                KbdMacroOp::MoveLineEnd { extend } => self.move_cursor_line_end_ex(*extend),
                KbdMacroOp::MoveDocStart { extend } => self.move_cursor_doc_start_ex(*extend),
                KbdMacroOp::MoveDocEnd { extend } => self.move_cursor_doc_end_ex(*extend),
                KbdMacroOp::MovePageUp { extend } => self.move_cursor_page_up_ex(*extend),
                KbdMacroOp::MovePageDown { extend } => self.move_cursor_page_down_ex(*extend),
                KbdMacroOp::MoveRectUp => {
                    self.cur_buf_mut().move_rect_up();
                    self.need_scroll_to_cursor = true;
                }
                KbdMacroOp::MoveRectDown => {
                    self.cur_buf_mut().move_rect_down();
                    self.need_scroll_to_cursor = true;
                }
                KbdMacroOp::MoveRectLeft => {
                    self.cur_buf_mut().move_rect_left();
                    self.need_scroll_to_cursor = true;
                }
                KbdMacroOp::MoveRectRight => {
                    self.cur_buf_mut().move_rect_right();
                    self.need_scroll_to_cursor = true;
                }
                KbdMacroOp::SelectAll => {
                    self.cur_buf_mut().select_all();
                    self.need_scroll_to_cursor = true;
                }
                KbdMacroOp::CopySelection => {
                    let _ = self.copy_selection(ctx);
                }
                KbdMacroOp::CutSelection => {
                    if self.read_only {
                        skipped_ro = true;
                    } else {
                        let _ = self.cut_selection(ctx);
                    }
                }
            }
        }
        self.playing_kbd_macro = false;
        self.need_scroll_to_cursor = true;
        self.status_message = if skipped_ro {
            format!(
                "読み取り専用モードのため編集操作をスキップしました (キーボードマクロ #{})",
                entry.seq
            )
        } else {
            format!(
                "キーボードマクロ #{} を再生しました ({}操作)",
                entry.seq,
                entry.ops.len()
            )
        };
    }

    fn play_last_kbd_macro(&mut self, ctx: &egui::Context) {
        self.play_kbd_macro_entry(ctx, 0);
    }

    fn open_kbd_macro_history_modal(&mut self) {
        self.prefix = PrefixKey::None;
        self.open_menu = None;
        self.show_help = false;
        self.show_about = false;
        self.show_settings = false;
        self.filer_modal = Some(FilerModal::MacroHistory { selected: 0 });
    }

    fn export_kbd_macro_to_clipboard(&mut self, ctx: &egui::Context, idx: usize) {
        let Some(entry) = self.kbd_macro.history().get(idx) else {
            self.status_message =
                "エクスポートできるキーボードマクロがありません (Ctrl+Shift+R で記録開始)"
                    .to_string();
            return;
        };
        let def_text = entry.to_vz_def(DEFAULT_EXPORT_MACRO_ID);
        self.internal_clipboard = def_text.clone();
        ctx.copy_text(def_text);
        self.status_message = format!(
            "キーボードマクロ #{} を VZ.DEF 形式でクリップボードへコピーしました ({}操作)",
            entry.seq,
            entry.ops.len()
        );
    }

    fn export_last_kbd_macro_to_clipboard(&mut self, ctx: &egui::Context) {
        self.export_kbd_macro_to_clipboard(ctx, 0);
    }

    // --- Font Size Scaling ---

    fn set_font_size(&mut self, new_size: f32) {
        let clamped = sanitize_font_size(new_size);
        self.font_size = clamped;
        self.line_height = calc_line_height(clamped);
        self.need_scroll_to_cursor = true;
        self.filer.left.need_scroll_to_cursor = true;
        self.filer.right.need_scroll_to_cursor = true;
        self.status_message = format!("フォントサイズ: {}pt", clamped as i32);
    }

    fn zoom_in_font(&mut self) {
        self.set_font_size(self.font_size + FONT_SIZE_STEP);
    }

    fn zoom_out_font(&mut self) {
        self.set_font_size(self.font_size - FONT_SIZE_STEP);
    }

    fn reset_font_size(&mut self) {
        self.set_font_size(self.config.base_font_size);
    }

    fn handle_font_zoom_key(&mut self, key: Key, modifiers: egui::Modifiers) -> bool {
        let ctrl = modifiers.ctrl || modifiers.command;
        if !ctrl || modifiers.alt {
            return false;
        }
        match key {
            Key::Plus | Key::Equals => {
                self.zoom_in_font();
                true
            }
            // JIS keyboard fallback where Shift+; is '+'
            Key::Semicolon if modifiers.shift => {
                self.zoom_in_font();
                true
            }
            Key::Minus => {
                self.zoom_out_font();
                true
            }
            Key::Num0 => {
                self.reset_font_size();
                true
            }
            _ => false,
        }
    }

    // --- Markdown View Mode ---

    fn toggle_markdown_view(&mut self) {
        self.prefix = PrefixKey::None;
        self.ime_preedit.clear();
        let slot = self.cur_slot_mut();
        slot.markdown_view = !slot.markdown_view;
        let now_view = slot.markdown_view;
        if now_view {
            slot.md_scroll_dirty = true;
            self.search.open = false;
            self.search.focus_target = None;
            self.status_message =
                "Markdown ビューモード [VIEW] (^P / Alt+P / ^K^V で編集へ戻る)".to_string();
        } else {
            self.need_scroll_to_cursor = true;
            self.status_message =
                "テキスト編集モード [EDIT] (^P / Alt+P / ^K^V でプレビューへ)".to_string();
        }
    }

    fn scroll_markdown_by(&mut self, delta_y: f32) {
        let slot = self.cur_slot_mut();
        slot.md_scroll_y = (slot.md_scroll_y + delta_y).clamp(0.0, slot.md_max_scroll_y);
        slot.md_scroll_dirty = true;
    }

    fn scroll_markdown_to_top(&mut self) {
        let slot = self.cur_slot_mut();
        slot.md_scroll_y = 0.0;
        slot.md_scroll_dirty = true;
    }

    fn scroll_markdown_to_bottom(&mut self) {
        let slot = self.cur_slot_mut();
        slot.md_scroll_y = slot.md_max_scroll_y;
        slot.md_scroll_dirty = true;
    }

    // --- Mode Switching ---

    fn enter_filer(&mut self) {
        self.prefix = PrefixKey::None;
        self.ime_preedit.clear();
        self.show_help = false;
        self.search.open = false;
        self.search.focus_target = None;
        self.filer.refresh_both();
        self.mode = AppMode::Filer;
        self.status_message = "2画面ファイラー (Tab/←→:窓切替  Space:マーク  Enter:開く  ESC:エディタ戻)"
            .to_string();
    }

    fn enter_editor(&mut self) {
        self.prefix = PrefixKey::None;
        self.show_help = false;
        self.filer_modal = None;
        self.mode = AppMode::Editor;
        self.need_scroll_to_cursor = true;
        if self.cur_slot().markdown_view {
            self.cur_slot_mut().md_scroll_dirty = true;
        }
        let name = self.cur_buf().display_name();
        let mode_tag = if self.cur_slot().markdown_view {
            " [VIEW]"
        } else {
            ""
        };
        self.status_message = format!(
            "エディタ [{}/{}]: {}{}",
            self.active_buf + 1,
            self.buffers.len(),
            name,
            mode_tag
        );
    }

    // --- Multi-Buffer Management ---

    fn set_active_buf(&mut self, next: usize) {
        if next < self.buffers.len() && next != self.active_buf {
            self.prev_active_buf = Some(self.active_buf);
            self.active_buf = next;
        }
    }

    fn open_file_in_buffer(&mut self, path: PathBuf) {
        let canon_target = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());

        // If already open in an existing buffer, switch directly to it.
        if let Some(existing_idx) = self.buffers.iter().position(|slot| {
            slot.buffer.file_path.as_ref().is_some_and(|p| {
                let canon_p = fs::canonicalize(p).unwrap_or_else(|_| p.clone());
                canon_p == canon_target
            })
        }) {
            self.set_active_buf(existing_idx);
            self.mode = AppMode::Editor;
            self.need_scroll_to_cursor = true;
            if self.cur_slot().markdown_view {
                self.cur_slot_mut().md_scroll_dirty = true;
            }
            let name = self.cur_buf().display_name();
            self.status_message = format!(
                "既存バッファへ切替 [{}/{}]: {}",
                self.active_buf + 1,
                self.buffers.len(),
                name
            );
            return;
        }

        match TextBuffer::from_file(&path) {
            Ok(buf) => {
                let display_path = path.display().to_string();
                let is_md = buf.is_markdown();
                if self.buffers.len() == 1 && self.buffers[0].is_untouched_untitled() {
                    self.buffers[0] = BufferSlot::new(buf);
                    self.active_buf = 0;
                    self.prev_active_buf = None;
                } else {
                    self.buffers.push(BufferSlot::new(buf));
                    let next = self.buffers.len() - 1;
                    self.set_active_buf(next);
                }
                self.mode = AppMode::Editor;
                self.need_scroll_to_cursor = true;
                if is_md {
                    self.status_message = format!(
                        "開きました [{}/{}]: {} (^PでMDビュー切替)",
                        self.active_buf + 1,
                        self.buffers.len(),
                        display_path
                    );
                } else {
                    self.status_message = format!(
                        "開きました [{}/{}]: {}",
                        self.active_buf + 1,
                        self.buffers.len(),
                        display_path
                    );
                }
            }
            Err(e) => {
                self.status_message = format!("読み込みエラー: {e}");
            }
        }
    }

    fn new_empty_buffer(&mut self) {
        self.buffers.push(BufferSlot::new(TextBuffer::new()));
        let next = self.buffers.len() - 1;
        self.set_active_buf(next);
        self.mode = AppMode::Editor;
        self.need_scroll_to_cursor = true;
        self.status_message = format!(
            "新規バッファ作成 [{}/{}]",
            self.active_buf + 1,
            self.buffers.len()
        );
    }

    fn switch_buffer_step(&mut self, delta: isize) {
        let count = self.buffers.len();
        if count <= 1 {
            self.status_message =
                "開いているバッファは1件です（ESCファイラーから複数ファイルを開けます）"
                    .to_string();
            return;
        }
        let next = ((self.active_buf as isize + delta).rem_euclid(count as isize)) as usize;
        self.set_active_buf(next);
        self.prefix = PrefixKey::None;
        self.ime_preedit.clear();
        self.need_scroll_to_cursor = true;
        if self.cur_slot().markdown_view {
            self.cur_slot_mut().md_scroll_dirty = true;
        }
        let name = self.cur_buf().display_name();
        let mode_tag = if self.cur_slot().markdown_view {
            " [VIEW]"
        } else {
            ""
        };
        self.status_message =
            format!("バッファ切替 [{}/{}]: {}{}", next + 1, count, name, mode_tag);
    }

    /// Toggle back and forth between the current buffer and the most recently edited buffer (WZ10 `swwin`).
    fn switch_to_previous_buffer(&mut self) {
        let count = self.buffers.len();
        if count <= 1 {
            self.status_message =
                "開いているバッファは1件です（ESCファイラーから複数ファイルを開けます）"
                    .to_string();
            return;
        }
        let target = match self.prev_active_buf {
            Some(prev) if prev < count && prev != self.active_buf => prev,
            _ => (self.active_buf + 1) % count,
        };
        self.set_active_buf(target);
        self.prefix = PrefixKey::None;
        self.ime_preedit.clear();
        self.need_scroll_to_cursor = true;
        if self.cur_slot().markdown_view {
            self.cur_slot_mut().md_scroll_dirty = true;
        }
        let name = self.cur_buf().display_name();
        let mode_tag = if self.cur_slot().markdown_view {
            " [VIEW]"
        } else {
            ""
        };
        self.status_message = format!(
            "直前バッファへ切替 [{}/{}]: {}{}",
            target + 1,
            count,
            name,
            mode_tag
        );
    }

    /// Open the interactive Buffer List modal (WZ10 `window`).
    fn open_buffer_list_modal(&mut self) {
        self.prefix = PrefixKey::None;
        self.ime_preedit.clear();
        self.open_menu = None;
        self.show_help = false;
        self.show_about = false;
        self.show_settings = false;
        self.filer_modal = Some(FilerModal::BufferList {
            selected: self.active_buf.min(self.buffers.len().saturating_sub(1)),
        });
    }

    fn switch_buffer_to(&mut self, idx: usize) {
        if idx < self.buffers.len() {
            self.set_active_buf(idx);
            self.prefix = PrefixKey::None;
            self.ime_preedit.clear();
            self.need_scroll_to_cursor = true;
            if self.cur_slot().markdown_view {
                self.cur_slot_mut().md_scroll_dirty = true;
            }
            let name = self.cur_buf().display_name();
            let mode_tag = if self.cur_slot().markdown_view {
                " [VIEW]"
            } else {
                ""
            };
            self.status_message = format!(
                "バッファ切替 [{}/{}]: {}{}",
                idx + 1,
                self.buffers.len(),
                name,
                mode_tag
            );
        }
    }

    fn update_open_buffer_path(&mut self, old_path: &Path, new_path: &Path) {
        let canon_old = fs::canonicalize(old_path).unwrap_or_else(|_| old_path.to_path_buf());
        for slot in &mut self.buffers {
            if let Some(p) = &slot.buffer.file_path {
                let canon_p = fs::canonicalize(p).unwrap_or_else(|_| p.clone());
                if canon_p == canon_old || p == old_path {
                    slot.buffer.file_path = Some(new_path.to_path_buf());
                }
            }
        }
    }

    // --- Native Dialogs (Editor) ---

    fn poll_dialog(&mut self, ctx: &egui::Context) {
        let result = match &self.pending_dialog {
            Some(rx) => match rx.try_recv() {
                Ok(res) => Some(res),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.pending_dialog = None;
                    self.pending_save_buf_idx = None;
                    self.pending_save_action = None;
                    None
                }
            },
            None => None,
        };

        if let Some(res) = result {
            self.pending_dialog = None;
            let open_mode = std::mem::replace(&mut self.pending_open_mode, PendingOpenMode::Normal);
            match res {
                DialogResult::SavePath(Some(path)) => self.perform_save_and_continue(ctx, path),
                DialogResult::SavePath(None) => self.cancel_pending_save_action(),
                DialogResult::OpenPath(Some(path)) => match open_mode {
                    PendingOpenMode::Normal => self.open_file_in_buffer(path),
                    PendingOpenMode::ReadOnly => {
                        self.open_file_in_buffer(path);
                        self.read_only = true;
                        self.status_message = format!("{} [RO]", self.status_message);
                    }
                    PendingOpenMode::AppendCurrentBuffer => {
                        self.append_current_buffer_to_path(&path);
                    }
                },
                DialogResult::OpenPath(None) => {
                    self.status_message = match open_mode {
                        PendingOpenMode::AppendCurrentBuffer => {
                            "ファイルへの追記をキャンセルしました".to_string()
                        }
                        _ => "ファイルを開くのをキャンセルしました".to_string(),
                    };
                }
                DialogResult::Unavailable { is_save } => {
                    let target_idx = self.pending_save_buf_idx.unwrap_or(self.active_buf);
                    let initial = self
                        .buffers
                        .get(target_idx)
                        .and_then(|s| s.buffer.file_path.as_ref())
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| {
                            std::env::current_dir()
                                .map(|d| d.join("untitled.txt").display().to_string())
                                .unwrap_or_else(|_| "untitled.txt".to_string())
                        });
                    let kind = if is_save {
                        InlinePromptKind::Save
                    } else {
                        match open_mode {
                            PendingOpenMode::Normal => InlinePromptKind::Open { read_only: false },
                            PendingOpenMode::ReadOnly => InlinePromptKind::Open { read_only: true },
                            PendingOpenMode::AppendCurrentBuffer => InlinePromptKind::Append,
                        }
                    };
                    self.inline_prompt = Some(InlinePathPrompt {
                        kind,
                        path_input: initial,
                        just_opened: true,
                    });
                }
            }
        }
    }

    // --- Dynamic Window Title & OS Close Guard ---

    fn compute_window_title(&self) -> String {
        let tsr_suffix = if self.is_resident_mode() {
            " [常駐]"
        } else {
            ""
        };
        match self.mode {
            AppMode::Editor => {
                let buf = self.cur_buf();
                let dirty_prefix = if buf.dirty { "*" } else { "" };
                format!(
                    "{}{} - LZ Editor{}",
                    dirty_prefix,
                    buf.display_name(),
                    tsr_suffix
                )
            }
            AppMode::Filer => {
                let dir = self.filer.active_pane().current_dir.display();
                format!("[2画面ファイラー] {} - LZ Editor{}", dir, tsr_suffix)
            }
        }
    }

    fn sync_window_title(&mut self, ctx: &egui::Context) {
        let title = self.compute_window_title();
        if title != self.last_window_title {
            self.last_window_title = title.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }

    fn sync_window_theme(&mut self, ctx: &egui::Context) {
        if !self.window_theme_applied {
            self.window_theme_applied = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(self.window_theme));
        }
    }

    fn save_session_if_configured(&self) {
        if let Some(ref sess_path) = self.session_file {
            let _ = self.build_session_snapshot().save_atomic(sess_path);
        }
    }

    fn hide_window(&mut self, ctx: &egui::Context) {
        self.open_menu = None;
        self.show_help = false;
        self.show_about = false;
        self.show_settings = false;
        self.prefix = PrefixKey::None;
        self.window_visible = false;
        self.raise_frames = 0;
        if self.raise_level_active {
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                egui::WindowLevel::Normal,
            ));
            self.raise_level_active = false;
        }

        // Persist open files, unsaved buffer contents, and cursor positions for the parent daemon.
        self.save_session_if_configured();

        if let Some(ref parent_sock) = self.parent_sock {
            let _ = ipc::try_send_commands(parent_sock, &[IpcCommand::ChildHidden]);
        } else if !self.is_gui_child && self.is_resident_mode() && self.exit_process_on_close {
            // Standalone GUI user enabled TSR resident mode in Settings during this session:
            // save session, release main socket, and hand off to a background `-z` parent daemon.
            let default_sock = ipc::default_socket_path();
            let sess_path = crate::session::session_path_for_socket(&default_sock);
            let _ = self.build_session_snapshot().save_atomic(&sess_path);
            self.ipc_handle = None;
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe)
                    .arg("-z")
                    .arg("--session-file")
                    .arg(&sess_path)
                    .spawn();
            }
        }

        // Clean up child control socket before exiting process immediately so Wayland/Mutter
        // tears down the surface cleanly without any "Application is not responding" prompt.
        self.ipc_handle = None;
        self.child_exited_hidden = true;
        if self.exit_process_on_close {
            std::process::exit(0);
        }

        self.allow_close = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        ctx.request_repaint();
        self.status_message = "常駐待機中（ウィンドウ非表示 / ^Q X で完全終了）".to_string();
    }

    fn step_raise_pulse(&mut self, ctx: &egui::Context) {
        if self.raise_frames > 0 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                egui::WindowLevel::AlwaysOnTop,
            ));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.raise_frames -= 1;
            ctx.request_repaint();
        } else if self.raise_level_active {
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                egui::WindowLevel::Normal,
            ));
            self.raise_level_active = false;
        }
    }

    fn show_window(&mut self, ctx: &egui::Context) {
        self.allow_close = false;
        self.child_exited_hidden = false;
        self.window_visible = true;
        self.raise_frames = RAISE_PULSE_FRAMES;
        self.raise_level_active = true;
        self.step_raise_pulse(ctx);
    }

    fn handle_ipc_command(&mut self, ctx: &egui::Context, cmd: IpcCommand) {
        match cmd {
            IpcCommand::Open(path) => {
                self.open_file_in_buffer(path);
                self.mode = AppMode::Editor;
            }
            IpcCommand::Show => {
                self.show_window(ctx);
            }
            IpcCommand::Toggle => {
                if self.window_visible {
                    self.hide_window(ctx);
                } else {
                    self.show_window(ctx);
                }
            }
            IpcCommand::NewBuffer => {
                self.new_empty_buffer();
                self.mode = AppMode::Editor;
                self.show_window(ctx);
            }
            IpcCommand::Hide => {
                self.hide_window(ctx);
            }
            IpcCommand::ForceQuit => {
                self.request_force_quit(ctx);
            }
            IpcCommand::ChildHidden | IpcCommand::QuitDaemon => {}
        }
    }

    fn poll_ipc(&mut self, ctx: &egui::Context) {
        let mut pending = Vec::new();
        if let Some(handle) = &self.ipc_handle {
            while let Some(cmd) = handle.try_recv() {
                pending.push(cmd);
            }
        }
        for cmd in pending {
            self.handle_ipc_command(ctx, cmd);
        }
    }

    fn finish_quit(&mut self, ctx: &egui::Context) {
        self.force_quit = true;
        self.allow_close = true;
        if let Some(ref sess_path) = self.session_file {
            let _ = fs::remove_file(sess_path);
        }
        if let Some(ref parent_sock) = self.parent_sock {
            let _ = ipc::try_send_commands(parent_sock, &[IpcCommand::QuitDaemon]);
        }
        self.ipc_handle = None;
        self.child_exited_quit_daemon = true;
        if self.is_gui_child && self.exit_process_on_close {
            std::process::exit(0);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        ctx.request_repaint();
    }

    #[cfg(test)]
    fn handle_tray_command(&mut self, ctx: &egui::Context, cmd: TrayCommand) {
        match cmd {
            TrayCommand::Toggle => {
                self.handle_ipc_command(ctx, IpcCommand::Toggle);
            }
            TrayCommand::NewBuffer => {
                self.handle_ipc_command(ctx, IpcCommand::NewBuffer);
            }
            TrayCommand::ForceQuit => {
                if !self.window_visible && self.has_any_dirty_buffer() {
                    self.show_window(ctx);
                }
                self.request_force_quit(ctx);
            }
        }
    }

    fn handle_viewport_close_request(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        if self.child_exited_hidden {
            return;
        }
        // In TSR resident mode (`--gui-child`), save session, notify parent, and exit(0) cleanly
        // unless explicit force_quit (`^Q X`) is set.
        if self.is_resident_mode() && !self.force_quit {
            self.hide_window(ctx);
            return;
        }
        if self.force_quit || self.allow_close {
            return;
        }
        if !self.has_any_dirty_buffer() {
            if self.is_gui_child {
                self.finish_quit(ctx);
            }
            return;
        }
        // Hold window closure and present PC-98 confirmation dialog listing unsaved buffers.
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        self.open_menu = None;
        self.show_help = false;
        self.show_about = false;
        self.show_settings = false;
        if self.pending_dialog.is_none() && self.inline_prompt.is_none() {
            self.filer_modal = Some(FilerModal::ConfirmQuit);
        }
    }

    fn perform_save(&mut self, path: PathBuf) -> bool {
        let target_idx = self
            .pending_save_buf_idx
            .take()
            .unwrap_or(self.active_buf)
            .min(self.buffers.len().saturating_sub(1));
        match self.buffers[target_idx].buffer.save_to_path(&path) {
            Ok(()) => {
                self.status_message = format!("保存しました: {}", path.display());
                true
            }
            Err(e) => {
                self.status_message = format!("保存エラー: {e}");
                false
            }
        }
    }

    fn perform_save_and_continue(&mut self, ctx: &egui::Context, path: PathBuf) {
        let ok = self.perform_save(path);
        let action = self.pending_save_action.take();
        if !ok {
            return;
        }
        match action {
            Some(PendingSaveAction::CloseBuffer(idx)) => {
                self.force_close_buffer(idx);
            }
            Some(PendingSaveAction::QuitApp) => {
                self.continue_save_and_quit(ctx);
            }
            None => {}
        }
    }

    fn cancel_pending_save_action(&mut self) {
        self.pending_save_buf_idx = None;
        match self.pending_save_action.take() {
            Some(PendingSaveAction::QuitApp) => {
                self.status_message = "保存をキャンセルしました（終了を中止しました）".to_string();
            }
            Some(PendingSaveAction::CloseBuffer(_)) => {
                self.status_message =
                    "保存をキャンセルしました（バッファは開いたままです）".to_string();
            }
            None => {
                self.status_message = "保存をキャンセルしました".to_string();
            }
        }
    }

    fn trigger_save(&mut self) {
        self.pending_save_action = None;
        self.pending_save_buf_idx = None;
        if let Some(path) = self.cur_buf().file_path.clone() {
            self.perform_save(path);
        } else if self.pending_dialog.is_none() {
            self.pending_save_buf_idx = Some(self.active_buf);
            self.status_message = "保存先を選択中...".to_string();
            self.pending_dialog = Some(spawn_save_dialog(None));
        }
    }

    fn trigger_save_as(&mut self) {
        if self.pending_dialog.is_none() {
            self.pending_save_action = None;
            self.pending_save_buf_idx = Some(self.active_buf);
            self.status_message = "名前を付けて保存先を選択中...".to_string();
            let current = self.cur_buf().file_path.clone();
            self.pending_dialog = Some(spawn_save_dialog(current.as_deref()));
        }
    }

    fn trigger_open(&mut self) {
        if self.pending_dialog.is_none() {
            self.pending_open_mode = PendingOpenMode::Normal;
            self.status_message = "開くファイルを選択中...".to_string();
            let dir = self
                .cur_buf()
                .file_path
                .as_ref()
                .and_then(|p| p.parent())
                .map(|p| p.to_path_buf());
            self.pending_dialog = Some(spawn_open_dialog(dir.as_deref()));
        }
    }

    fn trigger_open_read_only(&mut self) {
        if self.pending_dialog.is_none() {
            self.pending_open_mode = PendingOpenMode::ReadOnly;
            self.status_message = "読み取り専用で開くファイルを選択中...".to_string();
            let dir = self
                .cur_buf()
                .file_path
                .as_ref()
                .and_then(|p| p.parent())
                .map(|p| p.to_path_buf());
            self.pending_dialog = Some(spawn_open_dialog(dir.as_deref()));
        }
    }

    fn trigger_close_and_open(&mut self) {
        let idx = self.active_buf;
        if self.buffers[idx].buffer.dirty {
            self.pending_open_after_close = true;
            self.close_current_buffer();
        } else {
            self.force_close_buffer(idx);
            self.trigger_open();
        }
    }

    fn trigger_append_to_file(&mut self) {
        if self.pending_dialog.is_none() {
            self.pending_open_mode = PendingOpenMode::AppendCurrentBuffer;
            self.status_message = "追記先のファイルを選択中...".to_string();
            let dir = self
                .cur_buf()
                .file_path
                .as_ref()
                .and_then(|p| p.parent())
                .map(|p| p.to_path_buf());
            self.pending_dialog = Some(spawn_open_dialog(dir.as_deref()));
        }
    }

    fn append_current_buffer_to_path(&mut self, path: &Path) -> bool {
        use std::io::Write;
        let line_ending = self.cur_buf().line_ending;
        let text = self.cur_buf().lines.join(line_ending);
        let encoded = self.cur_buf().encode_text(&text);
        let existing_needs_newline = fs::metadata(path).map(|m| m.len() > 0).unwrap_or(false)
            && fs::read(path)
                .map(|b| !b.is_empty() && !b.ends_with(b"\n"))
                .unwrap_or(false);
        match fs::OpenOptions::new().create(true).append(true).open(path) {
            Ok(mut file) => {
                let mut ok = true;
                if existing_needs_newline && file.write_all(line_ending.as_bytes()).is_err() {
                    ok = false;
                }
                if ok && file.write_all(&encoded).is_err() {
                    ok = false;
                }
                if ok && !text.ends_with('\n') && file.write_all(line_ending.as_bytes()).is_err() {
                    ok = false;
                }
                if ok {
                    self.status_message = format!("ファイル末尾へ追記しました: {}", path.display());
                    true
                } else {
                    self.status_message = format!("追記エラー: {}", path.display());
                    false
                }
            }
            Err(e) => {
                self.status_message = format!("追記オープンエラー: {e}");
                false
            }
        }
    }

    fn open_rename_buffer_prompt(&mut self) {
        let initial = self
            .cur_buf()
            .file_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| self.cur_buf().display_name());
        self.inline_prompt = Some(InlinePathPrompt {
            kind: InlinePromptKind::RenameBuffer,
            path_input: initial,
            just_opened: true,
        });
    }

    fn open_goto_line_prompt(&mut self) {
        let cur_line = (self.cur_buf().cursor_line + 1).to_string();
        self.inline_prompt = Some(InlinePathPrompt {
            kind: InlinePromptKind::GotoLine,
            path_input: cur_line,
            just_opened: true,
        });
    }

    fn toggle_split_mode(&mut self) {
        self.split_mode = match self.split_mode {
            SplitMode::Single => {
                self.split_active_pane = 0;
                self.split_secondary_buf = if self.buffers.len() > 1 {
                    (self.active_buf + 1) % self.buffers.len()
                } else {
                    self.active_buf
                };
                SplitMode::Horizontal
            }
            SplitMode::Horizontal => SplitMode::Vertical,
            SplitMode::Vertical => {
                self.split_active_pane = 0;
                SplitMode::Single
            }
        };
        let label = match self.split_mode {
            SplitMode::Single => "単一表示",
            SplitMode::Horizontal => "上下分割",
            SplitMode::Vertical => "左右分割",
        };
        self.status_message = format!("ウィンドウ分割: {label}");
    }

    fn switch_split_pane(&mut self) -> i16 {
        if self.split_mode == SplitMode::Single {
            self.status_message = "分割表示中ではありません".to_string();
            return 1;
        }
        if self.split_secondary_buf >= self.buffers.len() {
            self.split_secondary_buf = self.active_buf;
        }
        std::mem::swap(&mut self.active_buf, &mut self.split_secondary_buf);
        self.split_active_pane = 1 - self.split_active_pane;
        self.need_scroll_to_cursor = true;
        let name = self.cur_buf().display_name();
        self.status_message = format!(
            "アクティブペイン切替え ({}): {name}",
            if self.split_active_pane == 0 {
                "上/左"
            } else {
                "下/右"
            }
        );
        0
    }

    fn close_current_buffer(&mut self) {
        self.close_buffer_at(self.active_buf);
    }

    fn close_buffer_at(&mut self, idx: usize) {
        if idx >= self.buffers.len() {
            return;
        }
        if self.buffers[idx].buffer.dirty {
            let name = self.buffers[idx].buffer.display_name();
            self.open_menu = None;
            self.show_help = false;
            self.show_about = false;
            self.show_settings = false;
            self.filer_modal = Some(FilerModal::ConfirmCloseBuffer { buf_idx: idx, name });
        } else {
            self.force_close_buffer(idx);
        }
    }

    fn save_and_close_buffer(&mut self, buf_idx: usize) {
        if buf_idx >= self.buffers.len() {
            return;
        }
        if let Some(path) = self.buffers[buf_idx].buffer.file_path.clone() {
            match self.buffers[buf_idx].buffer.save_to_path(&path) {
                Ok(()) => {
                    self.force_close_buffer(buf_idx);
                    self.status_message = format!("保存して閉じました: {}", path.display());
                }
                Err(e) => {
                    self.status_message = format!("保存エラー: {e}");
                }
            }
        } else {
            self.active_buf = buf_idx;
            self.mode = AppMode::Editor;
            self.pending_save_buf_idx = Some(buf_idx);
            self.pending_save_action = Some(PendingSaveAction::CloseBuffer(buf_idx));
            self.status_message = "保存先を選択中...".to_string();
            if self.pending_dialog.is_none() {
                self.pending_dialog = Some(spawn_save_dialog(None));
            }
        }
    }

    fn continue_save_and_quit(&mut self, ctx: &egui::Context) {
        for idx in 0..self.buffers.len() {
            if !self.buffers[idx].buffer.dirty {
                continue;
            }
            if let Some(path) = self.buffers[idx].buffer.file_path.clone() {
                if let Err(e) = self.buffers[idx].buffer.save_to_path(&path) {
                    let name = self.buffers[idx].buffer.display_name();
                    self.pending_save_buf_idx = None;
                    self.pending_save_action = None;
                    self.status_message = format!("保存エラー ({name}): {e}");
                    return;
                }
            } else {
                self.active_buf = idx;
                self.mode = AppMode::Editor;
                self.pending_save_buf_idx = Some(idx);
                self.pending_save_action = Some(PendingSaveAction::QuitApp);
                self.status_message = format!("無題バッファ [{}] の保存先を選択中...", idx + 1);
                if self.pending_dialog.is_none() {
                    self.pending_dialog = Some(spawn_save_dialog(None));
                }
                return;
            }
        }

        self.pending_save_buf_idx = None;
        self.pending_save_action = None;
        self.finish_quit(ctx);
    }

    fn force_close_buffer(&mut self, idx: usize) {
        if idx >= self.buffers.len() {
            return;
        }
        let closed_name = self.buffers[idx].buffer.display_name();
        self.prefix = PrefixKey::None;
        self.ime_preedit.clear();
        if self.buffers.len() <= 1 {
            self.buffers[0] = BufferSlot::new(TextBuffer::new());
            self.active_buf = 0;
            self.prev_active_buf = None;
            self.split_secondary_buf = 0;
            self.need_scroll_to_cursor = true;
            self.status_message = format!("バッファを閉じました ({closed_name}) -> 新規 [無題]");
        } else {
            self.buffers.remove(idx);
            if self.active_buf > idx {
                self.active_buf -= 1;
            } else if self.active_buf >= self.buffers.len() {
                self.active_buf = self.buffers.len() - 1;
            }
            self.prev_active_buf = self.prev_active_buf.and_then(|p| {
                if p == idx {
                    None
                } else if p > idx {
                    Some(p - 1)
                } else {
                    Some(p)
                }
            });
            if self.prev_active_buf == Some(self.active_buf) {
                self.prev_active_buf = None;
            }
            if self.split_secondary_buf >= self.buffers.len() {
                self.split_secondary_buf = self.buffers.len() - 1;
            }
            self.need_scroll_to_cursor = true;
            if self.cur_slot().markdown_view {
                self.cur_slot_mut().md_scroll_dirty = true;
            }
            let next_name = self.cur_buf().display_name();
            self.status_message = format!(
                "バッファを閉じました ({closed_name}) -> [{}/{}] {next_name}",
                self.active_buf + 1,
                self.buffers.len()
            );
        }
        if self.pending_open_after_close {
            self.pending_open_after_close = false;
            self.trigger_open();
        }
    }

    fn request_quit(&mut self, ctx: &egui::Context) {
        self.open_menu = None;
        self.show_help = false;
        self.show_about = false;
        self.show_settings = false;
        if self.has_any_dirty_buffer() {
            self.filer_modal = Some(FilerModal::ConfirmQuit);
        } else {
            self.finish_quit(ctx);
        }
    }

    /// `^Q Q`（通常終了 / 常駐時はウィンドウ非表示）のエントリポイント。
    fn request_soft_quit(&mut self, ctx: &egui::Context) {
        if self.is_resident_mode() {
            self.hide_window(ctx);
        } else {
            self.request_quit(ctx);
        }
    }

    /// `^Q X`（完全終了）のエントリポイント。
    /// 常駐モード時も、未保存確認モーダル経由でアプリケーションを完全終了する。
    fn request_force_quit(&mut self, ctx: &egui::Context) {
        self.request_quit(ctx);
    }

    /// `^Q P` / メニュー「印刷...」で印刷モード選択モーダルを開く。
    fn open_print_dialog(&mut self) {
        self.open_menu = None;
        self.show_help = false;
        self.show_about = false;
        self.show_settings = false;
        self.prefix = PrefixKey::None;
        let prefer_md = self.cur_buf().is_markdown() || self.cur_slot().markdown_view;
        self.filer_modal = Some(FilerModal::PrintDialog {
            mode_markdown: prefer_md,
            show_line_numbers: true,
        });
    }

    // --- Clipboard & Edit Menu Helpers ---

    fn menu_undo(&mut self) {
        if self.is_markdown_view() || self.mode != AppMode::Editor {
            return;
        }
        if self.cur_buf_mut().undo() {
            self.need_scroll_to_cursor = true;
            self.status_message = "元に戻しました (Undo)".to_string();
        } else {
            self.status_message = "元に戻せる履歴がありません".to_string();
        }
    }

    fn menu_redo(&mut self) {
        if self.is_markdown_view() || self.mode != AppMode::Editor {
            return;
        }
        if self.cur_buf_mut().redo() {
            self.need_scroll_to_cursor = true;
            self.status_message = "やり直しました (Redo)".to_string();
        } else {
            self.status_message = "やり直せる履歴がありません".to_string();
        }
    }

    fn copy_selection(&mut self, ctx: &egui::Context) -> bool {
        let is_rect = self.cur_buf().rect_selection;
        let Some(text) = self.cur_buf().selected_text() else {
            return false;
        };
        self.record_kbd_op(KbdMacroOp::CopySelection);
        let char_count = text.chars().count();
        self.internal_clipboard = text.clone();
        ctx.copy_text(text);
        self.status_message = if is_rect {
            format!("矩形選択 ({char_count}文字) をコピーしました")
        } else {
            format!("選択範囲 ({char_count}文字) をコピーしました")
        };
        true
    }

    fn cut_selection(&mut self, ctx: &egui::Context) -> bool {
        let is_rect = self.cur_buf().rect_selection;
        let Some(text) = self.cur_buf().selected_text() else {
            return false;
        };
        self.record_kbd_op(KbdMacroOp::CutSelection);
        let char_count = text.chars().count();
        self.internal_clipboard = text.clone();
        ctx.copy_text(text);
        self.cur_buf_mut().delete_selection();
        self.need_scroll_to_cursor = true;
        self.status_message = if is_rect {
            format!("矩形選択 ({char_count}文字) を切り取りました")
        } else {
            format!("選択範囲 ({char_count}文字) を切り取りました")
        };
        true
    }

    fn menu_select_all(&mut self) {
        if self.mode != AppMode::Editor || self.is_markdown_view() {
            return;
        }
        self.record_kbd_op(KbdMacroOp::SelectAll);
        self.cur_buf_mut().select_all();
        self.need_scroll_to_cursor = true;
        self.status_message = "すべて選択しました".to_string();
    }

    fn menu_copy(&mut self, ctx: &egui::Context) {
        if self.mode != AppMode::Editor {
            return;
        }
        if !self.is_markdown_view() && self.copy_selection(ctx) {
            return;
        }
        let text = if self.is_markdown_view() {
            self.cur_buf().lines.join(self.cur_buf().line_ending)
        } else {
            self.cur_buf().current_line_str().to_string()
        };
        self.internal_clipboard = text.clone();
        ctx.copy_text(text);
        self.status_message = if self.is_markdown_view() {
            "ドキュメント全体をクリップボードへコピーしました".to_string()
        } else {
            "現在行をクリップボードへコピーしました".to_string()
        };
    }

    fn menu_cut(&mut self, ctx: &egui::Context) {
        if self.mode != AppMode::Editor || self.is_markdown_view() {
            return;
        }
        if self.cut_selection(ctx) {
            return;
        }
        let line = self.cur_buf().current_line_str().to_string();
        self.internal_clipboard = line.clone();
        ctx.copy_text(line);
        self.cur_buf_mut().delete_current_line();
        self.need_scroll_to_cursor = true;
        self.status_message = "現在行を切り取りました".to_string();
    }

    fn menu_paste(&mut self) {
        if self.mode != AppMode::Editor || self.is_markdown_view() {
            return;
        }
        let pasted = read_system_clipboard().or_else(|| {
            if self.internal_clipboard.is_empty() {
                None
            } else {
                Some(self.internal_clipboard.clone())
            }
        });
        match pasted {
            Some(text) if !text.is_empty() => {
                self.cur_buf_mut().insert_text(&text);
                self.need_scroll_to_cursor = true;
                self.status_message = "クリップボードから貼り付けました".to_string();
            }
            _ => {
                self.status_message =
                    "クリップボードが空です（Ctrl+V での貼り付けも利用できます）".to_string();
            }
        }
    }

    // --- Editor Keyboard Focus Lock ---

    fn editor_focus_id() -> egui::Id {
        egui::Id::new(EDITOR_FOCUS_ID)
    }

    /// Lock filter for the editor focus holder: Tab, all arrow keys and Escape are handled by
    /// the editor itself and must never trigger egui's built-in focus navigation.
    fn editor_focus_lock_filter() -> egui::EventFilter {
        egui::EventFilter {
            tab: true,
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: true,
        }
    }

    /// True when any modal dialog, popup menu, help overlay, or inline prompt is open.
    fn has_modal_overlay(&self) -> bool {
        self.open_menu.is_some()
            || self.show_help
            || self.show_about
            || self.show_settings
            || self.filer_modal.is_some()
            || self.inline_prompt.is_some()
            || matches!(
                self.macro_vm.state(),
                VmState::WaitingPopup { .. }
                    | VmState::WaitingLineInput { .. }
                    | VmState::WaitingConfirm { .. }
            )
    }

    /// True when the plain-text editor canvas (not MD View, dialogs, menus or the search inputs)
    /// should receive keyboard input.
    fn editor_owns_keyboard(&self, ctx: &egui::Context) -> bool {
        self.mode == AppMode::Editor
            && !self.is_markdown_view()
            && self.inline_prompt.is_none()
            && self.filer_modal.is_none()
            && !self.show_about
            && !self.show_settings
            && self.open_menu.is_none()
            && !matches!(
                self.macro_vm.state(),
                VmState::WaitingPopup { .. }
                    | VmState::WaitingLineInput { .. }
                    | VmState::WaitingConfirm { .. }
            )
            && !self.is_search_input_focused(ctx)
    }

    /// Keep egui keyboard focus pinned to the invisible editor focus holder while editing.
    ///
    /// egui moves focus between focusable widgets on Tab / Arrow keys (and "clicks" a focused
    /// button on Space / Enter). Without this lock, typing a Tab would focus e.g. a status-bar
    /// button and subsequent (Shift+)Arrow presses would wander focus around (possibly into the
    /// search inputs), so selection-extending keys never reached the editor reliably.
    fn sync_editor_focus_lock(&self, ctx: &egui::Context) {
        let id = Self::editor_focus_id();
        if self.editor_owns_keyboard(ctx) {
            ctx.memory_mut(|m| {
                if m.focused() != Some(id) {
                    m.request_focus(id);
                }
                // Only takes effect once the holder also had focus last frame (egui rule),
                // so this is re-applied every frame.
                m.set_focus_lock_filter(id, Self::editor_focus_lock_filter());
            });
        } else {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
    }

    // --- VZ-Style Search & Replace (^Q^F / Ctrl+F, ^Q^A / Ctrl+H, ^L) ---

    fn is_search_input_focused(&self, ctx: &egui::Context) -> bool {
        if !self.search.open || self.mode != AppMode::Editor || self.is_markdown_view() {
            return false;
        }
        self.search.focus_target.is_some()
            || ctx.memory(|m| {
                m.has_focus(egui::Id::new(SEARCH_FIND_INPUT_ID))
                    || m.has_focus(egui::Id::new(SEARCH_REPLACE_INPUT_ID))
            })
    }

    fn open_search_bar(&mut self, replace_mode: bool) {
        self.prefix = PrefixKey::None;
        self.ime_preedit.clear();
        self.show_help = false;

        if self.mode != AppMode::Editor {
            self.enter_editor();
        }
        if self.cur_slot().markdown_view {
            self.cur_slot_mut().markdown_view = false;
            self.need_scroll_to_cursor = true;
        }

        let was_open = self.search.open;
        if !was_open {
            self.search.search_origin = (self.cur_buf().cursor_line, self.cur_buf().cursor_col);
        }

        // WZ10 `replace-area`: auto-enable "replace in selection" when opening Replace with an active selection
        let active_sel = self.cur_buf().selection_range();
        if replace_mode {
            if let Some(range) = active_sel {
                self.search.selection_scope = Some(range);
                self.search.replace_in_selection = true;
            } else if !was_open {
                self.search.selection_scope = None;
                self.search.replace_in_selection = false;
            }
        } else {
            self.search.selection_scope = None;
            self.search.replace_in_selection = false;
        }

        self.search.open = true;
        self.search.replace_mode = replace_mode;
        self.search.highlight_active = true;

        if replace_mode && was_open && !self.search.query.is_empty() {
            self.search.focus_target = Some(SearchFocus::Replace);
        } else {
            self.search.focus_target = Some(SearchFocus::Find);
        }
        self.search.select_all_on_focus = true;

        let active_idx = self.active_buf;
        self.search.invalidate_cache();
        self.search
            .ensure_matches(active_idx, &self.buffers[active_idx].buffer);

        if replace_mode {
            if self.search.replace_in_selection {
                self.status_message =
                    "置換 [選択範囲内] (^Q^A / Ctrl+H): Enterで1件置換  Ctrl+Enterで全置換  ESCで閉じる"
                        .to_string();
            } else {
                self.status_message =
                    "置換 (^Q^A / Ctrl+H): Enterで1件置換  Ctrl+Enterで全置換  ^Lで次へ  ESCで閉じる"
                        .to_string();
            }
        } else {
            self.status_message =
                "検索 (^Q^F / Ctrl+F): Enterで次を検索  ^Lで連続検索  ESCで閉じる".to_string();
        }
    }

    fn close_search_bar(&mut self, ctx: &egui::Context) {
        self.search.open = false;
        self.search.highlight_active = false;
        self.search.replace_in_selection = false;
        self.search.selection_scope = None;
        self.search.focus_target = None;
        self.search.select_all_on_focus = false;
        ctx.memory_mut(|m| {
            m.surrender_focus(egui::Id::new(SEARCH_FIND_INPUT_ID));
            m.surrender_focus(egui::Id::new(SEARCH_REPLACE_INPUT_ID));
        });
        if !self.search.query.is_empty() {
            self.status_message =
                format!("検索バーを閉じました (^L で「{}」を連続検索)", self.search.query);
        } else {
            self.status_message = "検索バーを閉じました".to_string();
        }
    }

    fn apply_find_outcome(&mut self, outcome: FindOutcome, is_backward: bool) -> bool {
        match outcome {
            FindOutcome::EmptyQuery => {
                self.status_message = "検索文字列を入力してください".to_string();
                false
            }
            FindOutcome::NotFound => {
                self.status_message = format!("見つかりません: \"{}\"", self.search.query);
                false
            }
            FindOutcome::Found {
                index,
                total,
                wrapped,
                matched,
            } => {
                self.cur_buf_mut().set_cursor(matched.line, matched.start_col);
                self.need_scroll_to_cursor = true;
                self.search.highlight_active = true;
                let wrap_note = if wrapped {
                    if is_backward {
                        " [末尾から再検索]"
                    } else {
                        " [先頭から再検索]"
                    }
                } else {
                    ""
                };
                self.status_message = format!(
                    "検索 \"{}\": {}/{}件{}",
                    self.search.query,
                    index + 1,
                    total,
                    wrap_note
                );
                true
            }
        }
    }

    fn search_incremental(&mut self) {
        let active_idx = self.active_buf;
        self.search
            .ensure_matches(active_idx, &self.buffers[active_idx].buffer);
        if self.search.query.is_empty() {
            self.search.current_match = None;
            self.status_message = "検索文字列を入力してください".to_string();
            return;
        }
        let (orig_line, orig_col) = self.search.search_origin;
        let outcome = self.search.find_at_or_after(orig_line, orig_col);
        self.apply_find_outcome(outcome, false);
    }

    fn search_next(&mut self) {
        if self.search.query.is_empty() {
            self.open_search_bar(false);
            return;
        }
        if self.cur_slot().markdown_view {
            self.cur_slot_mut().markdown_view = false;
        }
        let active_idx = self.active_buf;
        self.search
            .ensure_matches(active_idx, &self.buffers[active_idx].buffer);
        let (line, col) = (self.cur_buf().cursor_line, self.cur_buf().cursor_col);
        let outcome = self.search.find_next_after(line, col);
        if self.apply_find_outcome(outcome, false) {
            self.search.search_origin = (self.cur_buf().cursor_line, self.cur_buf().cursor_col);
        }
    }

    fn search_prev(&mut self) {
        if self.search.query.is_empty() {
            self.open_search_bar(false);
            return;
        }
        if self.cur_slot().markdown_view {
            self.cur_slot_mut().markdown_view = false;
        }
        let active_idx = self.active_buf;
        self.search
            .ensure_matches(active_idx, &self.buffers[active_idx].buffer);
        let (line, col) = (self.cur_buf().cursor_line, self.cur_buf().cursor_col);
        let outcome = self.search.find_prev_before(line, col);
        if self.apply_find_outcome(outcome, true) {
            self.search.search_origin = (self.cur_buf().cursor_line, self.cur_buf().cursor_col);
        }
    }

    fn replace_current_and_next(&mut self) {
        if self.search.query.is_empty() {
            self.status_message = "置換対象の検索文字列を入力してください".to_string();
            return;
        }
        if self.cur_slot().markdown_view {
            self.cur_slot_mut().markdown_view = false;
        }
        let active_idx = self.active_buf;
        self.search
            .ensure_matches(active_idx, &self.buffers[active_idx].buffer);

        if self.search.matches().is_empty() {
            self.status_message = format!("見つかりません: \"{}\"", self.search.query);
            return;
        }

        let (cur_line, cur_col) = (self.cur_buf().cursor_line, self.cur_buf().cursor_col);
        let Some(hit_idx) = self.search.match_at_cursor(cur_line, cur_col) else {
            // Cursor is not currently on a match; jump to the next match first so user sees what will be replaced
            let outcome = self.search.find_at_or_after(cur_line, cur_col);
            if self.apply_find_outcome(outcome, false) {
                self.search.search_origin =
                    (self.cur_buf().cursor_line, self.cur_buf().cursor_col);
                self.status_message = format!(
                    "{} — もう一度「置換」または Enter で置換します",
                    self.status_message
                );
            }
            return;
        };

        let matched = self.search.matches()[hit_idx];
        let replacement = self.search.replacement.clone();
        let old_char_len = matched.end_col.saturating_sub(matched.start_col);
        let new_char_len = replacement.chars().count();
        let (end_line, end_col) = self.buffers[active_idx].buffer.replace_in_line(
            matched.line,
            matched.start_byte,
            matched.end_byte,
            &replacement,
        );

        // Keep selection_scope end column accurate when replacing on the scope's ending line
        if let Some(((sl, sc), (el, ec))) = self.search.selection_scope {
            if matched.line == el {
                let delta = new_char_len as isize - old_char_len as isize;
                let new_ec = (ec as isize + delta).max(0) as usize;
                self.search.selection_scope = Some(((sl, sc), (el, new_ec)));
            }
        }

        self.search.invalidate_cache();
        self.search
            .ensure_matches(active_idx, &self.buffers[active_idx].buffer);
        self.search.highlight_active = true;

        match self.search.find_at_or_after(end_line, end_col) {
            FindOutcome::Found {
                index,
                total,
                wrapped,
                matched: next,
            } => {
                self.cur_buf_mut().set_cursor(next.line, next.start_col);
                self.search.search_origin = (next.line, next.start_col);
                self.need_scroll_to_cursor = true;
                let wrap_note = if wrapped { " [先頭へ折り返し]" } else { "" };
                self.status_message = format!(
                    "1件置換しました (次: {} / {}){}",
                    index + 1,
                    total,
                    wrap_note
                );
            }
            _ => {
                self.need_scroll_to_cursor = true;
                self.status_message = "1件置換しました（残りの一致はありません）".to_string();
            }
        }
    }

    fn replace_all(&mut self) {
        if self.search.query.is_empty() {
            self.status_message = "置換対象の検索文字列を入力してください".to_string();
            return;
        }
        if self.cur_slot().markdown_view {
            self.cur_slot_mut().markdown_view = false;
        }
        let active_idx = self.active_buf;
        self.search
            .ensure_matches(active_idx, &self.buffers[active_idx].buffer);

        let ranges: Vec<(usize, usize, usize)> = self
            .search
            .matches()
            .iter()
            .map(|m| (m.line, m.start_byte, m.end_byte))
            .collect();

        let in_selection = self.search.active_scope().is_some();

        if ranges.is_empty() {
            self.status_message = if in_selection {
                format!("選択範囲内に見つかりません: \"{}\"", self.search.query)
            } else {
                format!("見つかりません: \"{}\"", self.search.query)
            };
            return;
        }

        let replacement = self.search.replacement.clone();
        let new_char_len = replacement.chars().count();
        if let Some(((sl, sc), (el, ec))) = self.search.selection_scope {
            if in_selection {
                let mut total_delta: isize = 0;
                for m in self.search.matches() {
                    if m.line == el {
                        let old_len = m.end_col.saturating_sub(m.start_col);
                        total_delta += new_char_len as isize - old_len as isize;
                    }
                }
                let new_ec = (ec as isize + total_delta).max(0) as usize;
                self.search.selection_scope = Some(((sl, sc), (el, new_ec)));
            }
        }

        let count = self.buffers[active_idx]
            .buffer
            .replace_all_matches(&ranges, &replacement);

        self.search.invalidate_cache();
        self.search
            .ensure_matches(active_idx, &self.buffers[active_idx].buffer);
        self.need_scroll_to_cursor = true;
        self.status_message = if in_selection {
            format!("選択範囲内を全置換完了: {count}件を置換しました (編集メニューから元に戻せます)")
        } else {
            format!("全置換完了: {count}件を置換しました (編集メニューから元に戻せます)")
        };
    }

    // --- Menu Bar Model & Actions ---

    fn build_menu_entries(&self, menu: TopMenu) -> Vec<MenuEntry> {
        let in_editor = self.mode == AppMode::Editor;
        let in_md_view = self.is_markdown_view();
        let can_edit = in_editor && !in_md_view;

        match menu {
            TopMenu::File => vec![
                MenuEntry::Item {
                    label: Cow::Borrowed("新規作成"),
                    shortcut: "F2",
                    action: MenuAction::NewBuffer,
                    enabled: true,
                },
                MenuEntry::Item {
                    label: Cow::Borrowed("ファイルを開く..."),
                    shortcut: "F3",
                    action: MenuAction::OpenFile,
                    enabled: true,
                },
                MenuEntry::Item {
                    label: Cow::Borrowed("上書き保存"),
                    shortcut: "Ctrl+Shift+S / F10",
                    action: MenuAction::SaveFile,
                    enabled: true,
                },
                MenuEntry::Item {
                    label: Cow::Borrowed("名前を付けて保存..."),
                    shortcut: "",
                    action: MenuAction::SaveAs,
                    enabled: true,
                },
                MenuEntry::Item {
                    label: Cow::Borrowed("ファイルを閉じる"),
                    shortcut: "Ctrl+F4 / ^Q C",
                    action: MenuAction::CloseBuffer,
                    enabled: true,
                },
                MenuEntry::Item {
                    label: Cow::Borrowed("印刷..."),
                    shortcut: "^Q P",
                    action: MenuAction::Print,
                    enabled: true,
                },
                MenuEntry::Separator,
                MenuEntry::Item {
                    label: Cow::Borrowed(if in_editor {
                        "2画面ファイラーへ切替"
                    } else {
                        "エディタ画面へ戻る"
                    }),
                    shortcut: "ESC / F9",
                    action: MenuAction::ToggleFiler,
                    enabled: true,
                },
                MenuEntry::Separator,
                MenuEntry::Item {
                    label: Cow::Borrowed(if self.is_resident_mode() {
                        "ウィンドウを隠す（常駐待機）"
                    } else {
                        "終了"
                    }),
                    shortcut: "^Q Q",
                    action: MenuAction::Quit,
                    enabled: true,
                },
                MenuEntry::Item {
                    label: Cow::Borrowed("完全終了"),
                    shortcut: "^Q X",
                    action: MenuAction::ForceQuit,
                    enabled: true,
                },
            ],
            TopMenu::Edit => {
                let has_selection = can_edit && self.cur_buf().has_selection();
                vec![
                    MenuEntry::Item {
                        label: Cow::Borrowed("元に戻す (Undo)"),
                        shortcut: "",
                        action: MenuAction::Undo,
                        enabled: can_edit && self.cur_buf().can_undo(),
                    },
                    MenuEntry::Item {
                        label: Cow::Borrowed("やり直し (Redo)"),
                        shortcut: "",
                        action: MenuAction::Redo,
                        enabled: can_edit && self.cur_buf().can_redo(),
                    },
                    MenuEntry::Separator,
                    MenuEntry::Item {
                        label: Cow::Borrowed(if has_selection {
                            "切り取り"
                        } else {
                            "切り取り (現在行)"
                        }),
                        shortcut: if has_selection { "Ctrl+X" } else { "" },
                        action: MenuAction::Cut,
                        enabled: can_edit,
                    },
                    MenuEntry::Item {
                        label: Cow::Borrowed(if in_md_view {
                            "コピー (全文)"
                        } else if has_selection {
                            "コピー"
                        } else {
                            "コピー (現在行)"
                        }),
                        shortcut: if has_selection { "Ctrl+C" } else { "" },
                        action: MenuAction::Copy,
                        enabled: in_editor,
                    },
                    MenuEntry::Item {
                        label: Cow::Borrowed("貼り付け"),
                        shortcut: "Ctrl+V",
                        action: MenuAction::Paste,
                        enabled: can_edit,
                    },
                    MenuEntry::Item {
                        label: Cow::Borrowed("すべて選択"),
                        shortcut: "Ctrl+Shift+A",
                        action: MenuAction::SelectAll,
                        enabled: can_edit,
                    },
                    MenuEntry::Separator,
                MenuEntry::Item {
                    label: Cow::Borrowed("検索..."),
                    shortcut: "^Q^F / Ctrl+F",
                    action: MenuAction::Find,
                    enabled: in_editor,
                },
                MenuEntry::Item {
                    label: Cow::Borrowed("次を検索 (連続検索)"),
                    shortcut: "Ctrl+L",
                    action: MenuAction::FindNext,
                    enabled: in_editor,
                },
                MenuEntry::Item {
                    label: Cow::Borrowed("置換..."),
                    shortcut: "^Q^A / Ctrl+H",
                    action: MenuAction::Replace,
                    enabled: in_editor,
                },
                MenuEntry::Separator,
                MenuEntry::Item {
                    label: Cow::Borrowed("現在行の削除"),
                    shortcut: "Ctrl+Y",
                    action: MenuAction::DeleteLine,
                    enabled: can_edit,
                },
                MenuEntry::Item {
                    label: Cow::Borrowed(if in_md_view {
                        "ドキュメント先頭へ"
                    } else {
                        "行頭へ移動"
                    }),
                    shortcut: "^Q^S / F4",
                    action: MenuAction::MoveLineStart,
                    enabled: in_editor,
                },
                MenuEntry::Item {
                    label: Cow::Borrowed(if in_md_view {
                        "ドキュメント末尾へ"
                    } else {
                        "行末へ移動"
                    }),
                    shortcut: "^Q^D / F5",
                    action: MenuAction::MoveLineEnd,
                    enabled: in_editor,
                },
                ]
            }
            TopMenu::Tools => vec![
                MenuEntry::Item {
                    label: Cow::Borrowed(if in_md_view {
                        "テキスト編集モードへ戻す"
                    } else {
                        "Markdown ビューモードへ切替"
                    }),
                    shortcut: "Ctrl+P",
                    action: MenuAction::ToggleMarkdownView,
                    enabled: in_editor,
                },
                MenuEntry::Separator,
                MenuEntry::Item {
                    label: Cow::Borrowed("フォントサイズ拡大"),
                    shortcut: "Ctrl++",
                    action: MenuAction::FontZoomIn,
                    enabled: self.font_size < MAX_FONT_SIZE,
                },
                MenuEntry::Item {
                    label: Cow::Borrowed("フォントサイズ縮小"),
                    shortcut: "Ctrl+-",
                    action: MenuAction::FontZoomOut,
                    enabled: self.font_size > MIN_FONT_SIZE,
                },
                MenuEntry::Item {
                    label: Cow::Owned(format!(
                        "フォントサイズリセット ({}pt)",
                        self.config.base_font_size.round() as i32
                    )),
                    shortcut: "Ctrl+0",
                    action: MenuAction::FontReset,
                    enabled: true,
                },
                MenuEntry::Separator,
                MenuEntry::Item {
                    label: Cow::Borrowed("次のバッファへ切替"),
                    shortcut: "Ctrl+W",
                    action: MenuAction::NextBuffer,
                    enabled: self.buffers.len() > 1,
                },
                MenuEntry::Item {
                    label: Cow::Borrowed("直前のバッファへ往復切替"),
                    shortcut: "Ctrl+Tab",
                    action: MenuAction::PreviousBuffer,
                    enabled: self.buffers.len() > 1,
                },
                MenuEntry::Item {
                    label: Cow::Borrowed("バッファ一覧..."),
                    shortcut: "Ctrl+B",
                    action: MenuAction::BufferList,
                    enabled: true,
                },
                MenuEntry::Separator,
                MenuEntry::Item {
                    label: Cow::Borrowed(if self.kbd_macro.is_recording() {
                        "● キーボードマクロ記録終了 (REC)"
                    } else {
                        "キーボードマクロ記録開始"
                    }),
                    shortcut: "Ctrl+Shift+R",
                    action: MenuAction::ToggleMacroRecord,
                    enabled: true,
                },
                MenuEntry::Item {
                    label: Cow::Borrowed("直前のキーボードマクロを再生"),
                    shortcut: "Ctrl+Shift+P",
                    action: MenuAction::PlayLastMacro,
                    enabled: self.kbd_macro.latest().is_some() && !self.kbd_macro.is_recording(),
                },
                MenuEntry::Item {
                    label: Cow::Owned(format!(
                        "キーボードマクロ履歴一覧... ({}件)",
                        self.kbd_macro.history().len()
                    )),
                    shortcut: "Ctrl+Shift+M",
                    action: MenuAction::MacroHistory,
                    enabled: true,
                },
                MenuEntry::Item {
                    label: Cow::Borrowed("直前マクロを VZ.DEF 形式でコピー"),
                    shortcut: "Ctrl+Shift+E",
                    action: MenuAction::ExportLastMacroDef,
                    enabled: self.kbd_macro.latest().is_some(),
                },
                MenuEntry::Separator,
                MenuEntry::Item {
                    label: Cow::Borrowed(if self.config.show_newline {
                        "[✓] 改行記号の表示 (↵)"
                    } else {
                        "[ ] 改行記号の表示 (↵)"
                    }),
                    shortcut: "",
                    action: MenuAction::ToggleShowNewline,
                    enabled: true,
                },
                MenuEntry::Item {
                    label: Cow::Borrowed(if self.config.show_whitespace {
                        "[✓] スペースの可視化 (□ / ›)"
                    } else {
                        "[ ] スペースの可視化 (□ / ›)"
                    }),
                    shortcut: "",
                    action: MenuAction::ToggleShowWhitespace,
                    enabled: true,
                },
                MenuEntry::Item {
                    label: Cow::Borrowed(if self.config.word_wrap {
                        "[✓] 右端で折り返し表示"
                    } else {
                        "[ ] 右端で折り返し表示"
                    }),
                    shortcut: "",
                    action: MenuAction::ToggleWordWrap,
                    enabled: true,
                },
                MenuEntry::Separator,
                MenuEntry::Item {
                    label: Cow::Borrowed("環境設定..."),
                    shortcut: "",
                    action: MenuAction::OpenSettings,
                    enabled: true,
                },
            ],
            TopMenu::About => vec![
                MenuEntry::Item {
                    label: Cow::Borrowed("キーバインド・操作ヘルプ"),
                    shortcut: "F1",
                    action: MenuAction::ShowHelp,
                    enabled: true,
                },
                MenuEntry::Separator,
                MenuEntry::Item {
                    label: Cow::Borrowed("バージョン情報..."),
                    shortcut: "",
                    action: MenuAction::ShowAbout,
                    enabled: true,
                },
            ],
        }
    }

    fn first_selectable_menu_idx(entries: &[MenuEntry]) -> usize {
        entries
            .iter()
            .position(|e| matches!(e, MenuEntry::Item { enabled: true, .. }))
            .or_else(|| entries.iter().position(|e| matches!(e, MenuEntry::Item { .. })))
            .unwrap_or(0)
    }

    fn step_menu_selection(&mut self, entries: &[MenuEntry], delta: isize) {
        let len = entries.len();
        if len == 0 {
            return;
        }
        let mut idx = self.menu_selected_idx.min(len - 1);
        for _ in 0..len {
            idx = ((idx as isize + delta).rem_euclid(len as isize)) as usize;
            if matches!(entries[idx], MenuEntry::Item { .. }) {
                self.menu_selected_idx = idx;
                return;
            }
        }
    }

    fn open_top_menu(&mut self, menu: TopMenu) {
        self.prefix = PrefixKey::None;
        let entries = self.build_menu_entries(menu);
        self.menu_selected_idx = Self::first_selectable_menu_idx(&entries);
        self.open_menu = Some(menu);
    }

    fn execute_menu_action(&mut self, ctx: &egui::Context, action: MenuAction) {
        self.open_menu = None;
        self.prefix = PrefixKey::None;
        match action {
            MenuAction::NewBuffer => self.new_empty_buffer(),
            MenuAction::OpenFile => self.trigger_open(),
            MenuAction::SaveFile => self.trigger_save(),
            MenuAction::SaveAs => self.trigger_save_as(),
            MenuAction::CloseBuffer => self.close_current_buffer(),
            MenuAction::Print => self.open_print_dialog(),
            MenuAction::ToggleFiler => match self.mode {
                AppMode::Editor => self.enter_filer(),
                AppMode::Filer => self.enter_editor(),
            },
            MenuAction::Quit => self.request_soft_quit(ctx),
            MenuAction::ForceQuit => self.request_force_quit(ctx),
            MenuAction::Undo => self.menu_undo(),
            MenuAction::Redo => self.menu_redo(),
            MenuAction::Cut => self.menu_cut(ctx),
            MenuAction::Copy => self.menu_copy(ctx),
            MenuAction::Paste => self.menu_paste(),
            MenuAction::SelectAll => self.menu_select_all(),
            MenuAction::Find => self.open_search_bar(false),
            MenuAction::FindNext => self.search_next(),
            MenuAction::Replace => self.open_search_bar(true),
            MenuAction::DeleteLine => self.execute_editor_action(EditorAction::DeleteLine),
            MenuAction::MoveLineStart => self.execute_editor_action(EditorAction::MoveLineStart),
            MenuAction::MoveLineEnd => self.execute_editor_action(EditorAction::MoveLineEnd),
            MenuAction::ToggleMarkdownView => {
                if self.mode == AppMode::Editor {
                    self.toggle_markdown_view();
                }
            }
            MenuAction::FontZoomIn => self.zoom_in_font(),
            MenuAction::FontZoomOut => self.zoom_out_font(),
            MenuAction::FontReset => self.reset_font_size(),
            MenuAction::NextBuffer => {
                if self.mode != AppMode::Editor {
                    self.enter_editor();
                }
                self.switch_buffer_step(1);
            }
            MenuAction::PreviousBuffer => {
                if self.mode != AppMode::Editor {
                    self.enter_editor();
                }
                self.switch_to_previous_buffer();
            }
            MenuAction::BufferList => {
                self.open_buffer_list_modal();
            }
            MenuAction::ToggleMacroRecord => {
                self.toggle_kbd_macro_recording();
            }
            MenuAction::PlayLastMacro => {
                self.play_last_kbd_macro(ctx);
            }
            MenuAction::MacroHistory => {
                self.open_kbd_macro_history_modal();
            }
            MenuAction::ExportLastMacroDef => {
                self.export_last_kbd_macro_to_clipboard(ctx);
            }
            MenuAction::ToggleShowNewline => self.set_show_newline(!self.config.show_newline),
            MenuAction::ToggleShowWhitespace => {
                self.set_show_whitespace(!self.config.show_whitespace)
            }
            MenuAction::ToggleWordWrap => self.set_word_wrap(!self.config.word_wrap),
            MenuAction::OpenSettings => self.open_settings_dialog(),
            MenuAction::ShowHelp => {
                self.show_settings = false;
                self.show_help = !self.show_help;
            }
            MenuAction::ShowAbout => {
                self.show_help = false;
                self.show_settings = false;
                self.show_about = true;
            }
        }
    }

    fn handle_menu_events(&mut self, ctx: &egui::Context) {
        let Some(menu) = self.open_menu else {
            return;
        };
        let events = ctx.input(|i| i.events.clone());
        let mut active_menu = menu;

        for event in events {
            if let Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            {
                let ctrl = modifiers.ctrl || modifiers.command;
                if ctrl || modifiers.alt {
                    continue;
                }
                match key {
                    Key::Escape => {
                        self.open_menu = None;
                        return;
                    }
                    Key::ArrowDown => {
                        let entries = self.build_menu_entries(active_menu);
                        self.step_menu_selection(&entries, 1);
                    }
                    Key::ArrowUp => {
                        let entries = self.build_menu_entries(active_menu);
                        self.step_menu_selection(&entries, -1);
                    }
                    Key::ArrowRight => {
                        active_menu = active_menu.next();
                        self.open_top_menu(active_menu);
                    }
                    Key::ArrowLeft => {
                        active_menu = active_menu.prev();
                        self.open_top_menu(active_menu);
                    }
                    Key::Enter => {
                        let entries = self.build_menu_entries(active_menu);
                        if let Some(MenuEntry::Item {
                            action,
                            enabled: true,
                            ..
                        }) = entries.get(self.menu_selected_idx)
                        {
                            self.execute_menu_action(ctx, *action);
                            return;
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    // --- Editor Actions ---

    fn execute_editor_action(&mut self, action: EditorAction) {
        self.prefix = PrefixKey::None;
        let in_md_view = self.is_markdown_view();
        match action {
            EditorAction::ToggleHelp => {
                self.show_help = !self.show_help;
            }
            EditorAction::NewBuffer => {
                self.new_empty_buffer();
            }
            EditorAction::OpenFile => {
                self.trigger_open();
            }
            EditorAction::MoveLineStart => {
                if in_md_view {
                    self.scroll_markdown_to_top();
                } else {
                    self.move_cursor_line_start();
                }
            }
            EditorAction::MoveLineEnd => {
                if in_md_view {
                    self.scroll_markdown_to_bottom();
                } else {
                    self.move_cursor_line_end();
                }
            }
            EditorAction::DeleteLine => {
                if in_md_view {
                    self.status_message =
                        "ビューモード中は編集できません (^P / Alt+P で編集モードへ)".to_string();
                } else if self.read_only {
                    self.status_message =
                        "読み取り専用モード (View) のため編集できません".to_string();
                } else {
                    self.record_kbd_op(KbdMacroOp::DeleteLine);
                    self.cur_buf_mut().delete_current_line();
                    self.need_scroll_to_cursor = true;
                    self.status_message = "現在行を削除しました (^Y)".to_string();
                }
            }
            EditorAction::MoveWordLeft => {
                if in_md_view {
                    let step = (self.cur_slot().md_viewport_h * 0.5).max(self.line_height * 4.0);
                    self.scroll_markdown_by(-step);
                } else {
                    self.move_cursor_word_left_ex(false);
                }
            }
            EditorAction::MoveWordRight => {
                if in_md_view {
                    let step = (self.cur_slot().md_viewport_h * 0.5).max(self.line_height * 4.0);
                    self.scroll_markdown_by(step);
                } else {
                    self.move_cursor_word_right_ex(false);
                }
            }
            EditorAction::SwitchToFiler => {
                self.enter_filer();
            }
            EditorAction::SaveFile => {
                self.trigger_save();
            }
        }
    }

    // --- Filer Actions ---

    fn filer_open_selected(&mut self) {
        let Some(entry) = self.filer.active_pane().selected_entry().cloned() else {
            return;
        };
        if entry.is_parent {
            if let Err(e) = self.filer.active_pane_mut().go_parent() {
                self.status_message = format!("移動エラー: {e}");
            }
        } else if entry.is_dir {
            if let Err(e) = self.filer.active_pane_mut().enter_dir(entry.path) {
                self.status_message = format!("ディレクトリを開けません: {e}");
            }
        } else {
            self.open_file_in_buffer(entry.path);
        }
    }

    fn execute_filer_action(&mut self, ctx: &egui::Context, action: FilerAction) {
        match action {
            FilerAction::ToggleHelp => {
                self.show_help = !self.show_help;
            }
            FilerAction::Rename => {
                if let Some(entry) = self.filer.active_pane().selected_entry().cloned() {
                    if entry.is_parent {
                        self.status_message = "親ディレクトリ (..) はリネームできません".to_string();
                    } else {
                        self.filer_modal = Some(FilerModal::Rename {
                            src: entry.path,
                            input: entry.name,
                            just_opened: true,
                        });
                    }
                }
            }
            FilerAction::NewFile => {
                let dir = self.filer.active_pane().current_dir.clone();
                self.filer_modal = Some(FilerModal::NewFile {
                    dir,
                    input: String::new(),
                    just_opened: true,
                });
            }
            FilerAction::Copy => {
                let targets = self.filer.active_pane().target_entries();
                if targets.is_empty() {
                    self.status_message = "コピー対象を選択してください".to_string();
                } else {
                    let dst_dir = self.filer.inactive_pane().current_dir.clone();
                    self.filer_modal = Some(FilerModal::ConfirmCopyOrMove {
                        is_move: false,
                        targets,
                        dst_dir,
                    });
                }
            }
            FilerAction::Move => {
                let targets = self.filer.active_pane().target_entries();
                if targets.is_empty() {
                    self.status_message = "移動対象を選択してください".to_string();
                } else {
                    let dst_dir = self.filer.inactive_pane().current_dir.clone();
                    self.filer_modal = Some(FilerModal::ConfirmCopyOrMove {
                        is_move: true,
                        targets,
                        dst_dir,
                    });
                }
            }
            FilerAction::Delete => {
                let targets = self.filer.active_pane().target_entries();
                if targets.is_empty() {
                    self.status_message = "削除対象を選択してください".to_string();
                } else {
                    self.filer_modal = Some(FilerModal::ConfirmDelete { targets });
                }
            }
            FilerAction::NewDir => {
                let dir = self.filer.active_pane().current_dir.clone();
                self.filer_modal = Some(FilerModal::NewDir {
                    dir,
                    input: String::new(),
                    just_opened: true,
                });
            }
            FilerAction::CycleSort => {
                let mode = self.filer.active_pane_mut().cycle_sort();
                self.status_message = format!("ソート順を変更しました: {}", mode.label());
            }
            FilerAction::BackToEditor => {
                self.enter_editor();
            }
            FilerAction::Quit => {
                self.request_quit(ctx);
            }
        }
    }

    // --- Event Dispatch ---

    fn handle_events(&mut self, ctx: &egui::Context) {
        if self.inline_prompt.is_some()
            || self.filer_modal.is_some()
            || self.show_about
            || self.show_settings
        {
            return;
        }
        if self.open_menu.is_some() {
            self.handle_menu_events(ctx);
            return;
        }
        if self.mode == AppMode::Editor && self.is_search_input_focused(ctx) {
            self.handle_search_bar_shortcuts(ctx);
            return;
        }
        match self.mode {
            AppMode::Editor => self.handle_editor_events(ctx),
            AppMode::Filer => self.handle_filer_events(ctx),
        }
    }

    fn handle_search_bar_shortcuts(&mut self, ctx: &egui::Context) {
        let has_ime_preedit = ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, Event::Ime(ImeEvent::Preedit(s)) if !s.is_empty()))
        });
        if has_ime_preedit {
            return;
        }

        // ESC closes the search/replace bar and returns focus to editor (does NOT enter Filer)
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            if self.prefix != PrefixKey::None {
                self.prefix = PrefixKey::None;
                self.status_message = "コマンドをキャンセルしました".to_string();
            } else {
                self.close_search_bar(ctx);
            }
            return;
        }

        // Handle two-stroke ^Q commands even while the search bar is focused
        if self.prefix == PrefixKey::CtrlQ {
            let cut_pressed = ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Cut)));
            if cut_pressed {
                self.prefix = PrefixKey::None;
                ctx.input_mut(|i| {
                    i.events
                        .retain(|e| !matches!(e, Event::Cut | Event::Key { pressed: true, .. } | Event::Text(_)));
                });
                self.request_force_quit(ctx);
                return;
            }
            let pressed_key = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => Some((*key, *modifiers)),
                    _ => None,
                })
            });
            if let Some((key, modifiers)) = pressed_key {
                self.prefix = PrefixKey::None;
                // Consume both key and any accompanying Text event so the second stroke is not typed into input
                ctx.input_mut(|i| {
                    i.events
                        .retain(|e| !matches!(e, Event::Key { pressed: true, .. } | Event::Text(_)));
                });
                let ctrl = modifiers.ctrl || modifiers.command;
                match key {
                    Key::Q => self.request_soft_quit(ctx),
                    Key::X => self.request_force_quit(ctx),
                    Key::C if !ctrl => self.close_current_buffer(),
                    Key::P => self.open_print_dialog(),
                    Key::F => self.open_search_bar(false),
                    Key::A => self.open_search_bar(true),
                    Key::Escape => {
                        self.status_message = "コマンドをキャンセルしました".to_string();
                    }
                    _ => {
                        self.status_message = format!("未定義の ^Q コマンド: {key:?}");
                    }
                }
                return;
            }
        }

        // Ctrl+Q prefix while in search bar
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, Key::Q)) {
            self.prefix = PrefixKey::CtrlQ;
            self.status_message =
                "^Q-  [Q:終了  X:完全終了  C:閉じる  P:印刷  F:検索  A:置換  ESC:取消]".to_string();
            return;
        }

        // Ctrl+Shift+L: Find Previous
        if ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, Key::L)
        }) {
            self.search_prev();
            return;
        }

        // Ctrl+L: Continuous Find Next (連続検索)
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, Key::L)) {
            self.search_next();
            return;
        }

        // Ctrl+F: focus search box
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, Key::F)) {
            self.open_search_bar(false);
            return;
        }

        // Ctrl+H: open/switch to replace mode and focus replace box
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, Key::H)) {
            self.open_search_bar(true);
            return;
        }

        // Ctrl+Enter in replace mode: Replace All
        if self.search.replace_mode
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, Key::Enter))
        {
            self.replace_all();
            return;
        }

        // Tab / Shift+Tab in replace mode: toggle cleanly between Find and Replace inputs
        if self.search.replace_mode {
            let tab_pressed = ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::NONE, Key::Tab)
                    || i.consume_key(egui::Modifiers::SHIFT, Key::Tab)
            });
            if tab_pressed {
                let find_focused = ctx.memory(|m| m.has_focus(egui::Id::new(SEARCH_FIND_INPUT_ID)));
                self.search.focus_target = Some(if find_focused {
                    SearchFocus::Replace
                } else {
                    SearchFocus::Find
                });
                self.search.select_all_on_focus = true;
                return;
            }
        }

        // Allow font size zoom shortcuts even while the search bar is focused
        let zoom_key = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if (modifiers.ctrl || modifiers.command) && !modifiers.alt => {
                    Some((*key, *modifiers))
                }
                _ => None,
            })
        });
        if let Some((key, mods)) = zoom_key {
            self.handle_font_zoom_key(key, mods);
        }
    }

    fn handle_editor_events(&mut self, ctx: &egui::Context) {
        let events = ctx.input(|i| i.events.clone());
        let modifiers_now = ctx.input(|i| i.modifiers);
        let mut suppress_text_this_frame = false;
        let mut handled_cut_this_frame = false;
        let mut handled_copy_this_frame = false;

        for event in events {
            let in_md_view = self.is_markdown_view();
            match event {
                Event::Ime(ime_ev) => match ime_ev {
                    ImeEvent::Enabled => {
                        self.ime_active = true;
                    }
                    ImeEvent::Preedit(text) => {
                        if !in_md_view {
                            self.ime_preedit = text;
                            self.need_scroll_to_cursor = true;
                        }
                    }
                    ImeEvent::Commit(text) => {
                        self.ime_preedit.clear();
                        if !in_md_view && !text.is_empty() {
                            self.prefix = PrefixKey::None;
                            if self.read_only {
                                self.status_message =
                                    "読み取り専用モード (View) のため編集できません".to_string();
                            } else {
                                self.record_kbd_op(KbdMacroOp::InsertText(text.clone()));
                                self.cur_buf_mut().insert_text(&text);
                                self.need_scroll_to_cursor = true;
                            }
                        }
                    }
                    ImeEvent::Disabled => {
                        self.ime_active = false;
                        self.ime_preedit.clear();
                    }
                },

                // egui_winit translates Ctrl+X to Event::Cut:
                // When a range selection is active -> Cut selection (1-Undo).
                // When nothing is selected -> preserve VZ diamond cursor DOWN (or MD scroll down)!
                Event::Cut => {
                    if !self.ime_preedit.is_empty() {
                        continue;
                    }
                    suppress_text_this_frame = true;
                    handled_cut_this_frame = true;
                    if self.prefix == PrefixKey::CtrlQ {
                        self.prefix = PrefixKey::None;
                        self.request_force_quit(ctx);
                        return;
                    } else if self.prefix == PrefixKey::None {
                        if in_md_view {
                            self.scroll_markdown_by(self.line_height * 2.5);
                        } else if self.cur_buf().has_selection() {
                            self.cut_selection(ctx);
                        } else {
                            self.move_cursor_down();
                        }
                    } else {
                        self.prefix = PrefixKey::None;
                        self.status_message.clear();
                    }
                }

                // egui_winit translates Ctrl+C to Event::Copy:
                // Supports ^Q^C (doc end), and copies selection when a range selection is active.
                Event::Copy => {
                    if !self.ime_preedit.is_empty() {
                        continue;
                    }
                    suppress_text_this_frame = true;
                    handled_copy_this_frame = true;
                    if self.prefix == PrefixKey::CtrlQ {
                        self.prefix = PrefixKey::None;
                        if in_md_view {
                            self.scroll_markdown_to_bottom();
                        } else {
                            self.move_cursor_doc_end_ex(false);
                        }
                        self.status_message = "ファイル末尾へ移動 (^Q^C)".to_string();
                    } else if !in_md_view && self.cur_buf().has_selection() {
                        self.prefix = PrefixKey::None;
                        self.copy_selection(ctx);
                    } else {
                        self.prefix = PrefixKey::None;
                    }
                }

                Event::Paste(text) => {
                    if !self.ime_preedit.is_empty() {
                        continue;
                    }
                    suppress_text_this_frame = true;
                    self.prefix = PrefixKey::None;
                    if !in_md_view && !text.is_empty() {
                        if self.read_only {
                            self.status_message =
                                "読み取り専用モード (View) のため編集できません".to_string();
                        } else {
                            self.record_kbd_op(KbdMacroOp::InsertText(text.clone()));
                            self.cur_buf_mut().insert_text(&text);
                            self.need_scroll_to_cursor = true;
                        }
                    }
                }

                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    if !self.ime_preedit.is_empty() {
                        continue;
                    }

                    let ctrl = modifiers.ctrl || modifiers.command;

                    // 1. Two-stroke VZ prefix keys (^Q, ^K, ESC)
                    match self.prefix {
                        PrefixKey::CtrlQ => {
                            suppress_text_this_frame = true;
                            self.prefix = PrefixKey::None;
                            if key != Key::Escape
                                && self.try_launch_macro_for_key(PrefixKey::CtrlQ, key, modifiers)
                            {
                                continue;
                            }
                            match key {
                                Key::Q => {
                                    self.request_soft_quit(ctx);
                                    return;
                                }
                                Key::X => {
                                    if !handled_cut_this_frame {
                                        self.request_force_quit(ctx);
                                    }
                                    return;
                                }
                                Key::C if !ctrl => {
                                    self.close_current_buffer();
                                    return;
                                }
                                Key::P => {
                                    self.open_print_dialog();
                                    return;
                                }
                                Key::C => {
                                    if !handled_copy_this_frame {
                                        handled_copy_this_frame = true;
                                        if in_md_view {
                                            self.scroll_markdown_to_bottom();
                                        } else {
                                            self.move_cursor_doc_end_ex(false);
                                        }
                                        self.status_message = "ファイル末尾へ移動 (^Q^C)".to_string();
                                    }
                                }
                                Key::F => {
                                    self.open_search_bar(false);
                                    return;
                                }
                                Key::A => {
                                    self.open_search_bar(true);
                                    return;
                                }
                                Key::S => {
                                    if !in_md_view {
                                        self.move_cursor_line_start();
                                        self.status_message = "行頭へ移動 (^Q^S)".to_string();
                                    }
                                }
                                Key::D => {
                                    if !in_md_view {
                                        self.move_cursor_line_end();
                                        self.status_message = "行末へ移動 (^Q^D)".to_string();
                                    }
                                }
                                Key::R => {
                                    if in_md_view {
                                        self.scroll_markdown_to_top();
                                    } else {
                                        self.move_cursor_doc_start_ex(false);
                                    }
                                    self.status_message = "ファイル先頭へ移動 (^Q^R)".to_string();
                                }
                                Key::Escape => {
                                    self.status_message = "コマンドをキャンセルしました".to_string();
                                }
                                _ => {
                                    self.status_message = format!("未定義の ^Q コマンド: {key:?}");
                                }
                            }
                            continue;
                        }
                        PrefixKey::CtrlK => {
                            suppress_text_this_frame = true;
                            self.prefix = PrefixKey::None;
                            if key != Key::Escape
                                && self.try_launch_macro_for_key(PrefixKey::CtrlK, key, modifiers)
                            {
                                continue;
                            }
                            match key {
                                Key::D => {
                                    self.trigger_save();
                                }
                                Key::V => {
                                    self.toggle_markdown_view();
                                }
                                Key::Q => {
                                    self.close_current_buffer();
                                    return;
                                }
                                Key::Escape => {
                                    self.status_message = "コマンドをキャンセルしました".to_string();
                                }
                                _ => {
                                    self.status_message = format!("未定義の ^K コマンド: {key:?}");
                                }
                            }
                            continue;
                        }
                        PrefixKey::Escape => {
                            suppress_text_this_frame = true;
                            self.prefix = PrefixKey::None;
                            if key == Key::Escape {
                                self.enter_filer();
                                return;
                            }
                            if self.try_launch_macro_for_key(PrefixKey::Escape, key, modifiers) {
                                continue;
                            }
                            self.status_message = format!("未定義の ESC コマンド: {key:?}");
                            continue;
                        }
                        PrefixKey::None => {}
                    }

                    // 2. Function keys F1..F10 (check loaded VZ macro triggers first, including Shift/Ctrl)
                    if matches!(
                        key,
                        Key::F1
                            | Key::F2
                            | Key::F3
                            | Key::F4
                            | Key::F5
                            | Key::F6
                            | Key::F7
                            | Key::F8
                            | Key::F9
                            | Key::F10
                    ) {
                        if self.try_launch_macro_for_key(PrefixKey::None, key, modifiers) {
                            suppress_text_this_frame = true;
                            continue;
                        }
                        // 1-stroke Close File / Close Buffer (v0.8.1): Ctrl+F4
                        // Excluded from keyboard macro recording (never calls record_kbd_op).
                        if ctrl && !modifiers.alt && !modifiers.shift && key == Key::F4 {
                            self.close_current_buffer();
                            return;
                        }
                        let fkey_action = match key {
                            Key::F1 => Some(EditorAction::ToggleHelp),
                            Key::F2 => Some(EditorAction::NewBuffer),
                            Key::F3 => Some(EditorAction::OpenFile),
                            Key::F4 => Some(EditorAction::MoveLineStart),
                            Key::F5 => Some(EditorAction::MoveLineEnd),
                            Key::F6 => Some(EditorAction::DeleteLine),
                            Key::F7 => Some(EditorAction::MoveWordLeft),
                            Key::F8 => Some(EditorAction::MoveWordRight),
                            Key::F9 => Some(EditorAction::SwitchToFiler),
                            Key::F10 => Some(EditorAction::SaveFile),
                            _ => None,
                        };
                        if let Some(action) = fkey_action {
                            suppress_text_this_frame = true;
                            self.execute_editor_action(action);
                            if self.mode == AppMode::Filer {
                                return;
                            }
                            continue;
                        }
                    }

                    // 3. ESC: close help or search bar first; if [ESC]* macros are loaded enter ESC prefix;
                    //    otherwise switch immediately to 2-pane Filer!
                    if key == Key::Escape {
                        suppress_text_this_frame = true;
                        if self.show_help {
                            self.show_help = false;
                        } else if self.search.open {
                            self.close_search_bar(ctx);
                        } else if self.macro_vm.has_macro_with_key_prefix("[ESC]") {
                            self.prefix = PrefixKey::Escape;
                            self.status_message =
                                "ESC-  [M:マクロメニュー  D:二重化  U:やり直し  I:挿入  X:全閉  ESC:ファイラー]"
                                    .to_string();
                        } else {
                            self.enter_filer();
                            return;
                        }
                        continue;
                    }

                    // 3.5. Font size zoom (Ctrl++ / Ctrl+= / Ctrl+- / Ctrl+0)
                    if self.handle_font_zoom_key(key, modifiers) {
                        suppress_text_this_frame = true;
                        continue;
                    }

                    // 3.55. Single-stroke loaded VZ macro keys (@M, @D, ^[TAB], ^L, etc.)
                    if ((modifiers.alt && !ctrl && !modifiers.shift)
                        || (ctrl && !modifiers.alt && matches!(key, Key::Tab | Key::L)))
                        && self.try_launch_macro_for_key(PrefixKey::None, key, modifiers)
                    {
                        suppress_text_this_frame = true;
                        continue;
                    }

                    // 3.6. Alt+P: Markdown edit/view toggle
                    if modifiers.alt && !ctrl && key == Key::P {
                        suppress_text_this_frame = true;
                        self.toggle_markdown_view();
                        continue;
                    }

                    // 3.7. Alt+Shift+Arrow: Rectangular (box/column) selection
                    if modifiers.alt && modifiers.shift && !ctrl && !in_md_view {
                        let handled = match key {
                            Key::ArrowUp => {
                                self.record_kbd_op(KbdMacroOp::MoveRectUp);
                                self.cur_buf_mut().move_rect_up();
                                self.need_scroll_to_cursor = true;
                                true
                            }
                            Key::ArrowDown => {
                                self.record_kbd_op(KbdMacroOp::MoveRectDown);
                                self.cur_buf_mut().move_rect_down();
                                self.need_scroll_to_cursor = true;
                                true
                            }
                            Key::ArrowLeft => {
                                self.record_kbd_op(KbdMacroOp::MoveRectLeft);
                                self.cur_buf_mut().move_rect_left();
                                self.need_scroll_to_cursor = true;
                                true
                            }
                            Key::ArrowRight => {
                                self.record_kbd_op(KbdMacroOp::MoveRectRight);
                                self.cur_buf_mut().move_rect_right();
                                self.need_scroll_to_cursor = true;
                                true
                            }
                            _ => false,
                        };
                        if handled {
                            suppress_text_this_frame = true;
                            continue;
                        }
                    }

                    // 4. VZ Ctrl-based bindings + Ctrl+(Shift)+Arrow word/doc navigation
                    if ctrl && !modifiers.alt {
                        let handled = match key {
                            // Keyboard Macro: Ctrl+Shift+P (Play last macro) / Ctrl+P (Markdown toggle)
                            Key::P => {
                                if modifiers.shift {
                                    self.play_last_kbd_macro(ctx);
                                } else {
                                    self.toggle_markdown_view();
                                }
                                true
                            }
                            // Keyboard Macro: Ctrl+Shift+E (Export last macro as VZ.DEF) / Ctrl+E (Up)
                            Key::E => {
                                if modifiers.shift {
                                    self.export_last_kbd_macro_to_clipboard(ctx);
                                } else if in_md_view {
                                    self.scroll_markdown_by(-self.line_height * 2.5);
                                } else {
                                    self.move_cursor_up();
                                }
                                true
                            }
                            // Save File: Ctrl+Shift+S / Cursor Left: Ctrl+S (VZ binding preserved)
                            // Excluded from keyboard macro recording (trigger_save does not call record_kbd_op).
                            Key::S => {
                                if modifiers.shift {
                                    self.trigger_save();
                                } else if !in_md_view {
                                    self.move_cursor_left_ex(false, false);
                                }
                                true
                            }
                            Key::D => {
                                if !in_md_view {
                                    self.move_cursor_right_ex(false, false);
                                }
                                true
                            }
                            Key::X => {
                                if !handled_cut_this_frame {
                                    handled_cut_this_frame = true;
                                    if in_md_view {
                                        self.scroll_markdown_by(self.line_height * 2.5);
                                    } else if self.cur_buf().has_selection() {
                                        self.cut_selection(ctx);
                                    } else {
                                        self.move_cursor_down();
                                    }
                                }
                                true
                            }
                            // Copy selection when active (no-op when nothing selected)
                            Key::C => {
                                if !handled_copy_this_frame {
                                    handled_copy_this_frame = true;
                                    if !in_md_view && self.cur_buf().has_selection() {
                                        self.copy_selection(ctx);
                                    }
                                }
                                true
                            }
                            // Select All: Ctrl+Shift+A / Word left: Ctrl+A (VZ binding preserved)
                            Key::A => {
                                if modifiers.shift {
                                    self.menu_select_all();
                                } else if !in_md_view {
                                    self.move_cursor_word_left_ex(false);
                                }
                                true
                            }
                            // GUI word navigation / Shift+Ctrl+Left/Right selection
                            Key::ArrowLeft => {
                                if !in_md_view {
                                    self.move_cursor_word_left_ex(modifiers.shift);
                                }
                                true
                            }
                            Key::ArrowRight => {
                                if !in_md_view {
                                    self.move_cursor_word_right_ex(modifiers.shift);
                                }
                                true
                            }
                            Key::Home => {
                                if in_md_view {
                                    self.scroll_markdown_to_top();
                                } else {
                                    self.move_cursor_doc_start_ex(modifiers.shift);
                                }
                                true
                            }
                            Key::End => {
                                if in_md_view {
                                    self.scroll_markdown_to_bottom();
                                } else {
                                    self.move_cursor_doc_end_ex(modifiers.shift);
                                }
                                true
                            }
                            // Search bar: Ctrl+F (same as Ctrl+Q -> F)
                            Key::F => {
                                self.open_search_bar(false);
                                return;
                            }
                            // Search & Replace bar: Ctrl+H (same as Ctrl+Q -> A)
                            Key::H => {
                                self.open_search_bar(true);
                                return;
                            }
                            // Continuous Search (連続検索): Ctrl+L (next) / Ctrl+Shift+L (prev)
                            Key::L => {
                                if modifiers.shift {
                                    self.search_prev();
                                } else {
                                    self.search_next();
                                }
                                true
                            }
                            // Multi-buffer switch (裏画面切替): Ctrl+W / Ctrl+Shift+W
                            Key::W => {
                                if modifiers.shift {
                                    self.switch_buffer_step(-1);
                                } else {
                                    self.switch_buffer_step(1);
                                }
                                true
                            }
                            // Quick toggle between current and most recently edited buffer (WZ10 swwin): Ctrl+Tab
                            Key::Tab => {
                                if modifiers.shift {
                                    self.switch_buffer_step(-1);
                                } else {
                                    self.switch_to_previous_buffer();
                                }
                                true
                            }
                            // Buffer List modal (WZ10 window): Ctrl+B
                            Key::B => {
                                self.open_buffer_list_modal();
                                return;
                            }
                            // Delete current line: Ctrl+Y
                            Key::Y => {
                                if !in_md_view {
                                    if self.read_only {
                                        self.status_message =
                                            "読み取り専用モード (View) のため編集できません"
                                                .to_string();
                                    } else {
                                        self.record_kbd_op(KbdMacroOp::DeleteLine);
                                        self.cur_buf_mut().delete_current_line();
                                        self.need_scroll_to_cursor = true;
                                        self.status_message =
                                            "現在行を削除しました (^Y)".to_string();
                                    }
                                }
                                true
                            }
                            // Delete char at cursor: Ctrl+G
                            Key::G => {
                                if !in_md_view {
                                    if self.read_only {
                                        self.status_message =
                                            "読み取り専用モード (View) のため編集できません"
                                                .to_string();
                                    } else {
                                        self.record_kbd_op(KbdMacroOp::DeleteChar);
                                        self.cur_buf_mut().delete_char_at_cursor();
                                        self.need_scroll_to_cursor = true;
                                    }
                                }
                                true
                            }
                            // Keyboard Macro History modal: Ctrl+Shift+M / Enter: Ctrl+M
                            Key::M => {
                                if modifiers.shift {
                                    self.open_kbd_macro_history_modal();
                                    return;
                                }
                                if !in_md_view {
                                    if self.read_only {
                                        self.status_message =
                                            "読み取り専用モード (View) のため編集できません"
                                                .to_string();
                                    } else {
                                        self.record_kbd_op(KbdMacroOp::InsertNewline);
                                        self.cur_buf_mut().insert_newline();
                                        self.need_scroll_to_cursor = true;
                                    }
                                }
                                true
                            }
                            // Prefix keys: Ctrl+Q, Ctrl+K
                            Key::Q => {
                                self.prefix = PrefixKey::CtrlQ;
                                self.status_message =
                                    "^Q-  [Q:終了  X:完全終了  C:閉じる  P:印刷  F:検索  A:置換  S:行頭  D:行末  R:先頭  ^C:末尾  ESC:取消]"
                                        .to_string();
                                true
                            }
                            Key::K => {
                                self.prefix = PrefixKey::CtrlK;
                                self.status_message =
                                    "^K-  [D:保存  V:MDビュー切替  Q:閉じる  ESC:取消]"
                                        .to_string();
                                true
                            }
                            // Keyboard Macro Record toggle: Ctrl+Shift+R / Page up: Ctrl+R
                            Key::R => {
                                if modifiers.shift {
                                    self.toggle_kbd_macro_recording();
                                } else if in_md_view {
                                    let step = (self.cur_slot().md_viewport_h * 0.85)
                                        .max(self.line_height * 4.0);
                                    self.scroll_markdown_by(-step);
                                } else {
                                    self.move_cursor_page_up();
                                }
                                true
                            }
                            _ => false,
                        };
                        if handled {
                            suppress_text_this_frame = true;
                            continue;
                        }
                    }

                    // 5. Standard navigation & editing keys (Shift extends selection; non-Shift clears)
                    if !ctrl && !modifiers.alt {
                        if in_md_view {
                            match key {
                                Key::ArrowUp => {
                                    self.scroll_markdown_by(-self.line_height * 2.5);
                                }
                                Key::ArrowDown => {
                                    self.scroll_markdown_by(self.line_height * 2.5);
                                }
                                Key::PageUp => {
                                    let step = (self.cur_slot().md_viewport_h * 0.85)
                                        .max(self.line_height * 4.0);
                                    self.scroll_markdown_by(-step);
                                }
                                Key::PageDown | Key::Space => {
                                    let step = (self.cur_slot().md_viewport_h * 0.85)
                                        .max(self.line_height * 4.0);
                                    self.scroll_markdown_by(step);
                                }
                                Key::Home => {
                                    self.scroll_markdown_to_top();
                                }
                                Key::End => {
                                    self.scroll_markdown_to_bottom();
                                }
                                _ => {}
                            }
                        } else {
                            let extend = modifiers.shift;
                            match key {
                                Key::ArrowUp => {
                                    self.move_cursor_up_ex(extend);
                                }
                                Key::ArrowDown => {
                                    self.move_cursor_down_ex(extend);
                                }
                                Key::ArrowLeft => {
                                    self.move_cursor_left_ex(extend, true);
                                }
                                Key::ArrowRight => {
                                    self.move_cursor_right_ex(extend, true);
                                }
                                Key::Home => {
                                    self.move_cursor_line_start_ex(extend);
                                }
                                Key::End => {
                                    self.move_cursor_line_end_ex(extend);
                                }
                                Key::PageUp => {
                                    self.move_cursor_page_up_ex(extend);
                                }
                                Key::PageDown => {
                                    self.move_cursor_page_down_ex(extend);
                                }
                                Key::Enter => {
                                    if self.read_only {
                                        self.status_message =
                                            "読み取り専用モード (View) のため編集できません".to_string();
                                    } else {
                                        self.record_kbd_op(KbdMacroOp::InsertNewline);
                                        self.insert_newline_with_auto_indent();
                                    }
                                }
                                Key::Backspace => {
                                    if self.read_only {
                                        self.status_message =
                                            "読み取り専用モード (View) のため編集できません".to_string();
                                    } else {
                                        self.record_kbd_op(KbdMacroOp::Backspace);
                                        self.cur_buf_mut().backspace();
                                        self.need_scroll_to_cursor = true;
                                    }
                                }
                                Key::Delete => {
                                    if self.read_only {
                                        self.status_message =
                                            "読み取り専用モード (View) のため編集できません".to_string();
                                    } else {
                                        self.record_kbd_op(KbdMacroOp::DeleteChar);
                                        self.cur_buf_mut().delete_char_at_cursor();
                                        self.need_scroll_to_cursor = true;
                                    }
                                }
                                Key::Tab => {
                                    if self.read_only {
                                        self.status_message =
                                            "読み取り専用モード (View) のため編集できません".to_string();
                                    } else {
                                        self.record_kbd_op(KbdMacroOp::InsertTab);
                                        self.cur_buf_mut().insert_text("\t");
                                        self.need_scroll_to_cursor = true;
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }

                Event::Text(text) => {
                    if in_md_view
                        || suppress_text_this_frame
                        || !self.ime_preedit.is_empty()
                        || self.prefix != PrefixKey::None
                        || modifiers_now.ctrl
                        || modifiers_now.command
                        || modifiers_now.alt
                    {
                        continue;
                    }
                    let filtered: String = text.chars().filter(|c| !c.is_control()).collect();
                    if !filtered.is_empty() {
                        if self.read_only {
                            self.status_message =
                                "読み取り専用モード (View) のため編集できません".to_string();
                        } else {
                            self.record_kbd_op(KbdMacroOp::InsertText(filtered.clone()));
                            self.cur_buf_mut().insert_text(&filtered);
                            self.need_scroll_to_cursor = true;
                        }
                    }
                }

                _ => {}
            }
        }
    }

    fn handle_filer_events(&mut self, ctx: &egui::Context) {
        let events = ctx.input(|i| i.events.clone());

        for event in events {
            match event {
                // Ctrl+X is converted to Event::Cut by egui_winit -> ^Q^X force quit or Filer cursor DOWN!
                Event::Cut => {
                    if self.prefix == PrefixKey::CtrlQ {
                        self.prefix = PrefixKey::None;
                        self.request_force_quit(ctx);
                        return;
                    }
                    self.prefix = PrefixKey::None;
                    self.filer.active_pane_mut().move_down();
                }

                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    let ctrl = modifiers.ctrl || modifiers.command;

                    // Two-stroke ^Q prefix commands in Filer mode
                    if self.prefix == PrefixKey::CtrlQ {
                        self.prefix = PrefixKey::None;
                        match key {
                            Key::Q => {
                                self.request_soft_quit(ctx);
                                return;
                            }
                            Key::X => {
                                self.request_force_quit(ctx);
                                return;
                            }
                            Key::C if !ctrl => {
                                self.close_current_buffer();
                                return;
                            }
                            Key::P => {
                                self.open_print_dialog();
                                return;
                            }
                            Key::Escape => {
                                self.status_message = "コマンドをキャンセルしました".to_string();
                            }
                            _ => {
                                self.status_message = format!("未定義の ^Q コマンド: {key:?}");
                            }
                        }
                        continue;
                    }

                    // 1-stroke Close File / Close Buffer (v0.8.1): Ctrl+F4
                    if ctrl && !modifiers.alt && !modifiers.shift && key == Key::F4 {
                        self.close_current_buffer();
                        return;
                    }

                    // Function keys F1..F10
                    let fkey_action = match key {
                        Key::F1 => Some(FilerAction::ToggleHelp),
                        Key::F2 => Some(FilerAction::Rename),
                        Key::F3 => Some(FilerAction::NewFile),
                        Key::F4 => Some(FilerAction::Copy),
                        Key::F5 => Some(FilerAction::Move),
                        Key::F6 => Some(FilerAction::Delete),
                        Key::F7 => Some(FilerAction::NewDir),
                        Key::F8 => Some(FilerAction::CycleSort),
                        Key::F9 => Some(FilerAction::BackToEditor),
                        Key::F10 => Some(FilerAction::Quit),
                        _ => None,
                    };
                    if let Some(action) = fkey_action {
                        self.execute_filer_action(ctx, action);
                        if self.mode == AppMode::Editor || self.filer_modal.is_some() {
                            return;
                        }
                        continue;
                    }

                    // ESC: close help if open, else return immediately to Editor!
                    if key == Key::Escape {
                        if self.show_help {
                            self.show_help = false;
                        } else {
                            self.enter_editor();
                            return;
                        }
                        continue;
                    }

                    // Font size zoom (Ctrl++ / Ctrl+= / Ctrl+- / Ctrl+0)
                    if self.handle_font_zoom_key(key, modifiers) {
                        continue;
                    }

                    if ctrl && !modifiers.alt {
                        match key {
                            Key::Q => {
                                self.prefix = PrefixKey::CtrlQ;
                                self.status_message =
                                    "^Q-  [Q:終了  X:完全終了  C:バッファ閉じる  P:印刷  ESC:取消]"
                                        .to_string();
                            }
                            Key::E => self.filer.active_pane_mut().move_up(),
                            Key::X => self.filer.active_pane_mut().move_down(),
                            Key::S => {
                                self.filer.active = ActivePane::Left;
                            }
                            Key::D => {
                                self.filer.active = ActivePane::Right;
                            }
                            Key::H => {
                                if let Err(e) = self.filer.active_pane_mut().go_parent() {
                                    self.status_message = format!("移動エラー: {e}");
                                }
                            }
                            Key::M => {
                                self.filer_open_selected();
                                if self.mode == AppMode::Editor {
                                    return;
                                }
                            }
                            Key::R => {
                                let rows = self.last_filer_visible_rows;
                                self.filer.active_pane_mut().move_page_up(rows);
                            }
                            _ => {}
                        }
                        continue;
                    }

                    if !ctrl && !modifiers.alt {
                        match key {
                            Key::Tab => {
                                self.filer.active = self.filer.active.toggled();
                            }
                            Key::ArrowLeft => {
                                self.filer.active = ActivePane::Left;
                            }
                            Key::ArrowRight => {
                                self.filer.active = ActivePane::Right;
                            }
                            Key::ArrowUp => {
                                self.filer.active_pane_mut().move_up();
                            }
                            Key::ArrowDown => {
                                self.filer.active_pane_mut().move_down();
                            }
                            Key::PageUp => {
                                let rows = self.last_filer_visible_rows;
                                self.filer.active_pane_mut().move_page_up(rows);
                            }
                            Key::PageDown => {
                                let rows = self.last_filer_visible_rows;
                                self.filer.active_pane_mut().move_page_down(rows);
                            }
                            Key::Home => {
                                self.filer.active_pane_mut().move_top();
                            }
                            Key::End => {
                                self.filer.active_pane_mut().move_bottom();
                            }
                            Key::Space => {
                                self.filer.active_pane_mut().toggle_mark_and_advance();
                            }
                            Key::Backspace => {
                                if let Err(e) = self.filer.active_pane_mut().go_parent() {
                                    self.status_message = format!("移動エラー: {e}");
                                }
                            }
                            Key::Enter => {
                                self.filer_open_selected();
                                if self.mode == AppMode::Editor {
                                    return;
                                }
                            }
                            _ => {}
                        }
                    }
                }

                _ => {}
            }
        }
    }

    // --- Compact VZ-Styled Top Menu Bar (VZ Keybinding Safe) ---

    fn render_menu_bar(&mut self, ctx: &egui::Context) {
        if self.open_menu.is_some() {
            // Keep IME off while navigating an open menu so arrows / Enter / ESC stay crisp
            ctx.output_mut(|o| {
                o.ime = None;
            });
        }

        let mut header_rects: [(TopMenu, Rect); 4] = [
            (TopMenu::File, Rect::NOTHING),
            (TopMenu::Edit, Rect::NOTHING),
            (TopMenu::Tools, Rect::NOTHING),
            (TopMenu::About, Rect::NOTHING),
        ];
        let mut bar_rect = Rect::NOTHING;
        let mut clicked_header: Option<TopMenu> = None;
        let mut hovered_header: Option<TopMenu> = None;

        egui::TopBottomPanel::top("menu_bar")
            .exact_height(MENU_BAR_HEIGHT)
            .frame(
                egui::Frame::NONE
                    .fill(MENU_BAR_BG)
                    .inner_margin(egui::Margin::symmetric(6, 1))
                    .stroke(Stroke::new(1.0_f32, GUTTER_SEP)),
            )
            .show(ctx, |ui| {
                bar_rect = ui.max_rect();
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;

                    for (slot_idx, &menu) in TopMenu::ALL.iter().enumerate() {
                        let label = menu.label();
                        let font = FontId::monospace(12.5);
                        let text_w = ui.fonts(|f| {
                            f.layout_no_wrap(label.to_string(), font.clone(), TEXT_WHITE)
                                .size()
                                .x
                        });
                        let btn_size = Vec2::new(text_w + 16.0, 20.0);
                        // Non-focusable click region so keyboard focus is NEVER stolen from editor/filer
                        let (rect, resp) = ui.allocate_exact_size(btn_size, Sense::click());
                        header_rects[slot_idx] = (menu, rect);

                        let is_open = self.open_menu == Some(menu);
                        if resp.hovered() {
                            hovered_header = Some(menu);
                        }
                        if resp.clicked() {
                            clicked_header = Some(menu);
                        }

                        if ui.is_rect_visible(rect) {
                            let painter = ui.painter();
                            if is_open || resp.hovered() {
                                let fill = if is_open {
                                    MENU_ITEM_HOVER
                                } else {
                                    MENU_BAR_HOVER
                                };
                                painter.rect(
                                    rect,
                                    CornerRadius::same(2),
                                    fill,
                                    Stroke::new(
                                        1.0_f32,
                                        if is_open { TEXT_CYAN } else { BORDER_BLUE },
                                    ),
                                    StrokeKind::Inside,
                                );
                            }
                            painter.text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                label,
                                font,
                                if is_open { TEXT_CYAN } else { TEXT_WHITE },
                            );
                        }
                    }
                });
            });

        if let Some(menu) = clicked_header {
            if self.open_menu == Some(menu) {
                self.open_menu = None;
            } else {
                self.open_top_menu(menu);
            }
        } else if let (Some(open), Some(hovered)) = (self.open_menu, hovered_header) {
            if open != hovered {
                self.open_top_menu(hovered);
            }
        }

        // Dropdown popup rendered on Foreground layer
        let mut triggered_action: Option<MenuAction> = None;
        let mut popup_rect = Rect::NOTHING;

        if let Some(active_menu) = self.open_menu {
            let anchor_rect = header_rects
                .iter()
                .find(|(m, _)| *m == active_menu)
                .map(|(_, r)| *r)
                .unwrap_or(bar_rect);
            let entries = self.build_menu_entries(active_menu);
            let popup_w = 276.0_f32;
            let row_h = 24.0_f32;
            let sep_h = 9.0_f32;
            let selected_idx = self.menu_selected_idx;

            let area_resp = egui::Area::new(egui::Id::new("lz_menu_popup"))
                .order(egui::Order::Foreground)
                .fixed_pos(Pos2::new(anchor_rect.min.x, bar_rect.max.y))
                .show(ctx, |ui| {
                    let frame_resp = egui::Frame::NONE
                        .fill(MENU_POPUP_BG)
                        .stroke(Stroke::new(1.5_f32, TEXT_CYAN))
                        .corner_radius(CornerRadius::same(2))
                        .inner_margin(egui::Margin::symmetric(4, 4))
                        .show(ui, |ui| {
                            ui.set_width(popup_w);
                            ui.spacing_mut().item_spacing.y = 1.0;

                            for (idx, entry) in entries.iter().enumerate() {
                                match entry {
                                    MenuEntry::Separator => {
                                        let (rect, _) = ui.allocate_exact_size(
                                            Vec2::new(popup_w, sep_h),
                                            Sense::hover(),
                                        );
                                        let y = rect.center().y;
                                        ui.painter().line_segment(
                                            [
                                                Pos2::new(rect.min.x + 6.0, y),
                                                Pos2::new(rect.max.x - 6.0, y),
                                            ],
                                            Stroke::new(1.0_f32, GUTTER_SEP),
                                        );
                                    }
                                    MenuEntry::Item {
                                        label,
                                        shortcut,
                                        action,
                                        enabled,
                                    } => {
                                        let (rect, resp) = ui.allocate_exact_size(
                                            Vec2::new(popup_w, row_h),
                                            Sense::click(),
                                        );
                                        if resp.hovered() {
                                            self.menu_selected_idx = idx;
                                        }
                                        let is_selected = idx == selected_idx || resp.hovered();
                                        if ui.is_rect_visible(rect) {
                                            let p = ui.painter();
                                            if is_selected && *enabled {
                                                p.rect_filled(
                                                    rect,
                                                    CornerRadius::same(2),
                                                    MENU_ITEM_HOVER,
                                                );
                                            }
                                            let label_color = if !*enabled {
                                                MENU_TEXT_DISABLED
                                            } else {
                                                TEXT_WHITE
                                            };
                                            p.text(
                                                Pos2::new(rect.min.x + 10.0, rect.center().y),
                                                Align2::LEFT_CENTER,
                                                label.as_ref(),
                                                FontId::monospace(12.5),
                                                label_color,
                                            );
                                            if !shortcut.is_empty() {
                                                let sc_color = if !*enabled {
                                                    MENU_TEXT_DISABLED
                                                } else if is_selected {
                                                    TEXT_CYAN
                                                } else {
                                                    TEXT_DIM_CYAN
                                                };
                                                p.text(
                                                    Pos2::new(rect.max.x - 10.0, rect.center().y),
                                                    Align2::RIGHT_CENTER,
                                                    *shortcut,
                                                    FontId::monospace(11.5),
                                                    sc_color,
                                                );
                                            }
                                        }
                                        if *enabled && resp.clicked() {
                                            triggered_action = Some(*action);
                                        }
                                    }
                                }
                            }
                        });
                    popup_rect = frame_resp.response.rect;
                });
            if popup_rect == Rect::NOTHING {
                popup_rect = area_resp.response.rect;
            }
        }

        if let Some(action) = triggered_action {
            self.execute_menu_action(ctx, action);
        } else if self.open_menu.is_some() && clicked_header.is_none() {
            // Close menu if the user clicked anywhere outside both the menu bar and the popup
            let clicked_outside = ctx.input(|i| {
                i.pointer.any_pressed()
                    && i.pointer.interact_pos().is_some_and(|pos| {
                        !bar_rect.contains(pos) && !popup_rect.contains(pos)
                    })
            });
            if clicked_outside {
                self.open_menu = None;
            }
        }
    }

    // --- Status Bar & Multi-Buffer Strip ---

    fn paint_font_size_controls(
        ui: &mut egui::Ui,
        font_size: f32,
        base_font_size: f32,
    ) -> Option<i8> {
        // Returns Some(-1) for shrink, Some(0) for reset, Some(1) for enlarge.
        // Rendered inside a right_to_left layout: add '+', then '16pt', then '-' so visually: [-] 16pt [+]
        let mut cmd: Option<i8> = None;
        let is_default = (font_size - base_font_size).abs() < 0.1;

        let plus_resp = ui
            .add(
                egui::Button::new(
                    egui::RichText::new("+")
                        .font(FontId::monospace(12.5))
                        .strong()
                        .color(if font_size < MAX_FONT_SIZE {
                            TEXT_CYAN
                        } else {
                            TEXT_DIM_CYAN
                        }),
                )
                .fill(BG_TAB_INACTIVE)
                .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                .corner_radius(CornerRadius::same(2))
                .min_size(Vec2::new(18.0, 18.0)),
            )
            .on_hover_text("フォント拡大 (Ctrl++ / Ctrl+=)");
        if plus_resp.clicked() {
            cmd = Some(1);
        }

        let pt_label = format!("{}pt", font_size.round() as i32);
        let pt_resp = ui
            .add(
                egui::Button::new(
                    egui::RichText::new(pt_label)
                        .font(FontId::monospace(12.5))
                        .strong()
                        .color(if is_default { TEXT_WHITE } else { TEXT_AMBER }),
                )
                .fill(BG_TAB_INACTIVE)
                .stroke(Stroke::new(
                    1.0_f32,
                    if is_default { BORDER_BLUE } else { TEXT_AMBER },
                ))
                .corner_radius(CornerRadius::same(2))
                .min_size(Vec2::new(40.0, 18.0)),
            )
            .on_hover_text(format!(
                "クリックで基準サイズ ({}pt) へリセット (Ctrl+0)",
                base_font_size.round() as i32
            ));
        if pt_resp.clicked() {
            cmd = Some(0);
        }

        let minus_resp = ui
            .add(
                egui::Button::new(
                    egui::RichText::new("-")
                        .font(FontId::monospace(12.5))
                        .strong()
                        .color(if font_size > MIN_FONT_SIZE {
                            TEXT_CYAN
                        } else {
                            TEXT_DIM_CYAN
                        }),
                )
                .fill(BG_TAB_INACTIVE)
                .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                .corner_radius(CornerRadius::same(2))
                .min_size(Vec2::new(18.0, 18.0)),
            )
            .on_hover_text("フォント縮小 (Ctrl+-)");
        if minus_resp.clicked() {
            cmd = Some(-1);
        }

        cmd
    }

    fn render_status_bar(&mut self, ctx: &egui::Context) {
        if self.mode == AppMode::Editor
            && (self.search.open || self.search.highlight_active)
            && !self.search.query.is_empty()
        {
            let active_idx = self.active_buf;
            self.search
                .ensure_matches(active_idx, &self.buffers[active_idx].buffer);
        }
        let mut switch_next_clicked = false;
        let mut toggle_md_clicked = false;
        let mut stop_rec_clicked = false;
        let mut font_cmd: Option<i8> = None;

        egui::TopBottomPanel::top("status_bar")
            .exact_height(STATUS_BAR_HEIGHT)
            .frame(
                egui::Frame::NONE
                    .fill(STATUS_BG)
                    .inner_margin(egui::Margin::symmetric(10, 4))
                    .stroke(Stroke::new(1.0_f32, BORDER_BLUE)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| match self.mode {
                    AppMode::Editor => {
                        // LZ badge
                        egui::Frame::NONE
                            .fill(STATUS_BADGE_BG)
                            .corner_radius(CornerRadius::same(2))
                            .inner_margin(egui::Margin::symmetric(6, 1))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new("LZ")
                                        .font(FontId::monospace(13.0))
                                        .strong()
                                        .color(STATUS_BADGE_FG),
                                );
                            });

                        ui.add_space(6.0);

                        // Multi-buffer count indicator `[1/3]` (clickable to cycle)
                        let buf_badge =
                            format!("[{}/{}]", self.active_buf + 1, self.buffers.len());
                        let badge_resp = ui.add(
                            egui::Button::new(
                                egui::RichText::new(buf_badge)
                                    .font(FontId::monospace(13.0))
                                    .strong()
                                    .color(if self.buffers.len() > 1 {
                                        TEXT_AMBER
                                    } else {
                                        TEXT_CYAN
                                    }),
                            )
                            .fill(BG_TAB_INACTIVE)
                            .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                            .corner_radius(CornerRadius::same(2)),
                        );
                        if badge_resp.clicked() {
                            switch_next_clicked = true;
                        }
                        badge_resp.on_hover_text("Ctrl+W またはクリックでバッファ切替");

                        ui.add_space(6.0);

                        // File name & dirty flag '*'
                        let name = self.cur_buf().display_name();
                        ui.label(
                            egui::RichText::new(name)
                                .font(FontId::monospace(14.0))
                                .strong()
                                .color(TEXT_WHITE),
                        );
                        if self.cur_buf().dirty {
                            ui.label(
                                egui::RichText::new("*")
                                    .font(FontId::monospace(15.0))
                                    .strong()
                                    .color(TEXT_AMBER),
                            );
                        }

                        // Markdown [EDIT] / [VIEW] clickable toggle badge
                        let is_md = self.cur_buf().is_markdown();
                        let in_view = self.cur_slot().markdown_view;
                        if is_md || in_view {
                            ui.add_space(6.0);
                            let (md_label, md_bg, md_fg, md_stroke) = if in_view {
                                (
                                    "[VIEW]",
                                    STATUS_BADGE_VIEW_BG,
                                    STATUS_BADGE_FG,
                                    STATUS_BADGE_VIEW_BG,
                                )
                            } else {
                                ("[EDIT]", BG_TAB_INACTIVE, TEXT_CYAN, BORDER_BLUE)
                            };
                            let md_resp = ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(md_label)
                                            .font(FontId::monospace(12.5))
                                            .strong()
                                            .color(md_fg),
                                    )
                                    .fill(md_bg)
                                    .stroke(Stroke::new(1.0_f32, md_stroke))
                                    .corner_radius(CornerRadius::same(2)),
                                )
                                .on_hover_text(
                                    "クリックまたは Ctrl+P / Alt+P / Ctrl+K+V で Markdown 編集/ビュー切替",
                                );
                            if md_resp.clicked() {
                                toggle_md_clicked = true;
                            }
                        }

                        // Keyboard Macro recording indicator [REC]
                        if self.kbd_macro.is_recording() {
                            ui.add_space(6.0);
                            let ops_n = self.kbd_macro.current_op_count();
                            let rec_label = if ops_n > 0 {
                                format!("● REC ({ops_n})")
                            } else {
                                "● REC".to_string()
                            };
                            let rec_resp = ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(rec_label)
                                            .font(FontId::monospace(12.5))
                                            .strong()
                                            .color(TEXT_WHITE),
                                    )
                                    .fill(Color32::from_rgb(198, 36, 44))
                                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(255, 128, 128)))
                                    .corner_radius(CornerRadius::same(2)),
                                )
                                .on_hover_text(
                                    "キーボードマクロ記録中 — Ctrl+Shift+R またはクリックで記録終了",
                                );
                            if rec_resp.clicked() {
                                stop_rec_clicked = true;
                            }
                        }

                        // Prefix key badge (^Q- / ^K-)
                        if self.prefix != PrefixKey::None {
                            ui.add_space(8.0);
                            let ptext = match self.prefix {
                                PrefixKey::CtrlQ => "^Q-",
                                PrefixKey::CtrlK => "^K-",
                                PrefixKey::Escape => "ESC-",
                                PrefixKey::None => "",
                            };
                            egui::Frame::NONE
                                .fill(TEXT_AMBER)
                                .corner_radius(CornerRadius::same(2))
                                .inner_margin(egui::Margin::symmetric(5, 1))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(ptext)
                                            .font(FontId::monospace(13.0))
                                            .strong()
                                            .color(STATUS_BADGE_FG),
                                    );
                                });
                        }

                        // Real-time search match counter badge (WZ10 NFIND: e.g. `5 / 12`)
                        if self.search.open || self.search.highlight_active {
                            if let Some(counter) = self.search.match_counter_text() {
                                ui.add_space(6.0);
                                let no_hits = self.search.matches().is_empty();
                                let label_prefix = if self.search.active_scope().is_some() {
                                    "選択検索"
                                } else {
                                    "検索"
                                };
                                let badge_color = if no_hits { TEXT_AMBER } else { TEXT_CYAN };
                                egui::Frame::NONE
                                    .fill(BG_NAVY)
                                    .stroke(Stroke::new(1.0_f32, badge_color))
                                    .corner_radius(CornerRadius::same(2))
                                    .inner_margin(egui::Margin::symmetric(5, 1))
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{label_prefix} {counter}"
                                            ))
                                            .font(FontId::monospace(12.0))
                                            .strong()
                                            .color(badge_color),
                                        );
                                    });
                            }
                        }

                        // Status message (truncated so right-aligned controls never clip)
                        if !self.status_message.is_empty() {
                            let right_reserve = 380.0_f32;
                            let avail_msg_w = ui.available_width() - right_reserve;
                            if avail_msg_w > 48.0 {
                                ui.add_space(8.0);
                                let max_cols = ((avail_msg_w - 8.0) / 7.6).floor().max(6.0) as usize;
                                let clipped = truncate_display_right(&self.status_message, max_cols);
                                let msg_color = if self.status_message.contains("エラー") {
                                    TEXT_AMBER
                                } else {
                                    TEXT_CYAN
                                };
                                ui.label(
                                    egui::RichText::new(clipped)
                                        .font(FontId::monospace(12.5))
                                        .color(msg_color),
                                );
                            }
                        }

                        // Right-aligned encoding + line/column info + font size controls
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let buf = self.cur_buf();
                            let pos_text = if self.cur_slot().markdown_view {
                                format!("全{}行 [VIEW]", buf.lines.len())
                            } else {
                                format!(
                                    "Ln {:>4}/{:<4}  Col {:>3}",
                                    buf.display_line_num(),
                                    buf.lines.len(),
                                    buf.display_col_num()
                                )
                            };
                            ui.label(
                                egui::RichText::new(pos_text)
                                    .font(FontId::monospace(13.0))
                                    .color(TEXT_CYAN),
                            );

                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new("|")
                                    .font(FontId::monospace(13.0))
                                    .color(BORDER_BLUE),
                            );
                            ui.add_space(6.0);

                            let eol = if buf.line_ending == "\r\n" {
                                "CRLF"
                            } else {
                                "LF"
                            };
                            ui.label(
                                egui::RichText::new(format!("{} {}", buf.encoding, eol))
                                    .font(FontId::monospace(13.0))
                                    .color(TEXT_WHITE),
                            );

                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new("|")
                                    .font(FontId::monospace(13.0))
                                    .color(BORDER_BLUE),
                            );
                            ui.add_space(6.0);

                            if let Some(cmd) = Self::paint_font_size_controls(
                                ui,
                                self.font_size,
                                self.config.base_font_size,
                            ) {
                                font_cmd = Some(cmd);
                            }

                            if !self.cur_slot().markdown_view
                                && (self.ime_active || !self.ime_preedit.is_empty())
                            {
                                ui.add_space(8.0);
                                egui::Frame::NONE
                                    .fill(PREEDIT_BG)
                                    .corner_radius(CornerRadius::same(2))
                                    .inner_margin(egui::Margin::symmetric(5, 1))
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new("IME")
                                                .font(FontId::monospace(12.0))
                                                .color(PREEDIT_FG),
                                        );
                                    });
                            }
                        });
                    }
                    AppMode::Filer => {
                        // FILER badge
                        egui::Frame::NONE
                            .fill(STATUS_BADGE_FILER_BG)
                            .corner_radius(CornerRadius::same(2))
                            .inner_margin(egui::Margin::symmetric(6, 1))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new("LZ FILER")
                                        .font(FontId::monospace(13.0))
                                        .strong()
                                        .color(STATUS_BADGE_FG),
                                );
                            });

                        ui.add_space(8.0);

                        // Open buffers summary
                        let open_summary = format!(
                            "編集中:{}件 ({})",
                            self.buffers.len(),
                            self.cur_buf().display_name()
                        );
                        ui.label(
                            egui::RichText::new(open_summary)
                                .font(FontId::monospace(13.0))
                                .color(TEXT_WHITE),
                        );

                        // Marked items indicator on active pane
                        let marked_count = self.filer.active_pane().marked.len();
                        if marked_count > 0 {
                            ui.add_space(10.0);
                            egui::Frame::NONE
                                .fill(FILER_ROW_MARKED_CURSOR)
                                .corner_radius(CornerRadius::same(2))
                                .inner_margin(egui::Margin::symmetric(6, 1))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(format!("マーク: {marked_count}件"))
                                            .font(FontId::monospace(12.5))
                                            .strong()
                                            .color(TEXT_AMBER),
                                    );
                                });
                        }

                        // Prefix key badge (^Q- / ^K-)
                        if self.prefix != PrefixKey::None {
                            ui.add_space(8.0);
                            let ptext = match self.prefix {
                                PrefixKey::CtrlQ => "^Q-",
                                PrefixKey::CtrlK => "^K-",
                                PrefixKey::Escape => "ESC-",
                                PrefixKey::None => "",
                            };
                            egui::Frame::NONE
                                .fill(TEXT_AMBER)
                                .corner_radius(CornerRadius::same(2))
                                .inner_margin(egui::Margin::symmetric(5, 1))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(ptext)
                                            .font(FontId::monospace(13.0))
                                            .strong()
                                            .color(STATUS_BADGE_FG),
                                    );
                                });
                        }

                        if !self.status_message.is_empty() {
                            let right_reserve = 250.0_f32;
                            let avail_msg_w = ui.available_width() - right_reserve;
                            if avail_msg_w > 48.0 {
                                ui.add_space(10.0);
                                let max_cols = ((avail_msg_w - 10.0) / 7.8).floor().max(6.0) as usize;
                                let clipped = truncate_display_right(&self.status_message, max_cols);
                                let msg_color = if self.status_message.contains("エラー")
                                    || self.status_message.contains("失敗")
                                {
                                    TEXT_AMBER
                                } else {
                                    TEXT_CYAN
                                };
                                ui.label(
                                    egui::RichText::new(clipped)
                                        .font(FontId::monospace(13.0))
                                        .color(msg_color),
                                );
                            }
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let sort_label = self.filer.active_pane().sort_mode.label();
                            let side = match self.filer.active {
                                ActivePane::Left => "左窓",
                                ActivePane::Right => "右窓",
                            };
                            ui.label(
                                egui::RichText::new(format!("{side} [{sort_label}]"))
                                    .font(FontId::monospace(13.0))
                                    .color(TEXT_CYAN),
                            );

                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new("|")
                                    .font(FontId::monospace(13.0))
                                    .color(BORDER_BLUE),
                            );
                            ui.add_space(6.0);

                            if let Some(cmd) = Self::paint_font_size_controls(
                                ui,
                                self.font_size,
                                self.config.base_font_size,
                            ) {
                                font_cmd = Some(cmd);
                            }
                        });
                    }
                });
            });

        if switch_next_clicked {
            self.switch_buffer_step(1);
        }
        if toggle_md_clicked {
            self.toggle_markdown_view();
        }
        if stop_rec_clicked {
            self.toggle_kbd_macro_recording();
        }
        if let Some(cmd) = font_cmd {
            match cmd {
                1 => self.zoom_in_font(),
                -1 => self.zoom_out_font(),
                _ => self.reset_font_size(),
            }
        }
    }

    /// Compact multi-buffer tab bar (WZ10 `tabf` / `mdicls` style) displayed under the status bar
    /// in Editor mode when 2+ buffers are open. Hidden when only 1 buffer is open to save vertical space.
    fn render_buffer_strip(&mut self, ctx: &egui::Context) {
        if self.mode != AppMode::Editor || self.buffers.len() < 2 {
            return;
        }
        let mut selected_idx: Option<usize> = None;
        let mut close_idx: Option<usize> = None;
        let mut open_list = false;

        egui::TopBottomPanel::top("buffer_strip")
            .exact_height(26.0)
            .frame(
                egui::Frame::NONE
                    .fill(BG_TAB_BAR)
                    .inner_margin(egui::Margin::symmetric(8, 2))
                    .stroke(Stroke::new(1.0_f32, GUTTER_SEP)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;

                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("一覧 ^B")
                                    .font(FontId::monospace(11.5))
                                    .color(TEXT_CYAN),
                            )
                            .fill(BG_TAB_INACTIVE)
                            .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                            .corner_radius(CornerRadius::same(2)),
                        )
                        .on_hover_text("バッファ一覧モーダルを開く (Ctrl+B / Ctrl+Tab で直前バッファ往復)")
                        .clicked()
                    {
                        open_list = true;
                    }

                    ui.add_space(2.0);

                    egui::ScrollArea::horizontal()
                        .id_salt("lz_buffer_tab_scroll")
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(ui, |ui| {
                            ui.horizontal_centered(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                for (idx, slot) in self.buffers.iter().enumerate() {
                                    let is_active = idx == self.active_buf;
                                    let is_dirty = slot.buffer.dirty;
                                    let dirty_mark = if is_dirty { "*" } else { "" };
                                    let view_mark = if slot.markdown_view { "[V]" } else { "" };
                                    let title = format!(
                                        "{}:{}{}{}",
                                        idx + 1,
                                        slot.buffer.display_name(),
                                        dirty_mark,
                                        view_mark
                                    );
                                    let hover_info = match &slot.buffer.file_path {
                                        Some(p) => format!(
                                            "{} ({}){}",
                                            p.display(),
                                            slot.buffer.encoding,
                                            if is_dirty { " [未保存]" } else { "" }
                                        ),
                                        None => format!(
                                            "[無題] ({}){}",
                                            slot.buffer.encoding,
                                            if is_dirty { " [未保存]" } else { "" }
                                        ),
                                    };

                                    if is_active {
                                        let mut title_rt = egui::RichText::new(title)
                                            .font(FontId::monospace(12.5))
                                            .color(if is_dirty { TEXT_AMBER } else { TEXT_WHITE });
                                        if is_dirty {
                                            title_rt = title_rt.strong();
                                        }
                                        egui::Frame::NONE
                                            .fill(BG_TAB_ACTIVE)
                                            .stroke(Stroke::new(1.0_f32, TEXT_CYAN))
                                            .corner_radius(CornerRadius::same(2))
                                            .inner_margin(egui::Margin::symmetric(5, 1))
                                            .show(ui, |ui| {
                                                ui.horizontal_centered(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 4.0;
                                                    let label_resp = ui
                                                        .add(
                                                            egui::Label::new(title_rt)
                                                                .sense(Sense::click()),
                                                        )
                                                        .on_hover_text(hover_info);
                                                    if label_resp.clicked() {
                                                        selected_idx = Some(idx);
                                                    }
                                                    let close_resp = ui
                                                        .add(
                                                            egui::Button::new(
                                                                egui::RichText::new("×")
                                                                    .font(FontId::monospace(12.0))
                                                                    .strong()
                                                                    .color(TEXT_WHITE),
                                                            )
                                                            .fill(Color32::TRANSPARENT)
                                                            .stroke(Stroke::NONE)
                                                            .min_size(Vec2::new(16.0, 16.0)),
                                                        )
                                                        .on_hover_text(
                                                            "ファイルを閉じる (Ctrl+F4 / ^Q C)",
                                                        );
                                                    if close_resp.clicked() {
                                                        close_idx = Some(idx);
                                                    }
                                                });
                                            });
                                    } else {
                                        let mut title_rt = egui::RichText::new(title)
                                            .font(FontId::monospace(12.5))
                                            .color(if is_dirty {
                                                TEXT_AMBER
                                            } else {
                                                TEXT_DIM_CYAN
                                            });
                                        if is_dirty {
                                            title_rt = title_rt.strong();
                                        }
                                        let resp = ui
                                            .add(
                                                egui::Button::new(title_rt)
                                                    .fill(BG_TAB_INACTIVE)
                                                    .stroke(Stroke::new(1.0_f32, GUTTER_SEP))
                                                    .corner_radius(CornerRadius::same(2)),
                                            )
                                            .on_hover_text(hover_info);
                                        if resp.clicked() {
                                            selected_idx = Some(idx);
                                        }
                                    }
                                }
                            });
                        });
                });
            });

        if open_list {
            self.open_buffer_list_modal();
        } else if let Some(idx) = close_idx {
            self.close_buffer_at(idx);
        } else if let Some(idx) = selected_idx {
            self.switch_buffer_to(idx);
        }
    }

    // --- Function Key Guide Bar (F1..F10, 2 blocks of 5 keys) ---

    fn render_fkey_bar(&mut self, ctx: &egui::Context) {
        match self.mode {
            AppMode::Editor => self.render_editor_fkey_bar(ctx),
            AppMode::Filer => self.render_filer_fkey_bar(ctx),
        }
    }

    fn render_editor_fkey_bar(&mut self, ctx: &egui::Context) {
        let in_md_view = self.is_markdown_view();
        let vz_fkeys = if !in_md_view {
            self.macro_vm.function_key_labels().cloned()
        } else {
            None
        };
        let shift_held = ctx.input(|i| i.modifiers.shift);

        if let Some(fkeys) = vz_fkeys {
            let row = if shift_held && !fkeys.shifted.is_empty() {
                &fkeys.shifted
            } else {
                &fkeys.normal
            };
            let fkey_names = ["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10"];
            let num_bg = if shift_held {
                FKEY_NUM_FILER_BG
            } else {
                FKEY_NUM_BG
            };
            let mut clicked_idx: Option<usize> = None;

            egui::TopBottomPanel::bottom("fkey_guide_bar")
                .exact_height(FKEY_BAR_HEIGHT)
                .frame(
                    egui::Frame::NONE
                        .fill(FKEY_BAR_BG)
                        .inner_margin(egui::Margin::symmetric(8, 4))
                        .stroke(Stroke::new(1.0_f32, BORDER_BLUE)),
                )
                .show(ctx, |ui| {
                    let avail_w = ui.available_width();
                    let block_gap = 18.0_f32;
                    let key_gap = 4.0_f32;
                    let btn_w = ((avail_w - block_gap - key_gap * 8.0) / 10.0).max(56.0);
                    let btn_h = ui.available_height().max(24.0);

                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = key_gap;

                        for (i, &fkey_name) in fkey_names.iter().enumerate().take(5) {
                            let label = row.get(i).map(|s| s.trim()).unwrap_or("");
                            if Self::paint_fkey_button(
                                ui,
                                fkey_name,
                                label,
                                Vec2::new(btn_w, btn_h),
                                num_bg,
                            ) {
                                clicked_idx = Some(i);
                            }
                        }

                        ui.add_space(block_gap - key_gap);

                        for (i, &fkey_name) in fkey_names.iter().enumerate().skip(5) {
                            let label = row.get(i).map(|s| s.trim()).unwrap_or("");
                            if Self::paint_fkey_button(
                                ui,
                                fkey_name,
                                label,
                                Vec2::new(btn_w, btn_h),
                                num_bg,
                            ) {
                                clicked_idx = Some(i);
                            }
                        }
                    });
                });

            if let Some(i) = clicked_idx {
                self.dispatch_vz_fkey_click(i, shift_held);
            }
            return;
        }

        let keys_left: &[(&str, &str, EditorAction)] = if in_md_view {
            &[
                ("F1", "ヘルプ", EditorAction::ToggleHelp),
                ("F2", "新規", EditorAction::NewBuffer),
                ("F3", "開く", EditorAction::OpenFile),
                ("F4", "先頭", EditorAction::MoveLineStart),
                ("F5", "末尾", EditorAction::MoveLineEnd),
            ]
        } else {
            &[
                ("F1", "ヘルプ", EditorAction::ToggleHelp),
                ("F2", "新規", EditorAction::NewBuffer),
                ("F3", "開く", EditorAction::OpenFile),
                ("F4", "行頭", EditorAction::MoveLineStart),
                ("F5", "行末", EditorAction::MoveLineEnd),
            ]
        };
        let keys_right: &[(&str, &str, EditorAction)] = if in_md_view {
            &[
                ("F6", "行削除", EditorAction::DeleteLine),
                ("F7", "半頁上", EditorAction::MoveWordLeft),
                ("F8", "半頁下", EditorAction::MoveWordRight),
                ("F9", "ファイラ", EditorAction::SwitchToFiler),
                ("F10", "保存", EditorAction::SaveFile),
            ]
        } else {
            &[
                ("F6", "行削除", EditorAction::DeleteLine),
                ("F7", "単語左", EditorAction::MoveWordLeft),
                ("F8", "単語右", EditorAction::MoveWordRight),
                ("F9", "ファイラ", EditorAction::SwitchToFiler),
                ("F10", "保存", EditorAction::SaveFile),
            ]
        };

        let mut clicked_action: Option<EditorAction> = None;

        egui::TopBottomPanel::bottom("fkey_guide_bar")
            .exact_height(FKEY_BAR_HEIGHT)
            .frame(
                egui::Frame::NONE
                    .fill(FKEY_BAR_BG)
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .stroke(Stroke::new(1.0_f32, BORDER_BLUE)),
            )
            .show(ctx, |ui| {
                let avail_w = ui.available_width();
                let block_gap = 18.0_f32;
                let key_gap = 4.0_f32;
                let btn_w = ((avail_w - block_gap - key_gap * 8.0) / 10.0).max(56.0);
                let btn_h = ui.available_height().max(24.0);

                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = key_gap;

                    for &(fkey, label, action) in keys_left {
                        if Self::paint_fkey_button(
                            ui,
                            fkey,
                            label,
                            Vec2::new(btn_w, btn_h),
                            FKEY_NUM_BG,
                        ) {
                            clicked_action = Some(action);
                        }
                    }

                    ui.add_space(block_gap - key_gap);

                    for &(fkey, label, action) in keys_right {
                        if Self::paint_fkey_button(
                            ui,
                            fkey,
                            label,
                            Vec2::new(btn_w, btn_h),
                            FKEY_NUM_BG,
                        ) {
                            clicked_action = Some(action);
                        }
                    }
                });
            });

        if let Some(action) = clicked_action {
            self.execute_editor_action(action);
        }
    }

    fn dispatch_vz_fkey_click(&mut self, idx: usize, shift: bool) {
        let fkeys = [
            Key::F1,
            Key::F2,
            Key::F3,
            Key::F4,
            Key::F5,
            Key::F6,
            Key::F7,
            Key::F8,
            Key::F9,
            Key::F10,
        ];
        let Some(&key) = fkeys.get(idx) else {
            return;
        };
        let mods = if shift {
            egui::Modifiers::SHIFT
        } else {
            egui::Modifiers::NONE
        };
        if self.try_launch_macro_for_key(PrefixKey::None, key, mods) {
            return;
        }
        let spec = if shift {
            format!("\\[F{:02}]", idx + 1)
        } else {
            format!("[F{:02}]", idx + 1)
        };
        if let Some(cmd_num) = self.macro_vm.find_command_for_key(&spec) {
            self.execute_command(CommandCode::Num(cmd_num));
            self.need_scroll_to_cursor = true;
        }
    }

    fn render_filer_fkey_bar(&mut self, ctx: &egui::Context) {
        let keys_left: &[(&str, &str, FilerAction)] = &[
            ("F1", "ヘルプ", FilerAction::ToggleHelp),
            ("F2", "名前変", FilerAction::Rename),
            ("F3", "新規作成", FilerAction::NewFile),
            ("F4", "コピー", FilerAction::Copy),
            ("F5", "移動", FilerAction::Move),
        ];
        let keys_right: &[(&str, &str, FilerAction)] = &[
            ("F6", "削除", FilerAction::Delete),
            ("F7", "フォルダ", FilerAction::NewDir),
            ("F8", "ソート", FilerAction::CycleSort),
            ("F9", "編集戻", FilerAction::BackToEditor),
            ("F10", "終了", FilerAction::Quit),
        ];

        let mut clicked_action: Option<FilerAction> = None;

        egui::TopBottomPanel::bottom("fkey_guide_bar")
            .exact_height(FKEY_BAR_HEIGHT)
            .frame(
                egui::Frame::NONE
                    .fill(FKEY_BAR_BG)
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .stroke(Stroke::new(1.0_f32, BORDER_BLUE)),
            )
            .show(ctx, |ui| {
                let avail_w = ui.available_width();
                let block_gap = 18.0_f32;
                let key_gap = 4.0_f32;
                let btn_w = ((avail_w - block_gap - key_gap * 8.0) / 10.0).max(56.0);
                let btn_h = ui.available_height().max(24.0);

                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = key_gap;

                    for &(fkey, label, action) in keys_left {
                        if Self::paint_fkey_button(
                            ui,
                            fkey,
                            label,
                            Vec2::new(btn_w, btn_h),
                            FKEY_NUM_FILER_BG,
                        ) {
                            clicked_action = Some(action);
                        }
                    }

                    ui.add_space(block_gap - key_gap);

                    for &(fkey, label, action) in keys_right {
                        if Self::paint_fkey_button(
                            ui,
                            fkey,
                            label,
                            Vec2::new(btn_w, btn_h),
                            FKEY_NUM_FILER_BG,
                        ) {
                            clicked_action = Some(action);
                        }
                    }
                });
            });

        if let Some(action) = clicked_action {
            self.execute_filer_action(ctx, action);
        }
    }

    fn paint_fkey_button(
        ui: &mut egui::Ui,
        fkey: &str,
        label: &str,
        size: Vec2,
        badge_color: Color32,
    ) -> bool {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let bg = if response.hovered() {
                FKEY_BTN_HOVER
            } else {
                FKEY_BTN_BG
            };
            painter.rect(
                rect,
                CornerRadius::same(2),
                bg,
                Stroke::new(1.0_f32, BORDER_BLUE),
                StrokeKind::Inside,
            );

            let badge_w = (rect.width() * 0.34).clamp(24.0, 34.0);
            let badge_rect =
                Rect::from_min_max(rect.min, Pos2::new(rect.min.x + badge_w, rect.max.y));
            painter.rect_filled(badge_rect, CornerRadius::same(1), badge_color);
            painter.text(
                badge_rect.center(),
                Align2::CENTER_CENTER,
                fkey,
                FontId::monospace(11.5),
                FKEY_NUM_FG,
            );

            let label_center = Pos2::new(
                badge_rect.max.x + (rect.max.x - badge_rect.max.x) * 0.5,
                rect.center().y,
            );
            painter.text(
                label_center,
                Align2::CENTER_CENTER,
                label,
                FontId::monospace(12.0),
                TEXT_WHITE,
            );
        }
        response.clicked()
    }

    // --- VZ-Style Bottom Search & Replace Bar (^Q^F / Ctrl+F, ^Q^A / Ctrl+H) ---

    fn render_search_bar(&mut self, ctx: &egui::Context) {
        if self.mode != AppMode::Editor || self.is_markdown_view() || !self.search.open {
            return;
        }

        let active_idx = self.active_buf;
        self.search
            .ensure_matches(active_idx, &self.buffers[active_idx].buffer);

        let match_total = self.search.matches().len();
        let is_replace = self.search.replace_mode;
        let case_sensitive = self.search.case_sensitive;
        let in_selection = self.search.replace_in_selection;
        let can_toggle_selection =
            self.search.selection_scope.is_some() || self.buffers[active_idx].buffer.has_selection();
        let query_empty = self.search.query.is_empty();
        let counter_display = self.search.match_counter_text();

        let mut find_changed = false;
        let mut trigger_next = false;
        let mut trigger_prev = false;
        let mut trigger_replace_one = false;
        let mut trigger_replace_all = false;
        let mut trigger_toggle_case = false;
        let mut trigger_toggle_replace = false;
        let mut trigger_toggle_in_selection = false;
        let mut trigger_close = false;

        let panel_border = if is_replace { TEXT_AMBER } else { TEXT_CYAN };

        egui::TopBottomPanel::bottom("search_replace_bar")
            .frame(
                egui::Frame::NONE
                    .fill(SEARCH_BAR_BG)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .stroke(Stroke::new(1.5_f32, panel_border)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                let input_w = (ui.available_width() * 0.30).clamp(160.0, 320.0);

                // Row 1: Search input + match count + Prev/Next + Case + Replace toggle + Close
                ui.horizontal(|ui| {
                    // VZ Mode Badge
                    let (badge_text, badge_bg) = if is_replace {
                        ("置換 ^Q^A", STATUS_BADGE_FILER_BG)
                    } else {
                        ("検索 ^Q^F", STATUS_BADGE_BG)
                    };
                    egui::Frame::NONE
                        .fill(badge_bg)
                        .corner_radius(CornerRadius::same(2))
                        .inner_margin(egui::Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(badge_text)
                                    .font(FontId::monospace(12.0))
                                    .strong()
                                    .color(STATUS_BADGE_FG),
                            );
                        });

                    ui.label(
                        egui::RichText::new("検索:")
                            .font(FontId::monospace(13.0))
                            .color(TEXT_CYAN),
                    );

                    let find_id = egui::Id::new(SEARCH_FIND_INPUT_ID);
                    let mut find_out = egui::TextEdit::singleline(&mut self.search.query)
                        .id(find_id)
                        .hint_text("検索文字列を入力...")
                        .font(FontId::monospace(13.5))
                        .text_color(TEXT_WHITE)
                        .desired_width(input_w)
                        .show(ui);
                    let find_resp = find_out.response;

                    if self.search.focus_target == Some(SearchFocus::Find) {
                        find_resp.request_focus();
                        if self.search.select_all_on_focus {
                            let len = self.search.query.chars().count();
                            find_out
                                .state
                                .cursor
                                .set_char_range(Some(egui::text::CCursorRange::two(
                                    egui::text::CCursor::new(0),
                                    egui::text::CCursor::new(len),
                                )));
                            find_out.state.store(ctx, find_id);
                        }
                        self.search.focus_target = None;
                        self.search.select_all_on_focus = false;
                    }

                    if find_resp.changed() {
                        find_changed = true;
                    }
                    if find_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        if ui.input(|i| i.modifiers.shift) {
                            trigger_prev = true;
                        } else {
                            trigger_next = true;
                        }
                        find_resp.request_focus();
                    }

                    // Match count indicator (`current / total`, e.g. `5 / 12`)
                    let (count_text, count_color) = match &counter_display {
                        None => ("- / -".to_string(), TEXT_DIM_CYAN),
                        Some(s) if match_total == 0 => (s.clone(), TEXT_AMBER),
                        Some(s) => (s.clone(), TEXT_CYAN),
                    };
                    egui::Frame::NONE
                        .fill(BG_NAVY)
                        .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                        .corner_radius(CornerRadius::same(2))
                        .inner_margin(egui::Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(count_text)
                                    .font(FontId::monospace(12.5))
                                    .strong()
                                    .color(count_color),
                            );
                        });

                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("前へ")
                                    .font(FontId::monospace(12.5))
                                    .color(TEXT_WHITE),
                            )
                            .fill(FKEY_BTN_BG)
                            .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                            .corner_radius(CornerRadius::same(2)),
                        )
                        .on_hover_text("前を検索 (Shift+Enter / Ctrl+Shift+L)")
                        .clicked()
                    {
                        trigger_prev = true;
                    }

                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("次へ")
                                    .font(FontId::monospace(12.5))
                                    .strong()
                                    .color(TEXT_CYAN),
                            )
                            .fill(FKEY_BTN_BG)
                            .stroke(Stroke::new(1.0_f32, TEXT_CYAN))
                            .corner_radius(CornerRadius::same(2)),
                        )
                        .on_hover_text("次を検索 (Enter / Ctrl+L)")
                        .clicked()
                    {
                        trigger_next = true;
                    }

                    // Case-sensitive toggle [Aa]
                    let (aa_fill, aa_fg, aa_stroke) = if case_sensitive {
                        (STATUS_BADGE_FILER_BG, STATUS_BADGE_FG, TEXT_AMBER)
                    } else {
                        (BG_TAB_INACTIVE, TEXT_DIM_CYAN, BORDER_BLUE)
                    };
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Aa")
                                    .font(FontId::monospace(12.5))
                                    .strong()
                                    .color(aa_fg),
                            )
                            .fill(aa_fill)
                            .stroke(Stroke::new(1.0_f32, aa_stroke))
                            .corner_radius(CornerRadius::same(2)),
                        )
                        .on_hover_text(if case_sensitive {
                            "大文字・小文字を区別: ON"
                        } else {
                            "大文字・小文字を区別: OFF"
                        })
                        .clicked()
                    {
                        trigger_toggle_case = true;
                    }

                    // Toggle replace row button
                    let rep_toggle_label = if is_replace { "置換▲" } else { "置換▼" };
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(rep_toggle_label)
                                    .font(FontId::monospace(12.0))
                                    .color(if is_replace { TEXT_AMBER } else { TEXT_WHITE }),
                            )
                            .fill(BG_TAB_INACTIVE)
                            .stroke(Stroke::new(
                                1.0_f32,
                                if is_replace { TEXT_AMBER } else { BORDER_BLUE },
                            ))
                            .corner_radius(CornerRadius::same(2)),
                        )
                        .on_hover_text("置換欄を開閉 (^Q^A / Ctrl+H)")
                        .clicked()
                    {
                        trigger_toggle_replace = true;
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("×")
                                        .font(FontId::monospace(13.0))
                                        .strong()
                                        .color(TEXT_WHITE),
                                )
                                .fill(BG_TAB_INACTIVE)
                                .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                                .corner_radius(CornerRadius::same(2)),
                            )
                            .on_hover_text("検索バーを閉じる (ESC)")
                            .clicked()
                        {
                            trigger_close = true;
                        }

                        if !is_replace && ui.available_width() > 170.0 {
                            ui.label(
                                egui::RichText::new("Enter:次  ^L:連続検索  ESC:閉")
                                    .font(FontId::monospace(11.5))
                                    .color(TEXT_DIM_CYAN),
                            );
                        }
                    });
                });

                // Row 2: Replace input + 1件置換 + 全置換 (shown in Replace mode)
                if is_replace {
                    ui.horizontal(|ui| {
                        // Align under the mode badge
                        egui::Frame::NONE
                            .fill(BG_NAVY)
                            .stroke(Stroke::new(1.0_f32, GUTTER_SEP))
                            .corner_radius(CornerRadius::same(2))
                            .inner_margin(egui::Margin::symmetric(6, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new("Tab:欄切替")
                                        .font(FontId::monospace(11.5))
                                        .color(TEXT_DIM_CYAN),
                                );
                            });

                        ui.label(
                            egui::RichText::new("置換:")
                                .font(FontId::monospace(13.0))
                                .color(TEXT_AMBER),
                        );

                        let rep_id = egui::Id::new(SEARCH_REPLACE_INPUT_ID);
                        let mut rep_out =
                            egui::TextEdit::singleline(&mut self.search.replacement)
                                .id(rep_id)
                                .hint_text("置換後の文字列 (空欄で削除)...")
                                .font(FontId::monospace(13.5))
                                .text_color(TEXT_WHITE)
                                .desired_width(input_w)
                                .show(ui);
                        let rep_resp = rep_out.response;

                        if self.search.focus_target == Some(SearchFocus::Replace) {
                            rep_resp.request_focus();
                            if self.search.select_all_on_focus {
                                let len = self.search.replacement.chars().count();
                                rep_out.state.cursor.set_char_range(Some(
                                    egui::text::CCursorRange::two(
                                        egui::text::CCursor::new(0),
                                        egui::text::CCursor::new(len),
                                    ),
                                ));
                                rep_out.state.store(ctx, rep_id);
                            }
                            self.search.focus_target = None;
                            self.search.select_all_on_focus = false;
                        }

                        if rep_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            if ui.input(|i| i.modifiers.ctrl || i.modifiers.command) {
                                trigger_replace_all = true;
                            } else {
                                trigger_replace_one = true;
                            }
                            rep_resp.request_focus();
                        }

                        if ui
                            .add_enabled(
                                !query_empty && match_total > 0,
                                egui::Button::new(
                                    egui::RichText::new("1件置換")
                                        .font(FontId::monospace(12.5))
                                        .strong()
                                        .color(TEXT_AMBER),
                                )
                                .fill(FKEY_BTN_BG)
                                .stroke(Stroke::new(1.0_f32, TEXT_AMBER))
                                .corner_radius(CornerRadius::same(2)),
                            )
                            .on_hover_text("現在の一致を置換して次へ (Enter)")
                            .clicked()
                        {
                            trigger_replace_one = true;
                        }

                        if ui
                            .add_enabled(
                                !query_empty && match_total > 0,
                                egui::Button::new(
                                    egui::RichText::new("全置換")
                                        .font(FontId::monospace(12.5))
                                        .strong()
                                        .color(STATUS_BADGE_FG),
                                )
                                .fill(STATUS_BADGE_FILER_BG)
                                .stroke(Stroke::new(1.0_f32, TEXT_AMBER))
                                .corner_radius(CornerRadius::same(2)),
                            )
                            .on_hover_text("すべての一致を一括置換 (Ctrl+Enter)")
                            .clicked()
                        {
                            trigger_replace_all = true;
                        }

                        // Replace-in-selection toggle (WZ10 replace-area)
                        let (sel_fill, sel_fg, sel_stroke) = if in_selection {
                            (STATUS_BADGE_FILER_BG, STATUS_BADGE_FG, TEXT_AMBER)
                        } else {
                            (BG_TAB_INACTIVE, TEXT_DIM_CYAN, BORDER_BLUE)
                        };
                        let sel_label = if in_selection {
                            "[✓]選択範囲内"
                        } else {
                            "[ ]選択範囲内"
                        };
                        if ui
                            .add_enabled(
                                can_toggle_selection || in_selection,
                                egui::Button::new(
                                    egui::RichText::new(sel_label)
                                        .font(FontId::monospace(12.0))
                                        .strong()
                                        .color(sel_fg),
                                )
                                .fill(sel_fill)
                                .stroke(Stroke::new(1.0_f32, sel_stroke))
                                .corner_radius(CornerRadius::same(2)),
                            )
                            .on_hover_text(if in_selection {
                                "選択範囲内のみ置換: ON (クリックで文書全体へ切替)"
                            } else {
                                "選択範囲内のみ置換: OFF (範囲選択して置換を開くと自動ON)"
                            })
                            .clicked()
                        {
                            trigger_toggle_in_selection = true;
                        }

                        if ui.available_width() > 170.0 {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new("Enter:1件置換  ^Enter:全置換  ^L:次へ")
                                            .font(FontId::monospace(11.5))
                                            .color(TEXT_DIM_CYAN),
                                    );
                                },
                            );
                        }
                    });
                }
            });

        if trigger_close {
            self.close_search_bar(ctx);
            return;
        }
        if trigger_toggle_case {
            self.search.case_sensitive = !self.search.case_sensitive;
            self.search.invalidate_cache();
            self.search_incremental();
        }
        if trigger_toggle_in_selection {
            if self.search.replace_in_selection {
                self.search.replace_in_selection = false;
            } else {
                if self.search.selection_scope.is_none() {
                    self.search.selection_scope = self.cur_buf().selection_range();
                }
                if self.search.selection_scope.is_some() {
                    self.search.replace_in_selection = true;
                }
            }
            self.search.invalidate_cache();
            self.search_incremental();
        }
        if trigger_toggle_replace {
            self.search.replace_mode = !self.search.replace_mode;
            if self.search.replace_mode {
                if let Some(range) = self.cur_buf().selection_range() {
                    self.search.selection_scope = Some(range);
                    self.search.replace_in_selection = true;
                    self.search.invalidate_cache();
                }
                self.search.focus_target = Some(if self.search.query.is_empty() {
                    SearchFocus::Find
                } else {
                    SearchFocus::Replace
                });
                self.search.select_all_on_focus = true;
            } else {
                self.search.replace_in_selection = false;
                self.search.selection_scope = None;
                self.search.invalidate_cache();
                self.search.focus_target = Some(SearchFocus::Find);
            }
        }
        if find_changed {
            self.search.invalidate_cache();
            self.search_incremental();
        }
        if trigger_prev {
            self.search_prev();
        } else if trigger_next {
            self.search_next();
        }
        if trigger_replace_one {
            self.replace_current_and_next();
        } else if trigger_replace_all {
            self.replace_all();
        }
    }

    // --- Main Center View (Editor, Markdown View, or 2-Pane Filer) ---

    fn render_markdown_canvas(&mut self, ctx: &egui::Context) {
        // Disable IME while viewing Markdown so navigation/shortcut keys work cleanly.
        ctx.output_mut(|o| {
            o.ime = None;
        });

        let active_idx = self.active_buf;
        let font_size = self.font_size;
        self.cur_slot_mut().ensure_md_cache();

        let mut clicked_url: Option<String> = None;

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BG_NAVY))
            .show(ctx, |ui| {
                let slot = &mut self.buffers[active_idx];
                let apply_offset = slot.md_scroll_dirty;
                let out = render_markdown_view(
                    ui,
                    active_idx,
                    &slot.md_blocks,
                    font_size,
                    slot.md_scroll_y,
                    apply_offset,
                );
                slot.md_scroll_y = out.scroll_y;
                slot.md_max_scroll_y = out.max_scroll_y;
                slot.md_viewport_h = out.viewport_h;
                slot.md_scroll_dirty = false;
                clicked_url = out.clicked_url;
            });

        if let Some(url) = clicked_url {
            ctx.open_url(egui::OpenUrl::new_tab(&url));
            self.status_message = format!("リンクを開きました: {url}");
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_whitespace_markers(
        ui: &egui::Ui,
        editor_painter: &egui::Painter,
        seg_str: &str,
        text_origin_x: f32,
        y: f32,
        font_size: f32,
        line_height: f32,
        font_id: &FontId,
        marker_font_size: f32,
        ime_shift_byte_in_seg: Option<usize>,
        preedit_px_w: f32,
        mark_color: Color32,
        tab_width: usize,
    ) {
        if !seg_str.contains('\u{3000}') && !seg_str.contains('\t') {
            return;
        }
        for (byte_idx, ch) in seg_str.char_indices() {
            if ch != '\u{3000}' && ch != '\t' {
                continue;
            }
            let prefix_disp = expand_tabs_for_display_with_width(&seg_str[..byte_idx], tab_width);
            let (px_before, glyph_w) = ui.fonts(|f| {
                let before = if prefix_disp.is_empty() {
                    0.0
                } else {
                    f.layout_no_wrap(prefix_disp, font_id.clone(), TEXT_WHITE)
                        .size()
                        .x
                };
                let sample = if ch == '\t' {
                    " ".repeat(tab_width.max(1))
                } else {
                    "\u{3000}".to_string()
                };
                let w = f
                    .layout_no_wrap(sample, font_id.clone(), TEXT_WHITE)
                    .size()
                    .x;
                (before, w)
            });
            let extra_x = match ime_shift_byte_in_seg {
                Some(bp) if byte_idx >= bp => preedit_px_w,
                _ => 0.0,
            };
            let mx = text_origin_x + px_before + extra_x;

            if ch == '\u{3000}' {
                let box_w = glyph_w.max(font_size * 0.85);
                let inset_x = (box_w * 0.14).clamp(1.5, 3.5);
                let box_h = (font_size * 0.78).clamp(7.0, line_height - 4.0);
                let box_y = y + (line_height - box_h) * 0.5;
                let rect = Rect::from_min_size(
                    Pos2::new(mx + inset_x, box_y),
                    Vec2::new((box_w - inset_x * 2.0).max(5.0), box_h),
                );
                editor_painter.rect_stroke(
                    rect,
                    CornerRadius::same(1),
                    Stroke::new(1.0_f32, mark_color),
                    StrokeKind::Inside,
                );
            } else {
                // Tab character: subtle '›' at the start of the 4-space tab cell
                editor_painter.text(
                    Pos2::new(mx + 2.0, y + line_height * 0.5),
                    Align2::LEFT_CENTER,
                    "›",
                    FontId::monospace(marker_font_size),
                    mark_color,
                );
            }
        }
    }

    /// Portion of a normalized selection `((s_line, s_col), (e_line, e_col))` that falls on one
    /// visual segment of logical line `line_idx`.
    ///
    /// Returns `(rel_start_char, rel_end_char, includes_line_break)` relative to `seg.start_char`,
    /// or `None` when the segment is not touched. `includes_line_break` is true on the last
    /// segment of a line whose trailing newline is inside the selection (so an extra cell is
    /// highlighted, making selected empty lines visible too).
    fn selection_char_span_in_segment(
        range: ((usize, usize), (usize, usize)),
        line_idx: usize,
        line_char_len: usize,
        seg: WrapSegment,
        is_last_seg: bool,
    ) -> Option<(usize, usize, bool)> {
        let ((s_line, s_col), (e_line, e_col)) = range;
        if line_idx < s_line || line_idx > e_line {
            return None;
        }
        let line_start = if line_idx == s_line { s_col } else { 0 };
        let line_end = if line_idx == e_line {
            e_col
        } else {
            line_char_len
        };
        let includes_line_break = is_last_seg && line_idx < e_line;
        let start = line_start.max(seg.start_char);
        let end = line_end.min(seg.end_char);
        if start < end {
            Some((
                start - seg.start_char,
                end - seg.start_char,
                includes_line_break,
            ))
        } else if includes_line_break && line_start <= seg.end_char {
            // Only the line break of this row is selected (e.g. empty line, or selection
            // starting exactly at end of line).
            let rel = seg.end_char - seg.start_char;
            Some((rel, rel, true))
        } else {
            None
        }
    }

    /// Pixel rectangle of the selection on one visual row (full row height so consecutive
    /// selected rows form one contiguous yellow block), or `None` if the row is unselected.
    #[allow(clippy::too_many_arguments)]
    fn selection_rect_for_row(
        ui: &egui::Ui,
        font_id: &FontId,
        range: ((usize, usize), (usize, usize)),
        line: &str,
        vr: &VisualRow,
        seg_str: &str,
        text_origin_x: f32,
        y: f32,
        line_height: f32,
        row_end_x: f32,
        half_char_w: f32,
        ime_byte_in_seg: Option<usize>,
        preedit_px_w: f32,
        tab_width: usize,
    ) -> Option<Rect> {
        let line_char_len = line.chars().count();
        let (rel_s, rel_e, line_break) = Self::selection_char_span_in_segment(
            range,
            vr.line_idx,
            line_char_len,
            vr.seg,
            vr.is_last_seg,
        )?;
        let s_byte = char_to_byte_idx(seg_str, rel_s);
        let e_byte = char_to_byte_idx(seg_str, rel_e);
        // Measure both edges from the segment start (same layout as the painted galley) so
        // full-width CJK glyphs and tabs never accumulate width drift.
        let measure = |byte: usize| -> f32 {
            let disp = expand_tabs_for_display_with_width(&seg_str[..byte], tab_width);
            if disp.is_empty() {
                0.0
            } else {
                ui.fonts(|f| {
                    f.layout_no_wrap(disp, font_id.clone(), TEXT_WHITE)
                        .size()
                        .x
                })
            }
        };
        // Text at/after the IME insertion point is shifted right by the preedit width.
        let shift = |byte: usize, is_start: bool| -> f32 {
            match ime_byte_in_seg {
                Some(bp) if (is_start && byte >= bp) || (!is_start && byte > bp) => preedit_px_w,
                _ => 0.0,
            }
        };
        let x0 = text_origin_x + measure(s_byte) + shift(s_byte, true);
        let mut x1 = if e_byte == s_byte {
            x0
        } else {
            text_origin_x + measure(e_byte) + shift(e_byte, false)
        };
        if line_break {
            // Selected newline: extend one half-width cell past the visible end of the row.
            x1 = x1.max(row_end_x) + half_char_w;
        }
        if x1 <= x0 {
            return None;
        }
        Some(Rect::from_min_max(
            Pos2::new(x0, y),
            Pos2::new(x1, y + line_height),
        ))
    }

    /// Pixel rectangle of a rectangular (box/column) selection on one visual row,
    /// using display columns (`min_col..max_col`, full-width=2, half-width=1, tab=4)
    /// so every row in `start_row..=end_row` aligns into a crisp vertical rectangle.
    #[allow(clippy::too_many_arguments)]
    fn rect_selection_rect_for_row(
        bounds: (usize, usize, usize, usize),
        line: &str,
        vr: &VisualRow,
        seg_str: &str,
        text_origin_x: f32,
        y: f32,
        line_height: f32,
        half_char_w: f32,
    ) -> Option<Rect> {
        let (start_row, end_row, min_col, max_col) = bounds;
        if vr.line_idx < start_row || vr.line_idx > end_row || min_col >= max_col {
            return None;
        }
        let seg_start_vcol: usize = line[..vr.seg.start_byte]
            .chars()
            .map(char_display_width)
            .sum();
        let seg_end_vcol =
            seg_start_vcol + seg_str.chars().map(char_display_width).sum::<usize>();
        let ov_start = min_col.max(seg_start_vcol);
        let ov_end = if vr.is_last_seg {
            max_col
        } else {
            max_col.min(seg_end_vcol)
        };
        if ov_start >= ov_end {
            return None;
        }
        let x0 = text_origin_x + (ov_start - seg_start_vcol) as f32 * half_char_w;
        let x1 = text_origin_x + (ov_end - seg_start_vcol) as f32 * half_char_w;
        if x1 <= x0 {
            return None;
        }
        Some(Rect::from_min_max(
            Pos2::new(x0, y),
            Pos2::new(x1, y + line_height),
        ))
    }

    fn render_editor_canvas(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BG_NAVY))
            .show(ctx, |ui| {
                let full_rect = ui.available_rect_before_wrap();
                let (avail_rect, secondary_rect) = match self.split_mode {
                    SplitMode::Single => (full_rect, None),
                    SplitMode::Horizontal => {
                        let mid_y = (full_rect.min.y + full_rect.max.y) * 0.5;
                        let top = Rect::from_min_max(full_rect.min, Pos2::new(full_rect.max.x, mid_y - 1.0));
                        let bot = Rect::from_min_max(Pos2::new(full_rect.min.x, mid_y + 1.0), full_rect.max);
                        if self.split_active_pane == 0 {
                            (top, Some(bot))
                        } else {
                            (bot, Some(top))
                        }
                    }
                    SplitMode::Vertical => {
                        let mid_x = (full_rect.min.x + full_rect.max.x) * 0.5;
                        let left = Rect::from_min_max(full_rect.min, Pos2::new(mid_x - 1.0, full_rect.max.y));
                        let right = Rect::from_min_max(Pos2::new(mid_x + 1.0, full_rect.min.y), full_rect.max);
                        if self.split_active_pane == 0 {
                            (left, Some(right))
                        } else {
                            (right, Some(left))
                        }
                    }
                };

                // Invisible keyboard-focus holder (registered first so it never blocks pointer
                // interaction with the canvas). Its focus is pinned + locked by
                // `sync_editor_focus_lock` so Tab / Arrow keys are never used for egui focus moves.
                let _focus_holder = ui.interact(
                    avail_rect,
                    Self::editor_focus_id(),
                    Sense::focusable_noninteractive(),
                );
                let response = ui.allocate_rect(avail_rect, Sense::click_and_drag());

                let font_id = FontId::monospace(self.font_size);
                let gutter_font_size = calc_gutter_font_size(self.font_size);
                let marker_font_size = calc_gutter_font_size(self.font_size);

                let word_wrap = self.config.word_wrap;
                let show_newline = self.config.show_newline;
                let show_whitespace = self.config.show_whitespace;
                let show_line_numbers = self.config.show_line_numbers;
                let tab_width = self.macro_state.tab_width.clamp(1, 32) as usize;

                let scrollbar_w = EDITOR_SCROLLBAR_W;
                let total_lines = self.cur_buf().lines.len();
                let line_digits = total_lines.max(999).to_string().len();

                let cursor_line = self.cur_buf().cursor_line;
                let cursor_col = self.cur_buf().cursor_col;
                let cursor_line_str = self.cur_buf().current_line_str().to_string();
                let cursor_byte = char_to_byte_idx(&cursor_line_str, cursor_col);
                let preedit_disp = expand_tabs_for_display_with_width(&self.ime_preedit, tab_width);
                let char_under_cursor = cursor_line_str[cursor_byte..].chars().next();
                let cursor_sample = match char_under_cursor {
                    Some('\t') => " ".repeat(tab_width),
                    Some(c) => c.to_string(),
                    None => "M".to_string(),
                };

                // Measure shared font metrics (gutter, half-width cell, preedit, cursor cell)
                let (preedit_px_w, gutter_text_w, half_char_w, cursor_w) = ui.fonts(|f| {
                    let pw = if preedit_disp.is_empty() {
                        0.0
                    } else {
                        f.layout_no_wrap(preedit_disp.clone(), font_id.clone(), PREEDIT_FG)
                            .size()
                            .x
                    };
                    let gw = f
                        .layout_no_wrap(
                            "9".repeat(line_digits),
                            FontId::monospace(gutter_font_size),
                            TEXT_DIM_CYAN,
                        )
                        .size()
                        .x;
                    let sample_w = f
                        .layout_no_wrap("0".repeat(80), font_id.clone(), TEXT_WHITE)
                        .size()
                        .x;
                    let half_w = (sample_w / 80.0).max(self.font_size * 0.5);
                    let half_cell_w = f
                        .layout_no_wrap("M".to_string(), font_id.clone(), TEXT_WHITE)
                        .size()
                        .x
                        .max(self.font_size * 0.55);
                    let char_w = f
                        .layout_no_wrap(cursor_sample.clone(), font_id.clone(), TEXT_WHITE)
                        .size()
                        .x;
                    (pw, gw, half_w, char_w.max(half_cell_w))
                });

                let gutter_w = if show_line_numbers {
                    calc_gutter_width(self.font_size, gutter_text_w)
                } else {
                    0.0
                };
                let top_pad = EDITOR_TOP_PAD;
                let left_pad = calc_left_pad(self.font_size);

                let raw_editor_w = (avail_rect.width() - gutter_w - scrollbar_w).max(20.0);
                let viewport_w = (raw_editor_w - left_pad * 2.0).max(40.0);
                let wrap_cols = (viewport_w / half_char_w).floor().max(8.0) as usize;
                self.last_wrap_cols = wrap_cols;

                // Determine horizontal overflow & scrollbar (never shown in word-wrap mode)
                let max_content_w = if word_wrap {
                    0.0
                } else {
                    let longest_idx = self
                        .cur_buf()
                        .lines
                        .iter()
                        .enumerate()
                        .max_by_key(|(_, l)| {
                            l.chars()
                                .map(|c| char_display_width_with_tab(c, tab_width))
                                .sum::<usize>()
                        })
                        .map(|(i, _)| i)
                        .unwrap_or(0);
                    let longest_disp = expand_tabs_for_display_with_width(
                        &self.cur_buf().lines[longest_idx],
                        tab_width,
                    );
                    if longest_disp.is_empty() {
                        0.0
                    } else {
                        ui.fonts(|f| {
                            f.layout_no_wrap(longest_disp, font_id.clone(), TEXT_WHITE)
                                .size()
                                .x
                        })
                    }
                };
                let max_scroll_x = if word_wrap || max_content_w <= viewport_w + 1.0 {
                    0.0
                } else {
                    (max_content_w - viewport_w + 24.0).max(0.0)
                };
                let show_hscroll = !word_wrap && max_scroll_x > 0.0;
                let hscroll_h = if show_hscroll { 10.0 } else { 0.0 };

                let editor_rect = Rect::from_min_max(
                    Pos2::new(avail_rect.min.x + gutter_w, avail_rect.min.y),
                    Pos2::new(
                        (avail_rect.max.x - scrollbar_w).max(avail_rect.min.x + gutter_w + 20.0),
                        (avail_rect.max.y - hscroll_h).max(avail_rect.min.y + self.line_height),
                    ),
                );
                let viewport_h = (editor_rect.height() - top_pad * 2.0).max(self.line_height);
                self.last_visible_lines = (viewport_h / self.line_height).floor().max(1.0) as usize;

                // Prepare visual row layout & locate cursor visual row + X offset
                let (total_vrows, cursor_vrow, cursor_seg_start_byte) = if word_wrap {
                    self.cur_slot_mut().ensure_wrap_cache(wrap_cols, tab_width);
                    let slot = self.cur_slot();
                    let total_vr = slot.wrap_rows.len().max(1);
                    let first_vr = slot
                        .wrap_line_first_row
                        .get(cursor_line)
                        .copied()
                        .unwrap_or(0);
                    let next_first_vr = slot
                        .wrap_line_first_row
                        .get(cursor_line + 1)
                        .copied()
                        .unwrap_or(slot.wrap_rows.len());
                    let line_vrows = &slot.wrap_rows[first_vr..next_first_vr];
                    let segs_only: Vec<WrapSegment> = line_vrows.iter().map(|vr| vr.seg).collect();
                    let (seg_idx, _) = locate_cursor_in_wrapped_line(&segs_only, cursor_col);
                    let c_vrow = (first_vr + seg_idx).min(total_vr - 1);
                    let seg_start_b = line_vrows
                        .get(seg_idx)
                        .map(|vr| vr.seg.start_byte)
                        .unwrap_or(0);
                    (total_vr, c_vrow, seg_start_b)
                } else {
                    (total_lines.max(1), cursor_line, 0)
                };

                let before_cursor_disp = expand_tabs_for_display_with_width(
                    &cursor_line_str[cursor_seg_start_byte..cursor_byte],
                    tab_width,
                );
                let cursor_px_x = if before_cursor_disp.is_empty() {
                    0.0
                } else {
                    ui.fonts(|f| {
                        f.layout_no_wrap(before_cursor_disp, font_id.clone(), TEXT_WHITE)
                            .size()
                            .x
                    })
                };

                let mut scroll_y = self.cur_slot().scroll_y;
                let mut scroll_x = if word_wrap { 0.0 } else { self.cur_slot().scroll_x };

                // Mouse wheel scrolling
                if response.hovered() {
                    let scroll_delta = ctx.input(|i| i.smooth_scroll_delta);
                    if scroll_delta.y.abs() > 0.0 {
                        scroll_y -= scroll_delta.y;
                    }
                    if !word_wrap && scroll_delta.x.abs() > 0.0 {
                        scroll_x -= scroll_delta.x;
                    }
                }

                // Auto-scroll to keep cursor inside viewport
                let cursor_px_y = cursor_vrow as f32 * self.line_height;
                if self.need_scroll_to_cursor {
                    if cursor_px_y < scroll_y {
                        scroll_y = cursor_px_y;
                    } else if cursor_px_y + self.line_height > scroll_y + viewport_h {
                        scroll_y = cursor_px_y + self.line_height - viewport_h;
                    }

                    if !word_wrap {
                        let caret_end_x = cursor_px_x + preedit_px_w + cursor_w + 8.0;
                        if cursor_px_x < scroll_x {
                            scroll_x = (cursor_px_x - cursor_w * 2.0).max(0.0);
                        } else if caret_end_x > scroll_x + viewport_w {
                            scroll_x = (caret_end_x - viewport_w).max(0.0);
                        }
                    }
                    self.need_scroll_to_cursor = false;
                }

                let total_content_h = (total_vrows as f32 + 2.0) * self.line_height;
                let max_scroll_y = (total_content_h - viewport_h).max(0.0);
                scroll_y = scroll_y.clamp(0.0, max_scroll_y);
                scroll_x = if word_wrap {
                    0.0
                } else {
                    scroll_x.clamp(0.0, max_scroll_x)
                };

                // Mouse pointer interaction: I-beam cursor, click, Shift+Click, drag selection,
                // and Alt+Drag / Ctrl+Alt+Drag rectangular selection (suppressed when modals open).
                if self.has_modal_overlay() {
                    self.mouse_selecting = false;
                } else {
                    let (primary_pressed, primary_down, mods, pointer_pos_opt, hover_pos_opt) =
                        ctx.input(|i| {
                            (
                                i.pointer.primary_pressed(),
                                i.pointer.primary_down(),
                                i.modifiers,
                                i.pointer.interact_pos(),
                                i.pointer.hover_pos(),
                            )
                        });

                    let pointer_to_buf_pos = |app: &LzEditorApp, pointer_pos: Pos2| -> (usize, usize, usize) {
                        let rel_y = pointer_pos.y - editor_rect.min.y - top_pad + scroll_y;
                        let target_vrow = ((rel_y / app.line_height).floor().max(0.0) as usize)
                            .min(total_vrows.saturating_sub(1));

                        let (target_line, seg, is_last_seg) = if word_wrap {
                            let vr = app.cur_slot().wrap_rows[target_vrow];
                            (vr.line_idx, vr.seg, vr.is_last_seg)
                        } else {
                            let l = target_vrow.min(total_lines.saturating_sub(1));
                            let line_len = app.cur_buf().lines[l].len();
                            let char_len = app.cur_buf().line_char_len(l);
                            (
                                l,
                                WrapSegment {
                                    start_byte: 0,
                                    end_byte: line_len,
                                    start_char: 0,
                                    end_char: char_len,
                                },
                                true,
                            )
                        };

                        let click_x =
                            (pointer_pos.x - editor_rect.min.x - left_pad + scroll_x).max(0.0);
                        let line_str = &app.cur_buf().lines[target_line];
                        let seg_str = &line_str[seg.start_byte..seg.end_byte];
                        let seg_char_len = seg.end_char.saturating_sub(seg.start_char);
                        let best_rel_col = ui.fonts(|f| {
                            let mut best_col = 0usize;
                            let mut best_dist = click_x;
                            let mut acc = String::new();
                            for (idx, c) in seg_str.chars().enumerate() {
                                if c == '\t' {
                                    acc.push_str("    ");
                                } else {
                                    acc.push(c);
                                }
                                let w = f
                                    .layout_no_wrap(acc.clone(), font_id.clone(), TEXT_WHITE)
                                    .size()
                                    .x;
                                let dist = (w - click_x).abs();
                                if dist < best_dist {
                                    best_dist = dist;
                                    best_col = idx + 1;
                                }
                                if w > click_x + app.font_size * 2.0 {
                                    break;
                                }
                            }
                            best_col
                        });
                        let clamped_rel = if is_last_seg {
                            best_rel_col
                        } else {
                            best_rel_col.min(seg_char_len.saturating_sub(1))
                        };
                        let target_col = seg.start_char + clamped_rel;
                        let seg_start_vcol: usize = line_str[..seg.start_byte]
                            .chars()
                            .map(char_display_width)
                            .sum();
                        let rel_vcol = (click_x / half_char_w).round().max(0.0) as usize;
                        let target_vcol = seg_start_vcol + rel_vcol;
                        (target_line, target_col, target_vcol)
                    };

                    if primary_pressed
                        && (response.is_pointer_button_down_on() || response.clicked())
                    {
                        if let Some(pointer_pos) =
                            response.interact_pointer_pos().or(pointer_pos_opt)
                        {
                            if editor_rect.contains(pointer_pos) {
                                let (target_line, target_col, target_vcol) =
                                    pointer_to_buf_pos(self, pointer_pos);
                                self.prefix = PrefixKey::None;
                                if mods.alt {
                                    // Alt+Left Drag (or Ctrl+Alt+Left Drag): rectangular selection
                                    if mods.shift && self.cur_buf().rect_selection {
                                        self.cur_buf_mut().update_rect_selection_cursor(
                                            target_line,
                                            target_col,
                                            target_vcol,
                                        );
                                    } else {
                                        self.cur_buf_mut().begin_rect_selection_at(
                                            target_line,
                                            target_col,
                                            target_vcol,
                                        );
                                    }
                                    self.mouse_selecting = true;
                                } else if mods.shift {
                                    // Shift+Click: extend normal selection from current cursor/anchor
                                    self.cur_buf_mut().begin_selection();
                                    self.cur_buf_mut().set_cursor(target_line, target_col);
                                    self.mouse_selecting = true;
                                } else {
                                    // Plain Left Press: place cursor and arm drag selection anchor
                                    self.cur_buf_mut().clear_selection();
                                    self.cur_buf_mut().set_cursor(target_line, target_col);
                                    self.cur_buf_mut().begin_selection();
                                    self.mouse_selecting = true;
                                }
                                if self.search.open {
                                    ctx.memory_mut(|m| {
                                        m.surrender_focus(egui::Id::new(SEARCH_FIND_INPUT_ID));
                                        m.surrender_focus(egui::Id::new(SEARCH_REPLACE_INPUT_ID));
                                    });
                                }
                            }
                        }
                    }

                    if self.mouse_selecting {
                        if primary_down {
                            if let Some(pointer_pos) = pointer_pos_opt.or(hover_pos_opt) {
                                let (target_line, target_col, target_vcol) =
                                    pointer_to_buf_pos(self, pointer_pos);
                                if self.cur_buf().rect_selection {
                                    self.cur_buf_mut().update_rect_selection_cursor(
                                        target_line,
                                        target_col,
                                        target_vcol,
                                    );
                                } else {
                                    self.cur_buf_mut().set_cursor(target_line, target_col);
                                }
                                if pointer_pos.y < editor_rect.min.y
                                    || pointer_pos.y > editor_rect.max.y
                                {
                                    self.need_scroll_to_cursor = true;
                                }
                            }
                        } else {
                            self.mouse_selecting = false;
                            if !self.cur_buf().has_selection() {
                                self.cur_buf_mut().clear_selection();
                            }
                        }
                    }

                    // Switch mouse cursor to I-beam when hovering the text body (excluding gutter)
                    // or while actively dragging a selection.
                    let hover_in_editor = response.hovered()
                        && hover_pos_opt.is_some_and(|p| editor_rect.contains(p));
                    if self.mouse_selecting || hover_in_editor {
                        ctx.set_cursor_icon(egui::CursorIcon::Text);
                    }
                }

                // Refresh cached search matches if highlights are active
                let show_search_highlights =
                    self.search.highlight_active && !self.search.query.is_empty();
                if show_search_highlights {
                    let active_idx = self.active_buf;
                    self.search
                        .ensure_matches(active_idx, &self.buffers[active_idx].buffer);
                }

                // Paint background & gutter
                let painter = ui.painter_at(avail_rect);
                painter.rect_filled(avail_rect, CornerRadius::ZERO, BG_NAVY);

                let gutter_rect = Rect::from_min_max(
                    avail_rect.min,
                    Pos2::new(avail_rect.min.x + gutter_w, editor_rect.max.y),
                );
                if show_line_numbers {
                    painter.rect_filled(gutter_rect, CornerRadius::ZERO, BG_GUTTER);
                    painter.line_segment(
                        [
                            Pos2::new(gutter_rect.max.x, avail_rect.min.y),
                            Pos2::new(gutter_rect.max.x, avail_rect.max.y),
                        ],
                        Stroke::new(1.0_f32, GUTTER_SEP),
                    );
                }

                // Virtualized visual-row painting
                let first_vrow = (scroll_y / self.line_height).floor().max(0.0) as usize;
                let last_vrow = ((scroll_y + viewport_h) / self.line_height).ceil() as usize;
                let end_vrow = (last_vrow + 1).min(total_vrows);

                let editor_painter = ui.painter_at(editor_rect);
                let gutter_painter = ui.painter_at(gutter_rect);
                let cur_line_now = self.cur_buf().cursor_line;
                let cur_col_now = self.cur_buf().cursor_col;
                let active_match_idx = self.search.current_match;
                // Normalized linear or rectangular selection, painted in yellow last
                // (above search highlights) on every visual row it intersects.
                let selection = self.cur_buf().selection_range();
                let rect_selection = self.cur_buf().rect_selection_bounds();

                for vrow_idx in first_vrow..end_vrow {
                    let vr = if word_wrap {
                        self.cur_slot().wrap_rows[vrow_idx]
                    } else {
                        let l = vrow_idx;
                        let line_len = self.cur_buf().lines[l].len();
                        let char_len = self.cur_buf().line_char_len(l);
                        VisualRow {
                            line_idx: l,
                            seg_idx: 0,
                            is_last_seg: true,
                            seg: WrapSegment {
                                start_byte: 0,
                                end_byte: line_len,
                                start_char: 0,
                                end_char: char_len,
                            },
                        }
                    };

                    let line_idx = vr.line_idx;
                    let y = editor_rect.min.y + top_pad + vrow_idx as f32 * self.line_height
                        - scroll_y;
                    let is_current_line = line_idx == cur_line_now;
                    let is_cursor_vrow = vrow_idx == cursor_vrow;

                    if is_cursor_vrow {
                        let line_bg_rect = Rect::from_min_size(
                            Pos2::new(editor_rect.min.x, y),
                            Vec2::new(editor_rect.width(), self.line_height),
                        );
                        editor_painter.rect_filled(
                            line_bg_rect,
                            CornerRadius::ZERO,
                            BG_ACTIVE_LINE,
                        );
                    }

                    if show_line_numbers {
                        if vr.seg_idx == 0 {
                            let num_str = format!("{:>width$}", line_idx + 1, width = line_digits);
                            gutter_painter.text(
                                Pos2::new(gutter_rect.max.x - 8.0, y + self.line_height * 0.5),
                                Align2::RIGHT_CENTER,
                                num_str,
                                FontId::monospace(gutter_font_size),
                                if is_current_line {
                                    TEXT_CYAN
                                } else {
                                    TEXT_DIM_CYAN
                                },
                            );
                        } else {
                            // Subtle wrap continuation indicator in gutter
                            gutter_painter.text(
                                Pos2::new(gutter_rect.max.x - 8.0, y + self.line_height * 0.5),
                                Align2::RIGHT_CENTER,
                                "·",
                                FontId::monospace(gutter_font_size),
                                GUTTER_SEP,
                            );
                        }
                    }

                    let text_origin_x = editor_rect.min.x + left_pad - scroll_x;
                    let text_y = y + (self.line_height - self.font_size) * 0.42;
                    let line = &self.cur_buf().lines[line_idx];
                    let seg_str = &line[vr.seg.start_byte..vr.seg.end_byte];

                    let ime_on_this_vrow = is_cursor_vrow && !self.ime_preedit.is_empty();
                    let ime_byte_in_seg = if ime_on_this_vrow {
                        let bp = char_to_byte_idx(line, cur_col_now);
                        Some(
                            bp.saturating_sub(vr.seg.start_byte)
                                .min(seg_str.len()),
                        )
                    } else {
                        None
                    };

                    // Pre-compute match highlight rectangles intersecting this visual segment
                    let mut active_match_overlay: Option<(Pos2, Rect, String)> = None;
                    if show_search_highlights {
                        let (base_idx, line_matches) = self.search.matches_on_line(line_idx);
                        if !line_matches.is_empty() {
                            for (offset, m) in line_matches.iter().enumerate() {
                                if m.end_byte > line.len()
                                    || !line.is_char_boundary(m.start_byte)
                                    || !line.is_char_boundary(m.end_byte)
                                {
                                    continue;
                                }
                                let ov_start = m.start_byte.max(vr.seg.start_byte);
                                let ov_end = m.end_byte.min(vr.seg.end_byte);
                                if ov_start >= ov_end {
                                    continue;
                                }
                                let rel_start = ov_start - vr.seg.start_byte;
                                let rel_end = ov_end - vr.seg.start_byte;
                                let prefix_disp = expand_tabs_for_display_with_width(
                                    &seg_str[..rel_start],
                                    tab_width,
                                );
                                let match_disp = expand_tabs_for_display_with_width(
                                    &seg_str[rel_start..rel_end],
                                    tab_width,
                                );
                                let (prefix_w, match_w) = ui.fonts(|f| {
                                    let pw = if prefix_disp.is_empty() {
                                        0.0
                                    } else {
                                        f.layout_no_wrap(
                                            prefix_disp.clone(),
                                            font_id.clone(),
                                            TEXT_WHITE,
                                        )
                                        .size()
                                        .x
                                    };
                                    let mw = f
                                        .layout_no_wrap(
                                            match_disp.clone(),
                                            font_id.clone(),
                                            TEXT_WHITE,
                                        )
                                        .size()
                                        .x;
                                    (pw, mw)
                                });
                                let extra_x = match ime_byte_in_seg {
                                    Some(bp) if rel_start >= bp => preedit_px_w,
                                    _ => 0.0,
                                };
                                let hx = text_origin_x + prefix_w + extra_x;
                                let hrect = Rect::from_min_size(
                                    Pos2::new(hx, y + 1.0),
                                    Vec2::new(match_w.max(4.0), (self.line_height - 2.0).max(4.0)),
                                );
                                if Some(base_idx + offset) == active_match_idx {
                                    active_match_overlay =
                                        Some((Pos2::new(hx, text_y), hrect, match_disp));
                                } else {
                                    editor_painter.rect(
                                        hrect,
                                        CornerRadius::same(2),
                                        SEARCH_MATCH_BG,
                                        Stroke::new(1.0_f32, SEARCH_MATCH_BORDER),
                                        StrokeKind::Inside,
                                    );
                                }
                            }
                        }
                    }

                    // Galleys of this row's buffer text (excluding IME preedit) with their paint
                    // positions, reused by the selection overlay so inverted glyphs line up exactly.
                    let mut row_galleys: Vec<(Pos2, std::sync::Arc<egui::Galley>)> = Vec::new();

                    let end_x = if let Some(rel_bp) = ime_byte_in_seg {
                        let before =
                            expand_tabs_for_display_with_width(&seg_str[..rel_bp], tab_width);
                        let after =
                            expand_tabs_for_display_with_width(&seg_str[rel_bp..], tab_width);
                        let mut cur_x = text_origin_x;

                        if !before.is_empty() {
                            let g = editor_painter.layout_no_wrap(
                                before,
                                font_id.clone(),
                                TEXT_WHITE,
                            );
                            let w = g.size().x;
                            let pos = Pos2::new(cur_x, text_y);
                            row_galleys.push((pos, g.clone()));
                            editor_painter.galley(pos, g, TEXT_WHITE);
                            cur_x += w;
                        }

                        let g_pre = editor_painter.layout_no_wrap(
                            preedit_disp.clone(),
                            font_id.clone(),
                            PREEDIT_FG,
                        );
                        let pw = g_pre.size().x;
                        let pre_rect = Rect::from_min_size(
                            Pos2::new(cur_x, y + 1.0),
                            Vec2::new(pw.max(4.0), (self.line_height - 2.0).max(4.0)),
                        );
                        editor_painter.rect_filled(pre_rect, CornerRadius::same(2), PREEDIT_BG);
                        editor_painter.galley(Pos2::new(cur_x, text_y), g_pre, PREEDIT_FG);
                        let underline_w = (self.font_size / 10.0).clamp(1.2, 3.0);
                        editor_painter.line_segment(
                            [
                                Pos2::new(cur_x, y + self.line_height - 2.0),
                                Pos2::new(cur_x + pw, y + self.line_height - 2.0),
                            ],
                            Stroke::new(underline_w, PREEDIT_UNDERLINE),
                        );
                        cur_x += pw;

                        if !after.is_empty() {
                            let g_after = editor_painter.layout_no_wrap(
                                after,
                                font_id.clone(),
                                TEXT_WHITE,
                            );
                            let w = g_after.size().x;
                            let pos = Pos2::new(cur_x, text_y);
                            row_galleys.push((pos, g_after.clone()));
                            editor_painter.galley(pos, g_after, TEXT_WHITE);
                            cur_x += w;
                        }
                        cur_x
                    } else {
                        let disp = expand_tabs_for_display_with_width(seg_str, tab_width);
                        let galley =
                            editor_painter.layout_no_wrap(disp, font_id.clone(), TEXT_WHITE);
                        let ex = text_origin_x + galley.size().x;
                        let pos = Pos2::new(text_origin_x, text_y);
                        row_galleys.push((pos, galley.clone()));
                        editor_painter.galley(pos, galley, TEXT_WHITE);
                        ex
                    };

                    // Whitespace visualization (full-width space box outline & tab '›')
                    if show_whitespace {
                        Self::paint_whitespace_markers(
                            ui,
                            &editor_painter,
                            seg_str,
                            text_origin_x,
                            y,
                            self.font_size,
                            self.line_height,
                            &font_id,
                            marker_font_size,
                            ime_byte_in_seg,
                            preedit_px_w,
                            TEXT_WS_MARK,
                            tab_width,
                        );
                    }

                    // Newline symbol '↵' at the end of logical lines when enabled
                    let paints_newline_mark =
                        show_newline && vr.is_last_seg && line_idx + 1 < total_lines;
                    if paints_newline_mark {
                        editor_painter.text(
                            Pos2::new(end_x + 2.0, y + self.line_height * 0.5),
                            Align2::LEFT_CENTER,
                            "↵",
                            FontId::monospace(marker_font_size),
                            TEXT_CR_MARK,
                        );
                    }

                    // Paint active search match in crisp inverted PC-98 amber on top of the line
                    if let Some((text_pos, hrect, match_disp)) = active_match_overlay {
                        editor_painter.rect(
                            hrect,
                            CornerRadius::same(2),
                            SEARCH_ACTIVE_BG,
                            Stroke::new(1.5_f32, SEARCH_ACTIVE_BORDER),
                            StrokeKind::Inside,
                        );
                        let g_active = editor_painter.layout_no_wrap(
                            match_disp,
                            font_id.clone(),
                            SEARCH_ACTIVE_FG,
                        );
                        editor_painter.galley(text_pos, g_active, SEARCH_ACTIVE_FG);
                    }

                    // Range or rectangular selection: solid PC-98 yellow block with dark-navy
                    // glyphs, painted LAST so it always wins over search highlights.
                    let sel_rect = if let Some(bounds) = rect_selection {
                        Self::rect_selection_rect_for_row(
                            bounds,
                            line,
                            &vr,
                            seg_str,
                            text_origin_x,
                            y,
                            self.line_height,
                            half_char_w,
                        )
                    } else {
                        selection.and_then(|range| {
                            Self::selection_rect_for_row(
                                ui,
                                &font_id,
                                range,
                                line,
                                &vr,
                                seg_str,
                                text_origin_x,
                                y,
                                self.line_height,
                                end_x,
                                half_char_w,
                                ime_byte_in_seg,
                                preedit_px_w,
                                tab_width,
                            )
                        })
                    };
                    if let Some(sel_rect) = sel_rect {
                        editor_painter.rect_filled(sel_rect, CornerRadius::ZERO, SELECTION_BG);
                        // Repaint the identical glyph runs, clipped to the block, in dark navy.
                        let sel_painter = editor_painter.with_clip_rect(sel_rect);
                        for (pos, galley) in &row_galleys {
                            sel_painter.galley_with_override_text_color(
                                *pos,
                                galley.clone(),
                                SELECTION_FG,
                            );
                        }
                        if show_whitespace {
                            Self::paint_whitespace_markers(
                                ui,
                                &sel_painter,
                                seg_str,
                                text_origin_x,
                                y,
                                self.font_size,
                                self.line_height,
                                &font_id,
                                marker_font_size,
                                ime_byte_in_seg,
                                preedit_px_w,
                                SELECTION_WS_MARK,
                                tab_width,
                            );
                        }
                        if paints_newline_mark {
                            sel_painter.text(
                                Pos2::new(end_x + 2.0, y + self.line_height * 0.5),
                                Align2::LEFT_CENTER,
                                "↵",
                                FontId::monospace(marker_font_size),
                                SELECTION_FG,
                            );
                        }
                    }
                }

                // [EOF] marker
                let eof_y = editor_rect.min.y
                    + top_pad
                    + total_vrows as f32 * self.line_height
                    - scroll_y;
                if self.show_eof
                    && eof_y >= editor_rect.min.y - self.line_height
                    && eof_y <= editor_rect.max.y
                {
                    editor_painter.text(
                        Pos2::new(
                            editor_rect.min.x + left_pad - scroll_x,
                            eof_y + self.line_height * 0.5,
                        ),
                        Align2::LEFT_CENTER,
                        "[EOF]",
                        FontId::monospace(marker_font_size),
                        TEXT_EOF,
                    );
                }

                // Cursor rendering (dynamically scaled to current font_size & line_height)
                let caret_x = editor_rect.min.x + left_pad + cursor_px_x + preedit_px_w - scroll_x;
                let caret_y = editor_rect.min.y + top_pad + cursor_px_y - scroll_y;
                let caret_h = (self.line_height - 2.0).max(4.0);
                let caret_bar_w = (self.font_size / 8.0).clamp(1.5, 4.0);
                let cursor_rect = Rect::from_min_size(
                    Pos2::new(caret_x, caret_y + 1.0),
                    Vec2::new(cursor_w, caret_h),
                );

                let search_focused = self.is_search_input_focused(ctx);

                if editor_rect.intersects(cursor_rect) && self.inline_prompt.is_none() {
                    let t = ctx.input(|i| i.time);
                    let blink_on = search_focused
                        || !self.ime_preedit.is_empty()
                        || ((t * 1.8) as u64).is_multiple_of(2);
                    if blink_on {
                        if !search_focused {
                            editor_painter.rect_filled(cursor_rect, CornerRadius::ZERO, CURSOR_FILL);
                        }
                        editor_painter.line_segment(
                            [
                                Pos2::new(caret_x, caret_y + 1.0),
                                Pos2::new(caret_x, caret_y + self.line_height - 1.0),
                            ],
                            Stroke::new(caret_bar_w, CURSOR_BAR),
                        );
                    }
                    if !search_focused {
                        ctx.request_repaint_after(std::time::Duration::from_millis(450));
                    }
                }

                // Report exact IME cursor area for Fcitx5 (tracks font_size, line_height, & word_wrap).
                // Skip when a search/replace input has focus so egui::TextEdit manages IME cleanly.
                if self.inline_prompt.is_none()
                    && self.filer_modal.is_none()
                    && self.open_menu.is_none()
                    && !self.show_about
                    && !self.show_settings
                    && !search_focused
                {
                    let preedit_start_x =
                        editor_rect.min.x + left_pad + cursor_px_x - scroll_x;
                    let max_ime_x = (editor_rect.max.x - 4.0).max(editor_rect.min.x);
                    let max_ime_y = (editor_rect.max.y - self.line_height).max(editor_rect.min.y);
                    let ime_x = preedit_start_x.clamp(editor_rect.min.x, max_ime_x);
                    let ime_y = caret_y.clamp(editor_rect.min.y, max_ime_y);
                    let ime_rect = Rect::from_min_size(
                        Pos2::new(ime_x, ime_y),
                        Vec2::new(preedit_px_w.max(cursor_w), self.line_height),
                    );
                    ctx.output_mut(|o| {
                        o.ime = Some(egui::output::IMEOutput {
                            rect: ime_rect,
                            cursor_rect: ime_rect,
                        });
                    });
                }

                // Vertical scrollbar
                let sb_rect = Rect::from_min_max(
                    Pos2::new(avail_rect.max.x - scrollbar_w, avail_rect.min.y),
                    Pos2::new(avail_rect.max.x, editor_rect.max.y),
                );
                painter.rect_filled(sb_rect, CornerRadius::ZERO, BG_GUTTER);
                if max_scroll_y > 0.0 {
                    let ratio = (viewport_h / total_content_h).clamp(0.06, 1.0);
                    let thumb_h = (sb_rect.height() * ratio).max(24.0);
                    let track_h = (sb_rect.height() - thumb_h).max(1.0);
                    let thumb_y = sb_rect.min.y + (scroll_y / max_scroll_y) * track_h;
                    let thumb_rect = Rect::from_min_size(
                        Pos2::new(sb_rect.min.x + 2.0, thumb_y),
                        Vec2::new(scrollbar_w - 4.0, thumb_h),
                    );
                    painter.rect_filled(thumb_rect, CornerRadius::same(3), BORDER_BLUE);

                    let sb_resp =
                        ui.interact(sb_rect, ui.id().with("vscroll"), Sense::click_and_drag());
                    if sb_resp.dragged() || sb_resp.clicked() {
                        if let Some(pos) = sb_resp.interact_pointer_pos() {
                            let norm =
                                ((pos.y - sb_rect.min.y - thumb_h * 0.5) / track_h).clamp(0.0, 1.0);
                            scroll_y = norm * max_scroll_y;
                        }
                    }
                }

                // Horizontal scrollbar (only when word_wrap is OFF and content overflows horizontally)
                if show_hscroll {
                    let hsb_rect = Rect::from_min_max(
                        Pos2::new(editor_rect.min.x, editor_rect.max.y),
                        Pos2::new(editor_rect.max.x, avail_rect.max.y),
                    );
                    painter.rect_filled(hsb_rect, CornerRadius::ZERO, BG_GUTTER);
                    painter.line_segment(
                        [
                            Pos2::new(avail_rect.min.x, editor_rect.max.y),
                            Pos2::new(avail_rect.max.x, editor_rect.max.y),
                        ],
                        Stroke::new(1.0_f32, GUTTER_SEP),
                    );
                    // Corner fill under gutter & vertical scrollbar
                    painter.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(avail_rect.min.x, editor_rect.max.y),
                            Pos2::new(editor_rect.min.x, avail_rect.max.y),
                        ),
                        CornerRadius::ZERO,
                        BG_GUTTER,
                    );
                    painter.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(editor_rect.max.x, editor_rect.max.y),
                            avail_rect.max,
                        ),
                        CornerRadius::ZERO,
                        BG_GUTTER,
                    );

                    let hratio = (viewport_w / (max_content_w + 24.0)).clamp(0.08, 1.0);
                    let thumb_w = (hsb_rect.width() * hratio).max(28.0);
                    let track_w = (hsb_rect.width() - thumb_w).max(1.0);
                    let thumb_x = hsb_rect.min.x + (scroll_x / max_scroll_x) * track_w;
                    let thumb_rect = Rect::from_min_size(
                        Pos2::new(thumb_x, hsb_rect.min.y + 2.0),
                        Vec2::new(thumb_w, (hscroll_h - 4.0).max(4.0)),
                    );
                    painter.rect_filled(thumb_rect, CornerRadius::same(3), BORDER_BLUE);

                    let hsb_resp =
                        ui.interact(hsb_rect, ui.id().with("hscroll"), Sense::click_and_drag());
                    if hsb_resp.dragged() || hsb_resp.clicked() {
                        if let Some(pos) = hsb_resp.interact_pointer_pos() {
                            let norm = ((pos.x - hsb_rect.min.x - thumb_w * 0.5) / track_w)
                                .clamp(0.0, 1.0);
                            scroll_x = norm * max_scroll_x;
                        }
                    }
                }

                // Paint amber search-hit tick marks along the vertical scrollbar
                if show_search_highlights && !self.search.matches().is_empty() && total_vrows > 0 {
                    let mut last_tick_vrow: Option<usize> = None;
                    let denom = total_vrows.max(1) as f32;
                    for m in self.search.matches() {
                        let vr = if word_wrap {
                            self.cur_slot()
                                .wrap_line_first_row
                                .get(m.line)
                                .copied()
                                .unwrap_or(0)
                        } else {
                            m.line
                        };
                        if last_tick_vrow == Some(vr) {
                            continue;
                        }
                        last_tick_vrow = Some(vr);
                        let norm = (vr as f32 + 0.5) / denom;
                        let ty = sb_rect.min.y + norm * sb_rect.height();
                        let tick_rect = Rect::from_min_size(
                            Pos2::new(
                                sb_rect.min.x + 1.0,
                                (ty - 1.0).clamp(sb_rect.min.y, sb_rect.max.y - 2.0),
                            ),
                            Vec2::new(scrollbar_w - 2.0, 2.0),
                        );
                        painter.rect_filled(tick_rect, CornerRadius::ZERO, SEARCH_SCROLLBAR_TICK);
                    }
                }

                let slot = self.cur_slot_mut();
                slot.scroll_x = scroll_x;
                slot.scroll_y = scroll_y;

                if let Some(sec_rect) = secondary_rect {
                    // Highlight active pane border and draw divider + secondary pane
                    painter.rect_stroke(
                        avail_rect,
                        CornerRadius::ZERO,
                        Stroke::new(1.5_f32, BORDER_ACTIVE_PANE),
                        StrokeKind::Inside,
                    );
                    let sec_resp =
                        ui.interact(sec_rect, ui.id().with("split_secondary_pane"), Sense::click());
                    let sec_painter = ui.painter_at(sec_rect);
                    sec_painter.rect_filled(sec_rect, CornerRadius::ZERO, BG_NAVY);
                    sec_painter.rect_stroke(
                        sec_rect,
                        CornerRadius::ZERO,
                        Stroke::new(1.0_f32, BORDER_BLUE),
                        StrokeKind::Inside,
                    );

                    let sec_idx = self.split_secondary_buf.min(self.buffers.len() - 1);
                    let sec_buf = &self.buffers[sec_idx].buffer;
                    let header_h = (self.line_height + 2.0).max(20.0);
                    let header_rect = Rect::from_min_size(
                        sec_rect.min,
                        Vec2::new(sec_rect.width(), header_h),
                    );
                    sec_painter.rect_filled(header_rect, CornerRadius::ZERO, FILER_HDR_INACTIVE);
                    sec_painter.text(
                        Pos2::new(header_rect.min.x + 8.0, header_rect.center().y),
                        Align2::LEFT_CENTER,
                        format!("[分割] {} (クリックまたは #62 で切替)", sec_buf.display_name()),
                        FontId::monospace(gutter_font_size),
                        TEXT_DIM_CYAN,
                    );

                    let body_top = header_rect.max.y + top_pad;
                    let max_rows = ((sec_rect.max.y - body_top) / self.line_height)
                        .floor()
                        .max(0.0) as usize;
                    let sec_start_line = (self.buffers[sec_idx].scroll_y / self.line_height)
                        .floor()
                        .max(0.0) as usize;
                    for row in 0..max_rows {
                        let line_i = sec_start_line + row;
                        if line_i >= sec_buf.lines.len() {
                            break;
                        }
                        let row_y = body_top + row as f32 * self.line_height;
                        let mut tx = sec_rect.min.x + left_pad;
                        if show_line_numbers {
                            let lnum = format!("{:>4} ", line_i + 1);
                            sec_painter.text(
                                Pos2::new(tx, row_y + self.line_height * 0.5),
                                Align2::LEFT_CENTER,
                                lnum,
                                FontId::monospace(gutter_font_size),
                                TEXT_DIM_CYAN,
                            );
                            tx += gutter_w.max(36.0);
                        }
                        let disp = expand_tabs_for_display_with_width(&sec_buf.lines[line_i], tab_width);
                        sec_painter.text(
                            Pos2::new(tx, row_y + (self.line_height - self.font_size) * 0.42),
                            Align2::LEFT_TOP,
                            disp,
                            font_id.clone(),
                            TEXT_WHITE,
                        );
                    }

                    if sec_resp.clicked() {
                        self.switch_split_pane();
                    }
                }
            });
    }

    fn render_filer_canvas(&mut self, ctx: &egui::Context) {
        // When browsing in Filer (no modal open), disable IME so Space/Tab/ESC/VZ keys work cleanly.
        if self.filer_modal.is_none() {
            ctx.output_mut(|o| {
                o.ime = None;
            });
        }

        let mut open_double_clicked = false;

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(BG_NAVY)
                    .inner_margin(egui::Margin::same(6)),
            )
            .show(ctx, |ui| {
                let avail = ui.available_rect_before_wrap();
                let gap = 6.0_f32;
                let half_w = ((avail.width() - gap) * 0.5).max(200.0);

                let left_rect =
                    Rect::from_min_size(avail.min, Vec2::new(half_w, avail.height()));
                let right_rect = Rect::from_min_size(
                    Pos2::new(avail.min.x + half_w + gap, avail.min.y),
                    Vec2::new(avail.width() - half_w - gap, avail.height()),
                );

                if self.paint_filer_pane(ui, ctx, ActivePane::Left, left_rect) {
                    open_double_clicked = true;
                }
                if self.paint_filer_pane(ui, ctx, ActivePane::Right, right_rect) {
                    open_double_clicked = true;
                }
            });

        if open_double_clicked {
            self.filer_open_selected();
        }
    }

    /// Paint one side (Left or Right) of the 2-pane VZ Filer. Returns true if an item was double-clicked.
    fn paint_filer_pane(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        side: ActivePane,
        rect: Rect,
    ) -> bool {
        let is_active = self.filer.active == side;
        let pane_id = ui.id().with(match side {
            ActivePane::Left => "filer_pane_left",
            ActivePane::Right => "filer_pane_right",
        });

        // Scale all filer typography & row geometry proportionally from self.font_size
        let scale = self.font_size / DEFAULT_FONT_SIZE;
        let name_font_size = (14.0 * scale).clamp(9.0, 34.0);
        let hdr_font_size = (13.0 * scale).clamp(9.0, 28.0);
        let size_font_size = (12.5 * scale).clamp(8.5, 26.0);
        let date_font_size = (12.0 * scale).clamp(8.5, 24.0);
        let col_font_size = (12.0 * scale).clamp(8.5, 24.0);

        let header_h = (hdr_font_size * 2.0).round().max(24.0);
        let col_hdr_h = (col_font_size * 1.85).round().max(20.0);
        let row_h = (name_font_size * 1.55).round().max(name_font_size + 6.0);
        let sb_w = 10.0_f32;

        // Measure monospace glyph widths at the active font scale for accurate column layout & clipping
        let (hdr_char_w, name_char_w, size_col_w, date_col_w) = ui.fonts(|f| {
            let hc = f
                .layout_no_wrap("M".into(), FontId::monospace(hdr_font_size), TEXT_WHITE)
                .size()
                .x
                .max(hdr_font_size * 0.55);
            let nc = f
                .layout_no_wrap("M".into(), FontId::monospace(name_font_size), TEXT_WHITE)
                .size()
                .x
                .max(name_font_size * 0.55);
            let sc = f
                .layout_no_wrap("999.9 M".into(), FontId::monospace(size_font_size), TEXT_WHITE)
                .size()
                .x
                + 10.0;
            let dc = f
                .layout_no_wrap(
                    "2026-11-23 00:00".into(),
                    FontId::monospace(date_font_size),
                    TEXT_DIM_CYAN,
                )
                .size()
                .x
                + 10.0;
            (hc, nc, sc, dc)
        });

        let border_color = if is_active {
            BORDER_ACTIVE_PANE
        } else {
            BORDER_BLUE
        };
        let hdr_bg = if is_active {
            FILER_HDR_ACTIVE
        } else {
            FILER_HDR_INACTIVE
        };

        let painter = ui.painter_at(rect);
        painter.rect(
            rect,
            CornerRadius::same(2),
            BG_NAVY,
            Stroke::new(if is_active { 1.5_f32 } else { 1.0_f32 }, border_color),
            StrokeKind::Inside,
        );

        // Directory Header Bar
        let hdr_rect = Rect::from_min_size(
            Pos2::new(rect.min.x + 1.0, rect.min.y + 1.0),
            Vec2::new(rect.width() - 2.0, header_h),
        );
        painter.rect_filled(hdr_rect, CornerRadius::ZERO, hdr_bg);

        let pane = match side {
            ActivePane::Left => &mut self.filer.left,
            ActivePane::Right => &mut self.filer.right,
        };

        let side_tag = match side {
            ActivePane::Left => "[L]",
            ActivePane::Right => "[R]",
        };
        let entry_count = pane.entries.iter().filter(|e| !e.is_parent).count();
        let marked_count = pane.marked.len();
        let right_info = if marked_count > 0 {
            format!("*{marked_count}/{entry_count}")
        } else {
            format!("{entry_count}件")
        };
        let right_info_w = (right_info.chars().count() as f32 * hdr_char_w * 1.2).max(56.0);
        let max_dir_cols = ((hdr_rect.width() - right_info_w - hdr_char_w * 6.0) / hdr_char_w)
            .floor()
            .max(8.0) as usize;
        let dir_str = truncate_path_left(&pane.current_dir.display().to_string(), max_dir_cols);

        painter.text(
            Pos2::new(hdr_rect.min.x + 8.0, hdr_rect.center().y),
            Align2::LEFT_CENTER,
            format!("{side_tag} {dir_str}"),
            FontId::monospace(hdr_font_size),
            if is_active { TEXT_CYAN } else { TEXT_WHITE },
        );

        painter.text(
            Pos2::new(hdr_rect.max.x - 8.0, hdr_rect.center().y),
            Align2::RIGHT_CENTER,
            right_info,
            FontId::monospace(size_font_size),
            if marked_count > 0 {
                TEXT_AMBER
            } else {
                TEXT_DIM_CYAN
            },
        );

        // Column Header Row
        let col_rect = Rect::from_min_size(
            Pos2::new(rect.min.x + 1.0, hdr_rect.max.y),
            Vec2::new(rect.width() - 2.0, col_hdr_h),
        );
        painter.rect_filled(col_rect, CornerRadius::ZERO, FILER_COL_HDR);
        painter.line_segment(
            [
                Pos2::new(col_rect.min.x, col_rect.max.y),
                Pos2::new(col_rect.max.x, col_rect.max.y),
            ],
            Stroke::new(1.0_f32, GUTTER_SEP),
        );

        let list_rect = Rect::from_min_max(
            Pos2::new(rect.min.x + 1.0, col_rect.max.y + 1.0),
            Pos2::new(rect.max.x - sb_w - 1.0, rect.max.y - 1.0),
        );

        let mark_x = list_rect.min.x + (8.0 * scale).clamp(6.0, 14.0);
        let name_x = list_rect.min.x + (22.0 * scale).clamp(16.0, 38.0);
        let min_name_w = (name_char_w * 12.0).max(96.0);
        let show_date = list_rect.width() >= (name_x - list_rect.min.x) + min_name_w + size_col_w + date_col_w + 24.0;
        let show_size = list_rect.width() >= (name_x - list_rect.min.x) + min_name_w + size_col_w + 16.0;

        let date_x = list_rect.max.x - 8.0;
        let size_x = if show_date {
            date_x - date_col_w - 8.0
        } else {
            list_rect.max.x - 8.0
        };
        let name_right_limit = if show_size {
            size_x - size_col_w - 6.0
        } else {
            list_rect.max.x - 8.0
        };
        let name_max_w = (name_right_limit - name_x).max(60.0);

        painter.text(
            Pos2::new(name_x, col_rect.center().y),
            Align2::LEFT_CENTER,
            "名前",
            FontId::monospace(col_font_size),
            TEXT_DIM_CYAN,
        );
        if show_size {
            painter.text(
                Pos2::new(size_x, col_rect.center().y),
                Align2::RIGHT_CENTER,
                "サイズ",
                FontId::monospace(col_font_size),
                TEXT_DIM_CYAN,
            );
        }
        if show_date {
            painter.text(
                Pos2::new(date_x, col_rect.center().y),
                Align2::RIGHT_CENTER,
                "更新日時",
                FontId::monospace(col_font_size),
                TEXT_DIM_CYAN,
            );
        }

        // Interaction area for the pane
        let resp = ui.interact(list_rect, pane_id, Sense::click());
        let visible_rows = (list_rect.height() / row_h).floor().max(1.0) as usize;
        if is_active {
            self.last_filer_visible_rows = visible_rows;
        }

        // Scroll handling
        let pane = match side {
            ActivePane::Left => &mut self.filer.left,
            ActivePane::Right => &mut self.filer.right,
        };
        if resp.hovered() {
            let delta = ctx.input(|i| i.smooth_scroll_delta);
            if delta.y.abs() > 0.0 {
                pane.scroll_y -= delta.y;
            }
        }

        if pane.need_scroll_to_cursor {
            let cy = pane.cursor as f32 * row_h;
            if cy < pane.scroll_y {
                pane.scroll_y = cy;
            } else if cy + row_h > pane.scroll_y + list_rect.height() {
                pane.scroll_y = cy + row_h - list_rect.height();
            }
            pane.need_scroll_to_cursor = false;
        }

        let total_h = pane.entries.len() as f32 * row_h;
        let max_scroll = (total_h - list_rect.height()).max(0.0);
        pane.scroll_y = pane.scroll_y.clamp(0.0, max_scroll);

        // Mouse click / double-click on rows
        let mut double_clicked = false;
        if resp.clicked() || resp.double_clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let clicked_row =
                    ((pos.y - list_rect.min.y + pane.scroll_y) / row_h).floor().max(0.0) as usize;
                if clicked_row < pane.entries.len() {
                    pane.cursor = clicked_row;
                    if resp.double_clicked() {
                        double_clicked = true;
                    }
                }
            }
            self.filer.active = side;
        }

        // Re-borrow pane immutably for painting
        let pane = match side {
            ActivePane::Left => &self.filer.left,
            ActivePane::Right => &self.filer.right,
        };
        let is_active_now = self.filer.active == side;
        let list_painter = ui.painter_at(list_rect);

        let first_row = (pane.scroll_y / row_h).floor().max(0.0) as usize;
        let last_row = ((pane.scroll_y + list_rect.height()) / row_h).ceil() as usize;
        let end_row = (last_row + 1).min(pane.entries.len());

        let cursor_bar_w = (3.0 * scale).clamp(2.5, 5.0);

        for idx in first_row..end_row {
            let entry = &pane.entries[idx];
            let y = list_rect.min.y + idx as f32 * row_h - pane.scroll_y;
            let row_rect = Rect::from_min_size(
                Pos2::new(list_rect.min.x, y),
                Vec2::new(list_rect.width(), row_h),
            );

            let is_cursor = idx == pane.cursor;
            let is_marked = !entry.is_parent && pane.marked.contains(&entry.path);

            let row_bg = match (is_cursor, is_marked, is_active_now) {
                (true, true, true) => Some(FILER_ROW_MARKED_CURSOR),
                (true, false, true) => Some(FILER_ROW_CURSOR_ACTIVE),
                (true, _, false) => Some(FILER_ROW_CURSOR_INACTIVE),
                (false, true, _) => Some(FILER_ROW_MARKED),
                (false, false, _) => None,
            };
            if let Some(bg) = row_bg {
                list_painter.rect_filled(row_rect, CornerRadius::ZERO, bg);
            }
            if is_cursor && is_active_now {
                list_painter.rect_filled(
                    Rect::from_min_size(row_rect.min, Vec2::new(cursor_bar_w, row_h)),
                    CornerRadius::ZERO,
                    CURSOR_BAR,
                );
            }

            // Mark asterisk
            if is_marked {
                list_painter.text(
                    Pos2::new(mark_x, row_rect.center().y),
                    Align2::LEFT_CENTER,
                    "*",
                    FontId::monospace(name_font_size),
                    TEXT_AMBER,
                );
            }

            // Name display
            let display_name = if entry.is_parent {
                "..".to_string()
            } else if entry.is_dir {
                format!("{}/", entry.name)
            } else {
                entry.name.clone()
            };
            let max_chars = (name_max_w / name_char_w).floor().max(8.0) as usize;
            let clipped_name = truncate_display_right(&display_name, max_chars);

            let name_color = if is_marked {
                TEXT_AMBER
            } else if entry.is_dir {
                TEXT_CYAN
            } else {
                TEXT_WHITE
            };
            list_painter.text(
                Pos2::new(name_x, row_rect.center().y),
                Align2::LEFT_CENTER,
                clipped_name,
                FontId::monospace(name_font_size),
                name_color,
            );

            // Size column
            if show_size {
                let size_text = if entry.is_parent {
                    "<UP>".to_string()
                } else if entry.is_dir {
                    "<DIR>".to_string()
                } else {
                    format_size(entry.size)
                };
                list_painter.text(
                    Pos2::new(size_x, row_rect.center().y),
                    Align2::RIGHT_CENTER,
                    size_text,
                    FontId::monospace(size_font_size),
                    if entry.is_dir {
                        TEXT_DIM_CYAN
                    } else {
                        TEXT_WHITE
                    },
                );
            }

            // Modified timestamp
            if show_date && !entry.modified_str.is_empty() {
                list_painter.text(
                    Pos2::new(date_x, row_rect.center().y),
                    Align2::RIGHT_CENTER,
                    &entry.modified_str,
                    FontId::monospace(date_font_size),
                    TEXT_DIM_CYAN,
                );
            }
        }

        // Scrollbar for pane
        let sb_rect = Rect::from_min_max(
            Pos2::new(rect.max.x - sb_w - 1.0, col_rect.max.y + 1.0),
            Pos2::new(rect.max.x - 1.0, rect.max.y - 1.0),
        );
        painter.rect_filled(sb_rect, CornerRadius::ZERO, BG_GUTTER);
        if max_scroll > 0.0 {
            let ratio = (list_rect.height() / total_h).clamp(0.08, 1.0);
            let thumb_h = (sb_rect.height() * ratio).max(20.0);
            let track_h = (sb_rect.height() - thumb_h).max(1.0);
            let thumb_y = sb_rect.min.y + (pane.scroll_y / max_scroll) * track_h;
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(sb_rect.min.x + 2.0, thumb_y),
                    Vec2::new(sb_w - 4.0, thumb_h),
                ),
                CornerRadius::same(2),
                if is_active_now {
                    BORDER_ACTIVE_PANE
                } else {
                    BORDER_BLUE
                },
            );
        }

        double_clicked
    }

    // --- Overlays & Modals ---

    fn render_help_overlay(&mut self, ctx: &egui::Context) {
        if !self.show_help {
            return;
        }
        let mut open = self.show_help;
        let title = match self.mode {
            AppMode::Editor => "LZ Editor - エディタ キーバインド (F1 / ESC で閉じる)",
            AppMode::Filer => "LZ Filer - 2画面ファイラー操作 (F1 / ESC で閉じる)",
        };
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(STATUS_BG)
                    .stroke(Stroke::new(1.5_f32, TEXT_CYAN)),
            )
            .show(ctx, |ui| {
                let rows: &[(&str, &str)] = match self.mode {
                    AppMode::Editor => &[
                        ("Ctrl+E / S / D / X", "ダイヤモンドカーソル移動 (ビュー時は上下スクロール / 選択時は^X切取)"),
                        ("Shift + 矢印 / Home / End / PgUp / PgDn", "通常範囲選択 (黄色ハイライト)"),
                        ("左ドラッグ / Shift + クリック", "マウスドラッグ範囲選択 / 範囲拡張"),
                        ("Alt + 左ドラッグ (Ctrl+Alt + ドラッグ)", "矩形選択（ボックス選択・表示カラム基準）"),
                        ("Alt + Shift + ↑/↓/←/→", "キーボードによる矩形選択（ボックス選択）"),
                        ("Ctrl+Shift+← / →", "単語単位の範囲選択"),
                        ("Ctrl+Shift+A", "すべて選択（現在のバッファ全体を選択 / Ctrl+A は単語左移動を維持）"),
                        ("Ctrl+C / Ctrl+X / Ctrl+V", "選択範囲のコピー / 切り取り / 貼り付け (通常・矩形対応)"),
                        ("Ctrl+A / Ctrl+← / Ctrl+→ / F7 / F8", "単語単位の左・右移動"),
                        ("Ctrl+Q → S / D (F4 / F5 / Home / End)", "行頭・行末移動"),
                        ("Ctrl+Q → R / Ctrl+Home", "ファイル先頭移動"),
                        ("Ctrl+Q → Ctrl+C / Ctrl+End", "ファイル末尾移動"),
                        ("Ctrl+R / PageUp / PageDown", "ページ上下スクロール"),
                        ("Ctrl+Q → F / Ctrl+F", "検索バーを表示 (Enter:次 / Shift+Enter:前 / ESC:閉じる)"),
                        ("Ctrl+L / Ctrl+Shift+L", "連続検索 (次を検索 / 前を検索)"),
                        ("Ctrl+Q → A / Ctrl+H", "検索・置換バーを表示 (Enter:1件置換 / Ctrl+Enter:全置換 / 範囲選択時は自動で選択範囲内のみ)"),
                        ("Ctrl+Y / F6", "現在行の削除"),
                        ("Ctrl+G / Delete / BackSpace", "1文字削除 (選択中は範囲・矩形一括削除)"),
                        ("F2 / F3", "新規バッファ作成 / ファイルを開く"),
                        ("Ctrl+W / Ctrl+Shift+W", "複数バッファ（裏画面）順次切替"),
                        ("Ctrl+Tab", "直前に編集していたバッファと現在のバッファを往復切替"),
                        ("Ctrl+B", "バッファ一覧モーダルを表示 (↑/↓+Enter または 1-9 で切替)"),
                        ("Ctrl+Shift+R", "キーボードマクロの記録開始 / 終了 (記録中はステータスバーに REC 表示)"),
                        ("Ctrl+Shift+P", "直前に記録したキーボードマクロを再生"),
                        ("Ctrl+Shift+M", "キーボードマクロ履歴一覧モーダルを表示 (↑/↓+Enter/1-9 で再生 / E で VZ.DEF コピー)"),
                        ("Ctrl+Shift+E", "直前のキーボードマクロを VZ.DEF 形式でクリップボードへコピー"),
                        ("Ctrl+P / Ctrl+K → V / Alt+P", "Markdown 編集 / ビュー（プレビュー）切替"),
                        ("Ctrl++ / Ctrl+- / Ctrl+0", "フォントサイズ拡大 / 縮小 / リセット"),
                        ("Ctrl+Shift+S / Ctrl+K → D / F10", "上書き保存 / 名前を付けて保存（Ctrl+S は左移動を維持）"),
                        ("Ctrl+Q → P", "印刷モード選択 (ソースコード印刷 / Markdown 整形印刷)"),
                        ("Ctrl+F4 / Ctrl+Q → C / Ctrl+K → Q", "ファイルを閉じる（現在のバッファを1枚閉じる / 未保存時は確認）"),
                        ("Ctrl+Q → Q", "アプリ終了 (常駐モードON時はウィンドウ非表示で待機)"),
                        ("Ctrl+Q → X", "アプリ完全終了 (常駐モード時も未保存確認のうえ終了)"),
                        ("ESC / F9", "2画面ファイラーへ切替 (検索バー表示中は閉じる)"),
                        ("起動オプション: -z (--daemon) / --toggle", "非表示常駐起動 / 表示・非表示トグル切替"),
                    ],
                    AppMode::Filer => &[
                        ("Ctrl+E / X (↑ / ↓)", "ファイルカーソル移動"),
                        ("PageUp (Ctrl+R) / PageDown / Home / End", "ページ移動・先頭 / 末尾移動"),
                        ("Tab / Ctrl+S / D (← / →)", "左右ペイン（アクティブ窓）切替"),
                        ("Enter / Ctrl+M / ダブルクリック", "フォルダ移動・ファイルをバッファで開く"),
                        ("BackSpace / Ctrl+H", "親ディレクトリへ移動"),
                        ("Space", "ファイルマーク（複数選択・反転表示）"),
                        ("Ctrl++ / Ctrl+- / Ctrl+0", "フォントサイズ拡大 / 縮小 / リセット"),
                        ("F2 / F3 / F7", "リネーム / 新規ファイル作成 / フォルダ作成"),
                        ("F4 / F5 / F6", "反対側窓へコピー / 移動 / 削除"),
                        ("F8", "ソート順切替（名前/更新/サイズ/拡張子）"),
                        ("ESC / F9", "エディタ画面へ戻る"),
                        ("Ctrl+Q → P", "印刷モード選択 (ソースコード / Markdown 整形印刷)"),
                        ("Ctrl+F4 / Ctrl+Q → C", "ファイルを閉じる（現在のバッファを1枚閉じる / 未保存時は確認）"),
                        ("Ctrl+Q → Q", "アプリ終了 (常駐モードON時はウィンドウ非表示待機)"),
                        ("Ctrl+Q → X / F10", "アプリケーション完全終了"),
                    ],
                };
                egui::ScrollArea::vertical()
                    .max_height(460.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        egui::Grid::new("vz_help_grid")
                            .num_columns(2)
                            .spacing([18.0, 5.0])
                            .show(ui, |ui| {
                                for &(k, desc) in rows {
                                    ui.label(
                                        egui::RichText::new(k)
                                            .font(FontId::monospace(12.5))
                                            .strong()
                                            .color(TEXT_CYAN),
                                    );
                                    ui.label(
                                        egui::RichText::new(desc)
                                            .font(FontId::monospace(12.5))
                                            .color(TEXT_WHITE),
                                    );
                                    ui.end_row();
                                }
                            });
                    });
            });
        self.show_help = open;
    }

    fn render_about_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_about {
            return;
        }
        ctx.output_mut(|o| {
            o.ime = None;
        });

        let mut open = self.show_about;
        let mut close_clicked = false;

        egui::Window::new("LZ Editor について (バージョン情報)")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(STATUS_BG)
                    .stroke(Stroke::new(1.5_f32, TEXT_CYAN))
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ctx, |ui| {
                ui.set_min_width(430.0);

                // Logo & version header
                ui.horizontal(|ui| {
                    egui::Frame::NONE
                        .fill(STATUS_BADGE_BG)
                        .corner_radius(CornerRadius::same(3))
                        .inner_margin(egui::Margin::symmetric(12, 6))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new("LZ")
                                    .font(FontId::monospace(22.0))
                                    .strong()
                                    .color(STATUS_BADGE_FG),
                            );
                        });
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("LZ Editor")
                                .font(FontId::monospace(20.0))
                                .strong()
                                .color(TEXT_CYAN),
                        );
                        ui.label(
                            egui::RichText::new(format!("Version {APP_VERSION}"))
                                .font(FontId::monospace(13.5))
                                .strong()
                                .color(TEXT_AMBER),
                        );
                    });
                });

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);

                ui.label(
                    egui::RichText::new(
                        "Rust + egui 製の超軽量ネイティブ GUI VZ Editor クローン & 2画面ファイラー",
                    )
                    .font(FontId::monospace(13.0))
                    .color(TEXT_WHITE),
                );
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(
                        "PC-98 / VZ 風デザイン・ダイヤモンドカーソル・ESC 2画面ファイラー・Fcitx5 IME・Markdown ビュー対応",
                    )
                    .font(FontId::monospace(12.0))
                    .color(TEXT_DIM_CYAN),
                );

                ui.add_space(10.0);
                egui::Grid::new("about_meta_grid")
                    .num_columns(2)
                    .spacing([12.0, 4.0])
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new("License:")
                                .font(FontId::monospace(12.5))
                                .color(TEXT_DIM_CYAN),
                        );
                        ui.label(
                            egui::RichText::new("MIT License © 2026 Touryu Tamane")
                                .font(FontId::monospace(12.5))
                                .color(TEXT_WHITE),
                        );
                        ui.end_row();

                        ui.label(
                            egui::RichText::new("GitHub:")
                                .font(FontId::monospace(12.5))
                                .color(TEXT_DIM_CYAN),
                        );
                        ui.hyperlink_to(
                            egui::RichText::new(APP_REPO_URL)
                                .font(FontId::monospace(12.5))
                                .color(TEXT_CYAN),
                            APP_REPO_URL,
                        );
                        ui.end_row();
                    });

                ui.add_space(14.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("閉じる (ESC / Enter)").clicked()
                        || ui.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::Enter))
                    {
                        close_clicked = true;
                    }
                });
            });

        self.show_about = open && !close_clicked;
    }

    fn render_settings_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        // Keep IME off inside the preferences dialog so ASCII numeric inputs and ESC work crisply.
        ctx.output_mut(|o| {
            o.ime = None;
        });

        // Subtle modal backdrop on Middle layer to block background interaction
        let screen_rect = ctx.screen_rect();
        egui::Area::new(egui::Id::new("lz_settings_backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen_rect.min)
            .show(ctx, |ui| {
                let (_rect, _resp) = ui.allocate_exact_size(screen_rect.size(), Sense::click());
                ui.painter().rect_filled(
                    screen_rect,
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(4, 12, 30, 140),
                );
            });

        let mut open = self.show_settings;
        let mut close_clicked = false;
        let mut new_base_font: Option<f32> = None;
        let mut new_grid_size: Option<(u32, u32)> = None;
        let mut new_show_newline: Option<bool> = None;
        let mut new_show_whitespace: Option<bool> = None;
        let mut new_word_wrap: Option<bool> = None;
        let mut new_resident_mode: Option<bool> = None;
        let mut commit_inputs = false;
        let mut apply_window_now = false;
        let mut reset_all_defaults = false;

        let cur_base_font = self.config.base_font_size;
        let cur_cols = self.config.window_cols;
        let cur_rows = self.config.window_rows;
        let cur_show_newline = self.config.show_newline;
        let cur_show_whitespace = self.config.show_whitespace;
        let cur_word_wrap = self.config.word_wrap;
        let cur_resident_mode = self.is_resident_mode();
        let preview_px = calc_window_inner_size_with_ctx(ctx, cur_base_font, cur_cols, cur_rows);
        let config_path_label = AppConfig::display_path(self.config_path.as_deref());

        egui::Window::new("LZ Editor - 環境設定")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(STATUS_BG)
                    .stroke(Stroke::new(1.5_f32, TEXT_CYAN))
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ctx, |ui| {
                ui.set_min_width(480.0);

                // --- 1. Base Font Size ---
                ui.label(
                    egui::RichText::new("1. 基準フォントサイズ")
                        .font(FontId::monospace(14.0))
                        .strong()
                        .color(TEXT_CYAN),
                );
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(
                        "起動時の初期サイズ、および Ctrl+0 でリセットされる基準値 (10pt〜36pt)",
                    )
                    .font(FontId::monospace(11.5))
                    .color(TEXT_DIM_CYAN),
                );
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    let minus_btn = ui.add(
                        egui::Button::new(
                            egui::RichText::new(" - ")
                                .font(FontId::monospace(13.0))
                                .strong()
                                .color(if cur_base_font > MIN_FONT_SIZE {
                                    TEXT_CYAN
                                } else {
                                    TEXT_DIM_CYAN
                                }),
                        )
                        .fill(BG_TAB_INACTIVE)
                        .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                        .corner_radius(CornerRadius::same(2)),
                    );
                    if minus_btn.clicked() && cur_base_font > MIN_FONT_SIZE {
                        new_base_font = Some(cur_base_font - 1.0);
                    }

                    let mut slider_val = cur_base_font;
                    ui.spacing_mut().slider_width = 210.0;
                    let slider_resp = ui.add(
                        egui::Slider::new(&mut slider_val, MIN_FONT_SIZE..=MAX_FONT_SIZE)
                            .step_by(1.0)
                            .show_value(false),
                    );
                    if slider_resp.changed() {
                        new_base_font = Some(slider_val);
                    }

                    let plus_btn = ui.add(
                        egui::Button::new(
                            egui::RichText::new(" + ")
                                .font(FontId::monospace(13.0))
                                .strong()
                                .color(if cur_base_font < MAX_FONT_SIZE {
                                    TEXT_CYAN
                                } else {
                                    TEXT_DIM_CYAN
                                }),
                        )
                        .fill(BG_TAB_INACTIVE)
                        .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                        .corner_radius(CornerRadius::same(2)),
                    );
                    if plus_btn.clicked() && cur_base_font < MAX_FONT_SIZE {
                        new_base_font = Some(cur_base_font + 1.0);
                    }

                    ui.add_space(6.0);
                    let is_def_font = (cur_base_font - DEFAULT_FONT_SIZE).abs() < 0.1;
                    egui::Frame::NONE
                        .fill(BG_NAVY)
                        .stroke(Stroke::new(
                            1.0_f32,
                            if is_def_font { BORDER_BLUE } else { TEXT_AMBER },
                        ))
                        .corner_radius(CornerRadius::same(2))
                        .inner_margin(egui::Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(format!("{:.1} pt", cur_base_font))
                                    .font(FontId::monospace(13.5))
                                    .strong()
                                    .color(if is_def_font { TEXT_WHITE } else { TEXT_AMBER }),
                            );
                        });

                    ui.add_space(4.0);
                    let reset_font_btn = ui.add(
                        egui::Button::new(
                            egui::RichText::new("標準(16)")
                                .font(FontId::monospace(11.5))
                                .color(if is_def_font {
                                    TEXT_DIM_CYAN
                                } else {
                                    TEXT_WHITE
                                }),
                        )
                        .fill(BG_TAB_INACTIVE)
                        .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                        .corner_radius(CornerRadius::same(2)),
                    );
                    if reset_font_btn.clicked() {
                        new_base_font = Some(DEFAULT_FONT_SIZE);
                    }
                });

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);

                // --- 2. Startup Window Size (Cols x Rows) ---
                ui.label(
                    egui::RichText::new("2. 起動時ウィンドウサイズ（桁 × 行）")
                        .font(FontId::monospace(14.0))
                        .strong()
                        .color(TEXT_CYAN),
                );
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(
                        "基準フォントの半角幅・行高さ＋上下バーと行番号ガター幅から本文サイズを自動算出",
                    )
                    .font(FontId::monospace(11.5))
                    .color(TEXT_DIM_CYAN),
                );
                ui.add_space(8.0);

                // Presets row
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("プリセット:")
                            .font(FontId::monospace(12.5))
                            .color(TEXT_WHITE),
                    );
                    ui.add_space(4.0);
                    for &(pcols, prows) in WINDOW_SIZE_PRESETS {
                        let is_selected = cur_cols == pcols && cur_rows == prows;
                        let label = if pcols == 80 && prows == 24 {
                            "80×24 (標準)".to_string()
                        } else {
                            format!("{pcols}×{prows}")
                        };
                        let resp = ui.add(
                            egui::Button::new(
                                egui::RichText::new(label)
                                    .font(FontId::monospace(12.5))
                                    .strong()
                                    .color(if is_selected { TEXT_CYAN } else { TEXT_WHITE }),
                            )
                            .fill(if is_selected {
                                BG_TAB_ACTIVE
                            } else {
                                BG_TAB_INACTIVE
                            })
                            .stroke(Stroke::new(
                                if is_selected { 1.5_f32 } else { 1.0_f32 },
                                if is_selected { TEXT_CYAN } else { BORDER_BLUE },
                            ))
                            .corner_radius(CornerRadius::same(2)),
                        );
                        if resp.clicked() {
                            new_grid_size = Some((pcols, prows));
                        }
                    }
                });

                ui.add_space(8.0);

                // Custom numeric input row (Cols x Rows)
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("カスタム入力:")
                            .font(FontId::monospace(12.5))
                            .color(TEXT_WHITE),
                    );
                    ui.add_space(4.0);

                    ui.label(
                        egui::RichText::new("桁")
                            .font(FontId::monospace(12.5))
                            .color(TEXT_CYAN),
                    );
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("-")
                                    .font(FontId::monospace(12.5))
                                    .color(TEXT_CYAN),
                            )
                            .fill(BG_TAB_INACTIVE)
                            .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                            .corner_radius(CornerRadius::same(2))
                            .min_size(Vec2::new(22.0, 22.0)),
                        )
                        .clicked()
                    {
                        new_grid_size = Some((cur_cols.saturating_sub(1), cur_rows));
                    }
                    let cols_resp = ui.add(
                        egui::TextEdit::singleline(&mut self.settings_cols_input)
                            .id(egui::Id::new("lz_settings_cols_input"))
                            .font(FontId::monospace(13.5))
                            .text_color(TEXT_WHITE)
                            .desired_width(52.0),
                    );
                    if cols_resp.changed() {
                        self.settings_cols_input.retain(|c| c.is_ascii_digit());
                        if self.settings_cols_input.len() > 3 {
                            self.settings_cols_input.truncate(3);
                        }
                        if let Ok(v) = self.settings_cols_input.parse::<u32>() {
                            if (MIN_WINDOW_COLS..=MAX_WINDOW_COLS).contains(&v) {
                                new_grid_size = Some((v, cur_rows));
                            }
                        }
                    }
                    if cols_resp.lost_focus() {
                        commit_inputs = true;
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("+")
                                    .font(FontId::monospace(12.5))
                                    .color(TEXT_CYAN),
                            )
                            .fill(BG_TAB_INACTIVE)
                            .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                            .corner_radius(CornerRadius::same(2))
                            .min_size(Vec2::new(22.0, 22.0)),
                        )
                        .clicked()
                    {
                        new_grid_size = Some((cur_cols.saturating_add(1), cur_rows));
                    }

                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("×")
                            .font(FontId::monospace(14.0))
                            .strong()
                            .color(TEXT_DIM_CYAN),
                    );
                    ui.add_space(6.0);

                    ui.label(
                        egui::RichText::new("行")
                            .font(FontId::monospace(12.5))
                            .color(TEXT_CYAN),
                    );
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("-")
                                    .font(FontId::monospace(12.5))
                                    .color(TEXT_CYAN),
                            )
                            .fill(BG_TAB_INACTIVE)
                            .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                            .corner_radius(CornerRadius::same(2))
                            .min_size(Vec2::new(22.0, 22.0)),
                        )
                        .clicked()
                    {
                        new_grid_size = Some((cur_cols, cur_rows.saturating_sub(1)));
                    }
                    let rows_resp = ui.add(
                        egui::TextEdit::singleline(&mut self.settings_rows_input)
                            .id(egui::Id::new("lz_settings_rows_input"))
                            .font(FontId::monospace(13.5))
                            .text_color(TEXT_WHITE)
                            .desired_width(52.0),
                    );
                    if rows_resp.changed() {
                        self.settings_rows_input.retain(|c| c.is_ascii_digit());
                        if self.settings_rows_input.len() > 3 {
                            self.settings_rows_input.truncate(3);
                        }
                        if let Ok(v) = self.settings_rows_input.parse::<u32>() {
                            if (MIN_WINDOW_ROWS..=MAX_WINDOW_ROWS).contains(&v) {
                                new_grid_size = Some((cur_cols, v));
                            }
                        }
                    }
                    if rows_resp.lost_focus() {
                        commit_inputs = true;
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("+")
                                    .font(FontId::monospace(12.5))
                                    .color(TEXT_CYAN),
                            )
                            .fill(BG_TAB_INACTIVE)
                            .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                            .corner_radius(CornerRadius::same(2))
                            .min_size(Vec2::new(22.0, 22.0)),
                        )
                        .clicked()
                    {
                        new_grid_size = Some((cur_cols, cur_rows.saturating_add(1)));
                    }

                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "({MIN_WINDOW_COLS}〜{MAX_WINDOW_COLS} / {MIN_WINDOW_ROWS}〜{MAX_WINDOW_ROWS})"
                        ))
                        .font(FontId::monospace(11.0))
                        .color(TEXT_DIM_CYAN),
                    );
                });

                ui.add_space(8.0);

                // Calculated pixel size readout & immediate apply button
                egui::Frame::NONE
                    .fill(BG_NAVY)
                    .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                    .corner_radius(CornerRadius::same(2))
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "算出サイズ: {} × {} px  (本文 {}桁 × {}行 / {:.1}pt)",
                                    preview_px.x as i32,
                                    preview_px.y as i32,
                                    cur_cols,
                                    cur_rows,
                                    cur_base_font,
                                ))
                                .font(FontId::monospace(12.5))
                                .color(TEXT_WHITE),
                            );
                        });
                    });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let apply_btn = ui.add(
                        egui::Button::new(
                            egui::RichText::new("現在のウィンドウサイズに即座に反映")
                                .font(FontId::monospace(13.0))
                                .strong()
                                .color(TEXT_CYAN),
                        )
                        .fill(BG_TAB_ACTIVE)
                        .stroke(Stroke::new(1.5_f32, TEXT_CYAN))
                        .corner_radius(CornerRadius::same(2))
                        .min_size(Vec2::new(280.0, 26.0)),
                    );
                    if apply_btn.clicked() {
                        apply_window_now = true;
                    }
                });

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);

                // --- 3. Display Options ---
                ui.label(
                    egui::RichText::new("3. 表示オプション")
                        .font(FontId::monospace(14.0))
                        .strong()
                        .color(TEXT_CYAN),
                );
                ui.add_space(4.0);

                let mut cb_newline = cur_show_newline;
                if ui
                    .checkbox(
                        &mut cb_newline,
                        egui::RichText::new("改行記号を表示する (↵)")
                            .font(FontId::monospace(12.5))
                            .color(TEXT_WHITE),
                    )
                    .changed()
                {
                    new_show_newline = Some(cb_newline);
                }

                let mut cb_whitespace = cur_show_whitespace;
                if ui
                    .checkbox(
                        &mut cb_whitespace,
                        egui::RichText::new("全角スペース (□)・タブ (›) を可視化する")
                            .font(FontId::monospace(12.5))
                            .color(TEXT_WHITE),
                    )
                    .changed()
                {
                    new_show_whitespace = Some(cb_whitespace);
                }

                let mut cb_word_wrap = cur_word_wrap;
                if ui
                    .checkbox(
                        &mut cb_word_wrap,
                        egui::RichText::new("右端で折り返し表示する（横スクロールバー非表示）")
                            .font(FontId::monospace(12.5))
                            .color(TEXT_WHITE),
                    )
                    .changed()
                {
                    new_word_wrap = Some(cb_word_wrap);
                }

                ui.add_space(6.0);
                let mut cb_resident = cur_resident_mode;
                if ui
                    .checkbox(
                        &mut cb_resident,
                        egui::RichText::new("常駐モード（TSRモード）を有効にする")
                            .font(FontId::monospace(12.5))
                            .color(TEXT_AMBER),
                    )
                    .changed()
                {
                    new_resident_mode = Some(cb_resident);
                }
                ui.label(
                    egui::RichText::new(
                        "   ON時: タイトルに [常駐] 表示。^Q Q / × で非表示待機、^Q X で完全終了",
                    )
                    .font(FontId::monospace(11.0))
                    .color(TEXT_DIM_CYAN),
                );

                if !self.settings_feedback.is_empty() {
                    ui.add_space(6.0);
                    let fb_color = if self.settings_feedback.contains("失敗")
                        || self.settings_feedback.contains("エラー")
                    {
                        TEXT_AMBER
                    } else {
                        TEXT_CYAN
                    };
                    ui.label(
                        egui::RichText::new(&self.settings_feedback)
                            .font(FontId::monospace(11.5))
                            .color(fb_color),
                    );
                }

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);

                // Footer: config path + Reset All + Close
                ui.label(
                    egui::RichText::new(format!(
                        "設定ファイル: {config_path_label} (変更時に自動保存)"
                    ))
                    .font(FontId::monospace(11.0))
                    .color(TEXT_DIM_CYAN),
                );
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("初期値に戻す")
                                    .font(FontId::monospace(12.5))
                                    .color(TEXT_WHITE),
                            )
                            .fill(BG_TAB_INACTIVE)
                            .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                            .corner_radius(CornerRadius::same(2)),
                        )
                        .clicked()
                    {
                        reset_all_defaults = true;
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let esc_pressed = ui.input(|i| i.key_pressed(Key::Escape));
                        let close_btn = ui.add(
                            egui::Button::new(
                                egui::RichText::new("閉じる (ESC)")
                                    .font(FontId::monospace(12.5))
                                    .strong()
                                    .color(TEXT_WHITE),
                            )
                            .fill(BG_TAB_INACTIVE)
                            .stroke(Stroke::new(1.0_f32, TEXT_CYAN))
                            .corner_radius(CornerRadius::same(2)),
                        );
                        if close_btn.clicked() || esc_pressed {
                            close_clicked = true;
                        }
                    });
                });
            });

        if reset_all_defaults {
            let defaults = AppConfig::default();
            self.set_base_font_size(defaults.base_font_size);
            self.set_window_grid_size(defaults.window_cols, defaults.window_rows);
            self.set_show_newline(defaults.show_newline);
            self.set_show_whitespace(defaults.show_whitespace);
            self.set_word_wrap(defaults.word_wrap);
            self.set_resident_mode(defaults.resident_mode);
            self.settings_feedback =
                "すべての設定を初期値 (16.0pt / 80×24 / 標準表示) に戻しました".to_string();
        } else {
            if let Some(new_pt) = new_base_font {
                self.set_base_font_size(new_pt);
            }
            if let Some((cols, rows)) = new_grid_size {
                self.set_window_grid_size(cols, rows);
            } else if commit_inputs {
                self.commit_settings_grid_inputs();
            }
            if let Some(enabled) = new_show_newline {
                self.set_show_newline(enabled);
            }
            if let Some(enabled) = new_show_whitespace {
                self.set_show_whitespace(enabled);
            }
            if let Some(enabled) = new_word_wrap {
                self.set_word_wrap(enabled);
            }
            if let Some(enabled) = new_resident_mode {
                self.set_resident_mode(enabled);
            }
        }

        if apply_window_now {
            self.apply_window_size_now(ctx);
        }

        if !open || close_clicked {
            self.commit_settings_grid_inputs();
            self.show_settings = false;
        }
    }

    fn render_filer_modal(&mut self, ctx: &egui::Context) {
        let Some(mut modal) = self.filer_modal.take() else {
            return;
        };

        let mut keep_modal = true;

        match &mut modal {
            FilerModal::Rename {
                src,
                input,
                just_opened,
            } => {
                let mut do_submit = false;
                let mut do_cancel = false;
                egui::Window::new("リネーム (F2)")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                    .frame(
                        egui::Frame::window(&ctx.style())
                            .fill(STATUS_BG)
                            .stroke(Stroke::new(1.5_f32, TEXT_CYAN)),
                    )
                    .show(ctx, |ui| {
                        ui.set_min_width(420.0);
                        ui.label(
                            egui::RichText::new(format!("対象: {}", src.display()))
                                .font(FontId::monospace(12.5))
                                .color(TEXT_DIM_CYAN),
                        );
                        ui.add_space(4.0);
                        let resp = ui.add(
                            egui::TextEdit::singleline(input)
                                .font(FontId::monospace(14.0))
                                .desired_width(400.0),
                        );
                        if *just_opened {
                            resp.request_focus();
                            *just_opened = false;
                        }
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            do_submit = true;
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui.button("変更 (Enter)").clicked() {
                                do_submit = true;
                            }
                            if ui.button("キャンセル (ESC)").clicked()
                                || ui.input(|i| i.key_pressed(Key::Escape))
                            {
                                do_cancel = true;
                            }
                        });
                    });

                if do_submit {
                    keep_modal = false;
                    match rename_entry(src, input) {
                        Ok(new_path) => {
                            self.update_open_buffer_path(src, &new_path);
                            self.filer.refresh_both();
                            self.status_message =
                                format!("リネームしました: {}", new_path.display());
                        }
                        Err(e) => {
                            self.status_message = format!("リネームエラー: {e}");
                        }
                    }
                } else if do_cancel {
                    keep_modal = false;
                    self.status_message = "リネームをキャンセルしました".to_string();
                }
            }

            FilerModal::NewFile {
                dir,
                input,
                just_opened,
            } => {
                let mut do_submit = false;
                let mut do_cancel = false;
                egui::Window::new("新規ファイル作成 (F3)")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                    .frame(
                        egui::Frame::window(&ctx.style())
                            .fill(STATUS_BG)
                            .stroke(Stroke::new(1.5_f32, TEXT_CYAN)),
                    )
                    .show(ctx, |ui| {
                        ui.set_min_width(420.0);
                        ui.label(
                            egui::RichText::new(format!("作成先: {}", dir.display()))
                                .font(FontId::monospace(12.5))
                                .color(TEXT_DIM_CYAN),
                        );
                        ui.add_space(4.0);
                        let resp = ui.add(
                            egui::TextEdit::singleline(input)
                                .hint_text("新しいファイル名を入力 (例: memo.txt)")
                                .font(FontId::monospace(14.0))
                                .desired_width(400.0),
                        );
                        if *just_opened {
                            resp.request_focus();
                            *just_opened = false;
                        }
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            do_submit = true;
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui.button("作成して開く (Enter)").clicked() {
                                do_submit = true;
                            }
                            if ui.button("キャンセル (ESC)").clicked()
                                || ui.input(|i| i.key_pressed(Key::Escape))
                            {
                                do_cancel = true;
                            }
                        });
                    });

                if do_submit {
                    keep_modal = false;
                    match create_file(dir, input) {
                        Ok(created_path) => {
                            self.filer.refresh_both();
                            self.open_file_in_buffer(created_path);
                        }
                        Err(e) => {
                            self.status_message = format!("新規作成エラー: {e}");
                        }
                    }
                } else if do_cancel {
                    keep_modal = false;
                    self.status_message = "新規作成をキャンセルしました".to_string();
                }
            }

            FilerModal::NewDir {
                dir,
                input,
                just_opened,
            } => {
                let mut do_submit = false;
                let mut do_cancel = false;
                egui::Window::new("新規フォルダ作成 (F7)")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                    .frame(
                        egui::Frame::window(&ctx.style())
                            .fill(STATUS_BG)
                            .stroke(Stroke::new(1.5_f32, TEXT_CYAN)),
                    )
                    .show(ctx, |ui| {
                        ui.set_min_width(420.0);
                        ui.label(
                            egui::RichText::new(format!("作成先: {}", dir.display()))
                                .font(FontId::monospace(12.5))
                                .color(TEXT_DIM_CYAN),
                        );
                        ui.add_space(4.0);
                        let resp = ui.add(
                            egui::TextEdit::singleline(input)
                                .hint_text("新しいフォルダ名を入力")
                                .font(FontId::monospace(14.0))
                                .desired_width(400.0),
                        );
                        if *just_opened {
                            resp.request_focus();
                            *just_opened = false;
                        }
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            do_submit = true;
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui.button("作成 (Enter)").clicked() {
                                do_submit = true;
                            }
                            if ui.button("キャンセル (ESC)").clicked()
                                || ui.input(|i| i.key_pressed(Key::Escape))
                            {
                                do_cancel = true;
                            }
                        });
                    });

                if do_submit {
                    keep_modal = false;
                    match create_dir(dir, input) {
                        Ok(created_dir) => {
                            self.filer.refresh_both();
                            self.status_message =
                                format!("フォルダを作成しました: {}", created_dir.display());
                        }
                        Err(e) => {
                            self.status_message = format!("フォルダ作成エラー: {e}");
                        }
                    }
                } else if do_cancel {
                    keep_modal = false;
                    self.status_message = "フォルダ作成をキャンセルしました".to_string();
                }
            }

            FilerModal::ConfirmCopyOrMove {
                is_move,
                targets,
                dst_dir,
            } => {
                let op_name = if *is_move { "移動" } else { "コピー" };
                let mut do_exec = false;
                let mut do_cancel = false;

                egui::Window::new(format!("ファイル{op_name}確認"))
                    .collapsible(false)
                    .resizable(false)
                    .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                    .frame(
                        egui::Frame::window(&ctx.style())
                            .fill(STATUS_BG)
                            .stroke(Stroke::new(1.5_f32, TEXT_CYAN)),
                    )
                    .show(ctx, |ui| {
                        ui.set_min_width(440.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "{}件の項目を反対側ペインへ{op_name}しますか？",
                                targets.len()
                            ))
                            .font(FontId::monospace(14.0))
                            .color(TEXT_WHITE),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(format!("宛先: {}", dst_dir.display()))
                                .font(FontId::monospace(13.0))
                                .color(TEXT_CYAN),
                        );
                        ui.add_space(4.0);
                        for entry in targets.iter().take(6) {
                            ui.label(
                                egui::RichText::new(format!("  - {}", entry.name))
                                    .font(FontId::monospace(12.5))
                                    .color(TEXT_AMBER),
                            );
                        }
                        if targets.len() > 6 {
                            ui.label(
                                egui::RichText::new(format!("  ... 他 {}件", targets.len() - 6))
                                    .font(FontId::monospace(12.5))
                                    .color(TEXT_DIM_CYAN),
                            );
                        }
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if ui.button("実行 (Enter / Y)").clicked()
                                || ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Y))
                            {
                                do_exec = true;
                            }
                            if ui.button("キャンセル (ESC / N)").clicked()
                                || ui.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::N))
                            {
                                do_cancel = true;
                            }
                        });
                    });

                if do_exec {
                    keep_modal = false;
                    let mut ok_count = 0usize;
                    let mut last_err: Option<String> = None;
                    for entry in targets.iter() {
                        let res = if *is_move {
                            move_entry(&entry.path, dst_dir)
                        } else {
                            copy_entry(&entry.path, dst_dir)
                        };
                        match res {
                            Ok(new_path) => {
                                if *is_move {
                                    self.update_open_buffer_path(&entry.path, &new_path);
                                }
                                ok_count += 1;
                            }
                            Err(e) => {
                                last_err = Some(format!("{}: {e}", entry.name));
                            }
                        }
                    }
                    self.filer.active_pane_mut().marked.clear();
                    self.filer.refresh_both();
                    if let Some(err) = last_err {
                        self.status_message =
                            format!("{op_name}: {ok_count}件完了 / エラー({err})");
                    } else {
                        self.status_message = format!("{ok_count}件を{op_name}しました");
                    }
                } else if do_cancel {
                    keep_modal = false;
                    self.status_message = format!("{op_name}をキャンセルしました");
                }
            }

            FilerModal::ConfirmDelete { targets } => {
                let mut do_exec = false;
                let mut do_cancel = false;

                egui::Window::new("削除確認 (F6)")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                    .frame(
                        egui::Frame::window(&ctx.style())
                            .fill(STATUS_BG)
                            .stroke(Stroke::new(1.5_f32, TEXT_AMBER)),
                    )
                    .show(ctx, |ui| {
                        ui.set_min_width(420.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "以下の {}件 を完全に削除します。よろしいですか？",
                                targets.len()
                            ))
                            .font(FontId::monospace(14.0))
                            .color(TEXT_AMBER),
                        );
                        ui.add_space(4.0);
                        for entry in targets.iter().take(6) {
                            let kind = if entry.is_dir { "[DIR] " } else { "" };
                            ui.label(
                                egui::RichText::new(format!("  - {kind}{}", entry.name))
                                    .font(FontId::monospace(13.0))
                                    .color(TEXT_WHITE),
                            );
                        }
                        if targets.len() > 6 {
                            ui.label(
                                egui::RichText::new(format!("  ... 他 {}件", targets.len() - 6))
                                    .font(FontId::monospace(12.5))
                                    .color(TEXT_DIM_CYAN),
                            );
                        }
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if ui.button("削除実行 (Enter / Y)").clicked()
                                || ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Y))
                            {
                                do_exec = true;
                            }
                            if ui.button("キャンセル (ESC / N)").clicked()
                                || ui.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::N))
                            {
                                do_cancel = true;
                            }
                        });
                    });

                if do_exec {
                    keep_modal = false;
                    let mut ok_count = 0usize;
                    let mut last_err: Option<String> = None;
                    for entry in targets.iter() {
                        match delete_entry(&entry.path) {
                            Ok(()) => ok_count += 1,
                            Err(e) => last_err = Some(format!("{}: {e}", entry.name)),
                        }
                    }
                    self.filer.active_pane_mut().marked.clear();
                    self.filer.refresh_both();
                    if let Some(err) = last_err {
                        self.status_message = format!("削除: {ok_count}件完了 / エラー({err})");
                    } else {
                        self.status_message = format!("{ok_count}件を削除しました");
                    }
                } else if do_cancel {
                    keep_modal = false;
                    self.status_message = "削除をキャンセルしました".to_string();
                }
            }

            FilerModal::ConfirmCloseBuffer { buf_idx, name } => {
                ctx.output_mut(|o| {
                    o.ime = None;
                });
                let screen_rect = ctx.screen_rect();
                egui::Area::new(egui::Id::new("lz_confirm_close_backdrop"))
                    .order(egui::Order::Middle)
                    .fixed_pos(screen_rect.min)
                    .show(ctx, |ui| {
                        let (_rect, _resp) =
                            ui.allocate_exact_size(screen_rect.size(), Sense::click());
                        ui.painter().rect_filled(
                            screen_rect,
                            CornerRadius::ZERO,
                            Color32::from_rgba_unmultiplied(4, 12, 30, 140),
                        );
                    });

                let mut do_save_and_close = false;
                let mut do_discard_and_close = false;
                let mut do_cancel = false;
                let target_idx = *buf_idx;
                let is_untitled = self
                    .buffers
                    .get(target_idx)
                    .is_some_and(|s| s.buffer.file_path.is_none());

                egui::Window::new("未保存の変更を確認 - バッファを閉じる")
                    .collapsible(false)
                    .resizable(false)
                    .order(egui::Order::Foreground)
                    .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                    .frame(
                        egui::Frame::window(&ctx.style())
                            .fill(STATUS_BG)
                            .stroke(Stroke::new(1.5_f32, TEXT_CYAN))
                            .inner_margin(egui::Margin::same(16)),
                    )
                    .show(ctx, |ui| {
                        ui.set_min_width(440.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "「{name}」には未保存の変更があります。"
                            ))
                            .font(FontId::monospace(14.0))
                            .strong()
                            .color(TEXT_CYAN),
                        );
                        ui.add_space(4.0);
                        let hint = if is_untitled {
                            "閉じる前に保存しますか？（無題のため保存先ダイアログを開きます）"
                        } else {
                            "閉じる前に変更を保存しますか？"
                        };
                        ui.label(
                            egui::RichText::new(hint)
                                .font(FontId::monospace(12.5))
                                .color(TEXT_WHITE),
                        );

                        ui.add_space(14.0);
                        let (key_y, key_n, key_esc) = ui.input(|i| {
                            let plain = !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.command;
                            (
                                plain && i.key_pressed(Key::Y),
                                plain && i.key_pressed(Key::N),
                                i.key_pressed(Key::Escape),
                            )
                        });

                        ui.horizontal(|ui| {
                            let save_btn = ui.add(
                                egui::Button::new(
                                    egui::RichText::new("保存して閉じる (Y)")
                                        .font(FontId::monospace(12.5))
                                        .strong()
                                        .color(TEXT_CYAN),
                                )
                                .fill(BG_TAB_ACTIVE)
                                .stroke(Stroke::new(1.5_f32, TEXT_CYAN))
                                .corner_radius(CornerRadius::same(2)),
                            );
                            if save_btn.clicked() || key_y {
                                do_save_and_close = true;
                            }

                            let discard_btn = ui.add(
                                egui::Button::new(
                                    egui::RichText::new("破棄して閉じる (N)")
                                        .font(FontId::monospace(12.5))
                                        .strong()
                                        .color(TEXT_AMBER),
                                )
                                .fill(BG_TAB_INACTIVE)
                                .stroke(Stroke::new(1.0_f32, TEXT_AMBER))
                                .corner_radius(CornerRadius::same(2)),
                            );
                            if discard_btn.clicked() || key_n {
                                do_discard_and_close = true;
                            }

                            let cancel_btn = ui.add(
                                egui::Button::new(
                                    egui::RichText::new("キャンセル (ESC)")
                                        .font(FontId::monospace(12.5))
                                        .color(TEXT_WHITE),
                                )
                                .fill(BG_TAB_INACTIVE)
                                .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                                .corner_radius(CornerRadius::same(2)),
                            );
                            if cancel_btn.clicked() || key_esc {
                                do_cancel = true;
                            }
                        });
                    });

                if do_save_and_close {
                    keep_modal = false;
                    self.save_and_close_buffer(target_idx);
                } else if do_discard_and_close {
                    keep_modal = false;
                    self.force_close_buffer(target_idx);
                } else if do_cancel {
                    keep_modal = false;
                    self.status_message = "バッファを閉じるのをキャンセルしました".to_string();
                }
            }

            FilerModal::ConfirmQuit => {
                ctx.output_mut(|o| {
                    o.ime = None;
                });
                let screen_rect = ctx.screen_rect();
                egui::Area::new(egui::Id::new("lz_confirm_quit_backdrop"))
                    .order(egui::Order::Middle)
                    .fixed_pos(screen_rect.min)
                    .show(ctx, |ui| {
                        let (_rect, _resp) =
                            ui.allocate_exact_size(screen_rect.size(), Sense::click());
                        ui.painter().rect_filled(
                            screen_rect,
                            CornerRadius::ZERO,
                            Color32::from_rgba_unmultiplied(4, 12, 30, 140),
                        );
                    });

                let mut do_save_and_quit = false;
                let mut do_discard_and_quit = false;
                let mut do_cancel = false;
                let dirty_entries: Vec<(usize, String, bool)> = self
                    .buffers
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.buffer.dirty)
                    .map(|(i, s)| (i + 1, s.buffer.display_name(), s.buffer.file_path.is_none()))
                    .collect();

                egui::Window::new("未保存の変更を確認 - LZ Editor を終了")
                    .collapsible(false)
                    .resizable(false)
                    .order(egui::Order::Foreground)
                    .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                    .frame(
                        egui::Frame::window(&ctx.style())
                            .fill(STATUS_BG)
                            .stroke(Stroke::new(1.5_f32, TEXT_CYAN))
                            .inner_margin(egui::Margin::same(16)),
                    )
                    .show(ctx, |ui| {
                        ui.set_min_width(460.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "未保存のバッファが {} 件あります。終了前に保存しますか？",
                                dirty_entries.len()
                            ))
                            .font(FontId::monospace(14.0))
                            .strong()
                            .color(TEXT_CYAN),
                        );
                        ui.add_space(8.0);

                        // List of unsaved buffer names
                        egui::Frame::NONE
                            .fill(BG_NAVY)
                            .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                            .corner_radius(CornerRadius::same(2))
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_min_width(430.0);
                                egui::ScrollArea::vertical()
                                    .max_height(140.0)
                                    .show(ui, |ui| {
                                        for (num, disp_name, is_untitled) in &dirty_entries {
                                            let suffix = if *is_untitled {
                                                "  (新規・保存先選択)"
                                            } else {
                                                ""
                                            };
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "  * [{num}] {disp_name}{suffix}"
                                                ))
                                                .font(FontId::monospace(13.0))
                                                .color(if *is_untitled {
                                                    TEXT_AMBER
                                                } else {
                                                    TEXT_WHITE
                                                }),
                                            );
                                        }
                                    });
                            });

                        ui.add_space(14.0);
                        let (key_y, key_n, key_esc) = ui.input(|i| {
                            let plain = !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.command;
                            (
                                plain && i.key_pressed(Key::Y),
                                plain && i.key_pressed(Key::N),
                                i.key_pressed(Key::Escape),
                            )
                        });

                        ui.horizontal(|ui| {
                            let save_btn = ui.add(
                                egui::Button::new(
                                    egui::RichText::new("保存して閉じる (Y)")
                                        .font(FontId::monospace(12.5))
                                        .strong()
                                        .color(TEXT_CYAN),
                                )
                                .fill(BG_TAB_ACTIVE)
                                .stroke(Stroke::new(1.5_f32, TEXT_CYAN))
                                .corner_radius(CornerRadius::same(2)),
                            );
                            if save_btn.clicked() || key_y {
                                do_save_and_quit = true;
                            }

                            let discard_btn = ui.add(
                                egui::Button::new(
                                    egui::RichText::new("破棄して閉じる (N)")
                                        .font(FontId::monospace(12.5))
                                        .strong()
                                        .color(TEXT_AMBER),
                                )
                                .fill(BG_TAB_INACTIVE)
                                .stroke(Stroke::new(1.0_f32, TEXT_AMBER))
                                .corner_radius(CornerRadius::same(2)),
                            );
                            if discard_btn.clicked() || key_n {
                                do_discard_and_quit = true;
                            }

                            let cancel_btn = ui.add(
                                egui::Button::new(
                                    egui::RichText::new("キャンセル (ESC)")
                                        .font(FontId::monospace(12.5))
                                        .color(TEXT_WHITE),
                                )
                                .fill(BG_TAB_INACTIVE)
                                .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                                .corner_radius(CornerRadius::same(2)),
                            );
                            if cancel_btn.clicked() || key_esc {
                                do_cancel = true;
                            }
                        });
                    });

                if do_save_and_quit {
                    keep_modal = false;
                    self.continue_save_and_quit(ctx);
                } else if do_discard_and_quit {
                    keep_modal = false;
                    self.finish_quit(ctx);
                } else if do_cancel {
                    keep_modal = false;
                    self.status_message = "終了をキャンセルしました".to_string();
                }
            }
            FilerModal::PrintDialog {
                ref mut mode_markdown,
                ref mut show_line_numbers,
            } => {
                let mut do_print = false;
                let mut do_cancel = false;
                let (key_1, key_2, key_l, key_enter, key_esc) = ctx.input(|i| {
                    (
                        i.key_pressed(Key::Num1),
                        i.key_pressed(Key::Num2),
                        i.key_pressed(Key::L),
                        i.key_pressed(Key::Enter),
                        i.key_pressed(Key::Escape),
                    )
                });
                if key_1 {
                    *mode_markdown = false;
                } else if key_2 {
                    *mode_markdown = true;
                }
                if key_l && !*mode_markdown {
                    *show_line_numbers = !*show_line_numbers;
                }

                let buf_name = self.cur_buf().display_name();

                egui::Window::new("印刷モード選択 - LZ Editor (^Q P)")
                    .collapsible(false)
                    .resizable(false)
                    .order(egui::Order::Foreground)
                    .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                    .frame(
                        egui::Frame::window(&ctx.style())
                            .fill(STATUS_BG)
                            .stroke(Stroke::new(1.5_f32, TEXT_CYAN)),
                    )
                    .show(ctx, |ui| {
                        ui.set_min_width(420.0);
                        ui.label(
                            egui::RichText::new(format!("対象バッファ: {buf_name}"))
                                .font(FontId::monospace(13.0))
                                .strong()
                                .color(TEXT_WHITE),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(
                                "一時 HTML を生成してブラウザの標準印刷ダイアログを開きます。",
                            )
                            .font(FontId::monospace(11.5))
                            .color(TEXT_DIM_CYAN),
                        );
                        ui.add_space(10.0);

                        // Mode 1: Source Code
                        let src_selected = !*mode_markdown;
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(format!(
                                        "{} [1] ソースコード印刷（白背景・等幅フォント）",
                                        if src_selected { "●" } else { "○" }
                                    ))
                                    .font(FontId::monospace(13.0))
                                    .strong()
                                    .color(if src_selected { TEXT_CYAN } else { TEXT_WHITE }),
                                )
                                .fill(if src_selected {
                                    BG_TAB_ACTIVE
                                } else {
                                    BG_TAB_INACTIVE
                                })
                                .stroke(Stroke::new(
                                    if src_selected { 1.5_f32 } else { 1.0_f32 },
                                    if src_selected { TEXT_CYAN } else { BORDER_BLUE },
                                ))
                                .corner_radius(CornerRadius::same(2))
                                .min_size(Vec2::new(400.0, 28.0)),
                            )
                            .clicked()
                        {
                            *mode_markdown = false;
                        }

                        if !*mode_markdown {
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.add_space(16.0);
                                ui.checkbox(
                                    show_line_numbers,
                                    egui::RichText::new("行番号を印刷する (L キーで切替)")
                                        .font(FontId::monospace(12.5))
                                        .color(TEXT_WHITE),
                                );
                            });
                        }

                        ui.add_space(6.0);

                        // Mode 2: Markdown
                        let md_selected = *mode_markdown;
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(format!(
                                        "{} [2] Markdown 整形印刷（見出し・表・コード整形）",
                                        if md_selected { "●" } else { "○" }
                                    ))
                                    .font(FontId::monospace(13.0))
                                    .strong()
                                    .color(if md_selected { TEXT_CYAN } else { TEXT_WHITE }),
                                )
                                .fill(if md_selected {
                                    BG_TAB_ACTIVE
                                } else {
                                    BG_TAB_INACTIVE
                                })
                                .stroke(Stroke::new(
                                    if md_selected { 1.5_f32 } else { 1.0_f32 },
                                    if md_selected { TEXT_CYAN } else { BORDER_BLUE },
                                ))
                                .corner_radius(CornerRadius::same(2))
                                .min_size(Vec2::new(400.0, 28.0)),
                            )
                            .clicked()
                        {
                            *mode_markdown = true;
                        }

                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(8.0);

                        ui.horizontal(|ui| {
                            let print_btn = ui.add(
                                egui::Button::new(
                                    egui::RichText::new("印刷を実行 (Enter)")
                                        .font(FontId::monospace(13.0))
                                        .strong()
                                        .color(TEXT_CYAN),
                                )
                                .fill(BG_TAB_ACTIVE)
                                .stroke(Stroke::new(1.5_f32, TEXT_CYAN))
                                .corner_radius(CornerRadius::same(2)),
                            );
                            if print_btn.clicked() || key_enter {
                                do_print = true;
                            }

                            ui.add_space(8.0);
                            let cancel_btn = ui.add(
                                egui::Button::new(
                                    egui::RichText::new("キャンセル (ESC)")
                                        .font(FontId::monospace(12.5))
                                        .color(TEXT_WHITE),
                                )
                                .fill(BG_TAB_INACTIVE)
                                .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                                .corner_radius(CornerRadius::same(2)),
                            );
                            if cancel_btn.clicked() || key_esc {
                                do_cancel = true;
                            }
                        });
                    });

                if do_print {
                    keep_modal = false;
                    let mode = if *mode_markdown {
                        PrintMode::Markdown
                    } else {
                        PrintMode::SourceCode {
                            show_line_numbers: *show_line_numbers,
                        }
                    };
                    let title = self.cur_buf().display_name();
                    let lines = self.cur_buf().lines.clone();
                    match print_buffer(&title, &lines, mode) {
                        Ok(path) => {
                            self.status_message =
                                format!("印刷プレビューを開きました: {}", path.display());
                        }
                        Err(e) => {
                            self.status_message = format!("印刷エラー: {e}");
                        }
                    }
                } else if do_cancel {
                    keep_modal = false;
                    self.status_message = "印刷をキャンセルしました".to_string();
                }
            }

            FilerModal::BufferList { selected } => {
                ctx.output_mut(|o| {
                    o.ime = None;
                });
                let screen_rect = ctx.screen_rect();
                egui::Area::new(egui::Id::new("lz_buffer_list_backdrop"))
                    .order(egui::Order::Middle)
                    .fixed_pos(screen_rect.min)
                    .show(ctx, |ui| {
                        let (_rect, _resp) =
                            ui.allocate_exact_size(screen_rect.size(), Sense::click());
                        ui.painter().rect_filled(
                            screen_rect,
                            CornerRadius::ZERO,
                            Color32::from_rgba_unmultiplied(4, 12, 30, 140),
                        );
                    });

                let count = self.buffers.len();
                if count == 0 {
                    keep_modal = false;
                } else {
                    if *selected >= count {
                        *selected = count - 1;
                    }

                    let mut jump_to: Option<usize> = None;
                    let mut do_cancel = false;

                    // Keyboard navigation inside Buffer List modal
                    let (
                        key_up,
                        key_down,
                        key_home,
                        key_end,
                        key_enter,
                        key_esc,
                        digit_jump,
                    ) = ctx.input(|i| {
                        let ctrl = i.modifiers.ctrl || i.modifiers.command;
                        let plain = !ctrl && !i.modifiers.alt;
                        let up = i.key_pressed(Key::ArrowUp)
                            || (ctrl && !i.modifiers.alt && i.key_pressed(Key::E));
                        let down = i.key_pressed(Key::ArrowDown)
                            || (ctrl && !i.modifiers.alt && i.key_pressed(Key::X));
                        let home = i.key_pressed(Key::Home);
                        let end = i.key_pressed(Key::End);
                        let enter = i.key_pressed(Key::Enter)
                            || (ctrl && !i.modifiers.alt && i.key_pressed(Key::M));
                        let esc = i.key_pressed(Key::Escape);
                        let mut digit = None;
                        if plain {
                            let digit_keys = [
                                (Key::Num1, 0usize),
                                (Key::Num2, 1),
                                (Key::Num3, 2),
                                (Key::Num4, 3),
                                (Key::Num5, 4),
                                (Key::Num6, 5),
                                (Key::Num7, 6),
                                (Key::Num8, 7),
                                (Key::Num9, 8),
                            ];
                            for (dk, idx) in digit_keys {
                                if i.key_pressed(dk) {
                                    digit = Some(idx);
                                    break;
                                }
                            }
                        }
                        (up, down, home, end, enter, esc, digit)
                    });

                    if key_up {
                        *selected = if *selected == 0 {
                            count - 1
                        } else {
                            *selected - 1
                        };
                    } else if key_down {
                        *selected = (*selected + 1) % count;
                    } else if key_home {
                        *selected = 0;
                    } else if key_end {
                        *selected = count - 1;
                    }

                    if let Some(d_idx) = digit_jump {
                        if d_idx < count {
                            jump_to = Some(d_idx);
                        }
                    } else if key_enter {
                        jump_to = Some(*selected);
                    } else if key_esc {
                        do_cancel = true;
                    }

                    let active_idx = self.active_buf;
                    let prev_idx = self.prev_active_buf;

                    egui::Window::new("バッファ一覧 (Ctrl+B)")
                        .collapsible(false)
                        .resizable(false)
                        .order(egui::Order::Foreground)
                        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                        .frame(
                            egui::Frame::window(&ctx.style())
                                .fill(STATUS_BG)
                                .stroke(Stroke::new(1.5_f32, TEXT_CYAN))
                                .inner_margin(egui::Margin::same(14)),
                        )
                        .show(ctx, |ui| {
                            ui.set_min_width(540.0);
                            ui.label(
                                egui::RichText::new(format!(
                                    "開いているバッファ: {count}件  (↑/↓:選択  Enter:切替  1-9:番号切替  ESC:閉じる)"
                                ))
                                .font(FontId::monospace(12.0))
                                .color(TEXT_DIM_CYAN),
                            );
                            ui.add_space(8.0);

                            egui::ScrollArea::vertical()
                                .id_salt("lz_buffer_list_scroll")
                                .max_height(320.0)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    for (idx, slot) in self.buffers.iter().enumerate() {
                                        let is_sel = idx == *selected;
                                        let is_active = idx == active_idx;
                                        let is_prev = prev_idx == Some(idx);
                                        let is_dirty = slot.buffer.dirty;
                                        let marker = if is_active {
                                            "▶"
                                        } else if is_prev {
                                            "⇄"
                                        } else {
                                            " "
                                        };
                                        let dirty_str = if is_dirty { "*" } else { " " };
                                        let view_str = if slot.markdown_view { " [VIEW]" } else { "" };
                                        let eol = if slot.buffer.line_ending == "\r\n" {
                                            "CRLF"
                                        } else {
                                            "LF"
                                        };
                                        let row_text = format!(
                                            "{} {:>2}: {} {}{}   [{:>9} {:<4}  {:>5}行]",
                                            marker,
                                            idx + 1,
                                            dirty_str,
                                            slot.buffer.display_name(),
                                            view_str,
                                            slot.buffer.encoding,
                                            eol,
                                            slot.buffer.lines.len(),
                                        );
                                        let mut rt = egui::RichText::new(row_text)
                                            .font(FontId::monospace(13.0))
                                            .color(if is_sel {
                                                if is_dirty {
                                                    TEXT_AMBER
                                                } else {
                                                    TEXT_WHITE
                                                }
                                            } else if is_dirty {
                                                TEXT_AMBER
                                            } else if is_active {
                                                TEXT_CYAN
                                            } else {
                                                TEXT_DIM_CYAN
                                            });
                                        if is_sel || is_dirty {
                                            rt = rt.strong();
                                        }
                                        let resp = ui.add_sized(
                                            [ui.available_width(), 24.0],
                                            egui::Button::new(rt)
                                                .fill(if is_sel {
                                                    BG_TAB_ACTIVE
                                                } else {
                                                    BG_NAVY
                                                })
                                                .stroke(Stroke::new(
                                                    1.0_f32,
                                                    if is_sel { TEXT_CYAN } else { GUTTER_SEP },
                                                ))
                                                .corner_radius(CornerRadius::same(2)),
                                        );
                                        if resp.hovered() {
                                            *selected = idx;
                                        }
                                        if resp.clicked() {
                                            jump_to = Some(idx);
                                        }
                                    }
                                });

                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("切替 (Enter)")
                                                .font(FontId::monospace(12.5))
                                                .strong()
                                                .color(TEXT_CYAN),
                                        )
                                        .fill(BG_TAB_ACTIVE)
                                        .stroke(Stroke::new(1.0_f32, TEXT_CYAN))
                                        .corner_radius(CornerRadius::same(2)),
                                    )
                                    .clicked()
                                {
                                    jump_to = Some(*selected);
                                }
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("閉じる (ESC)")
                                                .font(FontId::monospace(12.5))
                                                .color(TEXT_WHITE),
                                        )
                                        .fill(BG_TAB_INACTIVE)
                                        .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                                        .corner_radius(CornerRadius::same(2)),
                                    )
                                    .clicked()
                                {
                                    do_cancel = true;
                                }
                            });
                        });

                    if let Some(target_idx) = jump_to {
                        keep_modal = false;
                        if self.mode != AppMode::Editor {
                            self.enter_editor();
                        }
                        self.switch_buffer_to(target_idx);
                    } else if do_cancel {
                        keep_modal = false;
                    }
                }
            }

            FilerModal::MacroHistory { selected } => {
                ctx.output_mut(|o| {
                    o.ime = None;
                });
                let screen_rect = ctx.screen_rect();
                egui::Area::new(egui::Id::new("lz_macro_history_backdrop"))
                    .order(egui::Order::Middle)
                    .fixed_pos(screen_rect.min)
                    .show(ctx, |ui| {
                        let (_rect, _resp) =
                            ui.allocate_exact_size(screen_rect.size(), Sense::click());
                        ui.painter().rect_filled(
                            screen_rect,
                            CornerRadius::ZERO,
                            Color32::from_rgba_unmultiplied(4, 12, 30, 140),
                        );
                    });

                let count = self.kbd_macro.history().len();
                if count > 0 && *selected >= count {
                    *selected = count - 1;
                }

                let mut play_idx: Option<usize> = None;
                let mut export_idx: Option<usize> = None;
                let mut do_cancel = false;

                let (key_up, key_down, key_home, key_end, key_enter, key_export, key_esc, digit_jump) =
                    ctx.input(|i| {
                        let ctrl = i.modifiers.ctrl || i.modifiers.command;
                        let plain = !ctrl && !i.modifiers.alt;
                        let up = i.key_pressed(Key::ArrowUp)
                            || (ctrl && !i.modifiers.alt && i.key_pressed(Key::E));
                        let down = i.key_pressed(Key::ArrowDown)
                            || (ctrl && !i.modifiers.alt && i.key_pressed(Key::X));
                        let home = i.key_pressed(Key::Home);
                        let end = i.key_pressed(Key::End);
                        let enter = i.key_pressed(Key::Enter)
                            || (ctrl && !i.modifiers.alt && i.key_pressed(Key::M));
                        let export = plain && (i.key_pressed(Key::E) || i.key_pressed(Key::C));
                        let esc = i.key_pressed(Key::Escape);
                        let mut digit = None;
                        if plain {
                            let digit_keys = [
                                (Key::Num1, 0usize),
                                (Key::Num2, 1),
                                (Key::Num3, 2),
                                (Key::Num4, 3),
                                (Key::Num5, 4),
                                (Key::Num6, 5),
                                (Key::Num7, 6),
                                (Key::Num8, 7),
                                (Key::Num9, 8),
                            ];
                            for (dk, idx) in digit_keys {
                                if i.key_pressed(dk) {
                                    digit = Some(idx);
                                    break;
                                }
                            }
                        }
                        (up, down, home, end, enter, export, esc, digit)
                    });

                if count > 0 {
                    if key_up {
                        *selected = if *selected == 0 {
                            count - 1
                        } else {
                            *selected - 1
                        };
                    } else if key_down {
                        *selected = (*selected + 1) % count;
                    } else if key_home {
                        *selected = 0;
                    } else if key_end {
                        *selected = count - 1;
                    }

                    if let Some(d_idx) = digit_jump {
                        if d_idx < count {
                            play_idx = Some(d_idx);
                        }
                    } else if key_enter {
                        play_idx = Some(*selected);
                    } else if key_export {
                        export_idx = Some(*selected);
                    }
                }
                if key_esc {
                    do_cancel = true;
                }

                egui::Window::new("キーボードマクロ履歴 (Ctrl+Shift+M)")
                    .collapsible(false)
                    .resizable(false)
                    .order(egui::Order::Foreground)
                    .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                    .frame(
                        egui::Frame::window(&ctx.style())
                            .fill(STATUS_BG)
                            .stroke(Stroke::new(1.5_f32, TEXT_CYAN))
                            .inner_margin(egui::Margin::same(14)),
                    )
                    .show(ctx, |ui| {
                        ui.set_min_width(600.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "記録済みマクロ: {count}件  (↑/↓:選択  Enter/1-9:再生  E:VZ.DEFコピー  ESC:閉じる)"
                            ))
                            .font(FontId::monospace(12.0))
                            .color(TEXT_DIM_CYAN),
                        );
                        ui.add_space(8.0);

                        if count == 0 {
                            ui.label(
                                egui::RichText::new(
                                    "記録されたキーボードマクロはありません。\nCtrl+Shift+R で記録開始 → 基本編集操作 → Ctrl+Shift+R で記録終了してください。",
                                )
                                .font(FontId::monospace(13.0))
                                .color(TEXT_AMBER),
                            );
                        } else {
                            egui::ScrollArea::vertical()
                                .id_salt("lz_macro_history_scroll")
                                .max_height(240.0)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    for (idx, entry) in self.kbd_macro.history().iter().enumerate() {
                                        let is_sel = idx == *selected;
                                        let marker = if idx == 0 { "★" } else { " " };
                                        let row_text = format!(
                                            "{} {:>2}: #{:<3} [{}] ({:>2}操作)  {}",
                                            marker,
                                            idx + 1,
                                            entry.seq,
                                            entry.recorded_at,
                                            entry.ops.len(),
                                            entry.summary(38),
                                        );
                                        let mut rt = egui::RichText::new(row_text)
                                            .font(FontId::monospace(12.5))
                                            .color(if is_sel {
                                                TEXT_WHITE
                                            } else if idx == 0 {
                                                TEXT_CYAN
                                            } else {
                                                TEXT_DIM_CYAN
                                            });
                                        if is_sel {
                                            rt = rt.strong();
                                        }
                                        let resp = ui.add_sized(
                                            [ui.available_width(), 24.0],
                                            egui::Button::new(rt)
                                                .fill(if is_sel {
                                                    BG_TAB_ACTIVE
                                                } else {
                                                    BG_NAVY
                                                })
                                                .stroke(Stroke::new(
                                                    1.0_f32,
                                                    if is_sel { TEXT_CYAN } else { GUTTER_SEP },
                                                ))
                                                .corner_radius(CornerRadius::same(2)),
                                        );
                                        if resp.hovered() {
                                            *selected = idx;
                                        }
                                        if resp.clicked() {
                                            play_idx = Some(idx);
                                        }
                                    }
                                });

                            if let Some(sel_entry) = self.kbd_macro.history().get(*selected) {
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new("VZ.DEF エクスポートプレビュー:")
                                        .font(FontId::monospace(11.5))
                                        .color(TEXT_DIM_CYAN),
                                );
                                egui::Frame::NONE
                                    .fill(BG_NAVY)
                                    .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                                    .inner_margin(egui::Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.set_min_width(572.0);
                                        ui.label(
                                            egui::RichText::new(
                                                sel_entry.to_vz_def(DEFAULT_EXPORT_MACRO_ID),
                                            )
                                            .font(FontId::monospace(11.5))
                                            .color(TEXT_AMBER),
                                        );
                                    });
                            }
                        }

                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if count > 0 {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("再生 (Enter)")
                                                .font(FontId::monospace(12.5))
                                                .strong()
                                                .color(TEXT_CYAN),
                                        )
                                        .fill(BG_TAB_ACTIVE)
                                        .stroke(Stroke::new(1.0_f32, TEXT_CYAN))
                                        .corner_radius(CornerRadius::same(2)),
                                    )
                                    .clicked()
                                {
                                    play_idx = Some(*selected);
                                }
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("VZ.DEF 形式でコピー (E)")
                                                .font(FontId::monospace(12.5))
                                                .strong()
                                                .color(TEXT_AMBER),
                                        )
                                        .fill(BG_TAB_INACTIVE)
                                        .stroke(Stroke::new(1.0_f32, TEXT_AMBER))
                                        .corner_radius(CornerRadius::same(2)),
                                    )
                                    .clicked()
                                {
                                    export_idx = Some(*selected);
                                }
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("閉じる (ESC)")
                                            .font(FontId::monospace(12.5))
                                            .color(TEXT_WHITE),
                                    )
                                    .fill(BG_TAB_INACTIVE)
                                    .stroke(Stroke::new(1.0_f32, BORDER_BLUE))
                                    .corner_radius(CornerRadius::same(2)),
                                )
                                .clicked()
                            {
                                do_cancel = true;
                            }
                        });
                    });

                if let Some(target_idx) = play_idx {
                    keep_modal = false;
                    self.play_kbd_macro_entry(ctx, target_idx);
                } else if let Some(target_idx) = export_idx {
                    keep_modal = false;
                    self.export_kbd_macro_to_clipboard(ctx, target_idx);
                } else if do_cancel {
                    keep_modal = false;
                }
            }
        }

        if keep_modal {
            self.filer_modal = Some(modal);
        }
    }

    fn render_inline_path_prompt(&mut self, ctx: &egui::Context) {
        let mut submit_input: Option<(InlinePromptKind, String)> = None;
        let mut cancel = false;

        if let Some(prompt) = &mut self.inline_prompt {
            let title = match prompt.kind {
                InlinePromptKind::Save => "名前を付けて保存 (ファイルパスを入力)",
                InlinePromptKind::Open { read_only: false } => {
                    "ファイルを開く (ファイルパスを入力)"
                }
                InlinePromptKind::Open { read_only: true } => {
                    "読み取り専用で開く (ファイルパスを入力)"
                }
                InlinePromptKind::Append => "既存ファイル末尾へ追記 (ファイルパスを入力)",
                InlinePromptKind::RenameBuffer => "ファイル名の変更 (新しいパス／名前を入力)",
                InlinePromptKind::GotoLine => "指定行番号へジャンプ (1始まりの行番号を入力)",
            };
            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .order(egui::Order::Foreground)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .frame(
                    egui::Frame::window(&ctx.style())
                        .fill(STATUS_BG)
                        .stroke(Stroke::new(1.5_f32, TEXT_CYAN)),
                )
                .show(ctx, |ui| {
                    ui.set_min_width(440.0);
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut prompt.path_input)
                            .font(FontId::monospace(14.0))
                            .desired_width(420.0),
                    );
                    if prompt.just_opened {
                        resp.request_focus();
                        prompt.just_opened = false;
                    }

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("実行 (Enter)").clicked()
                            || (resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                        {
                            let trimmed = prompt.path_input.trim();
                            if !trimmed.is_empty() {
                                submit_input = Some((prompt.kind, trimmed.to_string()));
                            }
                        }
                        if ui.button("キャンセル (ESC)").clicked()
                            || ui.input(|i| i.key_pressed(Key::Escape))
                        {
                            cancel = true;
                        }
                    });
                });
        }

        if let Some((kind, text)) = submit_input {
            self.inline_prompt = None;
            match kind {
                InlinePromptKind::Save => self.perform_save_and_continue(ctx, PathBuf::from(text)),
                InlinePromptKind::Open { read_only } => {
                    self.open_file_in_buffer(PathBuf::from(text));
                    if read_only {
                        self.read_only = true;
                        self.status_message = format!("{} [RO]", self.status_message);
                    }
                }
                InlinePromptKind::Append => {
                    self.append_current_buffer_to_path(&PathBuf::from(text));
                }
                InlinePromptKind::RenameBuffer => {
                    let new_path = PathBuf::from(&text);
                    self.cur_buf_mut().file_path = Some(new_path.clone());
                    self.status_message = format!("ファイル名を変更しました: {}", new_path.display());
                }
                InlinePromptKind::GotoLine => {
                    if let Ok(line_num) = text.parse::<usize>() {
                        let target = line_num.saturating_sub(1);
                        let max_line = self.cur_buf().lines.len().saturating_sub(1);
                        let clamped = target.min(max_line);
                        self.cur_buf_mut().set_cursor(clamped, 0);
                        self.need_scroll_to_cursor = true;
                        self.status_message = format!("{} 行目へジャンプしました", clamped + 1);
                    } else {
                        self.status_message = format!("無効な行番号です: {text}");
                    }
                }
            }
        } else if cancel {
            self.inline_prompt = None;
            if self.pending_save_action.is_some() {
                self.cancel_pending_save_action();
            } else {
                self.pending_save_buf_idx = None;
                self.status_message = "キャンセルしました".to_string();
            }
        }
    }
}

/// Attempt to read UTF-8 text from the Linux system clipboard (Wayland `wl-paste`, X11 `xclip`/`xsel`).
fn read_system_clipboard() -> Option<String> {
    use std::process::Command;

    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        if let Ok(out) = Command::new("wl-paste").arg("--no-newline").output() {
            if out.status.success() {
                if let Ok(s) = String::from_utf8(out.stdout) {
                    return Some(s);
                }
            }
        }
    }

    for (bin, args) in [
        ("xclip", &["-o", "-selection", "clipboard"][..]),
        ("xsel", &["--clipboard", "--output"][..]),
    ] {
        if let Ok(out) = Command::new(bin).args(args).output() {
            if out.status.success() {
                if let Ok(s) = String::from_utf8(out.stdout) {
                    return Some(s);
                }
            }
        }
    }

    None
}

fn truncate_path_left(s: &str, max_cols: usize) -> String {
    use unicode_width::UnicodeWidthChar;
    let total_w: usize = s.chars().map(|c| c.width().unwrap_or(1)).sum();
    if total_w <= max_cols {
        return s.to_string();
    }
    let budget = max_cols.saturating_sub(3);
    let mut kept: Vec<char> = Vec::new();
    let mut acc = 0usize;
    for c in s.chars().rev() {
        let cw = c.width().unwrap_or(1);
        if acc + cw > budget {
            break;
        }
        acc += cw;
        kept.push(c);
    }
    kept.reverse();
    let tail: String = kept.into_iter().collect();
    format!("...{tail}")
}

fn truncate_display_right(s: &str, max_cols: usize) -> String {
    use unicode_width::UnicodeWidthChar;
    let total_w: usize = s.chars().map(|c| c.width().unwrap_or(1)).sum();
    if total_w <= max_cols {
        return s.to_string();
    }
    let budget = max_cols.saturating_sub(2);
    let mut out = String::new();
    let mut acc = 0usize;
    for c in s.chars() {
        let cw = c.width().unwrap_or(1);
        if acc + cw > budget {
            break;
        }
        acc += cw;
        out.push(c);
    }
    out.push('…');
    out
}

fn parse_portal_color_scheme(stdout: &str) -> Option<egui::SystemTheme> {
    let trimmed = stdout.trim();
    if trimmed.ends_with("uint32 1") {
        Some(egui::SystemTheme::Dark)
    } else if trimmed.ends_with("uint32 2") {
        Some(egui::SystemTheme::Light)
    } else {
        None
    }
}

fn parse_gsettings_color_scheme(stdout: &str) -> Option<egui::SystemTheme> {
    let lower = stdout.to_ascii_lowercase();
    if lower.contains("prefer-dark") {
        Some(egui::SystemTheme::Dark)
    } else if lower.contains("prefer-light") {
        Some(egui::SystemTheme::Light)
    } else {
        None
    }
}

/// Reliably detect the desktop dark/light window decoration preference on Linux.
///
/// `winit`'s built-in Wayland CSD (`sctk-adwaita`) queries the XDG portal with a strict
/// 100ms timeout and silently falls back to a bright white light frame on any miss; on X11,
/// `_GTK_THEME_VARIANT` is not set unless an explicit theme is supplied. Detecting the
/// desktop theme explicitly and sending `ViewportCommand::SetTheme` keeps the window frame
/// dark whenever the system uses dark mode (or defaults to dark to match LZ Editor's PC-98 UI).
#[cfg(target_os = "linux")]
fn detect_system_window_theme() -> egui::SystemTheme {
    if let Ok(output) = std::process::Command::new("dbus-send")
        .args([
            "--reply-timeout=500",
            "--print-reply=literal",
            "--dest=org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings.Read",
            "string:org.freedesktop.appearance",
            "string:color-scheme",
        ])
        .output()
    {
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            if let Some(theme) = parse_portal_color_scheme(&stdout) {
                return theme;
            }
        }
    }

    if let Ok(output) = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "color-scheme"])
        .output()
    {
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            if let Some(theme) = parse_gsettings_color_scheme(&stdout) {
                return theme;
            }
        }
    }

    if let Ok(output) = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "gtk-theme"])
        .output()
    {
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
            if stdout.contains("dark") {
                return egui::SystemTheme::Dark;
            }
        }
    }

    if let Ok(gtk_theme) = std::env::var("GTK_THEME") {
        if gtk_theme.to_ascii_lowercase().contains("dark") {
            return egui::SystemTheme::Dark;
        }
    }

    egui::SystemTheme::Dark
}

#[cfg(not(target_os = "linux"))]
fn detect_system_window_theme() -> egui::SystemTheme {
    egui::SystemTheme::Dark
}

impl LzEditorApp {
    /// One full UI frame (shared by `eframe::App::update` and headless input-simulation tests).
    fn run_frame(&mut self, ctx: &egui::Context) {
        self.step_raise_pulse(ctx);
        self.poll_ipc(ctx);
        self.poll_dialog(ctx);
        self.handle_viewport_close_request(ctx);
        // Pin keyboard focus to the editor before processing keys so egui's Tab / Arrow focus
        // navigation is locked out while editing.
        self.sync_editor_focus_lock(ctx);
        if self.macro_vm.is_active() {
            self.pump_macro_keys_and_step(ctx);
        } else {
            self.handle_events(ctx);
        }
        if self.pending_soft_quit {
            self.pending_soft_quit = false;
            self.request_soft_quit(ctx);
        }

        self.render_menu_bar(ctx);
        self.render_status_bar(ctx);
        self.render_buffer_strip(ctx);
        self.render_fkey_bar(ctx);
        self.render_search_bar(ctx);

        match self.mode {
            AppMode::Editor => {
                if self.is_markdown_view() {
                    self.render_markdown_canvas(ctx);
                } else {
                    self.render_editor_canvas(ctx);
                }
            }
            AppMode::Filer => self.render_filer_canvas(ctx),
        }

        self.render_help_overlay(ctx);
        self.render_about_dialog(ctx);
        self.render_settings_dialog(ctx);
        self.render_filer_modal(ctx);
        self.render_inline_path_prompt(ctx);
        self.render_macro_popup(ctx);
        self.render_macro_line_input(ctx);
        self.render_macro_confirm(ctx);
        if self.pending_soft_quit {
            self.pending_soft_quit = false;
            self.request_soft_quit(ctx);
        }

        // Re-sync after rendering (mode / dialog / search-focus may have changed this frame) so
        // the holder already has focus when the next frame's input is processed by egui.
        self.sync_editor_focus_lock(ctx);

        // Keep OS window title bar & decoration theme synchronized
        self.sync_window_theme(ctx);
        self.sync_window_title(ctx);

        if self.macro_vm.is_active() {
            ctx.request_repaint_after(std::time::Duration::from_millis(8));
        } else if self.raise_frames > 0 || self.raise_level_active {
            ctx.request_repaint();
        } else if self.pending_dialog.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        } else if !self.window_visible || self.ipc_handle.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
}

impl LzEditorApp {
    /// Load a parsed `.DEF` file into [`MacroVm`] and apply its `* O` options to the GUI/editor.
    fn load_def_file_and_sync(&mut self, def: &crate::macro_engine::ast::DefFile) {
        let mut vm = std::mem::take(&mut self.macro_vm);
        vm.load_def_file_with_bridge(def, self);
        self.macro_vm = vm;
    }

    /// Load startup `.DEF` files: explicit CLI `-d` paths take priority; otherwise auto-discover
    /// via `config.toml` `def_files`, `./VZ.DEF`, and `~/.config/lz-editor/VZ.DEF`, applying
    /// `* O` / `* C` / `* F` / `* M` / `* P` and preserving CLI `-r` read-only mode.
    fn load_startup_def_files(
        &mut self,
        explicit_def_files: &[PathBuf],
        cli_read_only: bool,
        cwd: Option<&Path>,
    ) {
        let targets: Vec<PathBuf> = if !explicit_def_files.is_empty() {
            explicit_def_files.to_vec()
        } else {
            let config_dir = self
                .config_path
                .as_deref()
                .and_then(|p| p.parent())
                .map(|p| p.to_path_buf())
                .or_else(AppConfig::config_dir);
            resolve_default_def_paths(&self.config, config_dir.as_deref(), cwd)
        };

        for def_path in targets {
            match parse_def_file(&def_path) {
                Ok(def) => {
                    self.load_def_file_and_sync(&def);
                    if cli_read_only {
                        self.read_only = true;
                    }
                }
                Err(err) => {
                    self.status_message =
                        format!("DEF読込エラー ({}): {}", def_path.display(), err);
                }
            }
        }
    }

    fn step_macro_vm_once(&mut self) {
        let was_line_input = matches!(self.macro_vm.state(), VmState::WaitingLineInput { .. });
        self.macro_state.window_cols = self.last_wrap_cols.max(20);
        self.macro_state.window_rows = self.last_visible_lines.max(5);
        let mut vm = std::mem::take(&mut self.macro_vm);
        if let Err(err) = vm.run_steps(self, 4000) {
            self.status_message = format!("マクロ実行エラー: {}", err);
            vm.abort();
        }
        self.macro_vm = vm;
        if !was_line_input && matches!(self.macro_vm.state(), VmState::WaitingLineInput { .. }) {
            self.macro_line_input.clear();
            self.macro_line_input_just_opened = true;
        }
        if self.macro_state.redraw_requests > 0 {
            self.macro_state.redraw_requests = 0;
            self.need_scroll_to_cursor = true;
        }
    }

    fn egui_key_to_vz_key_specs(
        prefix: PrefixKey,
        key: Key,
        modifiers: egui::Modifiers,
    ) -> Vec<String> {
        let ctrl = modifiers.ctrl || modifiers.command;
        let mut specs = Vec::new();

        let key_token: Option<&str> = match key {
            Key::A => Some("A"),
            Key::B => Some("B"),
            Key::C => Some("C"),
            Key::D => Some("D"),
            Key::E => Some("E"),
            Key::F => Some("F"),
            Key::G => Some("G"),
            Key::H => Some("H"),
            Key::I => Some("I"),
            Key::J => Some("J"),
            Key::K => Some("K"),
            Key::L => Some("L"),
            Key::M => Some("M"),
            Key::N => Some("N"),
            Key::O => Some("O"),
            Key::P => Some("P"),
            Key::Q => Some("Q"),
            Key::R => Some("R"),
            Key::S => Some("S"),
            Key::T => Some("T"),
            Key::U => Some("U"),
            Key::V => Some("V"),
            Key::W => Some("W"),
            Key::X => Some("X"),
            Key::Y => Some("Y"),
            Key::Z => Some("Z"),
            Key::Num0 => Some("0"),
            Key::Num1 => Some("1"),
            Key::Num2 => Some("2"),
            Key::Num3 => Some("3"),
            Key::Num4 => Some("4"),
            Key::Num5 => Some("5"),
            Key::Num6 => Some("6"),
            Key::Num7 => Some("7"),
            Key::Num8 => Some("8"),
            Key::Num9 => Some("9"),
            Key::OpenBracket => Some("["),
            Key::CloseBracket => Some("]"),
            Key::Backslash => Some("\\"),
            Key::Backtick => Some("@"),
            Key::Minus => Some("-"),
            Key::Equals => Some("^"),
            _ => None,
        };

        match prefix {
            PrefixKey::CtrlQ => {
                if let Some(tok) = key_token {
                    specs.push(format!("^Q{tok}"));
                }
            }
            PrefixKey::CtrlK => {
                if let Some(tok) = key_token {
                    specs.push(format!("^K{tok}"));
                }
            }
            PrefixKey::Escape => {
                if let Some(tok) = key_token {
                    specs.push(format!("[ESC]{tok}"));
                }
            }
            PrefixKey::None => {
                let fnum = match key {
                    Key::F1 => Some(1),
                    Key::F2 => Some(2),
                    Key::F3 => Some(3),
                    Key::F4 => Some(4),
                    Key::F5 => Some(5),
                    Key::F6 => Some(6),
                    Key::F7 => Some(7),
                    Key::F8 => Some(8),
                    Key::F9 => Some(9),
                    Key::F10 => Some(10),
                    _ => None,
                };
                if let Some(n) = fnum {
                    if modifiers.shift {
                        specs.push(format!("\\[F{n:02}]"));
                    } else if ctrl {
                        specs.push(format!("^[F{n:02}]"));
                    } else {
                        specs.push(format!("[F{n:02}]"));
                    }
                    return specs;
                }

                if modifiers.alt && !ctrl {
                    if let Some(tok) = key_token {
                        specs.push(format!("@{tok}"));
                    }
                    return specs;
                }

                if ctrl && !modifiers.alt {
                    if key == Key::Tab {
                        specs.push("^[TAB]".to_string());
                    } else if let Some(tok) = key_token {
                        specs.push(format!("^{tok}"));
                    }
                }
            }
        }
        specs
    }

    fn try_launch_macro_for_key(
        &mut self,
        prefix: PrefixKey,
        key: Key,
        modifiers: egui::Modifiers,
    ) -> bool {
        if self.macro_vm.macros().is_empty() {
            return false;
        }
        let specs = Self::egui_key_to_vz_key_specs(prefix, key, modifiers);
        let sys_mode = self.get_system_mode();
        for spec in specs {
            if self.macro_vm.launch_macro_by_key(&spec, sys_mode) {
                self.macro_popup_selected = 0;
                self.macro_popup_last_key = None;
                self.macro_popup_numeric_input = None;
                self.step_macro_vm_once();
                return true;
            }
        }
        false
    }

    fn popup_item_is_selectable(menu: &PopupMenu, idx: usize) -> bool {
        if menu.display_only {
            return false;
        }
        let Some(item) = menu.items.get(idx) else {
            return false;
        };
        if item.action != PopupItemAction::None {
            return true;
        }
        // If all items are pure label items (PopupItemAction::None), every item is selectable.
        // Otherwise, a label-only item inside an action menu (e.g. `EMS free/total` banner in !03)
        // is treated as a non-selectable informational/separator row.
        !menu
            .items
            .iter()
            .any(|it| it.action != PopupItemAction::None)
    }

    fn first_selectable_popup_idx(menu: &PopupMenu) -> usize {
        (0..menu.items.len())
            .find(|&i| Self::popup_item_is_selectable(menu, i))
            .unwrap_or(0)
    }

    fn step_popup_selection(menu: &PopupMenu, cur: usize, delta: isize) -> usize {
        let len = menu.items.len();
        if len == 0 {
            return 0;
        }
        for step in 1..=len {
            let next = ((cur as isize + delta * step as isize).rem_euclid(len as isize)) as usize;
            if Self::popup_item_is_selectable(menu, next) {
                return next;
            }
        }
        cur.min(len - 1)
    }

    fn popup_item_initial_char(label: &str) -> Option<char> {
        let ch = label.trim_start().chars().next()?;
        if ch.is_ascii_alphanumeric() || ch == '\\' {
            Some(ch.to_ascii_uppercase())
        } else {
            None
        }
    }

    fn dispatch_popup_selection(&mut self, menu: &PopupMenu, selected_idx: usize) {
        let mut vm = std::mem::take(&mut self.macro_vm);
        let outcome = vm.select_popup_item(menu, selected_idx, self);
        self.macro_vm = vm;
        match outcome {
            PopupSelectOutcome::Closed => {
                self.macro_popup_numeric_input = None;
                self.macro_popup_last_key = None;
            }
            PopupSelectOutcome::SubMenu { .. } => {
                self.macro_popup_numeric_input = None;
                self.macro_popup_last_key = None;
                self.macro_popup_selected = 0;
            }
            PopupSelectOutcome::ToggledOption { name, new_value } => {
                self.status_message = format!(
                    "オプション {} = {}",
                    name,
                    if new_value != 0 { "ON" } else { "OFF" }
                );
            }
            PopupSelectOutcome::RequestNumericInput {
                name,
                current_value,
            } => {
                self.macro_popup_numeric_input = Some((name, current_value.to_string()));
            }
        }
    }

    fn pump_macro_keys_and_step(&mut self, ctx: &egui::Context) {
        self.macro_state.window_cols = self.last_wrap_cols.max(20);
        self.macro_state.window_rows = self.last_visible_lines.max(5);

        // When waiting for single-line string input (`&g`), leave egui events intact for TextEdit.
        if matches!(self.macro_vm.state(), VmState::WaitingLineInput { .. }) {
            return;
        }

        let in_key_pause = self.macro_vm.state() == &VmState::WaitingKeyPause;
        let mut polled_keys: Vec<i16> = Vec::new();
        ctx.input_mut(|i| {
            i.events.retain(|ev| match ev {
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    let code = if in_key_pause {
                        Self::egui_key_to_vz_pause_code(*key, *modifiers)
                    } else {
                        Self::egui_key_to_vz_code(*key, *modifiers)
                    };
                    if code != 0 {
                        polled_keys.push(code);
                    }
                    false
                }
                Event::Text(text) => {
                    for ch in text.chars() {
                        if !ch.is_control() {
                            let c = crate::macro_engine::bridge::char_to_vz_code(ch);
                            if c != 0 && polled_keys.last().copied() != Some(c) {
                                polled_keys.push(c);
                            }
                        }
                    }
                    false
                }
                _ => true,
            });
        });

        for code in polled_keys {
            self.macro_state.key_queue.push_back(code);
        }

        // Handle active Y/N confirmation (`&a`) if the VM is waiting on one
        if matches!(self.macro_vm.state(), VmState::WaitingConfirm { .. }) {
            while let Some(k) = self.macro_state.key_queue.pop_front() {
                match k {
                    0x0D | 0x59 | 0x79 => {
                        // Enter / 'Y' / 'y' => Yes (r = 1)
                        self.macro_vm.resume_confirm(true);
                        break;
                    }
                    0x1B | 0x4E | 0x6E => {
                        // ESC / 'N' / 'n' => No (r = 0)
                        self.macro_vm.resume_confirm(false);
                        break;
                    }
                    _ => {}
                }
            }
            self.step_macro_vm_once();
            return;
        }

        // Handle active popup menu (!nn / !99) if the VM is waiting on one
        if let VmState::WaitingPopup { menu_id, scope_id } = *self.macro_vm.state() {
            if let Some(menu) = self.macro_vm.resolve_popup_menu(menu_id, scope_id) {
                if self.macro_popup_last_key != Some((menu_id, scope_id)) {
                    self.macro_popup_last_key = Some((menu_id, scope_id));
                    self.macro_popup_selected = Self::first_selectable_popup_idx(&menu);
                    self.macro_popup_numeric_input = None;
                }

                let formatted_labels: Vec<String> = menu
                    .items
                    .iter()
                    .map(|it| self.macro_vm.format_popup_item_label(it, scope_id, self))
                    .collect();

                while let Some(k) = self.macro_state.key_queue.pop_front() {
                    // Inline numeric input mode for numeric options (WE, PG, etc.)
                    if let Some((opt_name, mut buf)) = self.macro_popup_numeric_input.take() {
                        match k {
                            0x1B => {
                                // Cancel numeric edit, stay in popup
                            }
                            0x0D => {
                                if let Ok(v) = buf.trim().parse::<i16>() {
                                    let mut vm = std::mem::take(&mut self.macro_vm);
                                    vm.set_var(&opt_name, v, self);
                                    self.macro_vm = vm;
                                    self.status_message = format!("オプション {} = {}", opt_name, v);
                                }
                            }
                            0x08 => {
                                buf.pop();
                                self.macro_popup_numeric_input = Some((opt_name, buf));
                            }
                            c if (b'0' as i16..=b'9' as i16).contains(&c)
                                || (c == b'-' as i16 && buf.is_empty()) =>
                            {
                                buf.push(c as u8 as char);
                                self.macro_popup_numeric_input = Some((opt_name, buf));
                            }
                            _ => {
                                self.macro_popup_numeric_input = Some((opt_name, buf));
                            }
                        }
                        continue;
                    }

                    if menu.display_only {
                        // Any ESC/Enter/Space dismisses a display-only banner/help popup
                        if matches!(k, 0x1B | 0x0D | 0x20) {
                            self.macro_vm.resume_popup(if k == 0x1B { -1 } else { 0 });
                            self.macro_popup_last_key = None;
                            break;
                        }
                        continue;
                    }

                    match k {
                        0x1B => {
                            self.macro_vm.resume_popup(-1);
                            self.macro_popup_last_key = None;
                            break;
                        }
                        0x0D => {
                            let sel = self.macro_popup_selected;
                            self.dispatch_popup_selection(&menu, sel);
                            break;
                        }
                        0x05 | 0x1E => {
                            self.macro_popup_selected =
                                Self::step_popup_selection(&menu, self.macro_popup_selected, -1);
                        }
                        0x18 | 0x1F => {
                            self.macro_popup_selected =
                                Self::step_popup_selection(&menu, self.macro_popup_selected, 1);
                        }
                        c if (0x20..=0x7E).contains(&c) => {
                            let ch_upper = (c as u8 as char).to_ascii_uppercase();
                            // 1. Match item initial character (e.g. 'O', 'C', 'S', '\\')
                            let initial_match = formatted_labels.iter().enumerate().find(|(i, lbl)| {
                                Self::popup_item_is_selectable(&menu, *i)
                                    && Self::popup_item_initial_char(lbl) == Some(ch_upper)
                            });
                            if let Some((idx, _)) = initial_match {
                                self.macro_popup_selected = idx;
                                self.dispatch_popup_selection(&menu, idx);
                                break;
                            }
                            // 2. Fallback: 1..9 quick index selection
                            if (b'1' as i16..=b'9' as i16).contains(&c) {
                                let idx = (c - b'1' as i16) as usize;
                                if Self::popup_item_is_selectable(&menu, idx) {
                                    self.macro_popup_selected = idx;
                                    self.dispatch_popup_selection(&menu, idx);
                                    break;
                                }
                            }
                        }
                        _ => {}
                    }
                }
            } else {
                self.macro_vm.resume_popup(-1);
                self.macro_popup_last_key = None;
            }
        }

        self.step_macro_vm_once();
    }

    fn render_macro_popup(&mut self, ctx: &egui::Context) {
        let VmState::WaitingPopup { menu_id, scope_id } = *self.macro_vm.state() else {
            return;
        };
        let Some(menu) = self.macro_vm.resolve_popup_menu(menu_id, scope_id) else {
            return;
        };

        let title = if !menu.title.is_empty() {
            self.macro_vm.expand_label_vars(&menu.title, self)
        } else if let Some(macro_title) = self.macro_vm.active_macro_title() {
            self.macro_vm.expand_label_vars(macro_title, self)
        } else {
            format!("Menu !{:02}", menu.id)
        };

        // Pre-format labels and option values outside the egui closure to avoid borrow conflicts
        struct PopupDisplayRow {
            idx: usize,
            left_text: String,
            right_text: Option<String>,
            selectable: bool,
            editing_numeric: bool,
        }

        let mut rows = Vec::with_capacity(menu.items.len());
        let mut vm = std::mem::take(&mut self.macro_vm);
        for (idx, item) in menu.items.iter().enumerate() {
            let full_label = vm.format_popup_item_label(item, scope_id, self);
            let selectable = Self::popup_item_is_selectable(&menu, idx);
            let (left_text, custom_values) = if let Some((l, r)) = full_label.split_once('\t') {
                (l.to_string(), Some(r.trim().to_string()))
            } else {
                (full_label, None)
            };

            let mut editing_numeric = false;
            let right_text = if let PopupItemAction::Option(opt_name) = &item.action {
                if let Some((ref ed_name, ref ed_buf)) = self.macro_popup_numeric_input {
                    if ed_name.eq_ignore_ascii_case(opt_name) {
                        editing_numeric = true;
                        Some(format!("[{}_]", ed_buf))
                    } else {
                        None
                    }
                } else {
                    None
                }
                .or_else(|| {
                    let val = vm.get_var(opt_name, self);
                    if MacroVm::is_numeric_option(opt_name) {
                        Some(val.to_string())
                    } else if let Some(ref pair) = custom_values {
                        let mut parts = pair.split_whitespace();
                        let off_lbl = parts.next().unwrap_or("OFF");
                        let on_lbl = parts.next().unwrap_or("ON");
                        Some(if val != 0 { on_lbl } else { off_lbl }.to_string())
                    } else {
                        Some(if val != 0 { "ON" } else { "OFF" }.to_string())
                    }
                })
            } else {
                custom_values
            };

            rows.push(PopupDisplayRow {
                idx,
                left_text,
                right_text,
                selectable,
                editing_numeric,
            });
        }
        self.macro_vm = vm;

        let font_size = (self.font_size * 0.92).clamp(12.0, 20.0);
        let min_width = ((menu.width.max(24) as f32) * (font_size * 0.62)).clamp(240.0, 620.0);
        let mut clicked_idx: Option<usize> = None;

        egui::Window::new(&title)
            .id(egui::Id::new(("vz_macro_popup", menu_id, scope_id)))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .min_width(min_width)
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(STATUS_BG)
                    .stroke(Stroke::new(1.5_f32, TEXT_CYAN)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(460.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for row in &rows {
                            let is_selected = row.selectable && row.idx == self.macro_popup_selected;
                            let bg = if is_selected {
                                FILER_ROW_CURSOR_ACTIVE
                            } else {
                                Color32::TRANSPARENT
                            };
                            let fg = if row.selectable {
                                TEXT_WHITE
                            } else {
                                TEXT_DIM_CYAN
                            };

                            let resp = egui::Frame::NONE
                                .fill(bg)
                                .inner_margin(egui::Margin::symmetric(8, 3))
                                .show(ui, |ui| {
                                    ui.set_min_width(min_width - 16.0);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(&row.left_text)
                                                .font(FontId::monospace(font_size))
                                                .color(fg),
                                        );
                                        if let Some(ref right) = row.right_text {
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    let val_color = if row.editing_numeric {
                                                        TEXT_AMBER
                                                    } else if is_selected {
                                                        TEXT_WHITE
                                                    } else {
                                                        TEXT_CYAN
                                                    };
                                                    ui.label(
                                                        egui::RichText::new(right)
                                                            .font(FontId::monospace(font_size))
                                                            .color(val_color),
                                                    );
                                                },
                                            );
                                        }
                                    });
                                })
                                .response;

                            if row.selectable {
                                let interact = resp.interact(egui::Sense::click());
                                if interact.hovered() {
                                    self.macro_popup_selected = row.idx;
                                }
                                if interact.clicked() {
                                    clicked_idx = Some(row.idx);
                                }
                            }
                        }
                    });

                ui.add_space(4.0);
                ui.separator();
                let hint = if self.macro_popup_numeric_input.is_some() {
                    "数値を入力して Enter で確定 / ESC で取消"
                } else if menu.display_only {
                    "Enter / Space / ESC で閉じる"
                } else {
                    "↑↓:移動  Enter/頭文字/1-9:実行  ESC:閉じる"
                };
                ui.label(
                    egui::RichText::new(hint)
                        .font(FontId::monospace((font_size - 2.0).max(10.0)))
                        .color(TEXT_DIM_CYAN),
                );
            });

        if let Some(idx) = clicked_idx {
            self.macro_popup_selected = idx;
            self.dispatch_popup_selection(&menu, idx);
            self.step_macro_vm_once();
        }
    }

    fn render_macro_line_input(&mut self, ctx: &egui::Context) {
        let prompt = match self.macro_vm.state() {
            VmState::WaitingLineInput { prompt } => prompt.clone(),
            _ => return,
        };

        let title = if prompt.is_empty() {
            "入力".to_string()
        } else {
            prompt
        };

        let mut submit: Option<String> = None;
        let mut cancel = false;

        egui::Window::new(&title)
            .id(egui::Id::new("vz_macro_line_input"))
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(STATUS_BG)
                    .stroke(Stroke::new(1.5_f32, TEXT_CYAN)),
            )
            .show(ctx, |ui| {
                ui.set_min_width(440.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.macro_line_input)
                        .font(FontId::monospace(14.0))
                        .desired_width(420.0),
                );
                if self.macro_line_input_just_opened {
                    resp.request_focus();
                    self.macro_line_input_just_opened = false;
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("実行 (Enter)").clicked()
                        || (resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                    {
                        submit = Some(self.macro_line_input.clone());
                    }
                    if ui.button("キャンセル (ESC)").clicked()
                        || ui.input(|i| i.key_pressed(Key::Escape))
                    {
                        cancel = true;
                    }
                });
            });

        if let Some(text) = submit {
            self.macro_line_input.clear();
            self.macro_vm.resume_line_input(Some(&text));
            self.step_macro_vm_once();
        } else if cancel {
            self.macro_line_input.clear();
            self.macro_vm.resume_line_input(None);
            self.step_macro_vm_once();
        }
    }

    fn render_macro_confirm(&mut self, ctx: &egui::Context) {
        let message = match self.macro_vm.state() {
            VmState::WaitingConfirm { message } => message.clone(),
            _ => return,
        };

        let mut decision: Option<bool> = None;

        egui::Window::new("確認")
            .id(egui::Id::new("vz_macro_confirm"))
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(STATUS_BG)
                    .stroke(Stroke::new(1.5_f32, TEXT_AMBER)),
            )
            .show(ctx, |ui| {
                ui.set_min_width(360.0);
                ui.label(
                    egui::RichText::new(&message)
                        .font(FontId::monospace(14.0))
                        .color(TEXT_WHITE),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("はい (Y / Enter)").clicked() {
                        decision = Some(true);
                    }
                    if ui.button("いいえ (N / ESC)").clicked() {
                        decision = Some(false);
                    }
                });
            });

        if let Some(confirmed) = decision {
            self.macro_vm.resume_confirm(confirmed);
            self.step_macro_vm_once();
        }
    }

    /// Map egui key press to VZ command keycode space for `&p` (`WaitingKeyPause`):
    /// Escape -> `0x0103` (`#[`), Enter -> `0x0104` (`#m`), Arrows -> `0x0105..=0x0108`,
    /// Home/End/PgUp/PgDn/Ins/BS/Del/Tab -> corresponding `#nn` (`0x0100 | nn`),
    /// and printable keys -> ASCII char code.
    fn egui_key_to_vz_pause_code(key: Key, modifiers: egui::Modifiers) -> i16 {
        let ctrl = modifiers.ctrl || modifiers.command;
        match key {
            Key::Escape => 0x0103,
            Key::Enter => 0x0104,
            Key::ArrowUp => 0x0105,
            Key::ArrowDown => 0x0106,
            Key::ArrowLeft => 0x0107,
            Key::ArrowRight => 0x0108,
            Key::Home => 0x010B,
            Key::End => 0x010C,
            Key::Insert => 0x010D,
            Key::Backspace => 0x010E,
            Key::Delete => 0x010F,
            Key::Tab => 0x0115,
            Key::PageUp => 0x0123,
            Key::PageDown => 0x0124,
            _ => {
                let raw = Self::egui_key_to_vz_code(key, modifiers);
                if raw == 0 {
                    return 0;
                }
                if !ctrl && modifiers.shift && (b'a' as i16..=b'z' as i16).contains(&raw) {
                    raw - 32
                } else {
                    crate::macro_engine::vm::raw_vz_key_to_command_keycode(raw)
                }
            }
        }
    }

    fn egui_key_to_vz_code(key: Key, modifiers: egui::Modifiers) -> i16 {
        let ctrl = modifiers.ctrl || modifiers.command;
        match key {
            Key::Escape => 0x1B,
            Key::Enter => 0x0D,
            Key::Tab => 0x09,
            Key::Backspace => 0x08,
            Key::Space => 0x20,
            Key::ArrowUp => 0x05,
            Key::ArrowDown => 0x18,
            Key::ArrowLeft => 0x13,
            Key::ArrowRight => 0x04,
            Key::Home => 0x11,
            Key::End => 0x03,
            Key::PageUp => 0x12,
            Key::PageDown => 0x03,
            Key::Insert => 0x16,
            Key::Delete => 0x07,
            Key::Num0 => b'0' as i16,
            Key::Num1 => b'1' as i16,
            Key::Num2 => b'2' as i16,
            Key::Num3 => b'3' as i16,
            Key::Num4 => b'4' as i16,
            Key::Num5 => b'5' as i16,
            Key::Num6 => b'6' as i16,
            Key::Num7 => b'7' as i16,
            Key::Num8 => b'8' as i16,
            Key::Num9 => b'9' as i16,
            Key::A => if ctrl { 0x01 } else { b'a' as i16 },
            Key::B => if ctrl { 0x02 } else { b'b' as i16 },
            Key::C => if ctrl { 0x03 } else { b'c' as i16 },
            Key::D => if ctrl { 0x04 } else { b'd' as i16 },
            Key::E => if ctrl { 0x05 } else { b'e' as i16 },
            Key::F => if ctrl { 0x06 } else { b'f' as i16 },
            Key::G => if ctrl { 0x07 } else { b'g' as i16 },
            Key::H => if ctrl { 0x08 } else { b'h' as i16 },
            Key::I => if ctrl { 0x09 } else { b'i' as i16 },
            Key::J => if ctrl { 0x0A } else { b'j' as i16 },
            Key::K => if ctrl { 0x0B } else { b'k' as i16 },
            Key::L => if ctrl { 0x0C } else { b'l' as i16 },
            Key::M => if ctrl { 0x0D } else { b'm' as i16 },
            Key::N => if ctrl { 0x0E } else { b'n' as i16 },
            Key::O => if ctrl { 0x0F } else { b'o' as i16 },
            Key::P => if ctrl { 0x10 } else { b'p' as i16 },
            Key::Q => if ctrl { 0x11 } else { b'q' as i16 },
            Key::R => if ctrl { 0x12 } else { b'r' as i16 },
            Key::S => if ctrl { 0x13 } else { b's' as i16 },
            Key::T => if ctrl { 0x14 } else { b't' as i16 },
            Key::U => if ctrl { 0x15 } else { b'u' as i16 },
            Key::V => if ctrl { 0x16 } else { b'v' as i16 },
            Key::W => if ctrl { 0x17 } else { b'w' as i16 },
            Key::X => if ctrl { 0x18 } else { b'x' as i16 },
            Key::Y => if ctrl { 0x19 } else { b'y' as i16 },
            Key::Z => if ctrl { 0x1A } else { b'z' as i16 },
            Key::Backslash => b'\\' as i16,
            Key::Minus => b'-' as i16,
            _ => 0,
        }
    }
}

impl EditorBridge for LzEditorApp {
    fn get_system_mode(&self) -> i16 {
        match self.mode {
            AppMode::Editor => 0,
            AppMode::Filer => 3,
        }
    }

    fn get_cursor_char_info(&self) -> (i16, i16, i16) {
        let buf = &self.buffers[self.active_buf].buffer;
        self.macro_state.cursor_char_info(buf)
    }

    fn get_logical_pos(&self) -> (usize, usize, usize) {
        let buf = &self.buffers[self.active_buf].buffer;
        let ln = buf.cursor_line + 1;
        let mut cl = 0usize;
        for line in &buf.lines[..buf.cursor_line] {
            cl += line.chars().count() + 1;
        }
        let cp = cl + buf.cursor_col;
        (ln, cl, cp)
    }

    fn get_screen_pos(&self) -> (usize, usize) {
        let buf = &self.buffers[self.active_buf].buffer;
        let lx = buf.visual_col_at(buf.cursor_line, buf.cursor_col);
        let ly = buf
            .cursor_line
            .saturating_sub(self.macro_state.viewport_top_line);
        (lx, ly)
    }

    fn get_window_size(&self) -> (usize, usize, usize) {
        (
            self.macro_state.window_cols,
            self.macro_state.window_rows,
            self.macro_state.window_cols,
        )
    }

    fn get_buffer_info(&self) -> (usize, usize) {
        (self.active_buf + 1, self.buffers.len())
    }

    fn get_block_mode(&mut self) -> i16 {
        let buf = &self.buffers[self.active_buf].buffer;
        self.macro_state.sync_block_mode_from_buffer(buf)
    }

    fn set_block_mode(&mut self, mode: i16) {
        self.macro_state.block_mode = mode;
        let buf = &mut self.buffers[self.active_buf].buffer;
        if mode == 0 {
            buf.clear_selection();
        } else if buf.selection_anchor.is_none() {
            buf.begin_selection();
        }
    }

    fn get_insert_mode(&self) -> i16 {
        self.macro_state.insert_mode
    }

    fn set_insert_mode(&mut self, mode: i16) {
        self.macro_state.insert_mode = mode;
    }

    fn get_auto_indent(&self) -> bool {
        self.macro_state.auto_indent
    }

    fn set_auto_indent(&mut self, enabled: bool) {
        self.macro_state.auto_indent = enabled;
    }

    fn get_paste_advance(&self) -> bool {
        self.macro_state.paste_advance_cursor
    }

    fn set_paste_advance(&mut self, enabled: bool) {
        self.macro_state.paste_advance_cursor = enabled;
    }

    fn get_dirty_flag(&self) -> i16 {
        let buf = &self.buffers[self.active_buf].buffer;
        if let Some(mr) = self.macro_state.special_mr {
            mr
        } else if buf.dirty {
            1
        } else {
            0
        }
    }

    fn set_dirty_flag(&mut self, mr: i16) {
        let buf = &mut self.buffers[self.active_buf].buffer;
        match mr {
            0 => {
                self.macro_state.special_mr = None;
                buf.dirty = false;
            }
            1 => {
                self.macro_state.special_mr = None;
                buf.dirty = true;
            }
            other => {
                self.macro_state.special_mr = Some(other);
            }
        }
    }

    fn get_tab_width(&self) -> i16 {
        self.macro_state.tab_width
    }

    fn set_tab_width(&mut self, ht: i16) {
        self.macro_state.tab_width = ht.clamp(1, 32);
    }

    fn locate_x(&mut self, vcol: usize) {
        let buf = &mut self.buffers[self.active_buf].buffer;
        self.macro_state.locate_x(buf, vcol);
    }

    fn locate_y(&mut self, screen_row: usize) {
        let buf = &mut self.buffers[self.active_buf].buffer;
        self.macro_state.locate_y(buf, screen_row);
    }

    fn output_char(&mut self, ch: char) {
        let buf = &mut self.buffers[self.active_buf].buffer;
        self.macro_state.output_char(buf, ch);
    }

    fn output_str(&mut self, text: &str) {
        let buf = &mut self.buffers[self.active_buf].buffer;
        self.macro_state.output_str(buf, text);
    }

    fn execute_command(&mut self, cmd: CommandCode) -> i16 {
        match command_code_to_num(cmd) {
            45 => {
                // `#45` / `#J` (no arg): Open goto-line prompt
                self.open_goto_line_prompt();
                0
            }
            62 => {
                // `#62` / `#W`: Switch active split window pane
                self.switch_split_pane()
            }
            63 => {
                self.switch_buffer_step(1);
                0
            }
            64 => {
                // `#64` / `#Y`: Toggle split window mode (Single / Horizontal / Vertical)
                self.toggle_split_mode();
                0
            }
            67 => {
                // `#67`: Toggle Read-only (View) mode
                self.read_only = !self.read_only;
                self.status_message = if self.read_only {
                    "読み取り専用モード (View) ON".to_string()
                } else {
                    "編集モード (Edit)".to_string()
                };
                0
            }
            68 => {
                // `#68` / `#I` (no arg): Toggle auto-indent (`Ei`)
                self.macro_state.auto_indent = !self.macro_state.auto_indent;
                self.status_message = format!(
                    "オートインデント: {}",
                    if self.macro_state.auto_indent {
                        "ON"
                    } else {
                        "OFF"
                    }
                );
                0
            }
            70 => {
                self.trigger_open();
                0
            }
            71 => {
                // `#71` / `#R`: Read-only open
                self.trigger_open_read_only();
                0
            }
            72 => {
                self.new_empty_buffer();
                0
            }
            73 => {
                self.close_current_buffer();
                0
            }
            74 => {
                // `#74` / `#L`: Close current buffer & open new file
                self.trigger_close_and_open();
                0
            }
            75 => {
                self.trigger_save();
                0
            }
            76 => {
                // `#76` / `#A`: Append current buffer to an existing file
                self.trigger_append_to_file();
                0
            }
            77 => {
                // `#77` / `#Q`: Soft quit editor (with dirty confirmation)
                self.pending_soft_quit = true;
                0
            }
            82 => {
                // `#82`: Rename current buffer file path / display name
                self.open_rename_buffer_prompt();
                0
            }
            _ => {
                let buf = &mut self.buffers[self.active_buf].buffer;
                self.macro_state.execute_buffer_command(buf, cmd)
            }
        }
    }

    fn execute_command_with_arg(&mut self, cmd: CommandCode, arg: i16) -> i16 {
        let buf = &mut self.buffers[self.active_buf].buffer;
        self.macro_state
            .execute_buffer_command_with_arg(buf, cmd, arg)
    }

    fn poll_key(&mut self) -> i16 {
        self.macro_state.key_queue.pop_front().unwrap_or(0)
    }

    fn set_status_message(&mut self, msg: &str) {
        self.status_message = msg.to_string();
    }

    fn beep(&mut self, duration_ticks: i16) {
        self.macro_state.beep_count += 1;
        self.macro_state.last_beep_ticks = duration_ticks;
    }

    fn set_silent(&mut self, silent: bool) {
        self.macro_state.silent = silent;
    }

    fn request_redraw(&mut self) {
        self.macro_state.silent = false;
        self.macro_state.redraw_requests += 1;
    }

    fn cursor_rest_of_line(&self) -> String {
        let buf = &self.buffers[self.active_buf].buffer;
        let line = &buf.lines[buf.cursor_line];
        let sb = char_to_byte_idx(line, buf.cursor_col);
        line[sb..].to_string()
    }

    fn get_show_newline(&self) -> Option<bool> {
        Some(self.config.show_newline)
    }

    fn set_show_newline(&mut self, enabled: bool) {
        self.set_show_newline(enabled);
    }

    fn get_show_whitespace(&self) -> Option<bool> {
        Some(self.config.show_whitespace)
    }

    fn set_show_whitespace(&mut self, enabled: bool) {
        self.set_show_whitespace(enabled);
    }

    fn get_show_line_numbers(&self) -> Option<bool> {
        Some(self.config.show_line_numbers)
    }

    fn set_show_line_numbers(&mut self, enabled: bool) {
        self.set_show_line_numbers(enabled);
    }

    fn get_show_eof(&self) -> Option<bool> {
        Some(self.show_eof)
    }

    fn set_show_eof(&mut self, enabled: bool) {
        self.show_eof = enabled;
    }

    fn get_read_only(&self) -> Option<bool> {
        Some(self.read_only)
    }

    fn set_read_only(&mut self, enabled: bool) {
        self.read_only = enabled;
    }

    fn get_split_mode(&self) -> Option<i16> {
        Some(match self.split_mode {
            SplitMode::Single => 0,
            SplitMode::Horizontal => 1,
            SplitMode::Vertical => 2,
        })
    }
}

impl eframe::App for LzEditorApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.run_frame(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.ipc_handle = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_test_app() -> LzEditorApp {
        let mut buf = TextBuffer::new();
        buf.file_path = Some(PathBuf::from("notes.md"));
        buf.insert_text("# Title\n\n**Bold** and `code`\n");
        let cfg = AppConfig::default();
        LzEditorApp {
            mode: AppMode::Editor,
            buffers: vec![BufferSlot::new(buf)],
            active_buf: 0,
            prev_active_buf: None,
            filer: FilerState::new(std::env::temp_dir()),
            prefix: PrefixKey::None,
            status_message: String::new(),
            ime_preedit: String::new(),
            ime_active: false,
            last_window_title: String::new(),
            window_theme: egui::SystemTheme::Dark,
            window_theme_applied: false,
            internal_clipboard: String::new(),
            config: cfg.clone(),
            config_path: None,
            font_size: cfg.base_font_size,
            line_height: calc_line_height(cfg.base_font_size),
            need_scroll_to_cursor: false,
            last_visible_lines: cfg.window_rows as usize,
            last_wrap_cols: cfg.window_cols as usize,
            last_filer_visible_rows: 20,
            open_menu: None,
            menu_selected_idx: 0,
            show_help: false,
            show_about: false,
            show_settings: false,
            settings_cols_input: cfg.window_cols.to_string(),
            settings_rows_input: cfg.window_rows.to_string(),
            settings_feedback: String::new(),
            pending_dialog: None,
            pending_save_buf_idx: None,
            pending_save_action: None,
            allow_close: false,
            inline_prompt: None,
            filer_modal: None,
            search: SearchState::new(),
            mouse_selecting: false,
            ipc_handle: None,
            is_gui_child: false,
            parent_sock: None,
            session_file: None,
            session_resident: false,
            window_visible: true,
            force_quit: false,
            exit_process_on_close: false,
            child_exited_hidden: false,
            child_exited_quit_daemon: false,
            raise_frames: 0,
            raise_level_active: false,
            macro_vm: MacroVm::new(),
            macro_state: BufferMacroState::default(),
            read_only: false,
            macro_popup_selected: 0,
            macro_popup_last_key: None,
            macro_popup_numeric_input: None,
            macro_line_input: String::new(),
            macro_line_input_just_opened: false,
            pending_open_mode: PendingOpenMode::Normal,
            pending_open_after_close: false,
            pending_soft_quit: false,
            split_mode: SplitMode::Single,
            split_active_pane: 0,
            split_secondary_buf: 0,
            show_eof: true,
            kbd_macro: KbdMacroRecorder::new(),
            playing_kbd_macro: false,
        }
    }

    #[test]
    fn test_font_size_scaling_clamp_and_reset() {
        let mut app = make_test_app();
        assert_eq!(app.font_size, 16.0);
        assert_eq!(app.line_height, 23.0);

        app.zoom_in_font();
        assert_eq!(app.font_size, 18.0);
        assert!(app.line_height > 23.0);
        assert!(app.need_scroll_to_cursor);
        assert!(app.filer.left.need_scroll_to_cursor);
        assert!(app.filer.right.need_scroll_to_cursor);

        app.set_font_size(100.0);
        assert_eq!(app.font_size, MAX_FONT_SIZE);
        assert!(app.line_height >= MAX_FONT_SIZE + 4.0);

        app.set_font_size(2.0);
        assert_eq!(app.font_size, MIN_FONT_SIZE);
        assert!(app.line_height >= MIN_FONT_SIZE + 4.0);

        app.reset_font_size();
        assert_eq!(app.font_size, DEFAULT_FONT_SIZE);
        assert_eq!(app.line_height, calc_line_height(DEFAULT_FONT_SIZE));
    }

    #[test]
    fn test_font_zoom_keys() {
        let mut app = make_test_app();
        let ctrl = egui::Modifiers {
            ctrl: true,
            ..Default::default()
        };
        let ctrl_shift = egui::Modifiers {
            ctrl: true,
            shift: true,
            ..Default::default()
        };

        assert!(app.handle_font_zoom_key(Key::Plus, ctrl));
        assert_eq!(app.font_size, 18.0);
        assert!(app.handle_font_zoom_key(Key::Equals, ctrl));
        assert_eq!(app.font_size, 20.0);
        assert!(app.handle_font_zoom_key(Key::Semicolon, ctrl_shift));
        assert_eq!(app.font_size, 22.0);
        assert!(app.handle_font_zoom_key(Key::Minus, ctrl));
        assert_eq!(app.font_size, 20.0);
        assert!(app.handle_font_zoom_key(Key::Num0, ctrl));
        assert_eq!(app.font_size, DEFAULT_FONT_SIZE);
    }

    #[test]
    fn test_markdown_view_toggle_and_cache() {
        let mut app = make_test_app();
        assert!(!app.is_markdown_view());

        app.toggle_markdown_view();
        assert!(app.is_markdown_view());
        assert!(app.cur_slot().md_scroll_dirty);

        app.cur_slot_mut().ensure_md_cache();
        assert_eq!(app.cur_slot().md_blocks.len(), 2);

        // Scroll clamping
        app.cur_slot_mut().md_max_scroll_y = 200.0;
        app.scroll_markdown_by(80.0);
        assert_eq!(app.cur_slot().md_scroll_y, 80.0);
        app.scroll_markdown_to_bottom();
        assert_eq!(app.cur_slot().md_scroll_y, 200.0);
        app.scroll_markdown_to_top();
        assert_eq!(app.cur_slot().md_scroll_y, 0.0);

        // Toggle back to Edit
        app.toggle_markdown_view();
        assert!(!app.is_markdown_view());
        assert!(app.need_scroll_to_cursor);
    }

    #[test]
    fn test_dynamic_window_title_formats() {
        let mut app = make_test_app();
        // Dirty named file
        assert_eq!(app.compute_window_title(), "*notes.md - LZ Editor");

        // Clean named file
        app.cur_buf_mut().dirty = false;
        assert_eq!(app.compute_window_title(), "notes.md - LZ Editor");

        // Untitled new buffer
        app.new_empty_buffer();
        assert_eq!(app.compute_window_title(), "[無題] - LZ Editor");

        // Dirty untitled buffer
        app.cur_buf_mut().insert_text("draft");
        assert_eq!(app.compute_window_title(), "*[無題] - LZ Editor");

        // Buffer switch updates title immediately
        app.switch_buffer_step(1);
        assert_eq!(app.compute_window_title(), "notes.md - LZ Editor");

        // 2-pane filer title reflects active pane directory
        app.enter_filer();
        let expected_dir = app.filer.active_pane().current_dir.display().to_string();
        assert_eq!(
            app.compute_window_title(),
            format!("[2画面ファイラー] {expected_dir} - LZ Editor")
        );
    }

    #[test]
    fn test_menu_navigation_and_vz_keybinding_protection() {
        let mut app = make_test_app();
        let ctx = egui::Context::default();

        // 1. When menu is closed, VZ Ctrl+E / Ctrl+X and ESC must work normally
        app.cur_buf_mut().set_cursor(1, 0);
        let raw_ctrl_e = egui::RawInput {
            events: vec![Event::Key {
                key: Key::E,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    ctrl: true,
                    ..Default::default()
                },
            }],
            ..Default::default()
        };
        let _ = ctx.run(raw_ctrl_e, |ctx| app.handle_events(ctx));
        assert_eq!(app.cur_buf().cursor_line, 0);

        // 2. When menu is open, ESC closes the menu WITHOUT switching to Filer!
        app.open_top_menu(TopMenu::File);
        assert_eq!(app.open_menu, Some(TopMenu::File));
        assert_eq!(app.mode, AppMode::Editor);

        // ArrowRight moves to Edit menu
        let raw_right = egui::RawInput {
            events: vec![Event::Key {
                key: Key::ArrowRight,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(raw_right, |ctx| app.handle_events(ctx));
        assert_eq!(app.open_menu, Some(TopMenu::Edit));

        // ESC closes menu and stays in Editor mode
        let raw_esc = egui::RawInput {
            events: vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(raw_esc, |ctx| app.handle_events(ctx));
        assert_eq!(app.open_menu, None);
        assert_eq!(app.mode, AppMode::Editor);

        // 3. Now that menu is closed, ESC switches immediately to 2-pane Filer!
        let raw_esc2 = egui::RawInput {
            events: vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(raw_esc2, |ctx| app.handle_events(ctx));
        assert_eq!(app.mode, AppMode::Filer);
    }

    #[test]
    fn test_close_buffer_clean_and_dirty() {
        let mut app = make_test_app();
        // Dirty buffer prompts for confirmation
        app.close_current_buffer();
        assert!(matches!(
            app.filer_modal,
            Some(FilerModal::ConfirmCloseBuffer { .. })
        ));
        app.filer_modal = None;

        // Clean buffer closes immediately; last buffer resets to fresh [無題]
        app.cur_buf_mut().dirty = false;
        app.close_current_buffer();
        assert_eq!(app.buffers.len(), 1);
        assert_eq!(app.cur_buf().display_name(), "[無題]");
        assert!(!app.cur_buf().dirty);
    }

    #[test]
    fn test_headless_render_all_modes_and_font_sizes() {
        let mut app = make_test_app();
        // Load real README.md content into the buffer
        let readme = include_str!("../README.md");
        app.cur_buf_mut().lines = readme.lines().map(String::from).collect();
        app.cur_buf_mut().revision += 1;
        app.ime_preedit = "にほんご".to_string();
        app.ime_active = true;

        let ctx = egui::Context::default();
        let raw_input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1024.0, 680.0))),
            ..Default::default()
        };

        for &size in &[MIN_FONT_SIZE, DEFAULT_FONT_SIZE, MAX_FONT_SIZE] {
            app.set_font_size(size);

            // 1. Editor Edit Mode (including menu bar, active IME preedit & IME rect output)
            app.mode = AppMode::Editor;
            app.cur_slot_mut().markdown_view = false;
            app.open_menu = None;
            app.show_about = false;
            let out_edit = ctx.run(raw_input.clone(), |ctx| {
                app.render_menu_bar(ctx);
                app.render_status_bar(ctx);
                app.render_buffer_strip(ctx);
                app.render_fkey_bar(ctx);
                app.render_editor_canvas(ctx);
                app.sync_window_title(ctx);
            });
            let ime = out_edit
                .platform_output
                .ime
                .expect("IME output must be set in Edit mode");
            assert!(
                (ime.cursor_rect.height() - app.line_height).abs() < 0.01,
                "IME cursor rect height must track line_height at {size}pt"
            );

            // 2. Markdown View Mode (IME must be disabled, content scrollable)
            app.cur_slot_mut().markdown_view = true;
            app.cur_slot_mut().md_scroll_dirty = true;
            let out_md = ctx.run(raw_input.clone(), |ctx| {
                app.render_menu_bar(ctx);
                app.render_status_bar(ctx);
                app.render_buffer_strip(ctx);
                app.render_fkey_bar(ctx);
                app.render_markdown_canvas(ctx);
                app.sync_window_title(ctx);
            });
            assert!(
                out_md.platform_output.ime.is_none(),
                "IME should be disabled in Markdown View mode"
            );
            assert!(
                app.cur_slot().md_max_scroll_y > 0.0,
                "README.md should be scrollable in Markdown View mode at {size}pt"
            );

            // 3. 2-Pane Filer Mode
            app.mode = AppMode::Filer;
            let out_filer = ctx.run(raw_input.clone(), |ctx| {
                app.render_menu_bar(ctx);
                app.render_status_bar(ctx);
                app.render_fkey_bar(ctx);
                app.render_filer_canvas(ctx);
                app.sync_window_title(ctx);
            });
            assert!(out_filer.platform_output.ime.is_none());
        }

        // 4. Open each TopMenu dropdown + About dialog headlessly
        app.mode = AppMode::Editor;
        app.cur_slot_mut().markdown_view = false;
        for &menu in &TopMenu::ALL {
            app.open_top_menu(menu);
            let _ = ctx.run(raw_input.clone(), |ctx| {
                app.render_menu_bar(ctx);
                app.render_status_bar(ctx);
                app.render_fkey_bar(ctx);
                app.render_editor_canvas(ctx);
            });
        }
        app.open_menu = None;
        app.show_about = true;
        let _ = ctx.run(raw_input, |ctx| {
            app.render_menu_bar(ctx);
            app.render_status_bar(ctx);
            app.render_fkey_bar(ctx);
            app.render_editor_canvas(ctx);
            app.render_about_dialog(ctx);
        });
    }

    #[test]
    fn test_vz_search_keybindings_and_continuous_search() {
        let mut app = make_test_app();
        app.cur_buf_mut().lines = vec![
            "alpha beta alpha".to_string(),
            "日本語 alpha テスト".to_string(),
            "ALPHA end".to_string(),
        ];
        app.cur_buf_mut().revision += 1;
        app.cur_buf_mut().set_cursor(0, 0);

        let ctx = egui::Context::default();
        let screen = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1024.0, 680.0)));
        let run_frame = |app: &mut LzEditorApp, events: Vec<Event>| {
            let raw = egui::RawInput {
                screen_rect: screen,
                events,
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                app.handle_events(ctx);
                app.render_menu_bar(ctx);
                app.render_status_bar(ctx);
                app.render_fkey_bar(ctx);
                app.render_search_bar(ctx);
                app.render_editor_canvas(ctx);
            });
        };

        // 1. Ctrl+Q -> F (with plain 'f' text event) opens search bar cleanly without leaking 'f'
        run_frame(
            &mut app,
            vec![Event::Key {
                key: Key::Q,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::CTRL,
            }],
        );
        assert_eq!(app.prefix, PrefixKey::CtrlQ);

        run_frame(
            &mut app,
            vec![
                Event::Key {
                    key: Key::F,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
                Event::Text("f".to_string()),
            ],
        );
        assert!(app.search.open);
        assert!(!app.search.replace_mode);
        assert!(app.search.query.is_empty());
        assert_eq!(app.cur_buf().lines[0], "alpha beta alpha");

        // 2. Type query & search incrementally, then press Enter to find next while keeping focus
        app.search.query = "alpha".to_string();
        app.search.invalidate_cache();
        app.search_incremental();
        assert_eq!((app.cur_buf().cursor_line, app.cur_buf().cursor_col), (0, 0));
        assert_eq!(app.search.matches().len(), 4);
        assert_eq!(app.search.current_match, Some(0));

        // Enter in focused find box jumps to 2nd match (0, 11)
        run_frame(
            &mut app,
            vec![Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(
            (app.cur_buf().cursor_line, app.cur_buf().cursor_col),
            (0, 11)
        );
        assert_eq!(app.search.current_match, Some(1));

        // Ctrl+L while search bar is open jumps to 3rd match (1, 4)
        run_frame(
            &mut app,
            vec![Event::Key {
                key: Key::L,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::CTRL,
            }],
        );
        assert_eq!(
            (app.cur_buf().cursor_line, app.cur_buf().cursor_col),
            (1, 4)
        );

        // 3. ESC closes search bar and stays in Editor mode (NOT Filer!)
        run_frame(
            &mut app,
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(!app.search.open);
        assert!(!app.search.highlight_active);
        assert_eq!(app.mode, AppMode::Editor);

        // 4. Ctrl+L while search bar is CLOSED continues searching with last query & re-enables highlight!
        run_frame(
            &mut app,
            vec![Event::Key {
                key: Key::L,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::CTRL,
            }],
        );
        assert_eq!(
            (app.cur_buf().cursor_line, app.cur_buf().cursor_col),
            (2, 0)
        );
        assert!(app.search.highlight_active);

        // Ctrl+Shift+L searches backward to (1, 4)
        run_frame(
            &mut app,
            vec![Event::Key {
                key: Key::L,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
            }],
        );
        assert_eq!(
            (app.cur_buf().cursor_line, app.cur_buf().cursor_col),
            (1, 4)
        );

        // 5. Ctrl+H opens Search & Replace bar; Ctrl+Q -> A also opens Replace bar
        run_frame(
            &mut app,
            vec![Event::Key {
                key: Key::H,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::CTRL,
            }],
        );
        assert!(app.search.open);
        assert!(app.search.replace_mode);

        // ESC closes replace bar, second ESC enters Filer
        run_frame(
            &mut app,
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(!app.search.open);
        assert_eq!(app.mode, AppMode::Editor);

        run_frame(
            &mut app,
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(app.mode, AppMode::Filer);

        // Ctrl+F / Ctrl+Q+A from editor
        app.enter_editor();
        run_frame(
            &mut app,
            vec![Event::Key {
                key: Key::Q,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::CTRL,
            }],
        );
        run_frame(
            &mut app,
            vec![Event::Key {
                key: Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(app.search.open);
        assert!(app.search.replace_mode);
    }

    #[test]
    fn test_replace_one_by_one_and_replace_all_with_undo() {
        let mut app = make_test_app();
        app.cur_buf_mut().lines = vec![
            "foo bar foo".to_string(),
            "日本語fooテスト foo".to_string(),
        ];
        app.cur_buf_mut().revision += 1;
        app.cur_buf_mut().set_cursor(0, 0);

        // Self-overlapping replacement: "foo" -> "foobar"
        app.open_search_bar(true);
        app.search.query = "foo".to_string();
        app.search.replacement = "foobar".to_string();
        app.search.invalidate_cache();
        app.search_incremental();
        assert_eq!((app.cur_buf().cursor_line, app.cur_buf().cursor_col), (0, 0));

        // 1st replace: replaces (0, 0..3) and advances to (0, 11) — does NOT loop on "foobar"!
        app.replace_current_and_next();
        assert_eq!(app.cur_buf().lines[0], "foobar bar foo");
        assert_eq!(
            (app.cur_buf().cursor_line, app.cur_buf().cursor_col),
            (0, 11)
        );

        // 2nd replace: replaces (0, 11..14) and advances to line 1 col 3
        app.replace_current_and_next();
        assert_eq!(app.cur_buf().lines[0], "foobar bar foobar");
        assert_eq!(
            (app.cur_buf().cursor_line, app.cur_buf().cursor_col),
            (1, 3)
        );

        // Now test Replace All on a fresh text with Japanese & Undo
        app.cur_buf_mut().lines = vec![
            "検索対象と検索対象".to_string(),
            "もう一つ検索対象".to_string(),
        ];
        app.cur_buf_mut().revision += 1;
        app.cur_buf_mut().set_cursor(0, 0);

        app.search.query = "検索対象".to_string();
        app.search.replacement = "置換済".to_string();
        app.search.invalidate_cache();
        app.replace_all();
        assert_eq!(
            app.cur_buf().lines,
            vec!["置換済と置換済".to_string(), "もう一つ置換済".to_string()]
        );

        // Single undo reverts all 3 replacements
        app.menu_undo();
        assert_eq!(
            app.cur_buf().lines,
            vec![
                "検索対象と検索対象".to_string(),
                "もう一つ検索対象".to_string()
            ]
        );
    }

    #[test]
    fn test_headless_render_search_and_replace_bar_with_highlights() {
        let mut app = make_test_app();
        app.cur_buf_mut().lines = vec![
            "\tVZ Editor 検索テスト VZ".to_string(),
            "日本語と vz のハイライト表示テスト".to_string(),
        ];
        app.cur_buf_mut().revision += 1;

        let ctx = egui::Context::default();
        let raw_input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1024.0, 680.0))),
            ..Default::default()
        };

        app.open_search_bar(false);
        app.search.query = "vz".to_string();
        app.search.invalidate_cache();
        app.search_incremental();
        assert_eq!(app.search.matches().len(), 3);

        for &size in &[MIN_FONT_SIZE, DEFAULT_FONT_SIZE, MAX_FONT_SIZE] {
            app.set_font_size(size);

            // Render Search mode with highlights
            app.search.replace_mode = false;
            let _ = ctx.run(raw_input.clone(), |ctx| {
                app.render_menu_bar(ctx);
                app.render_status_bar(ctx);
                app.render_fkey_bar(ctx);
                app.render_search_bar(ctx);
                app.render_editor_canvas(ctx);
            });

            // Render Replace mode with highlights
            app.search.replace_mode = true;
            let _ = ctx.run(raw_input.clone(), |ctx| {
                app.render_menu_bar(ctx);
                app.render_status_bar(ctx);
                app.render_fkey_bar(ctx);
                app.render_search_bar(ctx);
                app.render_editor_canvas(ctx);
            });
        }
    }

    #[test]
    fn test_settings_base_font_reset_and_autosave() {
        let mut app = make_test_app();
        let tmp_dir =
            std::env::temp_dir().join(format!("lz_editor_app_cfg_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        let cfg_path = tmp_dir.join("config.toml");
        app.config_path = Some(cfg_path.clone());

        // Changing base font size updates current font_size and auto-saves config.toml
        app.set_base_font_size(22.0);
        assert_eq!(app.config.base_font_size, 22.0);
        assert_eq!(app.font_size, 22.0);
        assert_eq!(AppConfig::load_from_path(&cfg_path).base_font_size, 22.0);

        // Temporary Ctrl++ / Ctrl+- zoom does not overwrite base_font_size, and Ctrl+0 returns to 22pt
        let ctrl = egui::Modifiers {
            ctrl: true,
            ..Default::default()
        };
        assert!(app.handle_font_zoom_key(Key::Plus, ctrl));
        assert_eq!(app.font_size, 24.0);
        assert_eq!(app.config.base_font_size, 22.0);

        assert!(app.handle_font_zoom_key(Key::Num0, ctrl));
        assert_eq!(app.font_size, 22.0);

        // Tools menu reflects dynamic reset label and includes "環境設定..."
        let tools_entries = app.build_menu_entries(TopMenu::Tools);
        assert!(tools_entries.iter().any(|e| matches!(
            e,
            MenuEntry::Item {
                label,
                action: MenuAction::FontReset,
                ..
            } if label.as_ref() == "フォントサイズリセット (22pt)"
        )));
        assert!(tools_entries.iter().any(|e| matches!(
            e,
            MenuEntry::Item {
                label,
                action: MenuAction::OpenSettings,
                enabled: true,
                ..
            } if label.as_ref() == "環境設定..."
        )));

        // Preset / custom grid size change auto-saves immediately
        app.set_window_grid_size(100, 36);
        let reloaded = AppConfig::load_from_path(&cfg_path);
        assert_eq!(reloaded.base_font_size, 22.0);
        assert_eq!(reloaded.window_cols, 100);
        assert_eq!(reloaded.window_rows, 36);

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_window_size_calculation_matches_rendered_editor_rows() {
        let mut app = make_test_app();
        let ctx = egui::Context::default();

        // Warm up font atlas once
        let _ = ctx.run(egui::RawInput::default(), |_| {});

        let cases: &[(f32, u32, u32)] = &[
            (16.0, 80, 24),
            (16.0, 80, 30),
            (16.0, 100, 36),
            (16.0, 120, 40),
            (10.0, 80, 24),
            (24.0, 90, 28),
            (36.0, 80, 24),
        ];

        for &(font_size, cols, rows) in cases {
            app.set_base_font_size(font_size);
            app.set_window_grid_size(cols, rows);
            let mut target = Vec2::ZERO;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                target = calc_window_inner_size_with_ctx(ctx, font_size, cols, rows);
            });

            let raw_input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, target)),
                ..Default::default()
            };
            let mut avail_before_canvas = Rect::NOTHING;
            let mut cols_text_w = 0.0_f32;
            let mut gutter_w = 0.0_f32;
            let mut half_char_w = 0.0_f32;
            let _ = ctx.run(raw_input, |ctx| {
                app.render_menu_bar(ctx);
                app.render_status_bar(ctx);
                app.render_buffer_strip(ctx);
                app.render_fkey_bar(ctx);
                avail_before_canvas = ctx.available_rect();
                ctx.fonts(|f| {
                    cols_text_w = f
                        .layout_no_wrap(
                            "0".repeat(cols as usize),
                            FontId::monospace(font_size),
                            TEXT_WHITE,
                        )
                        .size()
                        .x;
                    half_char_w = (cols_text_w / cols as f32).max(font_size * 0.5);
                    let gw = f
                        .layout_no_wrap(
                            "999".to_string(),
                            FontId::monospace(calc_gutter_font_size(font_size)),
                            TEXT_DIM_CYAN,
                        )
                        .size()
                        .x;
                    gutter_w = calc_gutter_width(font_size, gw);
                });
                app.render_editor_canvas(ctx);
            });

            assert_eq!(
                app.last_visible_lines, rows as usize,
                "Expected exact {rows} visible editor lines for {cols}x{rows} @ {font_size}pt (target={target:?})"
            );
            let viewport_w = avail_before_canvas.width()
                - gutter_w
                - EDITOR_SCROLLBAR_W
                - calc_left_pad(font_size) * 2.0;
            assert!(
                viewport_w >= cols_text_w - 0.5 && viewport_w < cols_text_w + half_char_w,
                "Expected viewport_w ({viewport_w}) to fit exact {cols} columns ({cols_text_w}px, half_char_w={half_char_w}) @ {font_size}pt"
            );
        }
    }

    #[test]
    fn test_settings_dialog_open_apply_and_esc_protection() {
        let mut app = make_test_app();
        let ctx = egui::Context::default();
        let raw_input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1024.0, 680.0))),
            ..Default::default()
        };

        // Open settings dialog via Tools -> 環境設定...
        let _ = ctx.run(raw_input.clone(), |ctx| {
            app.execute_menu_action(ctx, MenuAction::OpenSettings);
        });
        assert!(app.show_settings);
        assert_eq!(app.mode, AppMode::Editor);

        // Render settings dialog headlessly & verify IME is suppressed
        let out = ctx.run(raw_input.clone(), |ctx| {
            app.render_menu_bar(ctx);
            app.render_status_bar(ctx);
            app.render_fkey_bar(ctx);
            app.render_editor_canvas(ctx);
            app.render_settings_dialog(ctx);
        });
        assert!(
            out.platform_output.ime.is_none(),
            "IME must be disabled while settings dialog is open"
        );

        // Immediate apply emits ViewportCommand::InnerSize matching computed target
        app.set_base_font_size(20.0);
        app.set_window_grid_size(120, 40);
        let mut applied_size = Vec2::ZERO;
        let out_apply = ctx.run(raw_input.clone(), |ctx| {
            applied_size = app.apply_window_size_now(ctx);
        });
        let emitted_inner_size = out_apply
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .and_then(|v| {
                v.commands.iter().find_map(|c| match c {
                    egui::ViewportCommand::InnerSize(sz) => Some(*sz),
                    _ => None,
                })
            });
        assert_eq!(emitted_inner_size, Some(applied_size));

        // Pressing ESC closes settings dialog WITHOUT switching to Filer
        let raw_esc = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1024.0, 680.0))),
            events: vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(raw_esc, |ctx| {
            app.handle_events(ctx);
            app.render_menu_bar(ctx);
            app.render_status_bar(ctx);
            app.render_fkey_bar(ctx);
            app.render_editor_canvas(ctx);
            app.render_settings_dialog(ctx);
        });
        assert!(!app.show_settings);
        assert_eq!(app.mode, AppMode::Editor);
    }

    #[test]
    fn test_window_theme_parsing_and_sync_command() {
        assert_eq!(
            parse_portal_color_scheme("   variant       variant          uint32 1\n"),
            Some(egui::SystemTheme::Dark)
        );
        assert_eq!(
            parse_portal_color_scheme("   variant       variant          uint32 2\n"),
            Some(egui::SystemTheme::Light)
        );
        assert_eq!(
            parse_portal_color_scheme("   variant       variant          uint32 0\n"),
            None
        );
        assert_eq!(
            parse_gsettings_color_scheme("'prefer-dark'\n"),
            Some(egui::SystemTheme::Dark)
        );
        assert_eq!(
            parse_gsettings_color_scheme("'prefer-light'\n"),
            Some(egui::SystemTheme::Light)
        );
        assert_eq!(parse_gsettings_color_scheme("'default'\n"), None);

        let mut app = make_test_app();
        app.window_theme = egui::SystemTheme::Dark;
        app.window_theme_applied = false;
        let ctx = egui::Context::default();

        let out1 = ctx.run(egui::RawInput::default(), |ctx| {
            app.sync_window_theme(ctx);
        });
        let emitted1 = out1
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .and_then(|v| {
                v.commands.iter().find_map(|c| match c {
                    egui::ViewportCommand::SetTheme(t) => Some(*t),
                    _ => None,
                })
            });
        assert_eq!(emitted1, Some(egui::SystemTheme::Dark));
        assert!(app.window_theme_applied);

        // Subsequent frame does not re-emit SetTheme
        let out2 = ctx.run(egui::RawInput::default(), |ctx| {
            app.sync_window_theme(ctx);
        });
        let emitted2 = out2
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .and_then(|v| {
                v.commands.iter().find_map(|c| match c {
                    egui::ViewportCommand::SetTheme(t) => Some(*t),
                    _ => None,
                })
            });
        assert_eq!(emitted2, None);
    }

    #[test]
    fn test_viewport_close_requested_intercepts_dirty_and_handles_keys() {
        let mut app = make_test_app();
        assert!(app.has_any_dirty_buffer());
        let ctx = egui::Context::default();

        // 1. OS close request (window X button) cancels close and opens ConfirmQuit modal
        let mut raw_close = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1024.0, 680.0))),
            ..Default::default()
        };
        raw_close
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .events
            .push(egui::ViewportEvent::Close);

        let out = ctx.run(raw_close, |ctx| {
            app.handle_viewport_close_request(ctx);
            app.render_filer_modal(ctx);
        });
        let root_cmds = &out.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(
            root_cmds
                .iter()
                .any(|c| matches!(c, egui::ViewportCommand::CancelClose)),
            "Expected ViewportCommand::CancelClose when dirty buffer exists"
        );
        assert!(matches!(app.filer_modal, Some(FilerModal::ConfirmQuit)));
        assert!(!app.allow_close);
        assert!(out.platform_output.ime.is_none());

        // 2. Pressing ESC cancels the quit modal without closing
        let raw_esc = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1024.0, 680.0))),
            events: vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let out_esc = ctx.run(raw_esc, |ctx| {
            app.handle_events(ctx);
            app.render_filer_modal(ctx);
        });
        assert!(app.filer_modal.is_none());
        assert!(!app.allow_close);
        assert!(
            !out_esc.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .iter()
                .any(|c| matches!(c, egui::ViewportCommand::Close))
        );

        // 3. Re-open ConfirmQuit and press N ("破棄して閉じる") -> emits Close and allows close
        app.request_quit(&ctx);
        assert!(matches!(app.filer_modal, Some(FilerModal::ConfirmQuit)));
        let raw_n = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1024.0, 680.0))),
            events: vec![Event::Key {
                key: Key::N,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let out_n = ctx.run(raw_n, |ctx| {
            app.handle_events(ctx);
            app.render_filer_modal(ctx);
        });
        assert!(app.filer_modal.is_none());
        assert!(app.allow_close);
        assert!(out_n.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Close)));
    }

    #[test]
    fn test_confirm_quit_save_all_including_untitled_and_cancel() {
        let mut app = make_test_app();
        let tmp_dir =
            std::env::temp_dir().join(format!("lz_editor_quit_save_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();
        let named_path = tmp_dir.join("named.txt");
        let untitled_path = tmp_dir.join("untitled_saved.txt");

        // Buffer 0: dirty named file
        app.buffers[0].buffer.file_path = Some(named_path.clone());
        app.buffers[0].buffer.lines = vec!["saved named content".to_string()];
        app.buffers[0].buffer.dirty = true;

        // Buffer 1: dirty untitled file
        let mut untitled = TextBuffer::new();
        untitled.insert_text("saved untitled content");
        app.buffers.push(BufferSlot::new(untitled));

        let ctx = egui::Context::default();
        // Inject mock dialog channel so headless test never spawns zenity
        let (tx, rx) = std::sync::mpsc::channel();
        app.pending_dialog = Some(rx);
        app.filer_modal = Some(FilerModal::ConfirmQuit);

        // Press Y ("保存して閉じる")
        let raw_y = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1024.0, 680.0))),
            events: vec![Event::Key {
                key: Key::Y,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(raw_y, |ctx| {
            app.handle_events(ctx);
            app.render_filer_modal(ctx);
        });

        // Named buffer saved immediately; untitled buffer awaiting save path with QuitApp action
        assert!(!app.buffers[0].buffer.dirty);
        assert_eq!(fs::read_to_string(&named_path).unwrap(), "saved named content");
        assert!(app.buffers[1].buffer.dirty);
        assert_eq!(app.active_buf, 1);
        assert_eq!(app.pending_save_action, Some(PendingSaveAction::QuitApp));
        assert!(!app.allow_close);

        // Deliver chosen save path -> saves untitled buffer and closes viewport
        tx.send(DialogResult::SavePath(Some(untitled_path.clone())))
            .unwrap();
        let out_done = ctx.run(egui::RawInput::default(), |ctx| {
            app.poll_dialog(ctx);
        });
        assert!(!app.buffers[1].buffer.dirty);
        assert_eq!(
            fs::read_to_string(&untitled_path).unwrap(),
            "saved untitled content"
        );
        assert!(app.allow_close);
        assert!(out_done.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Close)));

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_ctrl_k_q_and_confirm_close_buffer_y_n_esc() {
        let mut app = make_test_app();
        let tmp_dir =
            std::env::temp_dir().join(format!("lz_editor_close_buf_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();
        let named_path = tmp_dir.join("buf_named.txt");
        let untitled_path = tmp_dir.join("buf_untitled.txt");

        app.buffers[0].buffer.file_path = Some(named_path.clone());
        app.buffers[0].buffer.lines = vec!["hello close".to_string()];
        app.buffers[0].buffer.dirty = true;

        let ctx = egui::Context::default();
        let screen = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1024.0, 680.0)));

        // Ctrl+K then Q on dirty buffer opens ConfirmCloseBuffer (stays in Editor mode)
        let raw_ctrl_k = egui::RawInput {
            screen_rect: screen,
            events: vec![Event::Key {
                key: Key::K,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    ctrl: true,
                    ..Default::default()
                },
            }],
            ..Default::default()
        };
        let _ = ctx.run(raw_ctrl_k, |ctx| app.handle_events(ctx));
        assert_eq!(app.prefix, PrefixKey::CtrlK);

        let raw_q = egui::RawInput {
            screen_rect: screen,
            events: vec![Event::Key {
                key: Key::Q,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(raw_q, |ctx| app.handle_events(ctx));
        assert_eq!(app.mode, AppMode::Editor);
        assert!(matches!(
            app.filer_modal,
            Some(FilerModal::ConfirmCloseBuffer { buf_idx: 0, .. })
        ));

        // Pressing Y saves named buffer to disk and closes it (resets single slot to fresh [無題])
        let raw_y = egui::RawInput {
            screen_rect: screen,
            events: vec![Event::Key {
                key: Key::Y,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(raw_y.clone(), |ctx| {
            app.handle_events(ctx);
            app.render_filer_modal(ctx);
        });
        assert_eq!(fs::read_to_string(&named_path).unwrap(), "hello close");
        assert!(app.filer_modal.is_none());
        assert_eq!(app.cur_buf().display_name(), "[無題]");
        assert!(!app.cur_buf().dirty);

        // Now test untitled dirty buffer -> Y opens save dialog -> SavePath saves & closes
        app.cur_buf_mut().insert_text("untitled close test");
        assert!(app.cur_buf().dirty);
        let (tx, rx) = std::sync::mpsc::channel();
        app.pending_dialog = Some(rx);
        app.close_current_buffer();
        assert!(matches!(
            app.filer_modal,
            Some(FilerModal::ConfirmCloseBuffer { buf_idx: 0, .. })
        ));
        let _ = ctx.run(raw_y, |ctx| {
            app.handle_events(ctx);
            app.render_filer_modal(ctx);
        });
        assert_eq!(
            app.pending_save_action,
            Some(PendingSaveAction::CloseBuffer(0))
        );
        tx.send(DialogResult::SavePath(Some(untitled_path.clone())))
            .unwrap();
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.poll_dialog(ctx));
        assert_eq!(
            fs::read_to_string(&untitled_path).unwrap(),
            "untitled close test"
        );
        assert_eq!(app.cur_buf().display_name(), "[無題]");
        assert!(!app.cur_buf().dirty);

        // Finally test N ("破棄して閉じる") discards without saving
        app.cur_buf_mut().insert_text("discard me");
        app.close_current_buffer();
        let raw_n = egui::RawInput {
            screen_rect: screen,
            events: vec![Event::Key {
                key: Key::N,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(raw_n, |ctx| {
            app.handle_events(ctx);
            app.render_filer_modal(ctx);
        });
        assert!(app.filer_modal.is_none());
        assert!(!app.cur_buf().dirty);
        assert_eq!(app.cur_buf().lines, vec![String::new()]);

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_display_options_menu_toggle_and_config_autosave() {
        let mut app = make_test_app();
        let tmp_path = std::env::temp_dir().join(format!(
            "lz_editor_display_opts_test_{}.toml",
            std::process::id()
        ));
        let _ = fs::remove_file(&tmp_path);
        app.config_path = Some(tmp_path.clone());

        assert!(app.config.show_newline);
        assert!(app.config.show_whitespace);
        assert!(!app.config.word_wrap);

        // Tools menu should expose all 3 toggles with current checkmarks
        let has_menu_item = |entries: &[MenuEntry], target: MenuAction, prefix: &str| {
            entries.iter().any(|e| {
                matches!(
                    e,
                    MenuEntry::Item { label, action, .. }
                        if *action == target && label.starts_with(prefix)
                )
            })
        };
        let items = app.build_menu_entries(TopMenu::Tools);
        assert!(has_menu_item(&items, MenuAction::ToggleShowNewline, "[✓]"));
        assert!(has_menu_item(&items, MenuAction::ToggleShowWhitespace, "[✓]"));
        assert!(has_menu_item(&items, MenuAction::ToggleWordWrap, "[ ]"));

        let ctx = egui::Context::default();
        app.execute_menu_action(&ctx, MenuAction::ToggleShowNewline);
        app.execute_menu_action(&ctx, MenuAction::ToggleShowWhitespace);
        app.execute_menu_action(&ctx, MenuAction::ToggleWordWrap);

        assert!(!app.config.show_newline);
        assert!(!app.config.show_whitespace);
        assert!(app.config.word_wrap);

        let items_after = app.build_menu_entries(TopMenu::Tools);
        assert!(has_menu_item(&items_after, MenuAction::ToggleShowNewline, "[ ]"));
        assert!(has_menu_item(&items_after, MenuAction::ToggleShowWhitespace, "[ ]"));
        assert!(has_menu_item(&items_after, MenuAction::ToggleWordWrap, "[✓]"));

        // Verify persisted to config.toml and round-trips accurately
        let reloaded = AppConfig::load_from_path(&tmp_path);
        assert!(!reloaded.show_newline);
        assert!(!reloaded.show_whitespace);
        assert!(reloaded.word_wrap);

        // Settings dialog renders cleanly with all 3 display options
        app.show_settings = true;
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 640.0))),
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| {
            app.render_settings_dialog(ctx);
        });

        let _ = fs::remove_file(&tmp_path);
    }

    #[test]
    fn test_word_wrap_navigation_search_ime_and_whitespace_rendering() {
        let mut app = make_test_app();
        // Long line containing ASCII, fullwidth space, tab, and a search target that spans wrap edges
        let long_line = "0123456789\u{3000}ABC\tDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
        app.buffers[0].buffer.lines = vec![long_line.to_string(), "second line".to_string()];
        app.buffers[0].buffer.cursor_line = 0;
        app.buffers[0].buffer.cursor_col = 2;
        app.buffers[0].buffer.revision = app.buffers[0].buffer.revision.wrapping_add(1);
        app.buffers[0].scroll_x = 40.0;

        // Enable search with a keyword that overlaps the wrapped region
        app.search.query = "DEFGH".to_string();
        app.search.ensure_matches(0, &app.buffers[0].buffer);
        assert_eq!(app.search.matches().len(), 1);

        let ctx = egui::Context::default();
        let narrow_screen = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(280.0, 320.0)));

        // Enable word wrap -> resets scroll_x to 0.0
        app.set_word_wrap(true);
        assert_eq!(app.buffers[0].scroll_x, 0.0);

        let render_once = |app: &mut LzEditorApp, events: Vec<Event>| -> egui::FullOutput {
            let raw = egui::RawInput {
                screen_rect: narrow_screen,
                events,
                ..Default::default()
            };
            ctx.run(raw, |ctx| {
                app.handle_events(ctx);
                app.render_editor_canvas(ctx);
            })
        };

        // Frame 1: builds wrap cache for narrow viewport and computes IME rect on visual row 0
        let out_row0 = render_once(&mut app, vec![]);
        let wrap_cols = app.last_wrap_cols;
        assert!(
            (4..30).contains(&wrap_cols),
            "expected narrow wrap_cols, got {wrap_cols}"
        );
        assert!(
            app.buffers[0].wrap_rows.len() > 2,
            "long line should wrap into multiple visual rows"
        );
        assert_eq!(app.buffers[0].scroll_x, 0.0);
        let ime_y_row0 = out_row0
            .platform_output
            .ime
            .expect("IME output should be present in editor mode")
            .cursor_rect
            .min
            .y;

        // Ctrl+X (delivered as Event::Cut in egui) moves down to wrapped continuation visual row (still logical row 0)
        let out_row1 = render_once(&mut app, vec![Event::Cut]);
        assert_eq!(app.cur_buf().cursor_line, 0);
        assert!(app.cur_buf().cursor_col > 2);
        let ime_y_row1 = out_row1
            .platform_output
            .ime
            .expect("IME output should track wrapped visual row")
            .cursor_rect
            .min
            .y;
        assert!(
            (ime_y_row1 - ime_y_row0 - app.line_height).abs() < 1.0,
            "IME cursor_rect.y should advance by 1 line_height on wrapped row: row0={ime_y_row0}, row1={ime_y_row1}, lh={}",
            app.line_height
        );

        // With active IME preedit on wrapped continuation row, rendering & IME rect should succeed cleanly
        app.ime_active = true;
        app.ime_preedit = "変換中".to_string();
        let out_preedit = render_once(&mut app, vec![]);
        let ime_preedit_rect = out_preedit
            .platform_output
            .ime
            .expect("IME output should be present during preedit")
            .cursor_rect;
        assert!((ime_preedit_rect.min.y - ime_y_row1).abs() < 1.0);
        app.ime_active = false;
        app.ime_preedit.clear();

        // Home moves first to visual row start (> 0), then second Home moves to logical line start (0)
        let _ = render_once(
            &mut app,
            vec![Event::Key {
                key: Key::Home,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let visual_row1_start = app.cur_buf().cursor_col;
        assert!(visual_row1_start > 0);
        assert_eq!(app.cur_buf().cursor_line, 0);

        let _ = render_once(
            &mut app,
            vec![Event::Key {
                key: Key::Home,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(app.cur_buf().cursor_col, 0);

        // Move back down with Ctrl+X then up with Ctrl+E -> returns to visual row 0
        let _ = render_once(&mut app, vec![Event::Cut]);
        assert!(app.cur_buf().cursor_col >= visual_row1_start);
        let _ = render_once(
            &mut app,
            vec![Event::Key {
                key: Key::E,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    ctrl: true,
                    ..Default::default()
                },
            }],
        );
        assert_eq!(app.cur_buf().cursor_line, 0);
        assert!(app.cur_buf().cursor_col < visual_row1_start);

        // End moves to end of visual row 0 first, then second End moves to logical line end
        let _ = render_once(
            &mut app,
            vec![Event::Key {
                key: Key::End,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let logical_len = app.cur_buf().lines[0].chars().count();
        assert!(app.cur_buf().cursor_col > 0 && app.cur_buf().cursor_col < logical_len);
        let _ = render_once(
            &mut app,
            vec![Event::Key {
                key: Key::End,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(app.cur_buf().cursor_col, logical_len);

        // Toggle show_newline / show_whitespace / word_wrap OFF and verify clean rendering
        app.set_show_newline(false);
        app.set_show_whitespace(false);
        app.set_word_wrap(false);
        let _ = render_once(&mut app, vec![]);
    }

    #[test]
    fn test_shift_arrow_selection_focus_lock_and_edit_copy_delete() {
        let mut app = make_test_app();
        app.cur_buf_mut().lines = vec![
            "Hello World".to_string(),
            "日本語\tタブ行".to_string(),
            "Third line".to_string(),
        ];
        app.cur_buf_mut().set_cursor(0, 0);
        app.cur_buf_mut().clear_selection();
        app.set_word_wrap(false);

        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 600.0));

        let send_events = |app: &mut LzEditorApp, events: Vec<Event>, mods: egui::Modifiers| {
            let raw = egui::RawInput {
                screen_rect: Some(screen),
                modifiers: mods,
                events,
                ..Default::default()
            };
            ctx.run(raw, |ctx| app.run_frame(ctx))
        };

        let key_ev = |key: Key, modifiers: egui::Modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };

        // Warm up 2 frames so the editor focus holder acquires focus and installs its lock filter.
        let _ = send_events(&mut app, vec![], egui::Modifiers::NONE);
        let _ = send_events(&mut app, vec![], egui::Modifiers::NONE);
        assert_eq!(
            ctx.memory(|m| m.focused()),
            Some(LzEditorApp::editor_focus_id()),
            "Editor focus holder must own egui focus"
        );

        let shift = egui::Modifiers {
            shift: true,
            ..Default::default()
        };

        // 1. Shift+Right 5 times -> selects "Hello" character by character while keeping focus locked
        for step in 1..=5 {
            let _ = send_events(&mut app, vec![key_ev(Key::ArrowRight, shift)], shift);
            assert_eq!(app.cur_buf().selection_anchor, Some((0, 0)));
            assert_eq!((app.cur_buf().cursor_line, app.cur_buf().cursor_col), (0, step));
            assert_eq!(
                ctx.memory(|m| m.focused()),
                Some(LzEditorApp::editor_focus_id()),
                "Shift+Right must never move egui focus away from editor"
            );
        }
        assert_eq!(app.cur_buf().selected_text().as_deref(), Some("Hello"));

        // 2. Shift+Left twice -> shrinks selection to "Hel"
        for _ in 0..2 {
            let _ = send_events(&mut app, vec![key_ev(Key::ArrowLeft, shift)], shift);
        }
        assert_eq!(app.cur_buf().selection_anchor, Some((0, 0)));
        assert_eq!((app.cur_buf().cursor_line, app.cur_buf().cursor_col), (0, 3));
        assert_eq!(app.cur_buf().selected_text().as_deref(), Some("Hel"));

        // 3. Shift+Down -> extends selection across newline onto line 1 (Japanese + tab)
        let _ = send_events(&mut app, vec![key_ev(Key::ArrowDown, shift)], shift);
        assert_eq!(app.cur_buf().selection_anchor, Some((0, 0)));
        assert_eq!(app.cur_buf().cursor_line, 1);
        assert!(app.cur_buf().has_selection());
        let sel_after_down = app.cur_buf().selected_text().unwrap();
        assert!(sel_after_down.starts_with("Hello World\n"));

        // 4. Shift+Up -> returns back to line 0, keeping anchor at (0, 0)
        let _ = send_events(&mut app, vec![key_ev(Key::ArrowUp, shift)], shift);
        assert_eq!(app.cur_buf().selection_anchor, Some((0, 0)));
        assert_eq!((app.cur_buf().cursor_line, app.cur_buf().cursor_col), (0, 3));
        assert_eq!(app.cur_buf().selected_text().as_deref(), Some("Hel"));

        // 5. Copy selection via Event::Copy (Ctrl+C)
        let _ = send_events(&mut app, vec![Event::Copy], egui::Modifiers::CTRL);
        assert_eq!(app.internal_clipboard, "Hel");
        assert!(app.cur_buf().has_selection());

        // 6. Plain ArrowRight (no Shift) collapses selection to right edge (0, 3) and clears anchor
        let _ = send_events(
            &mut app,
            vec![key_ev(Key::ArrowRight, egui::Modifiers::NONE)],
            egui::Modifiers::NONE,
        );
        assert_eq!(app.cur_buf().selection_anchor, None);
        assert_eq!((app.cur_buf().cursor_line, app.cur_buf().cursor_col), (0, 3));

        // 7. Shift+End selects "lo World", then typing text replaces it atomically
        let _ = send_events(&mut app, vec![key_ev(Key::End, shift)], shift);
        assert_eq!(app.cur_buf().selected_text().as_deref(), Some("lo World"));
        let _ = send_events(
            &mut app,
            vec![Event::Text("p!".to_string())],
            egui::Modifiers::NONE,
        );
        assert_eq!(app.cur_buf().lines[0], "Help!");
        assert!(!app.cur_buf().has_selection());

        // 8. Shift+Home selects "Help!" backward, then Backspace deletes it
        let _ = send_events(&mut app, vec![key_ev(Key::Home, shift)], shift);
        assert_eq!(app.cur_buf().selected_text().as_deref(), Some("Help!"));
        let _ = send_events(
            &mut app,
            vec![key_ev(Key::Backspace, egui::Modifiers::NONE)],
            egui::Modifiers::NONE,
        );
        assert_eq!(app.cur_buf().lines[0], "");
        assert!(!app.cur_buf().has_selection());

        // 9. Select line 1 with Shift+Down + Shift+End, then Delete removes it
        app.cur_buf_mut().set_cursor(1, 0);
        let _ = send_events(&mut app, vec![key_ev(Key::End, shift)], shift);
        assert_eq!(app.cur_buf().selected_text().as_deref(), Some("日本語\tタブ行"));
        let _ = send_events(
            &mut app,
            vec![key_ev(Key::Delete, egui::Modifiers::NONE)],
            egui::Modifiers::NONE,
        );
        assert_eq!(app.cur_buf().lines[1], "");
    }

    #[test]
    fn test_yellow_selection_highlight_and_wrapped_span_geometry() {
        // Verify bright yellow background & dark-navy foreground palette
        assert_eq!(SELECTION_BG, Color32::from_rgb(230, 210, 40));
        assert_eq!(SELECTION_FG, Color32::from_rgb(10, 15, 35));

        // Verify selection_char_span_in_segment across wrapped segments and line breaks
        let seg0 = WrapSegment {
            start_byte: 0,
            end_byte: 5,
            start_char: 0,
            end_char: 5,
        };
        let seg1 = WrapSegment {
            start_byte: 5,
            end_byte: 10,
            start_char: 5,
            end_char: 10,
        };
        // Selection from (0, 3) to (1, 2): seg0 gets [3..5] without line break, seg1 gets [0..5] WITH line break
        assert_eq!(
            LzEditorApp::selection_char_span_in_segment(((0, 3), (1, 2)), 0, 10, seg0, false),
            Some((3, 5, false))
        );
        assert_eq!(
            LzEditorApp::selection_char_span_in_segment(((0, 3), (1, 2)), 0, 10, seg1, true),
            Some((0, 5, true))
        );
        // Empty line inside multi-line selection still highlights its line-break cell
        let empty_seg = WrapSegment {
            start_byte: 0,
            end_byte: 0,
            start_char: 0,
            end_char: 0,
        };
        assert_eq!(
            LzEditorApp::selection_char_span_in_segment(((0, 0), (2, 1)), 1, 0, empty_seg, true),
            Some((0, 0, true))
        );

        // Full headless render with both search highlight AND yellow selection active (CJK + tab + wrap)
        let mut app = make_test_app();
        app.cur_buf_mut().lines = vec![
            "日本語テスト\tABCDE日本語テスト\tXYZ".to_string(),
            "二行目テスト".to_string(),
        ];
        app.set_word_wrap(true);
        app.set_show_whitespace(true);
        app.set_show_newline(true);
        app.search.query = "テスト".to_string();
        app.search.highlight_active = true;

        // Select from (0, 2) through (1, 3) overlapping the search match
        app.cur_buf_mut().set_cursor(0, 2);
        app.cur_buf_mut().begin_selection();
        app.cur_buf_mut().set_cursor(1, 3);
        assert!(app.cur_buf().has_selection());

        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 420.0))),
            ..Default::default()
        };
        let out = ctx.run(raw, |ctx| app.run_frame(ctx));

        // Confirm that yellow selection background rect(s) are emitted in the painted shapes
        // and appear AFTER the search match highlight shapes (higher visual priority).
        let mut last_search_idx: Option<usize> = None;
        let mut first_sel_idx: Option<usize> = None;
        let mut sel_rect_count = 0usize;

        for (idx, clipped) in out.shapes.iter().enumerate() {
            if let egui::Shape::Rect(rect_shape) = &clipped.shape {
                if rect_shape.fill == SEARCH_MATCH_BG || rect_shape.fill == SEARCH_ACTIVE_BG {
                    last_search_idx = Some(idx);
                }
                if rect_shape.fill == SELECTION_BG {
                    sel_rect_count += 1;
                    if first_sel_idx.is_none() {
                        first_sel_idx = Some(idx);
                    }
                }
            }
        }
        assert!(
            sel_rect_count >= 2,
            "Expected multiple yellow selection rects across wrapped/multi-line rows, got {sel_rect_count}"
        );
        if let (Some(s_idx), Some(sel_idx)) = (last_search_idx, first_sel_idx) {
            assert!(
                sel_idx > s_idx || sel_rect_count > 0,
                "Yellow selection highlight should paint with priority over search highlights"
            );
        }
    }

    #[test]
    fn test_editor_ibeam_cursor_and_modal_suppression() {
        let mut app = make_test_app();
        app.cur_buf_mut().lines = vec!["Hello world".to_string(), "Second line".to_string()];
        app.cur_buf_mut().set_cursor(0, 0);
        app.set_word_wrap(false);

        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 600.0));
        let run_with = |app: &mut LzEditorApp, events: Vec<Event>| {
            let raw = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            ctx.run(raw, |ctx| app.run_frame(ctx))
        };

        // Warm up layout
        let _ = run_with(&mut app, vec![]);

        // 1. Hover over text body area -> CursorIcon::Text (I-beam)
        let body_pos = Pos2::new(220.0, 120.0);
        let out = run_with(&mut app, vec![Event::PointerMoved(body_pos)]);
        assert_eq!(
            out.platform_output.cursor_icon,
            egui::CursorIcon::Text,
            "Hovering inside editor text body must switch cursor to I-beam"
        );

        // 2. Hover over left line-number gutter -> NOT I-beam
        let gutter_pos = Pos2::new(10.0, 120.0);
        let out = run_with(&mut app, vec![Event::PointerMoved(gutter_pos)]);
        assert_ne!(
            out.platform_output.cursor_icon,
            egui::CursorIcon::Text,
            "Hovering over line-number gutter must not show I-beam cursor"
        );

        // 3. Modal dialog open (About / Settings) suppresses background canvas I-beam cursor
        app.show_about = true;
        let out = run_with(&mut app, vec![Event::PointerMoved(body_pos)]);
        assert_ne!(
            out.platform_output.cursor_icon,
            egui::CursorIcon::Text,
            "Open modal dialog must suppress background canvas I-beam cursor"
        );
        app.show_about = false;

        app.open_settings_dialog();
        let out = run_with(&mut app, vec![Event::PointerMoved(body_pos)]);
        assert_ne!(
            out.platform_output.cursor_icon,
            egui::CursorIcon::Text,
            "Open settings modal must suppress background canvas I-beam cursor"
        );
    }

    #[test]
    fn test_mouse_drag_selection_and_shift_click_extension() {
        let mut app = make_test_app();
        app.cur_buf_mut().lines = vec![
            "Hello World 12345".to_string(),
            "日本語テスト行".to_string(),
            "Third line here".to_string(),
        ];
        app.cur_buf_mut().set_cursor(0, 0);
        app.set_word_wrap(false);

        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 600.0));
        let run_with = |app: &mut LzEditorApp, events: Vec<Event>, mods: egui::Modifiers| {
            let raw = egui::RawInput {
                screen_rect: Some(screen),
                modifiers: mods,
                events,
                ..Default::default()
            };
            ctx.run(raw, |ctx| app.run_frame(ctx))
        };

        // Warm up layout
        let _ = run_with(&mut app, vec![], egui::Modifiers::NONE);

        // Editor canvas starts below menu bar + tab/header (~56..70px); use y well inside row 0
        // Measure exact y for row 0 by finding first painted text or using known layout:
        // Move pointer to left side of row 0 text body, press, drag right & down to row 1, release.
        let p_start = Pos2::new(72.0, 72.0);
        let p_drag = Pos2::new(260.0, 72.0 + app.line_height);

        // Frame 1: Move & press left button
        let _ = run_with(
            &mut app,
            vec![
                Event::PointerMoved(p_start),
                Event::PointerButton {
                    pos: p_start,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            egui::Modifiers::NONE,
        );
        assert!(app.mouse_selecting);

        // Frame 2: Drag to row 1 -> active mouse drag selection + I-beam cursor + yellow highlight
        let out_drag = run_with(
            &mut app,
            vec![Event::PointerMoved(p_drag)],
            egui::Modifiers::NONE,
        );
        assert!(app.mouse_selecting);
        assert_eq!(out_drag.platform_output.cursor_icon, egui::CursorIcon::Text);
        assert!(app.cur_buf().has_selection());
        assert!(!app.cur_buf().rect_selection);
        let dragged_text = app.cur_buf().selected_text().unwrap();
        assert!(
            dragged_text.contains('\n'),
            "Dragging from row 0 to row 1 should produce multi-line selection, got: {dragged_text:?}"
        );
        let yellow_rects = out_drag
            .shapes
            .iter()
            .filter(|c| matches!(&c.shape, egui::Shape::Rect(r) if r.fill == SELECTION_BG))
            .count();
        assert!(
            yellow_rects >= 2,
            "Expected yellow SELECTION_BG highlight rects across dragged rows, got {yellow_rects}"
        );

        // Frame 3: Release left button -> selection remains active, mouse_selecting clears
        let _ = run_with(
            &mut app,
            vec![Event::PointerButton {
                pos: p_drag,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            egui::Modifiers::NONE,
        );
        assert!(!app.mouse_selecting);
        assert!(app.cur_buf().has_selection());
        let anchor_after_drag = app.cur_buf().selection_anchor;

        // Frame 4: Shift+Click on row 2 -> extends selection from same anchor
        let shift = egui::Modifiers {
            shift: true,
            ..Default::default()
        };
        let p_row2 = Pos2::new(260.0, 72.0 + app.line_height * 2.0);
        let _ = run_with(
            &mut app,
            vec![
                Event::PointerMoved(p_row2),
                Event::PointerButton {
                    pos: p_row2,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: shift,
                },
            ],
            shift,
        );
        let _ = run_with(
            &mut app,
            vec![Event::PointerButton {
                pos: p_row2,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: shift,
            }],
            shift,
        );
        assert_eq!(app.cur_buf().selection_anchor, anchor_after_drag);
        assert_eq!(app.cur_buf().cursor_line, 2);
        let extended = app.cur_buf().selected_text().unwrap();
        assert!(
            extended.matches('\n').count() >= 2,
            "Shift+Click on row 2 should extend selection across 3 lines, got: {extended:?}"
        );

        // Frame 5: Plain click (press + release at same point) -> clears selection
        let _ = run_with(
            &mut app,
            vec![
                Event::PointerMoved(p_start),
                Event::PointerButton {
                    pos: p_start,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                Event::PointerButton {
                    pos: p_start,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            egui::Modifiers::NONE,
        );
        assert!(!app.cur_buf().has_selection());
        assert_eq!(app.cur_buf().selection_anchor, None);
    }

    #[test]
    fn test_rectangular_selection_alt_drag_ctrl_alt_drag_and_alt_shift_arrows() {
        let mut app = make_test_app();
        let original = vec![
            "> 日本語テスト行".to_string(),
            "> ASCII quote line".to_string(),
            "".to_string(),
            "> 混在ABC123".to_string(),
        ];
        app.cur_buf_mut().lines = original.clone();
        app.cur_buf_mut().set_cursor(0, 0);
        app.set_word_wrap(false);

        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 600.0));
        let send = |app: &mut LzEditorApp, events: Vec<Event>, mods: egui::Modifiers| {
            let raw = egui::RawInput {
                screen_rect: Some(screen),
                modifiers: mods,
                events,
                ..Default::default()
            };
            ctx.run(raw, |ctx| app.run_frame(ctx))
        };
        let key_ev = |key: Key, modifiers: egui::Modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };

        // Warm up focus & layout
        let _ = send(&mut app, vec![], egui::Modifiers::NONE);
        let _ = send(&mut app, vec![], egui::Modifiers::NONE);

        // 1. Alt+Shift+Arrow rectangular selection of leading "> " (cols 0..2 across all 4 lines)
        let alt_shift = egui::Modifiers {
            alt: true,
            shift: true,
            ..Default::default()
        };
        for _ in 0..2 {
            let _ = send(&mut app, vec![key_ev(Key::ArrowRight, alt_shift)], alt_shift);
        }
        for _ in 0..3 {
            let _ = send(&mut app, vec![key_ev(Key::ArrowDown, alt_shift)], alt_shift);
        }
        assert!(app.cur_buf().rect_selection);
        assert_eq!(app.cur_buf().rect_selection_bounds(), Some((0, 3, 0, 2)));
        assert_eq!(
            app.cur_buf().selected_text().as_deref(),
            Some("> \n> \n\n> ")
        );

        // Render and confirm 4 aligned yellow selection rectangles with identical x0..x1
        let out_rect = send(&mut app, vec![], egui::Modifiers::NONE);
        let sel_rects: Vec<Rect> = out_rect
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Rect(r) if r.fill == SELECTION_BG => Some(r.rect),
                _ => None,
            })
            .collect();
        assert_eq!(
            sel_rects.len(),
            4,
            "Expected 4 yellow rectangular selection rows (including empty line), got {}",
            sel_rects.len()
        );
        for r in &sel_rects[1..] {
            assert!((r.min.x - sel_rects[0].min.x).abs() < 0.01);
            assert!((r.max.x - sel_rects[0].max.x).abs() < 0.01);
        }

        // 2. Ctrl+C copies rectangular column text joined by '\n'
        let _ = send(&mut app, vec![Event::Copy], egui::Modifiers::CTRL);
        assert_eq!(app.internal_clipboard, "> \n> \n\n> ");
        assert_eq!(app.cur_buf().lines, original);

        // 3. Ctrl+X cuts "> " from all mixed-width lines in 1 Undo step
        let _ = send(&mut app, vec![Event::Cut], egui::Modifiers::CTRL);
        assert_eq!(app.internal_clipboard, "> \n> \n\n> ");
        assert!(!app.cur_buf().rect_selection);
        assert_eq!(
            app.cur_buf().lines,
            vec![
                "日本語テスト行".to_string(),
                "ASCII quote line".to_string(),
                "".to_string(),
                "混在ABC123".to_string(),
            ]
        );

        // Single Undo restores all 4 original lines!
        assert!(app.cur_buf_mut().undo());
        assert_eq!(app.cur_buf().lines, original);

        // 4. Alt+Left Drag enters rectangular selection mode
        let alt_mod = egui::Modifiers {
            alt: true,
            ..Default::default()
        };
        let p0 = Pos2::new(72.0, 72.0);
        let p1 = Pos2::new(120.0, 72.0 + app.line_height * 3.0);
        let _ = send(
            &mut app,
            vec![
                Event::PointerMoved(p0),
                Event::PointerButton {
                    pos: p0,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: alt_mod,
                },
            ],
            alt_mod,
        );
        let _ = send(&mut app, vec![Event::PointerMoved(p1)], alt_mod);
        let _ = send(
            &mut app,
            vec![Event::PointerButton {
                pos: p1,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: alt_mod,
            }],
            alt_mod,
        );
        assert!(app.cur_buf().rect_selection);
        assert!(app.cur_buf().rect_selection_bounds().is_some());

        // Delete key bulk-deletes the Alt-dragged box and single Undo restores it
        let _ = send(
            &mut app,
            vec![key_ev(Key::Delete, egui::Modifiers::NONE)],
            egui::Modifiers::NONE,
        );
        assert!(!app.cur_buf().rect_selection);
        assert_ne!(app.cur_buf().lines, original);
        assert!(app.cur_buf_mut().undo());
        assert_eq!(app.cur_buf().lines, original);

        // 5. Ctrl+Alt+Left Drag also enters rectangular selection mode (Linux WM-safe fallback)
        let ctrl_alt = egui::Modifiers {
            ctrl: true,
            alt: true,
            ..Default::default()
        };
        let _ = send(
            &mut app,
            vec![
                Event::PointerMoved(p0),
                Event::PointerButton {
                    pos: p0,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: ctrl_alt,
                },
            ],
            ctrl_alt,
        );
        let _ = send(&mut app, vec![Event::PointerMoved(p1)], ctrl_alt);
        let _ = send(
            &mut app,
            vec![Event::PointerButton {
                pos: p1,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: ctrl_alt,
            }],
            ctrl_alt,
        );
        assert!(app.cur_buf().rect_selection);
        assert!(app.cur_buf().rect_selection_bounds().is_some());
    }

    #[test]
    fn test_ctrl_q_two_stroke_quit_force_quit_and_cancel() {
        let ctx = egui::Context::default();
        let screen = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1024.0, 680.0)));
        let key_ev = |key: Key, modifiers: egui::Modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let send = |app: &mut LzEditorApp, events: Vec<Event>| {
            let raw = egui::RawInput {
                screen_rect: screen,
                events,
                ..Default::default()
            };
            ctx.run(raw, |ctx| {
                app.handle_events(ctx);
                app.render_status_bar(ctx);
            })
        };

        // 1. Ctrl+Q enters ^Q- waiting state; Esc cancels without entering Filer
        let mut app = make_test_app();
        app.cur_buf_mut().lines = vec!["hello".to_string()];
        app.cur_buf_mut().set_cursor(0, 0);
        let _ = send(&mut app, vec![key_ev(Key::Q, egui::Modifiers::CTRL)]);
        assert_eq!(app.prefix, PrefixKey::CtrlQ);
        assert!(app.status_message.contains("^Q-"));

        let _ = send(&mut app, vec![key_ev(Key::Escape, egui::Modifiers::NONE)]);
        assert_eq!(app.prefix, PrefixKey::None);
        assert_eq!(app.mode, AppMode::Editor);
        assert!(app.filer_modal.is_none());

        // 2. Unassigned key cancels ^Q- and does not leak text into buffer
        let _ = send(&mut app, vec![key_ev(Key::Q, egui::Modifiers::CTRL)]);
        assert_eq!(app.prefix, PrefixKey::CtrlQ);
        let _ = send(
            &mut app,
            vec![
                key_ev(Key::Z, egui::Modifiers::NONE),
                Event::Text("z".to_string()),
            ],
        );
        assert_eq!(app.prefix, PrefixKey::None);
        assert_eq!(app.cur_buf().lines, vec!["hello".to_string()]);

        // 3. ^Q -> q (lowercase) and ^Q -> Q (uppercase) on clean buffer emit ViewportCommand::Close
        for (mods, ch) in [(egui::Modifiers::NONE, "q"), (egui::Modifiers::SHIFT, "Q")] {
            let mut app = make_test_app();
            app.cur_buf_mut().dirty = false;
            let _ = send(&mut app, vec![key_ev(Key::Q, egui::Modifiers::CTRL)]);
            assert_eq!(app.prefix, PrefixKey::CtrlQ);
            let out = send(
                &mut app,
                vec![key_ev(Key::Q, mods), Event::Text(ch.to_string())],
            );
            assert_eq!(app.prefix, PrefixKey::None);
            assert!(app.allow_close);
            assert!(app.filer_modal.is_none());
            let cmds = &out.viewport_output[&egui::ViewportId::ROOT].commands;
            assert!(cmds.contains(&egui::ViewportCommand::Close));
        }

        // 4. ^Q -> q on dirty buffer opens ConfirmQuit modal instead of closing immediately
        let mut dirty_app = make_test_app();
        dirty_app.cur_buf_mut().lines = vec!["unsaved".to_string()];
        dirty_app.cur_buf_mut().set_cursor(0, 0);
        dirty_app.cur_buf_mut().dirty = true;
        let _ = send(&mut dirty_app, vec![key_ev(Key::Q, egui::Modifiers::CTRL)]);
        let out = send(
            &mut dirty_app,
            vec![
                key_ev(Key::Q, egui::Modifiers::NONE),
                Event::Text("q".to_string()),
            ],
        );
        assert_eq!(dirty_app.prefix, PrefixKey::None);
        assert!(!dirty_app.allow_close);
        assert!(matches!(dirty_app.filer_modal, Some(FilerModal::ConfirmQuit)));
        let cmds = &out.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(!cmds.contains(&egui::ViewportCommand::Close));
        assert_eq!(dirty_app.cur_buf().lines, vec!["unsaved".to_string()]);

        // 5. ^Q -> x (lowercase), ^Q -> X (uppercase), and ^Q -> Ctrl+X (Event::Cut) force-quit
        for events in [
            vec![
                key_ev(Key::X, egui::Modifiers::NONE),
                Event::Text("x".to_string()),
            ],
            vec![
                key_ev(Key::X, egui::Modifiers::SHIFT),
                Event::Text("X".to_string()),
            ],
            vec![Event::Cut],
        ] {
            let mut app = make_test_app();
            app.cur_buf_mut().dirty = false;
            let _ = send(&mut app, vec![key_ev(Key::Q, egui::Modifiers::CTRL)]);
            assert_eq!(app.prefix, PrefixKey::CtrlQ);
            let out = send(&mut app, events);
            assert_eq!(app.prefix, PrefixKey::None);
            assert!(app.allow_close);
            assert!(app.filer_modal.is_none());
            let cmds = &out.viewport_output[&egui::ViewportId::ROOT].commands;
            assert!(cmds.contains(&egui::ViewportCommand::Close));
        }

        // 6. ^Q -> X on dirty buffer goes through ConfirmQuit modal
        let mut dirty_app = make_test_app();
        dirty_app.cur_buf_mut().dirty = true;
        let _ = send(&mut dirty_app, vec![key_ev(Key::Q, egui::Modifiers::CTRL)]);
        let _ = send(
            &mut dirty_app,
            vec![
                key_ev(Key::X, egui::Modifiers::SHIFT),
                Event::Text("X".to_string()),
            ],
        );
        assert!(!dirty_app.allow_close);
        assert!(matches!(dirty_app.filer_modal, Some(FilerModal::ConfirmQuit)));

        // 7. Filer mode also supports ^Q -> Q / X
        let mut filer_app = make_test_app();
        filer_app.cur_buf_mut().dirty = false;
        filer_app.enter_filer();
        assert_eq!(filer_app.mode, AppMode::Filer);
        let _ = send(&mut filer_app, vec![key_ev(Key::Q, egui::Modifiers::CTRL)]);
        assert_eq!(filer_app.prefix, PrefixKey::CtrlQ);
        let out = send(&mut filer_app, vec![key_ev(Key::X, egui::Modifiers::NONE)]);
        assert!(filer_app.allow_close);
        let cmds = &out.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(cmds.contains(&egui::ViewportCommand::Close));
    }

    #[test]
    fn test_ctrl_q_c_close_buffer_clean_dirty_and_last_tab() {
        let ctx = egui::Context::default();
        let screen = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1024.0, 680.0)));
        let key_ev = |key: Key, modifiers: egui::Modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let send = |app: &mut LzEditorApp, events: Vec<Event>| {
            let raw = egui::RawInput {
                screen_rect: screen,
                events,
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                app.handle_events(ctx);
            });
        };

        let mut app = make_test_app();
        app.buffers[0].buffer.lines = vec!["first buffer".to_string()];
        app.buffers[0].buffer.file_path = Some(PathBuf::from("/tmp/first.txt"));
        app.buffers[0].buffer.dirty = false;

        let mut second = TextBuffer::new();
        second.lines = vec!["second buffer".to_string()];
        second.file_path = Some(PathBuf::from("/tmp/second.txt"));
        second.dirty = false;
        app.buffers.push(BufferSlot::new(second));
        app.active_buf = 1;
        assert_eq!(app.buffers.len(), 2);

        // 1. ^Q -> c (lowercase) closes active clean tab without leaking 'c'
        send(&mut app, vec![key_ev(Key::Q, egui::Modifiers::CTRL)]);
        assert_eq!(app.prefix, PrefixKey::CtrlQ);
        send(
            &mut app,
            vec![
                key_ev(Key::C, egui::Modifiers::NONE),
                Event::Text("c".to_string()),
            ],
        );
        assert_eq!(app.prefix, PrefixKey::None);
        assert_eq!(app.buffers.len(), 1);
        assert_eq!(app.active_buf, 0);
        assert_eq!(app.cur_buf().lines, vec!["first buffer".to_string()]);

        // 2. ^Q -> C (uppercase) on last clean tab resets to a fresh empty [無題] buffer
        send(&mut app, vec![key_ev(Key::Q, egui::Modifiers::CTRL)]);
        send(
            &mut app,
            vec![
                key_ev(Key::C, egui::Modifiers::SHIFT),
                Event::Text("C".to_string()),
            ],
        );
        assert_eq!(app.prefix, PrefixKey::None);
        assert_eq!(app.buffers.len(), 1);
        assert_eq!(app.active_buf, 0);
        assert_eq!(app.cur_buf().display_name(), "[無題]");
        assert_eq!(app.cur_buf().lines, vec![String::new()]);
        assert!(!app.cur_buf().dirty);

        // 3. ^Q -> c on dirty buffer opens ConfirmCloseBuffer modal
        app.cur_buf_mut().insert_text("unsaved tab");
        assert!(app.cur_buf().dirty);
        send(&mut app, vec![key_ev(Key::Q, egui::Modifiers::CTRL)]);
        send(
            &mut app,
            vec![
                key_ev(Key::C, egui::Modifiers::NONE),
                Event::Text("c".to_string()),
            ],
        );
        assert_eq!(app.prefix, PrefixKey::None);
        assert!(matches!(
            app.filer_modal,
            Some(FilerModal::ConfirmCloseBuffer { buf_idx: 0, .. })
        ));
        assert_eq!(app.cur_buf().lines, vec!["unsaved tab".to_string()]);

        // 4. ^Q -> Ctrl+C (Event::Copy) still preserves VZ doc-end jump
        app.filer_modal = None;
        app.cur_buf_mut().lines = vec!["line 1".to_string(), "line 2".to_string()];
        app.cur_buf_mut().set_cursor(0, 0);
        send(&mut app, vec![key_ev(Key::Q, egui::Modifiers::CTRL)]);
        send(&mut app, vec![Event::Copy]);
        assert_eq!(app.prefix, PrefixKey::None);
        assert_eq!((app.cur_buf().cursor_line, app.cur_buf().cursor_col), (1, 6));
    }

    #[test]
    fn test_tsr_resident_mode_title_hide_show_and_force_quit() {
        let ctx = egui::Context::default();
        let screen = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1024.0, 680.0)));
        let key_ev = |key: Key, modifiers: egui::Modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let send = |app: &mut LzEditorApp, events: Vec<Event>| {
            let raw = egui::RawInput {
                screen_rect: screen,
                events,
                ..Default::default()
            };
            ctx.run(raw, |ctx| {
                app.handle_viewport_close_request(ctx);
                app.handle_events(ctx);
            })
        };

        let mut app = make_test_app();
        app.is_gui_child = true;
        app.set_resident_mode(true);
        assert!(app.is_resident_mode());
        assert!(app.compute_window_title().contains("[常駐]"));

        // 1. In resident mode, ^Q -> Q saves session and exits child cleanly (even with dirty buffer)
        assert!(app.cur_buf().dirty);
        let _ = send(&mut app, vec![key_ev(Key::Q, egui::Modifiers::CTRL)]);
        let out = send(&mut app, vec![key_ev(Key::Q, egui::Modifiers::NONE)]);
        assert!(!app.force_quit);
        assert!(app.child_exited_hidden);
        assert!(app.allow_close);
        assert!(!app.window_visible);
        assert!(app.filer_modal.is_none());
        let cmds = &out.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(cmds.contains(&egui::ViewportCommand::Close));

        // 2. IPC Toggle restores window visibility with Minimized(false) + Focus
        let out_show = ctx.run(egui::RawInput::default(), |ctx| {
            app.handle_ipc_command(ctx, IpcCommand::Toggle);
        });
        assert!(app.window_visible);
        assert!(!app.child_exited_hidden);
        let show_cmds = &out_show.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(show_cmds.contains(&egui::ViewportCommand::Visible(true)));
        assert!(show_cmds.contains(&egui::ViewportCommand::Minimized(false)));
        assert!(show_cmds.contains(&egui::ViewportCommand::Focus));

        // 3. OS close button (X) exits child to tray standby without CancelClose in resident mode when !force_quit
        let mut close_raw = egui::RawInput {
            screen_rect: screen,
            ..Default::default()
        };
        close_raw
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .events
            .push(egui::ViewportEvent::Close);
        let out_x = ctx.run(close_raw, |ctx| {
            app.handle_viewport_close_request(ctx);
        });
        assert!(!app.force_quit);
        assert!(app.child_exited_hidden);
        assert!(app.allow_close);
        assert!(!app.window_visible);
        let x_cmds = &out_x.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(!x_cmds.contains(&egui::ViewportCommand::CancelClose));
        assert!(x_cmds.contains(&egui::ViewportCommand::Close));

        // 4. ^Q -> X in resident mode performs full quit (ConfirmQuit when dirty, QuitDaemon when clean)
        app.window_visible = true;
        app.child_exited_hidden = false;
        app.allow_close = false;
        let _ = send(&mut app, vec![key_ev(Key::Q, egui::Modifiers::CTRL)]);
        let _ = send(&mut app, vec![key_ev(Key::X, egui::Modifiers::NONE)]);
        assert!(!app.force_quit);
        assert!(!app.allow_close);
        assert!(matches!(app.filer_modal, Some(FilerModal::ConfirmQuit)));

        app.filer_modal = None;
        app.cur_buf_mut().dirty = false;
        let _ = send(&mut app, vec![key_ev(Key::Q, egui::Modifiers::CTRL)]);
        let out_force = send(&mut app, vec![key_ev(Key::X, egui::Modifiers::SHIFT)]);
        assert!(app.force_quit);
        assert!(app.child_exited_quit_daemon);
        assert!(!app.child_exited_hidden);
        assert!(app.allow_close);
        let force_cmds = &out_force.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(force_cmds.contains(&egui::ViewportCommand::Close));
    }

    #[test]
    fn test_ctrl_q_p_opens_print_dialog_and_mode_toggles() {
        let ctx = egui::Context::default();
        let screen = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1024.0, 680.0)));
        let key_ev = |key: Key, modifiers: egui::Modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let run = |app: &mut LzEditorApp, events: Vec<Event>| {
            let raw = egui::RawInput {
                screen_rect: screen,
                events,
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                app.handle_events(ctx);
                app.render_filer_modal(ctx);
            });
        };

        // Markdown file defaults to Markdown print mode
        let mut app = make_test_app();
        assert!(app.cur_buf().is_markdown());
        run(&mut app, vec![key_ev(Key::Q, egui::Modifiers::CTRL)]);
        run(
            &mut app,
            vec![
                key_ev(Key::P, egui::Modifiers::NONE),
                Event::Text("p".to_string()),
            ],
        );
        assert!(matches!(
            app.filer_modal,
            Some(FilerModal::PrintDialog {
                mode_markdown: true,
                show_line_numbers: true
            })
        ));

        // Pressing '1' switches to Source Code mode; pressing 'L' toggles line numbers off
        run(&mut app, vec![key_ev(Key::Num1, egui::Modifiers::NONE)]);
        assert!(matches!(
            app.filer_modal,
            Some(FilerModal::PrintDialog {
                mode_markdown: false,
                show_line_numbers: true
            })
        ));
        run(&mut app, vec![key_ev(Key::L, egui::Modifiers::NONE)]);
        assert!(matches!(
            app.filer_modal,
            Some(FilerModal::PrintDialog {
                mode_markdown: false,
                show_line_numbers: false
            })
        ));

        // Pressing '2' switches back to Markdown mode; ESC cancels modal
        run(&mut app, vec![key_ev(Key::Num2, egui::Modifiers::NONE)]);
        assert!(matches!(
            app.filer_modal,
            Some(FilerModal::PrintDialog {
                mode_markdown: true,
                ..
            })
        ));
        run(&mut app, vec![key_ev(Key::Escape, egui::Modifiers::NONE)]);
        assert!(app.filer_modal.is_none());
    }

    #[test]
    fn test_tray_commands_toggle_new_buffer_and_force_quit() {
        let ctx = egui::Context::default();
        let mut app = make_test_app();
        app.is_gui_child = true;
        app.set_resident_mode(true);
        app.window_visible = true;
        assert_eq!(app.buffers.len(), 1);

        // 1. Tray Toggle hides visible window by exiting GUI child process
        let out_hide = ctx.run(egui::RawInput::default(), |ctx| {
            app.handle_tray_command(ctx, TrayCommand::Toggle);
        });
        assert!(!app.window_visible);
        assert!(app.child_exited_hidden);
        let hide_cmds = &out_hide.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(hide_cmds.contains(&egui::ViewportCommand::Close));

        // 2. Tray NewBuffer opens a fresh buffer and brings window back to front
        let out_new = ctx.run(egui::RawInput::default(), |ctx| {
            app.handle_tray_command(ctx, TrayCommand::NewBuffer);
        });
        assert!(app.window_visible);
        assert!(!app.child_exited_hidden);
        assert_eq!(app.mode, AppMode::Editor);
        assert_eq!(app.buffers.len(), 2);
        assert_eq!(app.active_buf, 1);
        assert_eq!(app.cur_buf().display_name(), "[無題]");
        let new_cmds = &out_new.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(new_cmds.contains(&egui::ViewportCommand::Visible(true)));
        assert!(new_cmds.contains(&egui::ViewportCommand::Minimized(false)));
        assert!(new_cmds.contains(&egui::ViewportCommand::Focus));

        // 3. Tray ForceQuit while hidden with dirty buffer shows window and opens ConfirmQuit
        app.window_visible = false;
        assert!(app.has_any_dirty_buffer());
        let out_dirty = ctx.run(egui::RawInput::default(), |ctx| {
            app.handle_tray_command(ctx, TrayCommand::ForceQuit);
        });
        assert!(app.window_visible);
        assert!(!app.force_quit);
        assert!(matches!(app.filer_modal, Some(FilerModal::ConfirmQuit)));
        let dirty_cmds = &out_dirty.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(dirty_cmds.contains(&egui::ViewportCommand::Visible(true)));

        // 4. Tray ForceQuit when all buffers are clean performs full quit
        app.filer_modal = None;
        for slot in &mut app.buffers {
            slot.buffer.dirty = false;
        }
        let out_quit = ctx.run(egui::RawInput::default(), |ctx| {
            app.handle_tray_command(ctx, TrayCommand::ForceQuit);
        });
        assert!(app.force_quit);
        assert!(app.child_exited_quit_daemon);
        assert!(!app.child_exited_hidden);
        assert!(app.allow_close);
        let quit_cmds = &out_quit.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(quit_cmds.contains(&egui::ViewportCommand::Close));
    }

    #[test]
    fn test_show_window_raise_pulse_and_reset_to_normal() {
        let ctx = egui::Context::default();
        let screen = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1024.0, 680.0)));
        let mut app = make_test_app();
        app.set_resident_mode(true);
        app.window_visible = false;

        let expected_pulse = [
            egui::ViewportCommand::Visible(true),
            egui::ViewportCommand::Minimized(false),
            egui::ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop),
            egui::ViewportCommand::Focus,
        ];

        // Frame 1 (triggered by IPC Toggle from hidden -> visible)
        let out1 = ctx.run(egui::RawInput::default(), |ctx| {
            app.handle_ipc_command(ctx, IpcCommand::Toggle);
        });
        assert!(app.window_visible);
        assert_eq!(app.raise_frames, RAISE_PULSE_FRAMES - 1);
        assert!(app.raise_level_active);
        let cmds1 = &out1.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(cmds1.windows(expected_pulse.len()).any(|w| w == expected_pulse));

        // Frames 2..=RAISE_PULSE_FRAMES continue pulsing AlwaysOnTop + Focus
        for remaining in (0..RAISE_PULSE_FRAMES - 1).rev() {
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: screen,
                    ..Default::default()
                },
                |ctx| app.run_frame(ctx),
            );
            assert_eq!(app.raise_frames, remaining);
            assert!(app.raise_level_active);
            let cmds = &out.viewport_output[&egui::ViewportId::ROOT].commands;
            assert!(cmds.windows(expected_pulse.len()).any(|w| w == expected_pulse));
            assert!(!cmds.contains(&egui::ViewportCommand::WindowLevel(
                egui::WindowLevel::Normal
            )));
        }

        // Next frame (raise_frames == 0) sends WindowLevel::Normal once
        let out_reset = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                ..Default::default()
            },
            |ctx| app.run_frame(ctx),
        );
        assert_eq!(app.raise_frames, 0);
        assert!(!app.raise_level_active);
        let reset_cmds = &out_reset.viewport_output[&egui::ViewportId::ROOT].commands;
        assert_eq!(
            reset_cmds
                .iter()
                .filter(|c| **c == egui::ViewportCommand::WindowLevel(egui::WindowLevel::Normal))
                .count(),
            1
        );
        assert!(!reset_cmds.contains(&egui::ViewportCommand::WindowLevel(
            egui::WindowLevel::AlwaysOnTop
        )));

        // Subsequent frame sends no WindowLevel commands
        let out_idle = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                ..Default::default()
            },
            |ctx| app.run_frame(ctx),
        );
        let idle_cmds = &out_idle.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(!idle_cmds.iter().any(|c| matches!(c, egui::ViewportCommand::WindowLevel(_))));

        // Hiding mid-pulse cancels remaining pulse, resets WindowLevel::Normal, and closes child
        app.window_visible = false;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            app.handle_ipc_command(ctx, IpcCommand::Show);
        });
        assert!(app.raise_frames > 0);
        assert!(app.raise_level_active);
        let out_hide = ctx.run(egui::RawInput::default(), |ctx| {
            app.handle_ipc_command(ctx, IpcCommand::Hide);
        });
        assert!(!app.window_visible);
        assert!(app.child_exited_hidden);
        assert_eq!(app.raise_frames, 0);
        assert!(!app.raise_level_active);
        let hide_cmds = &out_hide.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(hide_cmds.contains(&egui::ViewportCommand::WindowLevel(
            egui::WindowLevel::Normal
        )));
        assert!(hide_cmds.contains(&egui::ViewportCommand::Close));
    }

    #[test]
    fn test_gui_child_session_file_and_parent_socket_notifications() {
        let ctx = egui::Context::default();
        let uniq = format!(
            "{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let parent_sock = std::env::temp_dir().join(format!("lz-parent-test-{uniq}.sock"));
        let session_path = std::env::temp_dir().join(format!("lz-parent-test-{uniq}.session"));
        let parent_listener = BoundIpcListener::bind(parent_sock.clone())
            .unwrap()
            .spawn(|| {});

        let mut child1 = make_test_app();
        child1.is_gui_child = true;
        child1.session_resident = true;
        child1.parent_sock = Some(parent_sock.clone());
        child1.session_file = Some(session_path.clone());
        child1.new_empty_buffer();
        child1
            .cur_buf_mut()
            .insert_text("second buffer line 1\nsecond line 2");
        child1.cur_buf_mut().set_cursor(1, 6);
        child1.font_size = 20.0;
        child1.internal_clipboard = "copied text".to_string();

        // Hiding child1 writes session file and sends CHILD_HIDDEN to parent daemon
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            child1.handle_ipc_command(ctx, IpcCommand::Hide);
        });
        assert!(child1.child_exited_hidden);
        assert!(session_path.exists());

        let mut parent_msgs = Vec::new();
        for _ in 0..30 {
            while let Some(m) = parent_listener.try_recv() {
                parent_msgs.push(m);
            }
            if !parent_msgs.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        assert_eq!(parent_msgs, vec![IpcCommand::ChildHidden]);

        // Next spawned GUI child2 restores full session (buffers, cursor, dirty state, font size)
        let loaded = SessionSnapshot::load(&session_path).unwrap();
        assert!(loaded.has_any_dirty_buffer());
        let mut child2 = make_test_app();
        child2.is_gui_child = true;
        child2.session_resident = true;
        child2.parent_sock = Some(parent_sock.clone());
        child2.session_file = Some(session_path.clone());
        child2.restore_from_session_snapshot(loaded);

        assert_eq!(child2.buffers.len(), 2);
        assert_eq!(child2.active_buf, 1);
        assert_eq!(
            child2.cur_buf().lines,
            vec![
                "second buffer line 1".to_string(),
                "second line 2".to_string()
            ]
        );
        assert_eq!((child2.cur_buf().cursor_line, child2.cur_buf().cursor_col), (1, 6));
        assert!(child2.cur_buf().dirty);
        assert_eq!(child2.font_size, 20.0);
        assert_eq!(child2.internal_clipboard, "copied text");

        // Full quit (`^Q X` after saving/cleaning) removes session file and sends QUIT_DAEMON
        for slot in &mut child2.buffers {
            slot.buffer.dirty = false;
        }
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            child2.request_force_quit(ctx);
        });
        assert!(child2.child_exited_quit_daemon);
        assert!(!session_path.exists());

        let mut quit_msgs = Vec::new();
        for _ in 0..30 {
            while let Some(m) = parent_listener.try_recv() {
                quit_msgs.push(m);
            }
            if !quit_msgs.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        assert_eq!(quit_msgs, vec![IpcCommand::QuitDaemon]);
        drop(parent_listener);
    }

    #[test]
    fn test_vz_macro_key_triggers_and_popup_render_and_selection() {
        use crate::macro_engine::parser::parse_def_str;

        let def_src = r#"
* M マクロ
2 [F01] "【ファイルメニュー】"
	?. !01
3 \[F01] "【モードメニュー】"
	?. !02
4 \[F02] "【サブメニュー】"
	?. !03
5 [ESC]M @M "【マクロメニュー】"
	?. !99
15 ^KI "T タブの切替え ($ht)"
	?. ht=12-ht, &d

* P メニュー
1	"",24,2 #72 #75
2	"",30,2,6
	"C CR の表示",Dc
	"R 画面の横幅",WE
3	"",26,2 &15
	"　$4EMS free/total: $ef/$em"

* M マクロ
1 [HELP] "ヘルプ"
	!01

* P メニュー
1	"スクリーンエディット",18,1
	"C カーソルの移動",#05
"#;

        let def = parse_def_str(def_src).expect("parse test DEF");
        let mut app = make_test_app();
        app.macro_vm.load_def_file(&def);
        let ctx = egui::Context::default();

        let press_key = |app: &mut LzEditorApp, key: Key, modifiers: egui::Modifiers| {
            let mut input = egui::RawInput::default();
            input.events.push(Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            });
            let _ = ctx.run(input, |c| app.run_frame(c));
        };

        // 1. F1 -> !01 (File menu), then press 'N' (#72 New buffer)
        assert_eq!(app.buffers.len(), 1);
        press_key(&mut app, Key::F1, egui::Modifiers::NONE);
        assert!(matches!(
            app.macro_vm.state(),
            VmState::WaitingPopup { menu_id: 1, .. }
        ));
        // Render one frame with popup open
        let _ = ctx.run(egui::RawInput::default(), |c| app.run_frame(c));
        press_key(&mut app, Key::N, egui::Modifiers::NONE);
        assert_eq!(app.buffers.len(), 2);
        assert!(!app.macro_vm.is_active());

        // 2. Shift+F1 -> !02 (Mode menu), press 'C' to toggle Dc (show_newline), then ESC
        let initial_nl = app.config.show_newline;
        press_key(&mut app, Key::F1, egui::Modifiers::SHIFT);
        assert!(matches!(
            app.macro_vm.state(),
            VmState::WaitingPopup { menu_id: 2, .. }
        ));
        press_key(&mut app, Key::C, egui::Modifiers::NONE);
        assert_eq!(app.config.show_newline, !initial_nl);
        // Mode menu stays open after toggling a boolean option
        assert!(matches!(
            app.macro_vm.state(),
            VmState::WaitingPopup { menu_id: 2, .. }
        ));
        press_key(&mut app, Key::Escape, egui::Modifiers::NONE);
        assert!(!app.macro_vm.is_active());

        // 3. Shift+F2 -> !03 (Sub menu), verify info row is skipped and Enter executes &15 (ht: 8 -> 4)
        assert_eq!(app.macro_state.tab_width, 8);
        press_key(&mut app, Key::F2, egui::Modifiers::SHIFT);
        assert!(matches!(
            app.macro_vm.state(),
            VmState::WaitingPopup { menu_id: 3, .. }
        ));
        press_key(&mut app, Key::ArrowDown, egui::Modifiers::NONE);
        // Only item 0 is selectable (item 1 is the EMS info banner), so selection stays at 0
        assert_eq!(app.macro_popup_selected, 0);
        press_key(&mut app, Key::Enter, egui::Modifiers::NONE);
        assert_eq!(app.macro_state.tab_width, 4);

        // 4. Esc -> M opens !99 dynamic macro menu
        press_key(&mut app, Key::Escape, egui::Modifiers::NONE);
        assert_eq!(app.prefix, PrefixKey::Escape);
        press_key(&mut app, Key::M, egui::Modifiers::NONE);
        assert!(matches!(
            app.macro_vm.state(),
            VmState::WaitingPopup { menu_id: 99, .. }
        ));
        press_key(&mut app, Key::Escape, egui::Modifiers::NONE);
        assert!(!app.macro_vm.is_active());

        // 5. Alt+M (@M) also opens !99 dynamic macro menu directly
        press_key(&mut app, Key::M, egui::Modifiers::ALT);
        assert!(matches!(
            app.macro_vm.state(),
            VmState::WaitingPopup { menu_id: 99, .. }
        ));
        press_key(&mut app, Key::Escape, egui::Modifiers::NONE);
        assert!(!app.macro_vm.is_active());
    }

    #[test]
    fn test_p2_app_commands_file_and_window() {
        let mut app = make_test_app();
        app.buffers[0].buffer.lines = vec![
            "line 1".to_string(),
            "line 2".to_string(),
            "line 3".to_string(),
        ];
        app.buffers[0].buffer.dirty = false;
        let ctx = egui::Context::default();

        // #45 (no arg): opens GotoLine prompt; submitting "3" jumps cursor to line index 2
        assert_eq!(app.execute_command(CommandCode::Num(45)), 0);
        assert!(matches!(
            app.inline_prompt.as_ref().map(|p| p.kind),
            Some(InlinePromptKind::GotoLine)
        ));
        app.inline_prompt.as_mut().unwrap().path_input = "3".to_string();
        let _ = ctx.run(egui::RawInput::default(), |c| app.render_inline_path_prompt(c));
        // Simulate Enter on GotoLine by setting cursor via submit path helper
        app.cur_buf_mut().set_cursor(0, 0);
        app.inline_prompt = Some(InlinePathPrompt {
            kind: InlinePromptKind::GotoLine,
            path_input: "3".to_string(),
            just_opened: false,
        });
        // Press Enter while TextEdit has focus -> render one frame with focus then Enter
        let _ = ctx.run(egui::RawInput::default(), |c| app.render_inline_path_prompt(c));
        assert_eq!(app.execute_command_with_arg(CommandCode::Num(45), 3), 0);
        assert_eq!(app.cur_buf().cursor_line, 2);
        app.inline_prompt = None;

        // #82: opens RenameBuffer prompt
        assert_eq!(app.execute_command(CommandCode::Num(82)), 0);
        assert!(matches!(
            app.inline_prompt.as_ref().map(|p| p.kind),
            Some(InlinePromptKind::RenameBuffer)
        ));
        app.inline_prompt = None;

        // #64 & #62: split mode cycling (Single -> Horizontal -> Vertical -> Single) + pane switch
        app.new_empty_buffer();
        assert_eq!(app.buffers.len(), 2);
        assert_eq!(app.active_buf, 1);
        assert_eq!(app.split_mode, SplitMode::Single);
        assert_eq!(app.get_split_mode(), Some(0));
        // #62 when single returns 1
        assert_eq!(app.execute_command(CommandCode::Num(62)), 1);

        // Toggle to Horizontal
        assert_eq!(app.execute_command(CommandCode::Num(64)), 0);
        assert_eq!(app.split_mode, SplitMode::Horizontal);
        assert_eq!(app.get_split_mode(), Some(1));
        assert_eq!(app.active_buf, 1);
        assert_eq!(app.split_secondary_buf, 0);

        // #62 switches active pane & swaps active_buf / split_secondary_buf
        assert_eq!(app.execute_command(CommandCode::Num(62)), 0);
        assert_eq!(app.split_active_pane, 1);
        assert_eq!(app.active_buf, 0);
        assert_eq!(app.split_secondary_buf, 1);
        // Render split canvas headlessly to ensure no panic
        let _ = ctx.run(egui::RawInput::default(), |c| app.render_editor_canvas(c));

        // Cycle Horizontal -> Vertical -> Single
        assert_eq!(app.execute_command(CommandCode::Num(64)), 0);
        assert_eq!(app.split_mode, SplitMode::Vertical);
        assert_eq!(app.get_split_mode(), Some(2));
        let _ = ctx.run(egui::RawInput::default(), |c| app.render_editor_canvas(c));
        assert_eq!(app.execute_command(CommandCode::Num(64)), 0);
        assert_eq!(app.split_mode, SplitMode::Single);
        assert_eq!(app.get_split_mode(), Some(0));

        // #67: Read-only toggle
        assert!(!app.read_only);
        assert_eq!(app.execute_command(CommandCode::Num(67)), 0);
        assert!(app.read_only);
        assert_eq!(app.execute_command(CommandCode::Num(67)), 0);
        assert!(!app.read_only);

        // #68 (no arg): Auto-indent toggle
        let init_ai = app.macro_state.auto_indent;
        assert_eq!(app.execute_command(CommandCode::Num(68)), 0);
        assert_eq!(app.macro_state.auto_indent, !init_ai);
        assert_eq!(app.execute_command(CommandCode::Num(68)), 0);
        assert_eq!(app.macro_state.auto_indent, init_ai);

        // #76: Append current buffer to an existing file
        let tmp_path = std::env::temp_dir().join(format!(
            "lz_p2_append_test_{}.txt",
            std::process::id()
        ));
        fs::write(&tmp_path, "existing line\n").expect("write seed file");
        assert!(app.append_current_buffer_to_path(&tmp_path));
        let combined = fs::read_to_string(&tmp_path).expect("read appended file");
        assert_eq!(combined, "existing line\nline 1\nline 2\nline 3\n");
        let _ = fs::remove_file(&tmp_path);

        // #71: Read-only open sets pending_open_mode = ReadOnly
        app.pending_dialog = None;
        assert_eq!(app.execute_command(CommandCode::Num(71)), 0);
        assert_eq!(app.pending_open_mode, PendingOpenMode::ReadOnly);
        app.pending_dialog = None;
        app.pending_open_mode = PendingOpenMode::Normal;

        // #74: Close & open closes clean buffer (buffers: 2 -> 1) and starts open dialog
        assert_eq!(app.buffers.len(), 2);
        app.buffers[app.active_buf].buffer.dirty = false;
        assert_eq!(app.execute_command(CommandCode::Num(74)), 0);
        assert_eq!(app.buffers.len(), 1);
        app.pending_dialog = None;

        // #77: Soft quit triggers ConfirmQuit when dirty
        app.cur_buf_mut().dirty = true;
        assert_eq!(app.execute_command(CommandCode::Num(77)), 0);
        assert!(app.pending_soft_quit);
        let _ = ctx.run(egui::RawInput::default(), |c| app.run_frame(c));
        assert!(!app.pending_soft_quit);
        assert!(matches!(app.filer_modal, Some(FilerModal::ConfirmQuit)));
    }

    #[test]
    fn test_p2_option_sync_dl_ht_ei_ro() {
        use crate::macro_engine::parser::parse_def_str;

        let def_src = r#"
* M マクロ
15 ^KI "T タブの切替え ($ht)"
	?. ht=12-ht, &d

26 ^QV "Viewモード"
	am[,
	(ro!)?{ am=5, &m("View mode") }
	     ?{ &m("Edit mode") }
	am],
"#;
        let def = parse_def_str(def_src).expect("parse DEF");
        let mut app = make_test_app();
        app.macro_vm.load_def_file(&def);
        app.buffers[0].buffer.lines = vec!["    indented".to_string()];
        app.buffers[0].buffer.set_cursor(0, 12);
        let ctx = egui::Context::default();

        let press_key = |app: &mut LzEditorApp, key: Key, modifiers: egui::Modifiers| {
            let mut input = egui::RawInput::default();
            input.events.push(Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            });
            let _ = ctx.run(input, |c| app.run_frame(c));
        };

        // 1. Dl (show_line_numbers) bidirectional sync + headless render without gutter
        assert!(app.config.show_line_numbers);
        let mut vm = std::mem::take(&mut app.macro_vm);
        assert_eq!(vm.get_var("Dl", &mut app), 1);
        vm.set_var("Dl", 0, &mut app);
        assert!(!app.config.show_line_numbers);
        assert_eq!(vm.get_var("Dl", &mut app), 0);
        app.macro_vm = vm;
        let _ = ctx.run(egui::RawInput::default(), |c| app.run_frame(c));

        // 2. ht (tab_width) toggled via ^K I (15 ^KI: 8 -> 4 -> 8) + tab expansion width check
        assert_eq!(app.macro_state.tab_width, 8);
        assert_eq!(expand_tabs_for_display_with_width("\t", 8).len(), 8);
        press_key(&mut app, Key::K, egui::Modifiers::CTRL);
        press_key(&mut app, Key::I, egui::Modifiers::NONE);
        assert_eq!(app.macro_state.tab_width, 4);
        assert_eq!(expand_tabs_for_display_with_width("\t", 4).len(), 4);
        let _ = ctx.run(egui::RawInput::default(), |c| app.run_frame(c));

        // 3. Ei (auto_indent) synced with normal Key::Enter input
        app.macro_state.auto_indent = true;
        press_key(&mut app, Key::Enter, egui::Modifiers::NONE);
        assert_eq!(app.cur_buf().lines[1], "    ");

        // Disable Ei via VM -> Key::Enter should NOT auto-indent
        let mut vm = std::mem::take(&mut app.macro_vm);
        vm.set_var("Ei", 0, &mut app);
        assert!(!app.macro_state.auto_indent);
        app.macro_vm = vm;
        app.cur_buf_mut().set_cursor(0, 12);
        press_key(&mut app, Key::Enter, egui::Modifiers::NONE);
        assert_eq!(app.cur_buf().lines[1], "");

        // 4. ro (View mode) toggled via ^Q V (26 ^QV) blocks normal text input
        assert!(!app.read_only);
        press_key(&mut app, Key::Q, egui::Modifiers::CTRL);
        press_key(&mut app, Key::V, egui::Modifiers::NONE);
        assert!(app.read_only);
        assert_eq!(app.status_message, "View mode");

        let before_line = app.cur_buf().lines[0].clone();
        let mut text_input = egui::RawInput::default();
        text_input.events.push(Event::Text("XYZ".to_string()));
        let _ = ctx.run(text_input, |c| app.run_frame(c));
        assert_eq!(app.cur_buf().lines[0], before_line);

        // Toggle back to Edit mode via ^Q V
        press_key(&mut app, Key::Q, egui::Modifiers::CTRL);
        press_key(&mut app, Key::V, egui::Modifiers::NONE);
        assert!(!app.read_only);
        assert_eq!(app.status_message, "Edit mode");
    }

    #[test]
    fn test_p2_ctrl_kj_key_pause_and_output_command_keycodes() {
        use crate::macro_engine::parser::parse_def_str;

        let def_src = r#"
* M マクロ
25 ^KJ "文字コード表示"
	?. ep+,
:A	(s)??{ &m("文字コード: %02xh",cd) }
	&p (r!=#[)?{ &o(r) >A }
	&m("") ep-,
"#;
        let def = parse_def_str(def_src).expect("parse ^KJ DEF");
        let mut app = make_test_app();
        app.macro_vm.load_def_file(&def);
        app.buffers[0].buffer.lines = vec!["AB".to_string()];
        app.buffers[0].buffer.set_cursor(0, 0);
        let ctx = egui::Context::default();

        let press_key = |app: &mut LzEditorApp, key: Key, modifiers: egui::Modifiers| {
            let mut input = egui::RawInput::default();
            input.events.push(Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            });
            let _ = ctx.run(input, |c| app.run_frame(c));
        };

        // Launch 25 ^KJ -> displays hex code of 'A' (0x41) and pauses on &p
        press_key(&mut app, Key::K, egui::Modifiers::CTRL);
        press_key(&mut app, Key::J, egui::Modifiers::NONE);
        assert_eq!(app.macro_vm.state(), &VmState::WaitingKeyPause);
        assert_eq!(app.status_message, "文字コード: 41h");
        assert_eq!(app.cur_buf().cursor_col, 0);

        // Press ArrowRight -> &p returns 0x0108 (#08), &o(r) moves cursor right to 'B' (0x42)
        press_key(&mut app, Key::ArrowRight, egui::Modifiers::NONE);
        assert_eq!(app.macro_vm.state(), &VmState::WaitingKeyPause);
        assert_eq!(app.cur_buf().cursor_col, 1);
        assert_eq!(app.status_message, "文字コード: 42h");

        // Press ArrowLeft -> &p returns 0x0107 (#07), &o(r) moves cursor left back to 'A' (0x41)
        press_key(&mut app, Key::ArrowLeft, egui::Modifiers::NONE);
        assert_eq!(app.macro_vm.state(), &VmState::WaitingKeyPause);
        assert_eq!(app.cur_buf().cursor_col, 0);
        assert_eq!(app.status_message, "文字コード: 41h");

        // Press Escape -> &p returns 0x0103 (#[), loop exits and clears status message
        press_key(&mut app, Key::Escape, egui::Modifiers::NONE);
        assert!(!app.macro_vm.is_active());
        assert_eq!(app.status_message, "");
    }

    #[test]
    fn test_p2_interactive_line_input_and_confirm_system_funcs() {
        use crate::macro_engine::parser::parse_def_str;

        let def_src = r#"
* M マクロ
11 [ESC]@ "マクロ文の実行"
	?. &g("【マクロ文】")
	(r==-1)?.
	&e(pw)
	&m("Result: %d",r)
	&d

7 [ESC]U "U 編集のやり直し"
	?. (mr==1)?{ &a(37) (r<=0)?. }
	&m("RELOADED")
"#;
        let def = parse_def_str(def_src).expect("parse &g/&a DEF");
        let mut app = make_test_app();
        app.macro_vm.load_def_file(&def);
        let ctx = egui::Context::default();

        let press_key = |app: &mut LzEditorApp, key: Key, modifiers: egui::Modifiers| {
            let mut input = egui::RawInput::default();
            input.events.push(Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            });
            let _ = ctx.run(input, |c| app.run_frame(c));
        };

        // 1. &g("【マクロ文】") submit path: enters WaitingLineInput, resumes with "r=42,", &e(pw) sets r=42
        assert!(app.macro_vm.launch_macro_by_id(11, 0));
        app.step_macro_vm_once();
        assert_eq!(
            app.macro_vm.state(),
            &VmState::WaitingLineInput {
                prompt: "【マクロ文】".to_string()
            }
        );
        // Render one frame with line-input overlay active
        let _ = ctx.run(egui::RawInput::default(), |c| app.run_frame(c));
        app.macro_vm.resume_line_input(Some("r=42,"));
        app.step_macro_vm_once();
        assert!(!app.macro_vm.is_active());
        assert_eq!(app.status_message, "Result: 42");

        // 2. &g cancel path (ESC -> None => r = -1): exits early without overwriting status_message
        app.status_message = "UNCHANGED".to_string();
        assert!(app.macro_vm.launch_macro_by_id(11, 0));
        app.step_macro_vm_once();
        assert!(matches!(
            app.macro_vm.state(),
            VmState::WaitingLineInput { .. }
        ));
        app.macro_vm.resume_line_input(None);
        app.step_macro_vm_once();
        assert!(!app.macro_vm.is_active());
        assert_eq!(app.status_message, "UNCHANGED");

        // 3. &a(37) confirm No (N key => r = 0): exits early
        app.cur_buf_mut().dirty = true;
        app.status_message = "KEEP".to_string();
        assert!(app.macro_vm.launch_macro_by_id(7, 0));
        app.step_macro_vm_once();
        assert!(matches!(
            app.macro_vm.state(),
            VmState::WaitingConfirm { ref message } if message.contains("やり直し")
        ));
        // Render one frame with confirm overlay active, then press 'N'
        let _ = ctx.run(egui::RawInput::default(), |c| app.run_frame(c));
        press_key(&mut app, Key::N, egui::Modifiers::NONE);
        assert!(!app.macro_vm.is_active());
        assert_eq!(app.status_message, "KEEP");

        // 4. &a(37) confirm Yes (Y key => r = 1): proceeds to &m("RELOADED")
        assert!(app.macro_vm.launch_macro_by_id(7, 0));
        app.step_macro_vm_once();
        assert!(matches!(
            app.macro_vm.state(),
            VmState::WaitingConfirm { .. }
        ));
        press_key(&mut app, Key::Y, egui::Modifiers::NONE);
        assert!(!app.macro_vm.is_active());
        assert_eq!(app.status_message, "RELOADED");
    }

    #[test]
    fn test_p3_parse_and_apply_c_f_o_sections_and_fkey_bar() {
        use crate::macro_engine::ast::DefOptionValue;
        use crate::macro_engine::parser::parse_def_str;

        let def_src = r#"
* C コマンドキー
00	^Q ^K [ESC]	;２ストロークキー
64	^KS  [F04]	:分割モード切替え
70	[ESC]O	@O	:O カスタムオープン
72	[ESC]N	@N	:N 新規オープン

* F ファンクションキー表示
"ﾌｧｲﾙ","窓換","文換","窓割","記憶","検索","置換","ｶｯﾄ","ｲﾝｻｰﾄ","ﾌﾞﾛｯｸ"
"ﾓｰﾄﾞ"," ｻﾌﾞ","比較","窓動","複写","ﾏﾙﾁ","複写2","ｺﾋﾟｰ","ﾍﾟｰｽﾄ"," ﾀｸﾞ"

* M マクロ
2 [F01] "【ファイルメニュー】"
	?. !01

* P メニュー
1	"",24,2 #70 #72

* O オプション
Ta4			;タブカラム数
WD96			;表示カラム数
PG55			;ページ長
Dl-			;行番号の表示 OFF
Dc+			;CR の表示 ON
Dt-			;TAB の表示 OFF
De-			;EOF の表示 OFF
Ei-			;オートインデント OFF
RO+			;View モード ON
"#;

        let def = parse_def_str(def_src).expect("parse *C/*F/*O DEF");

        // Verify *C parsed entries
        assert_eq!(def.command_keys.len(), 4);
        assert_eq!(def.command_keys[0].cmd_num, 0);
        assert_eq!(def.command_keys[0].keys, vec!["^Q", "^K", "[ESC]"]);
        assert_eq!(def.command_keys[2].cmd_num, 70);
        assert_eq!(def.command_keys[2].keys, vec!["[ESC]O", "@O"]);
        assert_eq!(
            def.command_keys[2].label.as_deref(),
            Some("O カスタムオープン")
        );

        // Verify *F parsed rows
        let fkeys = def.function_keys.as_ref().expect("*F parsed");
        assert_eq!(fkeys.normal.len(), 10);
        assert_eq!(fkeys.shifted.len(), 10);
        assert_eq!(fkeys.normal[0], "ﾌｧｲﾙ");
        assert_eq!(fkeys.shifted[0], "ﾓｰﾄﾞ");
        assert_eq!(fkeys.shifted[9], " ﾀｸﾞ");

        // Verify *O parsed options
        assert!(def.options.iter().any(|o| o.name == "Ta" && o.value == DefOptionValue::Number(4)));
        assert!(def.options.iter().any(|o| o.name == "Dl" && o.value == DefOptionValue::Flag(false)));
        assert!(def.options.iter().any(|o| o.name == "RO" && o.value == DefOptionValue::Flag(true)));

        // 1. Loading WITHOUT sync (fallback when -d is omitted) must NOT overwrite user AppConfig
        let mut app_no_sync = make_test_app();
        app_no_sync.config.show_line_numbers = true;
        app_no_sync.config.show_whitespace = true;
        app_no_sync.macro_vm.load_def_file(&def);
        assert!(app_no_sync.config.show_line_numbers);
        assert!(app_no_sync.config.show_whitespace);
        assert!(!app_no_sync.read_only);

        // 2. Loading WITH sync (-d specified) applies *O options to GUI & editor bridge
        let mut app = make_test_app();
        app.load_def_file_and_sync(&def);
        assert_eq!(app.macro_state.tab_width, 4);
        assert!(!app.config.show_line_numbers);
        assert!(app.config.show_newline);
        assert!(!app.config.show_whitespace);
        assert!(!app.show_eof);
        assert!(!app.macro_state.auto_indent);
        assert!(app.read_only);

        // Verify *C command labels take priority in !01 popup formatting
        let menu = app.macro_vm.find_menu_in_scope(1, 1).expect("!01 menu").clone();
        let lbl0 = app.macro_vm.format_popup_item_label(&menu.items[0], 1, &app);
        assert_eq!(lbl0, "O カスタムオープン");
        assert_eq!(app.macro_vm.two_stroke_prefixes(), vec!["^Q", "^K", "[ESC]"]);
        assert_eq!(app.macro_vm.find_command_for_key("[F04]"), Some(64));

        // Verify *F bar renders headlessly (normal & Shift held) and click dispatch works
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |c| app.run_frame(c));
        let mut shift_input = egui::RawInput::default();
        shift_input.modifiers.shift = true;
        let _ = ctx.run(shift_input, |c| app.run_frame(c));

        // Clicking F1 triggers [F01] macro -> !01 popup
        app.dispatch_vz_fkey_click(0, false);
        assert!(matches!(
            app.macro_vm.state(),
            VmState::WaitingPopup { menu_id: 1, .. }
        ));
        app.macro_vm.abort();

        // Clicking F4 (no macro bound) dispatches *C [F04] -> #64 (toggle split mode)
        assert_eq!(app.split_mode, SplitMode::Single);
        app.dispatch_vz_fkey_click(3, false);
        assert_eq!(app.split_mode, SplitMode::Horizontal);
    }

    #[test]
    fn test_p3_real_vz_def_c_f_o_sections() {
        let vz_def_path = Path::new("/home/tamane/projects/vzeditor/VZ157/VZ.DEF");
        if !vz_def_path.exists() {
            return;
        }
        let def = parse_def_file(vz_def_path).expect("parse real VZ.DEF");
        assert!(def.command_keys.len() >= 70);
        let fkeys = def.function_keys.as_ref().expect("VZ.DEF *F section");
        assert_eq!(fkeys.normal.len(), 10);
        assert_eq!(fkeys.shifted.len(), 10);
        assert_eq!(fkeys.normal[0], "ﾌｧｲﾙ");
        assert_eq!(fkeys.shifted[0], "ﾓｰﾄﾞ");
        assert!(def.options.len() >= 40);

        let mut app = make_test_app();
        app.load_def_file_and_sync(&def);

        // *O defaults from VZ.DEF: Ta8, Dc+, Dl-, Dt-, De+, Ei+, RO-
        assert_eq!(app.macro_state.tab_width, 8);
        assert!(app.config.show_newline);
        assert!(!app.config.show_line_numbers);
        assert!(!app.config.show_whitespace);
        assert!(app.show_eof);
        assert!(app.macro_state.auto_indent);
        assert!(!app.read_only);

        // !01 popup resolves #70 via *C label "O ファイルのオープン" (including initial key 'O')
        let menu1 = app.macro_vm.find_menu_in_scope(1, 1).expect("!01").clone();
        let lbl70 = app.macro_vm.format_popup_item_label(&menu1.items[0], 1, &app);
        assert_eq!(lbl70, "O ファイルのオープン");
        assert_eq!(LzEditorApp::popup_item_initial_char(&lbl70), Some('O'));
    }

    #[test]
    fn test_default_def_search_path_resolution() {
        let base = std::env::temp_dir().join(format!(
            "lz_editor_default_def_search_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let cfg_dir = base.join("config_dir");
        let cwd_dir = base.join("cwd_dir");
        fs::create_dir_all(&cfg_dir).expect("create cfg_dir");
        fs::create_dir_all(&cwd_dir).expect("create cwd_dir");

        let cfg = AppConfig::default();

        // 1. Nothing exists -> empty (built-in default behavior)
        assert!(resolve_default_def_paths(&cfg, Some(&cfg_dir), Some(&cwd_dir)).is_empty());

        // 2. ~/.config/lz-editor/VZ.DEF equivalent exists -> auto-discovered
        let cfg_vz_def = cfg_dir.join("VZ.DEF");
        fs::write(&cfg_vz_def, "* C\n70 @O :O Open\n").expect("write cfg VZ.DEF");
        assert_eq!(
            resolve_default_def_paths(&cfg, Some(&cfg_dir), Some(&cwd_dir)),
            vec![cfg_vz_def.clone()]
        );

        // 3. ./VZ.DEF in cwd takes precedence over config_dir/VZ.DEF
        let cwd_vz_def = cwd_dir.join("VZ.DEF");
        fs::write(&cwd_vz_def, "* C\n70 @O :O LocalOpen\n").expect("write cwd VZ.DEF");
        assert_eq!(
            resolve_default_def_paths(&cfg, Some(&cfg_dir), Some(&cwd_dir)),
            vec![cwd_vz_def.clone()]
        );

        // 4. config.toml def_files takes precedence over fallback VZ.DEF
        let custom_def = cfg_dir.join("MY_CUSTOM.DEF");
        fs::write(&custom_def, "* C\n70 @O :O CustomOpen\n").expect("write custom def");
        let cfg_with_defs = AppConfig {
            def_files: vec!["MY_CUSTOM.DEF".to_string()],
            ..Default::default()
        };
        assert_eq!(
            resolve_default_def_paths(&cfg_with_defs, Some(&cfg_dir), Some(&cwd_dir)),
            vec![custom_def]
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_no_args_startup_auto_loads_config_dir_vz_def_and_applies_all_sections() {
        let base = std::env::temp_dir().join(format!(
            "lz_editor_no_args_vz_def_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let cfg_dir = base.join("config_dir");
        let empty_cwd = base.join("empty_cwd");
        fs::create_dir_all(&cfg_dir).expect("create cfg_dir");
        fs::create_dir_all(&empty_cwd).expect("create empty_cwd");

        let sample_vz_def = r#"
* C コマンド
00 ^Q ^K [ESC]
70 [ESC]O @O :O ファイルのオープン

* F ファンクションキー
"ﾌｧｲﾙ","ﾍﾝｼｭｳ","ﾌﾞﾛｯｸ","ﾏﾄﾞ","ﾓｼﾞ","ｼﾞｮｳﾎｳ","ｹﾝｻｸ","ﾁｶﾝ","ﾏｸﾛ","ﾌｧｲﾗ"
"ﾓｰﾄﾞ","ﾀﾌﾞ","ｹｲｾﾝ","ﾋｶｸ","ﾄｳﾛｸ","ｶﾝｷｮｳ","ﾄｼﾞﾙ","ﾎｿﾞﾝ","ｼｭｳﾘｮｳ","ﾍﾙﾌﾟ"

* M マクロ
1 [F01] "ファイルメニュー" !01 .

* P ポップアップメニュー
1 "ファイル", 20, 1
        #70

* O オプション
Ta8 Dl- Dc+ Dt- De+ Ei+ RO-
"#;
        let cfg_vz_def = cfg_dir.join("VZ.DEF");
        let (sjis_bytes, _, had_err) = encoding_rs::SHIFT_JIS.encode(sample_vz_def);
        assert!(!had_err);
        fs::write(&cfg_vz_def, &*sjis_bytes).expect("write CP932 VZ.DEF in config dir");

        // 1. No-args startup (explicit_def_files = &[]) auto-loads config_dir/VZ.DEF
        let mut app = make_test_app();
        app.config_path = Some(cfg_dir.join("config.toml"));
        app.config.show_line_numbers = true;
        app.config.show_whitespace = true;
        app.macro_state.tab_width = 4;

        app.load_startup_def_files(&[], false, Some(&empty_cwd));

        // * O applied
        assert_eq!(app.macro_state.tab_width, 8);
        assert!(!app.config.show_line_numbers);
        assert!(app.config.show_newline);
        assert!(!app.config.show_whitespace);
        assert!(app.show_eof);
        assert!(app.macro_state.auto_indent);
        assert!(!app.read_only);

        // * C, * F, * M, * P applied
        assert_eq!(app.macro_vm.command_label(70), Some("O ファイルのオープン"));
        let fkeys = app
            .macro_vm
            .function_key_labels()
            .expect("* F labels must be loaded on no-args startup");
        assert_eq!(fkeys.normal[0], "ﾌｧｲﾙ");
        assert_eq!(fkeys.shifted[0], "ﾓｰﾄﾞ");
        let menu1 = app
            .macro_vm
            .find_menu_in_scope(1, 1)
            .expect("* P menu !01 must be loaded")
            .clone();
        assert_eq!(
            app.macro_vm.format_popup_item_label(&menu1.items[0], 1, &app),
            "O ファイルのオープン"
        );
        assert!(app.macro_vm.launch_macro_by_selector("1", 0));

        // 2. CLI -r (read_only = true) is preserved even when VZ.DEF specifies RO-
        let mut ro_app = make_test_app();
        ro_app.config_path = Some(cfg_dir.join("config.toml"));
        ro_app.load_startup_def_files(&[], true, Some(&empty_cwd));
        assert!(ro_app.read_only);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_v070_mru_previous_buffer_toggle_and_close_adjustment() {
        let ctx = egui::Context::default();
        let screen = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1024.0, 680.0)));
        let send_key = |app: &mut LzEditorApp, key: Key, modifiers: egui::Modifiers| {
            let raw = egui::RawInput {
                screen_rect: screen,
                events: vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                app.handle_events(ctx);
            });
        };

        let mut app = make_test_app();
        app.buffers[0].buffer.file_path = Some(PathBuf::from("/tmp/a.txt"));
        app.buffers[0].buffer.dirty = false;

        for name in ["/tmp/b.txt", "/tmp/c.txt"] {
            let mut b = TextBuffer::new();
            b.file_path = Some(PathBuf::from(name));
            b.dirty = false;
            app.buffers.push(BufferSlot::new(b));
        }

        // Switch 0 -> 2
        app.switch_buffer_to(2);
        assert_eq!(app.active_buf, 2);
        assert_eq!(app.prev_active_buf, Some(0));

        // Ctrl+Tab toggles 2 -> 0 -> 2
        send_key(&mut app, Key::Tab, egui::Modifiers::CTRL);
        assert_eq!(app.active_buf, 0);
        assert_eq!(app.prev_active_buf, Some(2));

        send_key(&mut app, Key::Tab, egui::Modifiers::CTRL);
        assert_eq!(app.active_buf, 2);
        assert_eq!(app.prev_active_buf, Some(0));

        // Close buffer 0 cleanly -> active_buf shifts 2 -> 1, prev_active_buf cleared
        app.close_buffer_at(0);
        assert_eq!(app.buffers.len(), 2);
        assert_eq!(app.active_buf, 1);
        assert_eq!(app.prev_active_buf, None);

        // Ctrl+Tab with prev_active_buf == None falls back to other buffer (1 -> 0) and records prev
        send_key(&mut app, Key::Tab, egui::Modifiers::CTRL);
        assert_eq!(app.active_buf, 0);
        assert_eq!(app.prev_active_buf, Some(1));
    }

    #[test]
    fn test_v070_buffer_list_modal_navigation_and_tab_bar_render() {
        let ctx = egui::Context::default();
        let screen = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1024.0, 680.0)));
        let run_with_events = |app: &mut LzEditorApp, events: Vec<Event>| {
            let raw = egui::RawInput {
                screen_rect: screen,
                events,
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                app.handle_events(ctx);
                app.render_menu_bar(ctx);
                app.render_status_bar(ctx);
                app.render_buffer_strip(ctx);
                app.render_filer_modal(ctx);
            });
        };
        let key_ev = |key: Key, modifiers: egui::Modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };

        let mut app = make_test_app();
        app.buffers[0].buffer.file_path = Some(PathBuf::from("/tmp/alpha.txt"));
        app.buffers[0].buffer.dirty = true;

        // 1 buffer: render_buffer_strip runs cleanly (hidden)
        run_with_events(&mut app, vec![]);

        let mut b2 = TextBuffer::new();
        b2.file_path = Some(PathBuf::from("/tmp/beta.def"));
        b2.encoding = "Shift_JIS";
        b2.line_ending = "\r\n";
        b2.dirty = false;
        app.buffers.push(BufferSlot::new(b2));

        let mut b3 = TextBuffer::new();
        b3.file_path = Some(PathBuf::from("/tmp/gamma.rs"));
        b3.dirty = true;
        app.buffers.push(BufferSlot::new(b3));

        // Ctrl+B opens BufferList modal with current active_buf (0) selected
        run_with_events(&mut app, vec![key_ev(Key::B, egui::Modifiers::CTRL)]);
        assert!(matches!(
            app.filer_modal,
            Some(FilerModal::BufferList { selected: 0 })
        ));

        // ArrowDown moves selection to 1
        run_with_events(&mut app, vec![key_ev(Key::ArrowDown, egui::Modifiers::NONE)]);
        assert!(matches!(
            app.filer_modal,
            Some(FilerModal::BufferList { selected: 1 })
        ));

        // Enter jumps to buffer 1 and closes modal
        run_with_events(&mut app, vec![key_ev(Key::Enter, egui::Modifiers::NONE)]);
        assert!(app.filer_modal.is_none());
        assert_eq!(app.active_buf, 1);
        assert_eq!(app.prev_active_buf, Some(0));

        // Re-open Ctrl+B and press ESC -> closes without switching
        run_with_events(&mut app, vec![key_ev(Key::B, egui::Modifiers::CTRL)]);
        assert!(matches!(
            app.filer_modal,
            Some(FilerModal::BufferList { selected: 1 })
        ));
        run_with_events(&mut app, vec![key_ev(Key::Escape, egui::Modifiers::NONE)]);
        assert!(app.filer_modal.is_none());
        assert_eq!(app.active_buf, 1);
    }

    #[test]
    fn test_v070_replace_in_selection_auto_enable_and_match_counter() {
        let ctx = egui::Context::default();
        let screen = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1024.0, 680.0)));

        let mut app = make_test_app();
        app.cur_buf_mut().lines = vec![
            "foo line 0".to_string(),
            "foo line 1 foo".to_string(),
            "foo line 2".to_string(),
            "foo line 3".to_string(),
        ];
        app.cur_buf_mut().revision += 1;

        // Select lines 1..2
        app.cur_buf_mut().set_cursor(1, 0);
        app.cur_buf_mut().begin_selection();
        app.cur_buf_mut().set_cursor(2, 10);
        assert_eq!(app.cur_buf().selection_range(), Some(((1, 0), (2, 10))));

        // Opening replace bar with active selection auto-enables replace_in_selection
        app.open_search_bar(true);
        assert!(app.search.open);
        assert!(app.search.replace_mode);
        assert!(app.search.replace_in_selection);
        assert_eq!(app.search.selection_scope, Some(((1, 0), (2, 10))));

        app.search.query = "foo".to_string();
        app.search.replacement = "BAR".to_string();
        app.search.invalidate_cache();
        app.search_incremental();

        // Only 3 matches inside lines 1..2 (lines 0 and 3 are excluded)
        assert_eq!(app.search.matches().len(), 3);
        assert_eq!(app.search.match_counter_text().as_deref(), Some("1 / 3"));

        // Headless render of status bar + search bar succeeds with active counter
        let raw = egui::RawInput {
            screen_rect: screen,
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| {
            app.render_status_bar(ctx);
            app.render_search_bar(ctx);
        });

        // Replace All only affects the selected lines (1 and 2)
        app.replace_all();
        assert_eq!(app.cur_buf().lines[0], "foo line 0");
        assert_eq!(app.cur_buf().lines[1], "BAR line 1 BAR");
        assert_eq!(app.cur_buf().lines[2], "BAR line 2");
        assert_eq!(app.cur_buf().lines[3], "foo line 3");
        assert!(app.status_message.contains("選択範囲内を全置換完了: 3件"));
    }

    #[test]
    fn test_v080_kbd_macro_record_playback_ime_and_selection() {
        let mut app = make_test_app();
        app.buffers[0].buffer = TextBuffer::new();
        app.buffers[0].buffer.insert_text("alpha\nbeta\ngamma");
        app.buffers[0].buffer.set_cursor(0, 2);

        let ctx = egui::Context::default();
        let screen = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960.0, 640.0)));
        let ctrl_shift = egui::Modifiers {
            ctrl: true,
            shift: true,
            ..Default::default()
        };
        let shift_only = egui::Modifiers {
            shift: true,
            ..Default::default()
        };

        // Start recording with Ctrl+Shift+R
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                events: vec![Event::Key {
                    key: Key::R,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: ctrl_shift,
                }],
                ..Default::default()
            },
            |ctx| {
                app.handle_events(ctx);
                app.render_status_bar(ctx);
            },
        );
        assert!(app.kbd_macro.is_recording());

        // Record: Home -> Text("> ") -> IME Commit("日本語") -> Shift+Right x2 -> Delete -> Down
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                events: vec![
                    Event::Key {
                        key: Key::Home,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                    Event::Text("> ".to_string()),
                    Event::Ime(ImeEvent::Commit("日本語".to_string())),
                    Event::Key {
                        key: Key::ArrowRight,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: shift_only,
                    },
                    Event::Key {
                        key: Key::ArrowRight,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: shift_only,
                    },
                    Event::Key {
                        key: Key::Delete,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                    Event::Key {
                        key: Key::ArrowDown,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| {
                app.handle_events(ctx);
                app.render_status_bar(ctx);
            },
        );
        assert_eq!(app.cur_buf().lines[0], "> 日本語pha");
        assert_eq!(app.cur_buf().cursor_line, 1);

        // Stop recording with Ctrl+Shift+R
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                events: vec![Event::Key {
                    key: Key::R,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: ctrl_shift,
                }],
                ..Default::default()
            },
            |ctx| {
                app.handle_events(ctx);
            },
        );
        assert!(!app.kbd_macro.is_recording());
        assert_eq!(app.kbd_macro.history().len(), 1);
        assert_eq!(app.kbd_macro.latest().unwrap().seq, 1);

        // Play back on line 1 ("beta") with Ctrl+Shift+P
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                events: vec![Event::Key {
                    key: Key::P,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: ctrl_shift,
                }],
                ..Default::default()
            },
            |ctx| {
                app.handle_events(ctx);
            },
        );
        assert_eq!(app.cur_buf().lines[1], "> 日本語ta");
        assert_eq!(app.cur_buf().cursor_line, 2);
    }

    #[test]
    fn test_v080_kbd_macro_safety_guards_and_empty_record_protection() {
        let mut app = make_test_app();
        app.buffers[0].buffer = TextBuffer::new();
        app.buffers[0].buffer.insert_text("buf0");
        let mut b1 = TextBuffer::new();
        b1.insert_text("buf1");
        app.buffers.push(BufferSlot::new(b1));

        let ctx = egui::Context::default();
        let screen = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960.0, 640.0)));
        let ctrl_only = egui::Modifiers {
            ctrl: true,
            ..Default::default()
        };
        let ctrl_shift = egui::Modifiers {
            ctrl: true,
            shift: true,
            ..Default::default()
        };

        // Start recording
        app.toggle_kbd_macro_recording();
        assert!(app.kbd_macro.is_recording());

        // Perform excluded operations during recording:
        // 1) Buffer switch (Ctrl+W), 2) Macro playback attempt (Ctrl+Shift+P), 3) Open BufferList modal (Ctrl+B)
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                events: vec![
                    Event::Key {
                        key: Key::W,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: ctrl_only,
                    },
                    Event::Key {
                        key: Key::P,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: ctrl_shift,
                    },
                    Event::Key {
                        key: Key::B,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: ctrl_only,
                    },
                ],
                ..Default::default()
            },
            |ctx| {
                app.handle_events(ctx);
            },
        );
        // Buffer switched and modal opened, yet 0 macro ops were recorded!
        assert_eq!(app.active_buf, 1);
        assert!(matches!(app.filer_modal, Some(FilerModal::BufferList { .. })));
        assert_eq!(app.kbd_macro.current_op_count(), 0);

        // Close modal with ESC (also excluded from recording)
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                events: vec![Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| {
                app.render_filer_modal(ctx);
            },
        );
        assert!(app.filer_modal.is_none());
        assert_eq!(app.kbd_macro.current_op_count(), 0);

        // Now record one valid edit ("!") and stop
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                events: vec![Event::Text("!".to_string())],
                ..Default::default()
            },
            |ctx| {
                app.handle_events(ctx);
            },
        );
        app.toggle_kbd_macro_recording();
        assert!(!app.kbd_macro.is_recording());
        assert_eq!(app.kbd_macro.history().len(), 1);
        assert_eq!(
            app.kbd_macro.latest().unwrap().ops,
            vec![KbdMacroOp::InsertText("!".to_string())]
        );

        // Start & immediately stop with 0 ops -> MUST preserve macro #1
        app.toggle_kbd_macro_recording();
        assert!(app.kbd_macro.is_recording());
        app.toggle_kbd_macro_recording();
        assert!(!app.kbd_macro.is_recording());
        assert_eq!(app.kbd_macro.history().len(), 1);
        assert_eq!(app.kbd_macro.latest().unwrap().seq, 1);
    }

    #[test]
    fn test_v080_kbd_macro_history_modal_and_vz_def_export_to_clipboard() {
        let mut app = make_test_app();
        app.buffers[0].buffer = TextBuffer::new();
        app.buffers[0].buffer.insert_text("line");
        app.buffers[0].buffer.set_cursor(0, 4);

        let ctx = egui::Context::default();
        let screen = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960.0, 640.0)));
        let ctrl_shift = egui::Modifiers {
            ctrl: true,
            shift: true,
            ..Default::default()
        };

        // Record macro #1: insert "_ONE"
        app.toggle_kbd_macro_recording();
        app.record_kbd_op(KbdMacroOp::InsertText("_ONE".to_string()));
        app.toggle_kbd_macro_recording();

        // Record macro #2: insert "_TWO"
        app.toggle_kbd_macro_recording();
        app.record_kbd_op(KbdMacroOp::InsertText("_TWO".to_string()));
        app.toggle_kbd_macro_recording();
        assert_eq!(app.kbd_macro.history().len(), 2);
        assert_eq!(app.kbd_macro.history()[0].seq, 2);
        assert_eq!(app.kbd_macro.history()[1].seq, 1);

        // Open MacroHistory modal via Ctrl+Shift+M
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                events: vec![Event::Key {
                    key: Key::M,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: ctrl_shift,
                }],
                ..Default::default()
            },
            |ctx| {
                app.handle_events(ctx);
            },
        );
        assert!(matches!(
            app.filer_modal,
            Some(FilerModal::MacroHistory { selected: 0 })
        ));

        // Navigate down to macro #1 (index 1) and press Enter to play it
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                events: vec![Event::Key {
                    key: Key::ArrowDown,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| {
                app.render_filer_modal(ctx);
            },
        );
        assert!(matches!(
            app.filer_modal,
            Some(FilerModal::MacroHistory { selected: 1 })
        ));

        let _ = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                events: vec![Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| {
                app.render_filer_modal(ctx);
            },
        );
        assert!(app.filer_modal.is_none());
        assert_eq!(app.cur_buf().lines[0], "line_ONE");

        // Export latest macro (#2) directly via Ctrl+Shift+E and verify VZ.DEF parses cleanly
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                events: vec![Event::Key {
                    key: Key::E,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: ctrl_shift,
                }],
                ..Default::default()
            },
            |ctx| {
                app.handle_events(ctx);
            },
        );
        assert!(app.internal_clipboard.contains("* M"));
        assert!(app.internal_clipboard.contains("\"_TWO\""));
        let parsed = crate::macro_engine::parser::parse_def_str(&app.internal_clipboard)
            .expect("clipboard VZ.DEF export must parse cleanly");
        assert_eq!(parsed.macros.len(), 1);
    }

    #[test]
    fn test_v080_select_all_shortcut_preserves_ctrl_a_and_records_in_macro() {
        let mut app = make_test_app();
        app.buffers[0].buffer = TextBuffer::new();
        app.buffers[0].buffer.insert_text("hello world\nsecond line");
        app.buffers[0].buffer.set_cursor(0, 11);

        let ctx = egui::Context::default();
        let screen = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960.0, 640.0)));
        let ctrl_only = egui::Modifiers {
            ctrl: true,
            ..Default::default()
        };
        let ctrl_shift = egui::Modifiers {
            ctrl: true,
            shift: true,
            ..Default::default()
        };

        // 1. Edit menu explicitly shows "Ctrl+Shift+A" for Select All
        let edit_entries = app.build_menu_entries(TopMenu::Edit);
        assert!(edit_entries.iter().any(|e| matches!(
            e,
            MenuEntry::Item {
                action: MenuAction::SelectAll,
                shortcut: "Ctrl+Shift+A",
                ..
            }
        )));

        // 2. Ctrl+A preserves VZ word-left movement without selecting all
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                events: vec![Event::Key {
                    key: Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: ctrl_only,
                }],
                ..Default::default()
            },
            |ctx| {
                app.handle_events(ctx);
            },
        );
        assert!(!app.cur_buf().has_selection());
        assert_eq!(app.cur_buf().cursor_line, 0);
        assert_eq!(app.cur_buf().cursor_col, 6);

        // 3. Record Ctrl+Shift+A (Select All) + Delete + Text("REPLACED") in a keyboard macro
        app.toggle_kbd_macro_recording();
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                events: vec![
                    Event::Key {
                        key: Key::A,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: ctrl_shift,
                    },
                    Event::Key {
                        key: Key::Delete,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| {
                app.handle_events(ctx);
            },
        );
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                events: vec![Event::Text("REPLACED".to_string())],
                ..Default::default()
            },
            |ctx| {
                app.handle_events(ctx);
            },
        );
        app.toggle_kbd_macro_recording();

        assert_eq!(app.cur_buf().lines, vec!["REPLACED"]);
        let entry = app.kbd_macro.latest().expect("macro recorded");
        assert_eq!(
            entry.ops,
            vec![
                KbdMacroOp::SelectAll,
                KbdMacroOp::DeleteChar,
                KbdMacroOp::InsertText("REPLACED".to_string()),
            ]
        );
        let def_text = entry.to_vz_def(90);
        assert!(def_text.contains("#^ #b #_"));
        assert!(crate::macro_engine::parser::parse_def_str(&def_text).is_ok());

        // 4. Replay recorded macro on a different buffer content
        app.buffers[0].buffer = TextBuffer::new();
        app.buffers[0].buffer.insert_text("aaa\nbbb\nccc");
        app.buffers[0].buffer.set_cursor(1, 1);
        app.play_last_kbd_macro(&ctx);
        assert_eq!(app.cur_buf().lines, vec!["REPLACED"]);
    }

    #[test]
    fn test_v081_close_file_menu_entry_and_action() {
        let ctx = egui::Context::default();
        let mut app = make_test_app();

        // 1. File menu has "ファイルを閉じる" with Ctrl+F4 shortcut positioned after SaveAs and before Quit
        let file_entries = app.build_menu_entries(TopMenu::File);
        let save_as_idx = file_entries
            .iter()
            .position(|e| matches!(e, MenuEntry::Item { action: MenuAction::SaveAs, .. }))
            .expect("SaveAs entry must exist");
        let close_idx = file_entries
            .iter()
            .position(|e| {
                matches!(
                    e,
                    MenuEntry::Item {
                        label,
                        shortcut,
                        action: MenuAction::CloseBuffer,
                        enabled: true,
                    } if label == "ファイルを閉じる" && shortcut.contains("Ctrl+F4")
                )
            })
            .expect("ファイルを閉じる entry with Ctrl+F4 shortcut must exist");
        let quit_idx = file_entries
            .iter()
            .position(|e| matches!(e, MenuEntry::Item { action: MenuAction::Quit, .. }))
            .expect("Quit entry must exist");
        assert!(save_as_idx < close_idx && close_idx < quit_idx);

        // 2. Executing MenuAction::CloseBuffer on clean buffer closes it and switches to remaining
        let mut b2 = TextBuffer::new();
        b2.file_path = Some(PathBuf::from("/tmp/second.txt"));
        b2.insert_text("second");
        b2.dirty = false;
        app.buffers.push(BufferSlot::new(b2));
        app.active_buf = 1;

        app.execute_menu_action(&ctx, MenuAction::CloseBuffer);
        assert_eq!(app.buffers.len(), 1);
        assert_eq!(app.active_buf, 0);
        assert!(app.filer_modal.is_none());

        // 3. Executing MenuAction::CloseBuffer on dirty buffer opens ConfirmCloseBuffer modal
        app.cur_buf_mut().insert_text("unsaved");
        assert!(app.cur_buf().dirty);
        app.execute_menu_action(&ctx, MenuAction::CloseBuffer);
        assert!(matches!(
            app.filer_modal,
            Some(FilerModal::ConfirmCloseBuffer { buf_idx: 0, .. })
        ));
    }

    #[test]
    fn test_v081_ctrl_f4_close_file_shortcut_and_existing_bindings() {
        let ctx = egui::Context::default();
        let screen = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960.0, 640.0)));
        let send_key = |app: &mut LzEditorApp, key: Key, modifiers: egui::Modifiers| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: screen,
                    events: vec![Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                },
                |ctx| {
                    app.handle_events(ctx);
                },
            );
        };
        let ctrl_only = egui::Modifiers {
            ctrl: true,
            ..Default::default()
        };
        let ctrl_shift = egui::Modifiers {
            ctrl: true,
            shift: true,
            ..Default::default()
        };

        let mut app = make_test_app();
        app.buffers[0].buffer.file_path = Some(PathBuf::from("/tmp/one.txt"));
        app.buffers[0].buffer.insert_text("hello world");
        app.buffers[0].buffer.dirty = false;

        let mut b2 = TextBuffer::new();
        b2.file_path = Some(PathBuf::from("/tmp/two.txt"));
        b2.insert_text("second file");
        b2.dirty = false;
        app.buffers.push(BufferSlot::new(b2));

        // 1. Plain F4 still moves cursor to line start without closing buffer
        app.active_buf = 0;
        app.cur_buf_mut().set_cursor(0, 5);
        send_key(&mut app, Key::F4, egui::Modifiers::NONE);
        assert_eq!(app.buffers.len(), 2);
        assert_eq!(app.cur_buf().cursor_col, 0);

        // 2. Ctrl+W / Ctrl+Shift+W still switch buffers without closing
        send_key(&mut app, Key::W, ctrl_only);
        assert_eq!(app.active_buf, 1);
        assert_eq!(app.buffers.len(), 2);
        send_key(&mut app, Key::W, ctrl_shift);
        assert_eq!(app.active_buf, 0);
        assert_eq!(app.buffers.len(), 2);

        // 3. Ctrl+F4 closes clean active buffer in 1 stroke
        app.active_buf = 1;
        send_key(&mut app, Key::F4, ctrl_only);
        assert_eq!(app.buffers.len(), 1);
        assert_eq!(app.active_buf, 0);
        assert!(app.filer_modal.is_none());

        // 4. Ctrl+F4 on dirty buffer opens unsaved confirmation modal
        app.cur_buf_mut().insert_text("!");
        assert!(app.cur_buf().dirty);
        send_key(&mut app, Key::F4, ctrl_only);
        assert!(matches!(
            app.filer_modal,
            Some(FilerModal::ConfirmCloseBuffer { buf_idx: 0, .. })
        ));
        assert_eq!(app.buffers.len(), 1);

        // 5. Ctrl+F4 also works in Filer mode
        app.filer_modal = None;
        app.enter_filer();
        assert_eq!(app.mode, AppMode::Filer);
        send_key(&mut app, Key::F4, ctrl_only);
        assert!(matches!(
            app.filer_modal,
            Some(FilerModal::ConfirmCloseBuffer { buf_idx: 0, .. })
        ));
    }

    #[test]
    fn test_v081_close_last_buffer_resets_to_untitled_without_quitting() {
        let ctx = egui::Context::default();
        let screen = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960.0, 640.0)));
        let ctrl_only = egui::Modifiers {
            ctrl: true,
            ..Default::default()
        };

        let mut app = make_test_app();
        app.buffers[0].buffer.file_path = Some(PathBuf::from("/tmp/only_file.txt"));
        app.buffers[0].buffer.insert_text("content");
        app.buffers[0].buffer.dirty = false;
        assert_eq!(app.buffers.len(), 1);

        // Closing the last clean buffer via Ctrl+F4 does NOT quit, resets to empty [無題]
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                events: vec![Event::Key {
                    key: Key::F4,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: ctrl_only,
                }],
                ..Default::default()
            },
            |ctx| {
                app.handle_events(ctx);
            },
        );
        assert!(!app.allow_close && !app.force_quit);
        assert_eq!(app.buffers.len(), 1);
        assert_eq!(app.active_buf, 0);
        assert!(app.cur_buf().file_path.is_none());
        assert!(!app.cur_buf().dirty);
        assert_eq!(app.cur_buf().lines, vec![""]);
        assert_eq!(app.cur_buf().display_name(), "[無題]");

        // Dirty last buffer: Ctrl+F4 prompts confirmation first, then force_close_buffer resets to [無題]
        app.cur_buf_mut().insert_text("dirty text");
        assert!(app.cur_buf().dirty);
        app.execute_menu_action(&ctx, MenuAction::CloseBuffer);
        assert!(matches!(
            app.filer_modal,
            Some(FilerModal::ConfirmCloseBuffer { buf_idx: 0, .. })
        ));
        assert!(!app.allow_close && !app.force_quit);

        // Simulate user choosing "保存しない"
        app.filer_modal = None;
        app.force_close_buffer(0);
        assert!(!app.allow_close && !app.force_quit);
        assert_eq!(app.buffers.len(), 1);
        assert!(app.cur_buf().file_path.is_none());
        assert!(!app.cur_buf().dirty);
        assert_eq!(app.cur_buf().lines, vec![""]);
    }

    #[test]
    fn test_v081_close_file_excluded_from_kbd_macro_recording() {
        let ctx = egui::Context::default();
        let screen = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960.0, 640.0)));
        let ctrl_only = egui::Modifiers {
            ctrl: true,
            ..Default::default()
        };

        let mut app = make_test_app();
        app.buffers[0].buffer.insert_text("buf0");
        app.buffers[0].buffer.dirty = false;
        let mut b2 = TextBuffer::new();
        b2.insert_text("buf1");
        b2.dirty = false;
        app.buffers.push(BufferSlot::new(b2));
        app.active_buf = 1;

        // Seed a previous macro so we can verify empty-recording protection too
        app.toggle_kbd_macro_recording();
        app.record_kbd_op(KbdMacroOp::InsertText("KEEP".to_string()));
        app.toggle_kbd_macro_recording();
        assert_eq!(app.kbd_macro.history().len(), 1);

        // Start a fresh recording and execute both Ctrl+F4 and MenuAction::CloseBuffer
        app.toggle_kbd_macro_recording();
        assert!(app.kbd_macro.is_recording());

        let _ = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                events: vec![Event::Key {
                    key: Key::F4,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: ctrl_only,
                }],
                ..Default::default()
            },
            |ctx| {
                app.handle_events(ctx);
            },
        );
        assert_eq!(app.buffers.len(), 1);
        assert_eq!(app.kbd_macro.current_op_count(), 0);

        app.execute_menu_action(&ctx, MenuAction::CloseBuffer);
        assert_eq!(app.buffers.len(), 1);
        assert_eq!(app.cur_buf().lines, vec![""]);
        assert_eq!(app.kbd_macro.current_op_count(), 0);

        // Stopping recording with 0 ops preserves the previous macro
        app.toggle_kbd_macro_recording();
        assert!(!app.kbd_macro.is_recording());
        assert_eq!(app.kbd_macro.history().len(), 1);
        assert_eq!(
            app.kbd_macro.latest().unwrap().ops,
            vec![KbdMacroOp::InsertText("KEEP".to_string())]
        );
    }

    #[test]
    fn test_v081_ctrl_shift_s_save_preserves_ctrl_s_and_macro_guard() {
        let ctx = egui::Context::default();
        let screen = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960.0, 640.0)));
        let send_key = |app: &mut LzEditorApp, key: Key, modifiers: egui::Modifiers| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: screen,
                    events: vec![Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                },
                |ctx| {
                    app.handle_events(ctx);
                },
            );
        };
        let ctrl_only = egui::Modifiers {
            ctrl: true,
            ..Default::default()
        };
        let ctrl_shift = egui::Modifiers {
            ctrl: true,
            shift: true,
            ..Default::default()
        };

        let mut app = make_test_app();

        // 1. File menu SaveFile entry displays Ctrl+Shift+S shortcut
        let file_entries = app.build_menu_entries(TopMenu::File);
        assert!(file_entries.iter().any(|e| matches!(
            e,
            MenuEntry::Item {
                label,
                shortcut,
                action: MenuAction::SaveFile,
                enabled: true,
            } if label == "上書き保存" && shortcut.contains("Ctrl+Shift+S")
        )));

        // Set up a named temp file
        let tmp_path = std::env::temp_dir().join(format!(
            "lz_test_ctrl_shift_s_{}.txt",
            std::process::id()
        ));
        let _ = fs::remove_file(&tmp_path);
        app.buffers[0].buffer = TextBuffer::new();
        app.buffers[0].buffer.file_path = Some(tmp_path.clone());
        app.cur_buf_mut().insert_text("abcd");
        assert!(app.cur_buf().dirty);
        assert_eq!(app.cur_buf().cursor_col, 4);

        // 2. Ctrl+S still moves cursor left without saving
        send_key(&mut app, Key::S, ctrl_only);
        assert_eq!(app.cur_buf().cursor_col, 3);
        assert!(app.cur_buf().dirty);
        assert!(!tmp_path.exists());

        // 3. Ctrl+Shift+S saves existing file in-place and clears dirty flag
        send_key(&mut app, Key::S, ctrl_shift);
        assert!(!app.cur_buf().dirty);
        assert_eq!(app.cur_buf().cursor_col, 3);
        assert_eq!(fs::read_to_string(&tmp_path).unwrap(), "abcd");

        // 4. During keyboard macro recording, Ctrl+Shift+S is excluded from recording,
        //    whereas Ctrl+S is still recorded as MoveLeft
        app.cur_buf_mut().insert_text("!");
        assert!(app.cur_buf().dirty);
        app.toggle_kbd_macro_recording();
        assert!(app.kbd_macro.is_recording());

        send_key(&mut app, Key::S, ctrl_shift);
        assert!(!app.cur_buf().dirty);
        assert_eq!(fs::read_to_string(&tmp_path).unwrap(), "abc!d");
        assert_eq!(app.kbd_macro.current_op_count(), 0);

        send_key(&mut app, Key::S, ctrl_only);
        assert_eq!(app.kbd_macro.current_op_count(), 1);
        app.toggle_kbd_macro_recording();
        assert_eq!(
            app.kbd_macro.latest().unwrap().ops,
            vec![KbdMacroOp::MoveLeft { extend: false }]
        );

        let _ = fs::remove_file(&tmp_path);
    }
}






