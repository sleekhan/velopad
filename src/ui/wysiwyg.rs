//! Confluence-style Block WYSIWYG Editor UI for VeloPad.
//!
//! Renders true WYSIWYG Confluence blocks with zero raw Markdown tags visible
//! (styled headings, pure rich formatted paragraphs/lists/quotes, clickable task
//! checkboxes, colored Info/Tip/Warning/Note callout panels, interactive grid
//! tables, syntax-highlighted code cards, live Mermaid diagrams, inline images)
//! combined with a document-level **Cross-Block Multi-Line Selection Engine**
//! supporting mouse drag across blocks, `Shift+↑/↓/←/→`, `⌘A`, `⌘C`, `⌘X`, `⌘V`,
//! `Backspace`/`Delete`, multi-block toolbar formatting, and arrow-key navigation.

use crate::core::document::Document;
use crate::core::mermaid::parse_mermaid;
use crate::core::rtf::markdown_to_rich_clipboard;
use crate::core::wysiwyg::{
    apply_markdown_input_rule, delete_multi_selection, extract_multi_selection_markdown,
    insert_markdown_link, parse_inline_spans, parse_markdown_blocks, renumber_ordered_lists,
    replace_multi_selection_with_text, serialize_markdown_blocks, source_to_visual_char_idx,
    toggle_inline_wrap, visual_to_source_char_idx, CalloutKind, MultiBlockSelection, TableAlign,
    WysiwygBlock,
};
use crate::i18n::{tx, UiLang};
use crate::platform::macos_bridge;
use crate::theme::npp_theme::NppTheme;
use crate::theme::syntax::SyntaxEngine;
use crate::ui::normalize_display_text;
use crate::ui::preview::render_mermaid_card;
use crate::ui::text_layout::{hangul_singleline_style, layout_hangul, layout_hangul_singleline};
use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use egui::{
    pos2, vec2, Color32, ColorImage, FontFamily, FontId, Frame, Galley, Id, Key, Margin, Modifiers,
    Pos2, Rect, RichText, Rounding, ScrollArea, Sense, Stroke, TextEdit, TextureHandle,
    TextureOptions, Ui, Vec2,
};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use syntect::highlighting::Theme as SynTheme;

/// Result actions emitted by the WYSIWYG editor pane back to `VeloPadApp`.
pub struct WysiwygAction {
    pub switch_to_source: bool,
    pub export_html: bool,
    pub modified: bool,
    pub copied_rich: bool,
}

enum CachedImage {
    Loaded {
        texture: TextureHandle,
        size: Vec2,
    },
    Failed(String),
}

/// Geometry & galley recorded for each block during rendering to support
/// pixel-accurate click placement, cross-block mouse drag selection, and
/// continuous multi-block selection highlight painting.
struct BlockHitBox {
    idx: usize,
    rect: Rect,
    galley: Option<(Pos2, Arc<Galley>, bool /* is_pure_visual */)>,
}

/// Persistent UI state for the Confluence-style Block WYSIWYG editor.
pub struct WysiwygState {
    pub doc_id: u64,
    pub doc_revision: u64,
    pub blocks: Vec<WysiwygBlock>,
    pub active_block: Option<usize>,
    pub active_selection: Option<(usize, usize)>,
    /// Visual row/column snapshot of the active block's caret from the previous frame:
    /// `(block_idx, row, total_rows, col)`.
    pub active_rcursor: Option<(usize, usize, usize, usize)>,
    /// Persistent multi-block / cross-line selection (`anchor`, `head` as `(block_idx, source_char)`).
    pub multi_sel: Option<MultiBlockSelection>,
    /// Active mouse drag anchor started on an unfocused block: `(block_idx, source_char)`.
    pub drag_anchor: Option<(usize, usize)>,
    /// Active mouse drag started inside an already-focused `TextEdit`: `(block_idx, source_char, block_rect)`.
    pub focused_drag_origin: Option<(usize, usize, Rect)>,
    pub pending_focus_block: Option<usize>,
    pub pending_cursor_range: Option<(usize, usize)>,
    /// Pending focus inside a Table block: `(block_idx, row_pos [0=header, 1+=body], col, cursor_char)`.
    pub pending_table_cell: Option<(usize, usize, usize, usize)>,
    pub slash_menu_block: Option<usize>,
    pub zoom: f32,
    pub show_link_popup: bool,
    pub link_label: String,
    pub link_url: String,
    pub show_image_popup: bool,
    pub image_alt: String,
    pub image_src: String,
    pub mermaid_edit_blocks: BTreeSet<usize>,
    /// Per-table user-resized column widths (keyed by block index).
    pub table_col_widths: HashMap<usize, Vec<f32>>,
    pub last_undo_push: Option<Instant>,
    image_cache: HashMap<String, CachedImage>,
}

impl Default for WysiwygState {
    fn default() -> Self {
        Self {
            doc_id: 0,
            doc_revision: u64::MAX,
            blocks: vec![WysiwygBlock::empty_paragraph()],
            active_block: None,
            active_selection: None,
            active_rcursor: None,
            multi_sel: None,
            drag_anchor: None,
            focused_drag_origin: None,
            pending_focus_block: None,
            pending_cursor_range: None,
            pending_table_cell: None,
            slash_menu_block: None,
            zoom: 1.0,
            show_link_popup: false,
            link_label: String::new(),
            link_url: "https://".to_string(),
            show_image_popup: false,
            image_alt: String::new(),
            image_src: String::new(),
            mermaid_edit_blocks: BTreeSet::new(),
            table_col_widths: HashMap::new(),
            last_undo_push: None,
            image_cache: HashMap::new(),
        }
    }
}

