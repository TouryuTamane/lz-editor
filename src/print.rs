use crate::markdown::{parse_markdown, MdBlock, MdInline};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrintMode {
    SourceCode { show_line_numbers: bool },
    Markdown,
}

/// Escape HTML special characters safely.
pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Generate a standalone printable HTML document that triggers `window.print()` on load.
pub fn generate_print_html(title: &str, lines: &[String], mode: PrintMode) -> String {
    let escaped_title = escape_html(title);
    let (mode_label, extra_css, body_html) = match mode {
        PrintMode::SourceCode { show_line_numbers } => {
            let label = if show_line_numbers {
                "ソースコード印刷（行番号あり）"
            } else {
                "ソースコード印刷（行番号なし）"
            };
            (
                label,
                SOURCE_PRINT_CSS,
                render_source_body(lines, show_line_numbers),
            )
        }
        PrintMode::Markdown => (
            "Markdown 整形印刷",
            MARKDOWN_PRINT_CSS,
            render_markdown_body(lines),
        ),
    };

    format!(
        r#"<!DOCTYPE html>
<html lang="ja">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{escaped_title} - LZ Editor 印刷</title>
<style>
{BASE_PRINT_CSS}
{extra_css}
</style>
</head>
<body>
<div class="print-toolbar no-print">
  <span class="toolbar-title">{escaped_title} &mdash; {mode_label}</span>
  <button type="button" onclick="window.print()">印刷ダイアログを開く</button>
</div>
<header class="doc-header">
  <span class="doc-name">{escaped_title}</span>
  <span class="doc-meta">LZ Editor</span>
</header>
<main class="doc-body">
{body_html}
</main>
<script>
window.addEventListener('load', function() {{
  setTimeout(function() {{ window.print(); }}, 150);
}});
</script>
</body>
</html>
"#
    )
}

fn render_source_body(lines: &[String], show_line_numbers: bool) -> String {
    if show_line_numbers {
        let mut out = String::from("<table class=\"source-table\"><tbody>\n");
        for (idx, line) in lines.iter().enumerate() {
            let num = idx + 1;
            let escaped = escape_html(line);
            let content = if escaped.is_empty() {
                " ".to_string()
            } else {
                escaped
            };
            out.push_str(&format!(
                "<tr><td class=\"ln\">{num}</td><td class=\"code\"><pre>{content}</pre></td></tr>\n"
            ));
        }
        out.push_str("</tbody></table>");
        out
    } else {
        let mut out = String::from("<pre class=\"source-plain\">");
        for (idx, line) in lines.iter().enumerate() {
            if idx > 0 {
                out.push('\n');
            }
            out.push_str(&escape_html(line));
        }
        out.push_str("</pre>");
        out
    }
}

fn render_inlines_html(inlines: &[MdInline]) -> String {
    let mut out = String::new();
    for item in inlines {
        match item {
            MdInline::Text(t) => out.push_str(&escape_html(t)),
            MdInline::LineBreak => out.push_str("<br>"),
            MdInline::Bold(children) => {
                out.push_str("<strong>");
                out.push_str(&render_inlines_html(children));
                out.push_str("</strong>");
            }
            MdInline::Italic(children) => {
                out.push_str("<em>");
                out.push_str(&render_inlines_html(children));
                out.push_str("</em>");
            }
            MdInline::BoldItalic(children) => {
                out.push_str("<strong><em>");
                out.push_str(&render_inlines_html(children));
                out.push_str("</em></strong>");
            }
            MdInline::Strikethrough(children) => {
                out.push_str("<del>");
                out.push_str(&render_inlines_html(children));
                out.push_str("</del>");
            }
            MdInline::Code(code) => {
                out.push_str("<code>");
                out.push_str(&escape_html(code));
                out.push_str("</code>");
            }
            MdInline::Link { label, url } => {
                out.push_str("<a href=\"");
                out.push_str(&escape_html(url));
                out.push_str("\">");
                out.push_str(&escape_html(label));
                out.push_str("</a>");
            }
            MdInline::Image { alt, url } => {
                out.push_str("<img src=\"");
                out.push_str(&escape_html(url));
                out.push_str("\" alt=\"");
                out.push_str(&escape_html(alt));
                out.push_str("\">");
            }
        }
    }
    out
}

