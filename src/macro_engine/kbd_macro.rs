//! Keyboard macro recording, history, and `VZ.DEF` serializer (v0.8.0).
//!
//! Clean-room design inspired by WZ EDITOR 10's keyboard macro workflow:
//! - Records basic editing operations (text/IME input, newline, delete/backspace,
//!   cursor movement, range/rectangular selection, copy/cut).
//! - Excludes modal/dialog interactions, buffer switches, and macro control commands
//!   at the recording boundary so playback never causes unintended side effects.
//! - Preserves the previous valid macro if recording stops with 0 operations.
//! - Keeps up to [`MAX_KBD_MACRO_HISTORY`] recent macros for quick replay or export.
//! - Serializes any recorded macro into a valid `VZ.DEF` `* M` definition that
//!   [`crate::macro_engine::parser::parse_def_str`] and [`crate::macro_engine::vm::MacroVm`]
//!   can directly parse and execute.

/// Maximum number of recorded keyboard macros retained in session history.
pub const MAX_KBD_MACRO_HISTORY: usize = 10;

/// Default macro ID assigned when exporting a keyboard macro as a `VZ.DEF` `* M` block.
pub const DEFAULT_EXPORT_MACRO_ID: u8 = 90;

/// A single recorded basic editing operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KbdMacroOp {
    /// Insert literal text (typed characters, IME committed text, or pasted text).
    InsertText(String),
    /// Insert a newline (`Enter` / `Ctrl+M`).
    InsertNewline,
    /// Insert a tab character (`Tab`).
    InsertTab,
    /// Delete character before cursor (`Backspace`).
    Backspace,
    /// Delete character at cursor (`Delete` / `Ctrl+G`).
    DeleteChar,
    /// Delete the entire current line (`Ctrl+Y` / `F6`).
    DeleteLine,
    /// Move cursor up (optionally extending normal range selection).
    MoveUp { extend: bool },
    /// Move cursor down (optionally extending normal range selection).
    MoveDown { extend: bool },
    /// Move cursor left (optionally extending normal range selection).
    MoveLeft { extend: bool },
    /// Move cursor right (optionally extending normal range selection).
    MoveRight { extend: bool },
    /// Move cursor one word left (optionally extending normal range selection).
    MoveWordLeft { extend: bool },
    /// Move cursor one word right (optionally extending normal range selection).
    MoveWordRight { extend: bool },
    /// Move cursor to start of line (optionally extending normal range selection).
    MoveLineStart { extend: bool },
    /// Move cursor to end of line (optionally extending normal range selection).
    MoveLineEnd { extend: bool },
    /// Move cursor to start of document (optionally extending normal range selection).
    MoveDocStart { extend: bool },
    /// Move cursor to end of document (optionally extending normal range selection).
    MoveDocEnd { extend: bool },
    /// Move cursor one page up (optionally extending normal range selection).
    MovePageUp { extend: bool },
    /// Move cursor one page down (optionally extending normal range selection).
    MovePageDown { extend: bool },
    /// Extend rectangular (box) selection up (`Alt+Shift+Up`).
    MoveRectUp,
    /// Extend rectangular (box) selection down (`Alt+Shift+Down`).
    MoveRectDown,
    /// Extend rectangular (box) selection left (`Alt+Shift+Left`).
    MoveRectLeft,
    /// Extend rectangular (box) selection right (`Alt+Shift+Right`).
    MoveRectRight,
    /// Select all text in the active buffer.
    SelectAll,
    /// Copy active selection to clipboard.
    CopySelection,
    /// Cut active selection to clipboard.
    CutSelection,
}

