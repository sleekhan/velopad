//! Unified Confluence-style Markdown WYSIWYG Editor UI for VeloPad.
//!
//! Uses a single unified `egui::TextEdit::multiline` backed directly by `doc.text`
//! with a 1:1 character-aligned Live Markdown `LayoutJob` + Confluence visual
//! decorations (left bars for quotes & Info/Tip/Warning/Note callout panels,
//! H1 underlines, clickable task checkboxes) + embedded Image & Mermaid live
//! preview. Because the entire document lives in one `TextEdit`, multi-line drag
//! selection, `Shift+Up/Down`, `Cmd+A`, copy/cut/paste, arrow-key navigation,
//! Undo/Redo, and macOS Korean IME all work 100% natively.

use crate::core::document::Document;
use crate::core::mermaid::parse_mermaid;
use crate::core::wysiwyg::{
    current_line_style_label, extract_document_media, insert_block_at_cursor,
    insert_markdown_link, line_byte_range_for_selection, toggle_inline_wrap, toggle_lines_prefix,
    toggle_task_checkbox_on_line, CalloutKind, DocumentMedia, LinePrefixKind,
};
use crate::i18n::{tx, UiLang};
use crate::theme::npp_theme::NppTheme;
use crate::theme::syntax::SyntaxEngine;
use crate::ui::preview::render_mermaid_card;
use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use egui::{
    pos2, vec2, Color32, ColorImage, FontFamily, FontId, Frame, Id, Key, Margin, Modifiers,
    RichText, Rounding, ScrollArea, Sense, Stroke, TextEdit, TextureHandle, TextureOptions, Ui,
    Vec2,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use syntect::highlighting::Theme as SynTheme;

/// Result actions emitted by the WYSIWYG editor pane back to `VeloPadApp`.
pub struct WysiwygAction {
    pub switch_to_source: bool,
    pub export_html: bool,
    pub modified: bool,
}

enum CachedImage {
    Loaded {
        texture: TextureHandle,
        size: Vec2,
    },
    Failed(String),
}

/// Persistent UI state for the unified Confluence-style WYSIWYG editor.
pub struct WysiwygState {
    /// Last known `(primary_char, secondary_char)` selection range inside the unified editor.
    pub selection: Option<(usize, usize)>,
    pub pending_focus: bool,
    pub pending_cursor_range: Option<(usize, usize)>,
    pub zoom: f32,
    pub show_link_popup: bool,
    pub link_label: String,
    pub link_url: String,
    pub show_image_popup: bool,
    pub image_alt: String,
    pub image_src: String,
    pub show_slash_bar: bool,
    pub last_undo_push: Option<Instant>,
    image_cache: HashMap<String, CachedImage>,
}

impl Default for WysiwygState {
    fn default() -> Self {
        Self {
            selection: None,
            pending_focus: false,
            pending_cursor_range: None,
            zoom: 1.0,
            show_link_popup: false,
            link_label: String::new(),
            link_url: "https://".to_string(),
            show_image_popup: false,
            image_alt: String::new(),
            image_src: String::new(),
            show_slash_bar: false,
            last_undo_push: None,
            image_cache: HashMap::new(),
        }
    }
}

impl WysiwygState {
    /// Trigger Bold (`⌘B`) from global shortcut dispatch while in WYSIWYG mode.
    pub fn trigger_bold(&mut self, doc: &mut Document) {
        if doc.read_only {
            return;
        }
        doc.push_undo();
        self.last_undo_push = Some(Instant::now());
        let new_sel = toggle_inline_wrap(&mut doc.text, self.selection, "**", "bold");
        doc.update_dirty();
        self.selection = Some(new_sel);
        self.pending_focus = true;
        self.pending_cursor_range = Some(new_sel);
    }

    fn apply_inline_format(&mut self, doc: &mut Document, marker: &str, placeholder: &str) {
        if doc.read_only {
            return;
        }
        doc.push_undo();
        self.last_undo_push = Some(Instant::now());
        let new_sel = toggle_inline_wrap(&mut doc.text, self.selection, marker, placeholder);
        doc.update_dirty();
        self.selection = Some(new_sel);
        self.pending_focus = true;
        self.pending_cursor_range = Some(new_sel);
    }

    fn apply_line_prefix(&mut self, doc: &mut Document, kind: LinePrefixKind) {
        if doc.read_only {
            return;
        }
        doc.push_undo();
        self.last_undo_push = Some(Instant::now());
        let new_sel = toggle_lines_prefix(&mut doc.text, self.selection, kind);
        doc.update_dirty();
        self.selection = Some(new_sel);
        self.pending_focus = true;
        self.pending_cursor_range = Some(new_sel);
    }

    fn insert_snippet(&mut self, doc: &mut Document, snippet: &str) {
        if doc.read_only {
            return;
        }
        doc.push_undo();
        self.last_undo_push = Some(Instant::now());
        let new_sel = insert_block_at_cursor(&mut doc.text, self.selection, snippet);
        doc.update_dirty();
        self.selection = Some(new_sel);
        self.pending_focus = true;
        self.pending_cursor_range = Some(new_sel);
    }

    fn replace_slash_line_with(&mut self, doc: &mut Document, snippet: &str) {
        if doc.read_only {
            return;
        }
        doc.push_undo();
        self.last_undo_push = Some(Instant::now());
        let (start_b, end_b) = line_byte_range_for_selection(&doc.text, self.selection);
        let start_c = doc.text[..start_b].chars().count();
        doc.text.replace_range(start_b..end_b, snippet);
        let end_c = start_c + snippet.chars().count();
        doc.update_dirty();
        self.selection = Some((end_c, end_c));
        self.pending_focus = true;
        self.pending_cursor_range = Some((end_c, end_c));
        self.show_slash_bar = false;
    }

    fn get_or_load_image(
        &mut self,
        ctx: &egui::Context,
        src: &str,
        doc_dir: Option<&Path>,
    ) -> &CachedImage {
        let resolved = resolve_image_path(src, doc_dir);
        let cache_key = resolved
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| src.to_string());

        if !self.image_cache.contains_key(&cache_key) {
            let entry = if src.starts_with("http://") || src.starts_with("https://") {
                CachedImage::Failed("Remote image URL".to_string())
            } else if let Some(path) = resolved {
                match load_image_texture(ctx, &path, &cache_key) {
                    Ok((texture, size)) => CachedImage::Loaded { texture, size },
                    Err(e) => CachedImage::Failed(e),
                }
            } else {
                CachedImage::Failed(format!("File not found: {}", src))
            };
            self.image_cache.insert(cache_key.clone(), entry);
        }
        self.image_cache.get(&cache_key).unwrap()
    }
}

