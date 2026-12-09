use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use unicode_width::UnicodeWidthChar;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Whitespace,
    AsciiWord,
    AsciiPunct,
    Hiragana,
    Katakana,
    Cjk,
    Other,
}

fn classify_char(c: char) -> CharClass {
    if c.is_whitespace() {
        CharClass::Whitespace
    } else if c.is_ascii_alphanumeric() || c == '_' {
        CharClass::AsciiWord
    } else if c.is_ascii_punctuation() {
        CharClass::AsciiPunct
    } else if ('\u{3040}'..='\u{309F}').contains(&c) {
        CharClass::Hiragana
    } else if ('\u{30A0}'..='\u{30FF}').contains(&c) || ('\u{FF65}'..='\u{FF9F}').contains(&c) {
        CharClass::Katakana
    } else if ('\u{4E00}'..='\u{9FFF}').contains(&c) || ('\u{3400}'..='\u{4DBF}').contains(&c) {
        CharClass::Cjk
    } else {
        CharClass::Other
    }
}

/// Visual column width of a single character in a monospace terminal/editor grid using `tab_width`.
pub fn char_display_width_with_tab(c: char, tab_width: usize) -> usize {
    if c == '\t' {
        tab_width.max(1)
    } else {
        c.width_cjk().unwrap_or(1).max(1)
    }
}

/// Visual column width of a single character in a monospace terminal/editor grid.
pub fn char_display_width(c: char) -> usize {
    char_display_width_with_tab(c, 4)
}

/// Convert a character index in a line string to its byte index.
pub fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(byte_idx, _)| byte_idx)
        .unwrap_or(s.len())
}

/// Return the byte range `(start_byte, end_byte)` of characters in `line` that overlap
/// the visual column interval `[min_col, max_col)` (full-width=2, half-width=1, tab=4).
/// Returns `None` if no characters on `line` overlap `[min_col, max_col)` (e.g. short/empty line).
pub fn visual_col_range_to_byte_span(
    line: &str,
    min_col: usize,
    max_col: usize,
) -> Option<(usize, usize)> {
    if min_col >= max_col {
        return None;
    }
    let mut col = 0usize;
    let mut start_byte: Option<usize> = None;
    let mut end_byte = 0usize;

    for (byte_idx, ch) in line.char_indices() {
        let cw = char_display_width(ch);
        let ch_start = col;
        let ch_end = col + cw;
        if ch_end > min_col && ch_start < max_col {
            if start_byte.is_none() {
                start_byte = Some(byte_idx);
            }
            end_byte = byte_idx + ch.len_utf8();
        }
        col = ch_end;
        if col >= max_col {
            break;
        }
    }

    start_byte.map(|sb| (sb, end_byte))
}

