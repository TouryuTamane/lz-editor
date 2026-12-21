//! Editor abstraction bridge ([`EditorBridge`]), VZ character/command code mapping,
//! shared [`TextBuffer`] macro command executor, and [`HeadlessEditor`] for testing.

use crate::buffer::{char_display_width, char_to_byte_idx, TextBuffer};
use crate::macro_engine::ast::CommandCode;
use std::collections::VecDeque;

/// Map a symbolic VZ editor command (`#c`) to its canonical numeric command ID (`01`..`99`).
/// Returns `0` for `#00` or pure cursor-sync pseudo-commands (`#]`, `#?`).
pub fn command_code_to_num(cmd: CommandCode) -> u8 {
    match cmd {
        CommandCode::Num(n) => n,
        CommandCode::Char(c) => match c {
            '[' => 3,  // [ESC] cancel
            'm' => 4,  // ^M [CR]
            'e' => 5,  // ^E Up
            'x' => 6,  // ^X Down
            's' => 7,  // ^S Left
            'd' => 8,  // ^D Right
            'a' => 9,  // ^A Word left
            'f' => 10, // ^F Word right
            '<' => 11, // ^QS Logical line start
            '>' => 12, // ^QD Logical line end
            'v' => 13, // ^V Insert/Overwrite toggle
            'h' => 14, // ^H Backspace
            'g' => 15, // ^G Delete char at cursor
            't' => 17, // ^T Delete word right
            'u' => 20, // ^U Undelete / Undo
            'P' => 25, // ^QN Insert filename
            'w' => 31, // ^W Roll up
            'z' => 32, // ^Z Roll down
            'r' => 35, // ^R Page up
            'c' => 36, // ^C Page down
            '^' => 41, // ^QR Top of file
            '_' => 42, // ^QC End of file
            '@' | 'U' => 43, // ^QP Jump to previous / mark
            'M' => 44, // ^QM Set mark
            'J' => 45, // ^QJ Jump to line
            'b' => 46, // ^B Block mode toggle
            'y' => 47, // ^Y Line / block cut
            'i' => 48, // ^J Line / block paste & pop
            'k' => 49, // ^KK Line / block copy (push)
            'p' => 50, // ^KC Line / block copy-paste (peek)
            'B' => 52, // ^QB Swap cursor and block anchor
            'n' => 53, // ^N Insert blank line at cursor
            'l' => 54, // ^QL Commit / restore line
            'F' => 55, // ^QF Find string
            'G' => 59, // ^L Grab word at cursor
            'W' => 62, // ^KW Switch window
            'T' => 63, // ^KT Switch text buffer
            'Y' => 64, // ^KS Split window mode
            'I' => 68, // ^KH Pad indent columns
            'O' => 70, // [ESC]O Open
            'R' => 71, // [ESC]R Read-only open
            'N' => 72, // [ESC]N New file
            'C' => 73, // [ESC]C Close file
            'L' => 74, // [ESC]L Load/reopen
            'S' => 75, // [ESC]S Save file
            'A' => 76, // [ESC]A Append file
            'Q' => 77, // [ESC]Q Quit editor
            'E' => 78, // [ESC]E Execute DOS command
            ']' | '?' => 0, // Cursor position sync / redraw line
            _ => 0,
        },
    }
}

/// Convert a [`CommandCode`] to its VZ internal 16-bit keycode (`0x0100 + num`) when used inside
/// expressions such as `(r != #[)`, `(c == #m)`, `(d == #s)`, or `(c >= #h && c < #@)`.
pub fn command_code_to_vz_keycode(cmd: CommandCode) -> i16 {
    let n = command_code_to_num(cmd) as u16;
    (0x0100 + n) as i16
}

/// Return the standard VZ display label (from `VZ.DEF` `* C`) for a basic editor command,
/// used to populate shorthand `#nn` items in `* P` pop-up menus.
pub fn vz_command_label(cmd: CommandCode) -> Option<&'static str> {
    let label = match command_code_to_num(cmd) {
        1 => "直前のコマンド実行",
        2 => "キーボードマクロ",
        3 => "エスケープ",
        4 => "リターン",
        5 => "↑",
        6 => "↓",
        7 => "←",
        8 => "→",
        9 => "１語←",
        10 => "１語→",
        11 => "論理行頭",
        12 => "論理行末",
        13 => "挿入モード",
        14 => "バックスペース",
        15 => "１文字削除",
        16 => "語の先頭まで削除",
        17 => "語の終りまで削除",
        18 => "行頭まで削除",
        19 => "行末まで削除",
        20 => "削除文字（列）復活",
        21 => "タブ",
        22 => "制御文字入力",
        23 => "１語大／小文字変換",
        24 => "文字列の複写",
        25 => "ファイル名の複写",
        30 => "ページングモード",
        31 => "ロールアップ",
        32 => "ロールダウン",
        33 => "ロールアップ２行",
        34 => "ロールダウン２行",
        35 => "ページアップ",
        36 => "ページダウン",
        37 => "スムースアップ",
        38 => "スムースダウン",
        39 => "画面の上端",
        40 => "画面の下端",
        41 => "ファイルの先頭",
        42 => "ファイルの最後",
        43 => "直前のカーソル位置",
        44 => "カーソル位置マーク",
        45 => "J 指定行番号ジャンプ",
        46 => "ブロックモード",
        47 => "行･ブロック削除",
        48 => "行･ブロック挿入",
        49 => "行･ブロック記憶",
        50 => "行･ブロック複写",
        51 => "C スタックの消去",
        52 => "B ブロックの先頭／最後",
        53 => "１行挿入",
        54 => "U 行の回復",
        55 => "検索文字列の設定",
        56 => "文字列の置換",
        57 => "直前の置換の再実行",
        58 => "対応する()[]{}<>",
        59 => "検索文字列の取得",
        60 => "タグ情報の取得",
        61 => "文字列の選択複写",
        62 => "ウィンドウ切替え",
        63 => "編集テキスト切替え",
        64 => "分割モード切替え",
        65 => "分割位置の変更",
        66 => "L 表示行数切替え",
        67 => "R Read onlyモード",
        68 => "I インデントの変更",
        69 => "テキストの比較",
        70 => "O ファイルのオープン",
        71 => "R Read onlyオープン",
        72 => "N 新規ファイルオープン",
        73 => "C ファイルのクローズ",
        74 => "L クローズ･オープン",
        75 => "S ファイルのセーブ",
        76 => "A 既存ファイルへ追加",
        77 => "Q エディタを終了",
        78 => "E DOSコマンド実行",
        79 => "P DOS画面出力の参照",
        80 => "再カスタマイズ",
        81 => "キーボードマクロ文挿入",
        82 => "P ファイル名の変更",
        83 => "プロファイル情報のセーブ",
        88 => "選択←",
        89 => "選択→",
        90 => "選択↑",
        91 => "選択↓",
        92 => "先頭／最後",
        93 => "ウィンドウ切替え",
        94 => "親ディレクトリ",
        95 => "DOS画面出力の参照",
        96 => "エイリアス一覧",
        97 => "コマンドの展開再表示",
        98 => "ファイラー",
        _ => return None,
    };
    Some(label)
}