impl WysiwygState {
    /// Ensure `self.blocks` matches `doc.text` whenever the document changes externally.
    pub fn sync_from_doc(&mut self, doc: &Document) {
        if self.doc_id != doc.id || self.doc_revision != doc.edit_revision {
            let doc_changed = self.doc_id != doc.id;
            self.blocks = parse_markdown_blocks(&doc.text);
            self.doc_id = doc.id;
            self.doc_revision = doc.edit_revision;
            if let Some(idx) = self.active_block {
                if idx >= self.blocks.len() {
                    self.active_block = Some(self.blocks.len().saturating_sub(1));
                }
            }
            self.multi_sel = None;
            self.drag_anchor = None;
            self.focused_drag_origin = None;
            self.slash_menu_block = None;
            self.mermaid_edit_blocks.clear();
            if doc_changed {
                self.table_col_widths.clear();
            }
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
        // Multi-block selection: toggle inline formatting across every selected text block
        if let Some(ms) = self.multi_sel {
            if !ms.is_empty() {
                let (sb, eb) = ms.block_range();
                let mut changed = false;
                for idx in sb..=eb.min(self.blocks.len().saturating_sub(1)) {
                    if let Some(text) = self.blocks[idx].text_mut() {
                        let len = text.chars().count();
                        if let Some((lo, hi)) = ms.char_range_in_block(idx, len) {
                            if lo < hi {
                                toggle_inline_wrap(text, Some((lo, hi)), marker, placeholder);
                                changed = true;
                            }
                        }
                    }
                }
                if changed {
                    // Refresh head char index to stay in bounds
                    let last_b = eb.min(self.blocks.len().saturating_sub(1));
                    let last_len = self.blocks[last_b]
                        .text_ref()
                        .map(|s| s.chars().count())
                        .unwrap_or(1);
                    self.multi_sel = Some(MultiBlockSelection {
                        anchor: (sb, 0),
                        head: (last_b, last_len),
                    });
                }
                return changed;
            }
        }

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

    fn convert_block_at(&mut self, idx: usize, target: BlockConvertTarget) -> bool {
        if idx >= self.blocks.len() {
            return false;
        }
        let cur_text = self.blocks[idx].text_ref().unwrap_or("").to_string();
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
            BlockConvertTarget::Image => return false,
            BlockConvertTarget::Divider => WysiwygBlock::Divider,
        };
        self.blocks[idx] = new_block;
        true
    }

    fn convert_selected_or_active(&mut self, target: BlockConvertTarget) -> bool {
        if matches!(target, BlockConvertTarget::Image) {
            self.show_image_popup = true;
            self.show_link_popup = false;
            return false;
        }
        // Multi-block conversion (e.g. turning 5 selected paragraphs into bullet/task/numbered list!)
        if let Some(ms) = self.multi_sel {
            if !ms.is_empty() {
                let (sb, eb) = ms.block_range();
                let mut changed = false;
                for idx in sb..=eb.min(self.blocks.len().saturating_sub(1)) {
                    if self.blocks[idx].text_ref().is_some() && self.convert_block_at(idx, target) {
                        changed = true;
                    }
                }
                return changed;
            }
        }
        let idx = self.active_block.unwrap_or(0);
        if self.convert_block_at(idx, target) {
            self.active_block = Some(idx);
            self.pending_focus_block = Some(idx);
            let len = self.blocks[idx]
                .text_ref()
                .map(|s| s.chars().count())
                .unwrap_or(0);
            self.pending_cursor_range = Some((len, len));
            return true;
        }
        false
    }

    fn insert_block_after(&mut self, after_idx: usize, block: WysiwygBlock) -> usize {
        let insert_at = (after_idx + 1).min(self.blocks.len());
        self.blocks.insert(insert_at, block);
        self.multi_sel = None;
        self.active_block = Some(insert_at);
        self.pending_focus_block = Some(insert_at);
        self.pending_cursor_range = Some((0, 0));
        insert_at
    }

    fn find_prev_editable(&self, from_idx: usize) -> Option<usize> {
        (0..from_idx).rev().find(|&i| {
            self.blocks[i].text_ref().is_some()
                || matches!(self.blocks[i], WysiwygBlock::Table { .. })
        })
    }

    fn find_next_editable(&self, from_idx: usize) -> Option<usize> {
        ((from_idx + 1)..self.blocks.len()).find(|&i| {
            self.blocks[i].text_ref().is_some()
                || matches!(self.blocks[i], WysiwygBlock::Table { .. })
        })
    }

    fn block_end_char(&self, idx: usize) -> usize {
        self.blocks
            .get(idx)
            .and_then(|b| b.text_ref())
            .map(|s| s.chars().count())
            .unwrap_or(1)
    }

    fn select_all_blocks(&mut self) {
        if self.blocks.is_empty() {
            return;
        }
        let last = self.blocks.len() - 1;
        let last_len = self.block_end_char(last);
        self.multi_sel = Some(MultiBlockSelection {
            anchor: (0, 0),
            head: (last, last_len),
        });
        self.active_block = None;
        self.slash_menu_block = None;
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
    Image,
    Divider,
}

enum BlockCommand {
    Focus(usize, Option<(usize, usize)>),
    MoveFocusPrev {
        from_idx: usize,
        preferred_col: Option<usize>,
    },
    MoveFocusNext {
        from_idx: usize,
        preferred_col: Option<usize>,
    },
    ExtendMultiSelPrev {
        from_idx: usize,
        anchor_char: usize,
        preferred_col: usize,
    },
    ExtendMultiSelNext {
        from_idx: usize,
        anchor_char: usize,
        preferred_col: usize,
    },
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

/// Render the Confluence-style Block WYSIWYG editor pane with cross-block multi-line selection.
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
        copied_rich: false,
    };

    let bg = theme.editor_bg.to_color32();
    let fg = theme.editor_fg.to_color32();
    let accent = theme.tab_accent.to_color32();
    let border = theme.border_color.to_color32();
    let muted = theme.text_muted.to_color32();
    let toolbar_bg = theme.tab_bar_bg.to_color32();
    let sel_fill = theme.selection_bg.to_color32();
    let read_only = doc.read_only;
    let doc_dir: Option<PathBuf> = doc
        .path
        .as_ref()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));

    let mut dirty_typing = false;
    let mut dirty_structural = false;

    // ---- 0. Document-Level Keyboard Handling (Multi-Block Selection & Inline Shortcuts) ----
    let popup_open = state.show_link_popup || state.show_image_popup;
    if !popup_open {
        // Cmd+A -> Select all blocks across the entire document (unless inside a CodeBlock with partial selection)
        let mut do_select_all = false;
        ui.ctx().input_mut(|i| {
            if i.modifiers.command && !i.modifiers.shift && i.key_pressed(Key::A) {
                let in_code_block = state
                    .active_block
                    .and_then(|idx| state.blocks.get(idx))
                    .map(|b| matches!(b, WysiwygBlock::CodeBlock { .. }))
                    .unwrap_or(false);
                if !in_code_block || state.multi_sel.is_some() {
                    i.consume_key(Modifiers::COMMAND, Key::A);
                    do_select_all = true;
                }
            }
        });
        if do_select_all {
            state.select_all_blocks();
        }

        // Inline formatting shortcuts (Cmd+I, Shift+Cmd+X, Cmd+K; Cmd+B handled via app.rs)
        if !read_only && (state.active_block.is_some() || state.multi_sel.is_some()) {
            let mut fmt_req: Option<(&str, &str)> = None;
            let mut open_link = false;
            ui.ctx().input_mut(|i| {
                let cmd = i.modifiers.command;
                let shift = i.modifiers.shift;
                if cmd && !shift && i.consume_key(Modifiers::COMMAND, Key::I) {
                    fmt_req = Some(("*", "italic"));
                } else if cmd
                    && shift
                    && i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::X)
                {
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
                state.show_image_popup = false;
            }
        }

        // Single-block selection Cmd+C -> copy as RTF + HTML + Plain Text!
        if state.multi_sel.is_none() {
            if let (Some(b_idx), Some((s0, s1))) = (state.active_block, state.active_selection) {
                if s0 != s1 && b_idx < state.blocks.len() {
                    let mut single_copy = false;
                    ui.ctx().input_mut(|i| {
                        let mut remove_idx = Vec::new();
                        for (ei, ev) in i.events.iter().enumerate() {
                            if matches!(ev, egui::Event::Copy) {
                                single_copy = true;
                                remove_idx.push(ei);
                            }
                        }
                        for ei in remove_idx.into_iter().rev() {
                            i.events.remove(ei);
                        }
                        if !single_copy && i.consume_key(Modifiers::COMMAND, Key::C) {
                            single_copy = true;
                        }
                    });
                    if single_copy {
                        let md = extract_multi_selection_markdown(
                            &state.blocks,
                            MultiBlockSelection {
                                anchor: (b_idx, s0),
                                head: (b_idx, s1),
                            },
                        );
                        copy_markdown_rich(&md);
                        action.copied_rich = true;
                    }
                }
            }
        }

        // Multi-block selection keyboard actions: Copy, Cut, Paste, Delete/Backspace, Shift+Arrows, Arrows, Escape, Typing
        if let Some(ms) = state.multi_sel {
            if !ms.is_empty() {
                let mut do_copy = false;
                let mut do_cut = false;
                let mut do_delete = false;
                let mut replace_text: Option<String> = None;
                let mut shift_dir: Option<i8> = None; // -1 up, +1 down, -2 left, +2 right
                let mut collapse_dir: Option<i8> = None; // -1 start, +1 end
                let mut clear_sel = false;

                ui.ctx().input_mut(|i| {
                    let mut consumed_indices: Vec<usize> = Vec::new();
                    for (ev_i, ev) in i.events.iter().enumerate() {
                        match ev {
                            egui::Event::Copy => {
                                do_copy = true;
                                consumed_indices.push(ev_i);
                            }
                            egui::Event::Cut if !read_only => {
                                do_cut = true;
                                consumed_indices.push(ev_i);
                            }
                            egui::Event::Paste(s) if !read_only => {
                                replace_text = Some(s.clone());
                                consumed_indices.push(ev_i);
                            }
                            egui::Event::Text(s) if !read_only && !s.is_empty() => {
                                replace_text = Some(s.clone());
                                consumed_indices.push(ev_i);
                            }
                            egui::Event::Ime(egui::ImeEvent::Commit(s))
                                if !read_only && !s.is_empty() =>
                            {
                                replace_text = Some(s.clone());
                                consumed_indices.push(ev_i);
                            }
                            _ => {}
                        }
                    }
                    for ev_i in consumed_indices.into_iter().rev() {
                        i.events.remove(ev_i);
                    }

                    if !do_copy && i.consume_key(Modifiers::COMMAND, Key::C) {
                        do_copy = true;
                    }
                    if !do_cut && !read_only && i.consume_key(Modifiers::COMMAND, Key::X) {
                        do_cut = true;
                    }
                    if !read_only
                        && (i.consume_key(Modifiers::NONE, Key::Backspace)
                            || i.consume_key(Modifiers::NONE, Key::Delete))
                    {
                        do_delete = true;
                    } else if i.consume_key(Modifiers::SHIFT, Key::ArrowUp) {
                        shift_dir = Some(-1);
                    } else if i.consume_key(Modifiers::SHIFT, Key::ArrowDown) {
                        shift_dir = Some(1);
                    } else if i.consume_key(Modifiers::SHIFT, Key::ArrowLeft) {
                        shift_dir = Some(-2);
                    } else if i.consume_key(Modifiers::SHIFT, Key::ArrowRight) {
                        shift_dir = Some(2);
                    } else if i.consume_key(Modifiers::NONE, Key::ArrowUp)
                        || i.consume_key(Modifiers::NONE, Key::ArrowLeft)
                    {
                        collapse_dir = Some(-1);
                    } else if i.consume_key(Modifiers::NONE, Key::ArrowDown)
                        || i.consume_key(Modifiers::NONE, Key::ArrowRight)
                    {
                        collapse_dir = Some(1);
                    } else if i.consume_key(Modifiers::NONE, Key::Escape) {
                        clear_sel = true;
                    }
                });

                if do_copy {
                    let md = extract_multi_selection_markdown(&state.blocks, ms);
                    copy_markdown_rich(&md);
                    action.copied_rich = true;
                }
                if do_cut {
                    let md = extract_multi_selection_markdown(&state.blocks, ms);
                    copy_markdown_rich(&md);
                    action.copied_rich = true;
                    let (cb, cc) = delete_multi_selection(&mut state.blocks, ms);
                    state.multi_sel = None;
                    state.active_block = Some(cb);
                    state.pending_focus_block = Some(cb);
                    state.pending_cursor_range = Some((cc, cc));
                    dirty_structural = true;
                } else if let Some(rep) = replace_text {
                    let (cb, cc) = replace_multi_selection_with_text(&mut state.blocks, ms, &rep);
                    state.multi_sel = None;
                    state.active_block = Some(cb);
                    state.pending_focus_block = Some(cb);
                    state.pending_cursor_range = Some((cc, cc));
                    dirty_structural = true;
                } else if do_delete {
                    let (cb, cc) = delete_multi_selection(&mut state.blocks, ms);
                    state.multi_sel = None;
                    state.active_block = Some(cb);
                    state.pending_focus_block = Some(cb);
                    state.pending_cursor_range = Some((cc, cc));
                    dirty_structural = true;
                } else if let Some(dir) = shift_dir {
                    let (hb, hc) = ms.head;
                    let new_head = match dir {
                        -1 => {
                            if hb > 0 {
                                let nb = hb - 1;
                                (nb, hc.min(state.block_end_char(nb)))
                            } else {
                                (0, 0)
                            }
                        }
                        1 => {
                            if hb + 1 < state.blocks.len() {
                                let nb = hb + 1;
                                (nb, hc.min(state.block_end_char(nb)))
                            } else {
                                (hb, state.block_end_char(hb))
                            }
                        }
                        -2 => {
                            if hc > 0 {
                                (hb, hc - 1)
                            } else if hb > 0 {
                                let nb = hb - 1;
                                (nb, state.block_end_char(nb))
                            } else {
                                (0, 0)
                            }
                        }
                        2 => {
                            let end = state.block_end_char(hb);
                            if hc < end {
                                (hb, hc + 1)
                            } else if hb + 1 < state.blocks.len() {
                                (hb + 1, 0)
                            } else {
                                (hb, end)
                            }
                        }
                        _ => (hb, hc),
                    };
                    state.multi_sel = Some(MultiBlockSelection {
                        anchor: ms.anchor,
                        head: new_head,
                    });
                } else if let Some(dir) = collapse_dir {
                    let ((sb, sc), (eb, ec)) = ms.ordered();
                    let (tb, tc) = if dir < 0 { (sb, sc) } else { (eb, ec) };
                    state.multi_sel = None;
                    state.active_block = Some(tb);
                    state.pending_focus_block = Some(tb);
                    state.pending_cursor_range = Some((tc, tc));
                } else if clear_sel {
                    state.multi_sel = None;
                }
            }
        }
    }

    // ---- 1a. Header Bar (matching Markdown Preview style so top-right buttons stay crisp & visible) ----
    Frame::none()
        .fill(theme.tab_bar_bg.to_color32())
        .inner_margin(Margin::symmetric(10.0, 5.0))
        .stroke(Stroke::new(0.5_f32, border))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tx(lang, "WYSIWYG Editor"))
                        .strong()
                        .size(12.2)
                        .color(accent),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.spacing_mut().button_padding = vec2(7.0, 2.5);
                    if ui
                        .small_button(tx(lang, "Source"))
                        .on_hover_text(tx(lang, "Switch to Markdown Source"))
                        .clicked()
                    {
                        action.switch_to_source = true;
                    }
                    ui.add_space(4.0);
                    if ui
                        .small_button("HTML")
                        .on_hover_text(tx(lang, "Export Preview as HTML"))
                        .clicked()
                    {
                        action.export_html = true;
                    }
                    ui.add_space(4.0);
                    if ui
                        .small_button("Copy RTF")
                        .on_hover_text(tx(lang, "Copy as Rich Text (RTF) for Word / Pages"))
                        .clicked()
                    {
                        let md = if let Some(ms) = state.multi_sel {
                            if !ms.is_empty() {
                                extract_multi_selection_markdown(&state.blocks, ms)
                            } else {
                                serialize_markdown_blocks(&state.blocks)
                            }
                        } else if let (Some(b_idx), Some((s0, s1))) =
                            (state.active_block, state.active_selection)
                        {
                            if s0 != s1 && b_idx < state.blocks.len() {
                                extract_multi_selection_markdown(
                                    &state.blocks,
                                    MultiBlockSelection {
                                        anchor: (b_idx, s0),
                                        head: (b_idx, s1),
                                    },
                                )
                            } else {
                                serialize_markdown_blocks(&state.blocks)
                            }
                        } else {
                            serialize_markdown_blocks(&state.blocks)
                        };
                        copy_markdown_rich(&md);
                        action.copied_rich = true;
                    }
                    ui.add_space(4.0);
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

    // ---- 1b. Confluence-style Rich Formatting Toolbar ----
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
                    .or_else(|| state.multi_sel.map(|m| m.block_range().0))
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
                            (
                                "⚠ Warning panel",
                                BlockConvertTarget::Callout(CalloutKind::Warning),
                            ),
                            ("✎ Note panel", BlockConvertTarget::Callout(CalloutKind::Note)),
                        ];
                        for (label, target) in styles {
                            if ui
                                .selectable_label(active_label == label, label)
                                .clicked()
                                && !read_only
                            {
                                if state.convert_selected_or_active(target) {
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
                    if state.show_link_popup {
                        state.show_image_popup = false;
                    }
                }

                toolbar_vsep(ui, border);

                // Lists & Task toggles (work on single block OR multi-block selection!)
                let cur_block = state
                    .active_block
                    .or_else(|| state.multi_sel.map(|m| m.block_range().0))
                    .and_then(|i| state.blocks.get(i));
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
                    if state.convert_selected_or_active(target) {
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
                    if state.convert_selected_or_active(target) {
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
                    if state.convert_selected_or_active(target) {
                        dirty_structural = true;
                    }
                }

                toolbar_vsep(ui, border);

                // Insert Confluence elements
                let anchor_idx = state
                    .active_block
                    .or_else(|| state.multi_sel.map(|m| m.block_range().1))
                    .unwrap_or_else(|| state.blocks.len().saturating_sub(1));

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
                ui.menu_button(RichText::new("+ Panel ▾").size(11.8).color(fg), |ui| {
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
                            .layouter(&mut layout_hangul_singleline)
                            .desired_width(140.0)
                            .hint_text("Link text"),
                    );
                    ui.label(RichText::new("URL:").size(11.5).color(muted));
                    let url_resp = ui.add(
                        TextEdit::singleline(&mut state.link_url)
                            .layouter(&mut layout_hangul_singleline)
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
                                let sel =
                                    insert_markdown_link(text, state.active_selection, lbl, url);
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
                            .layouter(&mut layout_hangul_singleline)
                            .desired_width(240.0)
                            .hint_text("/path/to/image.png or https://..."),
                    );
                    ui.label(RichText::new("Alt:").size(11.5).color(muted));
                    ui.add(
                        TextEdit::singleline(&mut state.image_alt)
                            .layouter(&mut layout_hangul_singleline)
                            .desired_width(130.0)
                            .hint_text("Caption"),
                    );
                    let submit = ui.button("Insert").clicked()
                        || (src_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
                    if submit && !state.image_src.trim().is_empty() {
                        let anchor = state
                            .active_block
                            .unwrap_or_else(|| state.blocks.len().saturating_sub(1));
                        let img_block = WysiwygBlock::Image {
                            alt: state.image_alt.trim().to_string(),
                            src: state.image_src.trim().to_string(),
                        };
                        let img_idx = state.insert_block_after(anchor, img_block);
                        if img_idx + 1 == state.blocks.len() {
                            state.blocks.push(WysiwygBlock::empty_paragraph());
                        }
                        state.active_block = Some(img_idx);
                        state.pending_focus_block = None;
                        state.show_image_popup = false;
                        state.image_src.clear();
                        state.image_alt.clear();
                        dirty_structural = true;
                    }
                    if ui.small_button("×").clicked() {
                        state.show_image_popup = false;
                    }
                });
            });
    }

    // ---- 2. Left-aligned True Confluence Block WYSIWYG Canvas ----
    let mut commands: Vec<BlockCommand> = Vec::new();
    let mut hitboxes: Vec<BlockHitBox> = Vec::with_capacity(state.blocks.len());
    let base_sz = 14.5 * state.zoom;
    let is_dark = theme.is_dark;
    let mut canvas_rect = Rect::NOTHING;

    Frame::none()
        .fill(bg)
        .inner_margin(Margin::symmetric(0.0, 0.0))
        .show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            canvas_rect = ui.max_rect();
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
                                let is_active =
                                    state.active_block == Some(idx) && state.multi_sel.is_none();
                                let want_focus = state.pending_focus_block == Some(idx);

                                let block_id = Id::new(("wysiwyg_block_row", doc.id, idx));
                                let gutter_w = 52.0;
                                let content_w = (page_w - gutter_w - 6.0).max(200.0);

                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;

                                    // Left hover/active gutter (+, ↑, ↓, ×)
                                    let (gutter_rect, _) = ui.allocate_exact_size(
                                        vec2(gutter_w, 24.0 * state.zoom),
                                        Sense::hover(),
                                    );
                                    let row_hovered = ui.rect_contains_pointer(
                                        Rect::from_min_size(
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
                                                    ui.spacing_mut().button_padding =
                                                        vec2(2.5, 1.0);
                                                    let plus_resp = ui
                                                        .small_button(
                                                            RichText::new("+")
                                                                .size(11.0)
                                                                .color(muted),
                                                        )
                                                        .on_hover_text(
                                                            "Add block below (right-click for menu)",
                                                        );
                                                    if plus_resp.clicked() {
                                                        commands.push(BlockCommand::InsertAfter(
                                                            idx,
                                                            WysiwygBlock::empty_paragraph(),
                                                        ));
                                                    }
                                                    plus_resp.context_menu(|ui| {
                                                        if ui.button("Duplicate block").clicked() {
                                                            commands.push(BlockCommand::Duplicate(
                                                                idx,
                                                            ));
                                                            ui.close_menu();
                                                        }
                                                        if ui
                                                            .button("Insert paragraph below")
                                                            .clicked()
                                                        {
                                                            commands.push(
                                                                BlockCommand::InsertAfter(
                                                                    idx,
                                                                    WysiwygBlock::empty_paragraph(),
                                                                ),
                                                            );
                                                            ui.close_menu();
                                                        }
                                                        ui.separator();
                                                        if ui.button("Delete block").clicked() {
                                                            commands
                                                                .push(BlockCommand::Delete(idx));
                                                            ui.close_menu();
                                                        }
                                                    });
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
                                                            RichText::new("×")
                                                                .size(11.0)
                                                                .color(muted),
                                                        )
                                                        .on_hover_text("Delete block")
                                                        .clicked()
                                                    {
                                                        commands.push(BlockCommand::Delete(idx));
                                                    }
                                                });
                                            },
                                        );
                                    }

                                    // Main block content column
                                    let content_out = ui.vertical(|ui| {
                                        ui.set_width(content_w);
                                        let galley_info = render_single_block(
                                            ui,
                                            block_id,
                                            idx,
                                            state,
                                            is_active,
                                            want_focus,
                                            read_only,
                                            base_sz,
                                            is_dark,
                                            theme,
                                            syntax,
                                            syn_theme,
                                            sel_fill,
                                            doc_dir.as_deref(),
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
                                        galley_info
                                    });

                                    let block_rect = content_out.response.rect;
                                    let galley_info = content_out.inner;

                                    // Paint cross-block multi-line selection highlight over this block!
                                    if let Some(ms) = state.multi_sel {
                                        if !ms.is_empty() {
                                            let block_src = state.blocks[idx].text_ref();
                                            let char_len = block_src
                                                .map(|s| s.chars().count())
                                                .unwrap_or(1);
                                            if let Some((lo_s, hi_s)) =
                                                ms.char_range_in_block(idx, char_len)
                                            {
                                                if lo_s < hi_s {
                                                    let hl_color = Color32::from_rgba_unmultiplied(
                                                        sel_fill.r(),
                                                        sel_fill.g(),
                                                        sel_fill.b(),
                                                        115,
                                                    );
                                                    if let (Some((g_pos, ref g, is_pure_vis)), Some(src_t)) =
                                                        (&galley_info, block_src)
                                                    {
                                                        let (v_lo, v_hi) = if *is_pure_vis {
                                                            (
                                                                source_to_visual_char_idx(src_t, lo_s),
                                                                source_to_visual_char_idx(src_t, hi_s),
                                                            )
                                                        } else {
                                                            (lo_s, hi_s)
                                                        };
                                                        paint_galley_selection_range(
                                                            ui.painter(),
                                                            *g_pos,
                                                            g,
                                                            v_lo,
                                                            v_hi,
                                                            hl_color,
                                                        );
                                                    } else {
                                                        // Highlight non-text blocks (Table, Image, Divider, Mermaid)
                                                        ui.painter().rect_filled(
                                                            block_rect.expand(2.0),
                                                            Rounding::same(5.0),
                                                            Color32::from_rgba_unmultiplied(
                                                                accent.r(),
                                                                accent.g(),
                                                                accent.b(),
                                                                52,
                                                            ),
                                                        );
                                                    }
                                                }
                                            }
                                        }
                                    }

                                    hitboxes.push(BlockHitBox {
                                        idx,
                                        rect: block_rect,
                                        galley: galley_info,
                                    });
                                });
                            }

                            // Clickable empty area at bottom of page (like Confluence / Notion)
                            ui.add_space(12.0);
                            let (tail_rect, tail_resp) =
                                ui.allocate_exact_size(vec2(page_w, 180.0), Sense::click());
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
                                state.multi_sel = None;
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

    // ---- 3. Cross-Block Mouse Drag Selection Engine ----
    let (primary_pressed, primary_down, primary_released, pointer_pos) = ui.ctx().input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.pointer.primary_released(),
            i.pointer.interact_pos(),
        )
    });

    if let Some(pos) = pointer_pos {
        let in_canvas = canvas_rect.contains(pos);
        let pointer_on_canvas = in_canvas
            && ui.ctx().layer_id_at(pos) == Some(ui.layer_id())
            && !ui.ctx().memory(|m| m.any_popup_open());

        if primary_pressed && pointer_on_canvas {
            if let Some((hb_idx, char_idx, hb_rect)) = hit_test_block_char(&hitboxes, &state.blocks, pos) {
                // Only handle clicks inside the block's content area (not left gutter buttons or table/image controls)
                let clicked_inside_content = pos.x >= hb_rect.left() - 4.0;
                let is_table = matches!(state.blocks[hb_idx], WysiwygBlock::Table { .. });
                let is_image = matches!(state.blocks[hb_idx], WysiwygBlock::Image { .. });

                if clicked_inside_content && !is_table && !is_image {
                    if state.active_block == Some(hb_idx) && state.multi_sel.is_none() {
                        // Started dragging inside an already-focused TextEdit: track origin so we can
                        // smoothly promote to cross-block selection if pointer leaves this block!
                        state.focused_drag_origin = Some((hb_idx, char_idx, hb_rect));
                        state.drag_anchor = None;
                    } else {
                        // Clicked on an unfocused rich block (or clearing an existing multi_sel):
                        // start tracking drag immediately from exact clicked character!
                        state.drag_anchor = Some((hb_idx, char_idx));
                        state.focused_drag_origin = None;
                        state.multi_sel = None;
                    }
                } else {
                    state.drag_anchor = None;
                    state.focused_drag_origin = None;
                    state.multi_sel = None;
                }
            }
        } else if primary_down {
            if let Some((b0, c0)) = state.drag_anchor {
                if let Some((b_cur, c_cur, _)) = hit_test_block_char(&hitboxes, &state.blocks, pos) {
                    if (b_cur, c_cur) != (b0, c0) {
                        state.multi_sel = Some(MultiBlockSelection {
                            anchor: (b0, c0),
                            head: (b_cur, c_cur),
                        });
                        if b_cur != b0 {
                            state.active_block = None;
                            ui.ctx().memory_mut(|m| {
                                if let Some(fid) = m.focused() {
                                    m.surrender_focus(fid);
                                }
                            });
                        }
                    }
                }
            } else if let Some((b0, c0, b0_rect)) = state.focused_drag_origin {
                // Promote drag out of a focused single-block TextEdit into cross-block MultiBlockSelection!
                if pos.y < b0_rect.top() - 2.0 || pos.y > b0_rect.bottom() + 2.0 {
                    if let Some((b_cur, c_cur, _)) =
                        hit_test_block_char(&hitboxes, &state.blocks, pos)
                    {
                        if b_cur != b0 {
                            state.multi_sel = Some(MultiBlockSelection {
                                anchor: (b0, c0),
                                head: (b_cur, c_cur),
                            });
                            state.drag_anchor = Some((b0, c0));
                            state.focused_drag_origin = None;
                            state.active_block = None;
                            ui.ctx().memory_mut(|m| {
                                if let Some(fid) = m.focused() {
                                    m.surrender_focus(fid);
                                }
                            });
                        }
                    }
                }
            }
        }
    }

    if primary_released {
        if let Some((b0, c0)) = state.drag_anchor.take() {
            if let Some(ms) = state.multi_sel {
                if ms.is_empty() {
                    state.multi_sel = None;
                    if state.blocks.get(b0).and_then(|b| b.text_ref()).is_some() {
                        commands.push(BlockCommand::Focus(b0, Some((c0, c0))));
                    } else {
                        state.active_block = Some(b0);
                    }
                } else if ms.is_single_block() {
                    // Single-block drag started on an unfocused rich block:
                    // hand off the EXACT selection range to that block's TextEdit so it stays selected!
                    state.multi_sel = None;
                    if state.blocks.get(b0).and_then(|b| b.text_ref()).is_some() {
                        commands.push(BlockCommand::Focus(b0, Some((ms.anchor.1, ms.head.1))));
                    }
                } else {
                    // Cross-block multi-line selection: keep `state.multi_sel` persistent!
                    state.active_block = None;
                }
            } else {
                // Plain click (no drag) on unfocused rich block: focus at exact clicked character!
                if state.blocks.get(b0).and_then(|b| b.text_ref()).is_some() {
                    commands.push(BlockCommand::Focus(b0, Some((c0, c0))));
                } else {
                    state.active_block = Some(b0);
                }
            }
        }
        state.focused_drag_origin = None;
    }

    // ---- 4. Execute Deferred Structural & Navigation Commands ----
    for cmd in commands {
        match cmd {
            BlockCommand::Focus(idx, sel) => {
                state.multi_sel = None;
                state.active_block = Some(idx);
                state.pending_focus_block = Some(idx);
                if let Some(r) = sel {
                    state.pending_cursor_range = Some(r);
                    state.active_selection = Some(r);
                }
            }
            BlockCommand::MoveFocusPrev {
                from_idx,
                preferred_col,
            } => {
                if let Some(prev) = state.find_prev_editable(from_idx) {
                    state.multi_sel = None;
                    state.active_block = Some(prev);
                    state.slash_menu_block = None;
                    if let WysiwygBlock::Table { rows, headers, .. } = &state.blocks[prev] {
                        let last_row = rows.len(); // 0=header, 1..=rows.len()=body
                        let col = if preferred_col.is_none() {
                            headers.len().saturating_sub(1)
                        } else {
                            0
                        };
                        let end_c = if last_row == 0 {
                            headers.get(col).map(|s| s.chars().count()).unwrap_or(0)
                        } else {
                            rows.get(last_row - 1)
                                .and_then(|r| r.get(col))
                                .map(|s| s.chars().count())
                                .unwrap_or(0)
                        };
                        state.pending_table_cell = Some((prev, last_row, col, end_c));
                        state.pending_focus_block = None;
                    } else {
                        let target_text = state.blocks[prev].text_ref().unwrap_or("");
                        let target_c = match preferred_col {
                            Some(col) => last_line_col_char_idx(target_text, col),
                            None => target_text.chars().count(),
                        };
                        state.pending_focus_block = Some(prev);
                        state.pending_cursor_range = Some((target_c, target_c));
                    }
                }
            }
            BlockCommand::MoveFocusNext {
                from_idx,
                preferred_col,
            } => {
                if let Some(next) = state.find_next_editable(from_idx) {
                    state.multi_sel = None;
                    state.active_block = Some(next);
                    state.slash_menu_block = None;
                    if matches!(state.blocks[next], WysiwygBlock::Table { .. }) {
                        state.pending_table_cell = Some((next, 0, 0, 0));
                        state.pending_focus_block = None;
                    } else {
                        let target_text = state.blocks[next].text_ref().unwrap_or("");
                        let target_c = match preferred_col {
                            Some(col) => first_line_col_char_idx(target_text, col),
                            None => 0,
                        };
                        state.pending_focus_block = Some(next);
                        state.pending_cursor_range = Some((target_c, target_c));
                    }
                }
            }
            BlockCommand::ExtendMultiSelPrev {
                from_idx,
                anchor_char,
                preferred_col,
            } => {
                if from_idx > 0 {
                    let prev = from_idx - 1;
                    let target_c = state.blocks[prev]
                        .text_ref()
                        .map(|t| last_line_col_char_idx(t, preferred_col))
                        .unwrap_or(0);
                    state.multi_sel = Some(MultiBlockSelection {
                        anchor: (from_idx, anchor_char),
                        head: (prev, target_c),
                    });
                    state.active_block = None;
                    ui.ctx().memory_mut(|m| {
                        if let Some(fid) = m.focused() {
                            m.surrender_focus(fid);
                        }
                    });
                }
            }
            BlockCommand::ExtendMultiSelNext {
                from_idx,
                anchor_char,
                preferred_col,
            } => {
                if from_idx + 1 < state.blocks.len() {
                    let next = from_idx + 1;
                    let target_c = state.blocks[next]
                        .text_ref()
                        .map(|t| first_line_col_char_idx(t, preferred_col))
                        .unwrap_or(1);
                    state.multi_sel = Some(MultiBlockSelection {
                        anchor: (from_idx, anchor_char),
                        head: (next, target_c),
                    });
                    state.active_block = None;
                    ui.ctx().memory_mut(|m| {
                        if let Some(fid) = m.focused() {
                            m.surrender_focus(fid);
                        }
                    });
                }
            }
            BlockCommand::InsertAfter(idx, block) => {
                state.insert_block_after(idx, block);
                dirty_structural = true;
            }
            BlockCommand::SplitBlock { idx, cursor_char } => {
                if idx < state.blocks.len() {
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
                        WysiwygBlock::Paragraph { text } if idx > 0 => {
                            // Merge paragraph into previous text block (or delete if empty)
                            let suffix = text.clone();
                            if let Some(prev_t) = state.blocks[idx - 1].text_mut() {
                                let join_c = prev_t.chars().count();
                                prev_t.push_str(&suffix);
                                state.blocks.remove(idx);
                                state.active_block = Some(idx - 1);
                                state.pending_focus_block = Some(idx - 1);
                                state.pending_cursor_range = Some((join_c, join_c));
                                dirty_structural = true;
                            } else if suffix.is_empty() {
                                state.blocks.remove(idx);
                                state.active_block = Some(idx - 1);
                                dirty_structural = true;
                            }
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
                    state.multi_sel = None;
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
                    state.multi_sel = None;
                    if state.convert_selected_or_active(target) {
                        dirty_structural = true;
                    }
                    state.slash_menu_block = None;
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

// ---- Individual Block Renderer (Pure WYSIWYG Unfocused + In-Place Rich Editor Focused) ----

#[allow(clippy::too_many_arguments)]
fn render_single_block(
    ui: &mut Ui,
    block_id: Id,
    idx: usize,
    state: &mut WysiwygState,
    is_active: bool,
    want_focus: bool,
    read_only: bool,
    base_sz: f32,
    is_dark: bool,
    theme: &NppTheme,
    syntax: &SyntaxEngine,
    syn_theme: &SynTheme,
    _sel_fill: Color32,
    doc_dir: Option<&Path>,
    dirty_typing: &mut bool,
    dirty_structural: &mut bool,
    commands: &mut Vec<BlockCommand>,
) -> Option<(Pos2, Arc<Galley>, bool)> {
    let fg = theme.editor_fg.to_color32();
    let accent = theme.tab_accent.to_color32();
    let border = theme.border_color.to_color32();
    let muted = theme.text_muted.to_color32();
    let zoom = state.zoom;

    // Image Block (rendered inline in-place!)
    if matches!(state.blocks[idx], WysiwygBlock::Image { .. }) {
        let (mut alt, mut src) = match &state.blocks[idx] {
            WysiwygBlock::Image { alt, src } => (alt.clone(), src.clone()),
            _ => unreachable!(),
        };
        let mut img_changed = false;
        let max_w = ui.available_width().min(760.0);
        let max_h = 460.0 * zoom;
        let card_bg = if is_dark {
            Color32::from_rgb(24, 26, 33)
        } else {
            Color32::from_rgb(246, 248, 252)
        };

        Frame::none()
            .fill(card_bg)
            .rounding(Rounding::same(6.0))
            .stroke(Stroke::new(
                if is_active { 1.4_f32 } else { 1.0_f32 },
                if is_active { accent } else { border },
            ))
            .inner_margin(Margin::symmetric(10.0, 10.0))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width().min(420.0));
                let cached = state.get_or_load_image(ui.ctx(), &src, doc_dir);
                match cached {
                    CachedImage::Loaded { texture, size } => {
                        let mut disp = *size * zoom;
                        if disp.x > max_w {
                            disp *= max_w / disp.x;
                        }
                        if disp.y > max_h {
                            disp *= max_h / disp.y;
                        }
                        let resp = ui.add(
                            egui::Image::new((texture.id(), disp))
                                .rounding(Rounding::same(4.0))
                                .sense(Sense::click()),
                        );
                        if resp.clicked() {
                            state.active_block = Some(idx);
                            state.multi_sel = None;
                        }
                    }
                    CachedImage::Failed(msg) => {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("🖼").size(18.0).color(accent));
                            ui.vertical(|ui| {
                                let caption = if alt.is_empty() { "Image" } else { &alt };
                                ui.label(
                                    RichText::new(normalize_display_text(caption))
                                        .strong()
                                        .size(13.0)
                                        .color(fg),
                                );
                                ui.label(
                                    RichText::new(normalize_display_text(&src))
                                        .size(11.5)
                                        .color(accent),
                                );
                                ui.label(
                                    RichText::new(normalize_display_text(&msg))
                                        .size(11.0)
                                        .color(muted),
                                );
                            });
                        });
                    }
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if !read_only {
                        let mut layouter = hangul_singleline_style(FontId::proportional(12.0 * zoom), muted);
                        let cap_resp = ui.add(
                            TextEdit::singleline(&mut alt)
                                .layouter(&mut layouter)
                                .frame(false)
                                .desired_width((max_w - 110.0).max(160.0))
                                .font(FontId::proportional(12.0 * zoom))
                                .text_color(muted)
                                .hint_text("Image caption / alt text..."),
                        );
                        if cap_resp.gained_focus() {
                            state.active_block = Some(idx);
                            state.multi_sel = None;
                        }
                        if cap_resp.changed() {
                            img_changed = true;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Change").clicked() {
                                if let Some(picked) = pick_image_file(doc_dir) {
                                    src = format_image_src(&picked, doc_dir);
                                    if alt.trim().is_empty() {
                                        if let Some(stem) =
                                            picked.file_stem().and_then(|s| s.to_str())
                                        {
                                            alt = stem.to_string();
                                        }
                                    }
                                    img_changed = true;
                                }
                            }
                        });
                    } else if !alt.is_empty() {
                        ui.label(
                            RichText::new(normalize_display_text(&alt))
                                .size(12.0 * zoom)
                                .color(muted),
                        );
                    }
                });
            });

        if img_changed {
            state.blocks[idx] = WysiwygBlock::Image { alt, src };
            *dirty_structural = true;
        }
        return None;
    }

    let block = &mut state.blocks[idx];
    let active_block = &mut state.active_block;
    let active_selection = &mut state.active_selection;
    let active_rcursor = &mut state.active_rcursor;
    let pending_focus_block = &mut state.pending_focus_block;
    let pending_cursor_range = &mut state.pending_cursor_range;
    let pending_table_cell = &mut state.pending_table_cell;
    let slash_menu_block = &mut state.slash_menu_block;
    let mermaid_edit_blocks = &mut state.mermaid_edit_blocks;
    let table_col_widths = &mut state.table_col_widths;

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

            let galley_info = if is_active && !read_only {
                let (changed, g) = render_focused_text_edit(
                    ui,
                    block_id,
                    idx,
                    text,
                    sz,
                    true,
                    false,
                    heading_color,
                    accent,
                    muted,
                    is_dark,
                    true,
                    false,
                    "Heading...",
                    want_focus,
                    active_block,
                    active_selection,
                    active_rcursor,
                    pending_focus_block,
                    pending_cursor_range,
                    commands,
                );
                if changed {
                    *dirty_typing = true;
                }
                g
            } else {
                render_pure_rich_block(ui, text, sz, true, false, heading_color, accent, is_dark)
            };

            if *level == 1 {
                let r = ui.available_rect_before_wrap();
                ui.painter().line_segment(
                    [pos2(r.left(), r.top() + 2.0), pos2(r.right(), r.top() + 2.0)],
                    Stroke::new(1.0_f32, border),
                );
                ui.add_space(4.0);
            }
            galley_info
        }

        WysiwygBlock::Paragraph { text } => {
            if is_active && !read_only {
                let (changed, g) = render_focused_text_edit(
                    ui,
                    block_id,
                    idx,
                    text,
                    base_sz,
                    false,
                    false,
                    fg,
                    accent,
                    muted,
                    is_dark,
                    true,
                    false,
                    "Type '/' for commands...",
                    want_focus,
                    active_block,
                    active_selection,
                    active_rcursor,
                    pending_focus_block,
                    pending_cursor_range,
                    commands,
                );
                if changed {
                    *dirty_typing = true;
                    if text.starts_with('/') && !text.contains(' ') && text.len() <= 20 {
                        *slash_menu_block = Some(idx);
                    } else if *slash_menu_block == Some(idx) {
                        *slash_menu_block = None;
                    }
                    if apply_markdown_input_rule(block) {
                        *slash_menu_block = None;
                        *dirty_structural = true;
                        let new_len = block.text_ref().map(|s| s.chars().count()).unwrap_or(0);
                        *pending_focus_block = Some(idx);
                        *pending_cursor_range = Some((new_len, new_len));
                    }
                }
                g
            } else {
                render_pure_rich_block(ui, text, base_sz, false, false, fg, accent, is_dark)
            }
        }

        WysiwygBlock::BulletItem { indent, text } => {
            let bullet = match *indent % 3 {
                0 => "•",
                1 => "◦",
                _ => "▪",
            };
            let mut g_out = None;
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
                    let (changed, g) = render_focused_text_edit(
                        ui,
                        block_id,
                        idx,
                        text,
                        base_sz,
                        false,
                        false,
                        fg,
                        accent,
                        muted,
                        is_dark,
                        true,
                        true,
                        "List item...",
                        want_focus,
                        active_block,
                        active_selection,
                        active_rcursor,
                        pending_focus_block,
                        pending_cursor_range,
                        commands,
                    );
                    if changed {
                        *dirty_typing = true;
                    }
                    g_out = g;
                } else {
                    g_out =
                        render_pure_rich_block(ui, text, base_sz, false, false, fg, accent, is_dark);
                }
            });
            g_out
        }

        WysiwygBlock::OrderedItem {
            indent,
            number,
            text,
        } => {
            let mut g_out = None;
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
                    let (changed, g) = render_focused_text_edit(
                        ui,
                        block_id,
                        idx,
                        text,
                        base_sz,
                        false,
                        false,
                        fg,
                        accent,
                        muted,
                        is_dark,
                        true,
                        true,
                        "Numbered item...",
                        want_focus,
                        active_block,
                        active_selection,
                        active_rcursor,
                        pending_focus_block,
                        pending_cursor_range,
                        commands,
                    );
                    if changed {
                        *dirty_typing = true;
                    }
                    g_out = g;
                } else {
                    g_out =
                        render_pure_rich_block(ui, text, base_sz, false, false, fg, accent, is_dark);
                }
            });
            g_out
        }

        WysiwygBlock::TaskItem {
            indent,
            checked,
            text,
        } => {
            let mut g_out = None;
            ui.horizontal_top(|ui| {
                ui.add_space((*indent as f32) * 20.0 * zoom + 2.0);
                let mut chk = *checked;
                if ui.checkbox(&mut chk, "").changed() && !read_only {
                    *checked = chk;
                    *dirty_structural = true;
                }
                let text_color = if *checked { muted } else { fg };
                if is_active && !read_only {
                    let (changed, g) = render_focused_text_edit(
                        ui,
                        block_id,
                        idx,
                        text,
                        base_sz,
                        false,
                        *checked,
                        text_color,
                        accent,
                        muted,
                        is_dark,
                        true,
                        true,
                        "Task item...",
                        want_focus,
                        active_block,
                        active_selection,
                        active_rcursor,
                        pending_focus_block,
                        pending_cursor_range,
                        commands,
                    );
                    if changed {
                        *dirty_typing = true;
                    }
                    g_out = g;
                } else {
                    g_out = render_pure_rich_block(
                        ui,
                        text,
                        base_sz,
                        false,
                        *checked,
                        text_color,
                        accent,
                        is_dark,
                    );
                }
            });
            g_out
        }

        WysiwygBlock::Blockquote { text } => {
            let fill = if is_dark {
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 18)
            } else {
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 14)
            };
            let mut g_out = None;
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
                        let (changed, g) = render_focused_text_edit(
                            ui,
                            block_id,
                            idx,
                            text,
                            base_sz,
                            false,
                            false,
                            muted,
                            accent,
                            muted,
                            is_dark,
                            false,
                            false,
                            "Quote...",
                            want_focus,
                            active_block,
                            active_selection,
                            active_rcursor,
                            pending_focus_block,
                            pending_cursor_range,
                            commands,
                        );
                        if changed {
                            *dirty_typing = true;
                        }
                        g_out = g;
                    } else {
                        g_out = render_pure_rich_block(
                            ui, text, base_sz, false, false, muted, accent, is_dark,
                        );
                    }
                });
            let r = frame_resp.response.rect;
            ui.painter().rect_filled(
                Rect::from_min_max(r.left_top(), pos2(r.left() + 3.5, r.bottom())),
                Rounding::same(2.0),
                accent,
            );
            g_out
        }

        WysiwygBlock::Callout { kind, title, text } => {
            let (tint, bar_col) = callout_colors(*kind, is_dark);
            let mut g_out = None;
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
                            let mut layouter = hangul_singleline_style(FontId::proportional(base_sz), bar_col);
                            let resp = ui.add(
                                TextEdit::singleline(title)
                                    .layouter(&mut layouter)
                                    .frame(false)
                                    .desired_width(220.0)
                                    .font(FontId::proportional(base_sz))
                                    .text_color(bar_col)
                                    .hint_text(kind.label()),
                            );
                            if resp.changed() {
                                *dirty_typing = true;
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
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
                                },
                            );
                        } else {
                            let hdr = if title.trim().is_empty() {
                                kind.label()
                            } else {
                                title.as_str()
                            };
                            ui.label(
                                RichText::new(normalize_display_text(hdr))
                                    .strong()
                                    .size(base_sz)
                                    .color(bar_col),
                            );
                        }
                    });
                    ui.add_space(4.0);
                    if is_active && !read_only {
                        let (changed, g) = render_focused_text_edit(
                            ui,
                            block_id,
                            idx,
                            text,
                            base_sz * 0.96,
                            false,
                            false,
                            fg,
                            accent,
                            muted,
                            is_dark,
                            false,
                            false,
                            "Panel content...",
                            want_focus,
                            active_block,
                            active_selection,
                            active_rcursor,
                            pending_focus_block,
                            pending_cursor_range,
                            commands,
                        );
                        if changed {
                            *dirty_typing = true;
                        }
                        g_out = g;
                    } else {
                        g_out = render_pure_rich_block(
                            ui,
                            text,
                            base_sz * 0.96,
                            false,
                            false,
                            fg,
                            accent,
                            is_dark,
                        );
                    }
                });
            let r = frame_resp.response.rect;
            ui.painter().rect_filled(
                Rect::from_min_max(r.left_top(), pos2(r.left() + 4.0, r.bottom())),
                Rounding::same(2.0),
                bar_col,
            );
            g_out
        }

        WysiwygBlock::CodeBlock { language, code } => {
            let is_mermaid = language.eq_ignore_ascii_case("mermaid");
            let editing_mermaid = mermaid_edit_blocks.contains(&idx);
            let card_bg = if is_dark {
                Color32::from_rgb(24, 26, 33)
            } else {
                Color32::from_rgb(245, 247, 250)
            };
            let mut g_out = None;

            Frame::none()
                .fill(card_bg)
                .rounding(Rounding::same(6.0))
                .stroke(Stroke::new(1.0_f32, border))
                .inner_margin(Margin::symmetric(10.0, 8.0))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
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
                        let code_sz = 12.5 * zoom;
                        let lang_for_hl = language.clone();
                        let mut layouter = |ui: &Ui, s: &str, _wrap_width: f32| {
                            let job = build_highlighted_code_job(
                                s,
                                &lang_for_hl,
                                syntax,
                                syn_theme,
                                code_sz,
                                fg,
                            );
                            layout_hangul(ui, job)
                        };
                        let (changed, g) = render_code_text_edit(
                            ui,
                            block_id,
                            idx,
                            code,
                            want_focus,
                            &mut layouter,
                            active_block,
                            active_selection,
                            active_rcursor,
                            pending_focus_block,
                            pending_cursor_range,
                            commands,
                        );
                        if changed {
                            *dirty_typing = true;
                        }
                        g_out = g;
                    } else {
                        let job = build_highlighted_code_job(
                            code,
                            language,
                            syntax,
                            syn_theme,
                            12.5 * zoom,
                            fg,
                        );
                        let galley = layout_hangul(ui, job);
                        let (r, _) = ui.allocate_exact_size(
                            vec2(ui.available_width().max(galley.size().x), galley.size().y.max(18.0)),
                            Sense::hover(),
                        );
                        ui.painter().galley(r.min, Arc::clone(&galley), fg);
                        g_out = Some((r.min, galley, false));
                    }
                });
            g_out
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
            let total_rows = 1 + rows.len(); // 0 = header, 1..=rows.len() = data rows
            let default_col_w = ((ui.available_width() - 12.0) / cols as f32).clamp(90.0, 260.0);
            let col_widths = table_col_widths
                .entry(idx)
                .or_insert_with(|| vec![default_col_w; cols]);
            if col_widths.len() < cols {
                col_widths.resize(cols, default_col_w);
            } else if col_widths.len() > cols {
                col_widths.truncate(cols);
            }
            let widths_snapshot: Vec<f32> = col_widths.clone();
            let mut next_cell_nav: Option<(usize, usize, Option<usize>)> = None; // (row_pos, col, cursor_opt: None=end)
            let mut append_row_for_nav: Option<usize> = None; // col to focus in newly appended row
            let mut resized_col: Option<(usize, f32)> = None;
            let mut reset_widths = false;

            ScrollArea::horizontal()
                .id_salt(("wysiwyg_tbl_hscroll", block_id))
                .show(ui, |ui| {
                    let mut col_right_xs: Vec<f32> = vec![0.0; cols];
                    let tbl_frame = Frame::none()
                        .rounding(Rounding::same(5.0))
                        .stroke(Stroke::new(1.0_f32, border))
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = Vec2::ZERO;

                            // Header row (row_pos = 0)
                            ui.horizontal(|ui| {
                                for c in 0..cols {
                                    let cw = widths_snapshot[c];
                                    let cell_id = Id::new((block_id, "tbl_cell", 0usize, c));
                                    let want_cell = pending_table_cell
                                        .filter(|&(b, r, col, _)| b == idx && r == 0 && col == c);
                                    let is_cell_focused = ui.memory(|m| m.has_focus(cell_id));
                                    let cell_stroke = if is_cell_focused {
                                        Stroke::new(1.4_f32, accent)
                                    } else {
                                        Stroke::new(0.5_f32, border)
                                    };
                                    let cell_resp = Frame::none()
                                        .fill(hdr_bg)
                                        .stroke(cell_stroke)
                                        .inner_margin(Margin::symmetric(8.0, 6.0))
                                        .show(ui, |ui| {
                                            ui.set_width(cw);
                                            if !read_only {
                                                let nav = render_table_cell_edit(
                                                    ui,
                                                    cell_id,
                                                    idx,
                                                    0,
                                                    c,
                                                    total_rows,
                                                    cols,
                                                    &mut headers[c],
                                                    (cw - 16.0).max(24.0),
                                                    FontId::proportional(base_sz * 0.94),
                                                    accent,
                                                    "Header",
                                                    want_cell.map(|(_, _, _, cur)| cur),
                                                    pending_table_cell,
                                                    active_block,
                                                    dirty_typing,
                                                    commands,
                                                );
                                                if let Some(TableCellNav::Move(nr, nc, cur)) = nav {
                                                    next_cell_nav = Some((nr, nc, cur));
                                                } else if let Some(
                                                    TableCellNav::AppendRowAndFocus(nc),
                                                ) = nav
                                                {
                                                    append_row_for_nav = Some(nc);
                                                }
                                            } else {
                                                ui.label(
                                                    RichText::new(normalize_display_text(&headers[c]))
                                                        .strong()
                                                        .size(base_sz * 0.94)
                                                        .color(accent),
                                                );
                                            }
                                        });
                                    col_right_xs[c] = cell_resp.response.rect.right();
                                }
                            });

                            // Body rows (row_pos = 1 + r_idx)
                            for (r_idx, row) in rows.iter_mut().enumerate() {
                                if row.len() < cols {
                                    row.resize(cols, String::new());
                                }
                                let row_pos = 1 + r_idx;
                                let fill = if r_idx % 2 == 1 {
                                    row_alt_bg
                                } else {
                                    Color32::TRANSPARENT
                                };
                                ui.horizontal(|ui| {
                                    for c in 0..cols {
                                        let cw = widths_snapshot[c];
                                        let cell_id = Id::new((block_id, "tbl_cell", row_pos, c));
                                        let want_cell = pending_table_cell.filter(
                                            |&(b, r, col, _)| b == idx && r == row_pos && col == c,
                                        );
                                        let is_cell_focused = ui.memory(|m| m.has_focus(cell_id));
                                        let cell_stroke = if is_cell_focused {
                                            Stroke::new(1.4_f32, accent)
                                        } else {
                                            Stroke::new(0.5_f32, border)
                                        };
                                        Frame::none()
                                            .fill(fill)
                                            .stroke(cell_stroke)
                                            .inner_margin(Margin::symmetric(8.0, 5.0))
                                            .show(ui, |ui| {
                                                ui.set_width(cw);
                                                if !read_only {
                                                    let nav = render_table_cell_edit(
                                                        ui,
                                                        cell_id,
                                                        idx,
                                                        row_pos,
                                                        c,
                                                        total_rows,
                                                        cols,
                                                        &mut row[c],
                                                        (cw - 16.0).max(24.0),
                                                        FontId::proportional(base_sz * 0.92),
                                                        fg,
                                                        "",
                                                        want_cell.map(|(_, _, _, cur)| cur),
                                                        pending_table_cell,
                                                        active_block,
                                                        dirty_typing,
                                                        commands,
                                                    );
                                                    if let Some(TableCellNav::Move(nr, nc, cur)) =
                                                        nav
                                                    {
                                                        next_cell_nav = Some((nr, nc, cur));
                                                    } else if let Some(
                                                        TableCellNav::AppendRowAndFocus(nc),
                                                    ) = nav
                                                    {
                                                        append_row_for_nav = Some(nc);
                                                    }
                                                } else {
                                                    ui.label(
                                                        RichText::new(normalize_display_text(&row[c]))
                                                            .size(base_sz * 0.92)
                                                            .color(fg),
                                                    );
                                                }
                                            });
                                    }
                                });
                            }
                        });

                    // Full-height draggable column border handles (double-click to reset)
                    let tbl_rect = tbl_frame.response.rect;
                    for (c, &rx) in col_right_xs.iter().enumerate() {
                        let handle_rect = Rect::from_min_max(
                            pos2(rx - 3.5, tbl_rect.top()),
                            pos2(rx + 3.5, tbl_rect.bottom()),
                        );
                        let h_resp = ui.interact(
                            handle_rect,
                            Id::new((block_id, "tbl_col_resize", c)),
                            Sense::click_and_drag(),
                        );
                        let active = h_resp.hovered() || h_resp.dragged();
                        if active {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                            ui.painter().line_segment(
                                [pos2(rx, tbl_rect.top()), pos2(rx, tbl_rect.bottom())],
                                Stroke::new(2.0_f32, accent),
                            );
                        }
                        if h_resp.dragged() {
                            let dx = h_resp.drag_delta().x;
                            if dx != 0.0 {
                                resized_col = Some((c, (widths_snapshot[c] + dx).clamp(56.0, 640.0)));
                            }
                        } else if h_resp.double_clicked() {
                            reset_widths = true;
                        }
                    }
                });

            if let Some((c, new_w)) = resized_col {
                if let Some(ws) = table_col_widths.get_mut(&idx) {
                    if c < ws.len() {
                        ws[c] = new_w;
                    }
                }
            }
            if reset_widths {
                table_col_widths.insert(idx, vec![default_col_w; cols]);
            }

            // Apply deferred intra-table cell navigation
            if let Some(target_col) = append_row_for_nav {
                rows.push(vec![String::new(); cols]);
                let new_row_pos = rows.len(); // 0=header, 1..=rows.len()=body
                *pending_table_cell = Some((idx, new_row_pos, target_col.min(cols - 1), 0));
                *dirty_structural = true;
            } else if let Some((nr, nc, cur_opt)) = next_cell_nav {
                let target_len = if nr == 0 {
                    headers.get(nc).map(|s| s.chars().count()).unwrap_or(0)
                } else {
                    rows.get(nr - 1)
                        .and_then(|r| r.get(nc))
                        .map(|s| s.chars().count())
                        .unwrap_or(0)
                };
                let cur = cur_opt.map(|c| c.min(target_len)).unwrap_or(target_len);
                *pending_table_cell = Some((idx, nr, nc, cur));
            }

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
            None
        }

        WysiwygBlock::Image { .. } => unreachable!(),

        WysiwygBlock::Divider => {
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
            let y = rect.center().y;
            let col = if is_active { accent } else { border };
            ui.painter().line_segment(
                [pos2(rect.left(), y), pos2(rect.right(), y)],
                Stroke::new(if is_active { 2.0_f32 } else { 1.2_f32 }, col),
            );
            None
        }
    }
}

