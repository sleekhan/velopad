//! Confluence-style Markdown WYSIWYG Editor UI for VeloPad.
//!
//! Renders a clean, centered document canvas with a rich formatting toolbar,
//! inline direct editing, `/` slash commands, Markdown input rules (`# `, `- `,
//! `1. `, `[] `, `> `, ```` ``` ````, `---`), interactive task checkboxes,
//! Confluence-style Callout panels (Info/Tip/Warning/Note), interactive tables,
//! syntax-highlighted code blocks, and live Mermaid diagram blocks.

use crate::core::document::Document;
use crate::core::mermaid::parse_mermaid;
use crate::core::wysiwyg::{
    apply_markdown_input_rule, insert_markdown_link, parse_inline_spans, parse_markdown_blocks,
    renumber_ordered_lists, serialize_markdown_blocks, toggle_inline_wrap, CalloutKind,
    TableAlign, WysiwygBlock,
};
use crate::i18n::{tx, UiLang};
use crate::theme::npp_theme::NppTheme;
use crate::theme::syntax::SyntaxEngine;
use crate::ui::preview::render_mermaid_card;
use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use egui::{
    pos2, vec2, Color32, FontFamily, FontId, Frame, Id, Key, Margin, Modifiers, RichText,
    Rounding, ScrollArea, Sense, Stroke, TextEdit, Ui, Vec2,
};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};
use syntect::highlighting::Theme as SynTheme;

/// Result actions emitted by the WYSIWYG editor pane back to `VeloPadApp`.
pub struct WysiwygAction {
    pub switch_to_source: bool,
    pub export_html: bool,
    pub modified: bool,
}

/// Persistent UI state for the Confluence-style WYSIWYG editor.
pub struct WysiwygState {
    pub doc_id: u64,
    pub doc_revision: u64,
    pub blocks: Vec<WysiwygBlock>,
    pub active_block: Option<usize>,
    pub active_selection: Option<(usize, usize)>,
    pub pending_focus_block: Option<usize>,
    pub pending_cursor_range: Option<(usize, usize)>,
    pub slash_menu_block: Option<usize>,
    pub zoom: f32,
    pub show_link_popup: bool,
    pub link_label: String,
    pub link_url: String,
    pub mermaid_edit_blocks: BTreeSet<usize>,
    pub last_undo_push: Option<Instant>,
}

impl Default for WysiwygState {
    fn default() -> Self {
        Self {
            doc_id: 0,
            doc_revision: u64::MAX,
            blocks: vec![WysiwygBlock::empty_paragraph()],
            active_block: None,
            active_selection: None,
            pending_focus_block: None,
            pending_cursor_range: None,
            slash_menu_block: None,
            zoom: 1.0,
            show_link_popup: false,
            link_label: String::new(),
            link_url: "https://".to_string(),
            mermaid_edit_blocks: BTreeSet::new(),
            last_undo_push: None,
        }
    }
}

impl WysiwygState {
    /// Ensure `self.blocks` matches `doc.text` whenever the document changes externally
    /// (tab switch, undo/redo, reload from disk, source edits).
    pub fn sync_from_doc(&mut self, doc: &Document) {
        if self.doc_id != doc.id || self.doc_revision != doc.edit_revision {
            self.blocks = parse_markdown_blocks(&doc.text);
            self.doc_id = doc.id;
            self.doc_revision = doc.edit_revision;
            if let Some(idx) = self.active_block {
                if idx >= self.blocks.len() {
                    self.active_block = Some(self.blocks.len().saturating_sub(1));
                }
            }
            self.slash_menu_block = None;
            self.mermaid_edit_blocks.clear();
        }
    }

    /// Commit `self.blocks` back into `doc.text`, pushing an undo snapshot when needed.
    fn commit_to_doc(&mut self, doc: &mut Document, structural: bool) {
        if doc.read_only {
            return;
        }
        renumber_ordered_lists(&mut self.blocks);
        let new_md = serialize_markdown_blocks(&self.blocks);
        if new_md == doc.text {
            return;
        }
        let now = Instant::now();
        let should_push_undo = structural
            || self
                .last_undo_push
                .map(|t| now.duration_since(t) > Duration::from_millis(800))
                .unwrap_or(true);
        if should_push_undo {
            doc.push_undo();
            self.last_undo_push = Some(now);
        }
        doc.text = new_md;
        doc.update_dirty();
        self.doc_id = doc.id;
        self.doc_revision = doc.edit_revision;
    }

    pub fn trigger_bold(&mut self, doc: &mut Document) {
        self.sync_from_doc(doc);
        if self.apply_inline_format("**", "bold") {
            self.commit_to_doc(doc, true);
        }
    }

    fn apply_inline_format(&mut self, marker: &str, placeholder: &str) -> bool {
        let idx = self.active_block.unwrap_or(0);
        if let Some(block) = self.blocks.get_mut(idx) {
            if let Some(text) = block.text_mut() {
                let new_sel = toggle_inline_wrap(text, self.active_selection, marker, placeholder);
                self.active_selection = Some(new_sel);
                self.pending_focus_block = Some(idx);
                self.pending_cursor_range = Some(new_sel);
                return true;
            }
        }
        false
    }

    fn convert_active_block(&mut self, target: BlockConvertTarget) -> bool {
        let idx = self.active_block.unwrap_or(0);
        if idx >= self.blocks.len() {
            return false;
        }
        let cur_text = self.blocks[idx]
            .text_ref()
            .unwrap_or("")
            .to_string();
        let new_block = match target {
            BlockConvertTarget::Paragraph => WysiwygBlock::Paragraph { text: cur_text },
            BlockConvertTarget::Heading(lvl) => WysiwygBlock::Heading {
                level: lvl,
                text: cur_text,
            },
            BlockConvertTarget::Bullet => WysiwygBlock::BulletItem {
                indent: 0,
                text: cur_text,
            },
            BlockConvertTarget::Ordered => WysiwygBlock::OrderedItem {
                indent: 0,
                number: 1,
                text: cur_text,
            },
            BlockConvertTarget::Task => WysiwygBlock::TaskItem {
                indent: 0,
                checked: false,
                text: cur_text,
            },
            BlockConvertTarget::Quote => WysiwygBlock::Blockquote { text: cur_text },
            BlockConvertTarget::Callout(kind) => WysiwygBlock::Callout {
                kind,
                title: String::new(),
                text: cur_text,
            },
            BlockConvertTarget::Code(lang) => WysiwygBlock::CodeBlock {
                language: lang.to_string(),
                code: cur_text,
            },
            BlockConvertTarget::Table => WysiwygBlock::default_table(),
            BlockConvertTarget::Mermaid => WysiwygBlock::default_mermaid(),
            BlockConvertTarget::Divider => WysiwygBlock::Divider,
        };
        self.blocks[idx] = new_block;
        self.pending_focus_block = Some(idx);
        let len = self.blocks[idx]
            .text_ref()
            .map(|s| s.chars().count())
            .unwrap_or(0);
        self.pending_cursor_range = Some((len, len));
        true
    }

    fn insert_block_after(&mut self, after_idx: usize, block: WysiwygBlock) -> usize {
        let insert_at = (after_idx + 1).min(self.blocks.len());
        self.blocks.insert(insert_at, block);
        self.active_block = Some(insert_at);
        self.pending_focus_block = Some(insert_at);
        self.pending_cursor_range = Some((0, 0));
        insert_at
    }
}