/// Convert a Unicode `char` to VZ's 16-bit signed integer character representation:
/// - ASCII (`0x00..=0x7F`): `0x0000..=0x007F`
/// - Half-width Katakana (`U+FF61..=U+FF9F`): `0x00A1..=0x00DF`
/// - Full-width JIS / CP932 characters: 2-byte big-endian Shift-JIS code cast to `i16` (negative `< 0`).
pub fn char_to_vz_code(ch: char) -> i16 {
    if (ch as u32) < 0x80 {
        return (ch as u8) as i16;
    }
    let mut buf = [0u8; 4];
    let s = ch.encode_utf8(&mut buf);
    let (cow, _, had_errors) = encoding_rs::SHIFT_JIS.encode(s);
    if !had_errors {
        if cow.len() == 1 {
            return cow[0] as i16;
        } else if cow.len() == 2 {
            let word = ((cow[0] as u16) << 8) | (cow[1] as u16);
            return word as i16;
        }
    }
    // Fallback for non-CP932 Unicode code points: ensure negative 2-byte range if fullwidth
    let scalar = ch as u32;
    if scalar <= 0xFFFF {
        (scalar as u16) as i16
    } else {
        ((scalar & 0x7FFF) as u16 | 0x8000) as i16
    }
}

/// Decode a VZ 16-bit character code back to a Unicode `char` (inverse of [`char_to_vz_code`]).
pub fn vz_code_to_char(code: i16) -> Option<char> {
    let u = code as u16;
    if u == 0 {
        return None;
    }
    if u < 0x0100 {
        let b = u as u8;
        if b < 0x80 {
            return Some(b as char);
        }
        let slice = [b];
        let (cow, had_errors) = encoding_rs::SHIFT_JIS.decode_without_bom_handling(&slice);
        if !had_errors {
            return cow.chars().next();
        }
        return char::from_u32(u as u32);
    }

    let lead = (u >> 8) as u8;
    let trail = (u & 0xFF) as u8;

    // Support PC-9801 0x86xx box-drawing arithmetic (e.g. `'─' + t` in KEISEN.DEF)
    if lead == 0x86 {
        let decoded = crate::macro_engine::parser::decode_def_bytes(&[lead, trail]);
        if let Some(c) = decoded.chars().next() {
            if c != '\u{FFFD}' {
                return Some(c);
            }
        }
    }

    let slice = [lead, trail];
    let (cow, had_errors) = encoding_rs::SHIFT_JIS.decode_without_bom_handling(&slice);
    if !had_errors {
        if let Some(c) = cow.chars().next() {
            return Some(c);
        }
    }
    char::from_u32(u as u32)
}

/// Classify a character into VZ's `(ct, ck)` pair (`VZ.DOC` Section 8.3):
/// - `ck`: `0` = half-width, `1` = full-width
/// - `ct`: `2` = whitespace (`00h..20h`, `'　'`), `3` = symbol/punct, `4` = Hiragana,
///   `5` = other full-width, `6` = other half-width
pub fn classify_vz_char(ch: char) -> (i16, i16) {
    let ck = if ch != '\t' && char_display_width(ch) >= 2 {
        1i16
    } else {
        0i16
    };

    let ct = if (ch as u32) <= 0x20 || ch == '\u{3000}' {
        2
    } else if ('\u{3040}'..='\u{309F}').contains(&ch) {
        4
    } else if ch.is_ascii_punctuation()
        || ('\u{2500}'..='\u{26FF}').contains(&ch)
        || ('\u{3001}'..='\u{303F}').contains(&ch)
        || ('\u{FF01}'..='\u{FF0F}').contains(&ch)
        || ('\u{FF1A}'..='\u{FF20}').contains(&ch)
        || ('\u{FF3B}'..='\u{FF40}').contains(&ch)
        || ('\u{FF5B}'..='\u{FF65}').contains(&ch)
    {
        3
    } else if ck == 1 {
        5
    } else {
        6
    };

    (ct, ck)
}

/// Entry stored on VZ's internal text/block yank stack (`#k`, `#y`, `#p`, `#i`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum YankItem {
    /// Whole logical line yanked when `mb == 0`.
    Line(String),
    /// Linear character/multi-line span yanked when `mb == 1` or `mb == 2`.
    Stream(String),
}