impl KbdMacroOp {
    /// Short human-readable token for display in the Macro History modal.
    pub fn display_token(&self) -> String {
        match self {
            KbdMacroOp::InsertText(s) => {
                let preview: String = s
                    .chars()
                    .take(16)
                    .map(|c| match c {
                        '\n' => '↵',
                        '\r' => '↵',
                        '\t' => '⇥',
                        other => other,
                    })
                    .collect();
                if s.chars().count() > 16 {
                    format!("\"{preview}…\"")
                } else {
                    format!("\"{preview}\"")
                }
            }
            KbdMacroOp::InsertNewline => "Enter".to_string(),
            KbdMacroOp::InsertTab => "Tab".to_string(),
            KbdMacroOp::Backspace => "BS".to_string(),
            KbdMacroOp::DeleteChar => "Del".to_string(),
            KbdMacroOp::DeleteLine => "DelLine".to_string(),
            KbdMacroOp::MoveUp { extend: false } => "↑".to_string(),
            KbdMacroOp::MoveUp { extend: true } => "S-↑".to_string(),
            KbdMacroOp::MoveDown { extend: false } => "↓".to_string(),
            KbdMacroOp::MoveDown { extend: true } => "S-↓".to_string(),
            KbdMacroOp::MoveLeft { extend: false } => "←".to_string(),
            KbdMacroOp::MoveLeft { extend: true } => "S-←".to_string(),
            KbdMacroOp::MoveRight { extend: false } => "→".to_string(),
            KbdMacroOp::MoveRight { extend: true } => "S-→".to_string(),
            KbdMacroOp::MoveWordLeft { extend: false } => "Word←".to_string(),
            KbdMacroOp::MoveWordLeft { extend: true } => "S-Word←".to_string(),
            KbdMacroOp::MoveWordRight { extend: false } => "Word→".to_string(),
            KbdMacroOp::MoveWordRight { extend: true } => "S-Word→".to_string(),
            KbdMacroOp::MoveLineStart { extend: false } => "Home".to_string(),
            KbdMacroOp::MoveLineStart { extend: true } => "S-Home".to_string(),
            KbdMacroOp::MoveLineEnd { extend: false } => "End".to_string(),
            KbdMacroOp::MoveLineEnd { extend: true } => "S-End".to_string(),
            KbdMacroOp::MoveDocStart { extend: false } => "Top".to_string(),
            KbdMacroOp::MoveDocStart { extend: true } => "S-Top".to_string(),
            KbdMacroOp::MoveDocEnd { extend: false } => "EOF".to_string(),
            KbdMacroOp::MoveDocEnd { extend: true } => "S-EOF".to_string(),
            KbdMacroOp::MovePageUp { extend: false } => "PgUp".to_string(),
            KbdMacroOp::MovePageUp { extend: true } => "S-PgUp".to_string(),
            KbdMacroOp::MovePageDown { extend: false } => "PgDn".to_string(),
            KbdMacroOp::MovePageDown { extend: true } => "S-PgDn".to_string(),
            KbdMacroOp::MoveRectUp => "Rect↑".to_string(),
            KbdMacroOp::MoveRectDown => "Rect↓".to_string(),
            KbdMacroOp::MoveRectLeft => "Rect←".to_string(),
            KbdMacroOp::MoveRectRight => "Rect→".to_string(),
            KbdMacroOp::SelectAll => "SelAll".to_string(),
            KbdMacroOp::CopySelection => "Copy".to_string(),
            KbdMacroOp::CutSelection => "Cut".to_string(),
        }
    }
}

/// A saved keyboard macro entry stored in session history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KbdMacroEntry {
    /// Monotonically increasing macro sequence number (1, 2, ...).
    pub seq: usize,
    /// Local wall-clock time when recording finished (e.g. `"17:30:12"`).
    pub recorded_at: String,
    /// Recorded editing operations.
    pub ops: Vec<KbdMacroOp>,
}

impl KbdMacroEntry {
    /// Build a compact one-line preview of the operations for list display.
    pub fn summary(&self, max_chars: usize) -> String {
        let mut out = String::new();
        for (i, op) in self.ops.iter().enumerate() {
            let tok = op.display_token();
            let sep = if i == 0 { "" } else { " " };
            let next_len = out.chars().count() + sep.chars().count() + tok.chars().count();
            if next_len > max_chars && i > 0 {
                out.push_str(" …");
                break;
            }
            out.push_str(sep);
            out.push_str(&tok);
        }
        out
    }

