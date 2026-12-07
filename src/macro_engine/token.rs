//! Lexical analyzer (tokenizer) for VZ macro statements and expressions.

use crate::macro_engine::ast::CommandCode;
use std::fmt;

/// Byte range and 1-based line/column position of a token in source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub col: usize,
}

impl Span {
    pub fn new(start: usize, end: usize, line: usize, col: usize) -> Self {
        Self {
            start,
            end,
            line,
            col,
        }
    }
}

/// Lexical analysis error with source location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexError {
    pub message: String,
    pub span: Span,
}

impl fmt::Display for LexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "lex error at line {}, col {}: {}",
            self.span.line, self.span.col, self.message
        )
    }
}

impl std::error::Error for LexError {}

/// Token classification produced by [`Lexer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    /// 16-bit integer literal (decimal `10`, `254` or hex `$1B`, `$2C00`, `$A000`).
    Number(i16),
    /// Single-character literal (`' '`, `'A'`, `'■'`, `'┏'`).
    Char(char),
    /// String literal (`"..."` with VZ `$` escapes resolved).
    StringLiteral(String),
    /// Editor command token (`#nn` or `#c`).
    Command(CommandCode),
    /// ASCII alphabetic identifier (`a`, `mr`, `du`, `UU`, `Ei`, `A`, etc.).
    Ident(String),

    // Delimiters & brackets
    LParen,   // (
    RParen,   // )
    LBrace,   // {
    RBrace,   // }
    LBracket, // [
    RBracket, // ]
    Comma,    // ,
    Colon,    // :

    // Dots & Questions
    DotDot,           // ..
    Dot,              // .
    QuestionQuestion, // ??
    Question,         // ?

    // Arithmetic, bitwise, logical, and assignment operators
    PlusPlus,   // ++
    PlusEq,     // +=
    Plus,       // +
    MinusMinus, // --
    MinusEq,    // -=
    Minus,      // -
    StarEq,     // *=
    Star,       // *
    SlashEq,    // /=
    Slash,      // /
    PercentEq,  // %=
    Percent,    // %

    AmpAmp, // &&
    AmpEq,  // &=
    Amp,    // &

    PipePipe, // ||
    PipeEq,   // |=
    Pipe,     // |

    CaretCaret, // ^^
    CaretEq,    // ^=
    Caret,      // ^

    Tilde, // ~

    BangBang, // !!
    Ne,       // !=
    Bang,     // !

    EqEq, // ==
    Eq,   // =

    LtLt, // <<
    Le,   // <=
    Lt,   // <

    GtGt, // >>
    Ge,   // >=
    Gt,   // >

    Eof,
}

/// A single lexed token along with its byte/line/column [`Span`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

impl Token {
    /// Returns `true` when `next` immediately follows `self` with no intervening whitespace or comment.
    pub fn is_adjacent_to(&self, next: &Token) -> bool {
        self.span.end == next.span.start
    }
}

/// Cursor-based lexical analyzer for VZ macro syntax.
pub struct Lexer<'a> {
    src: &'a str,
    pos: usize,
    line: usize,
    col: usize,
}

impl<'a> Lexer<'a> {
    pub fn new(src: &'a str) -> Self {
        Self {
            src,
            pos: 0,
            line: 1,
            col: 1,
        }
    }

    /// Tokenize the entire input up to (and including) [`TokenKind::Eof`].
    pub fn tokenize(&mut self) -> Result<Vec<Token>, LexError> {
        let mut tokens = Vec::new();
        loop {
            let tok = self.next_token()?;
            let is_eof = tok.kind == TokenKind::Eof;
            tokens.push(tok);
            if is_eof {
                break;
            }
        }
        Ok(tokens)
    }