/// Shared per-editor macro execution state operating on [`TextBuffer`].
///
/// Used by both [`HeadlessEditor`] and `LzEditorApp` so command semantics (`mi` insert/overwrite,
/// `ei` auto-indent, `#k`/`#p`/`#i`/`#y` yank stack, `&x`/`&y` screen coordinates, and marks)
/// behave identically in unit tests and in the live GUI.
#[derive(Debug, Clone)]
pub struct BufferMacroState {
    /// Insert/overwrite mode (`mi`: `0` = Insert, `1` = Overwrite).
    pub insert_mode: i16,
    /// Auto-indent flag (`ei`: `true` copies leading whitespace on `#m` / `#04`).
    pub auto_indent: bool,
    /// Block selection mode (`mb`: `0` = none, `1` = line, `2` = char, `4` = rectangular).
    pub block_mode: i16,
    /// Override dirty/read-only flag when set to `-1` (read-only) or `0x80` (view).
    pub special_mr: Option<i16>,
    /// Tab column width (`ht`).
    pub tab_width: i16,
    /// Top logical line of the simulated/active screen viewport (for `#39`, `#40`, `&y`, `ly`).
    pub viewport_top_line: usize,
    /// Window width in columns (`wx` / `we`).
    pub window_cols: usize,
    /// Window height including status row (`wy`, default `24` => 23 visible text rows `0..=22`).
    pub window_rows: usize,
    /// Saved cursor marks (`0` = previous pos `#@`, `1..=4` = user marks `#1`..`#4`).
    pub marks: [(usize, usize); 5],
    /// LIFO yank stack for `#k`, `#y`, `#p`, `#i`, `#51`.
    pub yank_stack: Vec<YankItem>,
    /// Update cursor after block paste (`ek`).
    pub paste_advance_cursor: bool,
    /// Silent redraw suppression flag (`&s` = true, `&d` = false).
    pub silent: bool,
    /// Queued key codes for non-blocking `&k` / blocking `&p`.
    pub key_queue: VecDeque<i16>,
    /// Number of `&b` beeps triggered.
    pub beep_count: usize,
    /// Last `&b` duration argument.
    pub last_beep_ticks: i16,
    /// Redraw requested counter (`&d`).
    pub redraw_requests: usize,
}

impl Default for BufferMacroState {
    fn default() -> Self {
        Self {
            insert_mode: 0, // VZ default: 0 = Insert mode
            auto_indent: true,
            block_mode: 0,
            special_mr: None,
            tab_width: 8,
            viewport_top_line: 0,
            window_cols: 80,
            window_rows: 24,
            marks: [(0, 0); 5],
            yank_stack: Vec::new(),
            paste_advance_cursor: false,
            silent: false,
            key_queue: VecDeque::new(),
            beep_count: 0,
            last_beep_ticks: 0,
            redraw_requests: 0,
        }
    }
}

impl BufferMacroState {
    /// Visible text row count in the edit window (`wy - 1`, minimum 1).
    pub fn visible_text_rows(&self) -> usize {
        self.window_rows.saturating_sub(1).max(1)
    }

    /// Keep `viewport_top_line` synchronized so `buf.cursor_line` remains inside the viewport.
    pub fn ensure_cursor_in_viewport(&mut self, buf: &TextBuffer) {
        let vis = self.visible_text_rows();
        if buf.cursor_line < self.viewport_top_line {
            self.viewport_top_line = buf.cursor_line;
        } else if buf.cursor_line >= self.viewport_top_line + vis {
            self.viewport_top_line = buf.cursor_line + 1 - vis;
        }
    }

    /// Synchronize `block_mode` (`mb`) with `buf`'s live selection state.
    pub fn sync_block_mode_from_buffer(&mut self, buf: &TextBuffer) -> i16 {
        if buf.rect_selection {
            4
        } else if buf.selection_anchor.is_some() {
            if self.block_mode == 1 || self.block_mode == 4 {
                self.block_mode
            } else {
                2
            }
        } else {
            0
        }
    }

    /// Return `(cd, ct, ck)` at `buf`'s current cursor position.
    pub fn cursor_char_info(&self, buf: &TextBuffer) -> (i16, i16, i16) {
        let line = &buf.lines[buf.cursor_line];
        let char_len = buf.line_char_len(buf.cursor_line);
        if buf.cursor_col >= char_len {
            if buf.cursor_line + 1 < buf.lines.len() {
                // On line break (CR)
                (0x0D, 1, 0)
            } else {
                // At EOF
                (0, 0, 0)
            }
        } else {
            let ch = line.chars().nth(buf.cursor_col).unwrap_or(' ');
            let cd = char_to_vz_code(ch);
            let (ct, ck) = classify_vz_char(ch);
            (cd, ct, ck)
        }
    }

    /// Move cursor to 0-based visual column `target_vcol` on the current line (`&x(col)`).
    pub fn locate_x(&self, buf: &mut TextBuffer, target_vcol: usize) {
        let line = &buf.lines[buf.cursor_line];
        let mut width = 0usize;
        let mut chosen = None;
        for (idx, ch) in line.chars().enumerate() {
            let cw = char_display_width(ch);
            if width + cw > target_vcol {
                chosen = Some(idx);
                break;
            }
            width += cw;
        }
        let col = chosen.unwrap_or_else(|| buf.line_char_len(buf.cursor_line));
        buf.set_cursor(buf.cursor_line, col);
    }

    /// Move cursor to 0-based screen row `screen_row` from `viewport_top_line` (`&y(row)`).
    pub fn locate_y(&mut self, buf: &mut TextBuffer, screen_row: usize) {
        let cur_vcol = buf.visual_col_at(buf.cursor_line, buf.cursor_col);
        let target_line = self.viewport_top_line + screen_row;
        while buf.lines.len() <= target_line {
            buf.lines.push(String::new());
            buf.dirty = true;
            buf.revision = buf.revision.wrapping_add(1);
        }
        buf.cursor_line = target_line;
        self.locate_x(buf, cur_vcol);
    }

