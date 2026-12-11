//! Markdown to RTF 1.9 (plus styled HTML and clean plain text) converter
//! for pasting richly formatted content into Microsoft Word, Apple Pages,
//! Notes, Confluence, and Google Docs.

use crate::core::wysiwyg::{
    parse_inline_spans, parse_markdown_blocks, CalloutKind, WysiwygBlock,
};

/// Bundle of all three clipboard representations written simultaneously to NSPasteboard.
#[derive(Debug, Clone)]
pub struct RichClipboardPayload {
    pub rtf: String,
    pub html: String,
    pub plain: String,
}

/// Convert a Markdown snippet (single inline span, partial selection, or full document)
/// into RTF + styled HTML + clean plain text.
pub fn markdown_to_rich_clipboard(markdown: &str) -> RichClipboardPayload {
    let blocks = parse_markdown_blocks(markdown);
    RichClipboardPayload {
        rtf: blocks_to_rtf(&blocks),
        html: blocks_to_html(&blocks),
        plain: blocks_to_plain(&blocks),
    }
}

/// Convert parsed `WysiwygBlock`s into a Word/Pages/Cocoa-compatible RTF 1.9 document.
pub fn blocks_to_rtf(blocks: &[WysiwygBlock]) -> String {
    let mut out = String::with_capacity(1024);

    // RTF header: UTF-8 codepage + \uc1 Unicode fallback + clean sans-serif & monospace fonts + color table
    out.push_str(
        "{\\rtf1\\ansi\\ansicpg65001\\uc1\\deff0\n\
{\\fonttbl\
{\\f0\\fswiss\\fcharset0 Helvetica;}\
{\\f1\\fmodern\\fcharset0 Menlo;}\
}\n\
{\\colortbl;\
\\red31\\green35\\blue40;\
\\red0\\green82\\blue204;\
\\red87\\green96\\blue106;\
\\red196\\green45\\blue76;\
\\red243\\green245\\blue248;\
\\red0\\green82\\blue204;\
\\red233\\green243\\blue255;\
\\red0\\green135\\blue90;\
\\red227\\green252\\blue239;\
\\red191\\green110\\blue0;\
\\red255\\green247\\blue226;\
\\red101\\green84\\blue192;\
\\red243\\green237\\blue255;\
\\red235\\green238\\blue245;\
\\red208\\green215\\blue222;\
}\n\
\\viewkind4\\uc1\\f0\\fs22\\cf1\n",
    );

    let last_idx = blocks.len().saturating_sub(1);
    for (idx, block) in blocks.iter().enumerate() {
        let is_last = idx == last_idx;
        match block {
            WysiwygBlock::Heading { level, text } => {
                let (fs, cf, sb, sa) = match *level {
                    1 => (40, 2, 240, 120),
                    2 => (32, 2, 200, 100),
                    3 => (26, 1, 160, 80),
                    4 => (23, 1, 120, 60),
                    _ => (22, 3, 100, 50),
                };
                out.push_str(&format!("\\pard\\plain\\sb{}\\sa{}", sb, sa));
                if *level == 1 {
                    out.push_str("\\brdrb\\brdrs\\brdrw10\\brdrcf15");
                }
                out.push_str(&format!("\\f0\\fs{}\\b\\cf{} ", fs, cf));
                append_rtf_inline(&mut out, text, fs, true, false, cf);
                out.push_str("\\b0");
                if !is_last {
                    out.push_str("\\par\n");
                }
            }

            WysiwygBlock::Paragraph { text } => {
                out.push_str("\\pard\\plain\\sa120\\f0\\fs22\\cf1 ");
                append_rtf_inline(&mut out, text, 22, false, false, 1);
                if !is_last {
                    out.push_str("\\par\n");
                }
            }

            WysiwygBlock::BulletItem { indent, text } => {
                let li = 360 + (*indent as i32) * 360;
                let bullet = match *indent % 3 {
                    0 => "•",
                    1 => "◦",
                    _ => "▪",
                };
                out.push_str(&format!("\\pard\\plain\\li{}\\fi-240\\sa60\\f0\\fs22\\cf1 ", li));
                out.push_str("\\cf2\\b ");
                rtf_escape_into(&mut out, bullet);
                out.push_str("\\b0\\cf1\\tab ");
                append_rtf_inline(&mut out, text, 22, false, false, 1);
                if !is_last {
                    out.push_str("\\par\n");
                }
            }

            WysiwygBlock::OrderedItem {
                indent,
                number,
                text,
            } => {
                let li = 360 + (*indent as i32) * 360;
                out.push_str(&format!("\\pard\\plain\\li{}\\fi-280\\sa60\\f0\\fs22\\cf1 ", li));
                out.push_str(&format!("\\cf2\\b {}.\\b0\\cf1\\tab ", number));
                append_rtf_inline(&mut out, text, 22, false, false, 1);
                if !is_last {
                    out.push_str("\\par\n");
                }
            }

            WysiwygBlock::TaskItem {
                indent,
                checked,
                text,
            } => {
                let li = 360 + (*indent as i32) * 360;
                let sym = if *checked { "☑" } else { "☐" };
                let text_cf = if *checked { 3 } else { 1 };
                out.push_str(&format!(
                    "\\pard\\plain\\li{}\\fi-260\\sa60\\f0\\fs22\\cf{} ",
                    li, text_cf
                ));
                out.push_str("\\cf2 ");
                rtf_escape_into(&mut out, sym);
                out.push_str(&format!("\\cf{}\\tab ", text_cf));
                append_rtf_inline(&mut out, text, 22, false, *checked, text_cf);
                if !is_last {
                    out.push_str("\\par\n");
                }
            }

            WysiwygBlock::Blockquote { text } => {
                out.push_str(
                    "\\pard\\plain\\li440\\sb60\\sa100\\brdrl\\brdrs\\brdrw35\\brdrcf2\\brsp120\\f0\\fs22\\i\\cf3 ",
                );
                append_rtf_inline(&mut out, text, 22, false, false, 3);
                out.push_str("\\i0");
                if !is_last {
                    out.push_str("\\par\n");
                }
            }

            WysiwygBlock::Callout { kind, title, text } => {
                let (fg_cf, bg_cf) = match kind {
                    CalloutKind::Info => (6, 7),
                    CalloutKind::Tip => (8, 9),
                    CalloutKind::Warning => (10, 11),
                    CalloutKind::Note => (12, 13),
                };
                let hdr = if title.trim().is_empty() {
                    kind.label()
                } else {
                    title.trim()
                };
                out.push_str(&format!(
                    "\\pard\\plain\\li240\\ri240\\sb80\\sa100\\cbpat{}\\brdrl\\brdrs\\brdrw40\\brdrcf{}\\brsp140\\f0\\fs22\\cf1 ",
                    bg_cf, fg_cf
                ));
                out.push_str(&format!("{{\\b\\cf{} ", fg_cf));
                rtf_escape_into(&mut out, kind.icon());
                out.push(' ');
                rtf_escape_into(&mut out, hdr);
                out.push('}');
                if !text.is_empty() {
                    out.push_str("\\line ");
                    append_rtf_inline(&mut out, text, 22, false, false, 1);
                }
                if !is_last {
                    out.push_str("\\par\n");
                }
            }

            WysiwygBlock::CodeBlock { language: _, code } => {
                out.push_str(
                    "\\pard\\plain\\li200\\ri200\\sb80\\sa120\\cbpat5\\brdrt\\brdrs\\brdrw8\\brdrcf15\\brdrb\\brdrs\\brdrw8\\brdrcf15\\brdrl\\brdrs\\brdrw8\\brdrcf15\\brdrr\\brdrs\\brdrw8\\brdrcf15\\brsp100\\f1\\fs19\\cf1 ",
                );
                for (li, line) in code.split('\n').enumerate() {
                    if li > 0 {
                        out.push_str("\\line ");
                    }
                    rtf_escape_into(&mut out, line);
                }
                if !is_last {
                    out.push_str("\\par\n");
                }
            }

            WysiwygBlock::Table { headers, rows, .. } => {
                let cols = headers.len().max(1);
                let col_twips = (9000 / cols as i32).max(1400);

                // Header row
                write_rtf_table_row_def(&mut out, cols, col_twips, Some(14));
                for c in 0..cols {
                    let h = headers.get(c).map(|s| s.as_str()).unwrap_or("");
                    out.push_str("\\pard\\plain\\intbl\\f0\\fs21\\b\\cf2 ");
                    append_rtf_inline(&mut out, h, 21, true, false, 2);
                    out.push_str("\\b0\\cell\n");
                }
                out.push_str("\\row\n");

                // Body rows
                for row in rows {
                    write_rtf_table_row_def(&mut out, cols, col_twips, None);
                    for c in 0..cols {
                        let cell = row.get(c).map(|s| s.as_str()).unwrap_or("");
                        out.push_str("\\pard\\plain\\intbl\\f0\\fs21\\cf1 ");
                        append_rtf_inline(&mut out, cell, 21, false, false, 1);
                        out.push_str("\\cell\n");
                    }
                    out.push_str("\\row\n");
                }
                if !is_last {
                    out.push_str("\\pard\\plain\\sa60\\par\n");
                }
            }

            WysiwygBlock::Image { alt, src } => {
                out.push_str("\\pard\\plain\\sa100\\f0\\fs20\\i\\cf3 [Image: ");
                rtf_escape_into(&mut out, if alt.is_empty() { src } else { alt });
                out.push_str("]\\i0");
                if !is_last {
                    out.push_str("\\par\n");
                }
            }

            WysiwygBlock::Divider => {
                out.push_str("\\pard\\plain\\sb80\\sa120\\brdrb\\brdrs\\brdrw10\\brdrcf15 ");
                if !is_last {
                    out.push_str("\\par\n");
                }
            }
        }
    }

    out.push('}');
    out
}