/// Render the unified Confluence-style WYSIWYG editor pane.
#[allow(clippy::too_many_arguments)]
pub fn render_wysiwyg_editor(
    ui: &mut Ui,
    doc: &mut Document,
    state: &mut WysiwygState,
    theme: &NppTheme,
    syntax: &SyntaxEngine,
    syn_theme: &SynTheme,
    lang: UiLang,
) -> WysiwygAction {
    let mut action = WysiwygAction {
        switch_to_source: false,
        export_html: false,
        modified: false,
    };

    let bg = theme.editor_bg.to_color32();
    let fg = theme.editor_fg.to_color32();
    let accent = theme.tab_accent.to_color32();
    let border = theme.border_color.to_color32();
    let muted = theme.text_muted.to_color32();
    let toolbar_bg = theme.tab_bar_bg.to_color32();
    let is_dark = theme.is_dark;
    let read_only = doc.read_only;
    let doc_dir: Option<PathBuf> = doc
        .path
        .as_ref()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));

    // Handle WYSIWYG inline formatting keyboard shortcuts (Cmd+I, Shift+Cmd+X, Cmd+K; Cmd+B via app.rs)
    if !read_only {
        let mut fmt_req: Option<(&str, &str)> = None;
        let mut open_link = false;
        ui.ctx().input_mut(|i| {
            let cmd = i.modifiers.command;
            let shift = i.modifiers.shift;
            if cmd && !shift && i.consume_key(Modifiers::COMMAND, Key::I) {
                fmt_req = Some(("*", "italic"));
            } else if cmd && shift && i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::X) {
                fmt_req = Some(("~~", "strikethrough"));
            } else if cmd && !shift && i.consume_key(Modifiers::COMMAND, Key::K) {
                open_link = true;
            }
        });
        if let Some((marker, placeholder)) = fmt_req {
            state.apply_inline_format(doc, marker, placeholder);
            action.modified = true;
        }
        if open_link {
            state.show_link_popup = true;
            state.show_image_popup = false;
        }
    }

    let cursor_c = state
        .selection
        .map(|(a, _)| a)
        .unwrap_or_else(|| doc.text.chars().count());
    let active_style_label = current_line_style_label(&doc.text, cursor_c);

    // ---- 1. Confluence-style Rich Formatting Toolbar ----
    Frame::none()
        .fill(toolbar_bg)
        .inner_margin(Margin::symmetric(12.0, 6.0))
        .stroke(Stroke::new(0.5_f32, border))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                ui.spacing_mut().button_padding = vec2(7.0, 3.0);

                // Block style dropdown
                egui::ComboBox::from_id_salt("wysiwyg_block_style")
                    .selected_text(RichText::new(active_style_label).size(12.0).color(fg))
                    .width(116.0)
                    .show_ui(ui, |ui| {
                        let styles = [
                            ("Normal text", Some(LinePrefixKind::Normal), None),
                            ("Heading 1", Some(LinePrefixKind::Heading(1)), None),
                            ("Heading 2", Some(LinePrefixKind::Heading(2)), None),
                            ("Heading 3", Some(LinePrefixKind::Heading(3)), None),
                            ("Heading 4", Some(LinePrefixKind::Heading(4)), None),
                            ("Quote", Some(LinePrefixKind::Quote), None),
                            ("Code block", None, Some("```\n\n```")),
                            ("ℹ Info panel", None, Some("> [!INFO] Info\n> ")),
                            ("✔ Tip panel", None, Some("> [!TIP] Tip\n> ")),
                            ("⚠ Warning panel", None, Some("> [!WARNING] Warning\n> ")),
                            ("✎ Note panel", None, Some("> [!NOTE] Note\n> ")),
                        ];
                        for (label, prefix_opt, snippet_opt) in styles {
                            if ui
                                .selectable_label(active_style_label == label, label)
                                .clicked()
                                && !read_only
                            {
                                if let Some(kind) = prefix_opt {
                                    state.apply_line_prefix(doc, kind);
                                } else if let Some(snip) = snippet_opt {
                                    state.insert_snippet(doc, snip);
                                }
                                action.modified = true;
                            }
                        }
                    });

                toolbar_vsep(ui, border);

                // Inline formatting buttons
                if fmt_btn(ui, "B", true, false, false, accent, fg, "Bold (⌘B)").clicked()
                    && !read_only
                {
                    state.apply_inline_format(doc, "**", "bold");
                    action.modified = true;
                }
                if fmt_btn(ui, "I", false, true, false, accent, fg, "Italic (⌘I)").clicked()
                    && !read_only
                {
                    state.apply_inline_format(doc, "*", "italic");
                    action.modified = true;
                }
                if fmt_btn(
                    ui,
                    "S",
                    false,
                    false,
                    true,
                    accent,
                    fg,
                    "Strikethrough (⇧⌘X)",
                )
                .clicked()
                    && !read_only
                {
                    state.apply_inline_format(doc, "~~", "strikethrough");
                    action.modified = true;
                }
                if pill_btn(ui, "</>", false, accent, fg, tx(lang, "Inline Code")).clicked()
                    && !read_only
                {
                    state.apply_inline_format(doc, "`", "code");
                    action.modified = true;
                }
                if pill_btn(
                    ui,
                    "Link",
                    state.show_link_popup,
                    accent,
                    fg,
                    "Insert Link (⌘K)",
                )
                .clicked()
                    && !read_only
                {
                    state.show_link_popup = !state.show_link_popup;
                    if state.show_link_popup {
                        state.show_image_popup = false;
                    }
                }

                toolbar_vsep(ui, border);

                // Multi-line List & Task toggles
                let is_bullet = active_style_label == "Bullet list";
                let is_ordered = active_style_label == "Numbered list";
                let is_task = active_style_label == "Task list";

                if pill_btn(ui, "• List", is_bullet, accent, fg, tx(lang, "Bullet List")).clicked()
                    && !read_only
                {
                    state.apply_line_prefix(doc, LinePrefixKind::Bullet);
                    action.modified = true;
                }
                if pill_btn(
                    ui,
                    "1. List",
                    is_ordered,
                    accent,
                    fg,
                    tx(lang, "Numbered List"),
                )
                .clicked()
                    && !read_only
                {
                    state.apply_line_prefix(doc, LinePrefixKind::Ordered);
                    action.modified = true;
                }
                if pill_btn(ui, "☑ Task", is_task, accent, fg, tx(lang, "Task List")).clicked()
                    && !read_only
                {
                    state.apply_line_prefix(doc, LinePrefixKind::Task);
                    action.modified = true;
                }

                toolbar_vsep(ui, border);

                // Insert Confluence elements
                if pill_btn(
                    ui,
                    "+ Image",
                    state.show_image_popup,
                    accent,
                    fg,
                    tx(lang, "Insert Image"),
                )
                .clicked()
                    && !read_only
                {
                    state.show_image_popup = !state.show_image_popup;
                    if state.show_image_popup {
                        state.show_link_popup = false;
                    }
                }
                if pill_btn(ui, "+ Table", false, accent, fg, tx(lang, "Insert Table")).clicked()
                    && !read_only
                {
                    state.insert_snippet(
                        doc,
                        "| Column 1 | Column 2 | Column 3 |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |",
                    );
                    action.modified = true;
                }
                if pill_btn(ui, "+ Code", false, accent, fg, tx(lang, "Insert Code Block"))
                    .clicked()
                    && !read_only
                {
                    state.insert_snippet(doc, "```\n\n```");
                    action.modified = true;
                }
                ui.menu_button(RichText::new("+ Panel ▾").size(11.8).color(fg), |ui| {
                    for &kind in CalloutKind::all() {
                        if ui
                            .button(format!("{}  {} Panel", kind.icon(), kind.label()))
                            .clicked()
                            && !read_only
                        {
                            let snip = format!("> [!{}] {}\n> ", kind.tag(), kind.label());
                            state.insert_snippet(doc, &snip);
                            action.modified = true;
                            ui.close_menu();
                        }
                    }
                    ui.separator();
                    if ui.button("◇  Mermaid Diagram").clicked() && !read_only {
                        state.insert_snippet(
                            doc,
                            "```mermaid\nflowchart LR\n    A[Start] --> B[Process]\n    B --> C[Done]\n```",
                        );
                        action.modified = true;
                        ui.close_menu();
                    }
                    if ui.button("―  Divider").clicked() && !read_only {
                        state.insert_snippet(doc, "---");
                        action.modified = true;
                        ui.close_menu();
                    }
                });

                // Right-aligned controls: Zoom, HTML Export, Source Mode
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    if pill_btn(
                        ui,
                        tx(lang, "Source"),
                        false,
                        accent,
                        fg,
                        tx(lang, "Switch to Markdown Source"),
                    )
                    .clicked()
                    {
                        action.switch_to_source = true;
                    }
                    if pill_btn(
                        ui,
                        "HTML",
                        false,
                        accent,
                        fg,
                        tx(lang, "Export Preview as HTML"),
                    )
                    .clicked()
                    {
                        action.export_html = true;
                    }
                    toolbar_vsep(ui, border);
                    if ui.small_button("+").clicked() {
                        state.zoom = (state.zoom + 0.1).min(2.0);
                    }
                    ui.label(
                        RichText::new(format!("{}%", (state.zoom * 100.0).round() as i32))
                            .size(11.0)
                            .color(muted),
                    );
                    if ui.small_button("-").clicked() {
                        state.zoom = (state.zoom - 0.1).max(0.7);
                    }
                });
            });
        });

    // Optional inline Link insertion bar
    if state.show_link_popup && !read_only {
        Frame::none()
            .fill(theme.chrome_bg.to_color32())
            .inner_margin(Margin::symmetric(14.0, 6.0))
            .stroke(Stroke::new(0.5_f32, border))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Link").strong().size(12.0).color(accent));
                    ui.label(RichText::new("Text:").size(11.5).color(muted));
                    ui.add(
                        TextEdit::singleline(&mut state.link_label)
                            .desired_width(140.0)
                            .hint_text("Link text"),
                    );
                    ui.label(RichText::new("URL:").size(11.5).color(muted));
                    let url_resp = ui.add(
                        TextEdit::singleline(&mut state.link_url)
                            .desired_width(240.0)
                            .hint_text("https://..."),
                    );
                    let submit = ui.button("Insert").clicked()
                        || (url_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
                    if submit {
                        let lbl = if state.link_label.trim().is_empty() {
                            "link"
                        } else {
                            state.link_label.trim()
                        };
                        let url = if state.link_url.trim().is_empty() {
                            "https://example.com"
                        } else {
                            state.link_url.trim()
                        };
                        doc.push_undo();
                        let sel = insert_markdown_link(&mut doc.text, state.selection, lbl, url);
                        doc.update_dirty();
                        state.selection = Some(sel);
                        state.pending_focus = true;
                        state.pending_cursor_range = Some(sel);
                        state.show_link_popup = false;
                        state.link_label.clear();
                        action.modified = true;
                    }
                    if ui.small_button("×").clicked() {
                        state.show_link_popup = false;
                    }
                });
            });
    }

    // Optional inline Image insertion bar (local file picker or URL)
    if state.show_image_popup && !read_only {
        Frame::none()
            .fill(theme.chrome_bg.to_color32())
            .inner_margin(Margin::symmetric(14.0, 6.0))
            .stroke(Stroke::new(0.5_f32, border))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(tx(lang, "Insert Image"))
                            .strong()
                            .size(12.0)
                            .color(accent),
                    );
                    if ui.button(tx(lang, "Browse...")).clicked() {
                        if let Some(picked) = pick_image_file(doc_dir.as_deref()) {
                            let display_src = format_image_src(&picked, doc_dir.as_deref());
                            if state.image_alt.trim().is_empty() {
                                if let Some(stem) = picked.file_stem().and_then(|s| s.to_str()) {
                                    state.image_alt = stem.to_string();
                                }
                            }
                            state.image_src = display_src;
                        }
                    }
                    ui.label(RichText::new("Path / URL:").size(11.5).color(muted));
                    let src_resp = ui.add(
                        TextEdit::singleline(&mut state.image_src)
                            .desired_width(240.0)
                            .hint_text("/path/to/image.png or https://..."),
                    );
                    ui.label(RichText::new("Alt:").size(11.5).color(muted));
                    ui.add(
                        TextEdit::singleline(&mut state.image_alt)
                            .desired_width(130.0)
                            .hint_text("Caption"),
                    );
                    let submit = ui.button("Insert").clicked()
                        || (src_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
                    if submit && !state.image_src.trim().is_empty() {
                        let alt = state.image_alt.trim();
                        let src = state.image_src.trim();
                        let md_img = if src.contains(' ') {
                            format!("![{}](<{}>)", alt, src)
                        } else {
                            format!("![{}]({})", alt, src)
                        };
                        state.insert_snippet(doc, &md_img);
                        state.show_image_popup = false;
                        state.image_src.clear();
                        state.image_alt.clear();
                        action.modified = true;
                    }
                    if ui.small_button("×").clicked() {
                        state.show_image_popup = false;
                    }
                });
            });
    }

    // Optional Slash Command bar (appears when current line starts with `/`)
    if state.show_slash_bar && !read_only {
        let (lb, rb) = line_byte_range_for_selection(&doc.text, state.selection);
        let slash_query = doc.text[lb..rb]
            .trim()
            .strip_prefix('/')
            .unwrap_or("")
            .to_ascii_lowercase();
        if render_slash_bar(ui, &slash_query, theme, state, doc) {
            action.modified = true;
        }
    }

    // ---- 2. Unified Multi-Line Live-Styled WYSIWYG Document Canvas ----
    let editor_id = Id::new(("velopad_wysiwyg_unified_editor", doc.id));
    let base_sz = 14.5 * state.zoom;
    let zoom = state.zoom;

    // Detect if Enter was pressed without Shift & without active IME preedit for smart list continuation
    let mut smart_enter_list_prefix: Option<String> = None;
    let mut smart_enter_clear_empty_line = false;
    let is_focused = ui.memory(|m| m.has_focus(editor_id));
    if is_focused && !read_only {
        let mut enter_non_ime = false;
        ui.ctx().input(|i| {
            let has_active_ime_preedit = i.events.iter().any(|ev| {
                matches!(ev, egui::Event::Ime(egui::ImeEvent::Preedit(s)) if !s.is_empty())
            }) && !i.events.iter().any(|ev| {
                matches!(
                    ev,
                    egui::Event::Ime(egui::ImeEvent::Commit(_) | egui::ImeEvent::Disabled)
                )
            });
            if !has_active_ime_preedit && !i.modifiers.shift && i.key_pressed(Key::Enter) {
                enter_non_ime = true;
            }
        });
        if enter_non_ime {
            let (lb, rb) = line_byte_range_for_selection(&doc.text, state.selection);
            let line = &doc.text[lb..rb];
            if let Some((cont, is_empty_item)) = detect_list_continuation(line) {
                if is_empty_item {
                    smart_enter_clear_empty_line = true;
                } else {
                    smart_enter_list_prefix = Some(cont);
                }
            }
        }
    }

    let mut toggle_checkbox_line: Option<usize> = None;

    Frame::none()
        .fill(bg)
        .inner_margin(Margin::symmetric(0.0, 0.0))
        .show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            ScrollArea::vertical()
                .id_salt("velopad_wysiwyg_canvas_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let total_w = ui.available_width();
                    let left_gutter = 28.0;
                    let right_pad = 24.0;
                    let editor_w = (total_w - left_gutter - right_pad).max(280.0);

                    ui.add_space(14.0);

                    let pre_text_len = doc.text.len();
                    let mut layouter = |ui: &Ui, s: &str, wrap_width: f32| {
                        let mut job = build_document_wysiwyg_job(
                            s,
                            base_sz,
                            zoom,
                            fg,
                            accent,
                            muted,
                            is_dark,
                            syntax,
                            syn_theme,
                        );
                        job.wrap.max_width = wrap_width;
                        ui.fonts(|f| f.layout_job(job))
                    };

                    ui.horizontal_top(|ui| {
                        let (gutter_rect, _) =
                            ui.allocate_exact_size(vec2(left_gutter, 10.0), Sense::hover());

                        let out = TextEdit::multiline(&mut doc.text)
                            .id(editor_id)
                            .frame(false)
                            .interactive(!read_only)
                            .desired_rows(18)
                            .desired_width(editor_w)
                            .layouter(&mut layouter)
                            .hint_text(tx(
                                lang,
                                "Type '/' for commands, or start writing Markdown...",
                            ))
                            .show(ui);

                        // Paint Confluence visual decorations (callout/quote left bars, H1 rule, clickable task checkboxes)
                        paint_confluence_decorations(
                            ui,
                            &doc.text,
                            &out.galley,
                            out.galley_pos,
                            gutter_rect.left(),
                            editor_w,
                            accent,
                            border,
                            is_dark,
                            read_only,
                            &mut toggle_checkbox_line,
                        );

                        if state.pending_focus {
                            out.response.request_focus();
                            state.pending_focus = false;
                            if let Some((start_c, end_c)) = state.pending_cursor_range.take() {
                                let mut te_state = out.state.clone();
                                te_state.cursor.set_char_range(Some(CCursorRange::two(
                                    CCursor::new(start_c),
                                    CCursor::new(end_c),
                                )));
                                te_state.store(ui.ctx(), out.response.id);
                            }
                        }

                        if out.response.has_focus() {
                            if let Some(r) = out.cursor_range {
                                state.selection =
                                    Some((r.primary.ccursor.index, r.secondary.ccursor.index));
                            }
                        }

                        if out.response.changed() {
                            let now = Instant::now();
                            let should_push = state
                                .last_undo_push
                                .map(|t| now.duration_since(t) > Duration::from_millis(800))
                                .unwrap_or(true);
                            if should_push && doc.text.len() != pre_text_len {
                                state.last_undo_push = Some(now);
                            }

                            // Smart list continuation after native Enter
                            if let Some(prefix) = smart_enter_list_prefix.take() {
                                if let Some(r) = out.cursor_range {
                                    let cur_c = r.primary.ccursor.index;
                                    let b = char_to_byte_idx_local(&doc.text, cur_c);
                                    if b > 0 && doc.text.as_bytes()[b - 1] == b'\n' {
                                        doc.text.insert_str(b, &prefix);
                                        let next_c = cur_c + prefix.chars().count();
                                        let mut te_state = out.state.clone();
                                        te_state.cursor.set_char_range(Some(CCursorRange::one(
                                            CCursor::new(next_c),
                                        )));
                                        te_state.store(ui.ctx(), out.response.id);
                                        state.selection = Some((next_c, next_c));
                                    }
                                }
                            } else if smart_enter_clear_empty_line {
                                // User hit Enter on an empty list item -> exit the list cleanly
                                if let Some(r) = out.cursor_range {
                                    let cur_c = r.primary.ccursor.index;
                                    let b = char_to_byte_idx_local(&doc.text, cur_c);
                                    if b > 0 && doc.text.as_bytes()[b - 1] == b'\n' {
                                        let prev_end = b - 1;
                                        let prev_start = doc.text[..prev_end]
                                            .rfind('\n')
                                            .map(|i| i + 1)
                                            .unwrap_or(0);
                                        doc.text.replace_range(prev_start..b, "");
                                        let next_c = doc.text[..prev_start].chars().count();
                                        let mut te_state = out.state.clone();
                                        te_state.cursor.set_char_range(Some(CCursorRange::one(
                                            CCursor::new(next_c),
                                        )));
                                        te_state.store(ui.ctx(), out.response.id);
                                        state.selection = Some((next_c, next_c));
                                    }
                                }
                            }

                            // Open/close slash command bar when current line starts with `/`
                            let (lb, rb) = line_byte_range_for_selection(&doc.text, state.selection);
                            let cur_line = doc.text[lb..rb].trim();
                            state.show_slash_bar = cur_line.starts_with('/')
                                && !cur_line.contains(' ')
                                && cur_line.len() <= 20;

                            doc.update_dirty();
                            action.modified = true;
                        }
                    });

                    // ---- 3. Live Embedded Media Section (Images & Mermaid Diagrams) ----
                    let media = extract_document_media(&doc.text);
                    if !media.is_empty() {
                        ui.add_space(16.0);
                        ui.horizontal(|ui| {
                            ui.add_space(left_gutter);
                            ui.vertical(|ui| {
                                ui.set_width(editor_w);
                                ui.separator();
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new("Embedded Media (Images & Mermaid)")
                                        .strong()
                                        .size(12.0)
                                        .color(muted),
                                );
                                ui.add_space(8.0);

                                let max_img_w = editor_w.min(760.0);
                                let max_img_h = 420.0 * zoom;
                                let card_bg = if is_dark {
                                    Color32::from_rgb(24, 26, 33)
                                } else {
                                    Color32::from_rgb(246, 248, 252)
                                };

                                for item in media {
                                    match item {
                                        DocumentMedia::Image { alt, src, .. } => {
                                            Frame::none()
                                                .fill(card_bg)
                                                .rounding(Rounding::same(6.0))
                                                .stroke(Stroke::new(1.0_f32, border))
                                                .inner_margin(Margin::symmetric(10.0, 10.0))
                                                .show(ui, |ui| {
                                                    let cached = state.get_or_load_image(
                                                        ui.ctx(),
                                                        &src,
                                                        doc_dir.as_deref(),
                                                    );
                                                    match cached {
                                                        CachedImage::Loaded { texture, size } => {
                                                            let mut disp = *size * zoom;
                                                            if disp.x > max_img_w {
                                                                disp *= max_img_w / disp.x;
                                                            }
                                                            if disp.y > max_img_h {
                                                                disp *= max_img_h / disp.y;
                                                            }
                                                            ui.add(
                                                                egui::Image::new((
                                                                    texture.id(),
                                                                    disp,
                                                                ))
                                                                .rounding(Rounding::same(4.0)),
                                                            );
                                                        }
                                                        CachedImage::Failed(msg) => {
                                                            ui.horizontal(|ui| {
                                                                ui.label(
                                                                    RichText::new("🖼")
                                                                        .size(16.0)
                                                                        .color(accent),
                                                                );
                                                                ui.label(
                                                                    RichText::new(&src)
                                                                        .size(12.0)
                                                                        .color(accent),
                                                                );
                                                                ui.label(
                                                                    RichText::new(msg)
                                                                        .size(11.0)
                                                                        .color(muted),
                                                                );
                                                            });
                                                        }
                                                    }
                                                    if !alt.is_empty() {
                                                        ui.add_space(4.0);
                                                        ui.label(
                                                            RichText::new(&alt)
                                                                .size(12.0 * zoom)
                                                                .color(muted),
                                                        );
                                                    }
                                                });
                                            ui.add_space(8.0);
                                        }
                                        DocumentMedia::Mermaid { code, .. } => {
                                            let diagram = parse_mermaid(&code);
                                            render_mermaid_card(ui, &diagram, theme, zoom);
                                            ui.add_space(8.0);
                                        }
                                    }
                                }
                            });
                        });
                    }

                    ui.add_space(40.0);
                });
        });

    if let Some(line_idx) = toggle_checkbox_line {
        if !read_only {
            doc.push_undo();
            if toggle_task_checkbox_on_line(&mut doc.text, line_idx) {
                doc.update_dirty();
                action.modified = true;
            }
        }
    }

    action
}