// ---- Table Cell Editor with Arrow-Key / Tab / Enter Navigation ----

enum TableCellNav {
    /// Move focus to `(row_pos, col, cursor_char_opt)` (`None` = end of cell text).
    Move(usize, usize, Option<usize>),
    /// Append a new empty row at the bottom of the table and focus `col`.
    AppendRowAndFocus(usize),
}

#[allow(clippy::too_many_arguments)]
fn render_table_cell_edit(
    ui: &mut Ui,
    cell_id: Id,
    block_idx: usize,
    row_pos: usize,
    col: usize,
    total_rows: usize,
    cols: usize,
    cell_text: &mut String,
    desired_width: f32,
    font: FontId,
    color: Color32,
    hint: &str,
    want_cursor: Option<usize>,
    pending_table_cell: &mut Option<(usize, usize, usize, usize)>,
    active_block: &mut Option<usize>,
    dirty_typing: &mut bool,
    commands: &mut Vec<BlockCommand>,
) -> Option<TableCellNav> {
    let is_focused = ui.memory(|m| m.has_focus(cell_id));
    let mut nav: Option<TableCellNav> = None;

    if is_focused {
        let cur_cursor = egui::TextEdit::load_state(ui.ctx(), cell_id)
            .and_then(|s| s.cursor.char_range())
            .map(|r| (r.primary.index, r.secondary.index));
        let len_chars = cell_text.chars().count();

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
                let no_mods = !i.modifiers.shift
                    && !i.modifiers.command
                    && !i.modifiers.alt
                    && !i.modifiers.ctrl;
                let shift_only = i.modifiers.shift
                    && !i.modifiers.command
                    && !i.modifiers.alt
                    && !i.modifiers.ctrl;

                if no_mods && i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                    let c_idx = cur_cursor.map(|(a, _)| a).unwrap_or(0);
                    if row_pos > 0 {
                        nav = Some(TableCellNav::Move(row_pos - 1, col, Some(c_idx)));
                    } else {
                        commands.push(BlockCommand::MoveFocusPrev {
                            from_idx: block_idx,
                            preferred_col: Some(c_idx),
                        });
                    }
                } else if no_mods && i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                    let c_idx = cur_cursor.map(|(a, _)| a).unwrap_or(0);
                    if row_pos + 1 < total_rows {
                        nav = Some(TableCellNav::Move(row_pos + 1, col, Some(c_idx)));
                    } else {
                        commands.push(BlockCommand::MoveFocusNext {
                            from_idx: block_idx,
                            preferred_col: Some(c_idx),
                        });
                    }
                } else if no_mods && i.consume_key(Modifiers::NONE, Key::Enter) {
                    if row_pos + 1 < total_rows {
                        nav = Some(TableCellNav::Move(row_pos + 1, col, None));
                    } else {
                        nav = Some(TableCellNav::AppendRowAndFocus(col));
                    }
                } else if no_mods && i.consume_key(Modifiers::NONE, Key::Tab) {
                    if col + 1 < cols {
                        nav = Some(TableCellNav::Move(row_pos, col + 1, None));
                    } else if row_pos + 1 < total_rows {
                        nav = Some(TableCellNav::Move(row_pos + 1, 0, None));
                    } else {
                        nav = Some(TableCellNav::AppendRowAndFocus(0));
                    }
                } else if shift_only && i.consume_key(Modifiers::SHIFT, Key::Tab) {
                    if col > 0 {
                        nav = Some(TableCellNav::Move(row_pos, col - 1, None));
                    } else if row_pos > 0 {
                        nav = Some(TableCellNav::Move(row_pos - 1, cols - 1, None));
                    }
                } else if no_mods {
                    if let Some((a, b)) = cur_cursor {
                        if a == 0 && b == 0 && i.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                            if col > 0 {
                                nav = Some(TableCellNav::Move(row_pos, col - 1, None));
                            } else if row_pos > 0 {
                                nav = Some(TableCellNav::Move(row_pos - 1, cols - 1, None));
                            } else {
                                commands.push(BlockCommand::MoveFocusPrev {
                                    from_idx: block_idx,
                                    preferred_col: None,
                                });
                            }
                        } else if a >= len_chars
                            && b >= len_chars
                            && i.consume_key(Modifiers::NONE, Key::ArrowRight)
                        {
                            if col + 1 < cols {
                                nav = Some(TableCellNav::Move(row_pos, col + 1, Some(0)));
                            } else if row_pos + 1 < total_rows {
                                nav = Some(TableCellNav::Move(row_pos + 1, 0, Some(0)));
                            } else {
                                commands.push(BlockCommand::MoveFocusNext {
                                    from_idx: block_idx,
                                    preferred_col: Some(0),
                                });
                            }
                        }
                    }
                }
            }
        });
    }

    let mut layouter = hangul_singleline_style(font.clone(), color);
    let out = TextEdit::singleline(cell_text)
        .layouter(&mut layouter)
        .id(cell_id)
        .frame(false)
        .desired_width(desired_width)
        .font(font)
        .text_color(color)
        .hint_text(hint)
        .show(ui);

    if let Some(cur) = want_cursor {
        out.response.request_focus();
        out.response.scroll_to_me(None);
        *pending_table_cell = None;
        let mut te_state = out.state.clone();
        te_state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(cur))));
        te_state.store(ui.ctx(), out.response.id);
    }

    if out.response.has_focus() || out.response.gained_focus() {
        *active_block = Some(block_idx);
    }
    if out.response.changed() {
        *dirty_typing = true;
    }

    nav
}