#[derive(Clone, Copy)]
enum BlockConvertTarget {
    Paragraph,
    Heading(u8),
    Bullet,
    Ordered,
    Task,
    Quote,
    Callout(CalloutKind),
    Code(&'static str),
    Table,
    Mermaid,
    Divider,
}

enum BlockCommand {
    Focus(usize, Option<(usize, usize)>),
    InsertAfter(usize, WysiwygBlock),
    SplitBlock {
        idx: usize,
        cursor_char: usize,
    },
    BackspaceAtStart(usize),
    IndentDelta(usize, isize),
    MoveUp(usize),
    MoveDown(usize),
    Duplicate(usize),
    Delete(usize),
    ApplySlash(usize, BlockConvertTarget),
}

/// Render the full Confluence-style WYSIWYG editor pane (toolbar + centered document canvas).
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
    state.sync_from_doc(doc);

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
    let read_only = doc.read_only;

    let mut dirty_typing = false;
    let mut dirty_structural = false;

    // Handle WYSIWYG inline formatting keyboard shortcuts (Cmd+B, Cmd+I, Shift+Cmd+X, Cmd+K)
    if !read_only && state.active_block.is_some() {
        let mut fmt_req: Option<(&str, &str)> = None;
        let mut open_link = false;
        ui.ctx().input_mut(|i| {
            let cmd = i.modifiers.command;
            let shift = i.modifiers.shift;
            if cmd && !shift && i.consume_key(Modifiers::COMMAND, Key::B) {
                fmt_req = Some(("**", "bold"));
            } else if cmd && !shift && i.consume_key(Modifiers::COMMAND, Key::I) {
                fmt_req = Some(("*", "italic"));
            } else if cmd && shift && i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::X) {
                fmt_req = Some(("~~", "strikethrough"));
            } else if cmd && !shift && i.consume_key(Modifiers::COMMAND, Key::K) {
                open_link = true;
            }
        });
        if let Some((marker, placeholder)) = fmt_req {
            if state.apply_inline_format(marker, placeholder) {
                dirty_structural = true;
            }
        }
        if open_link {
            state.show_link_popup = true;
        }
    }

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
                let active_label = state
                    .active_block
                    .and_then(|idx| state.blocks.get(idx))
                    .map(|b| b.block_type_label())
                    .unwrap_or("Normal text");

                egui::ComboBox::from_id_salt("wysiwyg_block_style")
                    .selected_text(RichText::new(active_label).size(12.0).color(fg))
                    .width(116.0)
                    .show_ui(ui, |ui| {
                        let styles = [
                            ("Normal text", BlockConvertTarget::Paragraph),
                            ("Heading 1", BlockConvertTarget::Heading(1)),
                            ("Heading 2", BlockConvertTarget::Heading(2)),
                            ("Heading 3", BlockConvertTarget::Heading(3)),
                            ("Heading 4", BlockConvertTarget::Heading(4)),
                            ("Quote", BlockConvertTarget::Quote),
                            ("Code block", BlockConvertTarget::Code("")),
                            ("ℹ Info panel", BlockConvertTarget::Callout(CalloutKind::Info)),
                            ("✔ Tip panel", BlockConvertTarget::Callout(CalloutKind::Tip)),
                            ("⚠ Warning panel", BlockConvertTarget::Callout(CalloutKind::Warning)),
                            ("✎ Note panel", BlockConvertTarget::Callout(CalloutKind::Note)),
                        ];
                        for (label, target) in styles {
                            if ui
                                .selectable_label(active_label == label, label)
                                .clicked()
                                && !read_only
                            {
                                if state.convert_active_block(target) {
                                    dirty_structural = true;
                                }
                            }
                        }
                    });

                toolbar_vsep(ui, border);

                // Inline formatting buttons
                if fmt_btn(ui, "B", true, false, false, accent, fg, "Bold (⌘B)").clicked()
                    && !read_only
                {
                    if state.apply_inline_format("**", "bold") {
                        dirty_structural = true;
                    }
                }
                if fmt_btn(ui, "I", false, true, false, accent, fg, "Italic (⌘I)").clicked()
                    && !read_only
                {
                    if state.apply_inline_format("*", "italic") {
                        dirty_structural = true;
                    }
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
                    if state.apply_inline_format("~~", "strikethrough") {
                        dirty_structural = true;
                    }
                }
                if pill_btn(ui, "</>", false, accent, fg, tx(lang, "Inline Code")).clicked()
                    && !read_only
                {
                    if state.apply_inline_format("`", "code") {
                        dirty_structural = true;
                    }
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
                }

                toolbar_vsep(ui, border);

                // Lists & Task toggle
                let cur_block = state.active_block.and_then(|i| state.blocks.get(i));
                let is_bullet = matches!(cur_block, Some(WysiwygBlock::BulletItem { .. }));
                let is_ordered = matches!(cur_block, Some(WysiwygBlock::OrderedItem { .. }));
                let is_task = matches!(cur_block, Some(WysiwygBlock::TaskItem { .. }));

                if pill_btn(ui, "• List", is_bullet, accent, fg, tx(lang, "Bullet List")).clicked()
                    && !read_only
                {
                    let target = if is_bullet {
                        BlockConvertTarget::Paragraph
                    } else {
                        BlockConvertTarget::Bullet
                    };
                    if state.convert_active_block(target) {
                        dirty_structural = true;
                    }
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
                    let target = if is_ordered {
                        BlockConvertTarget::Paragraph
                    } else {
                        BlockConvertTarget::Ordered
                    };
                    if state.convert_active_block(target) {
                        dirty_structural = true;
                    }
                }
                if pill_btn(ui, "☑ Task", is_task, accent, fg, tx(lang, "Task List")).clicked()
                    && !read_only
                {
                    let target = if is_task {
                        BlockConvertTarget::Paragraph
                    } else {
                        BlockConvertTarget::Task
                    };
                    if state.convert_active_block(target) {
                        dirty_structural = true;
                    }
                }

                toolbar_vsep(ui, border);

                // Insert Confluence elements
                let anchor_idx = state
                    .active_block
                    .unwrap_or_else(|| state.blocks.len().saturating_sub(1));

                if pill_btn(ui, "+ Table", false, accent, fg, tx(lang, "Insert Table")).clicked()
                    && !read_only
                {
                    state.insert_block_after(anchor_idx, WysiwygBlock::default_table());
                    dirty_structural = true;
                }
                if pill_btn(ui, "+ Code", false, accent, fg, tx(lang, "Insert Code Block"))
                    .clicked()
                    && !read_only
                {
                    state.insert_block_after(
                        anchor_idx,
                        WysiwygBlock::CodeBlock {
                            language: String::new(),
                            code: String::new(),
                        },
                    );
                    dirty_structural = true;
                }
                ui.menu_button(
                    RichText::new("+ Panel ▾").size(11.8).color(fg),
                    |ui| {
                        for &kind in CalloutKind::all() {
                            if ui
                                .button(format!("{}  {} Panel", kind.icon(), kind.label()))
                                .clicked()
                                && !read_only
                            {
                                state.insert_block_after(
                                    anchor_idx,
                                    WysiwygBlock::Callout {
                                        kind,
                                        title: kind.label().to_string(),
                                        text: String::new(),
                                    },
                                );
                                dirty_structural = true;
                                ui.close_menu();
                            }
                        }
                        ui.separator();
                        if ui.button("◇  Mermaid Diagram").clicked() && !read_only {
                            state.insert_block_after(anchor_idx, WysiwygBlock::default_mermaid());
                            dirty_structural = true;
                            ui.close_menu();
                        }
                        if ui.button("―  Divider").clicked() && !read_only {
                            state.insert_block_after(anchor_idx, WysiwygBlock::Divider);
                            dirty_structural = true;
                            ui.close_menu();
                        }
                    },
                );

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
                        let idx = state.active_block.unwrap_or(0);
                        if let Some(block) = state.blocks.get_mut(idx) {
                            if let Some(text) = block.text_mut() {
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
                                let sel = insert_markdown_link(
                                    text,
                                    state.active_selection,
                                    lbl,
                                    url,
                                );
                                state.active_selection = Some(sel);
                                state.pending_focus_block = Some(idx);
                                state.pending_cursor_range = Some(sel);
                                dirty_structural = true;
                            }
                        }
                        state.show_link_popup = false;
                        state.link_label.clear();
                    }
                    if ui.small_button("×").clicked() {
                        state.show_link_popup = false;
                    }
                });
            });
    }

    // ---- 2. Left-aligned Confluence-style Document Canvas ----
    let mut commands: Vec<BlockCommand> = Vec::new();
    let base_sz = 14.5 * state.zoom;
    let is_dark = theme.is_dark;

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
                    let left_pad = 16.0;
                    let page_w = (total_w - left_pad - 24.0).max(320.0);

                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        ui.add_space(left_pad);
                        ui.vertical(|ui| {
                            ui.set_width(page_w);
                            ui.spacing_mut().item_spacing.y = 6.0 * state.zoom;

                            let block_count = state.blocks.len();
                            for idx in 0..block_count {
                                let is_active = state.active_block == Some(idx);
                                let want_focus = state.pending_focus_block == Some(idx);

                                let block_id = Id::new(("wysiwyg_block_row", doc.id, idx));
                                let gutter_w = 52.0;
                                let content_w = (page_w - gutter_w - 6.0).max(200.0);

                                // Subtle highlight frame for active block
                                let row_resp = ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;

                                    // Left hover/active gutter (+, ↑, ↓, ×)
                                    let (gutter_rect, _) = ui.allocate_exact_size(
                                        vec2(gutter_w, 24.0 * state.zoom),
                                        Sense::hover(),
                                    );
                                    let row_hovered = ui.rect_contains_pointer(
                                        egui::Rect::from_min_size(
                                            gutter_rect.min,
                                            vec2(page_w, 36.0 * state.zoom),
                                        ),
                                    );

                                    if (is_active || row_hovered) && !read_only {
                                        ui.allocate_new_ui(
                                            egui::UiBuilder::new().max_rect(gutter_rect),
                                            |ui| {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 1.0;
                                                ui.spacing_mut().button_padding = vec2(2.5, 1.0);
                                                if ui
                                                    .small_button(
                                                        RichText::new("+").size(11.0).color(muted),
                                                    )
                                                    .on_hover_text("Add block below")
                                                    .clicked()
                                                {
                                                    commands.push(BlockCommand::InsertAfter(
                                                        idx,
                                                        WysiwygBlock::empty_paragraph(),
                                                    ));
                                                }
                                                if idx > 0
                                                    && ui
                                                        .small_button(
                                                            RichText::new("↑")
                                                                .size(10.5)
                                                                .color(muted),
                                                        )
                                                        .on_hover_text("Move up")
                                                        .clicked()
                                                {
                                                    commands.push(BlockCommand::MoveUp(idx));
                                                }
                                                if idx + 1 < block_count
                                                    && ui
                                                        .small_button(
                                                            RichText::new("↓")
                                                                .size(10.5)
                                                                .color(muted),
                                                        )
                                                        .on_hover_text("Move down")
                                                        .clicked()
                                                {
                                                    commands.push(BlockCommand::MoveDown(idx));
                                                }
                                                if ui
                                                    .small_button(
                                                        RichText::new("×").size(11.0).color(muted),
                                                    )
                                                    .on_hover_text("Delete block")
                                                    .clicked()
                                                {
                                                    commands.push(BlockCommand::Delete(idx));
                                                }
                                            });
                                        });
                                    }

                                    // Main block content column
                                    ui.vertical(|ui| {
                                        ui.set_width(content_w);
                                        render_single_block(
                                            ui,
                                            block_id,
                                            idx,
                                            &mut state.blocks[idx],
                                            is_active,
                                            want_focus,
                                            read_only,
                                            state.zoom,
                                            base_sz,
                                            is_dark,
                                            theme,
                                            syntax,
                                            syn_theme,
                                            &mut state.active_block,
                                            &mut state.active_selection,
                                            &mut state.pending_focus_block,
                                            &mut state.pending_cursor_range,
                                            &mut state.slash_menu_block,
                                            &mut state.mermaid_edit_blocks,
                                            &mut dirty_typing,
                                            &mut dirty_structural,
                                            &mut commands,
                                        );

                                        // Render Confluence-style `/` Slash Command menu if open on this block
                                        if state.slash_menu_block == Some(idx) && !read_only {
                                            let query = state.blocks[idx]
                                                .text_ref()
                                                .unwrap_or("")
                                                .strip_prefix('/')
                                                .unwrap_or("")
                                                .to_ascii_lowercase();
                                            render_slash_command_menu(
                                                ui,
                                                idx,
                                                &query,
                                                theme,
                                                &mut commands,
                                                &mut state.slash_menu_block,
                                            );
                                        }
                                    });
                                });

                                // Context menu on right-click of any block
                                row_resp.response.context_menu(|ui| {
                                    if ui.button("Duplicate block").clicked() && !read_only {
                                        commands.push(BlockCommand::Duplicate(idx));
                                        ui.close_menu();
                                    }
                                    if ui.button("Insert paragraph below").clicked() && !read_only {
                                        commands.push(BlockCommand::InsertAfter(
                                            idx,
                                            WysiwygBlock::empty_paragraph(),
                                        ));
                                        ui.close_menu();
                                    }
                                    ui.separator();
                                    if ui.button("Delete block").clicked() && !read_only {
                                        commands.push(BlockCommand::Delete(idx));
                                        ui.close_menu();
                                    }
                                });
                            }

                            // Clickable empty area at bottom of page (like Confluence / Notion)
                            ui.add_space(12.0);
                            let (tail_rect, tail_resp) = ui.allocate_exact_size(
                                vec2(page_w, 180.0),
                                Sense::click(),
                            );
                            if state.blocks.len() == 1
                                && state.blocks[0].is_text_empty()
                                && state.active_block.is_none()
                            {
                                ui.painter().text(
                                    tail_rect.left_top() + vec2(58.0, 4.0),
                                    egui::Align2::LEFT_TOP,
                                    tx(lang, "Type '/' for commands, or start writing Markdown..."),
                                    FontId::proportional(13.0 * state.zoom),
                                    muted,
                                );
                            }
                            if tail_resp.clicked() && !read_only {
                                let last_idx = state.blocks.len().saturating_sub(1);
                                let last_is_empty_para = matches!(
                                    state.blocks.last(),
                                    Some(WysiwygBlock::Paragraph { text }) if text.is_empty()
                                );
                                if last_is_empty_para {
                                    commands.push(BlockCommand::Focus(last_idx, Some((0, 0))));
                                } else {
                                    commands.push(BlockCommand::InsertAfter(
                                        last_idx,
                                        WysiwygBlock::empty_paragraph(),
                                    ));
                                }
                            }
                        });
                    });
                });
        });

    // ---- 3. Execute deferred structural commands ----
    for cmd in commands {
        match cmd {
            BlockCommand::Focus(idx, sel) => {
                state.active_block = Some(idx);
                state.pending_focus_block = Some(idx);
                if let Some(r) = sel {
                    state.pending_cursor_range = Some(r);
                }
            }
            BlockCommand::InsertAfter(idx, block) => {
                state.insert_block_after(idx, block);
                dirty_structural = true;
            }
            BlockCommand::SplitBlock { idx, cursor_char } => {
                if idx < state.blocks.len() {
                    // Check if empty list/task/quote -> convert to paragraph instead of adding another list item
                    let is_empty_convertible = match &state.blocks[idx] {
                        WysiwygBlock::BulletItem { text, .. }
                        | WysiwygBlock::OrderedItem { text, .. }
                        | WysiwygBlock::TaskItem { text, .. }
                        | WysiwygBlock::Blockquote { text } => text.is_empty(),
                        _ => false,
                    };
                    if is_empty_convertible {
                        state.blocks[idx] = WysiwygBlock::empty_paragraph();
                        state.active_block = Some(idx);
                        state.pending_focus_block = Some(idx);
                        state.pending_cursor_range = Some((0, 0));
                        dirty_structural = true;
                    } else {
                        let (left, right) = split_text_at_char(
                            state.blocks[idx].text_ref().unwrap_or(""),
                            cursor_char,
                        );
                        if let Some(t) = state.blocks[idx].text_mut() {
                            *t = left;
                        }
                        let next_block = match &state.blocks[idx] {
                            WysiwygBlock::BulletItem { indent, .. } => WysiwygBlock::BulletItem {
                                indent: *indent,
                                text: right,
                            },
                            WysiwygBlock::OrderedItem { indent, number, .. } => {
                                WysiwygBlock::OrderedItem {
                                    indent: *indent,
                                    number: number + 1,
                                    text: right,
                                }
                            }
                            WysiwygBlock::TaskItem { indent, .. } => WysiwygBlock::TaskItem {
                                indent: *indent,
                                checked: false,
                                text: right,
                            },
                            _ => WysiwygBlock::Paragraph { text: right },
                        };
                        state.insert_block_after(idx, next_block);
                        dirty_structural = true;
                    }
                }
            }
            BlockCommand::BackspaceAtStart(idx) => {
                if idx < state.blocks.len() {
                    match &state.blocks[idx] {
                        WysiwygBlock::Heading { text, .. }
                        | WysiwygBlock::BulletItem { text, .. }
                        | WysiwygBlock::OrderedItem { text, .. }
                        | WysiwygBlock::TaskItem { text, .. }
                        | WysiwygBlock::Blockquote { text } => {
                            let t = text.clone();
                            state.blocks[idx] = WysiwygBlock::Paragraph { text: t };
                            state.pending_focus_block = Some(idx);
                            state.pending_cursor_range = Some((0, 0));
                            dirty_structural = true;
                        }
                        WysiwygBlock::Paragraph { text } if text.is_empty() && idx > 0 => {
                            state.blocks.remove(idx);
                            let prev = idx - 1;
                            let end_c = state.blocks[prev]
                                .text_ref()
                                .map(|s| s.chars().count())
                                .unwrap_or(0);
                            state.active_block = Some(prev);
                            state.pending_focus_block = Some(prev);
                            state.pending_cursor_range = Some((end_c, end_c));
                            dirty_structural = true;
                        }
                        _ => {}
                    }
                }
            }
            BlockCommand::IndentDelta(idx, delta) => {
                if let Some(block) = state.blocks.get_mut(idx) {
                    match block {
                        WysiwygBlock::BulletItem { indent, .. }
                        | WysiwygBlock::OrderedItem { indent, .. }
                        | WysiwygBlock::TaskItem { indent, .. } => {
                            let next = (*indent as isize + delta).clamp(0, 6) as usize;
                            if next != *indent {
                                *indent = next;
                                dirty_structural = true;
                            }
                        }
                        _ => {}
                    }
                }
            }
            BlockCommand::MoveUp(idx) => {
                if idx > 0 && idx < state.blocks.len() {
                    state.blocks.swap(idx, idx - 1);
                    state.active_block = Some(idx - 1);
                    dirty_structural = true;
                }
            }
            BlockCommand::MoveDown(idx) => {
                if idx + 1 < state.blocks.len() {
                    state.blocks.swap(idx, idx + 1);
                    state.active_block = Some(idx + 1);
                    dirty_structural = true;
                }
            }
            BlockCommand::Duplicate(idx) => {
                if let Some(cloned) = state.blocks.get(idx).cloned() {
                    state.insert_block_after(idx, cloned);
                    dirty_structural = true;
                }
            }
            BlockCommand::Delete(idx) => {
                if idx < state.blocks.len() {
                    state.blocks.remove(idx);
                    if state.blocks.is_empty() {
                        state.blocks.push(WysiwygBlock::empty_paragraph());
                    }
                    let next_idx = idx.min(state.blocks.len() - 1);
                    state.active_block = Some(next_idx);
                    state.slash_menu_block = None;
                    dirty_structural = true;
                }
            }
            BlockCommand::ApplySlash(idx, target) => {
                if idx < state.blocks.len() {
                    if let Some(t) = state.blocks[idx].text_mut() {
                        t.clear();
                    }
                    state.active_block = Some(idx);
                    state.convert_active_block(target);
                    state.slash_menu_block = None;
                    dirty_structural = true;
                }
            }
        }
    }

    if dirty_structural || dirty_typing {
        state.commit_to_doc(doc, dirty_structural);
        action.modified = true;
    }

    action
}