// ---- Slash Command Bar ----

fn render_slash_bar(
    ui: &mut Ui,
    query: &str,
    theme: &NppTheme,
    state: &mut WysiwygState,
    doc: &mut Document,
) -> bool {
    let mut modified = false;
    let bg = theme.chrome_bg.to_color32();
    let fg = theme.editor_fg.to_color32();
    let accent = theme.tab_accent.to_color32();
    let border = theme.border_color.to_color32();
    let muted = theme.text_muted.to_color32();

    let items: &[(&str, &str, &str, Option<&str>)] = &[
        ("H1", "Heading 1", "h1 title", Some("# ")),
        ("H2", "Heading 2", "h2 subtitle", Some("## ")),
        ("H3", "Heading 3", "h3 section", Some("### ")),
        ("•", "Bullet", "bullet list", Some("- ")),
        ("1.", "Numbered", "number ordered", Some("1. ")),
        ("☑", "Task", "todo check", Some("- [ ] ")),
        ("❝", "Quote", "quote blockquote", Some("> ")),
        ("ℹ", "Info", "info callout panel", Some("> [!INFO] Info\n> ")),
        ("✔", "Tip", "tip callout panel", Some("> [!TIP] Tip\n> ")),
        ("⚠", "Warning", "warning alert panel", Some("> [!WARNING] Warning\n> ")),
        ("✎", "Note", "note callout panel", Some("> [!NOTE] Note\n> ")),
        ("</>", "Code", "code snippet", Some("```\n\n```")),
        ("⊞", "Table", "table grid", Some("| Column 1 | Column 2 | Column 3 |\n| --- | --- | --- |\n|  |  |  |")),
        ("🖼", "Image", "image img photo", None),
        ("◇", "Mermaid", "mermaid chart diagram", Some("```mermaid\nflowchart LR\n    A[Start] --> B[Done]\n```")),
        ("―", "Divider", "divider hr line", Some("---")),
    ];

    let filtered: Vec<_> = items
        .iter()
        .filter(|(_, name, kw, _)| {
            query.is_empty()
                || name.to_ascii_lowercase().contains(query)
                || kw.contains(query)
        })
        .collect();

    if filtered.is_empty() {
        return false;
    }

    Frame::none()
        .fill(bg)
        .inner_margin(Margin::symmetric(12.0, 5.0))
        .stroke(Stroke::new(0.5_f32, border))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                ui.label(RichText::new("/ Insert:").size(11.5).strong().color(muted));
                for (icon, name, _, snippet_opt) in filtered {
                    let btn = egui::Button::new(
                        RichText::new(format!("{} {}", icon, name))
                            .size(11.5)
                            .color(fg),
                    )
                    .fill(Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 18))
                    .stroke(Stroke::new(0.6_f32, border))
                    .rounding(Rounding::same(4.0));
                    if ui.add(btn).clicked() {
                        if let Some(snip) = snippet_opt {
                            state.replace_slash_line_with(doc, snip);
                            modified = true;
                        } else {
                            // Image command -> clear `/...` and open image picker bar
                            state.replace_slash_line_with(doc, "");
                            state.show_image_popup = true;
                            state.show_link_popup = false;
                            modified = true;
                        }
                    }
                }
                if ui.small_button("×").clicked() {
                    state.show_slash_bar = false;
                }
            });
        });

    modified
}