    /// Serialize the macro operations into a `VZ.DEF` macro body string
    /// (space-separated VZ commands & string literals terminated by `.`).
    pub fn to_vz_def_body(&self) -> String {
        let mut tokens: Vec<String> = Vec::new();
        let mut selecting = false;

        for op in &self.ops {
            match op {
                KbdMacroOp::InsertText(text) => {
                    push_vz_text_tokens(text, &mut tokens);
                    selecting = false;
                }
                KbdMacroOp::InsertNewline => {
                    tokens.push("#m".to_string());
                    selecting = false;
                }
                KbdMacroOp::InsertTab => {
                    tokens.push("#21".to_string());
                    selecting = false;
                }
                KbdMacroOp::Backspace => {
                    tokens.push("#h".to_string());
                    selecting = false;
                }
                KbdMacroOp::DeleteChar => {
                    tokens.push("#g".to_string());
                    selecting = false;
                }
                KbdMacroOp::DeleteLine => {
                    tokens.push("#y".to_string());
                    selecting = false;
                }
                KbdMacroOp::MoveUp { extend: false } => {
                    if selecting {
                        tokens.push("#[".to_string());
                        selecting = false;
                    }
                    tokens.push("#e".to_string());
                }
                KbdMacroOp::MoveUp { extend: true } => {
                    tokens.push("#90".to_string());
                    selecting = true;
                }
                KbdMacroOp::MoveDown { extend: false } => {
                    if selecting {
                        tokens.push("#[".to_string());
                        selecting = false;
                    }
                    tokens.push("#x".to_string());
                }
                KbdMacroOp::MoveDown { extend: true } => {
                    tokens.push("#91".to_string());
                    selecting = true;
                }
                KbdMacroOp::MoveLeft { extend: false } => {
                    if selecting {
                        tokens.push("#[".to_string());
                        selecting = false;
                    }
                    tokens.push("#s".to_string());
                }
                KbdMacroOp::MoveLeft { extend: true } => {
                    tokens.push("#88".to_string());
                    selecting = true;
                }
                KbdMacroOp::MoveRight { extend: false } => {
                    if selecting {
                        tokens.push("#[".to_string());
                        selecting = false;
                    }
                    tokens.push("#d".to_string());
                }
                KbdMacroOp::MoveRight { extend: true } => {
                    tokens.push("#89".to_string());
                    selecting = true;
                }
                KbdMacroOp::MoveWordLeft { extend } => {
                    emit_move_with_extend("#a", *extend, &mut selecting, &mut tokens);
                }
                KbdMacroOp::MoveWordRight { extend } => {
                    emit_move_with_extend("#f", *extend, &mut selecting, &mut tokens);
                }
                KbdMacroOp::MoveLineStart { extend } => {
                    emit_move_with_extend("#<", *extend, &mut selecting, &mut tokens);
                }
                KbdMacroOp::MoveLineEnd { extend } => {
                    emit_move_with_extend("#>", *extend, &mut selecting, &mut tokens);
                }
                KbdMacroOp::MoveDocStart { extend } => {
                    emit_move_with_extend("#^", *extend, &mut selecting, &mut tokens);
                }
                KbdMacroOp::MoveDocEnd { extend } => {
                    emit_move_with_extend("#_", *extend, &mut selecting, &mut tokens);
                }
                KbdMacroOp::MovePageUp { extend } => {
                    emit_move_with_extend("#r", *extend, &mut selecting, &mut tokens);
                }
                KbdMacroOp::MovePageDown { extend } => {
                    emit_move_with_extend("#c", *extend, &mut selecting, &mut tokens);
                }
                KbdMacroOp::MoveRectUp => {
                    tokens.push("#90".to_string());
                    selecting = true;
                }
                KbdMacroOp::MoveRectDown => {
                    tokens.push("#91".to_string());
                    selecting = true;
                }
                KbdMacroOp::MoveRectLeft => {
                    tokens.push("#88".to_string());
                    selecting = true;
                }
                KbdMacroOp::MoveRectRight => {
                    tokens.push("#89".to_string());
                    selecting = true;
                }
                KbdMacroOp::SelectAll => {
                    if selecting {
                        tokens.push("#[".to_string());
                    }
                    tokens.push("#^".to_string());
                    tokens.push("#b".to_string());
                    tokens.push("#_".to_string());
                    selecting = true;
                }
                KbdMacroOp::CopySelection => {
                    tokens.push("#k".to_string());
                }
                KbdMacroOp::CutSelection => {
                    tokens.push("#y".to_string());
                    selecting = false;
                }
            }
        }

        if tokens.is_empty() {
            ".".to_string()
        } else {
            format!("{} .", tokens.join(" "))
        }
    }

