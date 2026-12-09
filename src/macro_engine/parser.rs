//! Character encoding auto-detection, `.DEF` section extraction, and recursive-descent parser
//! for VZ-compatible macros (`* M`) and pop-up menus (`* P`).

use crate::macro_engine::ast::{
    AssignOp, AssignTarget, BinaryOp, CommandKeyDef, DefFile, DefOption, DefOptionValue, Expr,
    FunctionKeyLabels, MacroDef, MacroKind, PopupItemAction, PopupMenu, PopupMenuItem, Stmt,
    UnaryOp,
};
use crate::macro_engine::token::{LexError, Lexer, Span, Token, TokenKind};
use std::fmt;
use std::fs;
use std::path::Path;

/// Error returned during `.DEF` decoding, lexing, or recursive-descent parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
    pub line: usize,
    pub col: usize,
}

impl ParseError {
    pub fn new(message: impl Into<String>, line: usize, col: usize) -> Self {
        Self {
            message: message.into(),
            line,
            col,
        }
    }

    pub fn from_span(message: impl Into<String>, span: Span) -> Self {
        Self {
            message: message.into(),
            line: span.line,
            col: span.col,
        }
    }
}

impl From<LexError> for ParseError {
    fn from(err: LexError) -> Self {
        Self {
            message: err.message,
            line: err.span.line,
            col: err.span.col,
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "parse error at line {}, col {}: {}",
            self.line, self.col, self.message
        )
    }
}

impl std::error::Error for ParseError {}

/// Map PC-9801 2-byte box-drawing characters (NEC 98罫線, Shift-JIS lead byte `0x86`)
/// to their corresponding Unicode Box Drawing code points.
///
/// Standard Windows-31J (CP932) does not define lead byte `0x86`, whereas original PC-98 `.DEF`
/// files such as `GAME.DEF`, `KEISEN.DEF`, `CVTKEI.DEF`, and `VZ.DEF` use `0x86A2..0x86ED` inside
/// single-character literals (`'┏'`, `'━'`, etc.) and string tables.
fn map_pc98_box_drawing(lead: u8, trail: u8) -> Option<char> {
    if lead != 0x86 {
        return None;
    }
    let ch = match trail {
        0xA2 => '\u{2500}', // ─
        0xA3 => '\u{2501}', // ━
        0xA4 => '\u{2502}', // │
        0xA5 => '\u{2503}', // ┃
        0xAA => '\u{2571}', // ╱
        0xAB => '\u{2572}', // ╲
        0xAC => '\u{2573}', // ╳
        0xAE => '\u{250C}', // ┌
        0xAF | 0xB0 => '\u{256D}', // ╭
        0xB1 => '\u{250F}', // ┏
        0xB2 => '\u{2510}', // ┐
        0xB3 | 0xB4 => '\u{256E}', // ╮
        0xB5 => '\u{2513}', // ┓
        0xB6 => '\u{2514}', // └
        0xB7 | 0xB8 => '\u{2570}', // ╰
        0xB9 => '\u{2517}', // ┗
        0xBA => '\u{2518}', // ┘
        0xBB | 0xBC => '\u{256F}', // ╯
        0xBD => '\u{251B}', // ┛
        0xBE => '\u{251C}', // ├
        0xBF => '\u{251D}', // ┝
        0xC2 => '\u{2520}', // ┠
        0xC5 => '\u{2523}', // ┣
        0xC6 => '\u{2524}', // ┤
        0xC7 => '\u{2525}', // ┥
        0xCA => '\u{2528}', // ┨
        0xCD => '\u{252B}', // ┫
        0xCE => '\u{252C}', // ┬
        0xD1 => '\u{252F}', // ┯
        0xD2 => '\u{2530}', // ┰
        0xD5 => '\u{2533}', // ┳
        0xD6 => '\u{2534}', // ┴
        0xD9 => '\u{2537}', // ┷
        0xDA => '\u{2538}', // ┸
        0xDD => '\u{253B}', // ┻
        0xDE => '\u{253C}', // ┼
        0xE1 => '\u{253F}', // ┿
        0xE4 => '\u{2542}', // ╂
        0xED => '\u{254B}', // ╋
        _ => return None,
    };
    Some(ch)
}

#[inline]
fn is_sjis_lead(b: u8) -> bool {
    (0x81..=0x9F).contains(&b) || (0xE0..=0xFC).contains(&b)
}

#[inline]
fn is_sjis_trail(b: u8) -> bool {
    (0x40..=0x7E).contains(&b) || (0x80..=0xFC).contains(&b)
}

/// Decode raw `.DEF` file bytes into a UTF-8 `String`, automatically detecting UTF-8 vs
/// Shift-JIS (CP932 + PC-9801 98罫線 extension) and stripping MS-DOS `0x1A` (SUB / EOF) markers.
pub fn decode_def_bytes(raw: &[u8]) -> String {
    // Strip UTF-8 BOM if present
    let bytes = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(raw);

    // Strip MS-DOS Ctrl-Z (0x1A) EOF marker and anything trailing it.
    // 0x1A is an ASCII control byte and cannot appear as a UTF-8 continuation byte or Shift-JIS trail byte.
    let bytes = match bytes.iter().position(|&b| b == 0x1A) {
        Some(idx) => &bytes[..idx],
        None => bytes,
    };

    // Fast path: valid UTF-8
    if let Ok(utf8_str) = std::str::from_utf8(bytes) {
        return utf8_str.to_string();
    }

    // Fallback: Shift-JIS (CP932 via encoding_rs + PC-9801 0x86xx box-drawing support).
    // Processing 2-byte pairs atomically also prevents unmapped 2-byte vendor codes from leaking
    // their second byte into ASCII syntax or splitting a single `'c'` literal into two characters.
    let mut out = String::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i];
        if is_sjis_lead(b0) && i + 1 < bytes.len() && is_sjis_trail(bytes[i + 1]) {
            let b1 = bytes[i + 1];
            if let Some(ch) = map_pc98_box_drawing(b0, b1) {
                out.push(ch);
            } else {
                let (cow, had_errors) =
                    encoding_rs::SHIFT_JIS.decode_without_bom_handling(&bytes[i..i + 2]);
                if had_errors {
                    out.push('\u{FFFD}');
                } else {
                    out.push_str(&cow);
                }
            }
            i += 2;
        } else if b0 < 0x80 {
            out.push(b0 as char);
            i += 1;
        } else {
            let (cow, _) = encoding_rs::SHIFT_JIS.decode_without_bom_handling(&bytes[i..i + 1]);
            out.push_str(&cow);
            i += 1;
        }
    }
    out
}

/// Read a `.DEF` file from disk (auto-detecting UTF-8 / Shift-JIS CP932) and parse its sections.
pub fn parse_def_file(path: impl AsRef<Path>) -> Result<DefFile, ParseError> {
    let bytes = fs::read(path.as_ref())
        .map_err(|e| ParseError::new(format!("failed to read DEF file: {e}"), 1, 1))?;
    parse_def_bytes(&bytes)
}