    /// Output a single character at the cursor respecting `insert_mode` (`mi == 0` insert, `mi != 0` overwrite).
    /// In overwrite mode (`mi != 0`), consumes existing characters matching the visual cell width (1 or 2)
    /// so mixing full-width blocks and half-width spaces preserves exact column alignment (as in `GAME.DEF`).
    pub fn output_char(&mut self, buf: &mut TextBuffer, ch: char) {
        if ch == '\r' || ch == '\n' {
            self.exec_newline(buf);
            return;
        }
        if self.insert_mode == 0 {
            let mut tmp = [0u8; 4];
            buf.insert_text(ch.encode_utf8(&mut tmp));
        } else {
            let line_len = buf.line_char_len(buf.cursor_line);
            if buf.cursor_col < line_len {
                let needed_w = char_display_width(ch).max(1);
                let line = &buf.lines[buf.cursor_line];
                let sb = char_to_byte_idx(line, buf.cursor_col);
                let mut consumed_w = 0usize;
                let mut end_col = buf.cursor_col;
                for existing in line.chars().skip(buf.cursor_col) {
                    consumed_w += char_display_width(existing).max(1);
                    end_col += 1;
                    if consumed_w >= needed_w {
                        break;
                    }
                }
                let eb = char_to_byte_idx(line, end_col);
                let mut repl = String::with_capacity(8);
                repl.push(ch);
                if consumed_w > needed_w {
                    for _ in 0..(consumed_w - needed_w) {
                        repl.push(' ');
                    }
                }
                buf.replace_in_line(buf.cursor_line, sb, eb, &repl);
                // Advance cursor by 1 char (`ch`) even if trailing padding space was inserted
                buf.set_cursor(buf.cursor_line, buf.cursor_col.saturating_sub(consumed_w - needed_w));
            } else {
                let mut tmp = [0u8; 4];
                buf.insert_text(ch.encode_utf8(&mut tmp));
            }
        }
        self.ensure_cursor_in_viewport(buf);
    }

    /// Output a string at the cursor respecting `insert_mode`.
    pub fn output_str(&mut self, buf: &mut TextBuffer, text: &str) {
        if self.insert_mode == 0 {
            buf.insert_text(text);
            self.ensure_cursor_in_viewport(buf);
        } else {
            for ch in text.chars() {
                self.output_char(buf, ch);
            }
        }
    }

    /// Execute `#04` / `#m` (CR / Enter), applying `ei` auto-indent when enabled in insert mode.
    pub fn exec_newline(&mut self, buf: &mut TextBuffer) {
        let indent: String = if self.auto_indent && self.insert_mode == 0 {
            buf.lines[buf.cursor_line]
                .chars()
                .take(buf.cursor_col)
                .take_while(|&c| c == ' ' || c == '\t')
                .collect()
        } else {
            String::new()
        };
        buf.insert_newline();
        if !indent.is_empty() {
            buf.insert_text(&indent);
        }
        self.ensure_cursor_in_viewport(buf);
    }