    /// Serialize this entry as a complete `VZ.DEF` `* M` macro definition ready to
    /// paste into `VZ.DEF` and execute with [`crate::macro_engine::vm::MacroVm`].
    pub fn to_vz_def(&self, macro_id: u8) -> String {
        let body = self.to_vz_def_body();
        format!(
            "; Keyboard Macro #{} ({} ops, {})\n* M\n{} \"KbdMacro #{}\"\n\t{}\n",
            self.seq,
            self.ops.len(),
            self.recorded_at,
            macro_id,
            self.seq,
            body
        )
    }
}

fn emit_move_with_extend(
    cmd: &str,
    extend: bool,
    selecting: &mut bool,
    tokens: &mut Vec<String>,
) {
    if extend {
        if !*selecting {
            tokens.push("#b".to_string());
            *selecting = true;
        }
    } else if *selecting {
        tokens.push("#[".to_string());
        *selecting = false;
    }
    tokens.push(cmd.to_string());
}

/// Escape text into VZ string literal(s) and command tokens (`#m` for newlines, `#21` for tabs).
/// VZ string literals use `$"` for `"` and `$$` for `$`; `\` is literal.
fn push_vz_text_tokens(text: &str, tokens: &mut Vec<String>) {
    let mut chunk = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                flush_vz_string_chunk(&mut chunk, tokens);
                tokens.push("#m".to_string());
            }
            '\n' => {
                flush_vz_string_chunk(&mut chunk, tokens);
                tokens.push("#m".to_string());
            }
            '\t' => {
                flush_vz_string_chunk(&mut chunk, tokens);
                tokens.push("#21".to_string());
            }
            '"' => chunk.push_str("$\""),
            '$' => chunk.push_str("$$"),
            other => chunk.push(other),
        }
    }
    flush_vz_string_chunk(&mut chunk, tokens);
}

fn flush_vz_string_chunk(chunk: &mut String, tokens: &mut Vec<String>) {
    if !chunk.is_empty() {
        tokens.push(format!("\"{chunk}\""));
        chunk.clear();
    }
}

/// Outcome of stopping an active keyboard macro recording.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopRecordResult {
    /// Recording was not active.
    NotRecording,
    /// Recording stopped with 0 operations; existing macro history was preserved.
    EmptyPreserved,
    /// Recording stopped and saved as the latest history entry.
    Saved { seq: usize, op_count: usize },
}

/// Stateful keyboard macro recorder and session history store.
#[derive(Debug, Clone, Default)]
pub struct KbdMacroRecorder {
    recording: bool,
    current_ops: Vec<KbdMacroOp>,
    /// Most-recent-first history, capped at [`MAX_KBD_MACRO_HISTORY`].
    history: Vec<KbdMacroEntry>,
    next_seq: usize,
}