fn write_rtf_table_row_def(out: &mut String, cols: usize, col_twips: i32, shading_cf: Option<u8>) {
    out.push_str("\\trowd\\trgaph108\\trleft0\n");
    for c in 0..cols {
        let right = (c as i32 + 1) * col_twips;
        if let Some(cf) = shading_cf {
            out.push_str(&format!("\\clcbpat{}", cf));
        }
        out.push_str(&format!(
            "\\clbrdrt\\brdrs\\brdrw8\\brdrcf15\
\\clbrdrl\\brdrs\\brdrw8\\brdrcf15\
\\clbrdrb\\brdrs\\brdrw8\\brdrcf15\
\\clbrdrr\\brdrs\\brdrw8\\brdrcf15\
\\cellx{}\n",
            right
        ));
    }
}

fn append_rtf_inline(
    out: &mut String,
    text: &str,
    base_fs: u32,
    force_bold: bool,
    force_strike: bool,
    base_cf: u8,
) {
    let spans = parse_inline_spans(text);
    if spans.is_empty() {
        if force_strike {
            out.push_str("{\\strike ");
            rtf_escape_into(out, text);
            out.push('}');
        } else {
            rtf_escape_into(out, text);
        }
        return;
    }

    for sp in spans {
        if sp.text == "\n" {
            out.push_str("\\line ");
            continue;
        }
        if let Some(ref url) = sp.link {
            out.push_str("{\\field{\\*\\fldinst{HYPERLINK \"");
            rtf_escape_into(out, url);
            out.push_str("\"}}{\\fldrslt{\\cf2\\ul ");
            rtf_escape_into(out, &sp.text);
            out.push_str("}}}");
            continue;
        }

        let need_group = sp.bold || sp.italic || sp.strike || force_strike || sp.code;
        if need_group {
            out.push('{');
            if sp.code {
                let code_fs = base_fs.saturating_sub(2).max(16);
                out.push_str(&format!("\\f1\\fs{}\\cf4\\cb5\\chcbpat5 ", code_fs));
            } else {
                out.push_str(&format!("\\cf{}", base_cf));
            }
            if sp.bold && !force_bold {
                out.push_str("\\b");
            }
            if sp.italic {
                out.push_str("\\i");
            }
            if sp.strike || force_strike {
                out.push_str("\\strike");
            }
            out.push(' ');
            rtf_escape_into(out, &sp.text);
            out.push('}');
        } else {
            rtf_escape_into(out, &sp.text);
        }
    }
}