// ---- Confluence Visual Decorations Overlay (bars, H1 rule, clickable task checkboxes) ----

#[allow(clippy::too_many_arguments)]
fn paint_confluence_decorations(
    ui: &mut Ui,
    text: &str,
    galley: &egui::Galley,
    galley_pos: egui::Pos2,
    gutter_left: f32,
    editor_w: f32,
    accent: Color32,
    border: Color32,
    is_dark: bool,
    read_only: bool,
    toggle_checkbox_line: &mut Option<usize>,
) {
    let painter = ui.painter();
    let mut logical_line = 0usize;
    let mut in_code_fence = false;
    let mut active_callout: Option<CalloutKind> = None;

    // Map each logical line index to its visual bounding Y range in the galley
    let mut line_y_ranges: Vec<(usize, f32, f32)> = Vec::new();
    let mut cur_y_min = f32::INFINITY;
    let mut cur_y_max = f32::NEG_INFINITY;

    for row in &galley.rows {
        let top = galley_pos.y + row.rect.top();
        let bot = galley_pos.y + row.rect.bottom();
        cur_y_min = cur_y_min.min(top);
        cur_y_max = cur_y_max.max(bot);
        if row.ends_with_newline {
            line_y_ranges.push((logical_line, cur_y_min, cur_y_max));
            logical_line += 1;
            cur_y_min = f32::INFINITY;
            cur_y_max = f32::NEG_INFINITY;
        }
    }
    if cur_y_min.is_finite() {
        line_y_ranges.push((logical_line, cur_y_min, cur_y_max));
    }

    for (line_idx, line) in text.split('\n').enumerate() {
        let Some(&(_, y_top, y_bot)) = line_y_ranges.get(line_idx) else {
            break;
        };
        let trimmed = line.trim();

        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code_fence = !in_code_fence;
            active_callout = None;
            continue;
        }
        if in_code_fence {
            // Subtle code block left indicator
            painter.rect_filled(
                egui::Rect::from_min_max(
                    pos2(galley_pos.x - 8.0, y_top),
                    pos2(galley_pos.x - 5.5, y_bot),
                ),
                Rounding::same(1.0),
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 85),
            );
            continue;
        }

        // Heading 1 bottom rule
        if trimmed.starts_with("# ") {
            active_callout = None;
            painter.line_segment(
                [
                    pos2(galley_pos.x, y_bot + 1.5),
                    pos2(galley_pos.x + editor_w, y_bot + 1.5),
                ],
                Stroke::new(1.0_f32, border),
            );
            continue;
        }

        // Horizontal divider
        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            active_callout = None;
            let cy = (y_top + y_bot) * 0.5;
            painter.line_segment(
                [
                    pos2(galley_pos.x + 28.0, cy),
                    pos2(galley_pos.x + editor_w, cy),
                ],
                Stroke::new(1.2_f32, border),
            );
            continue;
        }

        // Callout or Blockquote left accent bar
        if trimmed.starts_with('>') {
            if let Some(rest) = trimmed.strip_prefix("> [!") {
                if let Some(close) = rest.find(']') {
                    active_callout = CalloutKind::from_tag(&rest[..close]);
                }
            }
            let bar_col = if let Some(kind) = active_callout {
                callout_colors(kind, is_dark).1
            } else {
                accent
            };
            painter.rect_filled(
                egui::Rect::from_min_max(
                    pos2(galley_pos.x - 9.0, y_top),
                    pos2(galley_pos.x - 5.0, y_bot),
                ),
                Rounding::same(2.0),
                bar_col,
            );
            continue;
        } else {
            active_callout = None;
        }

        // Clickable Task Checkbox in left gutter for `- [ ]` / `- [x]` lines
        let trim_start = line.trim_start();
        let is_unchecked = trim_start.starts_with("- [ ]") || trim_start.starts_with("* [ ]");
        let is_checked = trim_start.starts_with("- [x]")
            || trim_start.starts_with("- [X]")
            || trim_start.starts_with("* [x]")
            || trim_start.starts_with("* [X]");
        if is_unchecked || is_checked {
            let cy = (y_top + y_bot) * 0.5;
            let box_rect = egui::Rect::from_center_size(
                pos2(gutter_left + 13.0, cy),
                vec2(13.0, 13.0),
            );
            if is_checked {
                painter.rect_filled(box_rect, Rounding::same(3.0), accent);
                painter.line_segment(
                    [
                        pos2(box_rect.left() + 3.0, cy),
                        pos2(box_rect.center().x - 0.5, box_rect.bottom() - 3.0),
                    ],
                    Stroke::new(1.6_f32, Color32::WHITE),
                );
                painter.line_segment(
                    [
                        pos2(box_rect.center().x - 0.5, box_rect.bottom() - 3.0),
                        pos2(box_rect.right() - 2.5, box_rect.top() + 3.2),
                    ],
                    Stroke::new(1.6_f32, Color32::WHITE),
                );
            } else {
                painter.rect_stroke(box_rect, Rounding::same(3.0), Stroke::new(1.3_f32, accent));
            }
            if !read_only {
                let resp = ui.interact(
                    box_rect.expand(3.0),
                    Id::new(("wysiwyg_task_chk", line_idx)),
                    Sense::click(),
                );
                if resp.clicked() {
                    *toggle_checkbox_line = Some(line_idx);
                }
            }
        }
    }
}