/// Decode raw `.DEF` bytes (auto-detecting UTF-8 / Shift-JIS CP932) and parse its sections.
pub fn parse_def_bytes(bytes: &[u8]) -> Result<DefFile, ParseError> {
    let decoded = decode_def_bytes(bytes);
    parse_def_str(&decoded)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DefSectionKind {
    Preamble,
    CommandKey,
    FunctionKey,
    Macro,
    PopupMenu,
    Option,
    Other,
    EndOfFile,
}

/// Classify a section header line starting with `*`.
fn classify_section_header(after_star: &str) -> DefSectionKind {
    let trimmed = after_star.trim_start_matches([' ', '\t']);
    if trimmed.is_empty() || trimmed.starts_with(';') {
        return DefSectionKind::EndOfFile;
    }
    match trimmed.chars().next() {
        Some('C' | 'c') => DefSectionKind::CommandKey,
        Some('F' | 'f') => DefSectionKind::FunctionKey,
        Some('M' | 'm') => DefSectionKind::Macro,
        Some('P' | 'p') => DefSectionKind::PopupMenu,
        Some('O' | 'o') => DefSectionKind::Option,
        _ => DefSectionKind::Other,
    }
}

/// Check whether an indented line (in synthetic raw-string tests) is a `.DEF` section directive.
fn classify_indented_section_header(line: &str) -> Option<DefSectionKind> {
    let trimmed = line.trim_start_matches([' ', '\t']);
    let after_star = trimmed.strip_prefix('*')?;
    let rest = after_star.trim_start_matches([' ', '\t']);
    if rest.is_empty() || rest.starts_with(';') {
        return Some(DefSectionKind::EndOfFile);
    }
    // Only recognize explicit section headers when indented so `* 2` multiplication is never mistaken.
    let upper = rest.to_ascii_uppercase();
    if upper.starts_with("MACRO")
        || rest.starts_with("M ")
        || rest.starts_with("M\t")
        || rest == "M"
    {
        Some(DefSectionKind::Macro)
    } else if upper.starts_with("POP UP")
        || rest.starts_with("P ")
        || rest.starts_with("P\t")
        || rest == "P"
    {
        Some(DefSectionKind::PopupMenu)
    } else if upper.starts_with("COMMAND")
        || rest.starts_with("C ")
        || rest.starts_with("C\t")
        || rest == "C"
    {
        Some(DefSectionKind::CommandKey)
    } else if upper.starts_with("FUNCTION")
        || rest.starts_with("F ")
        || rest.starts_with("F\t")
        || rest == "F"
    {
        Some(DefSectionKind::FunctionKey)
    } else if upper.starts_with("OPTION")
        || rest.starts_with("O ")
        || rest.starts_with("O\t")
        || rest == "O"
    {
        Some(DefSectionKind::Option)
    } else if upper.starts_with("SYSTEM")
        || upper.starts_with("ALIAS")
        || upper.starts_with("HISTORY")
        || upper.starts_with("ELSE")
        || upper.starts_with("TEXT")
        || matches!(
            rest.as_bytes(),
            [b'S' | b'A' | b'H' | b'E' | b'T', b' ' | b'\t', ..]
                | [b'S' | b'A' | b'H' | b'E' | b'T']
        )
    {
        Some(DefSectionKind::Other)
    } else {
        None
    }
}

/// Check whether `line` ends inside an open `"..."$` multi-line string continuation.
fn update_string_continuation_state(line: &str, in_str: bool) -> bool {
    let mut inside = in_str;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if inside {
            if c == '"' {
                inside = false;
            } else if c == '$' {
                match chars.peek() {
                    Some('"') | Some('$') => {
                        chars.next();
                    }
                    None => {
                        // `$` at very end of line inside string => continues onto next line!
                        return true;
                    }
                    _ => {}
                }
            }
        } else if c == ';' {
            break;
        } else if c == '\'' {
            // Skip char literal so `'"'` doesn't toggle string state
            if let Some(first) = chars.next() {
                if first == '$' && chars.peek() == Some(&'\'') {
                    chars.next();
                }
                if chars.peek() == Some(&'\'') {
                    chars.next();
                }
            }
        } else if c == '"' {
            inside = true;
        }
    }
    false
}

/// Split source text into `(1_based_line_number, line_without_crlf)` slices.
fn split_numbered_lines(input: &str) -> Vec<(usize, &str)> {
    input
        .split('\n')
        .enumerate()
        .map(|(idx, raw)| {
            let clean = raw.strip_suffix('\r').unwrap_or(raw);
            (idx + 1, clean)
        })
        .collect()
}

/// Parse a complete `.DEF` text document, extracting all `* M` (`* Macro`, `* Macro key`)
/// and `* P` (`* Pop up menu`) sections into a [`DefFile`].
pub fn parse_def_str(input: &str) -> Result<DefFile, ParseError> {
    let lines = split_numbered_lines(input);
    let mut def_file = DefFile::default();
    let mut current_kind = DefSectionKind::Preamble;
    let mut current_scope_id: u32 = 0;
    let mut section_lines: Vec<(usize, &str)> = Vec::new();
    let mut in_str_cont = false;

    let flush_section = |kind: DefSectionKind,
                         scope_id: u32,
                         buf: &mut Vec<(usize, &str)>,
                         out: &mut DefFile|
     -> Result<(), ParseError> {
        if !buf.is_empty() {
            match kind {
                DefSectionKind::CommandKey => {
                    let mut parsed = parse_command_key_lines(buf);
                    out.command_keys.append(&mut parsed);
                }
                DefSectionKind::FunctionKey => {
                    if let Some(fkeys) = parse_function_key_lines(buf) {
                        out.function_keys = Some(fkeys);
                    }
                }
                DefSectionKind::Macro => {
                    let mut parsed = parse_macro_lines(buf)?;
                    for m in &mut parsed {
                        m.scope_id = scope_id;
                    }
                    out.macros.append(&mut parsed);
                }
                DefSectionKind::PopupMenu => {
                    let mut parsed = parse_popup_menu_lines(buf)?;
                    for menu in &mut parsed {
                        menu.scope_id = scope_id;
                    }
                    out.menus.append(&mut parsed);
                }
                DefSectionKind::Option => {
                    let mut parsed = parse_option_lines(buf);
                    out.options.append(&mut parsed);
                }
                _ => {}
            }
            buf.clear();
        }
        Ok(())
    };

    for (line_no, line) in lines {
        if !in_str_cont {
            let detected = if let Some(after_star) = line.strip_prefix('*') {
                Some(classify_section_header(after_star))
            } else {
                classify_indented_section_header(line)
            };

            if let Some(next_kind) = detected {
                flush_section(current_kind, current_scope_id, &mut section_lines, &mut def_file)?;
                if next_kind == DefSectionKind::EndOfFile {
                    current_kind = DefSectionKind::EndOfFile;
                    break;
                }
                if next_kind == DefSectionKind::Macro {
                    current_scope_id += 1;
                }
                current_kind = next_kind;
                continue;
            }
        }

        if matches!(
            current_kind,
            DefSectionKind::CommandKey
                | DefSectionKind::FunctionKey
                | DefSectionKind::Macro
                | DefSectionKind::PopupMenu
                | DefSectionKind::Option
        ) {
            if matches!(current_kind, DefSectionKind::Macro | DefSectionKind::PopupMenu) {
                in_str_cont = update_string_continuation_state(line, in_str_cont);
            }
            section_lines.push((line_no, line));
        }
    }

    if current_kind != DefSectionKind::EndOfFile {
        flush_section(current_kind, current_scope_id, &mut section_lines, &mut def_file)?;
    }

    Ok(def_file)
}

/// Parse `* C` (`* Command key`) lines into [`CommandKeyDef`] entries.
fn parse_command_key_lines(lines: &[(usize, &str)]) -> Vec<CommandKeyDef> {
    let mut out = Vec::new();
    for &(_, raw_line) in lines {
        let trimmed = raw_line.trim_start_matches([' ', '\t']);
        if trimmed.is_empty() || trimmed.starts_with(';') {
            continue;
        }
        // First token must be command number 0..=99
        let digit_end = trimmed
            .bytes()
            .take_while(|b| b.is_ascii_digit())
            .count();
        if digit_end == 0 {
            continue;
        }
        let Ok(cmd_num) = trimmed[..digit_end].parse::<u8>() else {
            continue;
        };
        let rest = &trimmed[digit_end..];
        if !rest.is_empty() && !rest.starts_with([' ', '\t', ':']) {
            continue;
        }

        // Split into keys (before `:`) and optional label (after `:`), stopping at `;` comments.
        let (keys_part, label) = if let Some(colon_pos) = find_uncommented_colon(rest) {
            let before = strip_line_comment(&rest[..colon_pos]);
            let after = strip_line_comment(&rest[colon_pos + 1..]).trim();
            let lbl = if after.is_empty() {
                None
            } else {
                Some(after.to_string())
            };
            (before, lbl)
        } else {
            (strip_line_comment(rest), None)
        };

        let keys: Vec<String> = keys_part
            .split_whitespace()
            .map(str::to_string)
            .collect();

        out.push(CommandKeyDef {
            cmd_num,
            keys,
            label,
        });
    }
    out
}

fn find_uncommented_colon(s: &str) -> Option<usize> {
    for (idx, ch) in s.char_indices() {
        match ch {
            ';' => return None,
            ':' => return Some(idx),
            _ => {}
        }
    }
    None
}

fn strip_line_comment(s: &str) -> &str {
    match s.find(';') {
        Some(pos) => &s[..pos],
        None => s,
    }
}