// ---- Individual Block Renderer & In-Place Editor ----

#[allow(clippy::too_many_arguments)]
fn render_single_block(
    ui: &mut Ui,
    block_id: Id,
    idx: usize,
    block: &mut WysiwygBlock,
    is_active: bool,
    want_focus: bool,
    read_only: bool,
    zoom: f32,
    base_sz: f32,
    is_dark: bool,
    theme: &NppTheme,
    syntax: &SyntaxEngine,
    syn_theme: &SynTheme,
    active_block: &mut Option<usize>,
    active_selection: &mut Option<(usize, usize)>,
    pending_focus_block: &mut Option<usize>,
    pending_cursor_range: &mut Option<(usize, usize)>,
    slash_menu_block: &mut Option<usize>,
    mermaid_edit_blocks: &mut BTreeSet<usize>,
    dirty_typing: &mut bool,
    dirty_structural: &mut bool,
    commands: &mut Vec<BlockCommand>,
) {
    let fg = theme.editor_fg.to_color32();
    let accent = theme.tab_accent.to_color32();
    let border = theme.border_color.to_color32();
    let muted = theme.text_muted.to_color32();

    match block {
        WysiwygBlock::Heading { level, text } => {
            let sz = match *level {
                1 => 27.0 * zoom,
                2 => 22.0 * zoom,
                3 => 18.0 * zoom,
                4 => 15.5 * zoom,
                _ => 14.0 * zoom,
            };
            let heading_color = if *level <= 2 { accent } else { fg };
            ui.add_space(if *level == 1 { 10.0 } else { 6.0 } * zoom);

            if is_active && !read_only {
                let changed = render_inline_text_edit(
                    ui,
                    block_id,
                    idx,
                    text,
                    FontId::proportional(sz),
                    heading_color,
                    true,
                    false,
                    "Heading...",
                    want_focus,
                    active_block,
                    active_selection,
                    pending_focus_block,
                    pending_cursor_range,
                    commands,
                );
                if changed {
                    *dirty_typing = true;
                }
            } else {
                let job = build_inline_layout_job(text, sz, true, false, heading_color, accent, is_dark);
                let resp = ui.add(egui::Label::new(job).wrap().sense(Sense::click()));
                if resp.clicked() {
                    let end = text.chars().count();
                    commands.push(BlockCommand::Focus(idx, Some((end, end))));
                }
            }

            if *level == 1 {
                let r = ui.available_rect_before_wrap();
                ui.painter().line_segment(
                    [pos2(r.left(), r.top() + 2.0), pos2(r.right(), r.top() + 2.0)],
                    Stroke::new(1.0_f32, border),
                );
                ui.add_space(4.0);
            }
        }

        WysiwygBlock::Paragraph { text } => {
            if is_active && !read_only {
                let changed = render_inline_text_edit(
                    ui,
                    block_id,
                    idx,
                    text,
                    FontId::proportional(base_sz),
                    fg,
                    true,
                    false,
                    "Type '/' for commands...",
                    want_focus,
                    active_block,
                    active_selection,
                    pending_focus_block,
                    pending_cursor_range,
                    commands,
                );
                if changed {
                    *dirty_typing = true;
                    // Open/close slash command menu when paragraph starts with `/`
                    if text.starts_with('/') && !text.contains(' ') && text.len() <= 20 {
                        *slash_menu_block = Some(idx);
                    } else if *slash_menu_block == Some(idx) {
                        *slash_menu_block = None;
                    }
                    // Confluence-style Markdown auto-conversion rules
                    if apply_markdown_input_rule(block) {
                        *slash_menu_block = None;
                        *dirty_structural = true;
                        let new_len = block
                            .text_ref()
                            .map(|s| s.chars().count())
                            .unwrap_or(0);
                        *pending_focus_block = Some(idx);
                        *pending_cursor_range = Some((new_len, new_len));
                    }
                }
            } else {
                if text.is_empty() {
                    let (_, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), base_sz + 6.0), Sense::click());
                    if resp.clicked() {
                        commands.push(BlockCommand::Focus(idx, Some((0, 0))));
                    }
                } else {
                    let job = build_inline_layout_job(text, base_sz, false, false, fg, accent, is_dark);
                    let resp = ui.add(egui::Label::new(job).wrap().sense(Sense::click()));
                    if resp.clicked() {
                        let end = text.chars().count();
                        commands.push(BlockCommand::Focus(idx, Some((end, end))));
                    }
                }
            }
        }

        WysiwygBlock::BulletItem { indent, text } => {
            let bullet = match *indent % 3 {
                0 => "•",
                1 => "◦",
                _ => "▪",
            };
            ui.horizontal_top(|ui| {
                ui.add_space((*indent as f32) * 20.0 * zoom + 4.0);
                ui.label(
                    RichText::new(bullet)
                        .size(base_sz * 1.1)
                        .strong()
                        .color(accent),
                );
                ui.add_space(4.0);
                if is_active && !read_only {
                    let changed = render_inline_text_edit(
                        ui,
                        block_id,
                        idx,
                        text,
                        FontId::proportional(base_sz),
                        fg,
                        true,
                        true,
                        "List item...",
                        want_focus,
                        active_block,
                        active_selection,
                        pending_focus_block,
                        pending_cursor_range,
                        commands,
                    );
                    if changed {
                        *dirty_typing = true;
                    }
                } else {
                    let job = build_inline_layout_job(text, base_sz, false, false, fg, accent, is_dark);
                    let resp = ui.add(egui::Label::new(job).wrap().sense(Sense::click()));
                    if resp.clicked() {
                        let end = text.chars().count();
                        commands.push(BlockCommand::Focus(idx, Some((end, end))));
                    }
                }
            });
        }

        WysiwygBlock::OrderedItem {
            indent,
            number,
            text,
        } => {
            ui.horizontal_top(|ui| {
                ui.add_space((*indent as f32) * 20.0 * zoom + 4.0);
                ui.label(
                    RichText::new(format!("{}.", number))
                        .size(base_sz)
                        .strong()
                        .color(accent),
                );
                ui.add_space(3.0);
                if is_active && !read_only {
                    let changed = render_inline_text_edit(
                        ui,
                        block_id,
                        idx,
                        text,
                        FontId::proportional(base_sz),
                        fg,
                        true,
                        true,
                        "Numbered item...",
                        want_focus,
                        active_block,
                        active_selection,
                        pending_focus_block,
                        pending_cursor_range,
                        commands,
                    );
                    if changed {
                        *dirty_typing = true;
                    }
                } else {
                    let job = build_inline_layout_job(text, base_sz, false, false, fg, accent, is_dark);
                    let resp = ui.add(egui::Label::new(job).wrap().sense(Sense::click()));
                    if resp.clicked() {
                        let end = text.chars().count();
                        commands.push(BlockCommand::Focus(idx, Some((end, end))));
                    }
                }
            });
        }

        WysiwygBlock::TaskItem {
            indent,
            checked,
            text,
        } => {
            ui.horizontal_top(|ui| {
                ui.add_space((*indent as f32) * 20.0 * zoom + 2.0);
                let mut chk = *checked;
                if ui.checkbox(&mut chk, "").changed() && !read_only {
                    *checked = chk;
                    *dirty_structural = true;
                }
                let text_color = if *checked { muted } else { fg };
                if is_active && !read_only {
                    let changed = render_inline_text_edit(
                        ui,
                        block_id,
                        idx,
                        text,
                        FontId::proportional(base_sz),
                        text_color,
                        true,
                        true,
                        "Task item...",
                        want_focus,
                        active_block,
                        active_selection,
                        pending_focus_block,
                        pending_cursor_range,
                        commands,
                    );
                    if changed {
                        *dirty_typing = true;
                    }
                } else {
                    let job = build_inline_layout_job(
                        text,
                        base_sz,
                        false,
                        *checked,
                        text_color,
                        accent,
                        is_dark,
                    );
                    let resp = ui.add(egui::Label::new(job).wrap().sense(Sense::click()));
                    if resp.clicked() {
                        let end = text.chars().count();
                        commands.push(BlockCommand::Focus(idx, Some((end, end))));
                    }
                }
            });
        }

        WysiwygBlock::Blockquote { text } => {
            let fill = if is_dark {
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 18)
            } else {
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 14)
            };
            let frame_resp = Frame::none()
                .fill(fill)
                .rounding(Rounding::same(4.0))
                .inner_margin(Margin {
                    left: 14.0,
                    right: 12.0,
                    top: 8.0,
                    bottom: 8.0,
                })
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    if is_active && !read_only {
                        let changed = render_multiline_text_edit(
                            ui,
                            block_id,
                            idx,
                            text,
                            FontId::proportional(base_sz),
                            muted,
                            "Quote...",
                            want_focus,
                            active_block,
                            active_selection,
                            pending_focus_block,
                            pending_cursor_range,
                        );
                        if changed {
                            *dirty_typing = true;
                        }
                    } else {
                        let job = build_inline_layout_job(
                            text,
                            base_sz,
                            false,
                            false,
                            muted,
                            accent,
                            is_dark,
                        );
                        let resp = ui.add(egui::Label::new(job).wrap().sense(Sense::click()));
                        if resp.clicked() {
                            let end = text.chars().count();
                            commands.push(BlockCommand::Focus(idx, Some((end, end))));
                        }
                    }
                });
            let r = frame_resp.response.rect;
            ui.painter().rect_filled(
                egui::Rect::from_min_max(r.left_top(), pos2(r.left() + 3.5, r.bottom())),
                Rounding::same(2.0),
                accent,
            );
        }

        WysiwygBlock::Callout { kind, title, text } => {
            let (tint, bar_col) = callout_colors(*kind, is_dark);
            let frame_resp = Frame::none()
                .fill(tint)
                .rounding(Rounding::same(6.0))
                .stroke(Stroke::new(
                    0.8_f32,
                    Color32::from_rgba_unmultiplied(bar_col.r(), bar_col.g(), bar_col.b(), 70),
                ))
                .inner_margin(Margin {
                    left: 14.0,
                    right: 12.0,
                    top: 10.0,
                    bottom: 10.0,
                })
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(kind.icon())
                                .size(base_sz * 1.1)
                                .strong()
                                .color(bar_col),
                        );
                        if is_active && !read_only {
                            let resp = ui.add(
                                TextEdit::singleline(title)
                                    .frame(false)
                                    .desired_width(220.0)
                                    .font(FontId::proportional(base_sz))
                                    .text_color(bar_col)
                                    .hint_text(kind.label()),
                            );
                            if resp.changed() {
                                *dirty_typing = true;
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                for &k in CalloutKind::all().iter().rev() {
                                    let sel = *kind == k;
                                    if ui
                                        .selectable_label(
                                            sel,
                                            RichText::new(k.label()).size(10.5),
                                        )
                                        .clicked()
                                    {
                                        *kind = k;
                                        *dirty_structural = true;
                                    }
                                }
                            });
                        } else {
                            let hdr = if title.trim().is_empty() {
                                kind.label()
                            } else {
                                title.as_str()
                            };
                            let resp = ui.add(
                                egui::Label::new(
                                    RichText::new(hdr)
                                        .strong()
                                        .size(base_sz)
                                        .color(bar_col),
                                )
                                .sense(Sense::click()),
                            );
                            if resp.clicked() {
                                let end = text.chars().count();
                                commands.push(BlockCommand::Focus(idx, Some((end, end))));
                            }
                        }
                    });
                    ui.add_space(4.0);
                    if is_active && !read_only {
                        let changed = render_multiline_text_edit(
                            ui,
                            block_id,
                            idx,
                            text,
                            FontId::proportional(base_sz * 0.96),
                            fg,
                            "Panel content...",
                            want_focus,
                            active_block,
                            active_selection,
                            pending_focus_block,
                            pending_cursor_range,
                        );
                        if changed {
                            *dirty_typing = true;
                        }
                    } else if !text.is_empty() {
                        let job = build_inline_layout_job(
                            text,
                            base_sz * 0.96,
                            false,
                            false,
                            fg,
                            accent,
                            is_dark,
                        );
                        let resp = ui.add(egui::Label::new(job).wrap().sense(Sense::click()));
                        if resp.clicked() {
                            let end = text.chars().count();
                            commands.push(BlockCommand::Focus(idx, Some((end, end))));
                        }
                    }
                });
            let r = frame_resp.response.rect;
            ui.painter().rect_filled(
                egui::Rect::from_min_max(r.left_top(), pos2(r.left() + 4.0, r.bottom())),
                Rounding::same(2.0),
                bar_col,
            );
        }

        WysiwygBlock::CodeBlock { language, code } => {
            let is_mermaid = language.eq_ignore_ascii_case("mermaid");
            let editing_mermaid = mermaid_edit_blocks.contains(&idx);
            let card_bg = if is_dark {
                Color32::from_rgb(24, 26, 33)
            } else {
                Color32::from_rgb(245, 247, 250)
            };

            Frame::none()
                .fill(card_bg)
                .rounding(Rounding::same(6.0))
                .stroke(Stroke::new(1.0_f32, border))
                .inner_margin(Margin::symmetric(10.0, 8.0))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    // Code block header bar
                    ui.horizontal(|ui| {
                        let lang_label = if language.is_empty() {
                            "plain"
                        } else {
                            language.as_str()
                        };
                        if !read_only {
                            egui::ComboBox::from_id_salt(("wysiwyg_code_lang", idx))
                                .selected_text(RichText::new(lang_label).size(11.0).color(accent))
                                .width(96.0)
                                .show_ui(ui, |ui| {
                                    for l in [
                                        "",
                                        "rust",
                                        "python",
                                        "javascript",
                                        "typescript",
                                        "json",
                                        "yaml",
                                        "sql",
                                        "bash",
                                        "html",
                                        "css",
                                        "markdown",
                                        "mermaid",
                                    ] {
                                        let disp = if l.is_empty() { "plain" } else { l };
                                        if ui
                                            .selectable_label(
                                                language.eq_ignore_ascii_case(l),
                                                disp,
                                            )
                                            .clicked()
                                        {
                                            *language = l.to_string();
                                            *dirty_structural = true;
                                        }
                                    }
                                });
                        } else {
                            ui.label(RichText::new(lang_label).size(11.0).color(accent));
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Copy").clicked() {
                                ui.ctx().copy_text(code.clone());
                            }
                            if is_mermaid {
                                let toggle_lbl = if editing_mermaid {
                                    "Diagram"
                                } else {
                                    "Edit Mermaid"
                                };
                                if ui.small_button(toggle_lbl).clicked() {
                                    if editing_mermaid {
                                        mermaid_edit_blocks.remove(&idx);
                                    } else {
                                        mermaid_edit_blocks.insert(idx);
                                        *active_block = Some(idx);
                                        *pending_focus_block = Some(idx);
                                    }
                                }
                            }
                        });
                    });

                    ui.add_space(4.0);

                    if is_mermaid && !editing_mermaid {
                        let diagram = parse_mermaid(code);
                        render_mermaid_card(ui, &diagram, theme, zoom);
                    } else if (is_active || editing_mermaid) && !read_only {
                        let changed = render_multiline_text_edit(
                            ui,
                            block_id,
                            idx,
                            code,
                            FontId::monospace(12.5 * zoom),
                            fg,
                            "Write code...",
                            want_focus,
                            active_block,
                            active_selection,
                            pending_focus_block,
                            pending_cursor_range,
                        );
                        if changed {
                            *dirty_typing = true;
                        }
                    } else {
                        let job = build_highlighted_code_job(
                            code,
                            language,
                            syntax,
                            syn_theme,
                            12.5 * zoom,
                            fg,
                        );
                        let resp = ui.add(egui::Label::new(job).sense(Sense::click()));
                        if resp.clicked() {
                            let end = code.chars().count();
                            commands.push(BlockCommand::Focus(idx, Some((end, end))));
                        }
                    }
                });
        }

        WysiwygBlock::Table {
            headers,
            alignments,
            rows,
        } => {
            let hdr_bg = if is_dark {
                Color32::from_rgb(36, 40, 50)
            } else {
                Color32::from_rgb(235, 240, 248)
            };
            let row_alt_bg = if is_dark {
                Color32::from_rgba_unmultiplied(255, 255, 255, 7)
            } else {
                Color32::from_rgba_unmultiplied(0, 0, 0, 6)
            };

            let cols = headers.len().max(1);
            let col_w = ((ui.available_width() - 12.0) / cols as f32).clamp(90.0, 260.0);

            Frame::none()
                .rounding(Rounding::same(5.0))
                .stroke(Stroke::new(1.0_f32, border))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;

                    // Header row
                    ui.horizontal(|ui| {
                        for c in 0..cols {
                            Frame::none()
                                .fill(hdr_bg)
                                .stroke(Stroke::new(0.5_f32, border))
                                .inner_margin(Margin::symmetric(8.0, 6.0))
                                .show(ui, |ui| {
                                    ui.set_width(col_w);
                                    if !read_only {
                                        let resp = ui.add(
                                            TextEdit::singleline(&mut headers[c])
                                                .frame(false)
                                                .desired_width(col_w - 16.0)
                                                .font(FontId::proportional(base_sz * 0.94))
                                                .text_color(accent)
                                                .hint_text("Header"),
                                        );
                                        if resp.gained_focus() {
                                            *active_block = Some(idx);
                                        }
                                        if resp.changed() {
                                            *dirty_typing = true;
                                        }
                                    } else {
                                        ui.label(
                                            RichText::new(&headers[c])
                                                .strong()
                                                .size(base_sz * 0.94)
                                                .color(accent),
                                        );
                                    }
                                });
                        }
                    });

                    // Data rows
                    for (r_idx, row) in rows.iter_mut().enumerate() {
                        if row.len() < cols {
                            row.resize(cols, String::new());
                        }
                        let fill = if r_idx % 2 == 1 {
                            row_alt_bg
                        } else {
                            Color32::TRANSPARENT
                        };
                        ui.horizontal(|ui| {
                            for c in 0..cols {
                                Frame::none()
                                    .fill(fill)
                                    .stroke(Stroke::new(0.5_f32, border))
                                    .inner_margin(Margin::symmetric(8.0, 5.0))
                                    .show(ui, |ui| {
                                        ui.set_width(col_w);
                                        if !read_only {
                                            let resp = ui.add(
                                                TextEdit::singleline(&mut row[c])
                                                    .frame(false)
                                                    .desired_width(col_w - 16.0)
                                                    .font(FontId::proportional(base_sz * 0.92))
                                                    .text_color(fg),
                                            );
                                            if resp.gained_focus() {
                                                *active_block = Some(idx);
                                            }
                                            if resp.changed() {
                                                *dirty_typing = true;
                                            }
                                        } else {
                                            ui.label(
                                                RichText::new(&row[c])
                                                    .size(base_sz * 0.92)
                                                    .color(fg),
                                            );
                                        }
                                    });
                            }
                        });
                    }
                });

            // Confluence-style table controls (+ Row, + Col, - Row, - Col)
            if !read_only {
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if ui.small_button("+ Row").clicked() {
                        rows.push(vec![String::new(); cols]);
                        *dirty_structural = true;
                    }
                    if ui.small_button("+ Column").clicked() {
                        headers.push(format!("Column {}", cols + 1));
                        alignments.push(TableAlign::Left);
                        for r in rows.iter_mut() {
                            r.push(String::new());
                        }
                        *dirty_structural = true;
                    }
                    if rows.len() > 1 && ui.small_button("- Row").clicked() {
                        rows.pop();
                        *dirty_structural = true;
                    }
                    if headers.len() > 1 && ui.small_button("- Column").clicked() {
                        headers.pop();
                        alignments.pop();
                        for r in rows.iter_mut() {
                            r.pop();
                        }
                        *dirty_structural = true;
                    }
                });
            }
        }

        WysiwygBlock::Divider => {
            let (rect, resp) =
                ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::click());
            let y = rect.center().y;
            let col = if is_active { accent } else { border };
            ui.painter().line_segment(
                [pos2(rect.left(), y), pos2(rect.right(), y)],
                Stroke::new(if is_active { 2.0_f32 } else { 1.2_f32 }, col),
            );
            if resp.clicked() {
                *active_block = Some(idx);
            }
        }
    }
}

