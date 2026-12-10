use crate::theme::extra_syntaxes::build_extended_syntax_set;
use crate::theme::npp_theme::NppTheme;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId};
use std::collections::BTreeMap;
use std::path::Path;
use syntect::easy::HighlightLines;
use syntect::highlighting::{FontStyle, Style, Theme};
use syntect::parsing::{SyntaxReference, SyntaxSet};
use syntect::util::LinesWithEndings;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HighlightOverlay {
    Mark,
    SmartHighlight,
    StyleToken(u8), // 1..=5
    BraceMatch,
}

#[derive(Debug, Clone)]
pub struct OverlaySpan {
    pub start: usize, // byte offset in original text
    pub end: usize,   // byte offset in original text
    pub kind: HighlightOverlay,
}

pub struct SyntaxEngine {
    pub syntax_set: SyntaxSet,
}

impl SyntaxEngine {
    pub fn new() -> Self {
        Self {
            syntax_set: build_extended_syntax_set(),
        }
    }

    pub fn available_languages(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .syntax_set
            .syntaxes()
            .iter()
            .map(|s| s.name.clone())
            .collect();
        names.sort();
        names.dedup();
        names
    }

    pub fn popular_languages(&self) -> Vec<String> {
        let preferred = [
            "Rust",
            "Python",
            "TypeScript",
            "JavaScript",
            "Go",
            "Java",
            "Kotlin",
            "Swift",
            "C",
            "C++",
            "C#",
            "HTML",
            "CSS",
            "JSON",
            "YAML",
            "TOML",
            "INI",
            "SQL",
            "Bourne Again Shell (bash)",
            "PowerShell",
            "Dockerfile",
            "Markdown",
            "XML",
            "Protobuf",
            "GraphQL",
            "Terraform (HCL)",
            "Zig",
            "Dart",
            "Diff",
        ];
        preferred
            .iter()
            .filter_map(|&n| self.syntax_set.find_syntax_by_name(n).map(|s| s.name.clone()))
            .collect()
    }

    pub fn languages_by_letter(&self) -> BTreeMap<char, Vec<String>> {
        let mut map: BTreeMap<char, Vec<String>> = BTreeMap::new();
        for name in self.available_languages() {
            let ch = name
                .chars()
                .next()
                .map(|c| c.to_ascii_uppercase())
                .unwrap_or('#');
            let key = if ch.is_ascii_alphabetic() { ch } else { '#' };
            map.entry(key).or_default().push(name);
        }
        map
    }