// ---- Pure Rich Unfocused Renderer (ZERO Markdown tags!) ----

#[allow(clippy::too_many_arguments)]
fn render_pure_rich_block(
    ui: &mut Ui,
    text: &str,
    font_size: f32,
    force_bold: bool,
    force_strike: bool,
    base_color: Color32,
    accent: Color32,
    is_dark: bool,
) -> Option<(Pos2, Arc<Galley>, bool)> {
    let wrap_w = ui.available_width().max(80.0);
    let mut job =
        build_pure_rich_job(text, font_size, force_bold, force_strike, base_color, accent, is_dark);
    job.wrap.max_width = wrap_w;
    let galley = layout_hangul(ui, job);
    let min_h = (font_size * 1.35).max(galley.size().y);
    let (rect, _) = ui.allocate_exact_size(vec2(wrap_w, min_h), Sense::hover());
    if !text.is_empty() {
        ui.painter().galley(rect.min, Arc::clone(&galley), base_color);
    }
    Some((rect.min, galley, true))
}

// ---- Focused In-Place TextEdit (with Arrow Navigation, Shift+Arrow Multi-Block, & Korean IME) ----

#[allow(clippy::too_many_arguments)]
fn render_focused_text_edit(
    ui: &mut Ui,
    block_id: Id,
    idx: usize,
    text: &mut String,
    font_size: f32,
    force_bold: bool,
    force_strike: bool,
    base_color: Color32,
    accent: Color32,
    muted: Color32,
    is_dark: bool,
    split_on_enter: bool,
    allow_tab_indent: bool,
    hint: &str,
    want_focus: bool,
    active_block: &mut Option<usize>,
    active_selection: &mut Option<(usize, usize)>,
    active_rcursor: &mut Option<(usize, usize, usize, usize)>,
    pending_focus_block: &mut Option<usize>,
    pending_cursor_range: &mut Option<(usize, usize)>,
    commands: &mut Vec<BlockCommand>,
) -> (bool, Option<(Pos2, Arc<Galley>, bool)>) {
    let is_focused_now = ui.memory(|m| m.has_focus(block_id));
    let mut enter_pressed = false;
    let mut backspace_at_zero = false;
    let mut tab_delta: isize = 0;

    if is_focused_now {
        let cur_cursor = egui::TextEdit::load_state(ui.ctx(), block_id)
            .and_then(|s| s.cursor.char_range())
            .map(|r| (r.primary.index, r.secondary.index));
        let prev_rc = active_rcursor.filter(|(b, _, _, _)| *b == idx);
        let text_len_chars = text.chars().count();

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
                let no_mods =
                    !i.modifiers.shift && !i.modifiers.command && !i.modifiers.alt && !i.modifiers.ctrl;
                let shift_only =
                    i.modifiers.shift && !i.modifiers.command && !i.modifiers.alt && !i.modifiers.ctrl;

                // Shift+Up / Shift+Down at block boundary -> promote to cross-block multi-line selection!
                if shift_only {
                    if let Some((_, row, total_rows, col)) = prev_rc {
                        let anchor_c = cur_cursor.map(|(_, sec)| sec).unwrap_or(0);
                        if row == 0 && i.consume_key(Modifiers::SHIFT, Key::ArrowUp) {
                            commands.push(BlockCommand::ExtendMultiSelPrev {
                                from_idx: idx,
                                anchor_char: anchor_c,
                                preferred_col: col,
                            });
                        } else if row + 1 >= total_rows
                            && i.consume_key(Modifiers::SHIFT, Key::ArrowDown)
                        {
                            commands.push(BlockCommand::ExtendMultiSelNext {
                                from_idx: idx,
                                anchor_char: anchor_c,
                                preferred_col: col,
                            });
                        }
                    }
                }

                // Plain Up / Down / Left / Right cross-block navigation
                if no_mods {
                    if let Some((_, row, total_rows, col)) = prev_rc {
                        if row == 0 && i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                            commands.push(BlockCommand::MoveFocusPrev {
                                from_idx: idx,
                                preferred_col: Some(col),
                            });
                        } else if row + 1 >= total_rows
                            && i.consume_key(Modifiers::NONE, Key::ArrowDown)
                        {
                            commands.push(BlockCommand::MoveFocusNext {
                                from_idx: idx,
                                preferred_col: Some(col),
                            });
                        }
                    }
                    if let Some((a, b)) = cur_cursor {
                        if a == 0 && b == 0 && i.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                            commands.push(BlockCommand::MoveFocusPrev {
                                from_idx: idx,
                                preferred_col: None,
                            });
                        } else if a >= text_len_chars
                            && b >= text_len_chars
                            && i.consume_key(Modifiers::NONE, Key::ArrowRight)
                        {
                            commands.push(BlockCommand::MoveFocusNext {
                                from_idx: idx,
                                preferred_col: Some(0),
                            });
                        }
                    }
                }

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

    let mut layouter = |ui: &Ui, s: &str, wrap_width: f32| {
        let mut job = build_focused_inline_job(
            s,
            font_size,
            force_bold,
            force_strike,
            base_color,
            accent,
            muted,
            is_dark,
        );
        job.wrap.max_width = wrap_width;
        layout_hangul(ui, job)
    };

    let out = TextEdit::multiline(text)
        .id(block_id)
        .frame(false)
        .desired_rows(1)
        .desired_width(ui.available_width())
        .layouter(&mut layouter)
        .hint_text(hint)
        .show(ui);

    if enter_pressed {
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
        out.response.scroll_to_me(None);
        *pending_focus_block = None;
        if let Some((start_c, end_c)) = pending_cursor_range.take() {
            let mut te_state = out.state.clone();
            te_state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(start_c),
                CCursor::new(end_c),
            )));
            te_state.store(ui.ctx(), out.response.id);
        }
    }

    if out.response.has_focus() {
        *active_block = Some(idx);
        if let Some(r) = out.cursor_range {
            *active_selection = Some((r.primary.ccursor.index, r.secondary.ccursor.index));
            let total_rows = out.galley.rows.len().max(1);
            *active_rcursor =
                Some((idx, r.primary.rcursor.row, total_rows, r.primary.rcursor.column));
        }
    } else if *active_block == Some(idx) {
        if let Some((a, b)) = *active_selection {
            if a != b {
                let sel_bg = ui.visuals().selection.bg_fill;
                let hl = Color32::from_rgba_unmultiplied(
                    sel_bg.r(),
                    sel_bg.g(),
                    sel_bg.b(),
                    if ui.visuals().dark_mode { 115 } else { 105 },
                );
                paint_galley_selection_range(
                    ui.painter(),
                    out.galley_pos,
                    &out.galley,
                    a,
                    b,
                    hl,
                );
            }
        }
    }

    let galley_info = Some((out.galley_pos, out.galley, false));
    (out.response.changed(), galley_info)
}