    /// Execute a basic editor command (`#nn` or `#c`) on `buf`, returning VZ return register `r`.
    pub fn execute_buffer_command(&mut self, buf: &mut TextBuffer, cmd: CommandCode) -> i16 {
        let num = command_code_to_num(cmd);
        match num {
            0 => {
                // `#]` or `#?`: synchronize cursor/viewport
                self.ensure_cursor_in_viewport(buf);
                0
            }
            3 => {
                // `#[`: Escape / cancel selection
                buf.clear_selection();
                self.block_mode = 0;
                0
            }
            4 => {
                // `#m` / `#04`: Return (CR)
                self.exec_newline(buf);
                0
            }
            5 => {
                // `#e` / `#05`: Up
                if buf.cursor_line == 0 {
                    1
                } else {
                    buf.move_up();
                    self.ensure_cursor_in_viewport(buf);
                    0
                }
            }
            6 => {
                // `#x` / `#06`: Down
                if buf.cursor_line + 1 >= buf.lines.len() {
                    1
                } else {
                    buf.move_down();
                    self.ensure_cursor_in_viewport(buf);
                    0
                }
            }
            7 => {
                // `#s` / `#07`: Left
                if buf.cursor_line == 0 && buf.cursor_col == 0 {
                    1
                } else {
                    buf.move_left();
                    self.ensure_cursor_in_viewport(buf);
                    0
                }
            }
            8 => {
                // `#d` / `#08`: Right
                let at_eof = buf.cursor_line + 1 >= buf.lines.len()
                    && buf.cursor_col >= buf.line_char_len(buf.cursor_line);
                if at_eof {
                    1
                } else {
                    buf.move_right();
                    self.ensure_cursor_in_viewport(buf);
                    0
                }
            }
            9 => {
                buf.move_word_left();
                self.ensure_cursor_in_viewport(buf);
                0
            }
            10 => {
                buf.move_word_right();
                self.ensure_cursor_in_viewport(buf);
                0
            }
            11 => {
                buf.move_line_start();
                0
            }
            12 => {
                buf.move_line_end();
                0
            }
            13 => {
                self.insert_mode = if self.insert_mode == 0 { 1 } else { 0 };
                0
            }
            14 => {
                buf.backspace();
                self.ensure_cursor_in_viewport(buf);
                0
            }
            15 => {
                buf.delete_char_at_cursor();
                self.ensure_cursor_in_viewport(buf);
                0
            }
            16 => {
                // `^QH` (#16): Delete backward to start of word / contiguous whitespace
                let orig_line = buf.cursor_line;
                let orig_col = buf.cursor_col;
                if orig_col > 0 {
                    let chars: Vec<char> = buf.lines[orig_line].chars().collect();
                    let mut idx = orig_col;
                    if chars[idx - 1].is_whitespace() {
                        while idx > 0 && chars[idx - 1].is_whitespace() {
                            idx -= 1;
                        }
                    } else {
                        buf.move_word_left();
                        idx = if buf.cursor_line == orig_line {
                            buf.cursor_col
                        } else {
                            0
                        };
                    }
                    let sb = char_to_byte_idx(&buf.lines[orig_line], idx);
                    let eb = char_to_byte_idx(&buf.lines[orig_line], orig_col);
                    buf.replace_in_line(orig_line, sb, eb, "");
                }
                0
            }
            17 => {
                // `^T` (#17 / `#t`): Delete forward to end of word / contiguous whitespace
                let orig_line = buf.cursor_line;
                let orig_col = buf.cursor_col;
                let len = buf.line_char_len(orig_line);
                if orig_col < len {
                    let chars: Vec<char> = buf.lines[orig_line].chars().collect();
                    let mut idx = orig_col;
                    if chars[idx].is_whitespace() {
                        while idx < len && chars[idx].is_whitespace() {
                            idx += 1;
                        }
                    } else {
                        buf.move_word_right();
                        idx = if buf.cursor_line == orig_line {
                            buf.cursor_col
                        } else {
                            len
                        };
                        buf.set_cursor(orig_line, orig_col);
                    }
                    let sb = char_to_byte_idx(&buf.lines[orig_line], orig_col);
                    let eb = char_to_byte_idx(&buf.lines[orig_line], idx);
                    buf.replace_in_line(orig_line, sb, eb, "");
                }
                0
            }
            18 => {
                // `^QT` (#18): Delete from cursor to start of line
                let line_idx = buf.cursor_line;
                let eb = char_to_byte_idx(&buf.lines[line_idx], buf.cursor_col);
                if eb > 0 {
                    buf.replace_in_line(line_idx, 0, eb, "");
                }
                0
            }
            19 => {
                // `^QY` (#19): Delete from cursor to end of line
                let line_idx = buf.cursor_line;
                let sb = char_to_byte_idx(&buf.lines[line_idx], buf.cursor_col);
                let eb = buf.lines[line_idx].len();
                if sb < eb {
                    buf.replace_in_line(line_idx, sb, eb, "");
                }
                0
            }
            20 => {
                buf.undo();
                self.ensure_cursor_in_viewport(buf);
                0
            }
            21 => {
                buf.insert_text("\t");
                0
            }
            25 => {
                // `#P` (#25): Insert current filename
                if let Some(ref p) = buf.file_path.clone() {
                    let s = p.to_string_lossy().into_owned();
                    buf.insert_text(&s);
                }
                0
            }
            31 | 37 => {
                // Roll up
                if self.viewport_top_line > 0 {
                    self.viewport_top_line -= 1;
                }
                if buf.cursor_line == 0 {
                    1
                } else {
                    buf.move_up();
                    0
                }
            }
            32 | 38 => {
                // Roll down
                if self.viewport_top_line + 1 < buf.lines.len() {
                    self.viewport_top_line += 1;
                }
                if buf.cursor_line + 1 >= buf.lines.len() {
                    1
                } else {
                    buf.move_down();
                    0
                }
            }
            33 => {
                buf.move_page_up(2);
                self.ensure_cursor_in_viewport(buf);
                0
            }
            34 => {
                buf.move_page_down(2);
                self.ensure_cursor_in_viewport(buf);
                0
            }
            35 => {
                let page = self.visible_text_rows();
                buf.move_page_up(page);
                self.ensure_cursor_in_viewport(buf);
                0
            }
            36 => {
                let page = self.visible_text_rows();
                buf.move_page_down(page);
                self.ensure_cursor_in_viewport(buf);
                0
            }
            39 => {
                // `#39` (^QE): Top row of screen viewport
                let vcol = buf.visual_col_at(buf.cursor_line, buf.cursor_col);
                let target = self.viewport_top_line.min(buf.lines.len().saturating_sub(1));
                buf.cursor_line = target;
                self.locate_x(buf, vcol);
                0
            }
            40 => {
                // `#40` (^QX): Bottom row of screen viewport (`viewport_top_line + wy - 2`)
                let vcol = buf.visual_col_at(buf.cursor_line, buf.cursor_col);
                let bottom_offset = self.window_rows.saturating_sub(2);
                let target = (self.viewport_top_line + bottom_offset)
                    .min(buf.lines.len().saturating_sub(1));
                buf.cursor_line = target;
                self.locate_x(buf, vcol);
                0
            }
            41 => {
                // `#^` / `#41`: Top of file
                self.marks[0] = (buf.cursor_line, buf.cursor_col);
                buf.move_doc_start();
                self.viewport_top_line = 0;
                0
            }
            42 => {
                // `#_` / `#42`: End of file
                self.marks[0] = (buf.cursor_line, buf.cursor_col);
                buf.move_doc_end();
                self.ensure_cursor_in_viewport(buf);
                0
            }
            43 => {
                // `#@` / `#U` / `#43`: Swap with previous cursor position (`marks[0]`)
                let prev = self.marks[0];
                self.marks[0] = (buf.cursor_line, buf.cursor_col);
                buf.set_cursor(prev.0, prev.1);
                self.ensure_cursor_in_viewport(buf);
                0
            }
            44 => {
                // `#M` / `#44`: Mark current position into slot 0
                self.marks[0] = (buf.cursor_line, buf.cursor_col);
                0
            }
            46 => {
                // `#b` / `#46`: Toggle block selection mode
                if buf.selection_anchor.is_some() || self.block_mode != 0 {
                    buf.clear_selection();
                    self.block_mode = 0;
                } else {
                    buf.begin_selection();
                    self.block_mode = 2;
                }
                0
            }
            47 => {
                // `#y` / `#47`: Cut line or active selection onto yank stack
                self.yank_or_cut(buf, true);
                self.ensure_cursor_in_viewport(buf);
                0
            }
            48 => {
                // `#i` / `#48`: Paste top of yank stack and POP it
                if let Some(item) = self.yank_stack.pop() {
                    self.paste_yank_item(buf, item);
                    self.ensure_cursor_in_viewport(buf);
                    0
                } else {
                    1
                }
            }
            49 => {
                // `#k` / `#49`: Copy line or active selection onto yank stack (without deleting)
                self.yank_or_cut(buf, false);
                0
            }
            50 => {
                // `#p` / `#50`: Paste top of yank stack WITHOUT popping
                if let Some(item) = self.yank_stack.last().cloned() {
                    self.paste_yank_item(buf, item);
                    self.ensure_cursor_in_viewport(buf);
                    0
                } else {
                    1
                }
            }
            51 => {
                // `#51`: Clear yank stack
                self.yank_stack.clear();
                0
            }
            52 => {
                // `#B` / `#52` (^QB): Swap cursor and selection anchor
                if let Some((a_line, a_col)) = buf.selection_anchor {
                    let cur = (buf.cursor_line, buf.cursor_col);
                    buf.selection_anchor = Some(cur);
                    buf.cursor_line = a_line.min(buf.lines.len().saturating_sub(1));
                    buf.cursor_col = a_col.min(buf.line_char_len(buf.cursor_line));
                    self.ensure_cursor_in_viewport(buf);
                }
                0
            }
            53 => {
                // `#n` / `#53` (^N): Insert newline at cursor while keeping cursor BEFORE the break
                let saved_line = buf.cursor_line;
                let saved_col = buf.cursor_col;
                buf.insert_newline();
                buf.set_cursor(saved_line, saved_col);
                0
            }
            54 => {
                // `#l` / `#54` (^QL): Line commit / restore no-op
                0
            }
            88 => {
                // `#88`: Select Left (選択←)
                if buf.selection_anchor.is_none() {
                    buf.begin_selection();
                    self.block_mode = 2;
                }
                buf.move_left();
                self.ensure_cursor_in_viewport(buf);
                0
            }
            89 => {
                // `#89`: Select Right (選択→)
                if buf.selection_anchor.is_none() {
                    buf.begin_selection();
                    self.block_mode = 2;
                }
                buf.move_right();
                self.ensure_cursor_in_viewport(buf);
                0
            }
            90 => {
                // `#90`: Select Up (選択↑)
                if buf.selection_anchor.is_none() {
                    buf.begin_selection();
                    self.block_mode = 2;
                }
                buf.move_up();
                self.ensure_cursor_in_viewport(buf);
                0
            }
            91 => {
                // `#91`: Select Down (選択↓)
                if buf.selection_anchor.is_none() {
                    buf.begin_selection();
                    self.block_mode = 2;
                }
                buf.move_down();
                self.ensure_cursor_in_viewport(buf);
                0
            }
            _ => 0,
        }
    }