// ---- 1:1 Live Document Markdown Layouter ----

#[allow(clippy::too_many_arguments)]
fn build_document_wysiwyg_job(
    text: &str,
    base_sz: f32,
    zoom: f32,
    fg: Color32,
    accent: Color32,
    muted: Color32,
    is_dark: bool,
    syntax: &SyntaxEngine,
    syn_theme: &SynTheme,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    let syntax_col = Color32::from_rgba_unmultiplied(muted.r(), muted.g(), muted.b(), 125);
    let code_bg = if is_dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 14)
    } else {
        Color32::from_rgba_unmultiplied(0, 0, 0, 10)
    };

    let mut in_code_fence = false;
    let mut fence_char = '`';
    let mut fence_len = 3usize;
    let mut highlighter: Option<syntect::easy::HighlightLines<'_>> = None;
    let mut active_callout: Option<CalloutKind> = None;

    for (li, line) in text.split('\n').enumerate() {
        if li > 0 {
            job.append(
                "\n",
                0.0,
                TextFormat {
                    font_id: FontId::proportional(base_sz),
                    color: fg,
                    ..Default::default()
                },
            );
        }

        let trimmed = line.trim();

        // Fenced code block open/close
        if !in_code_fence && (trimmed.starts_with("```") || trimmed.starts_with("~~~")) {
            let fc = trimmed.chars().next().unwrap();
            let fl = trimmed.chars().take_while(|&c| c == fc).count();
            if fl >= 3 {
                in_code_fence = true;
                fence_char = fc;
                fence_len = fl;
                active_callout = None;
                let lang = trimmed[fl..].trim().split_whitespace().next().unwrap_or("");
                let syn_ref = if lang.is_empty() {
                    syntax.syntax_set.find_syntax_plain_text()
                } else {
                    syntax
                        .syntax_set
                        .find_syntax_by_token(lang)
                        .unwrap_or_else(|| syntax.syntax_set.find_syntax_plain_text())
                };
                highlighter = Some(syntect::easy::HighlightLines::new(syn_ref, syn_theme));
                job.append(
                    line,
                    0.0,
                    TextFormat {
                        font_id: FontId::monospace(11.5 * zoom),
                        color: syntax_col,
                        background: code_bg,
                        ..Default::default()
                    },
                );
                continue;
            }
        } else if in_code_fence {
            let close_count = trimmed.chars().take_while(|&c| c == fence_char).count();
            if close_count >= fence_len && trimmed[close_count..].trim().is_empty() {
                in_code_fence = false;
                highlighter = None;
                job.append(
                    line,
                    0.0,
                    TextFormat {
                        font_id: FontId::monospace(11.5 * zoom),
                        color: syntax_col,
                        background: code_bg,
                        ..Default::default()
                    },
                );
                continue;
            }
            // Inside fenced code block -> syntect highlighted monospace!
            let mono = FontId::monospace(12.5 * zoom);
            if let Some(ref mut hl) = highlighter {
                if let Ok(ranges) = hl.highlight_line(line, &syntax.syntax_set) {
                    for (style, piece) in ranges {
                        let c = Color32::from_rgb(
                            style.foreground.r,
                            style.foreground.g,
                            style.foreground.b,
                        );
                        job.append(
                            piece,
                            0.0,
                            TextFormat {
                                font_id: mono.clone(),
                                color: c,
                                background: code_bg,
                                ..Default::default()
                            },
                        );
                    }
                    continue;
                }
            }
            job.append(
                line,
                0.0,
                TextFormat {
                    font_id: mono,
                    color: fg,
                    background: code_bg,
                    ..Default::default()
                },
            );
            continue;
        }

        // ATX Headings (# .. ######)
        let hashes = line.chars().take_while(|&c| c == '#').count();
        if (1..=6).contains(&hashes) && line[hashes..].starts_with(' ') {
            active_callout = None;
            let sz = match hashes {
                1 => 26.0 * zoom,
                2 => 21.5 * zoom,
                3 => 18.0 * zoom,
                4 => 15.5 * zoom,
                _ => 14.5 * zoom,
            };
            let h_col = if hashes <= 2 { accent } else { fg };
            job.append(
                &line[..hashes + 1],
                0.0,
                TextFormat {
                    font_id: FontId::proportional(sz * 0.72),
                    color: syntax_col,
                    ..Default::default()
                },
            );
            append_inline_markdown_runs(
                &mut job,
                &line[hashes + 1..],
                sz,
                true,
                false,
                h_col,
                accent,
                muted,
                is_dark,
                Color32::TRANSPARENT,
            );
            continue;
        }

        // Horizontal divider
        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            active_callout = None;
            job.append(
                line,
                0.0,
                TextFormat {
                    font_id: FontId::proportional(base_sz * 0.85),
                    color: syntax_col,
                    ..Default::default()
                },
            );
            continue;
        }

        // Blockquote / Confluence Callout panel (`> [!INFO] ...`)
        if line.trim_start().starts_with('>') {
            let lead_ws = line.len() - line.trim_start().len();
            let after_ws = &line[lead_ws..];
            let prefix_len = if after_ws.starts_with("> ") { 2 } else { 1 };
            let rest = &after_ws[prefix_len..];

            if let Some(tag_rest) = rest.trim_start().strip_prefix("[!") {
                if let Some(close) = tag_rest.find(']') {
                    if let Some(kind) = CalloutKind::from_tag(&tag_rest[..close]) {
                        active_callout = Some(kind);
                        let (tint, bar_col) = callout_colors(kind, is_dark);
                        job.append(
                            &line[..lead_ws + prefix_len],
                            0.0,
                            TextFormat {
                                font_id: FontId::proportional(base_sz),
                                color: syntax_col,
                                background: tint,
                                ..Default::default()
                            },
                        );
                        job.append(
                            rest,
                            0.0,
                            TextFormat {
                                font_id: FontId::proportional(base_sz),
                                color: bar_col,
                                background: tint,
                                ..Default::default()
                            },
                        );
                        continue;
                    }
                }
            }

            let (tint, text_col) = if let Some(kind) = active_callout {
                (callout_colors(kind, is_dark).0, fg)
            } else {
                (
                    Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 14),
                    muted,
                )
            };
            job.append(
                &line[..lead_ws + prefix_len],
                0.0,
                TextFormat {
                    font_id: FontId::proportional(base_sz),
                    color: syntax_col,
                    background: tint,
                    ..Default::default()
                },
            );
            append_inline_markdown_runs(
                &mut job,
                rest,
                base_sz,
                false,
                false,
                text_col,
                accent,
                muted,
                is_dark,
                tint,
            );
            continue;
        } else {
            active_callout = None;
        }

        // GFM Table rows
        if trimmed.starts_with('|') && trimmed.ends_with('|') && trimmed.len() > 2 {
            let mono = FontId::monospace(12.5 * zoom);
            let is_sep = trimmed
                .chars()
                .all(|c| matches!(c, '|' | '-' | ':' | ' '));
            for part in line.split_inclusive('|') {
                if let Some(cell) = part.strip_suffix('|') {
                    if !cell.is_empty() {
                        job.append(
                            cell,
                            0.0,
                            TextFormat {
                                font_id: mono.clone(),
                                color: if is_sep { syntax_col } else { fg },
                                ..Default::default()
                            },
                        );
                    }
                    job.append(
                        "|",
                        0.0,
                        TextFormat {
                            font_id: mono.clone(),
                            color: syntax_col,
                            ..Default::default()
                        },
                    );
                } else if !part.is_empty() {
                    job.append(
                        part,
                        0.0,
                        TextFormat {
                            font_id: mono.clone(),
                            color: if is_sep { syntax_col } else { fg },
                            ..Default::default()
                        },
                    );
                }
            }
            continue;
        }

        // Image line: ![alt](src)
        if trimmed.starts_with("![") && trimmed.contains("](") && trimmed.ends_with(')') {
            job.append(
                line,
                0.0,
                TextFormat {
                    font_id: FontId::proportional(base_sz * 0.94),
                    color: accent,
                    background: Color32::from_rgba_unmultiplied(
                        accent.r(),
                        accent.g(),
                        accent.b(),
                        18,
                    ),
                    ..Default::default()
                },
            );
            continue;
        }

        // Task list item: `- [ ] ` / `- [x] `
        let lead_ws = line.len() - line.trim_start().len();
        let after_ws = &line[lead_ws..];
        let task_prefix = ["- [ ] ", "- [x] ", "- [X] ", "* [ ] ", "* [x] ", "* [X] "]
            .iter()
            .find(|&&p| after_ws.starts_with(p));
        if let Some(&pat) = task_prefix {
            let checked = pat.contains('x') || pat.contains('X');
            job.append(
                &line[..lead_ws + pat.len()],
                0.0,
                TextFormat {
                    font_id: FontId::monospace(base_sz * 0.88),
                    color: if checked { accent } else { syntax_col },
                    ..Default::default()
                },
            );
            append_inline_markdown_runs(
                &mut job,
                &after_ws[pat.len()..],
                base_sz,
                false,
                checked,
                if checked { muted } else { fg },
                accent,
                muted,
                is_dark,
                Color32::TRANSPARENT,
            );
            continue;
        }

        // Bullet list item: `- `, `* `, `+ `
        if after_ws.starts_with("- ") || after_ws.starts_with("* ") || after_ws.starts_with("+ ") {
            job.append(
                &line[..lead_ws + 2],
                0.0,
                TextFormat {
                    font_id: FontId::proportional(base_sz),
                    color: accent,
                    ..Default::default()
                },
            );
            append_inline_markdown_runs(
                &mut job,
                &after_ws[2..],
                base_sz,
                false,
                false,
                fg,
                accent,
                muted,
                is_dark,
                Color32::TRANSPARENT,
            );
            continue;
        }

        // Ordered list item: `1. `
        let digits = after_ws.chars().take_while(|c| c.is_ascii_digit()).count();
        if (1..=6).contains(&digits)
            && (after_ws[digits..].starts_with(". ") || after_ws[digits..].starts_with(") "))
        {
            let p_len = lead_ws + digits + 2;
            job.append(
                &line[..p_len],
                0.0,
                TextFormat {
                    font_id: FontId::proportional(base_sz),
                    color: accent,
                    ..Default::default()
                },
            );
            append_inline_markdown_runs(
                &mut job,
                &line[p_len..],
                base_sz,
                false,
                false,
                fg,
                accent,
                muted,
                is_dark,
                Color32::TRANSPARENT,
            );
            continue;
        }

        // Normal paragraph line with live inline Markdown styling
        append_inline_markdown_runs(
            &mut job,
            line,
            base_sz,
            false,
            false,
            fg,
            accent,
            muted,
            is_dark,
            Color32::TRANSPARENT,
        );
    }

    job
}