#[allow(clippy::too_many_arguments)]
fn render_code_text_edit(
    ui: &mut Ui,
    block_id: Id,
    idx: usize,
    code: &mut String,
    want_focus: bool,
    layouter: &mut dyn FnMut(&Ui, &str, f32) -> Arc<Galley>,
    active_block: &mut Option<usize>,
    active_selection: &mut Option<(usize, usize)>,
    active_rcursor: &mut Option<(usize, usize, usize, usize)>,
    pending_focus_block: &mut Option<usize>,
    pending_cursor_range: &mut Option<(usize, usize)>,
    commands: &mut Vec<BlockCommand>,
) -> (bool, Option<(Pos2, Arc<Galley>, bool)>) {
    let is_focused_now = ui.memory(|m| m.has_focus(block_id));
    if is_focused_now {
        let prev_rc = active_rcursor.filter(|(b, _, _, _)| *b == idx);
        ui.ctx().input_mut(|i| {
            let no_mods =
                !i.modifiers.shift && !i.modifiers.command && !i.modifiers.alt && !i.modifiers.ctrl;
            if no_mods {
                if let Some((_, row, total_rows, col)) = prev_rc {
                    if row == 0 && i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                        commands.push(BlockCommand::MoveFocusPrev {
                            from_idx: idx,
                            preferred_col: Some(col),
                        });
                    } else if row + 1 >= total_rows
                        && i.consume_key(Modifiers::NONE, Key::ArrowDown)
                    {
                        commands.push(BlockCommand::MoveFocusNext {
                            from_idx: idx,
                            preferred_col: Some(col),
                        });
                    }
                }
            }
        });
    }

    let out = TextEdit::multiline(code)
        .id(block_id)
        .frame(false)
        .desired_rows(2)
        .desired_width(ui.available_width())
        .layouter(layouter)
        .hint_text("Write code...")
        .show(ui);

    if want_focus {
        out.response.request_focus();
        out.response.scroll_to_me(None);
        *pending_focus_block = None;
        if let Some((start_c, end_c)) = pending_cursor_range.take() {
            let mut te_state = out.state.clone();
            te_state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(start_c),
                CCursor::new(end_c),
            )));
            te_state.store(ui.ctx(), out.response.id);
        }
    }

    if out.response.has_focus() {
        *active_block = Some(idx);
        if let Some(r) = out.cursor_range {
            *active_selection = Some((r.primary.ccursor.index, r.secondary.ccursor.index));
            let total_rows = out.galley.rows.len().max(1);
            *active_rcursor =
                Some((idx, r.primary.rcursor.row, total_rows, r.primary.rcursor.column));
        }
    } else if *active_block == Some(idx) {
        if let Some((a, b)) = *active_selection {
            if a != b {
                let sel_bg = ui.visuals().selection.bg_fill;
                let hl = Color32::from_rgba_unmultiplied(
                    sel_bg.r(),
                    sel_bg.g(),
                    sel_bg.b(),
                    if ui.visuals().dark_mode { 115 } else { 105 },
                );
                paint_galley_selection_range(
                    ui.painter(),
                    out.galley_pos,
                    &out.galley,
                    a,
                    b,
                    hl,
                );
            }
        }
    }

    let galley_info = Some((out.galley_pos, out.galley, false));
    (out.response.changed(), galley_info)
}