/// Escape UTF-8 string into RTF 1.9 (`\\`, `\{`, `\}`, and UTF-16 `\uN?` for non-ASCII / Korean).
pub fn rtf_escape_into(out: &mut String, s: &str) {
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '\n' => out.push_str("\\line "),
            '\r' => {}
            '\t' => out.push_str("\\tab "),
            c if c.is_ascii() && (c as u32) >= 0x20 => out.push(c),
            c => {
                // Encode non-ASCII (including Korean Hangul & emoji) as UTF-16 signed 16-bit \uN?
                let mut buf = [0u16; 2];
                for &u in c.encode_utf16(&mut buf).iter() {
                    let signed = u as i16;
                    out.push_str(&format!("\\u{}?", signed));
                }
            }
        }
    }
}

// ---- Styled HTML (for Word / Confluence / Google Docs / Mail clipboard interop) ----

pub fn blocks_to_html(blocks: &[WysiwygBlock]) -> String {
    let mut out = String::from(
        "<div style=\"font-family:-apple-system,BlinkMacSystemFont,'Apple SD Gothic Neo','Segoe UI',Helvetica,Arial,sans-serif;font-size:14px;line-height:1.6;color:#1f2328;\">",
    );
    for block in blocks {
        match block {
            WysiwygBlock::Heading { level, text } => {
                let lvl = (*level).clamp(1, 6);
                let sz = match lvl {
                    1 => "24px",
                    2 => "20px",
                    3 => "17px",
                    _ => "15px",
                };
                let col = if lvl <= 2 { "#0052cc" } else { "#1f2328" };
                let border = if lvl == 1 {
                    "border-bottom:1px solid #d0d7de;padding-bottom:4px;"
                } else {
                    ""
                };
                out.push_str(&format!(
                    "<h{lvl} style=\"font-size:{sz};color:{col};{border}margin:12px 0 6px 0;\">",
                ));
                append_html_inline(&mut out, text, false);
                out.push_str(&format!("</h{lvl}>"));
            }
            WysiwygBlock::Paragraph { text } => {
                out.push_str("<p style=\"margin:0 0 8px 0;\">");
                append_html_inline(&mut out, text, false);
                out.push_str("</p>");
            }
            WysiwygBlock::BulletItem { indent, text } => {
                let pad = 20 + indent * 20;
                out.push_str(&format!(
                    "<p style=\"margin:2px 0 2px {}px;\"><span style=\"color:#0052cc;font-weight:bold;\">&bull;</span> ",
                    pad
                ));
                append_html_inline(&mut out, text, false);
                out.push_str("</p>");
            }
            WysiwygBlock::OrderedItem {
                indent,
                number,
                text,
            } => {
                let pad = 20 + indent * 20;
                out.push_str(&format!(
                    "<p style=\"margin:2px 0 2px {}px;\"><span style=\"color:#0052cc;font-weight:bold;\">{}.</span> ",
                    pad, number
                ));
                append_html_inline(&mut out, text, false);
                out.push_str("</p>");
            }
            WysiwygBlock::TaskItem {
                indent,
                checked,
                text,
            } => {
                let pad = 20 + indent * 20;
                let sym = if *checked { "&#9745;" } else { "&#9744;" };
                out.push_str(&format!(
                    "<p style=\"margin:2px 0 2px {}px;\"><span style=\"color:#0052cc;\">{}</span> ",
                    pad, sym
                ));
                append_html_inline(&mut out, text, *checked);
                out.push_str("</p>");
            }
            WysiwygBlock::Blockquote { text } => {
                out.push_str(
                    "<blockquote style=\"margin:6px 0;padding:6px 12px;border-left:3px solid #0052cc;background:#f4f7fc;color:#57606a;\">",
                );
                append_html_inline(&mut out, text, false);
                out.push_str("</blockquote>");
            }
            WysiwygBlock::Callout { kind, title, text } => {
                let (bg, fg) = match kind {
                    CalloutKind::Info => ("#e9f3ff", "#0052cc"),
                    CalloutKind::Tip => ("#e3fcef", "#00875a"),
                    CalloutKind::Warning => ("#fff7e2", "#bf6e00"),
                    CalloutKind::Note => ("#f3edff", "#6554c0"),
                };
                let hdr = if title.trim().is_empty() {
                    kind.label()
                } else {
                    title.trim()
                };
                out.push_str(&format!(
                    "<div style=\"margin:8px 0;padding:8px 12px;border-left:4px solid {fg};background:{bg};border-radius:4px;\"><strong style=\"color:{fg};\">{} {}</strong>",
                    html_escape(kind.icon()),
                    html_escape(hdr)
                ));
                if !text.is_empty() {
                    out.push_str("<div style=\"margin-top:4px;\">");
                    append_html_inline(&mut out, text, false);
                    out.push_str("</div>");
                }
                out.push_str("</div>");
            }
            WysiwygBlock::CodeBlock { code, .. } => {
                out.push_str(
                    "<pre style=\"background:#f3f5f8;border:1px solid #d0d7de;border-radius:4px;padding:8px 10px;font-family:Menlo,Consolas,monospace;font-size:12px;\"><code>",
                );
                out.push_str(&html_escape(code));
                out.push_str("</code></pre>");
            }
            WysiwygBlock::Table { headers, rows, .. } => {
                out.push_str(
                    "<table style=\"border-collapse:collapse;width:100%;margin:8px 0;font-size:13px;\"><thead><tr>",
                );
                for h in headers {
                    out.push_str(
                        "<th style=\"border:1px solid #d0d7de;background:#ebeef5;color:#0052cc;padding:6px 8px;text-align:left;\">",
                    );
                    append_html_inline(&mut out, h, false);
                    out.push_str("</th>");
                }
                out.push_str("</tr></thead><tbody>");
                for row in rows {
                    out.push_str("<tr>");
                    for cell in row {
                        out.push_str(
                            "<td style=\"border:1px solid #d0d7de;padding:5px 8px;\">",
                        );
                        append_html_inline(&mut out, cell, false);
                        out.push_str("</td>");
                    }
                    out.push_str("</tr>");
                }
                out.push_str("</tbody></table>");
            }
            WysiwygBlock::Image { alt, src } => {
                out.push_str(&format!(
                    "<p><img src=\"{}\" alt=\"{}\" style=\"max-width:100%;\"/></p>",
                    html_escape(src),
                    html_escape(alt)
                ));
            }
            WysiwygBlock::Divider => {
                out.push_str("<hr style=\"border:none;border-top:1px solid #d0d7de;margin:10px 0;\"/>");
            }
        }
    }
    out.push_str("</div>");
    out
}