// ---- Reusable In-Place TextEdit Helpers ----

#[allow(clippy::too_many_arguments)]
fn render_inline_text_edit(
    ui: &mut Ui,
    block_id: Id,
    idx: usize,
    text: &mut String,
    font: FontId,
    color: Color32,
    split_on_enter: bool,
    allow_tab_indent: bool,
    hint: &str,
    want_focus: bool,
    active_block: &mut Option<usize>,
    active_selection: &mut Option<(usize, usize)>,
    pending_focus_block: &mut Option<usize>,
    pending_cursor_range: &mut Option<(usize, usize)>,
    commands: &mut Vec<BlockCommand>,
) -> bool {
    // Capture Enter / Backspace / Tab before TextEdit consumes them when focused,
    // but never steal keys while IME is actively composing (non-empty Preedit without
    // Commit/Disabled), and defer computing the Enter split position until AFTER
    // TextEdit::show() processes any same-frame IME Commit (e.g. macOS Korean IME).
    let is_focused_now = ui.memory(|m| m.has_focus(block_id));
    let mut enter_pressed = false;
    let mut backspace_at_zero = false;
    let mut tab_delta: isize = 0;

    if is_focused_now {
        let cur_cursor = egui::TextEdit::load_state(ui.ctx(), block_id)
            .and_then(|s| s.cursor.char_range())
            .map(|r| (r.primary.index, r.secondary.index));

        ui.ctx().input_mut(|i| {
            let has_active_ime_preedit = i.events.iter().any(|ev| {
                matches!(ev, egui::Event::Ime(egui::ImeEvent::Preedit(s)) if !s.is_empty())
            }) && !i.events.iter().any(|ev| {
                matches!(
                    ev,
                    egui::Event::Ime(egui::ImeEvent::Commit(_) | egui::ImeEvent::Disabled)
                )
            });

            if !has_active_ime_preedit {
                if split_on_enter
                    && !i.modifiers.shift
                    && i.consume_key(Modifiers::NONE, Key::Enter)
                {
                    enter_pressed = true;
                } else if i.key_pressed(Key::Backspace) {
                    if let Some((a, b)) = cur_cursor {
                        if a == 0 && b == 0 {
                            i.consume_key(Modifiers::NONE, Key::Backspace);
                            backspace_at_zero = true;
                        }
                    }
                } else if allow_tab_indent && i.consume_key(Modifiers::SHIFT, Key::Tab) {
                    tab_delta = -1;
                } else if allow_tab_indent && i.consume_key(Modifiers::NONE, Key::Tab) {
                    tab_delta = 1;
                }
            }
        });

        if backspace_at_zero {
            commands.push(BlockCommand::BackspaceAtStart(idx));
        } else if tab_delta != 0 {
            commands.push(BlockCommand::IndentDelta(idx, tab_delta));
        }
    }

    let out = TextEdit::multiline(text)
        .id(block_id)
        .frame(false)
        .desired_rows(1)
        .desired_width(ui.available_width())
        .font(font)
        .text_color(color)
        .hint_text(hint)
        .show(ui);

    if enter_pressed {
        // Use the post-TextEdit cursor range so any same-frame IME Commit
        // (such as finalizing the last Hangul syllable on macOS) stays on
        // the current line instead of being split onto the next block.
        let split_at = out
            .cursor_range
            .map(|r| r.primary.ccursor.index.max(r.secondary.ccursor.index))
            .unwrap_or_else(|| text.chars().count());
        commands.push(BlockCommand::SplitBlock {
            idx,
            cursor_char: split_at,
        });
    }

    if want_focus {
        out.response.request_focus();
        *pending_focus_block = None;
        if let Some((start_c, end_c)) = pending_cursor_range.take() {
            let mut state = out.state.clone();
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(start_c),
                CCursor::new(end_c),
            )));
            state.store(ui.ctx(), out.response.id);
        }
    }

    if out.response.has_focus() {
        *active_block = Some(idx);
        if let Some(r) = out.cursor_range {
            *active_selection = Some((r.primary.ccursor.index, r.secondary.ccursor.index));
        }
    }

    out.response.changed()
}