#[allow(clippy::too_many_arguments)]
fn append_inline_markdown_runs(
    job: &mut LayoutJob,
    text: &str,
    font_size: f32,
    force_bold: bool,
    force_strike: bool,
    base_color: Color32,
    accent: Color32,
    muted: Color32,
    is_dark: bool,
    bg_color: Color32,
) {
    let base_font = FontId::proportional(font_size);
    let code_font = FontId::new(font_size * 0.88, FontFamily::Monospace);

    let bold_color = if is_dark {
        Color32::from_rgb(
            base_color.r().saturating_add(24),
            base_color.g().saturating_add(24),
            base_color.b().saturating_add(24),
        )
    } else {
        Color32::from_rgb(
            base_color.r().saturating_sub(26),
            base_color.g().saturating_sub(26),
            base_color.b().saturating_sub(26),
        )
    };
    let syntax_color = Color32::from_rgba_unmultiplied(muted.r(), muted.g(), muted.b(), 125);
    let code_bg = if is_dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 22)
    } else {
        Color32::from_rgba_unmultiplied(0, 0, 0, 16)
    };
    let code_fg = if is_dark {
        Color32::from_rgb(240, 148, 120)
    } else {
        Color32::from_rgb(196, 45, 76)
    };

    let make_base_fmt = || TextFormat {
        font_id: base_font.clone(),
        color: if force_bold { bold_color } else { base_color },
        background: bg_color,
        strikethrough: if force_strike {
            Stroke::new(1.2_f32, base_color)
        } else {
            Stroke::NONE
        },
        ..Default::default()
    };

    let bytes = text.as_bytes();
    let len = text.len();
    let mut i = 0;

    while i < len {
        // 1. Inline code: `...`
        if bytes[i] == b'`' {
            if let Some(rel_end) = text[i + 1..].find('`') {
                let end = i + 1 + rel_end;
                job.append(
                    "`",
                    0.0,
                    TextFormat {
                        font_id: code_font.clone(),
                        color: syntax_color,
                        background: code_bg,
                        ..Default::default()
                    },
                );
                if end > i + 1 {
                    job.append(
                        &text[i + 1..end],
                        0.0,
                        TextFormat {
                            font_id: code_font.clone(),
                            color: code_fg,
                            background: code_bg,
                            strikethrough: if force_strike {
                                Stroke::new(1.2_f32, code_fg)
                            } else {
                                Stroke::NONE
                            },
                            ..Default::default()
                        },
                    );
                }
                job.append(
                    "`",
                    0.0,
                    TextFormat {
                        font_id: code_font.clone(),
                        color: syntax_color,
                        background: code_bg,
                        ..Default::default()
                    },
                );
                i = end + 1;
                continue;
            }
        }

        // 2. Bold: **...**
        if text[i..].starts_with("**") {
            if let Some(rel_end) = text[i + 2..].find("**") {
                if rel_end > 0 {
                    let end = i + 2 + rel_end;
                    job.append(
                        "**",
                        0.0,
                        TextFormat {
                            font_id: base_font.clone(),
                            color: syntax_color,
                            background: bg_color,
                            ..Default::default()
                        },
                    );
                    job.append(
                        &text[i + 2..end],
                        0.0,
                        TextFormat {
                            font_id: FontId::proportional(font_size * 1.02),
                            color: bold_color,
                            background: bg_color,
                            strikethrough: if force_strike {
                                Stroke::new(1.2_f32, bold_color)
                            } else {
                                Stroke::NONE
                            },
                            ..Default::default()
                        },
                    );
                    job.append(
                        "**",
                        0.0,
                        TextFormat {
                            font_id: base_font.clone(),
                            color: syntax_color,
                            background: bg_color,
                            ..Default::default()
                        },
                    );
                    i = end + 2;
                    continue;
                }
            }
        }

        // 3. Strikethrough: ~~...~~
        if text[i..].starts_with("~~") {
            if let Some(rel_end) = text[i + 2..].find("~~") {
                if rel_end > 0 {
                    let end = i + 2 + rel_end;
                    job.append(
                        "~~",
                        0.0,
                        TextFormat {
                            font_id: base_font.clone(),
                            color: syntax_color,
                            background: bg_color,
                            ..Default::default()
                        },
                    );
                    job.append(
                        &text[i + 2..end],
                        0.0,
                        TextFormat {
                            font_id: base_font.clone(),
                            color: muted,
                            background: bg_color,
                            strikethrough: Stroke::new(1.2_f32, muted),
                            ..Default::default()
                        },
                    );
                    job.append(
                        "~~",
                        0.0,
                        TextFormat {
                            font_id: base_font.clone(),
                            color: syntax_color,
                            background: bg_color,
                            ..Default::default()
                        },
                    );
                    i = end + 2;
                    continue;
                }
            }
        }

        // 4. Italic: *...*
        if bytes[i] == b'*' && !text[i..].starts_with("**") {
            if let Some(rel_end) = text[i + 1..].find('*') {
                if rel_end > 0 {
                    let end = i + 1 + rel_end;
                    job.append(
                        "*",
                        0.0,
                        TextFormat {
                            font_id: base_font.clone(),
                            color: syntax_color,
                            background: bg_color,
                            ..Default::default()
                        },
                    );
                    job.append(
                        &text[i + 1..end],
                        0.0,
                        TextFormat {
                            font_id: base_font.clone(),
                            color: base_color,
                            background: bg_color,
                            italics: true,
                            strikethrough: if force_strike {
                                Stroke::new(1.2_f32, base_color)
                            } else {
                                Stroke::NONE
                            },
                            ..Default::default()
                        },
                    );
                    job.append(
                        "*",
                        0.0,
                        TextFormat {
                            font_id: base_font.clone(),
                            color: syntax_color,
                            background: bg_color,
                            ..Default::default()
                        },
                    );
                    i = end + 1;
                    continue;
                }
            }
        }

        // 5. Link: [label](url)
        if bytes[i] == b'[' {
            if let Some(rel_mid) = text[i + 1..].find("](") {
                let mid = i + 1 + rel_mid;
                if let Some(rel_end) = text[mid + 2..].find(')') {
                    let end = mid + 2 + rel_end;
                    job.append(
                        "[",
                        0.0,
                        TextFormat {
                            font_id: base_font.clone(),
                            color: syntax_color,
                            background: bg_color,
                            ..Default::default()
                        },
                    );
                    job.append(
                        &text[i + 1..mid],
                        0.0,
                        TextFormat {
                            font_id: base_font.clone(),
                            color: accent,
                            background: bg_color,
                            underline: Stroke::new(1.0_f32, accent),
                            ..Default::default()
                        },
                    );
                    job.append(
                        &text[mid..=end],
                        0.0,
                        TextFormat {
                            font_id: FontId::proportional(font_size * 0.85),
                            color: syntax_color,
                            background: bg_color,
                            ..Default::default()
                        },
                    );
                    i = end + 1;
                    continue;
                }
            }
        }

        // Regular UTF-8 run
        let start = i;
        let ch = text[i..].chars().next().unwrap();
        i += ch.len_utf8();
        while i < len && !matches!(bytes[i], b'`' | b'*' | b'~' | b'[') {
            let next_ch = text[i..].chars().next().unwrap();
            i += next_ch.len_utf8();
        }
        job.append(&text[start..i], 0.0, make_base_fmt());
    }
}