/// Expand tabs to spaces using a configurable `tab_width` for consistent visual width display.
pub fn expand_tabs_for_display_with_width(s: &str, tab_width: usize) -> String {
    let tw = tab_width.max(1);
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c == '\t' {
            for _ in 0..tw {
                out.push(' ');
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// A single wrapped visual slice of a logical text line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WrapSegment {
    pub start_byte: usize,
    pub end_byte: usize,
    pub start_char: usize,
    pub end_char: usize,
}

/// Split a logical line into visual segments that fit within `max_cols` half-width columns
/// using the specified `tab_width`. Full-width characters (width 2) and tabs never split mid-character.
pub fn wrap_line_segments_with_tab(
    line: &str,
    max_cols: usize,
    tab_width: usize,
) -> Vec<WrapSegment> {
    let max_cols = max_cols.max(4);
    if line.is_empty() {
        return vec![WrapSegment {
            start_byte: 0,
            end_byte: 0,
            start_char: 0,
            end_char: 0,
        }];
    }

    let mut segments = Vec::new();
    let mut seg_start_byte = 0usize;
    let mut seg_start_char = 0usize;
    let mut col_acc = 0usize;
    let mut total_chars = 0usize;

    for (char_idx, (byte_idx, ch)) in line.char_indices().enumerate() {
        let cw = char_display_width_with_tab(ch, tab_width);
        if col_acc > 0 && col_acc + cw > max_cols {
            segments.push(WrapSegment {
                start_byte: seg_start_byte,
                end_byte: byte_idx,
                start_char: seg_start_char,
                end_char: char_idx,
            });
            seg_start_byte = byte_idx;
            seg_start_char = char_idx;
            col_acc = cw;
        } else {
            col_acc += cw;
        }
        total_chars = char_idx + 1;
    }

    segments.push(WrapSegment {
        start_byte: seg_start_byte,
        end_byte: line.len(),
        start_char: seg_start_char,
        end_char: total_chars,
    });
    segments
}

/// Split a logical line into visual segments that fit within `max_cols` half-width columns.
/// Full-width characters (width 2) and tabs (width 4) never split mid-character.
pub fn wrap_line_segments(line: &str, max_cols: usize) -> Vec<WrapSegment> {
    wrap_line_segments_with_tab(line, max_cols, 4)
}

/// Given the wrapped segments of a logical line and a character column `cursor_col`,
/// return `(segment_index, char_offset_within_segment)`.
pub fn locate_cursor_in_wrapped_line(segments: &[WrapSegment], cursor_col: usize) -> (usize, usize) {
    let last_idx = segments.len().saturating_sub(1);
    for (idx, seg) in segments.iter().enumerate() {
        if idx == last_idx || cursor_col < seg.end_char {
            return (idx, cursor_col.saturating_sub(seg.start_char));
        }
    }
    (0, 0)
}

const MAX_UNDO_HISTORY: usize = 200;

#[derive(Debug, Clone)]
struct UndoSnapshot {
    lines: Vec<String>,
    cursor_line: usize,
    cursor_col: usize,
    dirty: bool,
}

pub struct TextBuffer {
    pub lines: Vec<String>,
    /// 0-indexed current line
    pub cursor_line: usize,
    /// 0-indexed character column within `lines[cursor_line]`
    pub cursor_col: usize,
    /// Selection anchor `(line, char_col)` when text range selection is active
    pub selection_anchor: Option<(usize, usize)>,
    /// True when the active selection is a rectangular (box/column) selection
    pub rect_selection: bool,
    /// Anchor display column for rectangular selection (full-width=2, half-width=1, tab=4)
    pub rect_anchor_vcol: Option<usize>,
    /// Active cursor display column for rectangular selection (preserved across short/empty lines)
    pub rect_cursor_vcol: Option<usize>,
    /// Remembered visual column for vertical diamond movement (Ctrl+E / Ctrl+X)
    preferred_visual_col: Option<usize>,
    pub file_path: Option<PathBuf>,
    pub dirty: bool,
    /// Monotonically increasing revision incremented on every text mutation (for view caches)
    pub revision: u64,
    pub encoding: &'static str,
    pub line_ending: &'static str,
    undo_stack: Vec<UndoSnapshot>,
    redo_stack: Vec<UndoSnapshot>,
}

/// Encode UTF-8 text into Shift_JIS (CP932) bytes, replacing any unmappable characters with `?`
/// instead of HTML numeric character references.
fn encode_shift_jis_bytes(text: &str) -> Vec<u8> {
    let mut encoder = encoding_rs::SHIFT_JIS.new_encoder();
    let mut out = Vec::with_capacity(text.len());
    let mut chunk = [0u8; 1024];
    let mut remaining = text;
    while !remaining.is_empty() {
        let (result, read, written) =
            encoder.encode_from_utf8_without_replacement(remaining, &mut chunk, true);
        out.extend_from_slice(&chunk[..written]);
        remaining = &remaining[read..];
        match result {
            encoding_rs::EncoderResult::InputEmpty => break,
            encoding_rs::EncoderResult::OutputFull => continue,
            encoding_rs::EncoderResult::Unmappable(_) => {
                out.push(b'?');
            }
        }
    }
    out
}

impl Default for TextBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl TextBuffer {
    pub fn new() -> Self {
        Self {
            lines: vec![String::new()],
            cursor_line: 0,
            cursor_col: 0,
            selection_anchor: None,
            rect_selection: false,
            rect_anchor_vcol: None,
            rect_cursor_vcol: None,
            preferred_visual_col: None,
            file_path: None,
            dirty: false,
            revision: 0,
            encoding: "UTF-8",
            line_ending: "\n",
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn from_file(path: &Path) -> io::Result<Self> {
        let raw_bytes = fs::read(path)?;
        let stripped = raw_bytes
            .strip_prefix(&[0xEF, 0xBB, 0xBF])
            .unwrap_or(&raw_bytes);
        let (raw, encoding) = match std::str::from_utf8(stripped) {
            Ok(s) => (s.to_string(), "UTF-8"),
            Err(_) => (crate::macro_engine::decode_def_bytes(&raw_bytes), "Shift_JIS"),
        };
        let line_ending = if raw.contains("\r\n") { "\r\n" } else { "\n" };
        let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
        let mut lines: Vec<String> = normalized.split('\n').map(String::from).collect();
        if lines.is_empty() {
            lines.push(String::new());
        }
        Ok(Self {
            lines,
            cursor_line: 0,
            cursor_col: 0,
            selection_anchor: None,
            rect_selection: false,
            rect_anchor_vcol: None,
            rect_cursor_vcol: None,
            preferred_visual_col: None,
            file_path: Some(path.to_path_buf()),
            dirty: false,
            revision: 1,
            encoding,
            line_ending,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        })
    }

    /// Encode `text` using this buffer's character encoding (`UTF-8` or `Shift_JIS` / CP932).
    pub fn encode_text(&self, text: &str) -> Vec<u8> {
        if self.encoding == "Shift_JIS" {
            encode_shift_jis_bytes(text)
        } else {
            text.as_bytes().to_vec()
        }
    }

    pub fn save_to_path(&mut self, path: &Path) -> io::Result<()> {
        let content = self.lines.join(self.line_ending);
        let bytes = self.encode_text(&content);
        fs::write(path, bytes)?;
        self.file_path = Some(path.to_path_buf());
        self.dirty = false;
        // Mark previous undo snapshots as dirty since they differ from the newly saved file
        for snap in &mut self.undo_stack {
            snap.dirty = true;
        }
        for snap in &mut self.redo_stack {
            snap.dirty = true;
        }
        Ok(())
    }

    pub fn display_name(&self) -> String {
        self.file_path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "[無題]".to_string())
    }

    /// Returns true if the buffer's file path has a Markdown extension (`.md` or `.markdown`).
    pub fn is_markdown(&self) -> bool {
        self.file_path
            .as_ref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .is_some_and(|ext| {
                ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown")
            })
    }

    pub fn current_line_str(&self) -> &str {
        &self.lines[self.cursor_line]
    }

    pub fn line_char_len(&self, line_idx: usize) -> usize {
        self.lines[line_idx].chars().count()
    }

    /// 0-indexed visual column (accounting for full-width Japanese characters and tabs).
    pub fn visual_col_at(&self, line_idx: usize, char_col: usize) -> usize {
        self.lines[line_idx]
            .chars()
            .take(char_col)
            .map(char_display_width)
            .sum()
    }

    /// 1-indexed line number for status bar display.
    pub fn display_line_num(&self) -> usize {
        self.cursor_line + 1
    }

    /// 1-indexed visual column number for status bar display (VZ style).
    pub fn display_col_num(&self) -> usize {
        self.visual_col_at(self.cursor_line, self.cursor_col) + 1
    }

    /// Find the closest char index on `line_idx` to a target visual column.
    fn char_col_for_visual_col(&self, line_idx: usize, target_visual: usize) -> usize {
        let mut width = 0usize;
        for (i, c) in self.lines[line_idx].chars().enumerate() {
            let cw = char_display_width(c);
            if width + cw > target_visual {
                // Pick the closer boundary
                if target_visual.saturating_sub(width) >= (width + cw).saturating_sub(target_visual) {
                    return i + 1;
                }
                return i;
            }
            width += cw;
        }
        self.line_char_len(line_idx)
    }

    pub fn set_cursor(&mut self, line: usize, col: usize) {
        let max_line = self.lines.len().saturating_sub(1);
        self.cursor_line = line.min(max_line);
        self.cursor_col = col.min(self.line_char_len(self.cursor_line));
        self.preferred_visual_col = None;
    }

    // --- VZ Diamond Cursor Movement (Ctrl+E / S / D / X) ---

    pub fn move_up(&mut self) {
        if self.cursor_line == 0 {
            return;
        }
        let target_vcol = self
            .preferred_visual_col
            .unwrap_or_else(|| self.visual_col_at(self.cursor_line, self.cursor_col));
        self.preferred_visual_col = Some(target_vcol);
        self.cursor_line -= 1;
        self.cursor_col = self.char_col_for_visual_col(self.cursor_line, target_vcol);
    }

    pub fn move_down(&mut self) {
        if self.cursor_line + 1 >= self.lines.len() {
            return;
        }
        let target_vcol = self
            .preferred_visual_col
            .unwrap_or_else(|| self.visual_col_at(self.cursor_line, self.cursor_col));
        self.preferred_visual_col = Some(target_vcol);
        self.cursor_line += 1;
        self.cursor_col = self.char_col_for_visual_col(self.cursor_line, target_vcol);
    }

    fn visual_col_in_segment(line: &str, seg: WrapSegment, char_col: usize) -> usize {
        let rel_chars = char_col.saturating_sub(seg.start_char);
        line[seg.start_byte..seg.end_byte]
            .chars()
            .take(rel_chars)
            .map(char_display_width)
            .sum()
    }

    fn char_col_for_visual_col_in_segment(
        line: &str,
        seg: WrapSegment,
        is_last_seg: bool,
        target_visual: usize,
    ) -> usize {
        let seg_str = &line[seg.start_byte..seg.end_byte];
        let seg_chars = seg.end_char.saturating_sub(seg.start_char);
        // For non-last wrapped segments, clamp strictly before `end_char` so cursor stays
        // visibly on this wrapped row instead of snapping to offset 0 of the next segment.
        let max_rel = if is_last_seg {
            seg_chars
        } else {
            seg_chars.saturating_sub(1)
        };

        let mut width = 0usize;
        for (i, c) in seg_str.chars().enumerate() {
            let cw = char_display_width(c);
            if width + cw > target_visual {
                let picked = if target_visual.saturating_sub(width)
                    >= (width + cw).saturating_sub(target_visual)
                {
                    i + 1
                } else {
                    i
                };
                return seg.start_char + picked.min(max_rel);
            }
            width += cw;
        }
        seg.start_char + max_rel
    }

    pub fn move_up_wrapped(&mut self, wrap_cols: usize) {
        let cur_line = &self.lines[self.cursor_line];
        let segments = wrap_line_segments(cur_line, wrap_cols);
        let (seg_idx, _) = locate_cursor_in_wrapped_line(&segments, self.cursor_col);
        let target_vcol = self.preferred_visual_col.unwrap_or_else(|| {
            Self::visual_col_in_segment(cur_line, segments[seg_idx], self.cursor_col)
        });
        self.preferred_visual_col = Some(target_vcol);

        if seg_idx > 0 {
            let prev_seg = segments[seg_idx - 1];
            self.cursor_col =
                Self::char_col_for_visual_col_in_segment(cur_line, prev_seg, false, target_vcol);
        } else if self.cursor_line > 0 {
            self.cursor_line -= 1;
            let prev_line = &self.lines[self.cursor_line];
            let prev_segs = wrap_line_segments(prev_line, wrap_cols);
            let last_seg = *prev_segs.last().unwrap();
            self.cursor_col =
                Self::char_col_for_visual_col_in_segment(prev_line, last_seg, true, target_vcol);
        }
    }

    pub fn move_down_wrapped(&mut self, wrap_cols: usize) {
        let cur_line = &self.lines[self.cursor_line];
        let segments = wrap_line_segments(cur_line, wrap_cols);
        let (seg_idx, _) = locate_cursor_in_wrapped_line(&segments, self.cursor_col);
        let target_vcol = self.preferred_visual_col.unwrap_or_else(|| {
            Self::visual_col_in_segment(cur_line, segments[seg_idx], self.cursor_col)
        });
        self.preferred_visual_col = Some(target_vcol);

        if seg_idx + 1 < segments.len() {
            let next_idx = seg_idx + 1;
            let next_seg = segments[next_idx];
            let is_last = next_idx + 1 == segments.len();
            self.cursor_col =
                Self::char_col_for_visual_col_in_segment(cur_line, next_seg, is_last, target_vcol);
        } else if self.cursor_line + 1 < self.lines.len() {
            self.cursor_line += 1;
            let next_line = &self.lines[self.cursor_line];
            let next_segs = wrap_line_segments(next_line, wrap_cols);
            let first_seg = next_segs[0];
            let is_last = next_segs.len() == 1;
            self.cursor_col = Self::char_col_for_visual_col_in_segment(
                next_line,
                first_seg,
                is_last,
                target_vcol,
            );
        }
    }

    pub fn move_line_start_wrapped(&mut self, wrap_cols: usize) {
        self.preferred_visual_col = None;
        let cur_line = &self.lines[self.cursor_line];
        let segments = wrap_line_segments(cur_line, wrap_cols);
        let (seg_idx, _) = locate_cursor_in_wrapped_line(&segments, self.cursor_col);
        let seg_start = segments[seg_idx].start_char;
        if self.cursor_col != seg_start {
            self.cursor_col = seg_start;
        } else {
            // Second press jumps to logical line start
            self.cursor_col = 0;
        }
    }

    pub fn move_line_end_wrapped(&mut self, wrap_cols: usize) {
        self.preferred_visual_col = None;
        let cur_line = &self.lines[self.cursor_line];
        let segments = wrap_line_segments(cur_line, wrap_cols);
        let (seg_idx, _) = locate_cursor_in_wrapped_line(&segments, self.cursor_col);
        let is_last = seg_idx + 1 == segments.len();
        let visual_end = if is_last {
            segments[seg_idx].end_char
        } else {
            segments[seg_idx].end_char.saturating_sub(1)
        };
        if self.cursor_col != visual_end {
            self.cursor_col = visual_end;
        } else {
            // Second press jumps to logical line end
            self.cursor_col = self.line_char_len(self.cursor_line);
        }
    }

    pub fn move_page_up_wrapped(&mut self, visible_rows: usize, wrap_cols: usize) {
        for _ in 0..visible_rows.max(1) {
            self.move_up_wrapped(wrap_cols);
        }
    }

    pub fn move_page_down_wrapped(&mut self, visible_rows: usize, wrap_cols: usize) {
        for _ in 0..visible_rows.max(1) {
            self.move_down_wrapped(wrap_cols);
        }
    }

    pub fn move_left(&mut self) {
        self.preferred_visual_col = None;
        if self.cursor_col > 0 {
            self.cursor_col -= 1;
        } else if self.cursor_line > 0 {
            self.cursor_line -= 1;
            self.cursor_col = self.line_char_len(self.cursor_line);
        }
    }

    pub fn move_right(&mut self) {
        self.preferred_visual_col = None;
        let len = self.line_char_len(self.cursor_line);
        if self.cursor_col < len {
            self.cursor_col += 1;
        } else if self.cursor_line + 1 < self.lines.len() {
            self.cursor_line += 1;
            self.cursor_col = 0;
        }
    }

    // --- Word Movement (Ctrl+A / Ctrl+F) ---

    pub fn move_word_left(&mut self) {
        self.preferred_visual_col = None;
        if self.cursor_col == 0 {
            if self.cursor_line > 0 {
                self.cursor_line -= 1;
                self.cursor_col = self.line_char_len(self.cursor_line);
            }
            return;
        }

        let chars: Vec<char> = self.lines[self.cursor_line].chars().collect();
        let mut idx = self.cursor_col;

        // Skip trailing whitespace to the left
        while idx > 0 && classify_char(chars[idx - 1]) == CharClass::Whitespace {
            idx -= 1;
        }
        if idx > 0 {
            let class = classify_char(chars[idx - 1]);
            while idx > 0 && classify_char(chars[idx - 1]) == class {
                idx -= 1;
            }
        }
        self.cursor_col = idx;
    }

    pub fn move_word_right(&mut self) {
        self.preferred_visual_col = None;
        let chars: Vec<char> = self.lines[self.cursor_line].chars().collect();
        let len = chars.len();
        if self.cursor_col >= len {
            if self.cursor_line + 1 < self.lines.len() {
                self.cursor_line += 1;
                self.cursor_col = 0;
            }
            return;
        }

        let mut idx = self.cursor_col;
        let start_class = classify_char(chars[idx]);
        if start_class != CharClass::Whitespace {
            while idx < len && classify_char(chars[idx]) == start_class {
                idx += 1;
            }
        }
        // Skip whitespace after the word so cursor lands on the start of the next word (VZ style)
        while idx < len && classify_char(chars[idx]) == CharClass::Whitespace {
            idx += 1;
        }
        self.cursor_col = idx;
    }

    // --- Line & Document Navigation (Ctrl+Q+S / Ctrl+Q+D / Home / End / PageUp / PageDown) ---

    pub fn move_line_start(&mut self) {
        self.preferred_visual_col = None;
        self.cursor_col = 0;
    }

    pub fn move_line_end(&mut self) {
        self.preferred_visual_col = None;
        self.cursor_col = self.line_char_len(self.cursor_line);
    }

    pub fn move_doc_start(&mut self) {
        self.preferred_visual_col = None;
        self.cursor_line = 0;
        self.cursor_col = 0;
    }

    pub fn move_doc_end(&mut self) {
        self.preferred_visual_col = None;
        self.cursor_line = self.lines.len().saturating_sub(1);
        self.cursor_col = self.line_char_len(self.cursor_line);
    }

    pub fn move_page_up(&mut self, page_lines: usize) {
        let step = page_lines.max(1);
        let target_vcol = self
            .preferred_visual_col
            .unwrap_or_else(|| self.visual_col_at(self.cursor_line, self.cursor_col));
        self.preferred_visual_col = Some(target_vcol);
        self.cursor_line = self.cursor_line.saturating_sub(step);
        self.cursor_col = self.char_col_for_visual_col(self.cursor_line, target_vcol);
    }

    pub fn move_page_down(&mut self, page_lines: usize) {
        let step = page_lines.max(1);
        let target_vcol = self
            .preferred_visual_col
            .unwrap_or_else(|| self.visual_col_at(self.cursor_line, self.cursor_col));
        self.preferred_visual_col = Some(target_vcol);
        let max_line = self.lines.len().saturating_sub(1);
        self.cursor_line = (self.cursor_line + step).min(max_line);
        self.cursor_col = self.char_col_for_visual_col(self.cursor_line, target_vcol);
    }

    // --- Range & Rectangular Selection ---

    /// Start tracking a normal selection anchor at the current cursor if not already selecting.
    pub fn begin_selection(&mut self) {
        if self.rect_selection {
            self.rect_selection = false;
            self.rect_anchor_vcol = None;
            self.rect_cursor_vcol = None;
            self.selection_anchor = Some((self.cursor_line, self.cursor_col));
        } else if self.selection_anchor.is_none() {
            self.selection_anchor = Some((self.cursor_line, self.cursor_col));
        }
    }

    pub fn clear_selection(&mut self) {
        self.selection_anchor = None;
        self.rect_selection = false;
        self.rect_anchor_vcol = None;
        self.rect_cursor_vcol = None;
    }

    /// Enter rectangular (box/column) selection mode anchored at the current cursor if not already active.
    pub fn begin_rect_selection(&mut self) {
        if !self.rect_selection {
            let vcol = self.visual_col_at(self.cursor_line, self.cursor_col);
            self.rect_selection = true;
            self.selection_anchor = Some((self.cursor_line, self.cursor_col));
            self.rect_anchor_vcol = Some(vcol);
            self.rect_cursor_vcol = Some(vcol);
        }
    }

    /// Start a new rectangular selection anchored at `(line, col)` with explicit display column `vcol`
    /// (used for Alt+Drag / Ctrl+Alt+Drag mouse selection).
    pub fn begin_rect_selection_at(&mut self, line: usize, col: usize, vcol: usize) {
        let max_line = self.lines.len().saturating_sub(1);
        self.cursor_line = line.min(max_line);
        self.cursor_col = col.min(self.line_char_len(self.cursor_line));
        self.rect_selection = true;
        self.selection_anchor = Some((self.cursor_line, self.cursor_col));
        self.rect_anchor_vcol = Some(vcol);
        self.rect_cursor_vcol = Some(vcol);
        self.preferred_visual_col = None;
    }

    /// Update the active end of a rectangular selection to `(line, col)` with explicit display column `vcol`.
    pub fn update_rect_selection_cursor(&mut self, line: usize, col: usize, vcol: usize) {
        let max_line = self.lines.len().saturating_sub(1);
        self.cursor_line = line.min(max_line);
        self.cursor_col = col.min(self.line_char_len(self.cursor_line));
        self.rect_cursor_vcol = Some(vcol);
        self.preferred_visual_col = None;
    }

    pub fn move_rect_up(&mut self) {
        self.begin_rect_selection();
        if self.cursor_line > 0 {
            self.cursor_line -= 1;
        }
        let vcol = self.rect_cursor_vcol.unwrap_or(0);
        self.cursor_col = self.char_col_for_visual_col(self.cursor_line, vcol);
        self.preferred_visual_col = None;
    }

    pub fn move_rect_down(&mut self) {
        self.begin_rect_selection();
        if self.cursor_line + 1 < self.lines.len() {
            self.cursor_line += 1;
        }
        let vcol = self.rect_cursor_vcol.unwrap_or(0);
        self.cursor_col = self.char_col_for_visual_col(self.cursor_line, vcol);
        self.preferred_visual_col = None;
    }

    pub fn move_rect_left(&mut self) {
        self.begin_rect_selection();
        let cur_vcol = self.rect_cursor_vcol.unwrap_or(0);
        if cur_vcol == 0 {
            self.cursor_col = 0;
            return;
        }
        let line_len = self.line_char_len(self.cursor_line);
        let line_vcol = self.visual_col_at(self.cursor_line, line_len);
        if cur_vcol > line_vcol {
            self.rect_cursor_vcol = Some(cur_vcol - 1);
            self.cursor_col = line_len;
        } else if self.cursor_col > 0 {
            let char_vcol = self.visual_col_at(self.cursor_line, self.cursor_col);
            if char_vcol < cur_vcol {
                self.rect_cursor_vcol = Some(char_vcol);
            } else {
                self.cursor_col -= 1;
                self.rect_cursor_vcol = Some(self.visual_col_at(self.cursor_line, self.cursor_col));
            }
        } else {
            self.rect_cursor_vcol = Some(cur_vcol.saturating_sub(1));
        }
        self.preferred_visual_col = None;
    }

    pub fn move_rect_right(&mut self) {
        self.begin_rect_selection();
        let cur_vcol = self.rect_cursor_vcol.unwrap_or(0);
        let line_len = self.line_char_len(self.cursor_line);
        let line_vcol = self.visual_col_at(self.cursor_line, line_len);
        if cur_vcol >= line_vcol {
            self.rect_cursor_vcol = Some(cur_vcol + 1);
            self.cursor_col = line_len;
        } else {
            let mut col = 0usize;
            let mut next_char_idx = line_len;
            let mut next_vcol = line_vcol;
            for (i, ch) in self.lines[self.cursor_line].chars().enumerate() {
                col += char_display_width(ch);
                if col > cur_vcol {
                    next_char_idx = i + 1;
                    next_vcol = col;
                    break;
                }
            }
            self.cursor_col = next_char_idx;
            self.rect_cursor_vcol = Some(next_vcol);
        }
        self.preferred_visual_col = None;
    }

    /// Return normalized rectangular selection bounds `(start_row, end_row, min_col, max_col)`
    /// where `start_row <= end_row` and `min_col < max_col` (in display columns),
    /// or `None` if rectangular selection is inactive or has zero width.
    pub fn rect_selection_bounds(&self) -> Option<(usize, usize, usize, usize)> {
        if !self.rect_selection {
            return None;
        }
        let (a_line, _) = self.selection_anchor?;
        let a_vcol = self.rect_anchor_vcol?;
        let c_vcol = self.rect_cursor_vcol?;
        let max_line = self.lines.len().saturating_sub(1);
        let r0 = a_line.min(max_line);
        let r1 = self.cursor_line.min(max_line);
        let (start_row, end_row) = if r0 <= r1 { (r0, r1) } else { (r1, r0) };
        let (min_col, max_col) = if a_vcol <= c_vcol {
            (a_vcol, c_vcol)
        } else {
            (c_vcol, a_vcol)
        };
        if min_col == max_col {
            return None;
        }
        Some((start_row, end_row, min_col, max_col))
    }

    /// Return normalized `(start, end)` linear selection bounds where `start < end`,
    /// clamped to current buffer dimensions, or `None` if no non-empty linear selection exists.
    pub fn selection_range(&self) -> Option<((usize, usize), (usize, usize))> {
        if self.rect_selection {
            return None;
        }
        let (a_line, a_col) = self.selection_anchor?;
        let max_line = self.lines.len().saturating_sub(1);
        let a_line = a_line.min(max_line);
        let a_col = a_col.min(self.line_char_len(a_line));
        let c_line = self.cursor_line.min(max_line);
        let c_col = self.cursor_col.min(self.line_char_len(c_line));
        let anchor = (a_line, a_col);
        let cursor = (c_line, c_col);
        if anchor == cursor {
            None
        } else if anchor < cursor {
            Some((anchor, cursor))
        } else {
            Some((cursor, anchor))
        }
    }

    pub fn has_selection(&self) -> bool {
        if self.rect_selection {
            self.rect_selection_bounds().is_some()
        } else {
            self.selection_range().is_some()
        }
    }

    /// Extract the selected text (lines joined with `\n`), or `None` if no selection is active.
    pub fn selected_text(&self) -> Option<String> {
        if self.rect_selection {
            let (start_row, end_row, min_col, max_col) = self.rect_selection_bounds()?;
            let mut parts = Vec::with_capacity(end_row - start_row + 1);
            for line in &self.lines[start_row..=end_row] {
                if let Some((sb, eb)) = visual_col_range_to_byte_span(line, min_col, max_col) {
                    parts.push(&line[sb..eb]);
                } else {
                    parts.push("");
                }
            }
            return Some(parts.join("\n"));
        }
        let ((s_line, s_col), (e_line, e_col)) = self.selection_range()?;
        if s_line == e_line {
            let line = &self.lines[s_line];
            let sb = char_to_byte_idx(line, s_col);
            let eb = char_to_byte_idx(line, e_col);
            return Some(line[sb..eb].to_string());
        }
        let mut out = String::new();
        let first = &self.lines[s_line];
        let sb = char_to_byte_idx(first, s_col);
        out.push_str(&first[sb..]);
        for line in &self.lines[(s_line + 1)..e_line] {
            out.push('\n');
            out.push_str(line);
        }
        out.push('\n');
        let last = &self.lines[e_line];
        let eb = char_to_byte_idx(last, e_col);
        out.push_str(&last[..eb]);
        Some(out)
    }

    /// Select the entire buffer content.
    pub fn select_all(&mut self) {
        self.preferred_visual_col = None;
        self.rect_selection = false;
        self.rect_anchor_vcol = None;
        self.rect_cursor_vcol = None;
        let last_line = self.lines.len().saturating_sub(1);
        let last_col = self.line_char_len(last_line);
        if last_line == 0 && last_col == 0 {
            self.selection_anchor = None;
            self.cursor_line = 0;
            self.cursor_col = 0;
        } else {
            self.selection_anchor = Some((0, 0));
            self.cursor_line = last_line;
            self.cursor_col = last_col;
        }
    }

    /// Select the contiguous word / character-class run at `(line, col)` (for double-click).
    #[allow(dead_code)]
    pub fn select_word_at(&mut self, line: usize, col: usize) {
        self.preferred_visual_col = None;
        self.rect_selection = false;
        self.rect_anchor_vcol = None;
        self.rect_cursor_vcol = None;
        let max_line = self.lines.len().saturating_sub(1);
        let line = line.min(max_line);
        let chars: Vec<char> = self.lines[line].chars().collect();
        if chars.is_empty() {
            self.selection_anchor = None;
            self.cursor_line = line;
            self.cursor_col = 0;
            return;
        }
        let idx = col.min(chars.len() - 1);
        let class = classify_char(chars[idx]);
        let mut start = idx;
        while start > 0 && classify_char(chars[start - 1]) == class {
            start -= 1;
        }
        let mut end = idx + 1;
        while end < chars.len() && classify_char(chars[end]) == class {
            end += 1;
        }
        self.selection_anchor = Some((line, start));
        self.cursor_line = line;
        self.cursor_col = end;
    }

    /// Delete the active selection without pushing an undo snapshot (caller must push undo).
    /// Returns `true` if any buffer text was actually modified.
    fn delete_selection_internal(&mut self) -> bool {
        if self.rect_selection {
            let Some((start_row, end_row, min_col, max_col)) = self.rect_selection_bounds() else {
                self.clear_selection();
                return false;
            };
            let mut changed = false;
            for line in &mut self.lines[start_row..=end_row] {
                if let Some((sb, eb)) = visual_col_range_to_byte_span(line, min_col, max_col) {
                    if sb < eb {
                        line.replace_range(sb..eb, "");
                        changed = true;
                    }
                }
            }
            self.cursor_line = start_row;
            self.cursor_col = self.char_col_for_visual_col(start_row, min_col);
            self.clear_selection();
            self.preferred_visual_col = None;
            return changed;
        }
        let Some(((s_line, s_col), (e_line, e_col))) = self.selection_range() else {
            self.clear_selection();
            return false;
        };
        if s_line == e_line {
            let line = &mut self.lines[s_line];
            let sb = char_to_byte_idx(line, s_col);
            let eb = char_to_byte_idx(line, e_col);
            line.replace_range(sb..eb, "");
        } else {
            let sb = char_to_byte_idx(&self.lines[s_line], s_col);
            let eb = char_to_byte_idx(&self.lines[e_line], e_col);
            let tail = self.lines[e_line][eb..].to_string();
            self.lines[s_line].truncate(sb);
            self.lines[s_line].push_str(&tail);
            self.lines.drain((s_line + 1)..=e_line);
        }
        self.cursor_line = s_line;
        self.cursor_col = s_col;
        self.clear_selection();
        self.preferred_visual_col = None;
        true
    }

    /// Delete the active selection in a single atomic Undo step.
    pub fn delete_selection(&mut self) -> bool {
        if !self.has_selection() {
            self.clear_selection();
            return false;
        }
        self.push_undo_snapshot();
        if !self.delete_selection_internal() {
            self.undo_stack.pop();
            return false;
        }
        self.dirty = true;
        self.revision = self.revision.wrapping_add(1);
        true
    }

    // --- Undo / Redo ---

    fn current_snapshot(&self) -> UndoSnapshot {
        UndoSnapshot {
            lines: self.lines.clone(),
            cursor_line: self.cursor_line,
            cursor_col: self.cursor_col,
            dirty: self.dirty,
        }
    }

    fn push_undo_snapshot(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO_HISTORY {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.current_snapshot());
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push(self.current_snapshot());
        self.lines = prev.lines;
        self.cursor_line = prev.cursor_line;
        self.cursor_col = prev.cursor_col;
        self.dirty = prev.dirty;
        self.clear_selection();
        self.preferred_visual_col = None;
        self.revision = self.revision.wrapping_add(1);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(self.current_snapshot());
        self.lines = next.lines;
        self.cursor_line = next.cursor_line;
        self.cursor_col = next.cursor_col;
        self.dirty = next.dirty;
        self.clear_selection();
        self.preferred_visual_col = None;
        self.revision = self.revision.wrapping_add(1);
        true
    }

    // --- Editing Operations ---

    pub fn insert_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.push_undo_snapshot();
        self.delete_selection_internal();
        self.preferred_visual_col = None;
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut parts = normalized.split('\n');

        if let Some(first) = parts.next() {
            let byte_idx = char_to_byte_idx(&self.lines[self.cursor_line], self.cursor_col);
            self.lines[self.cursor_line].insert_str(byte_idx, first);
            self.cursor_col += first.chars().count();
        }

        for part in parts {
            self.insert_newline_internal();
            if !part.is_empty() {
                let byte_idx = char_to_byte_idx(&self.lines[self.cursor_line], self.cursor_col);
                self.lines[self.cursor_line].insert_str(byte_idx, part);
                self.cursor_col += part.chars().count();
            }
        }
        self.dirty = true;
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn insert_newline(&mut self) {
        self.push_undo_snapshot();
        self.delete_selection_internal();
        self.preferred_visual_col = None;
        self.insert_newline_internal();
        self.dirty = true;
        self.revision = self.revision.wrapping_add(1);
    }

    fn insert_newline_internal(&mut self) {
        let byte_idx = char_to_byte_idx(&self.lines[self.cursor_line], self.cursor_col);
        let tail = self.lines[self.cursor_line].split_off(byte_idx);
        self.cursor_line += 1;
        self.lines.insert(self.cursor_line, tail);
        self.cursor_col = 0;
    }

    /// Delete the active selection, or the character before the cursor (BackSpace / Ctrl+H).
    pub fn backspace(&mut self) {
        if self.has_selection() {
            self.delete_selection();
            return;
        }
        self.clear_selection();
        self.preferred_visual_col = None;
        if self.cursor_col > 0 {
            self.push_undo_snapshot();
            let line = &mut self.lines[self.cursor_line];
            let start = char_to_byte_idx(line, self.cursor_col - 1);
            let end = char_to_byte_idx(line, self.cursor_col);
            line.replace_range(start..end, "");
            self.cursor_col -= 1;
            self.dirty = true;
            self.revision = self.revision.wrapping_add(1);
        } else if self.cursor_line > 0 {
            self.push_undo_snapshot();
            let current = self.lines.remove(self.cursor_line);
            self.cursor_line -= 1;
            let prev_len = self.line_char_len(self.cursor_line);
            self.lines[self.cursor_line].push_str(&current);
            self.cursor_col = prev_len;
            self.dirty = true;
            self.revision = self.revision.wrapping_add(1);
        }
    }

    /// Delete the active selection, or the character at the cursor (Ctrl+G / Delete).
    pub fn delete_char_at_cursor(&mut self) {
        if self.has_selection() {
            self.delete_selection();
            return;
        }
        self.clear_selection();
        self.preferred_visual_col = None;
        let len = self.line_char_len(self.cursor_line);
        if self.cursor_col < len {
            self.push_undo_snapshot();
            let line = &mut self.lines[self.cursor_line];
            let start = char_to_byte_idx(line, self.cursor_col);
            let end = char_to_byte_idx(line, self.cursor_col + 1);
            line.replace_range(start..end, "");
            self.dirty = true;
            self.revision = self.revision.wrapping_add(1);
        } else if self.cursor_line + 1 < self.lines.len() {
            self.push_undo_snapshot();
            let next = self.lines.remove(self.cursor_line + 1);
            self.lines[self.cursor_line].push_str(&next);
            self.dirty = true;
            self.revision = self.revision.wrapping_add(1);
        }
    }

    /// Delete the entire current line (Ctrl+Y).
    pub fn delete_current_line(&mut self) {
        self.clear_selection();
        self.preferred_visual_col = None;
        if self.lines.len() == 1 {
            if !self.lines[0].is_empty() {
                self.push_undo_snapshot();
                self.lines[0].clear();
                self.cursor_col = 0;
                self.dirty = true;
                self.revision = self.revision.wrapping_add(1);
            }
            return;
        }

        self.push_undo_snapshot();
        self.lines.remove(self.cursor_line);
        if self.cursor_line >= self.lines.len() {
            self.cursor_line = self.lines.len() - 1;
        }
        let max_col = self.line_char_len(self.cursor_line);
        self.cursor_col = self.cursor_col.min(max_col);
        self.dirty = true;
        self.revision = self.revision.wrapping_add(1);
    }

    /// Replace a byte range within a single line (supports Undo).
    /// Moves the cursor to the end of the inserted replacement and returns `(end_line, end_col)`.
    pub fn replace_in_line(
        &mut self,
        line: usize,
        start_byte: usize,
        end_byte: usize,
        replacement: &str,
    ) -> (usize, usize) {
        if line >= self.lines.len()
            || start_byte > end_byte
            || end_byte > self.lines[line].len()
            || !self.lines[line].is_char_boundary(start_byte)
            || !self.lines[line].is_char_boundary(end_byte)
        {
            return (self.cursor_line, self.cursor_col);
        }

        self.push_undo_snapshot();
        self.clear_selection();
        self.preferred_visual_col = None;

        let normalized = replacement.replace("\r\n", "\n").replace('\r', "\n");
        let start_col = self.lines[line][..start_byte].chars().count();

        if !normalized.contains('\n') {
            self.lines[line].replace_range(start_byte..end_byte, &normalized);
            self.cursor_line = line;
            self.cursor_col = start_col + normalized.chars().count();
        } else {
            let prefix = self.lines[line][..start_byte].to_string();
            let suffix = self.lines[line][end_byte..].to_string();
            let mut parts: Vec<String> = normalized.split('\n').map(String::from).collect();
            let last_part_chars = parts.last().map(|s| s.chars().count()).unwrap_or(0);
            if let Some(first) = parts.first_mut() {
                first.insert_str(0, &prefix);
            }
            if let Some(last) = parts.last_mut() {
                last.push_str(&suffix);
            }
            let added_lines = parts.len().saturating_sub(1);
            self.lines.splice(line..=line, parts);
            self.cursor_line = line + added_lines;
            self.cursor_col = last_part_chars;
        }

        self.dirty = true;
        self.revision = self.revision.wrapping_add(1);
        (self.cursor_line, self.cursor_col)
    }

    /// Replace all non-overlapping `(line, start_byte, end_byte)` ranges (sorted in ascending order)
    /// in a single atomic Undo step. Returns the number of replaced occurrences.
    pub fn replace_all_matches(
        &mut self,
        matches: &[(usize, usize, usize)],
        replacement: &str,
    ) -> usize {
        if matches.is_empty() {
            return 0;
        }

        self.push_undo_snapshot();
        self.clear_selection();
        self.preferred_visual_col = None;

        let normalized = replacement.replace("\r\n", "\n").replace('\r', "\n");
        let has_newline = normalized.contains('\n');
        let mut new_lines: Vec<String> = Vec::with_capacity(self.lines.len());
        let mut replaced_count = 0usize;
        let mut mi = 0usize;

        for (line_idx, orig_line) in self.lines.iter().enumerate() {
            if mi >= matches.len() || matches[mi].0 != line_idx {
                new_lines.push(orig_line.clone());
                continue;
            }

            let mut rebuilt = String::with_capacity(orig_line.len());
            let mut last_byte = 0usize;
            while mi < matches.len() && matches[mi].0 == line_idx {
                let (_, start_byte, end_byte) = matches[mi];
                if start_byte >= last_byte
                    && start_byte <= end_byte
                    && end_byte <= orig_line.len()
                    && orig_line.is_char_boundary(start_byte)
                    && orig_line.is_char_boundary(end_byte)
                {
                    rebuilt.push_str(&orig_line[last_byte..start_byte]);
                    rebuilt.push_str(&normalized);
                    last_byte = end_byte;
                    replaced_count += 1;
                }
                mi += 1;
            }
            rebuilt.push_str(&orig_line[last_byte..]);

            if has_newline {
                for seg in rebuilt.split('\n') {
                    new_lines.push(seg.to_string());
                }
            } else {
                new_lines.push(rebuilt);
            }
        }

        if replaced_count == 0 {
            self.undo_stack.pop();
            return 0;
        }

        if new_lines.is_empty() {
            new_lines.push(String::new());
        }
        self.lines = new_lines;
        let max_line = self.lines.len().saturating_sub(1);
        self.cursor_line = self.cursor_line.min(max_line);
        let max_col = self.line_char_len(self.cursor_line);
        self.cursor_col = self.cursor_col.min(max_col);
        self.dirty = true;
        self.revision = self.revision.wrapping_add(1);
        replaced_count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_diamond_movement_and_editing() {
        let mut buf = TextBuffer::new();
        buf.insert_text("こんにちは世界\nabc def");
        assert_eq!(buf.lines, vec!["こんにちは世界", "abc def"]);
        assert_eq!((buf.cursor_line, buf.cursor_col), (1, 7));

        buf.move_line_start();
        assert_eq!(buf.cursor_col, 0);

        buf.move_word_right();
        assert_eq!(buf.cursor_col, 4); // lands on 'd'

        buf.move_word_left();
        assert_eq!(buf.cursor_col, 0);

        buf.move_up();
        assert_eq!(buf.cursor_line, 0);
        assert_eq!(buf.cursor_col, 0);

        buf.move_line_end();
        assert_eq!(buf.cursor_col, 7);

        buf.backspace();
        assert_eq!(buf.lines[0], "こんにちは世");

        buf.move_line_start();
        buf.delete_char_at_cursor();
        assert_eq!(buf.lines[0], "んにちは世");

        buf.delete_current_line();
        assert_eq!(buf.lines, vec!["abc def"]);
        assert_eq!(buf.cursor_line, 0);
    }

    #[test]
    fn test_japanese_word_movement() {
        let mut buf = TextBuffer::new();
        buf.insert_text("日本語テストです hello");
        buf.move_line_start();
        buf.move_word_right();
        assert_eq!(buf.cursor_col, 3); // after 日本語
        buf.move_word_right();
        assert_eq!(buf.cursor_col, 6); // after テスト
        buf.move_word_right();
        assert_eq!(buf.cursor_col, 9); // after です + space -> hello
        buf.move_word_left();
        assert_eq!(buf.cursor_col, 6); // back to です
    }

    #[test]
    fn test_is_markdown_and_revision() {
        let mut buf = TextBuffer::new();
        assert!(!buf.is_markdown());
        assert_eq!(buf.revision, 0);

        buf.file_path = Some(PathBuf::from("README.md"));
        assert!(buf.is_markdown());

        buf.file_path = Some(PathBuf::from("/tmp/notes.MARKDOWN"));
        assert!(buf.is_markdown());

        buf.file_path = Some(PathBuf::from("main.rs"));
        assert!(!buf.is_markdown());

        buf.insert_text("# Title");
        let rev1 = buf.revision;
        assert!(rev1 > 0);
        buf.insert_newline();
        assert!(buf.revision > rev1);
    }

    #[test]
    fn test_undo_redo() {
        let mut buf = TextBuffer::new();
        assert!(!buf.can_undo());
        assert!(!buf.can_redo());

        buf.insert_text("hello");
        assert!(buf.dirty);
        assert!(buf.can_undo());
        buf.insert_text(" world");
        assert_eq!(buf.lines, vec!["hello world"]);

        assert!(buf.undo());
        assert_eq!(buf.lines, vec!["hello"]);
        assert!(buf.dirty);
        assert!(buf.can_redo());

        assert!(buf.undo());
        assert_eq!(buf.lines, vec![""]);
        assert!(!buf.dirty);
        assert!(!buf.can_undo());

        assert!(buf.redo());
        assert_eq!(buf.lines, vec!["hello"]);
        assert!(buf.dirty);

        // New edit clears redo history
        buf.insert_text("!");
        assert!(!buf.can_redo());
        assert_eq!(buf.lines, vec!["hello!"]);
    }

    #[test]
    fn test_replace_in_line_and_replace_all_with_undo() {
        let mut buf = TextBuffer::new();
        buf.insert_text("こんにちは世界\n世界は広い 世界");

        // Replace single Japanese occurrence on line 0
        let start = "こんにちは".len();
        let end = start + "世界".len();
        let (end_line, end_col) = buf.replace_in_line(0, start, end, "宇宙");
        assert_eq!((end_line, end_col), (0, 7));
        assert_eq!(buf.lines[0], "こんにちは宇宙");

        // Undo reverts single replacement
        assert!(buf.undo());
        assert_eq!(buf.lines[0], "こんにちは世界");

        // Replace all 3 occurrences in one atomic undo step
        let s1 = "こんにちは".len();
        let e1 = s1 + "世界".len();
        let s2 = 0;
        let e2 = "世界".len();
        let s3 = "世界は広い ".len();
        let e3 = s3 + "世界".len();
        let count = buf.replace_all_matches(&[(0, s1, e1), (1, s2, e2), (1, s3, e3)], "地球");
        assert_eq!(count, 3);
        assert_eq!(buf.lines, vec!["こんにちは地球", "地球は広い 地球"]);

        // Single undo reverts all 3 replacements atomically
        assert!(buf.undo());
        assert_eq!(buf.lines, vec!["こんにちは世界", "世界は広い 世界"]);
    }

    #[test]
    fn test_wrap_line_segments_and_wrapped_cursor_navigation() {
        // 1. ASCII wrapping at 10 cols
        let segs = wrap_line_segments("0123456789abcdefghijXY", 10);
        assert_eq!(segs.len(), 3);
        assert_eq!((segs[0].start_char, segs[0].end_char), (0, 10));
        assert_eq!((segs[1].start_char, segs[1].end_char), (10, 20));
        assert_eq!((segs[2].start_char, segs[2].end_char), (20, 22));
        assert_eq!(locate_cursor_in_wrapped_line(&segs, 0), (0, 0));
        assert_eq!(locate_cursor_in_wrapped_line(&segs, 10), (1, 0));
        assert_eq!(locate_cursor_in_wrapped_line(&segs, 22), (2, 2));

        // 2. Full-width Japanese chars (width 2 each) never split mid-char at odd width (9 cols -> 4 chars = 8 cols)
        let ja_line = "あいうえおかき";
        let ja_segs = wrap_line_segments(ja_line, 9);
        assert_eq!(ja_segs.len(), 2);
        assert_eq!(&ja_line[ja_segs[0].start_byte..ja_segs[0].end_byte], "あいうえ");
        assert_eq!(&ja_line[ja_segs[1].start_byte..ja_segs[1].end_byte], "おかき");

        // 3. Wrapped vertical movement (Ctrl+E / Ctrl+X) traverses visual rows first, then logical lines
        let mut buf = TextBuffer::new();
        buf.lines = vec!["0123456789abcdefghijXY".to_string(), "next".to_string()];
        buf.set_cursor(0, 3); // seg 0, col 3

        buf.move_down_wrapped(10);
        assert_eq!((buf.cursor_line, buf.cursor_col), (0, 13)); // seg 1, col 3

        buf.move_down_wrapped(10);
        assert_eq!((buf.cursor_line, buf.cursor_col), (0, 22)); // seg 2 ("XY") clamped to end

        buf.move_down_wrapped(10);
        assert_eq!((buf.cursor_line, buf.cursor_col), (1, 3)); // next logical line, preferred col 3 restored!

        buf.move_up_wrapped(10);
        assert_eq!((buf.cursor_line, buf.cursor_col), (0, 22)); // back to last seg of line 0

        buf.move_up_wrapped(10);
        assert_eq!((buf.cursor_line, buf.cursor_col), (0, 13)); // back to seg 1, col 3

        // 4. Wrapped Home / End: first press targets visual row start/end, second press targets logical line start/end
        buf.set_cursor(0, 14); // middle of seg 1 (10..20)
        buf.move_line_start_wrapped(10);
        assert_eq!(buf.cursor_col, 10);
        buf.move_line_start_wrapped(10);
        assert_eq!(buf.cursor_col, 0);

        buf.set_cursor(0, 14);
        buf.move_line_end_wrapped(10);
        assert_eq!(buf.cursor_col, 19); // visual end of non-last seg (stays on seg 1)
        buf.move_line_end_wrapped(10);
        assert_eq!(buf.cursor_col, 22); // logical line end
    }

    #[test]
    fn test_selection_extract_word_select_and_single_undo_edits() {
        let mut buf = TextBuffer::new();
        buf.insert_text("Hello 日本語テスト world\nSecond line\nThird line");

        // 1. Word selection (ASCII & Japanese CJK / Katakana)
        buf.select_word_at(0, 7); // inside "日本語"
        assert_eq!(buf.selected_text().as_deref(), Some("日本語"));
        assert_eq!(buf.selection_range(), Some(((0, 6), (0, 9))));

        buf.select_word_at(0, 10); // inside "テスト"
        assert_eq!(buf.selected_text().as_deref(), Some("テスト"));

        // 2. Replace selection with insert_text -> single Undo restores exact original text
        buf.insert_text("エディタ");
        assert!(!buf.has_selection());
        assert_eq!(buf.lines[0], "Hello 日本語エディタ world");
        assert!(buf.undo());
        assert_eq!(buf.lines[0], "Hello 日本語テスト world");
        assert!(!buf.has_selection());

        // 3. Multi-line backward selection + Backspace -> single Undo restores all lines
        buf.set_cursor(2, 5); // "Third"
        buf.begin_selection();
        buf.set_cursor(0, 13); // before "world"
        assert_eq!(
            buf.selected_text().as_deref(),
            Some("world\nSecond line\nThird")
        );
        buf.backspace();
        assert_eq!(buf.lines, vec!["Hello 日本語テスト  line".to_string()]);
        assert_eq!((buf.cursor_line, buf.cursor_col), (0, 13));
        assert!(buf.undo());
        assert_eq!(
            buf.lines,
            vec![
                "Hello 日本語テスト world".to_string(),
                "Second line".to_string(),
                "Third line".to_string()
            ]
        );

        // 4. Delete key on selection + Redo/Undo
        buf.set_cursor(1, 0);
        buf.begin_selection();
        buf.set_cursor(1, 6);
        assert_eq!(buf.selected_text().as_deref(), Some("Second"));
        buf.delete_char_at_cursor();
        assert_eq!(buf.lines[1], " line");
        assert!(buf.undo());
        assert_eq!(buf.lines[1], "Second line");

        // 5. Select All + insert_text replaces entire document in single Undo
        buf.select_all();
        assert_eq!(
            buf.selected_text().as_deref(),
            Some("Hello 日本語テスト world\nSecond line\nThird line")
        );
        buf.insert_text("REPLACED");
        assert_eq!(buf.lines, vec!["REPLACED".to_string()]);
        assert!(buf.undo());
        assert_eq!(buf.lines.len(), 3);
        assert_eq!(buf.lines[2], "Third line");
    }

    #[test]
    fn test_rectangular_selection_mixed_width_quote_strip_and_single_undo() {
        // Verify visual_col_range_to_byte_span across full-width, half-width, short & empty lines
        assert_eq!(visual_col_range_to_byte_span("> 日本語", 0, 2), Some((0, 2)));
        assert_eq!(
            visual_col_range_to_byte_span("あいう", 2, 6),
            Some(("あ".len(), "あいう".len()))
        );
        assert_eq!(visual_col_range_to_byte_span("", 0, 2), None);
        assert_eq!(visual_col_range_to_byte_span(">", 0, 2), Some((0, 1)));
        assert_eq!(visual_col_range_to_byte_span(">", 2, 4), None);

        let original = vec![
            "> 日本語の引用行1".to_string(),
            "> ASCII quote line 2".to_string(),
            "".to_string(),
            ">".to_string(),
            "> 混在テストABC".to_string(),
        ];
        let mut buf = TextBuffer::new();
        buf.lines = original.clone();
        buf.set_cursor(0, 0);

        // Select column 0..2 across all 5 lines using rect arrow movement
        buf.move_rect_right();
        buf.move_rect_right();
        for _ in 0..4 {
            buf.move_rect_down();
        }
        assert!(buf.rect_selection);
        assert!(buf.has_selection());
        assert_eq!(buf.rect_selection_bounds(), Some((0, 4, 0, 2)));
        assert_eq!(buf.selection_range(), None);
        assert_eq!(buf.selected_text().as_deref(), Some("> \n> \n\n>\n> "));

        // Bulk delete with BackSpace (single Undo)
        buf.backspace();
        assert!(!buf.rect_selection);
        assert!(!buf.has_selection());
        assert_eq!(
            buf.lines,
            vec![
                "日本語の引用行1".to_string(),
                "ASCII quote line 2".to_string(),
                "".to_string(),
                "".to_string(),
                "混在テストABC".to_string(),
            ]
        );

        // Single Undo restores all 5 original lines
        assert!(buf.undo());
        assert_eq!(buf.lines, original);

        // Middle column selection [2..6) across full-width ("日本" = 4 cols) & half-width ("ASCI" = 4 cols)
        buf.begin_rect_selection_at(0, 2, 2);
        buf.update_rect_selection_cursor(2, 0, 6);
        assert_eq!(buf.rect_selection_bounds(), Some((0, 2, 2, 6)));
        assert_eq!(buf.selected_text().as_deref(), Some("日本\nASCI\n"));

        // Bulk delete with Delete key (single Undo)
        buf.delete_char_at_cursor();
        assert_eq!(buf.lines[0], "> 語の引用行1");
        assert_eq!(buf.lines[1], "> I quote line 2");
        assert_eq!(buf.lines[2], "");
        assert!(buf.undo());
        assert_eq!(buf.lines, original);
    }

    #[test]
    fn test_east_asian_ambiguous_width_and_mixed_overwrite_alignment() {
        use crate::macro_engine::bridge::BufferMacroState;

        // 1. East Asian Ambiguous characters (blocks, stars, box-drawing) must have width 2
        for ch in [
            '□', '■', '☆', '★', '━', '┃', '┏', '┓', '┗', '┛', '─', '│', '┌', '┐', '└', '┘',
        ] {
            assert_eq!(
                char_display_width(ch),
                2,
                "East Asian Ambiguous char '{}' (U+{:04X}) must have CJK display width 2",
                ch,
                ch as u32
            );
        }
        // Standard half-width, tab, and CJK full-width checks
        assert_eq!(char_display_width(' '), 1);
        assert_eq!(char_display_width('A'), 1);
        assert_eq!(char_display_width('\t'), 4);
        assert_eq!(char_display_width('あ'), 2);
        assert_eq!(char_display_width('漢'), 2);

        // 2. Mixed full-width / East Asian Ambiguous / half-width line column positions
        //    "  ┃■□  ┃" => cols: ' '(0), ' '(1), '┃'(2..4), '■'(4..6), '□'(6..8), ' '(8), ' '(9), '┃'(10..12)
        let mut buf = TextBuffer::new();
        buf.lines = vec!["  ┃■□  ┃".to_string()];
        let expected_vcols = [0usize, 1, 2, 4, 6, 8, 9, 10, 12];
        for (char_idx, &expected_vcol) in expected_vcols.iter().enumerate() {
            assert_eq!(
                buf.visual_col_at(0, char_idx),
                expected_vcol,
                "visual_col_at mismatch at char_idx {}",
                char_idx
            );
        }

        // 3. Overwrite mode (mi = 1) must preserve exact display-column alignment across mixed widths
        let mut macro_state = BufferMacroState {
            insert_mode: 1,
            ..BufferMacroState::default()
        };

        // 3a. Overwrite full-width '■' at vcol 4 with two half-width spaces "  "
        macro_state.locate_x(&mut buf, 4);
        assert_eq!(buf.visual_col_at(0, buf.cursor_col), 4);
        macro_state.output_str(&mut buf, "  ");
        assert_eq!(buf.lines[0], "  ┃  □  ┃");
        // Right border '┃' must remain at vcol 10, total width 12
        let right_border_idx = buf.lines[0].chars().count() - 1;
        assert_eq!(buf.visual_col_at(0, right_border_idx), 10);
        assert_eq!(buf.visual_col_at(0, right_border_idx + 1), 12);

        // 3b. Overwrite the two half-width spaces at vcol 4 back with '■' (width 2)
        macro_state.locate_x(&mut buf, 4);
        macro_state.output_char(&mut buf, '■');
        assert_eq!(buf.lines[0], "  ┃■□  ┃");
        let right_border_idx = buf.lines[0].chars().count() - 1;
        assert_eq!(buf.visual_col_at(0, right_border_idx), 10);
        assert_eq!(buf.visual_col_at(0, right_border_idx + 1), 12);

        // 3c. Overwrite full-width '■' at vcol 4 with a single half-width 'A' (pads trailing space)
        macro_state.locate_x(&mut buf, 4);
        macro_state.output_char(&mut buf, 'A');
        assert_eq!(buf.lines[0], "  ┃A □  ┃");
        assert_eq!(buf.visual_col_at(0, buf.cursor_col), 5);
        let right_border_idx = buf.lines[0].chars().count() - 1;
        assert_eq!(buf.visual_col_at(0, right_border_idx), 10);
        assert_eq!(buf.visual_col_at(0, right_border_idx + 1), 12);
    }

    #[test]
    fn test_shift_jis_and_utf8_file_load_edit_save_roundtrip() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "lz_editor_encoding_test_{}",
            std::process::id()
        ));
        let _ = fs::create_dir_all(&tmp_dir);

        // 1. Shift_JIS (CP932) .def file load -> edit -> save roundtrip
        let sjis_path = tmp_dir.join("sample_sjis.def");
        let original_text = "* C コマンド\r\n70 [ESC]O @O :O ファイルのオープン\r\n* F\r\n\"ﾌｧｲﾙ\"\r\n";
        let (sjis_bytes, _, had_errors) = encoding_rs::SHIFT_JIS.encode(original_text);
        assert!(!had_errors);
        fs::write(&sjis_path, &*sjis_bytes).expect("write sjis sample");

        let mut buf = TextBuffer::from_file(&sjis_path).expect("load sjis file");
        assert_eq!(buf.encoding, "Shift_JIS");
        assert_eq!(buf.line_ending, "\r\n");
        assert_eq!(buf.lines[0], "* C コマンド");
        assert_eq!(buf.lines[1], "70 [ESC]O @O :O ファイルのオープン");
        assert_eq!(buf.lines[3], "\"ﾌｧｲﾙ\"");

        // Edit and save back: must remain Shift_JIS (CP932) with CRLF
        buf.lines[1].push_str("（編集済み）");
        buf.save_to_path(&sjis_path).expect("save sjis file");

        let saved_raw = fs::read(&sjis_path).expect("read saved sjis bytes");
        assert!(
            std::str::from_utf8(&saved_raw).is_err(),
            "Shift_JIS buffer must be saved as Shift_JIS, not UTF-8"
        );
        let (decoded_check, _, decode_err) = encoding_rs::SHIFT_JIS.decode(&saved_raw);
        assert!(!decode_err);
        assert!(decoded_check.contains("70 [ESC]O @O :O ファイルのオープン（編集済み）\r\n"));

        let reloaded = TextBuffer::from_file(&sjis_path).expect("reload sjis file");
        assert_eq!(reloaded.encoding, "Shift_JIS");
        assert_eq!(reloaded.line_ending, "\r\n");
        assert_eq!(
            reloaded.lines[1],
            "70 [ESC]O @O :O ファイルのオープン（編集済み）"
        );

        // 2. UTF-8 file load -> edit -> save roundtrip
        let utf8_path = tmp_dir.join("sample_utf8.txt");
        fs::write(&utf8_path, "日本語UTF-8テスト\n2行目\n").expect("write utf8 sample");
        let mut ubuf = TextBuffer::from_file(&utf8_path).expect("load utf8 file");
        assert_eq!(ubuf.encoding, "UTF-8");
        assert_eq!(ubuf.line_ending, "\n");
        ubuf.lines[0].push('★');
        ubuf.save_to_path(&utf8_path).expect("save utf8 file");
        let saved_utf8 = fs::read_to_string(&utf8_path).expect("saved file must be valid UTF-8");
        assert_eq!(saved_utf8, "日本語UTF-8テスト★\n2行目\n");

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_open_real_vz_def_cp932_as_normal_buffer() {
        let vz_def = Path::new("/home/tamane/projects/vzeditor/VZ157/VZ.DEF");
        if !vz_def.exists() {
            return;
        }
        let buf = TextBuffer::from_file(vz_def).expect("open real CP932 VZ.DEF as normal buffer");
        assert_eq!(buf.encoding, "Shift_JIS");
        assert_eq!(buf.line_ending, "\r\n");

        let joined = buf.lines.join("\n");
        assert!(
            !joined.contains('\u{FFFD}'),
            "CP932 VZ.DEF must decode without replacement characters"
        );
        assert!(joined.contains("70\t[ESC]O\t@O\t:O ファイルのオープン"));
        assert!(joined.contains("\"ﾌｧｲﾙ\""));
        assert!(joined.contains("分割モード切替え"));
    }
}