/// Parse `* F` (`* Function key`) lines into [`FunctionKeyLabels`] (normal row 1, shifted row 2).
fn parse_function_key_lines(lines: &[(usize, &str)]) -> Option<FunctionKeyLabels> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for &(_, raw_line) in lines {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') {
            continue;
        }
        let mut labels = Vec::new();
        let mut chars = trimmed.chars().peekable();
        while let Some(c) = chars.next() {
            if c == ';' {
                break;
            }
            if c == '"' {
                let mut s = String::new();
                while let Some(sc) = chars.next() {
                    if sc == '"' {
                        break;
                    } else if sc == '$' {
                        if let Some(&next) = chars.peek() {
                            if next == '"' || next == '$' {
                                s.push(chars.next().unwrap());
                                continue;
                            }
                        }
                        s.push(sc);
                    } else {
                        s.push(sc);
                    }
                }
                labels.push(s);
            }
        }
        if !labels.is_empty() {
            rows.push(labels);
        }
    }

    if rows.is_empty() {
        return None;
    }
    let normal = rows.first().cloned().unwrap_or_default();
    let shifted = rows.get(1).cloned().unwrap_or_default();
    Some(FunctionKeyLabels { normal, shifted })
}

/// Parse `* O` (`* Option`) lines into [`DefOption`] entries (e.g. `Dl-`, `Dc+`, `Ta8`, `WD80`, `EM`).
fn parse_option_lines(lines: &[(usize, &str)]) -> Vec<DefOption> {
    let mut out = Vec::new();
    for &(_, raw_line) in lines {
        let code = strip_line_comment(raw_line).trim();
        if code.is_empty() {
            continue;
        }
        for tok in code.split_whitespace() {
            let bytes = tok.as_bytes();
            if bytes.len() < 2
                || !bytes[0].is_ascii_alphabetic()
                || !bytes[1].is_ascii_alphabetic()
            {
                continue;
            }
            let name = tok[..2].to_string();
            let tail = &tok[2..];
            let value = if tail.is_empty() || tail == "+" {
                DefOptionValue::Flag(true)
            } else if tail == "-" {
                DefOptionValue::Flag(false)
            } else if let Ok(n) = tail.parse::<i16>() {
                DefOptionValue::Number(n)
            } else {
                continue;
            };
            out.push(DefOption { name, value });
        }
    }
    out
}

/// Parse the body of a `* M` (`* Macro`) section directly into a list of [`MacroDef`]s.
pub fn parse_macro_section(input: &str) -> Result<Vec<MacroDef>, ParseError> {
    let lines = split_numbered_lines(input);
    parse_macro_lines(&lines)
}

/// Parse a standalone sequence of VZ macro statements/expressions (e.g. for unit tests or `&e`).
pub fn parse_macro_stmts(input: &str) -> Result<Vec<Stmt>, ParseError> {
    let mut lexer = Lexer::new(input);
    let tokens = lexer.tokenize()?;
    let mut parser = MacroParser::new(input, &tokens);
    parser.parse_all_stmts()
}

/// Determine whether a line starts a new macro definition inside a `* M` section.
fn is_macro_header_line(line: &str, at_top_level: bool) -> bool {
    // Authentic VZ `.DEF` rule: a digit at column 0 always starts a new macro definition.
    if line.as_bytes().first().is_some_and(|b| b.is_ascii_digit()) {
        return true;
    }
    // Also support `:nn` (colon followed by digits, distinct from `:A` single-letter labels).
    if matches!(line.as_bytes(), [b':', d, ..] if d.is_ascii_digit()) {
        return true;
    }
    if !at_top_level {
        return false;
    }
    // Also support indented macro definitions in synthetic multiline tests (`  1:`, `  :1`, or `  80 ^K "Title"`),
    // while never confusing indented expressions like `  10 + 20,` with headers.
    let trimmed = line.trim_start_matches([' ', '\t']);
    if matches!(trimmed.as_bytes(), [b':', d, ..] if d.is_ascii_digit()) {
        return true;
    }
    if !trimmed.as_bytes().first().is_some_and(|b| b.is_ascii_digit()) {
        return false;
    }
    let digit_len = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    let rest = trimmed[digit_len..].trim_start_matches([' ', '\t']);
    if rest.starts_with(':') {
        return true;
    }
    // Check `<digits> [<key>...] "<title>"` where the prefix before `"` contains no `,` or `=` or `;`
    if let Some(q_idx) = rest.find('"') {
        let before_q = &rest[..q_idx];
        !before_q.contains([',', '=', ';', '(', ')'])
    } else {
        false
    }
}

/// Update brace/paren nesting depth across a line outside strings, char literals, and comments.
fn update_nesting_depth(line: &str, in_str_start: bool, depth: &mut i32) -> bool {
    let mut inside_str = in_str_start;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if inside_str {
            if c == '"' {
                inside_str = false;
            } else if c == '$' {
                match chars.peek() {
                    Some('"') | Some('$') => {
                        chars.next();
                    }
                    None => return true,
                    _ => {}
                }
            }
        } else {
            match c {
                ';' => break,
                '"' => inside_str = true,
                '\'' => {
                    if let Some(first) = chars.next() {
                        if first == '$' && chars.peek() == Some(&'\'') {
                            chars.next();
                        }
                        if chars.peek() == Some(&'\'') {
                            chars.next();
                        }
                    }
                }
                '#' => {
                    // Skip `#(` / `#[` / `#]` / `#{` so command chars don't alter nesting depth
                    if let Some(nc) = chars.peek().copied() {
                        if nc.is_ascii_digit() {
                            chars.next();
                            if chars.peek().is_some_and(|d| d.is_ascii_digit()) {
                                chars.next();
                            }
                        } else {
                            chars.next();
                        }
                    }
                }
                '{' | '(' => *depth += 1,
                '}' | ')' => *depth = (*depth - 1).max(0),
                _ => {}
            }
        }
    }
    false
}

fn parse_macro_lines(lines: &[(usize, &str)]) -> Result<Vec<MacroDef>, ParseError> {
    let mut entries: Vec<Vec<(usize, &str)>> = Vec::new();
    let mut current: Vec<(usize, &str)> = Vec::new();
    let mut in_str_cont = false;
    let mut depth: i32 = 0;

    for &(line_no, line) in lines {
        if !in_str_cont && is_macro_header_line(line, depth == 0) {
            if !current.is_empty() {
                entries.push(std::mem::take(&mut current));
            }
            depth = 0;
            in_str_cont = update_nesting_depth(line, false, &mut depth);
            current.push((line_no, line));
        } else if !current.is_empty() {
            in_str_cont = update_nesting_depth(line, in_str_cont, &mut depth);
            current.push((line_no, line));
        } else {
            // Before any macro header: allow blank lines and `;` comments, error on stray code
            let trimmed = line.trim_start_matches([' ', '\t', '\x0c']);
            if !trimmed.is_empty() && !trimmed.starts_with(';') {
                return Err(ParseError::new(
                    format!("expected macro definition header, found {:?}", trimmed),
                    line_no,
                    1,
                ));
            }
        }
    }
    if !current.is_empty() {
        entries.push(current);
    }

    let mut macros = Vec::with_capacity(entries.len());
    for entry in entries {
        macros.push(parse_single_macro_entry(&entry)?);
    }
    Ok(macros)
}