// ---- Smart List Continuation & Utilities ----

/// Inspect a line before Enter; returns `Some((next_prefix, is_empty_item))` for lists/tasks.
fn detect_list_continuation(line: &str) -> Option<(String, bool)> {
    let lead_ws = line.len() - line.trim_start().len();
    let indent = &line[..lead_ws];
    let rest = &line[lead_ws..];

    for pat in ["- [ ] ", "- [x] ", "- [X] ", "* [ ] ", "* [x] ", "* [X] "] {
        if let Some(content) = rest.strip_prefix(pat) {
            let bullet = &pat[..1];
            return Some((
                format!("{}{} [ ] ", indent, bullet),
                content.trim().is_empty(),
            ));
        }
    }
    for pat in ["- ", "* ", "+ "] {
        if let Some(content) = rest.strip_prefix(pat) {
            return Some((format!("{}{}", indent, pat), content.trim().is_empty()));
        }
    }
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if (1..=6).contains(&digits) {
        if let Some(content) = rest[digits..].strip_prefix(". ") {
            if let Ok(n) = rest[..digits].parse::<u64>() {
                return Some((format!("{}{}. ", indent, n + 1), content.trim().is_empty()));
            }
        }
    }
    None
}

fn char_to_byte_idx_local(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

// ---- Image Helpers ----

fn pick_image_file(doc_dir: Option<&Path>) -> Option<PathBuf> {
    let mut dlg = rfd::FileDialog::new()
        .add_filter("Images", &["png", "jpg", "jpeg", "tiff", "tif"]);
    if let Some(dir) = doc_dir {
        dlg = dlg.set_directory(dir);
    }
    dlg.pick_file()
}

fn format_image_src(picked: &Path, doc_dir: Option<&Path>) -> String {
    if let Some(dir) = doc_dir {
        if let Ok(rel) = picked.strip_prefix(dir) {
            return rel.display().to_string();
        }
    }
    picked.display().to_string()
}

fn resolve_image_path(src: &str, doc_dir: Option<&Path>) -> Option<PathBuf> {
    let p = PathBuf::from(src);
    if p.is_absolute() && p.is_file() {
        return Some(p);
    }
    if let Some(dir) = doc_dir {
        let joined = dir.join(src);
        if joined.is_file() {
            return Some(joined);
        }
    }
    if p.is_file() {
        return Some(p);
    }
    None
}

fn load_image_texture(
    ctx: &egui::Context,
    path: &Path,
    name: &str,
) -> Result<(TextureHandle, Vec2), String> {
    let dyn_img = image::open(path).map_err(|e| format!("Failed to load image: {}", e))?;
    let rgba = dyn_img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let color_img = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
    let tex = ctx.load_texture(name, color_img, TextureOptions::LINEAR);
    Ok((tex, vec2(w as f32, h as f32)))
}

fn callout_colors(kind: CalloutKind, is_dark: bool) -> (Color32, Color32) {
    match (kind, is_dark) {
        (CalloutKind::Info, true) => (
            Color32::from_rgba_unmultiplied(45, 130, 235, 30),
            Color32::from_rgb(96, 174, 255),
        ),
        (CalloutKind::Info, false) => (
            Color32::from_rgb(233, 243, 255),
            Color32::from_rgb(0, 82, 204),
        ),
        (CalloutKind::Tip, true) => (
            Color32::from_rgba_unmultiplied(48, 190, 118, 28),
            Color32::from_rgb(86, 214, 146),
        ),
        (CalloutKind::Tip, false) => (
            Color32::from_rgb(227, 252, 239),
            Color32::from_rgb(0, 135, 90),
        ),
        (CalloutKind::Warning, true) => (
            Color32::from_rgba_unmultiplied(245, 170, 45, 30),
            Color32::from_rgb(255, 196, 77),
        ),
        (CalloutKind::Warning, false) => (
            Color32::from_rgb(255, 247, 226),
            Color32::from_rgb(191, 110, 0),
        ),
        (CalloutKind::Note, true) => (
            Color32::from_rgba_unmultiplied(168, 120, 245, 30),
            Color32::from_rgb(192, 152, 255),
        ),
        (CalloutKind::Note, false) => (
            Color32::from_rgb(243, 237, 255),
            Color32::from_rgb(101, 84, 192),
        ),
    }
}

fn toolbar_vsep(ui: &mut Ui, border: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(6.0, 20.0), Sense::hover());
    let x = r.center().x;
    ui.painter().line_segment(
        [pos2(x, r.top() + 2.0), pos2(x, r.bottom() - 2.0)],
        Stroke::new(1.0_f32, border),
    );
}