// ---- Hit-Testing & Selection Highlight Painting ----

fn hit_test_block_char(
    hitboxes: &[BlockHitBox],
    blocks: &[WysiwygBlock],
    pos: Pos2,
) -> Option<(usize, usize, Rect)> {
    if hitboxes.is_empty() {
        return None;
    }
    // Find exact vertical match or closest block (for gaps between blocks)
    let hb = hitboxes
        .iter()
        .find(|h| pos.y >= h.rect.top() && pos.y <= h.rect.bottom())
        .or_else(|| {
            if pos.y < hitboxes[0].rect.top() {
                Some(&hitboxes[0])
            } else if pos.y > hitboxes.last().unwrap().rect.bottom() {
                hitboxes.last()
            } else {
                hitboxes
                    .iter()
                    .min_by(|a, b| {
                        let da = (pos.y - a.rect.center().y).abs();
                        let db = (pos.y - b.rect.center().y).abs();
                        da.total_cmp(&db)
                    })
            }
        })?;

    let char_idx = if let Some((g_pos, ref galley, is_pure_vis)) = hb.galley {
        let local = pos - g_pos;
        let v_idx = galley.cursor_from_pos(local).ccursor.index;
        if is_pure_vis {
            let src = blocks[hb.idx].text_ref().unwrap_or("");
            visual_to_source_char_idx(src, v_idx)
        } else {
            v_idx
        }
    } else if pos.y < hb.rect.center().y {
        0
    } else {
        1
    };

    Some((hb.idx, char_idx, hb.rect))
}