impl KbdMacroRecorder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether keyboard macro recording is currently active.
    pub fn is_recording(&self) -> bool {
        self.recording
    }

    /// Number of operations recorded in the current active session.
    pub fn current_op_count(&self) -> usize {
        self.current_ops.len()
    }

    /// Most-recent-first list of saved keyboard macros.
    pub fn history(&self) -> &[KbdMacroEntry] {
        &self.history
    }

    /// Most recently saved keyboard macro (if any).
    pub fn latest(&self) -> Option<&KbdMacroEntry> {
        self.history.first()
    }

    /// Begin a new keyboard macro recording session.
    pub fn start(&mut self) {
        self.current_ops.clear();
        self.recording = true;
    }

    /// Record a basic editing operation if recording is active.
    /// Consecutive [`KbdMacroOp::InsertText`] operations are coalesced for readability
    /// and compact `VZ.DEF` serialization.
    pub fn record_op(&mut self, op: KbdMacroOp) {
        if !self.recording {
            return;
        }
        if let KbdMacroOp::InsertText(text) = op {
            if text.is_empty() {
                return;
            }
            if let Some(KbdMacroOp::InsertText(prev)) = self.current_ops.last_mut() {
                prev.push_str(&text);
            } else {
                self.current_ops.push(KbdMacroOp::InsertText(text));
            }
            return;
        }
        self.current_ops.push(op);
    }

    /// Stop recording. If 0 operations were recorded, preserves the existing history
    /// untouched and returns [`StopRecordResult::EmptyPreserved`].
    pub fn stop(&mut self) -> StopRecordResult {
        if !self.recording {
            return StopRecordResult::NotRecording;
        }
        self.recording = false;
        let ops = std::mem::take(&mut self.current_ops);
        if ops.is_empty() {
            return StopRecordResult::EmptyPreserved;
        }
        self.next_seq += 1;
        let seq = self.next_seq;
        let op_count = ops.len();
        let recorded_at = chrono::Local::now().format("%H:%M:%S").to_string();
        self.history.insert(
            0,
            KbdMacroEntry {
                seq,
                recorded_at,
                ops,
            },
        );
        if self.history.len() > MAX_KBD_MACRO_HISTORY {
            self.history.truncate(MAX_KBD_MACRO_HISTORY);
        }
        StopRecordResult::Saved { seq, op_count }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::macro_engine::bridge::HeadlessEditor;
    use crate::macro_engine::parser::parse_def_str;
    use crate::macro_engine::vm::MacroVm;

    #[test]
    fn test_recorder_coalesces_text_and_preserves_previous_on_empty_stop() {
        let mut rec = KbdMacroRecorder::new();
        assert!(!rec.is_recording());
        assert!(rec.latest().is_none());

        // Record first valid macro
        rec.start();
        assert!(rec.is_recording());
        rec.record_op(KbdMacroOp::InsertText("a".to_string()));
        rec.record_op(KbdMacroOp::InsertText("b".to_string()));
        rec.record_op(KbdMacroOp::InsertText("日本語".to_string()));
        rec.record_op(KbdMacroOp::InsertNewline);
        assert_eq!(rec.current_op_count(), 2);

        assert_eq!(
            rec.stop(),
            StopRecordResult::Saved {
                seq: 1,
                op_count: 2
            }
        );
        assert!(!rec.is_recording());
        assert_eq!(rec.history().len(), 1);
        assert_eq!(
            rec.latest().unwrap().ops,
            vec![
                KbdMacroOp::InsertText("ab日本語".to_string()),
                KbdMacroOp::InsertNewline,
            ]
        );

        // Start and immediately stop with 0 ops -> MUST NOT overwrite #1
        rec.start();
        assert_eq!(rec.current_op_count(), 0);
        assert_eq!(rec.stop(), StopRecordResult::EmptyPreserved);
        assert!(!rec.is_recording());
        assert_eq!(rec.history().len(), 1);
        assert_eq!(rec.latest().unwrap().seq, 1);
    }

    #[test]
    fn test_recorder_history_caps_at_max_entries() {
        let mut rec = KbdMacroRecorder::new();
        for i in 1..=(MAX_KBD_MACRO_HISTORY + 4) {
            rec.start();
            rec.record_op(KbdMacroOp::InsertText(format!("m{i}")));
            let res = rec.stop();
            assert_eq!(
                res,
                StopRecordResult::Saved {
                    seq: i,
                    op_count: 1
                }
            );
        }
        assert_eq!(rec.history().len(), MAX_KBD_MACRO_HISTORY);
        // Most recent first
        assert_eq!(rec.history()[0].seq, MAX_KBD_MACRO_HISTORY + 4);
        assert_eq!(
            rec.history()[MAX_KBD_MACRO_HISTORY - 1].seq,
            5
        );
    }

    #[test]
    fn test_vz_def_serialization_escapes_and_vm_roundtrip() {
        let entry = KbdMacroEntry {
            seq: 1,
            recorded_at: "12:34:56".to_string(),
            ops: vec![
                KbdMacroOp::MoveLineStart { extend: false },
                KbdMacroOp::InsertText("// $100 \"ok\" 日本語".to_string()),
                KbdMacroOp::InsertNewline,
                KbdMacroOp::MoveDown { extend: false },
            ],
        };

        let def_text = entry.to_vz_def(DEFAULT_EXPORT_MACRO_ID);
        assert!(def_text.contains("* M"));
        assert!(def_text.contains("#<"));
        assert!(def_text.contains("\"// $$100 $\"ok$\" 日本語\""));
        assert!(def_text.contains("#m"));
        assert!(def_text.contains("#x"));

        // Parse with real VZ.DEF parser and execute in MacroVm!
        let def = parse_def_str(&def_text).expect("exported VZ.DEF must parse cleanly");
        assert_eq!(def.macros.len(), 1);
        assert_eq!(def.macros[0].id, DEFAULT_EXPORT_MACRO_ID);

        let mut vm = MacroVm::new();
        vm.load_def_file(&def);
        let mut ed = HeadlessEditor::with_text("first\nsecond\n");
        ed.buffer.set_cursor(0, 3);
        assert!(vm.launch_macro_by_id(DEFAULT_EXPORT_MACRO_ID, 0));
        vm.run_steps(&mut ed, 1000)
            .expect("exported macro must execute cleanly in MacroVm");

        assert_eq!(ed.buffer.lines[0], "// $100 \"ok\" 日本語");
        assert_eq!(ed.buffer.lines[1], "first");
        assert_eq!(ed.buffer.cursor_line, 2);
    }

    #[test]
    fn test_vz_def_serialization_with_selection_and_delete_executes_in_vm() {
        let entry = KbdMacroEntry {
            seq: 2,
            recorded_at: "12:35:00".to_string(),
            ops: vec![
                KbdMacroOp::MoveLineStart { extend: false },
                KbdMacroOp::MoveRight { extend: true },
                KbdMacroOp::MoveRight { extend: true },
                KbdMacroOp::MoveRight { extend: true },
                KbdMacroOp::Backspace,
                KbdMacroOp::InsertText("XYZ".to_string()),
            ],
        };

        let def_text = entry.to_vz_def(91);
        assert!(def_text.contains("#89 #89 #89 #h \"XYZ\""));

        let def = parse_def_str(&def_text).expect("selection macro VZ.DEF must parse");
        let mut vm = MacroVm::new();
        vm.load_def_file(&def);
        let mut ed = HeadlessEditor::with_text("abcdef");
        ed.buffer.set_cursor(0, 4);
        assert!(vm.launch_macro_by_id(91, 0));
        vm.run_steps(&mut ed, 1000)
            .expect("selection macro must execute cleanly");

        assert_eq!(ed.buffer.lines[0], "XYZdef");
    }
}