fn parse_single_macro_entry(entry: &[(usize, &str)]) -> Result<MacroDef, ParseError> {
    let base_line = entry[0].0;
    let mut joined = String::new();
    for (idx, &(_, line)) in entry.iter().enumerate() {
        if idx > 0 {
            joined.push('\n');
        }
        joined.push_str(line);
    }

    // Scan header: `<id>: <body>`, `:<id> <body>`, or `<id> [<key>...] "<title>" <body>`
    let bytes = joined.as_bytes();
    let mut pos = 0;
    let mut col = 1usize;

    while pos < bytes.len() && matches!(bytes[pos], b' ' | b'\t') {
        pos += 1;
        col += 1;
    }

    let leading_colon = if pos < bytes.len() && bytes[pos] == b':' {
        pos += 1;
        col += 1;
        true
    } else {
        false
    };

    let id_start = pos;
    let id_col = col;
    while pos < bytes.len() && bytes[pos].is_ascii_digit() {
        pos += 1;
        col += 1;
    }
    let id_str = &joined[id_start..pos];
    let id: u8 = id_str.parse().map_err(|_| {
        ParseError::new(
            format!("invalid macro number '{id_str}' (expected 0..=255)"),
            base_line,
            id_col,
        )
    })?;

    while pos < bytes.len() && matches!(bytes[pos], b' ' | b'\t') {
        pos += 1;
        col += 1;
    }

    let (kind, body_offset, body_line_offset, body_col) = if leading_colon {
        (MacroKind::Local, pos, 0usize, col)
    } else if pos < bytes.len() && bytes[pos] == b':' {
        pos += 1;
        col += 1;
        (MacroKind::Local, pos, 0usize, col)
    } else {
            // Collect 0..N whitespace-separated key tokens before `"<title>"`
            let mut keys = Vec::new();
            loop {
                while pos < bytes.len() && matches!(bytes[pos], b' ' | b'\t') {
                    pos += 1;
                    col += 1;
                }
                if pos >= bytes.len() || matches!(bytes[pos], b'\n' | b';') {
                    return Err(ParseError::new(
                        format!("macro {id} is missing title string or ':'"),
                        base_line,
                        col,
                    ));
                }
                if bytes[pos] == b'"' {
                    break;
                }
                let key_start = pos;
                while pos < bytes.len() && !matches!(bytes[pos], b' ' | b'\t' | b'\n' | b'"' | b';')
                {
                    let ch = joined[pos..].chars().next().unwrap();
                    pos += ch.len_utf8();
                    col += 1;
                }
                keys.push(joined[key_start..pos].to_string());
            }

            // Use `Lexer::scan_string_literal` on the remaining slice so `$"` / `$$` / `\` behave identically
            let title_slice = &joined[pos..];
            let mut title_lexer = Lexer::new(title_slice);
            let title_tok = title_lexer.next_token().map_err(|mut e| {
                e.span.line += base_line - 1;
                if e.span.line == base_line {
                    e.span.col += col - 1;
                }
                ParseError::from(e)
            })?;
            let TokenKind::StringLiteral(title) = title_tok.kind else {
                return Err(ParseError::new(
                    format!("expected macro title string for macro {id}"),
                    base_line,
                    col,
                ));
            };

            let consumed = title_tok.span.end;
            let consumed_slice = &title_slice[..consumed];
            let newlines_in_title = consumed_slice.bytes().filter(|&b| b == b'\n').count();
            let new_col = if newlines_in_title == 0 {
                col + consumed_slice.chars().count()
            } else {
                let after_last_nl = consumed_slice.rsplit('\n').next().unwrap_or("");
                1 + after_last_nl.chars().count()
            };

            let kind = if keys.is_empty() && title.starts_with('!') && title.len() > 1 {
                MacroKind::Event {
                    event_name: title[1..].to_string(),
                }
            } else {
                MacroKind::Global { keys, title }
            };
            (kind, pos + consumed, newlines_in_title, new_col)
        };

    let body_src = &joined[body_offset..];
    let body_start_line = base_line + body_line_offset;

    let mut lexer = Lexer::new(body_src);
    let mut tokens = lexer.tokenize().map_err(|e| {
        let adj_line = body_start_line + e.span.line - 1;
        let adj_col = if e.span.line == 1 {
            body_col + e.span.col - 1
        } else {
            e.span.col
        };
        ParseError::new(e.message, adj_line, adj_col)
    })?;

    // Adjust token spans to file-accurate line & column numbers
    for tok in &mut tokens {
        let orig_line = tok.span.line;
        tok.span.line = body_start_line + orig_line - 1;
        if orig_line == 1 {
            tok.span.col = body_col + tok.span.col - 1;
        }
    }

    let mut parser = MacroParser::new(body_src, &tokens);
    let body = parser.parse_all_stmts()?;

    Ok(MacroDef {
        id,
        kind,
        body,
        scope_id: 0,
    })
}

fn is_popup_header_line(line: &str) -> bool {
    if line.as_bytes().first().is_some_and(|b| b.is_ascii_digit()) {
        return true;
    }
    let trimmed = line.trim_start_matches([' ', '\t']);
    if !trimmed.as_bytes().first().is_some_and(|b| b.is_ascii_digit()) {
        return false;
    }
    let digit_len = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    let rest = trimmed[digit_len..].trim_start_matches([' ', '\t']);
    rest.starts_with('"')
}

fn parse_popup_menu_lines(lines: &[(usize, &str)]) -> Result<Vec<PopupMenu>, ParseError> {
    let mut entries: Vec<Vec<(usize, &str)>> = Vec::new();
    let mut current: Vec<(usize, &str)> = Vec::new();

    for &(line_no, line) in lines {
        if is_popup_header_line(line) {
            if !current.is_empty() {
                entries.push(std::mem::take(&mut current));
            }
            current.push((line_no, line));
        } else if !current.is_empty() {
            current.push((line_no, line));
        } else {
            let trimmed = line.trim_start_matches([' ', '\t', '\x0c']);
            if !trimmed.is_empty() && !trimmed.starts_with(';') {
                return Err(ParseError::new(
                    format!("expected pop-up menu header, found {:?}", trimmed),
                    line_no,
                    1,
                ));
            }
        }
    }
    if !current.is_empty() {
        entries.push(current);
    }

    let mut menus = Vec::with_capacity(entries.len());
    for entry in entries {
        menus.push(parse_single_popup_menu(&entry)?);
    }
    Ok(menus)
}

fn parse_single_popup_menu(entry: &[(usize, &str)]) -> Result<PopupMenu, ParseError> {
    let base_line = entry[0].0;
    let mut joined = String::new();
    for (idx, &(_, line)) in entry.iter().enumerate() {
        if idx > 0 {
            joined.push('\n');
        }
        joined.push_str(line);
    }

    let mut lexer = Lexer::new(&joined);
    let mut tokens = lexer.tokenize().map_err(|mut e| {
        e.span.line += base_line - 1;
        ParseError::from(e)
    })?;
    for tok in &mut tokens {
        tok.span.line += base_line - 1;
    }

    fn peek(i: usize, toks: &[Token]) -> &Token {
        &toks[i.min(toks.len() - 1)]
    }

    let mut idx = 0usize;

    // `<id> "<title>", <width>, <item_count> [, <value_width>] [, -1]`
    let id_tok = peek(idx, &tokens);
    let TokenKind::Number(raw_id) = id_tok.kind else {
        return Err(ParseError::from_span(
            "expected menu number in pop-up menu definition",
            id_tok.span,
        ));
    };
    if !(0..=255).contains(&raw_id) {
        return Err(ParseError::from_span(
            format!("pop-up menu ID {raw_id} out of range"),
            id_tok.span,
        ));
    }
    let id = raw_id as u8;
    idx += 1;

    let title_tok = peek(idx, &tokens);
    let TokenKind::StringLiteral(ref title) = title_tok.kind else {
        return Err(ParseError::from_span(
            "expected menu title string",
            title_tok.span,
        ));
    };
    let title = title.clone();
    idx += 1;

    let expect_comma_num = |i: &mut usize, label: &str| -> Result<i16, ParseError> {
        let c_tok = peek(*i, &tokens);
        if c_tok.kind != TokenKind::Comma {
            return Err(ParseError::from_span(
                format!("expected ',' before {label}"),
                c_tok.span,
            ));
        }
        *i += 1;
        let sign = if peek(*i, &tokens).kind == TokenKind::Minus {
            *i += 1;
            -1i16
        } else {
            1i16
        };
        let n_tok = peek(*i, &tokens);
        let TokenKind::Number(n) = n_tok.kind else {
            return Err(ParseError::from_span(
                format!("expected numeric value for {label}"),
                n_tok.span,
            ));
        };
        *i += 1;
        Ok(sign.wrapping_mul(n))
    };

    let width_raw = expect_comma_num(&mut idx, "menu width")?;
    let item_count_raw = expect_comma_num(&mut idx, "menu item count")?;
    let width = width_raw.max(0) as u16;
    let item_count = item_count_raw.max(0) as u16;

    let mut value_width = None;
    let mut display_only = false;

    if peek(idx, &tokens).kind == TokenKind::Comma {
        let p4 = expect_comma_num(&mut idx, "menu value width or flag")?;
        if p4 < 0 {
            display_only = true;
        } else {
            value_width = Some(p4 as u16);
            if peek(idx, &tokens).kind == TokenKind::Comma {
                let p5 = expect_comma_num(&mut idx, "menu display-only flag")?;
                if p5 < 0 {
                    display_only = true;
                }
            }
        }
    }

    // Parse menu items
    let mut items = Vec::new();
    while peek(idx, &tokens).kind != TokenKind::Eof {
        let tok = peek(idx, &tokens);
        match &tok.kind {
            TokenKind::StringLiteral(s) => {
                let label = s.clone();
                idx += 1;
                let action = if peek(idx, &tokens).kind == TokenKind::Comma {
                    idx += 1;
                    parse_popup_item_action(&tokens, &mut idx)?
                } else {
                    PopupItemAction::None
                };
                items.push(PopupMenuItem {
                    label: Some(label),
                    action,
                });
            }
            TokenKind::Command(_) | TokenKind::Amp | TokenKind::Bang => {
                let action = parse_popup_item_action(&tokens, &mut idx)?;
                items.push(PopupMenuItem {
                    label: None,
                    action,
                });
            }
            _ => {
                return Err(ParseError::from_span(
                    format!("unexpected token {:?} in pop-up menu items", tok.kind),
                    tok.span,
                ));
            }
        }
    }

    Ok(PopupMenu {
        id,
        title,
        width,
        item_count,
        value_width,
        display_only,
        items,
        scope_id: 0,
    })
}