fn fmt_btn(
    ui: &mut Ui,
    label: &str,
    bold: bool,
    italics: bool,
    strike: bool,
    accent: Color32,
    fg: Color32,
    tooltip: &str,
) -> egui::Response {
    let mut rt = RichText::new(label).size(12.2).color(fg);
    if bold {
        rt = rt.strong();
    }
    if italics {
        rt = rt.italics();
    }
    if strike {
        rt = rt.strikethrough();
    }
    let btn = egui::Button::new(rt)
        .min_size(vec2(24.0, 22.0))
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(4.0));
    let resp = ui.add(btn);
    if resp.hovered() {
        ui.painter().rect_filled(
            resp.rect,
            Rounding::same(4.0),
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 28),
        );
    }
    resp.on_hover_text(tooltip)
}

fn pill_btn(
    ui: &mut Ui,
    label: &str,
    active: bool,
    accent: Color32,
    fg: Color32,
    tooltip: &str,
) -> egui::Response {
    let fill = if active {
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 44)
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if active {
        Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 140),
        )
    } else {
        Stroke::NONE
    };
    let text_col = if active { accent } else { fg };
    let btn = egui::Button::new(RichText::new(label).size(11.8).color(text_col))
        .fill(fill)
        .stroke(stroke)
        .rounding(Rounding::same(4.0));
    ui.add(btn).on_hover_text(tooltip)
}