    fn peek_char(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn peek_second_char(&self) -> Option<char> {
        let mut iter = self.src[self.pos..].chars();
        iter.next()?;
        iter.next()
    }

    fn advance_char(&mut self) -> Option<char> {
        let ch = self.peek_char()?;
        self.pos += ch.len_utf8();
        if ch == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(ch)
    }

    fn skip_whitespace_and_comments(&mut self) {
        loop {
            match self.peek_char() {
                Some(' ' | '\t' | '\r' | '\n' | '\x0c') => {
                    self.advance_char();
                }
                Some(';') => {
                    while let Some(c) = self.advance_char() {
                        if c == '\n' {
                            break;
                        }
                    }
                }
                _ => break,
            }
        }
    }

    pub fn next_token(&mut self) -> Result<Token, LexError> {
        self.skip_whitespace_and_comments();

        let start = self.pos;
        let line = self.line;
        let col = self.col;

        let Some(ch) = self.peek_char() else {
            return Ok(Token {
                kind: TokenKind::Eof,
                span: Span::new(start, start, line, col),
            });
        };

        // String literal: "..." (VZ uses `$` escapes such as `$"`, `$$`, and `$<EOL>` continuation; `\` is literal)
        if ch == '"' {
            let s = self.scan_string_literal(start, line, col)?;
            return Ok(Token {
                kind: TokenKind::StringLiteral(s),
                span: Span::new(start, self.pos, line, col),
            });
        }

        // Character literal: 'c'
        if ch == '\'' {
            let c = self.scan_char_literal(start, line, col)?;
            return Ok(Token {
                kind: TokenKind::Char(c),
                span: Span::new(start, self.pos, line, col),
            });
        }

        // Hexadecimal literal: $1B, $2C00, $A000
        if ch == '$' {
            let val = self.scan_hex_number(start, line, col)?;
            return Ok(Token {
                kind: TokenKind::Number(val),
                span: Span::new(start, self.pos, line, col),
            });
        }

        // Decimal literal: 0..65535
        if ch.is_ascii_digit() {
            let val = self.scan_dec_number(start, line, col)?;
            return Ok(Token {
                kind: TokenKind::Number(val),
                span: Span::new(start, self.pos, line, col),
            });
        }

        // Editor command token: #nn (1-2 digits) or #c (1 char)
        if ch == '#' {
            let cmd = self.scan_command_code(start, line, col)?;
            return Ok(Token {
                kind: TokenKind::Command(cmd),
                span: Span::new(start, self.pos, line, col),
            });
        }

        // ASCII alphabetic identifier: a..z, A..Z (variables, labels, function names)
        if ch.is_ascii_alphabetic() {
            while let Some(c) = self.peek_char() {
                if c.is_ascii_alphabetic() {
                    self.advance_char();
                } else {
                    break;
                }
            }
            let ident = self.src[start..self.pos].to_string();
            return Ok(Token {
                kind: TokenKind::Ident(ident),
                span: Span::new(start, self.pos, line, col),
            });
        }

        // Punctuation and operators
        self.advance_char();
        let next = self.peek_char();
        let kind = match (ch, next) {
            ('(', _) => TokenKind::LParen,
            (')', _) => TokenKind::RParen,
            ('{', _) => TokenKind::LBrace,
            ('}', _) => TokenKind::RBrace,
            ('[', _) => TokenKind::LBracket,
            (']', _) => TokenKind::RBracket,
            (',', _) => TokenKind::Comma,
            (':', _) => TokenKind::Colon,

            ('.', Some('.')) => {
                self.advance_char();
                TokenKind::DotDot
            }
            ('.', _) => TokenKind::Dot,

            ('?', Some('?')) => {
                self.advance_char();
                TokenKind::QuestionQuestion
            }
            ('?', _) => TokenKind::Question,

            ('+', Some('+')) => {
                self.advance_char();
                TokenKind::PlusPlus
            }
            ('+', Some('=')) => {
                self.advance_char();
                TokenKind::PlusEq
            }
            ('+', _) => TokenKind::Plus,

            ('-', Some('-')) => {
                self.advance_char();
                TokenKind::MinusMinus
            }
            ('-', Some('=')) => {
                self.advance_char();
                TokenKind::MinusEq
            }
            ('-', _) => TokenKind::Minus,

            ('*', Some('=')) => {
                self.advance_char();
                TokenKind::StarEq
            }
            ('*', _) => TokenKind::Star,

            ('/', Some('=')) => {
                self.advance_char();
                TokenKind::SlashEq
            }
            ('/', _) => TokenKind::Slash,

            ('%', Some('=')) => {
                self.advance_char();
                TokenKind::PercentEq
            }
            ('%', _) => TokenKind::Percent,

            ('&', Some('&')) => {
                self.advance_char();
                TokenKind::AmpAmp
            }
            ('&', Some('=')) => {
                self.advance_char();
                TokenKind::AmpEq
            }
            ('&', _) => TokenKind::Amp,

            ('|', Some('|')) => {
                self.advance_char();
                TokenKind::PipePipe
            }
            ('|', Some('=')) => {
                self.advance_char();
                TokenKind::PipeEq
            }
            ('|', _) => TokenKind::Pipe,

            ('^', Some('^')) => {
                self.advance_char();
                TokenKind::CaretCaret
            }
            ('^', Some('=')) => {
                self.advance_char();
                TokenKind::CaretEq
            }
            ('^', _) => TokenKind::Caret,

            ('~', _) => TokenKind::Tilde,

            ('!', Some('=')) => {
                self.advance_char();
                TokenKind::Ne
            }
            ('!', Some('!')) => {
                self.advance_char();
                TokenKind::BangBang
            }
            ('!', _) => TokenKind::Bang,

            ('=', Some('=')) => {
                self.advance_char();
                TokenKind::EqEq
            }
            ('=', _) => TokenKind::Eq,

            ('<', Some('<')) => {
                self.advance_char();
                TokenKind::LtLt
            }
            ('<', Some('=')) => {
                self.advance_char();
                TokenKind::Le
            }
            ('<', _) => TokenKind::Lt,

            ('>', Some('>')) => {
                self.advance_char();
                TokenKind::GtGt
            }
            ('>', Some('=')) => {
                self.advance_char();
                TokenKind::Ge
            }
            ('>', _) => TokenKind::Gt,

            _ => {
                return Err(LexError {
                    message: format!("unexpected character {:?}", ch),
                    span: Span::new(start, self.pos, line, col),
                });
            }
        };

        Ok(Token {
            kind,
            span: Span::new(start, self.pos, line, col),
        })
    }

    /// Scans a VZ double-quoted string literal starting at `"`.
    ///
    /// VZ escape rules:
    /// - `\"` is NOT an escape; `\` is always a literal backslash (e.g. `"\ バックスラッシュ \ \"`).
    /// - `$"` embeds a literal double-quote `"`.
    /// - `$$` embeds a literal `$`.
    /// - `$` followed immediately by `\r\n` or `\n` joins the continuation line and strips
    ///   leading spaces/tabs on the next line (as used in `ZENHAN.DEF`).
    /// - Other `$x` sequences (such as `$yy`, `$ht`, `$4`, `$(...)`) are preserved verbatim for runtime formatting.
    pub fn scan_string_literal(
        &mut self,
        start: usize,
        line: usize,
        col: usize,
    ) -> Result<String, LexError> {
        debug_assert_eq!(self.peek_char(), Some('"'));
        self.advance_char(); // opening '"'
        let mut out = String::new();

        while let Some(c) = self.advance_char() {
            if c == '"' {
                return Ok(out);
            }
            if c == '\r' || c == '\n' {
                return Err(LexError {
                    message: "unterminated string literal before end of line".to_string(),
                    span: Span::new(start, self.pos, line, col),
                });
            }
            if c == '$' {
                match self.peek_char() {
                    Some('"') => {
                        self.advance_char();
                        out.push('"');
                    }
                    Some('$') => {
                        self.advance_char();
                        out.push('$');
                    }
                    Some('\r') => {
                        self.advance_char();
                        if self.peek_char() == Some('\n') {
                            self.advance_char();
                        }
                        while matches!(self.peek_char(), Some(' ' | '\t')) {
                            self.advance_char();
                        }
                    }
                    Some('\n') => {
                        self.advance_char();
                        while matches!(self.peek_char(), Some(' ' | '\t')) {
                            self.advance_char();
                        }
                    }
                    _ => {
                        out.push('$');
                    }
                }
            } else {
                out.push(c);
            }
        }

        Err(LexError {
            message: "unterminated string literal at end of input".to_string(),
            span: Span::new(start, self.pos, line, col),
        })
    }

    fn scan_char_literal(
        &mut self,
        start: usize,
        line: usize,
        col: usize,
    ) -> Result<char, LexError> {
        debug_assert_eq!(self.peek_char(), Some('\''));
        self.advance_char(); // opening '\''

        let Some(first) = self.advance_char() else {
            return Err(LexError {
                message: "unterminated character literal".to_string(),
                span: Span::new(start, self.pos, line, col),
            });
        };

        if first == '\'' || first == '\r' || first == '\n' {
            return Err(LexError {
                message: "empty or invalid character literal".to_string(),
                span: Span::new(start, self.pos, line, col),
            });
        }

        // Support `$'` escaped single-quote (`'$''`), while keeping `'$'` as literal dollar.
        let ch = if first == '$'
            && self.peek_char() == Some('\'')
            && self.peek_second_char() == Some('\'')
        {
            self.advance_char();
            '\''
        } else {
            first
        };

        match self.advance_char() {
            Some('\'') => Ok(ch),
            _ => Err(LexError {
                message: "unterminated or multi-character literal".to_string(),
                span: Span::new(start, self.pos, line, col),
            }),
        }
    }

    fn scan_hex_number(&mut self, start: usize, line: usize, col: usize) -> Result<i16, LexError> {
        debug_assert_eq!(self.peek_char(), Some('$'));
        self.advance_char(); // '$'
        let digits_start = self.pos;
        while let Some(c) = self.peek_char() {
            if c.is_ascii_hexdigit() {
                self.advance_char();
            } else {
                break;
            }
        }
        let hex_str = &self.src[digits_start..self.pos];
        if hex_str.is_empty() {
            return Err(LexError {
                message: "expected hexadecimal digits after '$'".to_string(),
                span: Span::new(start, self.pos, line, col),
            });
        }
        let raw = u32::from_str_radix(hex_str, 16).map_err(|_| LexError {
            message: format!("invalid hexadecimal literal '${hex_str}'"),
            span: Span::new(start, self.pos, line, col),
        })?;
        if raw > 0xFFFF {
            return Err(LexError {
                message: format!("hexadecimal literal '${hex_str}' exceeds 16-bit range"),
                span: Span::new(start, self.pos, line, col),
            });
        }
        Ok((raw as u16) as i16)
    }

    fn scan_dec_number(&mut self, start: usize, line: usize, col: usize) -> Result<i16, LexError> {
        while let Some(c) = self.peek_char() {
            if c.is_ascii_digit() {
                self.advance_char();
            } else {
                break;
            }
        }
        let dec_str = &self.src[start..self.pos];
        let raw: u32 = dec_str.parse().map_err(|_| LexError {
            message: format!("invalid decimal literal '{dec_str}'"),
            span: Span::new(start, self.pos, line, col),
        })?;
        if raw > 0xFFFF {
            return Err(LexError {
                message: format!("decimal literal '{dec_str}' exceeds 16-bit range"),
                span: Span::new(start, self.pos, line, col),
            });
        }
        Ok((raw as u16) as i16)
    }

    fn scan_command_code(
        &mut self,
        start: usize,
        line: usize,
        col: usize,
    ) -> Result<CommandCode, LexError> {
        debug_assert_eq!(self.peek_char(), Some('#'));
        self.advance_char(); // '#'
        match self.peek_char() {
            None | Some('\r' | '\n' | ' ' | '\t') => Err(LexError {
                message: "expected command code after '#'".to_string(),
                span: Span::new(start, self.pos, line, col),
            }),
            Some(d) if d.is_ascii_digit() => {
                let d_start = self.pos;
                self.advance_char();
                if matches!(self.peek_char(), Some(d2) if d2.is_ascii_digit()) {
                    self.advance_char();
                }
                let num: u8 = self.src[d_start..self.pos].parse().map_err(|_| LexError {
                    message: "invalid command number after '#'".to_string(),
                    span: Span::new(start, self.pos, line, col),
                })?;
                Ok(CommandCode::Num(num))
            }
            Some(_) => {
                let c = self.advance_char().unwrap();
                Ok(CommandCode::Char(c))
            }
        }
    }
}