fn parse_popup_item_action(
    tokens: &[Token],
    idx: &mut usize,
) -> Result<PopupItemAction, ParseError> {
    let tok = &tokens[(*idx).min(tokens.len() - 1)];
    match &tok.kind {
        TokenKind::Command(cmd) => {
            let c = *cmd;
            *idx += 1;
            Ok(PopupItemAction::Command(c))
        }
        TokenKind::Amp => {
            *idx += 1;
            let n_tok = &tokens[(*idx).min(tokens.len() - 1)];
            let TokenKind::Number(n) = n_tok.kind else {
                return Err(ParseError::from_span(
                    "expected macro number after '&' in menu item",
                    n_tok.span,
                ));
            };
            *idx += 1;
            Ok(PopupItemAction::Macro(n as u8))
        }
        TokenKind::Bang => {
            *idx += 1;
            let n_tok = &tokens[(*idx).min(tokens.len() - 1)];
            let TokenKind::Number(n) = n_tok.kind else {
                return Err(ParseError::from_span(
                    "expected submenu number after '!' in menu item",
                    n_tok.span,
                ));
            };
            *idx += 1;
            Ok(PopupItemAction::SubMenu(n as u8))
        }
        TokenKind::Ident(opt) => {
            let name = opt.clone();
            *idx += 1;
            Ok(PopupItemAction::Option(name))
        }
        _ => Err(ParseError::from_span(
            format!("expected menu item action (#nn, &nn, !nn, or option), found {:?}", tok.kind),
            tok.span,
        )),
    }
}

/// System functions in VZ that never accept a parenthesized argument list.
///
/// Even if followed without whitespace by `(expr)` (e.g. `&s(x)?...`), `(expr)` begins the next statement.
fn is_zero_arg_system_func(name: &str) -> bool {
    matches!(
        name,
        "c" | "d" | "h" | "k" | "l" | "n" | "p" | "q" | "r" | "s" | "t"
    )
}

/// Returns `true` if `kind` can begin the right-hand operand of a binary `+` or `-` expression.
fn can_start_rhs_expr(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Number(_)
            | TokenKind::Char(_)
            | TokenKind::StringLiteral(_)
            | TokenKind::Command(_)
            | TokenKind::Ident(_)
            | TokenKind::LParen
            | TokenKind::Plus
            | TokenKind::Minus
            | TokenKind::PlusPlus
            | TokenKind::MinusMinus
            | TokenKind::Tilde
            | TokenKind::Bang
            | TokenKind::BangBang
    )
}

/// Recursive-descent parser over a slice of lexed VZ macro tokens.
struct MacroParser<'a> {
    src: &'a str,
    tokens: &'a [Token],
    pos: usize,
}

impl<'a> MacroParser<'a> {
    fn new(src: &'a str, tokens: &'a [Token]) -> Self {
        Self {
            src,
            tokens,
            pos: 0,
        }
    }