fn append_html_inline(out: &mut String, text: &str, force_strike: bool) {
    let spans = parse_inline_spans(text);
    if spans.is_empty() {
        let esc = html_escape(text);
        if force_strike {
            out.push_str(&format!("<s>{}</s>", esc));
        } else {
            out.push_str(&esc);
        }
        return;
    }
    for sp in spans {
        if sp.text == "\n" {
            out.push_str("<br/>");
            continue;
        }
        let mut s = html_escape(&sp.text);
        if sp.code {
            s = format!(
                "<code style=\"background:#f3f5f8;color:#c42d4c;padding:1px 4px;border-radius:3px;font-family:Menlo,Consolas,monospace;font-size:0.9em;\">{}</code>",
                s
            );
        }
        if sp.bold {
            s = format!("<strong>{}</strong>", s);
        }
        if sp.italic {
            s = format!("<em>{}</em>", s);
        }
        if sp.strike || force_strike {
            s = format!("<s>{}</s>", s);
        }
        if let Some(ref url) = sp.link {
            s = format!(
                "<a href=\"{}\" style=\"color:#0052cc;text-decoration:underline;\">{}</a>",
                html_escape(url),
                s
            );
        }
        out.push_str(&s);
    }
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

// ---- Clean Plain Text Fallback ----

pub fn blocks_to_plain(blocks: &[WysiwygBlock]) -> String {
    let mut parts = Vec::new();
    for b in blocks {
        match b {
            WysiwygBlock::Heading { text, .. } | WysiwygBlock::Paragraph { text } => {
                parts.push(strip_inline_md(text));
            }
            WysiwygBlock::BulletItem { indent, text } => {
                parts.push(format!("{}• {}", "  ".repeat(*indent), strip_inline_md(text)));
            }
            WysiwygBlock::OrderedItem {
                indent,
                number,
                text,
            } => {
                parts.push(format!(
                    "{}{}. {}",
                    "  ".repeat(*indent),
                    number,
                    strip_inline_md(text)
                ));
            }
            WysiwygBlock::TaskItem {
                indent,
                checked,
                text,
            } => {
                let sym = if *checked { "☑" } else { "☐" };
                parts.push(format!(
                    "{}{} {}",
                    "  ".repeat(*indent),
                    sym,
                    strip_inline_md(text)
                ));
            }
            WysiwygBlock::Blockquote { text } => {
                parts.push(strip_inline_md(text));
            }
            WysiwygBlock::Callout { kind, title, text } => {
                let hdr = if title.trim().is_empty() {
                    kind.label()
                } else {
                    title.trim()
                };
                if text.is_empty() {
                    parts.push(format!("{} {}", kind.icon(), hdr));
                } else {
                    parts.push(format!("{} {}\n{}", kind.icon(), hdr, strip_inline_md(text)));
                }
            }
            WysiwygBlock::CodeBlock { code, .. } => parts.push(code.clone()),
            WysiwygBlock::Table { headers, rows, .. } => {
                let mut lines = vec![headers.join("\t")];
                for r in rows {
                    lines.push(r.join("\t"));
                }
                parts.push(lines.join("\n"));
            }
            WysiwygBlock::Image { alt, src } => {
                parts.push(if alt.is_empty() {
                    src.clone()
                } else {
                    alt.clone()
                });
            }
            WysiwygBlock::Divider => parts.push("---".to_string()),
        }
    }
    parts.join("\n")
}

fn strip_inline_md(s: &str) -> String {
    let spans = parse_inline_spans(s);
    if spans.is_empty() {
        return s.to_string();
    }
    spans.into_iter().map(|sp| sp.text).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_korean_markdown_to_valid_rtf_html_and_plain() {
        let md = "# 한글 제목\n\n이것은 **굵은 글씨**와 *기울임*, `코드`, [링크](https://example.com)입니다.\n\n- [x] 완료 항목\n\n> [!INFO] 안내\n> 중요 내용\n\n| 이름 | 값 |\n| --- | --- |\n| A | 1 |";
        let payload = markdown_to_rich_clipboard(md);

        assert!(payload.rtf.starts_with("{\\rtf1\\ansi\\ansicpg65001"));
        assert!(payload.rtf.ends_with('}'));
        // Contains Unicode escapes for Korean Hangul
        assert!(payload.rtf.contains("\\u-"));
        // Contains bold, italic, hyperlink, and RTF table controls
        assert!(payload.rtf.contains("\\b"));
        assert!(payload.rtf.contains("\\i"));
        assert!(payload.rtf.contains("HYPERLINK \"https://example.com\""));
        assert!(payload.rtf.contains("\\trowd"));
        assert!(payload.rtf.contains("\\cell"));
        assert!(payload.rtf.contains("\\row"));

        // Styled HTML checks
        assert!(payload.html.contains("<h1"));
        assert!(payload.html.contains("<strong>굵은 글씨</strong>"));
        assert!(payload.html.contains("<table"));

        // Clean plain text checks (no raw ** or #)
        assert!(payload.plain.contains("한글 제목"));
        assert!(payload.plain.contains("굵은 글씨"));
        assert!(!payload.plain.contains("**"));
    }
}