#[allow(clippy::too_many_arguments)]
fn render_multiline_text_edit(
    ui: &mut Ui,
    block_id: Id,
    idx: usize,
    text: &mut String,
    font: FontId,
    color: Color32,
    hint: &str,
    want_focus: bool,
    active_block: &mut Option<usize>,
    active_selection: &mut Option<(usize, usize)>,
    pending_focus_block: &mut Option<usize>,
    pending_cursor_range: &mut Option<(usize, usize)>,
) -> bool {
    let out = TextEdit::multiline(text)
        .id(block_id)
        .frame(false)
        .desired_rows(2)
        .desired_width(ui.available_width())
        .font(font)
        .text_color(color)
        .hint_text(hint)
        .show(ui);

    if want_focus {
        out.response.request_focus();
        *pending_focus_block = None;
        if let Some((start_c, end_c)) = pending_cursor_range.take() {
            let mut state = out.state.clone();
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(start_c),
                CCursor::new(end_c),
            )));
            state.store(ui.ctx(), out.response.id);
        }
    }

    if out.response.has_focus() {
        *active_block = Some(idx);
        if let Some(r) = out.cursor_range {
            *active_selection = Some((r.primary.ccursor.index, r.secondary.ccursor.index));
        }
    }

    out.response.changed()
}