    fn peek(&self) -> &'a Token {
        &self.tokens[self.pos.min(self.tokens.len() - 1)]
    }

    fn peek_next(&self) -> &'a Token {
        &self.tokens[(self.pos + 1).min(self.tokens.len() - 1)]
    }

    fn advance(&mut self) -> &'a Token {
        let tok = self.peek();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    fn raw_text(&self, tok: &Token) -> &'a str {
        &self.src[tok.span.start..tok.span.end]
    }

    fn is_decimal_number(&self, tok: &Token) -> bool {
        matches!(tok.kind, TokenKind::Number(_)) && !self.raw_text(tok).starts_with('$')
    }

    fn expect(&mut self, expected: &TokenKind, context: &str) -> Result<&'a Token, ParseError> {
        let tok = self.peek();
        if &tok.kind == expected {
            Ok(self.advance())
        } else {
            Err(ParseError::from_span(
                format!("expected {:?} {context}, found {:?}", expected, tok.kind),
                tok.span,
            ))
        }
    }

    fn parse_all_stmts(&mut self) -> Result<Vec<Stmt>, ParseError> {
        let mut stmts = Vec::new();
        while self.peek().kind != TokenKind::Eof {
            stmts.push(self.parse_stmt()?);
        }
        Ok(stmts)
    }

    fn parse_brace_block(&mut self) -> Result<Vec<Stmt>, ParseError> {
        self.expect(&TokenKind::LBrace, "at start of '{ ... }' block")?;
        let mut stmts = Vec::new();
        while self.peek().kind != TokenKind::RBrace {
            if self.peek().kind == TokenKind::Eof {
                return Err(ParseError::from_span(
                    "unclosed '{' block before end of macro",
                    self.peek().span,
                ));
            }
            stmts.push(self.parse_stmt()?);
        }
        self.advance(); // '}'
        Ok(stmts)
    }

    /// Parse either `{ stmts... }` or a single `<stmt>` as a branch body `Vec<Stmt>`.
    fn parse_branch_body(&mut self) -> Result<Vec<Stmt>, ParseError> {
        if self.peek().kind == TokenKind::LBrace {
            self.parse_brace_block()
        } else {
            Ok(vec![self.parse_stmt()?])
        }
    }

    /// Parse relative macro offset `0..9` or `A..Z` (`10..35`) after `>+`, `>-`, `&+`, or `&-`.
    fn parse_relative_offset(&mut self, sign_tok: &Token, sign: i8) -> Result<i8, ParseError> {
        let target = self.peek();
        if !sign_tok.is_adjacent_to(target) {
            return Err(ParseError::from_span(
                "expected relative offset immediately after '+' or '-'",
                target.span,
            ));
        }
        match &target.kind {
            TokenKind::Number(n) if self.is_decimal_number(target) => {
                if !(0..=99).contains(n) {
                    return Err(ParseError::from_span(
                        format!("relative offset {n} out of range"),
                        target.span,
                    ));
                }
                let val = *n as i8;
                self.advance();
                Ok(sign * val)
            }
            TokenKind::Ident(s) if s.len() == 1 => {
                let ch = s.chars().next().unwrap();
                if !ch.is_ascii_uppercase() {
                    return Err(ParseError::from_span(
                        format!("relative offset letter '{ch}' must be uppercase A..Z"),
                        target.span,
                    ));
                }
                let val = (ch as u8 - b'A' + 10) as i8;
                self.advance();
                Ok(sign * val)
            }
            _ => Err(ParseError::from_span(
                "expected digit or uppercase letter for relative jump/call offset",
                target.span,
            )),
        }
    }

    fn parse_stmt(&mut self) -> Result<Stmt, ParseError> {
        let tok = self.peek();
        match &tok.kind {
            TokenKind::Command(cmd) => {
                let c = *cmd;
                self.advance();
                Ok(Stmt::Command(c))
            }
            TokenKind::StringLiteral(s) => {
                let text = s.clone();
                self.advance();
                Ok(Stmt::InsertString(text))
            }
            TokenKind::Char(c) => {
                let ch = *c;
                self.advance();
                Ok(Stmt::InsertChar(ch))
            }
            TokenKind::Dot => {
                self.advance();
                Ok(Stmt::Return)
            }
            TokenKind::Slash => {
                self.advance();
                Ok(Stmt::Exit)
            }
            TokenKind::Question => {
                let q_tok = self.advance();
                let next = self.peek();
                if next.kind == TokenKind::Dot && q_tok.is_adjacent_to(next) {
                    self.advance();
                    Ok(Stmt::CheckReturn)
                } else {
                    Err(ParseError::from_span(
                        "unexpected '?' without preceding '(condition)' (expected '?.')",
                        q_tok.span,
                    ))
                }
            }
            TokenKind::Colon => {
                let colon_tok = self.advance();
                let next = self.peek();
                if let TokenKind::Ident(name) = &next.kind {
                    if colon_tok.is_adjacent_to(next) && name.len() == 1 {
                        let label = name.chars().next().unwrap();
                        self.advance();
                        return Ok(Stmt::Label(label));
                    }
                }
                Err(ParseError::from_span(
                    "expected single-character label identifier after ':' (e.g. ':A')",
                    colon_tok.span,
                ))
            }
            TokenKind::Bang => {
                // `!nn` pop-up menu invocation vs C-style prefix `!expr,`
                let next = self.peek_next();
                if tok.is_adjacent_to(next) && self.is_decimal_number(next) {
                    let TokenKind::Number(n) = next.kind else {
                        unreachable!()
                    };
                    if !(0..=99).contains(&n) {
                        return Err(ParseError::from_span(
                            format!("pop-up menu number {n} out of range (0..=99)"),
                            next.span,
                        ));
                    }
                    self.advance(); // '!'
                    self.advance(); // nn
                    Ok(Stmt::PopupMenu(n as u8))
                } else {
                    self.parse_bare_expr_stmt()
                }
            }
            TokenKind::Amp => self.parse_amp_stmt(),
            TokenKind::GtGt => {
                // Statement-level `>>` jumps to the next sequential macro in definition order
                self.advance();
                Ok(Stmt::JumpNext)
            }
            TokenKind::Gt => self.parse_jump_stmt(),
            TokenKind::LBrace => Ok(Stmt::Block(self.parse_brace_block()?)),
            TokenKind::LParen => self.parse_paren_control_or_expr_stmt(),
            TokenKind::Ident(_)
            | TokenKind::Number(_)
            | TokenKind::Plus
            | TokenKind::Minus
            | TokenKind::PlusPlus
            | TokenKind::MinusMinus
            | TokenKind::Tilde
            | TokenKind::BangBang => self.parse_bare_expr_stmt(),
            _ => Err(ParseError::from_span(
                format!("unexpected token {:?} at start of statement", tok.kind),
                tok.span,
            )),
        }
    }

    fn parse_amp_stmt(&mut self) -> Result<Stmt, ParseError> {
        let amp_tok = self.advance(); // '&'
        let next = self.peek();
        if !amp_tok.is_adjacent_to(next) {
            return Err(ParseError::from_span(
                "expected macro number, command, or system function immediately after '&'",
                amp_tok.span,
            ));
        }

        match &next.kind {
            // Command function: `&#nn(expr)` or `&#c(expr)`
            TokenKind::Command(cmd) => {
                let c = *cmd;
                self.advance();
                self.expect(&TokenKind::LParen, "after '&#' command function")?;
                let arg = self.parse_expr()?;
                self.expect(&TokenKind::RParen, "after '&#' command function argument")?;
                Ok(Stmt::CommandCall { cmd: c, arg })
            }
            // Subroutine call: `&nn`
            TokenKind::Number(n) if self.is_decimal_number(next) => {
                let id = *n;
                if !(0..=99).contains(&id) {
                    return Err(ParseError::from_span(
                        format!("macro call number {id} out of range (0..=99)"),
                        next.span,
                    ));
                }
                self.advance();
                Ok(Stmt::Call(id as u8))
            }
            // Call next sequential macro: `&>`
            TokenKind::Gt => {
                self.advance();
                Ok(Stmt::CallNext)
            }
            // Call last loaded global macro: `&*`
            TokenKind::Star => {
                self.advance();
                Ok(Stmt::CallLast)
            }
            // Relative macro call: `&+n` or `&-n`
            TokenKind::Plus => {
                let sign_tok = self.advance();
                let rel = self.parse_relative_offset(sign_tok, 1)?;
                Ok(Stmt::CallRelative(rel))
            }
            TokenKind::Minus => {
                let sign_tok = self.advance();
                let rel = self.parse_relative_offset(sign_tok, -1)?;
                Ok(Stmt::CallRelative(rel))
            }
            // Formatted print system function: `&?(...)`
            TokenKind::Question => {
                let fn_tok = self.advance();
                let args = self.parse_optional_sysfunc_args(fn_tok, "?")?;
                Ok(Stmt::SystemFuncCall {
                    name: "?".to_string(),
                    args,
                })
            }
            // Named system function: `&a`..`&z`, `&Sc`, `&Sm`, `&Sf`, `&So`, `&Zd`, `&Zs`, etc.
            TokenKind::Ident(ident) => {
                let is_valid_name = ident.len() == 1
                    || (ident.len() == 2 && ident.as_bytes()[0].is_ascii_uppercase());
                if !is_valid_name {
                    return Err(ParseError::from_span(
                        format!("unknown system function '&{ident}'"),
                        next.span,
                    ));
                }
                let name = ident.clone();
                let fn_tok = self.advance();
                let args = self.parse_optional_sysfunc_args(fn_tok, &name)?;
                Ok(Stmt::SystemFuncCall { name, args })
            }
            _ => Err(ParseError::from_span(
                format!("invalid token {:?} after '&'", next.kind),
                next.span,
            )),
        }
    }

    fn parse_optional_sysfunc_args(
        &mut self,
        fn_tok: &Token,
        name: &str,
    ) -> Result<Vec<Expr>, ParseError> {
        if is_zero_arg_system_func(name) {
            return Ok(Vec::new());
        }
        let next = self.peek();
        if next.kind != TokenKind::LParen || !fn_tok.is_adjacent_to(next) {
            return Ok(Vec::new());
        }

        self.advance(); // '('
        let mut args = Vec::new();
        if self.peek().kind != TokenKind::RParen {
            loop {
                args.push(self.parse_expr()?);
                if self.peek().kind == TokenKind::Comma {
                    self.advance();
                } else {
                    break;
                }
            }
        }
        self.expect(&TokenKind::RParen, "closing system function arguments")?;
        Ok(args)
    }

    fn parse_jump_stmt(&mut self) -> Result<Stmt, ParseError> {
        let gt_tok = self.advance(); // '>'
        let next = self.peek();
        if !gt_tok.is_adjacent_to(next) {
            return Err(ParseError::from_span(
                "expected jump target immediately after '>'",
                gt_tok.span,
            ));
        }

        match &next.kind {
            // `>nn`: Jump to macro number
            TokenKind::Number(n) if self.is_decimal_number(next) => {
                let id = *n;
                if !(0..=99).contains(&id) {
                    return Err(ParseError::from_span(
                        format!("jump target macro number {id} out of range (0..=99)"),
                        next.span,
                    ));
                }
                self.advance();
                Ok(Stmt::JumpMacro(id as u8))
            }
            // `>^`: Jump to top of current macro
            TokenKind::Caret => {
                self.advance();
                Ok(Stmt::JumpTop)
            }
            // `>*`: Jump to last loaded global macro
            TokenKind::Star => {
                self.advance();
                Ok(Stmt::JumpLast)
            }
            // `>+n` / `>-n`: Relative macro jump
            TokenKind::Plus => {
                let sign_tok = self.advance();
                let rel = self.parse_relative_offset(sign_tok, 1)?;
                Ok(Stmt::JumpRelative(rel))
            }
            TokenKind::Minus => {
                let sign_tok = self.advance();
                let rel = self.parse_relative_offset(sign_tok, -1)?;
                Ok(Stmt::JumpRelative(rel))
            }
            // `>A`: Jump to local label
            TokenKind::Ident(label) if label.len() == 1 => {
                let ch = label.chars().next().unwrap();
                self.advance();
                Ok(Stmt::JumpLabel(ch))
            }
            _ => Err(ParseError::from_span(
                format!("invalid jump target {:?} after '>'", next.kind),
                next.span,
            )),
        }
    }

    /// Parse `(expr)` at statement level along with any trailing control construct:
    /// - `(expr)?? false_branch`
    /// - `(expr)? then_branch [? else_branch]`
    /// - `(expr){ loop_body }`
    /// - `(expr)>?{ case0 case1 ... }`
    /// - `(expr)>!{ 'a' stmt ... | default }`
    /// - `(expr)` standalone expression evaluation
    fn parse_paren_control_or_expr_stmt(&mut self) -> Result<Stmt, ParseError> {
        self.expect(&TokenKind::LParen, "at '('")?;
        let expr = self.parse_expr()?;
        let rparen_tok = self.peek().clone();
        self.expect(&TokenKind::RParen, "closing '(expr)'")?;

        match &self.peek().kind {
            TokenKind::QuestionQuestion => {
                self.advance(); // '??'
                let false_branch = self.parse_branch_body()?;
                Ok(Stmt::Condition {
                    cond: expr,
                    then_branch: Vec::new(),
                    else_branch: Some(false_branch),
                })
            }
            TokenKind::Question => {
                self.advance(); // '?'
                let then_branch = self.parse_branch_body()?;
                let else_branch = if self.peek().kind == TokenKind::Question {
                    self.advance(); // '?'
                    Some(self.parse_branch_body()?)
                } else {
                    None
                };
                Ok(Stmt::Condition {
                    cond: expr,
                    then_branch,
                    else_branch,
                })
            }
            TokenKind::LBrace if rparen_tok.is_adjacent_to(self.peek()) => {
                let body = self.parse_brace_block()?;
                Ok(Stmt::Loop { count: expr, body })
            }
            TokenKind::Gt
                if self.peek().is_adjacent_to(self.peek_next())
                    && self.peek_next().kind == TokenKind::Question =>
            {
                self.advance(); // '>'
                self.advance(); // '?'
                self.expect(&TokenKind::LBrace, "after '>?' in branch switch")?;
                let mut cases = Vec::new();
                while self.peek().kind != TokenKind::RBrace {
                    if self.peek().kind == TokenKind::Eof {
                        return Err(ParseError::from_span(
                            "unclosed '>?{' switch block",
                            self.peek().span,
                        ));
                    }
                    cases.push(self.parse_branch_body()?);
                }
                self.advance(); // '}'
                Ok(Stmt::BranchSwitch { expr, cases })
            }
            TokenKind::Gt
                if self.peek().is_adjacent_to(self.peek_next())
                    && self.peek_next().kind == TokenKind::Bang =>
            {
                self.advance(); // '>'
                self.advance(); // '!'
                self.expect(&TokenKind::LBrace, "after '>!' in match switch")?;
                let mut branches = Vec::new();
                let mut default = None;

                while self.peek().kind != TokenKind::RBrace {
                    if self.peek().kind == TokenKind::Eof {
                        return Err(ParseError::from_span(
                            "unclosed '>!{' match switch block",
                            self.peek().span,
                        ));
                    }
                    if self.peek().kind == TokenKind::Pipe {
                        self.advance(); // '|'
                        let mut def_stmts = Vec::new();
                        while self.peek().kind != TokenKind::RBrace {
                            if self.peek().kind == TokenKind::Eof {
                                return Err(ParseError::from_span(
                                    "unclosed '>!{' default branch",
                                    self.peek().span,
                                ));
                            }
                            def_stmts.push(self.parse_stmt()?);
                        }
                        if def_stmts.len() == 1 {
                            if let Stmt::Block(inner) = &def_stmts[0] {
                                def_stmts = inner.clone();
                            }
                        }
                        default = Some(def_stmts);
                        break;
                    }

                    let pat_tok = self.peek();
                    let pat_char = match pat_tok.kind {
                        TokenKind::Char(c) => {
                            self.advance();
                            c
                        }
                        TokenKind::Number(n) => {
                            let code = (n as u16) as u32;
                            let Some(c) = char::from_u32(code) else {
                                return Err(ParseError::from_span(
                                    format!("invalid character code {code} in '>!' match arm"),
                                    pat_tok.span,
                                ));
                            };
                            self.advance();
                            c
                        }
                        _ => {
                            return Err(ParseError::from_span(
                                format!(
                                    "expected character pattern or '|' in '>!' switch, found {:?}",
                                    pat_tok.kind
                                ),
                                pat_tok.span,
                            ));
                        }
                    };

                    let arm_body = self.parse_branch_body()?;
                    branches.push((pat_char, arm_body));
                }

                self.expect(&TokenKind::RBrace, "closing '>!{' match switch")?;
                Ok(Stmt::MatchSwitch {
                    target: expr,
                    branches,
                    default,
                })
            }
            _ => Ok(Stmt::EvalExpr(expr)),
        }
    }

    fn parse_bare_expr_stmt(&mut self) -> Result<Stmt, ParseError> {
        let expr = self.parse_expr()?;
        if self.peek().kind == TokenKind::Comma {
            self.advance();
        }
        Ok(Stmt::EvalExpr(expr))
    }

    // =========================================================================
    // Expression Parser — Authentic VZ Operator Precedence Hierarchy
    //
    // From lowest to highest (`VZ.DOC` Section 8.3):
    //  1. Assignment (right-assoc): `=`, `&=`, `^=`, `|=`, `*=`, `/=`, `%=`, `+=`, `-=`
    //  2. Logical OR:   `||`
    //  3. Logical XOR:  `^^`
    //  4. Logical AND:  `&&`
    //  5. Equality:     `==`, `!=`
    //  6. Relational:   `<`, `<=`, `>`, `>=`
    //  7. Additive:     `+`, `-`
    //  8. Multiplicative: `*`, `/`, `%`
    //  9. Bitwise OR:   `|`
    // 10. Bitwise XOR:  `^`
    // 11. Bitwise AND:  `&`
    // 12. Bitwise Shift: `<<`, `>>`
    // 13. Prefix Unary: `+`, `-`, `~`, `!`, `!!`, `++`, `--`
    // 14. Postfix & Pointer Index: `.`, `..`, `[`, `]`, `++`, `--`, `~`, `!`, `!!`, `var+`, `var-`
    // =========================================================================

    fn parse_expr(&mut self) -> Result<Expr, ParseError> {
        self.parse_assignment()
    }

    fn parse_assignment(&mut self) -> Result<Expr, ParseError> {
        let lhs_span = self.peek().span;
        let lhs = self.parse_logical_or()?;

        let assign_op = match self.peek().kind {
            TokenKind::Eq => Some(AssignOp::Assign),
            TokenKind::PlusEq => Some(AssignOp::AddAssign),
            TokenKind::MinusEq => Some(AssignOp::SubAssign),
            TokenKind::StarEq => Some(AssignOp::MulAssign),
            TokenKind::SlashEq => Some(AssignOp::DivAssign),
            TokenKind::PercentEq => Some(AssignOp::RemAssign),
            TokenKind::AmpEq => Some(AssignOp::BitAndAssign),
            TokenKind::CaretEq => Some(AssignOp::BitXorAssign),
            TokenKind::PipeEq => Some(AssignOp::BitOrAssign),
            _ => None,
        };

        if let Some(op) = assign_op {
            let target = match lhs {
                Expr::Variable(name) => AssignTarget::Variable(name),
                Expr::ByteIndex { ptr, index } => AssignTarget::ByteIndex { ptr, index },
                Expr::WordIndex { ptr, index } => AssignTarget::WordIndex { ptr, index },
                _ => {
                    return Err(ParseError::from_span(
                        "invalid assignment target (expected variable, p.i, or q..i)",
                        lhs_span,
                    ));
                }
            };
            self.advance();
            let val = self.parse_assignment()?; // Right-associative (`f = g = 0`)
            Ok(Expr::Assign {
                op,
                target,
                val: Box::new(val),
            })
        } else {
            Ok(lhs)
        }
    }

    fn parse_logical_or(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_logical_xor()?;
        while self.peek().kind == TokenKind::PipePipe {
            self.advance();
            let right = self.parse_logical_xor()?;
            left = Expr::Binary {
                op: BinaryOp::LogicalOr,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_logical_xor(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_logical_and()?;
        while self.peek().kind == TokenKind::CaretCaret {
            self.advance();
            let right = self.parse_logical_and()?;
            left = Expr::Binary {
                op: BinaryOp::LogicalXor,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_logical_and(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_equality()?;
        while self.peek().kind == TokenKind::AmpAmp {
            self.advance();
            let right = self.parse_equality()?;
            left = Expr::Binary {
                op: BinaryOp::LogicalAnd,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_equality(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_relational()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::EqEq => BinaryOp::Eq,
                TokenKind::Ne => BinaryOp::Ne,
                _ => break,
            };
            self.advance();
            let right = self.parse_relational()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_relational(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_additive()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Lt => BinaryOp::Lt,
                TokenKind::Le => BinaryOp::Le,
                TokenKind::Gt => BinaryOp::Gt,
                TokenKind::Ge => BinaryOp::Ge,
                _ => break,
            };
            self.advance();
            let right = self.parse_additive()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_additive(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_multiplicative()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Plus => BinaryOp::Add,
                TokenKind::Minus => BinaryOp::Sub,
                _ => break,
            };
            self.advance();
            let right = self.parse_multiplicative()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_multiplicative(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_bit_or()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Star => BinaryOp::Mul,
                TokenKind::Slash => BinaryOp::Div,
                TokenKind::Percent => BinaryOp::Rem,
                _ => break,
            };
            self.advance();
            let right = self.parse_bit_or()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_bit_or(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_bit_xor()?;
        while self.peek().kind == TokenKind::Pipe {
            self.advance();
            let right = self.parse_bit_xor()?;
            left = Expr::Binary {
                op: BinaryOp::BitOr,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_bit_xor(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_bit_and()?;
        while self.peek().kind == TokenKind::Caret {
            self.advance();
            let right = self.parse_bit_and()?;
            left = Expr::Binary {
                op: BinaryOp::BitXor,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_bit_and(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_shift()?;
        while self.peek().kind == TokenKind::Amp {
            self.advance();
            let right = self.parse_shift()?;
            left = Expr::Binary {
                op: BinaryOp::BitAnd,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_shift(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_prefix()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::LtLt => BinaryOp::Shl,
                TokenKind::GtGt => BinaryOp::Shr,
                _ => break,
            };
            self.advance();
            let right = self.parse_prefix()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_prefix(&mut self) -> Result<Expr, ParseError> {
        let op = match self.peek().kind {
            TokenKind::Plus => Some(UnaryOp::Pos),
            TokenKind::Minus => Some(UnaryOp::Neg),
            TokenKind::Tilde => Some(UnaryOp::BitNot),
            TokenKind::Bang => Some(UnaryOp::LogicalNot),
            TokenKind::BangBang => Some(UnaryOp::ByteSwap),
            TokenKind::PlusPlus => Some(UnaryOp::PreInc),
            TokenKind::MinusMinus => Some(UnaryOp::PreDec),
            _ => None,
        };

        if let Some(op) = op {
            self.advance();
            let operand = self.parse_prefix()?;
            Ok(Expr::Unary {
                op,
                expr: Box::new(operand),
            })
        } else {
            self.parse_postfix()
        }
    }

    fn parse_postfix(&mut self) -> Result<Expr, ParseError> {
        let (mut expr, mut last_tok) = self.parse_primary()?;

        loop {
            let next = self.peek();
            match &next.kind {
                // Byte pointer indexing: `p.i`
                TokenKind::Dot
                    if matches!(
                        self.peek_next().kind,
                        TokenKind::Number(_) | TokenKind::Ident(_) | TokenKind::LParen
                    ) =>
                {
                    self.advance(); // '.'
                    let (index_expr, end_tok) = self.parse_primary()?;
                    expr = Expr::ByteIndex {
                        ptr: Box::new(expr),
                        index: Box::new(index_expr),
                    };
                    last_tok = end_tok;
                }
                // Word pointer indexing: `q..i`
                TokenKind::DotDot => {
                    self.advance(); // '..'
                    let (index_expr, end_tok) = self.parse_primary()?;
                    expr = Expr::WordIndex {
                        ptr: Box::new(expr),
                        index: Box::new(index_expr),
                    };
                    last_tok = end_tok;
                }
                // Stack push: `mr[`
                TokenKind::LBracket if last_tok.is_adjacent_to(next) => {
                    let Expr::Variable(var) = expr else {
                        return Err(ParseError::from_span(
                            "stack push '[' requires a variable operand",
                            next.span,
                        ));
                    };
                    last_tok = self.advance();
                    expr = Expr::StackPush(var);
                }
                // Stack pop: `du]`
                TokenKind::RBracket if last_tok.is_adjacent_to(next) => {
                    let Expr::Variable(var) = expr else {
                        return Err(ParseError::from_span(
                            "stack pop ']' requires a variable operand",
                            next.span,
                        ));
                    };
                    last_tok = self.advance();
                    expr = Expr::StackPop(var);
                }
                // Postfix increment / decrement: `a++`, `a--`
                TokenKind::PlusPlus => {
                    last_tok = self.advance();
                    expr = Expr::Unary {
                        op: UnaryOp::PostInc,
                        expr: Box::new(expr),
                    };
                }
                TokenKind::MinusMinus => {
                    last_tok = self.advance();
                    expr = Expr::Unary {
                        op: UnaryOp::PostDec,
                        expr: Box::new(expr),
                    };
                }
                // Postfix bitwise NOT: `1~`, `a~`
                TokenKind::Tilde => {
                    last_tok = self.advance();
                    expr = Expr::Unary {
                        op: UnaryOp::BitNot,
                        expr: Box::new(expr),
                    };
                }
                // Postfix logical NOT / flag toggle: `ro!`, `dc!`
                TokenKind::Bang => {
                    last_tok = self.advance();
                    expr = Expr::Unary {
                        op: UnaryOp::LogicalNot,
                        expr: Box::new(expr),
                    };
                }
                // Postfix byte swap: `(p..0)!!`, `a!!`
                TokenKind::BangBang => {
                    last_tok = self.advance();
                    expr = Expr::Unary {
                        op: UnaryOp::ByteSwap,
                        expr: Box::new(expr),
                    };
                }
                // Postfix flag set/clear (`e+`, `e-`, `(xx+)`, `(c-)`) when NOT followed by a binary RHS
                TokenKind::Plus
                    if matches!(expr, Expr::Variable(_))
                        && last_tok.is_adjacent_to(next)
                        && !can_start_rhs_expr(&self.peek_next().kind) =>
                {
                    last_tok = self.advance();
                    expr = Expr::Unary {
                        op: UnaryOp::SetTrue,
                        expr: Box::new(expr),
                    };
                }
                TokenKind::Minus
                    if matches!(expr, Expr::Variable(_))
                        && last_tok.is_adjacent_to(next)
                        && !can_start_rhs_expr(&self.peek_next().kind) =>
                {
                    last_tok = self.advance();
                    expr = Expr::Unary {
                        op: UnaryOp::SetFalse,
                        expr: Box::new(expr),
                    };
                }
                _ => break,
            }
        }

        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<(Expr, &'a Token), ParseError> {
        let tok = self.peek();
        match &tok.kind {
            TokenKind::Number(n) => {
                let val = *n;
                let t = self.advance();
                Ok((Expr::Number(val), t))
            }
            TokenKind::Char(c) => {
                let ch = *c;
                let t = self.advance();
                Ok((Expr::Char(ch), t))
            }
            TokenKind::StringLiteral(s) => {
                let text = s.clone();
                let t = self.advance();
                Ok((Expr::StringLiteral(text), t))
            }
            TokenKind::Command(cmd) => {
                let c = *cmd;
                let t = self.advance();
                Ok((Expr::Command(c), t))
            }
            TokenKind::Ident(name) => {
                let var = name.clone();
                let t = self.advance();
                Ok((Expr::Variable(var), t))
            }
            TokenKind::LParen => {
                self.advance(); // '('
                let inner = self.parse_expr()?;
                let close = self.expect(&TokenKind::RParen, "closing '(' in expression")?;
                Ok((inner, close))
            }
            _ => Err(ParseError::from_span(
                format!("expected expression operand, found {:?}", tok.kind),
                tok.span,
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_branch_switch_space_before_brace_does_not_form_loop() {
        // Regression test for GAME.DEF pattern:
        // In `>?{ ... }`, `(dd+) { ... }` has whitespace between `)` and `{`, so `{ ... }`
        // must be parsed as the NEXT switch case rather than swallowed as a loop body of `(dd+)`.
        let src = "(r)>?{ (xx+) (xx--) (dd+) { (a=1) (b=2) } }";
        let stmts = parse_macro_stmts(src).expect("branch switch should parse cleanly");
        assert_eq!(stmts.len(), 1);

        match &stmts[0] {
            Stmt::BranchSwitch { expr, cases } => {
                assert_eq!(*expr, Expr::Variable("r".to_string()));
                assert_eq!(
                    cases.len(),
                    4,
                    "expected 4 distinct switch cases, got {:?}",
                    cases
                );
                assert!(
                    matches!(cases[2].as_slice(), [Stmt::EvalExpr(_)]),
                    "case 2 should be standalone EvalExpr `(dd+)`, not Stmt::Loop: {:?}",
                    cases[2]
                );
                assert_eq!(
                    cases[3].len(),
                    2,
                    "case 3 should be the trailing `{{ (a=1) (b=2) }}` block: {:?}",
                    cases[3]
                );
            }
            other => panic!("expected Stmt::BranchSwitch, got {:?}", other),
        }

        // At statement level as well, whitespace between `)` and `{` yields EvalExpr + Block
        let spaced = parse_macro_stmts("(dd+) { (a=1) }").expect("spaced expr + block");
        assert_eq!(spaced.len(), 2);
        assert!(matches!(spaced[0], Stmt::EvalExpr(_)));
        assert!(matches!(spaced[1], Stmt::Block(_)));

        // Contrast: adjacent `){` MUST still parse as `Stmt::Loop`
        let adjacent = parse_macro_stmts("(n){ '■' }").expect("adjacent loop");
        assert_eq!(
            adjacent,
            vec![Stmt::Loop {
                count: Expr::Variable("n".to_string()),
                body: vec![Stmt::InsertChar('■')],
            }]
        );
    }
}