    /// Execute parameterized command `&#nn(arg)` / `&#c(arg)` on `buf`.
    pub fn execute_buffer_command_with_arg(
        &mut self,
        buf: &mut TextBuffer,
        cmd: CommandCode,
        arg: i16,
    ) -> i16 {
        let num = command_code_to_num(cmd);
        match num {
            35 => {
                // `&#35(n)` / `&#r(n)`: Scroll up `n` lines
                let n = arg.max(0) as usize;
                for _ in 0..n {
                    buf.move_up();
                }
                self.ensure_cursor_in_viewport(buf);
                0
            }
            36 => {
                // `&#36(n)` / `&#c(n)`: Scroll down `n` lines
                let n = arg.max(0) as usize;
                for _ in 0..n {
                    buf.move_down();
                }
                self.ensure_cursor_in_viewport(buf);
                0
            }
            43 => {
                // `&#43(n)` / `&#U(n)`: Jump to mark `n` (1..=4)
                let slot = (arg as usize).clamp(0, 4);
                let (line, col) = self.marks[slot];
                buf.set_cursor(line, col);
                self.ensure_cursor_in_viewport(buf);
                0
            }
            44 => {
                // `&#44(n)` / `&#M(n)`: Save cursor into mark `n` (1..=4)
                if (1..=4).contains(&arg) {
                    self.marks[arg as usize] = (buf.cursor_line, buf.cursor_col);
                    0
                } else {
                    1
                }
            }
            45 => {
                // `&#45(n)` / `&#J(n)`: Jump to 1-based logical line `n`
                let target_line = (arg.max(1) as usize).saturating_sub(1);
                buf.set_cursor(target_line, 0);
                self.ensure_cursor_in_viewport(buf);
                0
            }
            51 => {
                if arg == 0 {
                    self.yank_stack.clear();
                }
                0
            }
            68 => {
                // `&#68(n)`: Pad spaces from current visual col up to target visual col `n`
                let target_vcol = arg.max(0) as usize;
                let cur_vcol = buf.visual_col_at(buf.cursor_line, buf.cursor_col);
                if target_vcol > cur_vcol {
                    let spaces = " ".repeat(target_vcol - cur_vcol);
                    buf.insert_text(&spaces);
                }
                0
            }
            _ => 0,
        }
    }