// ---- Confluence-style `/` Slash Command Palette ----

fn render_slash_command_menu(
    ui: &mut Ui,
    idx: usize,
    query: &str,
    theme: &NppTheme,
    commands: &mut Vec<BlockCommand>,
    slash_menu_block: &mut Option<usize>,
) {
    let bg = theme.chrome_bg.to_color32();
    let fg = theme.editor_fg.to_color32();
    let accent = theme.tab_accent.to_color32();
    let border = theme.border_color.to_color32();
    let muted = theme.text_muted.to_color32();

    let items: &[(&str, &str, &str, BlockConvertTarget)] = &[
        ("H1", "Heading 1", "h1 heading title", BlockConvertTarget::Heading(1)),
        ("H2", "Heading 2", "h2 heading subtitle", BlockConvertTarget::Heading(2)),
        ("H3", "Heading 3", "h3 heading section", BlockConvertTarget::Heading(3)),
        ("•", "Bullet List", "bullet list ul", BlockConvertTarget::Bullet),
        ("1.", "Numbered List", "number ordered list ol", BlockConvertTarget::Ordered),
        ("☑", "Task List", "todo task check checklist", BlockConvertTarget::Task),
        ("❝", "Quote", "quote blockquote", BlockConvertTarget::Quote),
        ("ℹ", "Info Panel", "info callout panel", BlockConvertTarget::Callout(CalloutKind::Info)),
        ("✔", "Tip Panel", "tip success callout panel", BlockConvertTarget::Callout(CalloutKind::Tip)),
        ("⚠", "Warning Panel", "warning caution alert panel", BlockConvertTarget::Callout(CalloutKind::Warning)),
        ("✎", "Note Panel", "note important callout panel", BlockConvertTarget::Callout(CalloutKind::Note)),
        ("</>", "Code Block", "code snippet", BlockConvertTarget::Code("")),
        ("⊞", "Table", "table grid", BlockConvertTarget::Table),
        ("◇", "Mermaid Diagram", "mermaid diagram chart", BlockConvertTarget::Mermaid),
        ("―", "Divider", "divider hr line", BlockConvertTarget::Divider),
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
        return;
    }

    Frame::none()
        .fill(bg)
        .rounding(Rounding::same(6.0))
        .stroke(Stroke::new(1.0_f32, border))
        .inner_margin(Margin::symmetric(8.0, 6.0))
        .show(ui, |ui| {
            ui.set_max_width(300.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Insert block")
                        .size(11.0)
                        .strong()
                        .color(muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("×").clicked() {
                        *slash_menu_block = None;
                    }
                });
            });
            ui.separator();
            for (icon, name, _, target) in filtered.iter().take(8) {
                let row = ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(*icon)
                            .strong()
                            .size(12.0)
                            .color(accent),
                    );
                    ui.add_space(6.0);
                    ui.label(RichText::new(*name).size(12.5).color(fg));
                });
                let resp = ui.interact(row.response.rect, ui.id().with(name), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(
                        row.response.rect.expand2(vec2(4.0, 1.5)),
                        Rounding::same(4.0),
                        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 28),
                    );
                }
                if resp.clicked() {
                    commands.push(BlockCommand::ApplySlash(idx, *target));
                }
            }
        });
}