pub(crate) fn paint_galley_selection_range(
    painter: &egui::Painter,
    galley_pos: Pos2,
    galley: &Galley,
    v_start: usize,
    v_end: usize,
    fill: Color32,
) {
    let lo = v_start.min(v_end);
    let hi = v_start.max(v_end);
    if lo >= hi || galley.rows.is_empty() {
        return;
    }

    let c_min = galley.from_ccursor(CCursor::new(lo));
    let c_max = galley.from_ccursor(CCursor::new(hi));

    for row_idx in c_min.rcursor.row..=c_max.rcursor.row.min(galley.rows.len() - 1) {
        let row = &galley.rows[row_idx];
        let x_left = if row_idx == c_min.rcursor.row {
            row.x_offset(c_min.rcursor.column)
        } else {
            row.rect.left()
        };
        let x_right = if row_idx == c_max.rcursor.row {
            row.x_offset(c_max.rcursor.column)
        } else {
            row.rect.right().max(row.rect.left() + 6.0)
        };
        if x_right > x_left {
            let r = Rect::from_min_max(
                pos2(galley_pos.x + x_left, galley_pos.y + row.rect.top()),
                pos2(galley_pos.x + x_right, galley_pos.y + row.rect.bottom()),
            );
            painter.rect_filled(r, Rounding::same(2.0), fill);
        }
    }
}