fn render_markdown_body(lines: &[String]) -> String {
    let blocks = parse_markdown(lines);
    let mut out = String::from("<article class=\"md-doc\">\n");
    let mut i = 0usize;

    while i < blocks.len() {
        match &blocks[i] {
            MdBlock::Heading { level, inlines } => {
                let lv = (*level).clamp(1, 6);
                out.push_str(&format!(
                    "<h{lv}>{}</h{lv}>\n",
                    render_inlines_html(inlines)
                ));
                i += 1;
            }
            MdBlock::Paragraph(inlines) => {
                out.push_str(&format!("<p>{}</p>\n", render_inlines_html(inlines)));
                i += 1;
            }
            MdBlock::CodeBlock { lang, code } => {
                let lang_badge = if lang.trim().is_empty() {
                    String::new()
                } else {
                    format!(
                        "<div class=\"code-lang\">{}</div>",
                        escape_html(lang.trim())
                    )
                };
                out.push_str(&format!(
                    "<div class=\"code-block\">{lang_badge}<pre><code>{}</code></pre></div>\n",
                    escape_html(code)
                ));
                i += 1;
            }
            MdBlock::BulletItem { .. } => {
                out.push_str("<ul class=\"md-list\">\n");
                while let Some(MdBlock::BulletItem {
                    indent,
                    task,
                    inlines,
                }) = blocks.get(i)
                {
                    let pad = (*indent).min(8) * 18;
                    let prefix = match task {
                        Some(true) => "<span class=\"task done\">☑</span> ",
                        Some(false) => "<span class=\"task todo\">☐</span> ",
                        None => "",
                    };
                    let cls = if task.is_some() {
                        " class=\"task-item\""
                    } else {
                        ""
                    };
                    out.push_str(&format!(
                        "<li{cls} style=\"margin-left: {pad}px;\">{prefix}{}</li>\n",
                        render_inlines_html(inlines)
                    ));
                    i += 1;
                }
                out.push_str("</ul>\n");
            }
            MdBlock::OrderedItem { .. } => {
                out.push_str("<ol class=\"md-olist\">\n");
                while let Some(MdBlock::OrderedItem {
                    indent,
                    number,
                    inlines,
                }) = blocks.get(i)
                {
                    let pad = (*indent).min(8) * 18;
                    let num_attr = number
                        .trim_end_matches('.')
                        .parse::<u32>()
                        .map(|n| format!(" value=\"{n}\""))
                        .unwrap_or_default();
                    out.push_str(&format!(
                        "<li{num_attr} style=\"margin-left: {pad}px;\">{}</li>\n",
                        render_inlines_html(inlines)
                    ));
                    i += 1;
                }
                out.push_str("</ol>\n");
            }
            MdBlock::BlockQuote { depth, inlines } => {
                let pad = depth.saturating_sub(1).min(4) * 14;
                out.push_str(&format!(
                    "<blockquote style=\"margin-left: {pad}px;\">{}</blockquote>\n",
                    render_inlines_html(inlines)
                ));
                i += 1;
            }
            MdBlock::HorizontalRule => {
                out.push_str("<hr>\n");
                i += 1;
            }
            MdBlock::Table { headers, rows } => {
                out.push_str("<table class=\"md-table\"><thead><tr>");
                for h in headers {
                    out.push_str(&format!("<th>{}</th>", render_inlines_html(h)));
                }
                out.push_str("</tr></thead><tbody>\n");
                for row in rows {
                    out.push_str("<tr>");
                    for cell in row {
                        out.push_str(&format!("<td>{}</td>", render_inlines_html(cell)));
                    }
                    out.push_str("</tr>\n");
                }
                out.push_str("</tbody></table>\n");
                i += 1;
            }
        }
    }

    out.push_str("</article>");
    out
}

/// Write HTML to `/tmp/lz-print-<timestamp>.html` and return the path.
pub fn write_temp_print_html(html: &str) -> io::Result<PathBuf> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let pid = std::process::id();
    let path = PathBuf::from(format!("/tmp/lz-print-{ts}-{pid}.html"));
    fs::write(&path, html)?;
    Ok(path)
}

/// Launch the default browser via `xdg-open` so it opens the printable HTML and triggers `window.print()`.
pub fn open_print_html(path: &Path) -> io::Result<()> {
    Command::new("xdg-open")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(())
}