    fn yank_or_cut(&mut self, buf: &mut TextBuffer, delete: bool) {
        let mb = self.sync_block_mode_from_buffer(buf);
        if mb != 0 && buf.selection_anchor.is_some() {
            if mb == 1 {
                // Line-boundary block mode
                let (a_line, _) = buf.selection_anchor.unwrap();
                let (s_line, e_line) = if a_line <= buf.cursor_line {
                    (a_line, buf.cursor_line)
                } else {
                    (buf.cursor_line, a_line)
                };
                // Note: in VZ line block mode, end line when cursor is at col 0 excludes cursor_line if > s_line
                let last_line = if e_line > s_line && buf.cursor_col == 0 {
                    e_line - 1
                } else {
                    e_line
                };
                for row in (s_line..=last_line).rev() {
                    self.yank_stack.push(YankItem::Line(buf.lines[row].clone()));
                }
                if delete {
                    for row in (s_line..=last_line).rev() {
                        buf.cursor_line = row;
                        buf.delete_current_line();
                    }
                }
                buf.clear_selection();
                self.block_mode = 0;
            } else {
                let text = buf.selected_text().unwrap_or_default();
                self.yank_stack.push(YankItem::Stream(text));
                if delete {
                    buf.delete_selection();
                } else {
                    buf.clear_selection();
                }
                self.block_mode = 0;
            }
        } else {
            // Whole-line yank / delete (`mb == 0`)
            let line_str = buf.lines[buf.cursor_line].clone();
            self.yank_stack.push(YankItem::Line(line_str));
            if delete {
                let saved_vcol = buf.visual_col_at(buf.cursor_line, buf.cursor_col);
                buf.delete_current_line();
                self.locate_x(buf, saved_vcol);
            }
        }
    }

    fn paste_yank_item(&mut self, buf: &mut TextBuffer, item: YankItem) {
        match item {
            YankItem::Line(line_text) => {
                let saved_col = buf.cursor_col;
                let insert_at = buf.cursor_line;
                buf.lines.insert(insert_at, line_text);
                buf.dirty = true;
                buf.revision = buf.revision.wrapping_add(1);
                if self.paste_advance_cursor {
                    buf.cursor_line = (insert_at + 1).min(buf.lines.len() - 1);
                } else {
                    buf.cursor_line = insert_at;
                }
                buf.cursor_col = saved_col.min(buf.line_char_len(buf.cursor_line));
            }
            YankItem::Stream(text) => {
                let saved_pos = (buf.cursor_line, buf.cursor_col);
                buf.insert_text(&text);
                if !self.paste_advance_cursor {
                    buf.set_cursor(saved_pos.0, saved_pos.1);
                }
            }
        }
    }
}

/// Decoupled interface between [`crate::macro_engine::vm::MacroVm`] and the host editor.
pub trait EditorBridge {
    /// System mode `s` (`0` = Editor, `1` = Prompt, `2` = Command, `3` = Filer, `4` = Menu/Confirm).
    fn get_system_mode(&self) -> i16;
    /// Cursor character info `(cd, ct, ck)`.
    fn get_cursor_char_info(&self) -> (i16, i16, i16);
    /// Logical coordinates `(ln_1based, cl_char_offset, cp_char_offset)`.
    fn get_logical_pos(&self) -> (usize, usize, usize);
    /// Screen coordinates `(lx_0based, ly_0based)`.
    fn get_screen_pos(&self) -> (usize, usize);
    /// Window dimensions `(wx, wy, we)`.
    fn get_window_size(&self) -> (usize, usize, usize);
    /// Buffer count info `(wn_1based, wc_total)`.
    fn get_buffer_info(&self) -> (usize, usize);

    fn get_block_mode(&mut self) -> i16;
    fn set_block_mode(&mut self, mode: i16);

    fn get_insert_mode(&self) -> i16;
    fn set_insert_mode(&mut self, mode: i16);

    fn get_auto_indent(&self) -> bool;
    fn set_auto_indent(&mut self, enabled: bool);

    fn get_paste_advance(&self) -> bool;
    fn set_paste_advance(&mut self, enabled: bool);

    fn get_dirty_flag(&self) -> i16;
    fn set_dirty_flag(&mut self, mr: i16);

    fn get_tab_width(&self) -> i16;
    fn set_tab_width(&mut self, ht: i16);

    fn locate_x(&mut self, vcol: usize);
    fn locate_y(&mut self, screen_row: usize);

    fn output_char(&mut self, ch: char);
    fn output_str(&mut self, text: &str);

    fn execute_command(&mut self, cmd: CommandCode) -> i16;
    fn execute_command_with_arg(&mut self, cmd: CommandCode, arg: i16) -> i16;

    /// Non-blocking key poll (`&k`): returns `0` when no key is available.
    fn poll_key(&mut self) -> i16;

    fn set_status_message(&mut self, msg: &str);
    fn beep(&mut self, duration_ticks: i16);
    fn set_silent(&mut self, silent: bool);
    fn request_redraw(&mut self);

    /// Read text starting at the cursor on the current line (used by `&n` / `&h`).
    fn cursor_rest_of_line(&self) -> String;

    /// Optional host editor display option `Dc` (show CR/newline marks).
    fn get_show_newline(&self) -> Option<bool> {
        None
    }
    fn set_show_newline(&mut self, _enabled: bool) {}

    /// Optional host editor display option `Dt` (show TAB/whitespace marks).
    fn get_show_whitespace(&self) -> Option<bool> {
        None
    }
    fn set_show_whitespace(&mut self, _enabled: bool) {}

    /// Optional host editor display option `Dl` (show line numbers gutter).
    fn get_show_line_numbers(&self) -> Option<bool> {
        None
    }
    fn set_show_line_numbers(&mut self, _enabled: bool) {}

    /// Optional host editor display option `De` (show `[EOF]` marker).
    fn get_show_eof(&self) -> Option<bool> {
        None
    }
    fn set_show_eof(&mut self, _enabled: bool) {}

    /// Optional host editor read-only / view mode flag `ro`.
    fn get_read_only(&self) -> Option<bool> {
        None
    }
    fn set_read_only(&mut self, _enabled: bool) {}

    /// Optional host editor split window mode (`wt`: 0 = single, 1 = horizontal, 2 = vertical).
    fn get_split_mode(&self) -> Option<i16> {
        None
    }
}