// ---- Rich Inline & Code LayoutJob Builders ----

fn build_inline_layout_job(
    text: &str,
    font_size: f32,
    force_bold: bool,
    force_strike: bool,
    base_color: Color32,
    accent: Color32,
    is_dark: bool,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    let spans = parse_inline_spans(text);
    if spans.is_empty() {
        job.append(
            text,
            0.0,
            TextFormat {
                font_id: FontId::proportional(font_size),
                color: base_color,
                strikethrough: if force_strike {
                    Stroke::new(1.2_f32, base_color)
                } else {
                    Stroke::NONE
                },
                ..Default::default()
            },
        );
        return job;
    }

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

    for sp in spans {
        let mut fmt = TextFormat::default();
        if sp.code {
            fmt.font_id = FontId::new(font_size * 0.88, FontFamily::Monospace);
            fmt.color = code_fg;
            fmt.background = code_bg;
        } else {
            fmt.font_id = FontId::proportional(font_size);
            fmt.color = if sp.link.is_some() { accent } else { base_color };
        }
        if sp.italic {
            fmt.italics = true;
        }
        if sp.bold || force_bold {
            // Simulate bold slightly brighter/larger in proportional font
            fmt.color = if sp.link.is_some() {
                accent
            } else if sp.code {
                code_fg
            } else if is_dark {
                Color32::from_rgb(
                    base_color.r().saturating_add(22),
                    base_color.g().saturating_add(22),
                    base_color.b().saturating_add(22),
                )
            } else {
                Color32::from_rgb(
                    base_color.r().saturating_sub(24),
                    base_color.g().saturating_sub(24),
                    base_color.b().saturating_sub(24),
                )
            };
        }
        if sp.strike || force_strike {
            fmt.strikethrough = Stroke::new(1.2_f32, fmt.color);
        }
        if sp.link.is_some() {
            fmt.underline = Stroke::new(1.0_f32, accent);
        }
        job.append(&sp.text, 0.0, fmt);
    }
    job
}