// ---- Slash Command Palette ----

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
        ("🖼", "Image", "image img photo picture", BlockConvertTarget::Image),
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
            for (icon, name, _, target) in filtered.iter().take(9) {
                let row = ui.horizontal(|ui| {
                    ui.label(RichText::new(*icon).strong().size(12.0).color(accent));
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

// ---- LayoutJob Builders ----

/// Pure rich WYSIWYG LayoutJob for unfocused blocks (NO `**`, `*`, `~~`, `` ` ``, `[](url)` tags!).
#[allow(clippy::too_many_arguments)]
fn build_pure_rich_job(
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
            fmt.font_id = FontId::proportional(if sp.bold { font_size * 1.02 } else { font_size });
            fmt.color = if sp.link.is_some() { accent } else { base_color };
        }
        if sp.italic {
            fmt.italics = true;
        }
        if sp.bold || force_bold {
            fmt.color = if sp.link.is_some() {
                accent
            } else if sp.code {
                code_fg
            } else if is_dark {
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

/// Focused inline editor LayoutJob (keeps 1:1 char offsets for editing while styling bold/italic/code/links richly).
#[allow(clippy::too_many_arguments)]
fn build_focused_inline_job(
    text: &str,
    font_size: f32,
    force_bold: bool,
    force_strike: bool,
    base_color: Color32,
    accent: Color32,
    muted: Color32,
    is_dark: bool,
) -> LayoutJob {
    let mut job = LayoutJob::default();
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
    let syntax_color = Color32::from_rgba_unmultiplied(muted.r(), muted.g(), muted.b(), 100);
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
                            ..Default::default()
                        },
                    );
                    job.append(
                        &text[i + 2..end],
                        0.0,
                        TextFormat {
                            font_id: FontId::proportional(font_size * 1.02),
                            color: bold_color,
                            ..Default::default()
                        },
                    );
                    job.append(
                        "**",
                        0.0,
                        TextFormat {
                            font_id: base_font.clone(),
                            color: syntax_color,
                            ..Default::default()
                        },
                    );
                    i = end + 2;
                    continue;
                }
            }
        }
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
                            ..Default::default()
                        },
                    );
                    job.append(
                        &text[i + 2..end],
                        0.0,
                        TextFormat {
                            font_id: base_font.clone(),
                            color: muted,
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
                            ..Default::default()
                        },
                    );
                    i = end + 2;
                    continue;
                }
            }
        }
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
                            ..Default::default()
                        },
                    );
                    job.append(
                        &text[i + 1..end],
                        0.0,
                        TextFormat {
                            font_id: base_font.clone(),
                            color: base_color,
                            italics: true,
                            ..Default::default()
                        },
                    );
                    job.append(
                        "*",
                        0.0,
                        TextFormat {
                            font_id: base_font.clone(),
                            color: syntax_color,
                            ..Default::default()
                        },
                    );
                    i = end + 1;
                    continue;
                }
            }
        }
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
                            ..Default::default()
                        },
                    );
                    job.append(
                        &text[i + 1..mid],
                        0.0,
                        TextFormat {
                            font_id: base_font.clone(),
                            color: accent,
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
                            ..Default::default()
                        },
                    );
                    i = end + 1;
                    continue;
                }
            }
        }

        let start = i;
        let ch = text[i..].chars().next().unwrap();
        i += ch.len_utf8();
        while i < len && !matches!(bytes[i], b'`' | b'*' | b'~' | b'[') {
            let next_ch = text[i..].chars().next().unwrap();
            i += next_ch.len_utf8();
        }
        job.append(&text[start..i], 0.0, make_base_fmt());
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
    for (li, line) in code.split('\n').enumerate() {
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
    job
}

// ---- Image & Navigation Helpers ----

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

fn first_line_col_char_idx(s: &str, col: usize) -> usize {
    let first_line = s.split('\n').next().unwrap_or("");
    col.min(first_line.chars().count())
}

fn last_line_col_char_idx(s: &str, col: usize) -> usize {
    let total = s.chars().count();
    if let Some(last_nl_byte) = s.rfind('\n') {
        let line_start_chars = s[..=last_nl_byte].chars().count();
        let last_line_chars = total - line_start_chars;
        line_start_chars + col.min(last_line_chars)
    } else {
        col.min(total)
    }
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

fn copy_markdown_rich(md: &str) {
    let payload = markdown_to_rich_clipboard(md);
    macos_bridge::copy_rich_clipboard(&payload.rtf, &payload.html, &payload.plain);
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