/// Self-contained headless editor implementing [`EditorBridge`] over [`TextBuffer`] for unit and
/// integration tests (such as running `GAME.DEF` without opening a GUI display).
pub struct HeadlessEditor {
    pub buffer: TextBuffer,
    pub state: BufferMacroState,
    pub status_message: String,
    pub system_mode: i16,
}

impl Default for HeadlessEditor {
    fn default() -> Self {
        Self::new()
    }
}

impl HeadlessEditor {
    pub fn new() -> Self {
        Self {
            buffer: TextBuffer::new(),
            state: BufferMacroState::default(),
            status_message: String::new(),
            system_mode: 0,
        }
    }

    pub fn with_text(text: &str) -> Self {
        let mut ed = Self::new();
        if !text.is_empty() {
            ed.buffer.lines = text.split('\n').map(String::from).collect();
            ed.buffer.dirty = false;
        }
        ed
    }

    pub fn push_key(&mut self, key_code: i16) {
        self.state.key_queue.push_back(key_code);
    }
}

impl EditorBridge for HeadlessEditor {
    fn get_system_mode(&self) -> i16 {
        self.system_mode
    }

    fn get_cursor_char_info(&self) -> (i16, i16, i16) {
        self.state.cursor_char_info(&self.buffer)
    }

    fn get_logical_pos(&self) -> (usize, usize, usize) {
        let ln = self.buffer.cursor_line + 1;
        let mut cl = 0usize;
        for line in &self.buffer.lines[..self.buffer.cursor_line] {
            cl += line.chars().count() + 1;
        }
        let cp = cl + self.buffer.cursor_col;
        (ln, cl, cp)
    }

    fn get_screen_pos(&self) -> (usize, usize) {
        let lx = self
            .buffer
            .visual_col_at(self.buffer.cursor_line, self.buffer.cursor_col);
        let ly = self
            .buffer
            .cursor_line
            .saturating_sub(self.state.viewport_top_line);
        (lx, ly)
    }

    fn get_window_size(&self) -> (usize, usize, usize) {
        (
            self.state.window_cols,
            self.state.window_rows,
            self.state.window_cols,
        )
    }

    fn get_buffer_info(&self) -> (usize, usize) {
        (1, 1)
    }

    fn get_block_mode(&mut self) -> i16 {
        self.state.sync_block_mode_from_buffer(&self.buffer)
    }

    fn set_block_mode(&mut self, mode: i16) {
        self.state.block_mode = mode;
        if mode == 0 {
            self.buffer.clear_selection();
        } else if mode == 4 {
            if self.buffer.selection_anchor.is_none() {
                self.buffer.begin_selection();
            }
        } else if self.buffer.selection_anchor.is_none() {
            self.buffer.begin_selection();
        }
    }

    fn get_insert_mode(&self) -> i16 {
        self.state.insert_mode
    }

    fn set_insert_mode(&mut self, mode: i16) {
        self.state.insert_mode = mode;
    }

    fn get_auto_indent(&self) -> bool {
        self.state.auto_indent
    }

    fn set_auto_indent(&mut self, enabled: bool) {
        self.state.auto_indent = enabled;
    }

    fn get_paste_advance(&self) -> bool {
        self.state.paste_advance_cursor
    }

    fn set_paste_advance(&mut self, enabled: bool) {
        self.state.paste_advance_cursor = enabled;
    }

    fn get_dirty_flag(&self) -> i16 {
        if let Some(mr) = self.state.special_mr {
            mr
        } else if self.buffer.dirty {
            1
        } else {
            0
        }
    }

    fn set_dirty_flag(&mut self, mr: i16) {
        match mr {
            0 => {
                self.state.special_mr = None;
                self.buffer.dirty = false;
            }
            1 => {
                self.state.special_mr = None;
                self.buffer.dirty = true;
            }
            other => {
                self.state.special_mr = Some(other);
            }
        }
    }

    fn get_tab_width(&self) -> i16 {
        self.state.tab_width
    }

    fn set_tab_width(&mut self, ht: i16) {
        self.state.tab_width = ht.clamp(1, 32);
    }

    fn locate_x(&mut self, vcol: usize) {
        self.state.locate_x(&mut self.buffer, vcol);
    }

    fn locate_y(&mut self, screen_row: usize) {
        self.state.locate_y(&mut self.buffer, screen_row);
    }

    fn output_char(&mut self, ch: char) {
        self.state.output_char(&mut self.buffer, ch);
    }

    fn output_str(&mut self, text: &str) {
        self.state.output_str(&mut self.buffer, text);
    }

    fn execute_command(&mut self, cmd: CommandCode) -> i16 {
        self.state.execute_buffer_command(&mut self.buffer, cmd)
    }

    fn execute_command_with_arg(&mut self, cmd: CommandCode, arg: i16) -> i16 {
        self.state
            .execute_buffer_command_with_arg(&mut self.buffer, cmd, arg)
    }

    fn poll_key(&mut self) -> i16 {
        self.state.key_queue.pop_front().unwrap_or(0)
    }

    fn set_status_message(&mut self, msg: &str) {
        self.status_message = msg.to_string();
    }

    fn beep(&mut self, duration_ticks: i16) {
        self.state.beep_count += 1;
        self.state.last_beep_ticks = duration_ticks;
    }

    fn set_silent(&mut self, silent: bool) {
        self.state.silent = silent;
    }

    fn request_redraw(&mut self) {
        self.state.silent = false;
        self.state.redraw_requests += 1;
    }

    fn cursor_rest_of_line(&self) -> String {
        let line = &self.buffer.lines[self.buffer.cursor_line];
        let sb = char_to_byte_idx(line, self.buffer.cursor_col);
        line[sb..].to_string()
    }
}