fn build_highlighted_code_job(
    code: &str,
    lang: &str,
    syntax: &SyntaxEngine,
    syn_theme: &SynTheme,
    font_size: f32,
    fallback_fg: Color32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    let font = FontId::monospace(font_size);
    let syn_ref = if lang.is_empty() {
        syntax.syntax_set.find_syntax_plain_text()
    } else {
        syntax
            .syntax_set
            .find_syntax_by_token(lang)
            .unwrap_or_else(|| syntax.syntax_set.find_syntax_plain_text())
    };
    let mut h = syntect::easy::HighlightLines::new(syn_ref, syn_theme);
    for (li, line) in code.lines().enumerate() {
        if li > 0 {
            job.append(
                "\n",
                0.0,
                TextFormat {
                    font_id: font.clone(),
                    color: fallback_fg,
                    ..Default::default()
                },
            );
        }
        if let Ok(ranges) = h.highlight_line(line, &syntax.syntax_set) {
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
                        font_id: font.clone(),
                        color: c,
                        ..Default::default()
                    },
                );
            }
        } else {
            job.append(
                line,
                0.0,
                TextFormat {
                    font_id: font.clone(),
                    color: fallback_fg,
                    ..Default::default()
                },
            );
        }
    }
    if code.is_empty() {
        job.append(
            "// Click to edit code...",
            0.0,
            TextFormat {
                font_id: font,
                color: Color32::from_rgba_unmultiplied(
                    fallback_fg.r(),
                    fallback_fg.g(),
                    fallback_fg.b(),
                    110,
                ),
                ..Default::default()
            },
        );
    }
    job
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

fn split_text_at_char(s: &str, char_idx: usize) -> (String, String) {
    let byte_idx = s
        .char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len());
    (s[..byte_idx].to_string(), s[byte_idx..].to_string())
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