    pub fn detect_language(&self, path: Option<&Path>, first_line: &str) -> String {
        if let Some(p) = path {
            if let Some(fname) = p.file_name().and_then(|f| f.to_str()) {
                let lower = fname.to_ascii_lowercase();
                if lower == "dockerfile" || lower.starts_with("dockerfile.") || lower == "containerfile" {
                    return self.resolve_name("Dockerfile");
                }
                if lower == "cmakelists.txt" {
                    return self.resolve_name("CMake");
                }
                if lower == "makefile" || lower == "gnumakefile" {
                    return self.resolve_name("Makefile");
                }
                if lower == "nginx.conf" {
                    return self.resolve_name("Nginx");
                }
                if lower == ".env" || lower.starts_with(".env.") || lower == ".editorconfig" {
                    return self.resolve_name("INI");
                }
                if lower == ".zshrc" || lower == ".bashrc" || lower == ".bash_profile" || lower == ".profile" {
                    return self.resolve_name("Bourne Again Shell (bash)");
                }
            }
            if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                let ext_l = ext.to_ascii_lowercase();
                // Prefer our dedicated modern grammars first
                let preferred = match ext_l.as_str() {
                    "ts" | "tsx" | "mts" | "cts" => Some("TypeScript"),
                    "toml" => Some("TOML"),
                    "ini" | "cfg" | "conf" | "env" | "properties" => Some("INI"),
                    "dockerfile" => Some("Dockerfile"),
                    "kt" | "kts" => Some("Kotlin"),
                    "swift" => Some("Swift"),
                    "ps1" | "psm1" | "psd1" => Some("PowerShell"),
                    "proto" => Some("Protobuf"),
                    "graphql" | "gql" => Some("GraphQL"),
                    "tf" | "tfvars" | "hcl" => Some("Terraform (HCL)"),
                    "zig" => Some("Zig"),
                    "dart" => Some("Dart"),
                    "cmake" => Some("CMake"),
                    "nginx" => Some("Nginx"),
                    "mjs" | "cjs" | "jsx" => Some("JavaScript"),
                    "yml" | "yaml" => Some("YAML"),
                    "jsonc" | "jsonl" => Some("JSON"),
                    "zsh" | "fish" | "bash" | "sh" => Some("Bourne Again Shell (bash)"),
                    "scss" | "less" => Some("CSS"),
                    "vue" | "svelte" => Some("HTML"),
                    "plist" | "xsd" | "xsl" | "svg" => Some("XML"),
                    _ => None,
                };
                if let Some(name) = preferred {
                    if let Some(syn) = self.syntax_set.find_syntax_by_name(name) {
                        return syn.name.clone();
                    }
                }
                if let Some(syn) = self.syntax_set.find_syntax_by_extension(&ext_l) {
                    return syn.name.clone();
                }
            }
        }
        if !first_line.is_empty() {
            if let Some(syn) = self.syntax_set.find_syntax_by_first_line(first_line) {
                return syn.name.clone();
            }
            if first_line.starts_with("#!") {
                let l = first_line.to_ascii_lowercase();
                if l.contains("python") {
                    return self.resolve_name("Python");
                }
                if l.contains("node") || l.contains("deno") || l.contains("bun") {
                    return self.resolve_name("JavaScript");
                }
                if l.contains("bash") || l.contains("zsh") || l.contains("/sh") {
                    return self.resolve_name("Bourne Again Shell (bash)");
                }
                if l.contains("ruby") {
                    return self.resolve_name("Ruby");
                }
            }
        }
        "Plain Text".to_string()
    }

    /// Heuristic language detection for unsaved buffers (`new 1`) based on buffer contents.
    pub fn detect_language_from_content(&self, text: &str) -> String {
        let trimmed = text.trim_start();
        if trimmed.is_empty() {
            return "Plain Text".to_string();
        }
        let first_line = trimmed.lines().next().unwrap_or("");
        let from_first = self.detect_language(None, first_line);
        if from_first != "Plain Text" {
            return from_first;
        }
        let head: String = trimmed.chars().take(1200).collect();
        let low = head.to_ascii_lowercase();

        if low.starts_with("<!doctype html") || low.starts_with("<html") {
            return self.resolve_name("HTML");
        }
        if low.starts_with("<?xml") {
            return self.resolve_name("XML");
        }
        if (trimmed.starts_with('{') || trimmed.starts_with('['))
            && serde_json::from_str::<serde_json::Value>(trimmed).is_ok()
        {
            return self.resolve_name("JSON");
        }
        if head.contains("fn main()") || head.contains("pub fn ") || head.contains("use std::") {
            return self.resolve_name("Rust");
        }
        if head.contains("interface ") && (head.contains(": string") || head.contains(": number")) {
            return self.resolve_name("TypeScript");
        }
        if head.contains("def ") && head.contains(':') && (head.contains("import ") || head.contains("return ")) {
            return self.resolve_name("Python");
        }
        if head.contains("package main") && head.contains("func ") {
            return self.resolve_name("Go");
        }
        if low.starts_with("from ") && (low.contains("\nrun ") || low.contains("\ncopy ") || low.contains("\nworkdir ")) {
            return self.resolve_name("Dockerfile");
        }
        if low.contains("select ") && low.contains(" from ") {
            return self.resolve_name("SQL");
        }
        if head.contains("#include <") || head.contains("#include \"") {
            return self.resolve_name("C++");
        }
        if head.starts_with("diff --git") || head.starts_with("--- ") && head.contains("\n+++ ") {
            return self.resolve_name("Diff");
        }
        "Plain Text".to_string()
    }

    fn resolve_name(&self, name: &str) -> String {
        self.syntax_set
            .find_syntax_by_name(name)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "Plain Text".to_string())
    }

    pub fn find_syntax(&self, language_name: &str) -> &SyntaxReference {
        self.syntax_set
            .find_syntax_by_name(language_name)
            .unwrap_or_else(|| self.syntax_set.find_syntax_plain_text())
    }

    pub fn comment_tokens(language: &str) -> (&'static str, Option<(&'static str, &'static str)>) {
        let l = language.to_ascii_lowercase();
        if l.contains("python")
            || l.contains("shell")
            || l.contains("bash")
            || l.contains("yaml")
            || l.contains("ruby")
            || l.contains("perl")
            || l.contains("makefile")
            || l.contains("toml")
            || l.contains("ini")
            || l.contains("dockerfile")
            || l.contains("powershell")
            || l.contains("graphql")
            || l.contains("cmake")
            || l.contains("nginx")
            || l.contains("terraform")
            || l.contains(" r")
            || l == "r"
        {
            ("# ", None)
        } else if l.contains("sql") || l.contains("lua") || l.contains("haskell") {
            ("-- ", Some(("/*", "*/")))
        } else if l.contains("html") || l.contains("xml") || l.contains("markdown") {
            ("<!-- ", Some(("<!-- ", " -->")))
        } else if l.contains("css") {
            ("/* ", Some(("/*", "*/")))
        } else if l.contains("lisp") || l.contains("clojure") || l.contains("asm") {
            ("; ", None)
        } else if l.contains("tex") || l.contains("matlab") || l.contains("erlang") {
            ("% ", None)
        } else if l.contains("batch") {
            ("REM ", None)
        } else {
            ("// ", Some(("/*", "*/")))
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn highlight_to_layout_job(
        &self,
        text: &str,
        language: &str,
        npp_theme: &NppTheme,
        syn_theme: &Theme,
        font_size: f32,
        line_height: Option<f32>,
        wrap_width: f32,
        overlays: &[OverlaySpan],
        show_ws: bool,
        show_eol: bool,
        eol_is_crlf: bool,
    ) -> LayoutJob {
        let mut job = LayoutJob::default();
        job.wrap.max_width = wrap_width;
        let font_id = FontId::monospace(font_size);
        let default_fg = npp_theme.editor_fg.to_color32();

        let use_syntect = text.len() <= 400_000 && language != "Plain Text";

        if !use_syntect {
            let base_fmt = TextFormat {
                font_id,
                color: default_fg,
                line_height,
                valign: egui::Align::Center,
                ..Default::default()
            };
            append_with_overlays_and_symbols(
                &mut job,
                text,
                0,
                base_fmt,
                overlays,
                npp_theme,
                show_ws,
                show_eol,
                eol_is_crlf,
            );
            return job;
        }

        let syntax = self.find_syntax(language);
        let mut h = HighlightLines::new(syntax, syn_theme);

        let mut byte_offset = 0usize;
        for line in LinesWithEndings::from(text) {
            match h.highlight_line(line, &self.syntax_set) {
                Ok(ranges) => {
                    for (style, slice) in ranges {
                        let fmt = syntect_style_to_egui(style, font_id.clone(), line_height);
                        append_with_overlays_and_symbols(
                            &mut job,
                            slice,
                            byte_offset,
                            fmt,
                            overlays,
                            npp_theme,
                            show_ws,
                            show_eol,
                            eol_is_crlf,
                        );
                        byte_offset += slice.len();
                    }
                }
                Err(_) => {
                    append_with_overlays_and_symbols(
                        &mut job,
                        line,
                        byte_offset,
                        TextFormat {
                            font_id: font_id.clone(),
                            color: default_fg,
                            line_height,
                            valign: egui::Align::Center,
                            ..Default::default()
                        },
                        overlays,
                        npp_theme,
                        show_ws,
                        show_eol,
                        eol_is_crlf,
                    );
                    byte_offset += line.len();
                }
            }
        }

        if text.is_empty() {
            job.append(
                "",
                0.0,
                TextFormat {
                    font_id,
                    color: default_fg,
                    line_height,
                    valign: egui::Align::Center,
                    ..Default::default()
                },
            );
        }

        job
    }

    pub fn export_html(
        &self,
        text: &str,
        language: &str,
        npp_theme: &NppTheme,
        syn_theme: &Theme,
        title: &str,
    ) -> String {
        let syntax = self.find_syntax(language);
        let bg = format!("#{}", npp_theme.editor_bg.to_hex());
        let fg = format!("#{}", npp_theme.editor_fg.to_hex());

        let mut html = format!(
            "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>{}</title>\
            <style>body{{background:{};color:{};font-family:Menlo,Consolas,monospace;font-size:13px;padding:16px;}}\
            pre{{margin:0;white-space:pre-wrap;}}</style></head><body><pre>",
            escape_html(title),
            bg,
            fg
        );

        let mut h = HighlightLines::new(syntax, syn_theme);
        for line in LinesWithEndings::from(text) {
            if let Ok(ranges) = h.highlight_line(line, &self.syntax_set) {
                for (style, slice) in ranges {
                    let c = style.foreground;
                    let weight = if style.font_style.contains(FontStyle::BOLD) {
                        ";font-weight:bold"
                    } else {
                        ""
                    };
                    let italic = if style.font_style.contains(FontStyle::ITALIC) {
                        ";font-style:italic"
                    } else {
                        ""
                    };
                    html.push_str(&format!(
                        "<span style=\"color:#{:02x}{:02x}{:02x}{}{}\">{}</span>",
                        c.r,
                        c.g,
                        c.b,
                        weight,
                        italic,
                        escape_html(slice)
                    ));
                }
            } else {
                html.push_str(&escape_html(line));
            }
        }
        html.push_str("</pre></body></html>");
        html
    }

    /// Print-ready HTML: white paper background, syntax colors from a light theme,
    /// optional line numbers, `@media print` page rules. Opens the system print dialog on load.
    pub fn export_print_html(
        &self,
        text: &str,
        language: &str,
        syn_theme: &Theme,
        title: &str,
        line_numbers: bool,
        font_size_pt: f32,
        tab_width: usize,
    ) -> String {
        let syntax = self.find_syntax(language);
        let mut h = HighlightLines::new(syntax, syn_theme);
        let mut body = String::with_capacity(text.len() * 2);
        let digits = text.lines().count().max(1).to_string().len();

        for (i, line) in LinesWithEndings::from(text).enumerate() {
            let mut cells = String::new();
            let ranges = h.highlight_line(line, &self.syntax_set).ok();
            match ranges {
                Some(ranges) => {
                    for (style, slice) in ranges {
                        let slice = slice.trim_end_matches(['\n', '\r']);
                        if slice.is_empty() {
                            continue;
                        }
                        let c = style.foreground;
                        let weight = if style.font_style.contains(FontStyle::BOLD) {
                            ";font-weight:bold"
                        } else {
                            ""
                        };
                        let italic = if style.font_style.contains(FontStyle::ITALIC) {
                            ";font-style:italic"
                        } else {
                            ""
                        };
                        cells.push_str(&format!(
                            "<span style=\"color:#{:02x}{:02x}{:02x}{}{}\">{}</span>",
                            c.r,
                            c.g,
                            c.b,
                            weight,
                            italic,
                            escape_html(slice)
                        ));
                    }
                }
                None => cells.push_str(&escape_html(line.trim_end_matches(['\n', '\r']))),
            }
            if cells.is_empty() {
                cells.push(' ');
            }
            if line_numbers {
                body.push_str(&format!(
                    "<div class=\"l\"><span class=\"n\">{:>w$}</span><span class=\"c\">{}</span></div>\n",
                    i + 1,
                    cells,
                    w = digits
                ));
            } else {
                body.push_str(&format!("<div class=\"l\"><span class=\"c\">{}</span></div>\n", cells));
            }
        }

        format!(
            "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>{title}</title>\
            <style>\
            @page{{margin:14mm 12mm;}}\
            body{{background:#fff;color:#111;font-family:Menlo,Consolas,'Courier New',monospace;\
            font-size:{fs}pt;line-height:1.35;margin:0;padding:16px;}}\
            h1.t{{font:600 11pt -apple-system,Helvetica,Arial,sans-serif;margin:0 0 10px;\
            padding-bottom:6px;border-bottom:1px solid #bbb;color:#333;}}\
            .l{{display:flex;white-space:pre-wrap;word-break:break-all;tab-size:{tab};-moz-tab-size:{tab};}}\
            .n{{flex:none;color:#888;text-align:right;padding-right:12px;margin-right:10px;\
            border-right:1px solid #ddd;min-width:{nw}ch;user-select:none;}}\
            .c{{flex:1;min-width:0;}}\
            .bar{{position:fixed;top:8px;right:12px;}}\
            .bar button{{font:13px -apple-system,Helvetica,sans-serif;padding:5px 14px;}}\
            @media print{{.bar{{display:none;}}body{{padding:0;}}.l{{break-inside:avoid;}}}}\
            </style></head><body>\
            <div class=\"bar\"><button onclick=\"window.print()\">Print</button></div>\
            <h1 class=\"t\">{title}</h1>\
            {body}\
            <script>window.addEventListener('load',function(){{setTimeout(function(){{window.print();}},350);}});</script>\
            </body></html>",
            title = escape_html(title),
            fs = font_size_pt,
            tab = tab_width.max(1),
            nw = digits,
            body = body,
        )
    }
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn syntect_style_to_egui(style: Style, font_id: FontId, line_height: Option<f32>) -> TextFormat {
    let fg = Color32::from_rgb(style.foreground.r, style.foreground.g, style.foreground.b);
    let italics = style.font_style.contains(FontStyle::ITALIC);
    let underline = if style.font_style.contains(FontStyle::UNDERLINE) {
        egui::Stroke::new(1.0_f32, fg)
    } else {
        egui::Stroke::NONE
    };
    TextFormat {
        font_id,
        color: fg,
        italics,
        underline,
        line_height,
        valign: egui::Align::Center,
        ..Default::default()
    }
}

pub fn overlay_bg_color(kind: HighlightOverlay, theme: &NppTheme) -> Color32 {
    match kind {
        HighlightOverlay::Mark => theme.mark_bg.to_color32_alpha(130),
        HighlightOverlay::SmartHighlight => theme.smart_highlight_bg.to_color32_alpha(105),
        HighlightOverlay::StyleToken(1) => Color32::from_rgba_unmultiplied(0, 210, 190, 95),
        HighlightOverlay::StyleToken(2) => Color32::from_rgba_unmultiplied(255, 155, 45, 105),
        HighlightOverlay::StyleToken(3) => Color32::from_rgba_unmultiplied(250, 225, 40, 105),
        HighlightOverlay::StyleToken(4) => Color32::from_rgba_unmultiplied(155, 115, 255, 110),
        HighlightOverlay::StyleToken(_) => Color32::from_rgba_unmultiplied(85, 215, 95, 100),
        HighlightOverlay::BraceMatch => theme.brace_bg.to_color32_alpha(150),
    }
}

fn render_visible_symbols(s: &str, show_ws: bool, show_eol: bool, eol_is_crlf: bool) -> String {
    if !show_ws && !show_eol {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            ' ' if show_ws => out.push('·'),
            '\t' if show_ws => out.push('»'),
            '\n' if show_eol => out.push_str(if eol_is_crlf { "↵\n" } else { "¬\n" }),
            _ => out.push(ch),
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn append_with_overlays_and_symbols(
    job: &mut LayoutJob,
    slice: &str,
    base_offset: usize,
    base_fmt: TextFormat,
    overlays: &[OverlaySpan],
    theme: &NppTheme,
    show_ws: bool,
    show_eol: bool,
    eol_is_crlf: bool,
) {
    if slice.is_empty() {
        return;
    }

    let slice_end = base_offset + slice.len();
    let mut relevant: Vec<&OverlaySpan> = overlays
        .iter()
        .filter(|ov| ov.start < slice_end && ov.end > base_offset)
        .collect();

    if relevant.is_empty() {
        if show_ws || show_eol {
            let disp = render_visible_symbols(slice, show_ws, show_eol, eol_is_crlf);
            job.append(&disp, 0.0, base_fmt);
        } else {
            job.append(slice, 0.0, base_fmt);
        }
        return;
    }

    relevant.sort_by_key(|ov| ov.start);

    let mut points = vec![base_offset, slice_end];
    for ov in &relevant {
        let s = ov.start.max(base_offset);
        let e = ov.end.min(slice_end);
        if slice.is_char_boundary(s - base_offset) {
            points.push(s);
        }
        if slice.is_char_boundary(e - base_offset) {
            points.push(e);
        }
    }
    points.sort_unstable();
    points.dedup();

    for win in points.windows(2) {
        let seg_s = win[0];
        let seg_e = win[1];
        if seg_s >= seg_e {
            continue;
        }
        let seg_text = &slice[(seg_s - base_offset)..(seg_e - base_offset)];
        let mut fmt = base_fmt.clone();
        for ov in &relevant {
            if ov.start <= seg_s && ov.end >= seg_e {
                fmt.background = overlay_bg_color(ov.kind, theme);
            }
        }
        if show_ws || show_eol {
            let disp = render_visible_symbols(seg_text, show_ws, show_eol, eol_is_crlf);
            job.append(&disp, 0.0, fmt);
        } else {
            job.append(seg_text, 0.0, fmt);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::npp_theme::builtin_dark_mode_default;
    use std::collections::HashSet;

    #[test]
    fn test_extended_languages_loaded_and_highlight_distinct_colors() {
        let engine = SyntaxEngine::new();
        let theme = builtin_dark_mode_default();
        let syn_theme = theme.to_syntect_theme();

        let samples: &[(&str, &str, &str)] = &[
            ("app.ts", "TypeScript", "export interface User { readonly id: number; name: string; } // comment\n"),
            ("Cargo.toml", "TOML", "[package]\nname = \"velopad\"\nversion = \"1.0.0\"\n"),
            ("Dockerfile", "Dockerfile", "# Build stage\nFROM rust:1-bookworm AS builder\nWORKDIR /app\nEXPOSE 8080\nRUN cargo build --release\n"),
            ("Main.kt", "Kotlin", "data class User(val id: Int, val name: String = \"Kim\")\n"),
            ("App.swift", "Swift", "struct App: View { let count: Int = 42 }\n"),
            ("service.proto", "Protobuf", "syntax = \"proto3\";\nmessage Ping { int32 id = 1; }\n"),
            ("main.tf", "Terraform (HCL)", "resource \"aws_s3_bucket\" \"b\" { count = 1 }\n"),
            ("main.zig", "Zig", "pub fn main() void { const x: u32 = 10; }\n"),
            ("main.rs", "Rust", "pub fn add(a: i32, b: i32) -> i32 { a + b } // sum\n"),
            ("script.py", "Python", "def greet(name: str) -> str:\n    return f\"hi {name}\"\n"),
        ];

        for &(fname, expected_lang, code) in samples {
            let detected = engine.detect_language(Some(Path::new(fname)), code);
            assert_eq!(detected, expected_lang, "Failed detection for {}", fname);

            let job = engine.highlight_to_layout_job(
                code,
                &detected,
                &theme,
                &syn_theme,
                14.0,
                None,
                f32::INFINITY,
                &[],
                false,
                false,
                false,
            );
            let distinct_colors: HashSet<Color32> =
                job.sections.iter().map(|s| s.format.color).collect();
            assert!(
                distinct_colors.len() >= 3,
                "Expected >=3 distinct syntax colors for {}, got {}",
                expected_lang,
                distinct_colors.len()
            );
        }
    }

    #[test]
    fn test_content_heuristic_detection() {
        let engine = SyntaxEngine::new();
        assert_eq!(engine.detect_language_from_content("{\"a\": 1, \"b\": true}"), "JSON");
        assert_eq!(engine.detect_language_from_content("fn main() {\n    println!(\"hi\");\n}"), "Rust");
        assert_eq!(engine.detect_language_from_content("SELECT id, name FROM users WHERE id = 1;"), "SQL");
        assert_eq!(engine.detect_language_from_content("<!DOCTYPE html><html></html>"), "HTML");
    }
}