/// Generate HTML, save to `/tmp/lz-print-<timestamp>.html`, and launch `xdg-open`.
pub fn print_buffer(title: &str, lines: &[String], mode: PrintMode) -> io::Result<PathBuf> {
    let html = generate_print_html(title, lines, mode);
    let path = write_temp_print_html(&html)?;
    open_print_html(&path)?;
    Ok(path)
}

const BASE_PRINT_CSS: &str = r#"
* { box-sizing: border-box; }
html, body {
  margin: 0;
  padding: 0;
  background: #ffffff;
  color: #111111;
  -webkit-print-color-adjust: exact;
  print-color-adjust: exact;
}
body {
  padding: 20px 28px;
  font-family: "Noto Sans CJK JP", "IPAexGothic", "Hiragino Kaku Gothic ProN", sans-serif;
  line-height: 1.55;
}
.print-toolbar {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 8px 14px;
  margin-bottom: 16px;
  background: #f3f5f8;
  border: 1px solid #cbd5e1;
  border-radius: 4px;
  font-size: 13px;
}
.print-toolbar button {
  padding: 5px 12px;
  background: #1d4ed8;
  color: #ffffff;
  border: none;
  border-radius: 3px;
  cursor: pointer;
  font-size: 13px;
}
.print-toolbar button:hover { background: #1e40af; }
.doc-header {
  display: flex;
  justify-content: space-between;
  border-bottom: 1.5px solid #333333;
  padding-bottom: 4px;
  margin-bottom: 14px;
  font-size: 11px;
  color: #444444;
}
.doc-name { font-weight: 700; color: #111111; }
@page {
  margin: 14mm 12mm;
}
@media print {
  body { padding: 0; }
  .no-print { display: none !important; }
}
"#;

const SOURCE_PRINT_CSS: &str = r#"
.source-plain, .source-table pre {
  font-family: "Noto Sans Mono CJK JP", "DejaVu Sans Mono", "IPAGothic", monospace;
  font-size: 9.5pt;
  line-height: 1.4;
  margin: 0;
  white-space: pre-wrap;
  word-break: break-all;
  tab-size: 4;
  color: #000000;
  background: #ffffff;
}
.source-table {
  width: 100%;
  border-collapse: collapse;
}
.source-table td {
  vertical-align: top;
  padding: 0;
}
.source-table td.ln {
  width: 3.6em;
  min-width: 3.6em;
  padding-right: 10px;
  text-align: right;
  font-family: "Noto Sans Mono CJK JP", "DejaVu Sans Mono", monospace;
  font-size: 8.5pt;
  line-height: 1.56;
  color: #666666;
  border-right: 1px solid #cccccc;
  user-select: none;
}
.source-table td.code {
  padding-left: 10px;
}
"#;

const MARKDOWN_PRINT_CSS: &str = r#"
.md-doc {
  font-size: 10.5pt;
  color: #111111;
}
.md-doc h1, .md-doc h2, .md-doc h3, .md-doc h4, .md-doc h5, .md-doc h6 {
  margin: 1.1em 0 0.45em;
  line-height: 1.3;
  break-after: avoid;
  page-break-after: avoid;
}
.md-doc h1 { font-size: 1.75em; border-bottom: 2px solid #222222; padding-bottom: 0.2em; }
.md-doc h2 { font-size: 1.4em; border-bottom: 1px solid #888888; padding-bottom: 0.15em; }
.md-doc h3 { font-size: 1.18em; }
.md-doc p { margin: 0.55em 0; }
.md-doc ul, .md-doc ol { margin: 0.45em 0 0.65em 1.4em; padding: 0; }
.md-doc li { margin: 0.22em 0; }
.md-doc li.task-item { list-style: none; margin-left: -1.1em; }
.md-doc code {
  font-family: "Noto Sans Mono CJK JP", "DejaVu Sans Mono", monospace;
  font-size: 0.9em;
  background: #f1f5f9;
  padding: 1px 4px;
  border-radius: 3px;
}
.md-doc .code-block {
  margin: 0.7em 0;
  border: 1px solid #cbd5e1;
  border-radius: 4px;
  background: #f8fafc;
  break-inside: avoid;
  page-break-inside: avoid;
}
.md-doc .code-lang {
  font-family: "Noto Sans Mono CJK JP", monospace;
  font-size: 8pt;
  color: #475569;
  background: #e2e8f0;
  padding: 2px 8px;
  border-bottom: 1px solid #cbd5e1;
}
.md-doc .code-block pre {
  margin: 0;
  padding: 8px 10px;
  overflow-x: auto;
  white-space: pre-wrap;
  word-break: break-word;
  font-size: 9pt;
  line-height: 1.4;
}
.md-doc .code-block pre code {
  background: transparent;
  padding: 0;
}
.md-doc blockquote {
  margin: 0.6em 0;
  padding: 4px 12px;
  border-left: 3px solid #64748b;
  color: #334155;
  background: #f8fafc;
}
.md-doc hr {
  border: none;
  border-top: 1px solid #94a3b8;
  margin: 1.1em 0;
}
.md-doc table.md-table {
  width: 100%;
  border-collapse: collapse;
  margin: 0.75em 0;
  font-size: 9.5pt;
  break-inside: avoid;
  page-break-inside: avoid;
}
.md-doc table.md-table th,
.md-doc table.md-table td {
  border: 1px solid #94a3b8;
  padding: 5px 8px;
  text-align: left;
}
.md-doc table.md-table th {
  background: #e2e8f0;
  font-weight: 700;
}
.md-doc a { color: #1d4ed8; text-decoration: underline; }
.md-doc img { max-width: 100%; height: auto; }
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_source_print_html_with_and_without_line_numbers_and_escaping() {
        let lines = vec![
            "fn main() {".to_string(),
            "    println!(\"<hello & 'world'>\");".to_string(),
            "}".to_string(),
        ];

        let with_ln = generate_print_html(
            "main.rs",
            &lines,
            PrintMode::SourceCode {
                show_line_numbers: true,
            },
        );
        assert!(with_ln.contains("window.print()"));
        assert!(with_ln.contains("@media print"));
        assert!(with_ln.contains("<table class=\"source-table\">"));
        assert!(with_ln.contains("<td class=\"ln\">1</td>"));
        assert!(with_ln.contains("<td class=\"ln\">2</td>"));
        assert!(with_ln.contains("&lt;hello &amp; &#39;world&#39;&gt;"));

        let without_ln = generate_print_html(
            "main.rs",
            &lines,
            PrintMode::SourceCode {
                show_line_numbers: false,
            },
        );
        assert!(without_ln.contains("<pre class=\"source-plain\">"));
        assert!(!without_ln.contains("<td class=\"ln\">"));
        assert!(without_ln.contains("&lt;hello &amp; &#39;world&#39;&gt;"));
    }

    #[test]
    fn test_markdown_print_html_renders_headings_lists_code_and_tables() {
        let lines: Vec<String> = [
            "# 見出し1",
            "",
            "本文の **太字** と `inline_code` です。",
            "",
            "- 箇条書きA",
            "- [x] 完了タスク",
            "",
            "```rust",
            "let x = 1 < 2;",
            "```",
            "",
            "| Col1 | Col2 |",
            "| --- | --- |",
            "| A | B |",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();

        let html = generate_print_html("README.md", &lines, PrintMode::Markdown);
        assert!(html.contains("window.print()"));
        assert!(html.contains("@media print"));
        assert!(html.contains("<h1>見出し1</h1>"));
        assert!(html.contains("<strong>太字</strong>"));
        assert!(html.contains("<code>inline_code</code>"));
        assert!(html.contains("<ul class=\"md-list\">"));
        assert!(html.contains("箇条書きA"));
        assert!(html.contains("☑"));
        assert!(html.contains("<div class=\"code-lang\">rust</div>"));
        assert!(html.contains("let x = 1 &lt; 2;"));
        assert!(html.contains("<table class=\"md-table\">"));
        assert!(html.contains("<th>Col1</th>"));
        assert!(html.contains("<td>B</td>"));
    }

    #[test]
    fn test_write_temp_print_html_creates_file_in_tmp() {
        let path = write_temp_print_html("<html><body>test</body></html>").unwrap();
        assert!(path.to_string_lossy().starts_with("/tmp/lz-print-"));
        assert!(path.extension().and_then(|e| e.to_str()) == Some("html"));
        let content = fs::read_to_string(&path).unwrap();
        assert_eq!(content, "<html><body>test</body></html>");
        let _ = fs::remove_file(&path);
    }
}
