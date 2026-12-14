use crate::core::mermaid::{
    looks_like_mermaid, parse_mermaid, ClassDiagram, EdgeStyle, FlowDir, FlowchartDiagram,
    MermaidDiagram, NodeShape, PieDiagram, SequenceDiagram,
};
use crate::core::rtf::markdown_to_rich_clipboard;
use crate::i18n::{tx, UiLang};
use crate::platform::macos_bridge;
use crate::theme::npp_theme::NppTheme;
use crate::theme::syntax::SyntaxEngine;
use crate::ui::normalize_display_text;
use crate::ui::text_layout::layout_hangul;
use egui::text::{LayoutJob, TextFormat};
use egui::{
    pos2, vec2, Align2, Color32, FontId, Frame, Margin, Painter, Pos2, Rect, RichText, Rounding,
    ScrollArea, Sense, Shape, Stroke, Ui, Vec2,
};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::collections::HashMap;
use syntect::highlighting::Theme as SynTheme;

pub struct PreviewAction {
    pub close: bool,
    pub export_html: bool,
    pub copied_rich: bool,
}

#[derive(Clone, Default)]
struct PreviewDragSelection {
    anchor_idx: Option<usize>,
    head_idx: Option<usize>,
    dragging: bool,
}

pub fn render_markdown_mermaid_pane(
    ui: &mut Ui,
    source: &str,
    file_ext: Option<&str>,
    theme: &NppTheme,
    syntax: &SyntaxEngine,
    syn_theme: &SynTheme,
    zoom: &mut f32,
    header_title: &str,
    lang: UiLang,
) -> PreviewAction {
    let mut action = PreviewAction {
        close: false,
        export_html: false,
        copied_rich: false,
    };

    let sel_id = egui::Id::new("velopad_md_preview_sel_state");
    let mut prev_sel = ui
        .ctx()
        .data_mut(|d| d.get_temp::<PreviewDragSelection>(sel_id))
        .unwrap_or_default();
    let mut trigger_copy_rtf_btn = false;

    let bg = theme.editor_bg.to_color32();
    let fg = theme.editor_fg.to_color32();
    let accent = theme.tab_accent.to_color32();
    let border = theme.border_color.to_color32();
    let muted = theme.text_muted.to_color32();

    // Header bar
    Frame::none()
        .fill(theme.tab_bar_bg.to_color32())
        .inner_margin(Margin::symmetric(10.0, 5.0))
        .stroke(Stroke::new(0.5_f32, border))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(header_title).strong().size(12.2).color(accent));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.spacing_mut().button_padding = vec2(7.0, 2.5);
                    if ui.small_button("x").clicked() {
                        action.close = true;
                    }
                    ui.add_space(4.0);
                    if ui.small_button("HTML").on_hover_text(tx(lang, "Export Preview as HTML")).clicked() {
                        action.export_html = true;
                    }
                    ui.add_space(4.0);
                    if ui
                        .small_button("Copy RTF")
                        .on_hover_text(tx(lang, "Copy as Rich Text (RTF) for Word / Pages"))
                        .clicked()
                    {
                        trigger_copy_rtf_btn = true;
                    }
                    ui.add_space(4.0);
                    if ui.small_button("+").clicked() {
                        *zoom = (*zoom + 0.1).min(2.0);
                    }
                    ui.label(RichText::new(format!("{}%", (*zoom * 100.0).round() as i32)).size(11.0).color(muted));
                    if ui.small_button("-").clicked() {
                        *zoom = (*zoom - 0.1).max(0.6);
                    }
                });
            });
        });

    let is_pure_mermaid = matches!(file_ext, Some("mmd") | Some("mermaid"))
        || (!source.contains("```") && looks_like_mermaid(source));

    let mut rendered_blocks: Vec<(Rect, std::ops::Range<usize>)> = Vec::new();
    let mut body_rect = Rect::NOTHING;

    Frame::none()
        .fill(bg)
        .inner_margin(Margin::symmetric(18.0, 14.0))
        .show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            body_rect = ui.max_rect();
            ScrollArea::both()
                .id_salt("md_mermaid_preview_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if is_pure_mermaid {
                        let diagram = parse_mermaid(source);
                        render_mermaid_card(ui, &diagram, theme, *zoom);
                    } else {
                        render_markdown_document(
                            ui,
                            source,
                            theme,
                            syntax,
                            syn_theme,
                            *zoom,
                            fg,
                            accent,
                            border,
                            muted,
                            &mut rendered_blocks,
                        );
                    }

                    // Paint translucent highlight over selected preview blocks
                    if let (Some(a), Some(b)) = (prev_sel.anchor_idx, prev_sel.head_idx) {
                        if !rendered_blocks.is_empty() {
                            let lo = a.min(b).min(rendered_blocks.len() - 1);
                            let hi = a.max(b).min(rendered_blocks.len() - 1);
                            let sel_bg = theme.selection_bg.to_color32();
                            let hl = Color32::from_rgba_unmultiplied(
                                sel_bg.r(),
                                sel_bg.g(),
                                sel_bg.b(),
                                105,
                            );
                            for (r, _) in &rendered_blocks[lo..=hi] {
                                ui.painter().rect_filled(r.expand(2.0), Rounding::same(4.0), hl);
                            }
                        }
                    }

                    ui.add_space(28.0);
                });
        });

    // Handle drag selection in Preview pane
    if !is_pure_mermaid && !rendered_blocks.is_empty() {
        let (pressed, down, released, pos_opt) = ui.ctx().input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
            )
        });
        let hit_block = |pos: Pos2| -> Option<usize> {
            rendered_blocks
                .iter()
                .position(|(r, _)| pos.y >= r.top() && pos.y <= r.bottom())
                .or_else(|| {
                    if pos.y < rendered_blocks[0].0.top() {
                        Some(0)
                    } else if pos.y > rendered_blocks.last().unwrap().0.bottom() {
                        Some(rendered_blocks.len() - 1)
                    } else {
                        rendered_blocks
                            .iter()
                            .enumerate()
                            .min_by(|(_, (ra, _)), (_, (rb, _))| {
                                (pos.y - ra.center().y)
                                    .abs()
                                    .total_cmp(&(pos.y - rb.center().y).abs())
                            })
                            .map(|(idx, _)| idx)
                    }
                })
        };

        if let Some(pos) = pos_opt {
            let pointer_on_preview = body_rect.contains(pos)
                && ui.ctx().layer_id_at(pos) == Some(ui.layer_id())
                && !ui.ctx().memory(|m| m.any_popup_open());
            if pressed && pointer_on_preview {
                if let Some(idx) = hit_block(pos) {
                    prev_sel.anchor_idx = Some(idx);
                    prev_sel.head_idx = Some(idx);
                    prev_sel.dragging = true;
                }
            } else if down && prev_sel.dragging {
                if let Some(idx) = hit_block(pos) {
                    prev_sel.head_idx = Some(idx);
                }
            }
        }
        if released && prev_sel.dragging {
            prev_sel.dragging = false;
        }

        // Cmd+C / Event::Copy while Preview has a selection -> copy selected Markdown as RTF + HTML + Plain
        let has_sel = prev_sel.anchor_idx.is_some() && prev_sel.head_idx.is_some();
        let mut copy_hotkey = false;
        let mut clear_sel = false;
        if has_sel {
            ui.ctx().input_mut(|i| {
                let mut rm = Vec::new();
                for (ei, ev) in i.events.iter().enumerate() {
                    if matches!(ev, egui::Event::Copy) {
                        copy_hotkey = true;
                        rm.push(ei);
                    }
                }
                for ei in rm.into_iter().rev() {
                    i.events.remove(ei);
                }
                if !copy_hotkey && i.consume_key(egui::Modifiers::COMMAND, egui::Key::C) {
                    copy_hotkey = true;
                }
                if i.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
                    clear_sel = true;
                }
            });
        }
        if clear_sel {
            prev_sel.anchor_idx = None;
            prev_sel.head_idx = None;
            prev_sel.dragging = false;
        }

        if trigger_copy_rtf_btn || copy_hotkey {
            let md_slice: &str = if let (Some(a), Some(b)) = (prev_sel.anchor_idx, prev_sel.head_idx)
            {
                let lo = a.min(b).min(rendered_blocks.len() - 1);
                let hi = a.max(b).min(rendered_blocks.len() - 1);
                let byte_lo = rendered_blocks[lo..=hi]
                    .iter()
                    .map(|(_, rng)| rng.start)
                    .min()
                    .unwrap_or(0)
                    .min(source.len());
                let byte_hi = rendered_blocks[lo..=hi]
                    .iter()
                    .map(|(_, rng)| rng.end)
                    .max()
                    .unwrap_or(source.len())
                    .min(source.len());
                if byte_lo < byte_hi && source.is_char_boundary(byte_lo) && source.is_char_boundary(byte_hi) {
                    &source[byte_lo..byte_hi]
                } else {
                    source
                }
            } else {
                source
            };
            let payload = markdown_to_rich_clipboard(md_slice);
            macos_bridge::copy_rich_clipboard(&payload.rtf, &payload.html, &payload.plain);
            action.copied_rich = true;
        }
    } else if trigger_copy_rtf_btn {
        let payload = markdown_to_rich_clipboard(source);
        macos_bridge::copy_rich_clipboard(&payload.rtf, &payload.html, &payload.plain);
        action.copied_rich = true;
    }

    ui.ctx().data_mut(|d| d.insert_temp(sel_id, prev_sel));

    action
}

// ---- Markdown Renderer (pulldown-cmark CommonMark + GFM) ----

#[derive(Clone)]
struct InlineRun {
    text: String,
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
    link: Option<String>,
}

#[allow(clippy::too_many_arguments)]
fn render_markdown_document(
    ui: &mut Ui,
    md: &str,
    theme: &NppTheme,
    syntax: &SyntaxEngine,
    syn_theme: &SynTheme,
    zoom: f32,
    fg: Color32,
    accent: Color32,
    border: Color32,
    muted: Color32,
    rendered_blocks: &mut Vec<(Rect, std::ops::Range<usize>)>,
) {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);

    let parser = Parser::new_ext(md, opts).into_offset_iter();
    let pane_left = ui.cursor().min.x;
    let pane_right = pane_left + ui.available_width().max(160.0);
    let mut top_depth: usize = 0;
    let mut cur_top_y: f32 = ui.cursor().min.y;
    let mut cur_top_byte_start: usize = 0;
    let base_sz = 14.0 * zoom;

    let mut runs: Vec<InlineRun> = Vec::new();
    let mut bold = false;
    let mut italic = false;
    let mut strike = false;
    let mut cur_link: Option<String> = None;

    let mut heading_lvl: Option<HeadingLevel> = None;
    let mut in_code_block = false;
    let mut code_lang = String::new();
    let mut code_buf = String::new();
    let mut blockquote_depth = 0usize;
    let mut list_stack: Vec<Option<u64>> = Vec::new(); // None = bullet, Some(n) = ordered counter
    let mut item_bullet_emitted: Vec<bool> = Vec::new();
    let mut pending_task: Option<bool> = None;

    // GFM Table accumulation
    let mut in_table = false;
    let mut in_table_head = false;
    let mut table_headers: Vec<String> = Vec::new();
    let mut table_rows: Vec<Vec<String>> = Vec::new();
    let mut cur_row: Vec<String> = Vec::new();
    let mut cur_cell = String::new();

    let list_indent_px = |depth: usize| -> f32 {
        if depth == 0 {
            0.0
        } else {
            (12.0 + (depth.saturating_sub(1) as f32) * 22.0) * zoom
        }
    };

    let flush_runs = |ui: &mut Ui,
                      runs: &mut Vec<InlineRun>,
                      h_lvl: Option<HeadingLevel>,
                      bq: usize,
                      list_depth: usize,
                      list_marker: Option<String>,
                      task_checked: Option<bool>,
                      is_list_continuation: bool| {
        if runs.is_empty() && task_checked.is_none() {
            return;
        }
        let font_sz = match h_lvl {
            Some(HeadingLevel::H1) => base_sz * 1.85,
            Some(HeadingLevel::H2) => base_sz * 1.50,
            Some(HeadingLevel::H3) => base_sz * 1.28,
            Some(HeadingLevel::H4) => base_sz * 1.12,
            Some(HeadingLevel::H5) => base_sz * 1.02,
            Some(HeadingLevel::H6) => base_sz * 0.95,
            None => base_sz,
        };
        let is_heading = h_lvl.is_some();
        let line_h = Some((font_sz * if is_heading { 1.38 } else { 1.62 }).round());

        let render_body = |ui: &mut Ui| {
            let mut job = LayoutJob::default();
            job.wrap.max_width = ui.available_width();

            let mut clicked_url: Option<String> = None;
            for r in runs.iter() {
                let color = if r.link.is_some() {
                    accent
                } else if r.code {
                    theme.string.fg.to_color32()
                } else if is_heading {
                    if matches!(h_lvl, Some(HeadingLevel::H1) | Some(HeadingLevel::H2)) {
                        accent.linear_multiply(0.95)
                    } else {
                        fg
                    }
                } else if r.bold {
                    if theme.is_dark {
                        Color32::WHITE
                    } else {
                        Color32::BLACK
                    }
                } else {
                    fg
                };

                let bg_col = if r.code {
                    theme.chrome_bg.to_color32()
                } else {
                    Color32::TRANSPARENT
                };

                let fmt = TextFormat {
                    font_id: if r.code {
                        FontId::monospace(font_sz * 0.92)
                    } else {
                        FontId::proportional(font_sz)
                    },
                    color,
                    background: bg_col,
                    italics: r.italic,
                    line_height: line_h,
                    valign: egui::Align::Center,
                    strikethrough: if r.strike {
                        Stroke::new(1.2_f32, muted)
                    } else {
                        Stroke::NONE
                    },
                    underline: if r.link.is_some() {
                        Stroke::new(1.0_f32, accent)
                    } else {
                        Stroke::NONE
                    },
                    ..Default::default()
                };
                if r.link.is_some() && clicked_url.is_none() {
                    clicked_url = r.link.clone();
                }
                job.append(&r.text, 0.0, fmt);
            }

            let resp = ui.add(
                egui::Label::new(layout_hangul(ui, job))
                    .sense(if clicked_url.is_some() {
                        Sense::click()
                    } else {
                        Sense::hover()
                    }),
            );
            if let Some(url) = clicked_url {
                if resp.on_hover_text(normalize_display_text(&url)).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
            }
        };

        let render_with_list_indent = |ui: &mut Ui| {
            let indent = list_indent_px(list_depth);
            if list_depth > 0 && (list_marker.is_some() || task_checked.is_some() || is_list_continuation) {
                let marker_w = if task_checked.is_some() { 26.0 * zoom } else { 20.0 * zoom };
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0 * zoom;
                    if indent > 0.0 {
                        ui.add_space(indent);
                    }
                    if let Some(checked) = task_checked {
                        let sym = if checked { "[x]" } else { "[ ]" };
                        let mut mjob = LayoutJob::default();
                        mjob.append(
                            sym,
                            0.0,
                            TextFormat {
                                font_id: FontId::monospace(font_sz * 0.92),
                                color: if checked { accent } else { muted },
                                line_height: line_h,
                                valign: egui::Align::Center,
                                ..Default::default()
                            },
                        );
                        ui.add_sized(vec2(marker_w, line_h.unwrap_or(font_sz * 1.6)), egui::Label::new(mjob));
                    } else if let Some(ref marker) = list_marker {
                        let mut mjob = LayoutJob::default();
                        mjob.append(
                            marker,
                            0.0,
                            TextFormat {
                                font_id: FontId::proportional(font_sz),
                                color: accent,
                                line_height: line_h,
                                valign: egui::Align::Center,
                                ..Default::default()
                            },
                        );
                        ui.add_sized(vec2(marker_w, line_h.unwrap_or(font_sz * 1.6)), egui::Label::new(mjob));
                    } else {
                        // Continuation paragraph inside the same list item aligns with text start
                        ui.add_space(marker_w + 4.0 * zoom);
                    }
                    ui.vertical(|ui| {
                        render_body(ui);
                    });
                });
            } else if indent > 0.0 {
                ui.horizontal_top(|ui| {
                    ui.add_space(indent);
                    ui.vertical(|ui| {
                        render_body(ui);
                    });
                });
            } else {
                render_body(ui);
            }
        };

        if bq > 0 {
            let bq_bg = theme.chrome_bg.to_color32();
            ui.horizontal_top(|ui| {
                let bq_indent = (bq.saturating_sub(1) as f32) * 16.0 * zoom + 4.0 * zoom;
                ui.add_space(bq_indent);
                let resp = Frame::none()
                    .fill(bq_bg)
                    .inner_margin(Margin {
                        left: 14.0,
                        right: 12.0,
                        top: 8.0,
                        bottom: 8.0,
                    })
                    .rounding(Rounding::same(3.0))
                    .show(ui, |ui| {
                        ui.set_min_width((ui.available_width() - 8.0).max(80.0));
                        render_with_list_indent(ui);
                    });
                let bar = Rect::from_min_max(
                    resp.response.rect.left_top(),
                    pos2(resp.response.rect.left() + 3.5, resp.response.rect.bottom()),
                );
                ui.painter().rect_filled(bar, 1.5, accent);
            });
        } else {
            render_with_list_indent(ui);
        }

        if matches!(h_lvl, Some(HeadingLevel::H1) | Some(HeadingLevel::H2)) {
            ui.add_space(2.0 * zoom);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
            ui.painter().line_segment(
                [pos2(r.left(), r.center().y), pos2(r.right(), r.center().y)],
                Stroke::new(1.0_f32, border),
            );
        }

        runs.clear();
        let after_space = if is_heading {
            9.0 * zoom
        } else if list_depth > 0 {
            4.5 * zoom
        } else {
            8.5 * zoom
        };
        ui.add_space(after_space);
    };

    let take_item_marker = |list_stack: &mut Vec<Option<u64>>, item_bullet_emitted: &mut Vec<bool>| -> (Option<String>, bool) {
        if let Some(emitted) = item_bullet_emitted.last_mut() {
            if !*emitted {
                *emitted = true;
                let depth = list_stack.len().saturating_sub(1);
                let marker = match list_stack.last_mut() {
                    Some(Some(num)) => {
                        let s = format!("{}.", *num);
                        *num += 1;
                        s
                    }
                    _ => match depth {
                        0 => "•".to_string(),
                        1 => "◦".to_string(),
                        _ => "▪".to_string(),
                    },
                };
                return (Some(marker), false);
            }
            return (None, true);
        }
        (None, false)
    };

    for (ev, range) in parser {
        let is_start = matches!(ev, Event::Start(_));
        let is_end = matches!(ev, Event::End(_));
        let is_rule = matches!(ev, Event::Rule);
        if is_start {
            if top_depth == 0 {
                cur_top_y = ui.cursor().min.y;
                cur_top_byte_start = range.start;
            }
            top_depth += 1;
        } else if is_rule && top_depth == 0 {
            cur_top_y = ui.cursor().min.y;
            cur_top_byte_start = range.start;
        }
        match ev {
            Event::Start(tag) => match tag {
                Tag::Heading { level, .. } => {
                    let top_space = match level {
                        HeadingLevel::H1 | HeadingLevel::H2 => 14.0 * zoom,
                        _ => 10.0 * zoom,
                    };
                    ui.add_space(top_space);
                    heading_lvl = Some(level);
                }
                Tag::Paragraph => {}
                Tag::BlockQuote(_) => {
                    if !runs.is_empty() {
                        let (marker, cont) = take_item_marker(&mut list_stack, &mut item_bullet_emitted);
                        flush_runs(ui, &mut runs, None, blockquote_depth, list_stack.len(), marker, pending_task.take(), cont);
                    }
                    blockquote_depth += 1;
                }
                Tag::List(start) => {
                    // Flush parent item's text before starting a nested list!
                    if !runs.is_empty() || pending_task.is_some() {
                        let (marker, cont) = take_item_marker(&mut list_stack, &mut item_bullet_emitted);
                        flush_runs(ui, &mut runs, None, blockquote_depth, list_stack.len(), marker, pending_task.take(), cont);
                    }
                    list_stack.push(start);
                }
                Tag::Item => {
                    item_bullet_emitted.push(false);
                    pending_task = None;
                }
                Tag::CodeBlock(kind) => {
                    if !runs.is_empty() || pending_task.is_some() {
                        let (marker, cont) = take_item_marker(&mut list_stack, &mut item_bullet_emitted);
                        flush_runs(ui, &mut runs, None, blockquote_depth, list_stack.len(), marker, pending_task.take(), cont);
                    }
                    in_code_block = true;
                    code_buf.clear();
                    code_lang = match kind {
                        CodeBlockKind::Fenced(info) => info
                            .split_whitespace()
                            .next()
                            .unwrap_or("")
                            .to_string(),
                        CodeBlockKind::Indented => String::new(),
                    };
                }
                Tag::Emphasis => italic = true,
                Tag::Strong => bold = true,
                Tag::Strikethrough => strike = true,
                Tag::Link { dest_url, .. } => cur_link = Some(dest_url.to_string()),
                Tag::Table(_) => {
                    if !runs.is_empty() {
                        let (marker, cont) = take_item_marker(&mut list_stack, &mut item_bullet_emitted);
                        flush_runs(ui, &mut runs, None, blockquote_depth, list_stack.len(), marker, pending_task.take(), cont);
                    }
                    in_table = true;
                    table_headers.clear();
                    table_rows.clear();
                }
                Tag::TableHead => {
                    in_table_head = true;
                    cur_row.clear();
                }
                Tag::TableRow => {
                    cur_row.clear();
                }
                Tag::TableCell => {
                    cur_cell.clear();
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Heading(_) => {
                    flush_runs(ui, &mut runs, heading_lvl, blockquote_depth, 0, None, None, false);
                    heading_lvl = None;
                }
                TagEnd::Paragraph => {
                    if list_stack.is_empty() {
                        flush_runs(ui, &mut runs, None, blockquote_depth, 0, None, None, false);
                    } else {
                        let (marker, cont) = take_item_marker(&mut list_stack, &mut item_bullet_emitted);
                        flush_runs(ui, &mut runs, None, blockquote_depth, list_stack.len(), marker, pending_task.take(), cont);
                    }
                }
                TagEnd::BlockQuote(_) => {
                    flush_runs(ui, &mut runs, None, blockquote_depth, list_stack.len(), None, None, false);
                    blockquote_depth = blockquote_depth.saturating_sub(1);
                }
                TagEnd::List(_) => {
                    list_stack.pop();
                    if list_stack.is_empty() {
                        ui.add_space(7.0 * zoom);
                    } else {
                        ui.add_space(3.0 * zoom);
                    }
                }
                TagEnd::Item => {
                    if !runs.is_empty() || pending_task.is_some() {
                        let (marker, cont) = take_item_marker(&mut list_stack, &mut item_bullet_emitted);
                        flush_runs(ui, &mut runs, None, blockquote_depth, list_stack.len(), marker, pending_task.take(), cont);
                    }
                    item_bullet_emitted.pop();
                }
                TagEnd::CodeBlock => {
                    in_code_block = false;
                    let lang_low = code_lang.to_ascii_lowercase();
                    let indent = if list_stack.is_empty() {
                        0.0
                    } else {
                        list_indent_px(list_stack.len()) + 24.0 * zoom
                    };
                    let render_blk = |ui: &mut Ui| {
                        if lang_low == "mermaid" || lang_low == "mmd" {
                            let diagram = parse_mermaid(&code_buf);
                            render_mermaid_card(ui, &diagram, theme, zoom);
                        } else {
                            render_code_card(ui, &code_buf, &code_lang, theme, syntax, syn_theme, zoom, border, muted);
                        }
                    };
                    if indent > 0.0 {
                        ui.horizontal_top(|ui| {
                            ui.add_space(indent);
                            ui.vertical(|ui| render_blk(ui));
                        });
                    } else {
                        render_blk(ui);
                    }
                    ui.add_space(8.0 * zoom);
                }
                TagEnd::Emphasis => italic = false,
                TagEnd::Strong => bold = false,
                TagEnd::Strikethrough => strike = false,
                TagEnd::Link => cur_link = None,
                TagEnd::TableCell => {
                    cur_row.push(std::mem::take(&mut cur_cell));
                }
                TagEnd::TableHead => {
                    in_table_head = false;
                    table_headers = std::mem::take(&mut cur_row);
                }
                TagEnd::TableRow => {
                    if !in_table_head {
                        table_rows.push(std::mem::take(&mut cur_row));
                    }
                }
                TagEnd::Table => {
                    in_table = false;
                    let indent = if list_stack.is_empty() {
                        0.0
                    } else {
                        list_indent_px(list_stack.len()) + 24.0 * zoom
                    };
                    if indent > 0.0 {
                        ui.horizontal_top(|ui| {
                            ui.add_space(indent);
                            ui.vertical(|ui| {
                                render_gfm_table(ui, &table_headers, &table_rows, theme, base_sz, border, fg, accent);
                            });
                        });
                    } else {
                        render_gfm_table(ui, &table_headers, &table_rows, theme, base_sz, border, fg, accent);
                    }
                    ui.add_space(10.0 * zoom);
                }
                _ => {}
            },
            Event::Text(text) => {
                if in_code_block {
                    code_buf.push_str(&text);
                } else if in_table {
                    cur_cell.push_str(&text);
                } else {
                    runs.push(InlineRun {
                        text: text.to_string(),
                        bold,
                        italic,
                        strike,
                        code: false,
                        link: cur_link.clone(),
                    });
                }
            }
            Event::Code(code) => {
                if in_table {
                    cur_cell.push_str(&code);
                } else {
                    runs.push(InlineRun {
                        text: format!(" {} ", code),
                        bold,
                        italic,
                        strike,
                        code: true,
                        link: cur_link.clone(),
                    });
                }
            }
            Event::SoftBreak => {
                if !in_table {
                    runs.push(InlineRun {
                        text: " ".to_string(),
                        bold,
                        italic,
                        strike,
                        code: false,
                        link: cur_link.clone(),
                    });
                }
            }
            Event::HardBreak => {
                if !in_table {
                    runs.push(InlineRun {
                        text: "\n".to_string(),
                        bold,
                        italic,
                        strike,
                        code: false,
                        link: cur_link.clone(),
                    });
                }
            }
            Event::Rule => {
                ui.add_space(6.0);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
                ui.painter().line_segment(
                    [pos2(r.left(), r.center().y), pos2(r.right(), r.center().y)],
                    Stroke::new(1.5_f32, border),
                );
                ui.add_space(6.0);
            }
            Event::TaskListMarker(checked) => {
                pending_task = Some(checked);
            }
            _ => {}
        }
        if is_end {
            top_depth = top_depth.saturating_sub(1);
            if top_depth == 0 {
                let y_end = ui.cursor().min.y.max(cur_top_y + 16.0);
                rendered_blocks.push((
                    Rect::from_min_max(pos2(pane_left, cur_top_y), pos2(pane_right, y_end)),
                    cur_top_byte_start..range.end,
                ));
            }
        } else if is_rule && top_depth == 0 {
            let y_end = ui.cursor().min.y.max(cur_top_y + 12.0);
            rendered_blocks.push((
                Rect::from_min_max(pos2(pane_left, cur_top_y), pos2(pane_right, y_end)),
                cur_top_byte_start..range.end,
            ));
        }
    }
    flush_runs(ui, &mut runs, heading_lvl, blockquote_depth, list_stack.len(), None, None, false);
}

#[allow(clippy::too_many_arguments)]
fn render_code_card(
    ui: &mut Ui,
    code: &str,
    lang_hint: &str,
    theme: &NppTheme,
    syntax: &SyntaxEngine,
    syn_theme: &SynTheme,
    zoom: f32,
    border: Color32,
    muted: Color32,
) {
    let resolved_lang = if lang_hint.is_empty() {
        "Plain Text".to_string()
    } else {
        let fake_path = format!("snippet.{}", lang_hint);
        let by_ext = syntax.detect_language(Some(std::path::Path::new(&fake_path)), code);
        if by_ext != "Plain Text" {
            by_ext
        } else {
            syntax
                .available_languages()
                .into_iter()
                .find(|l| l.eq_ignore_ascii_case(lang_hint))
                .unwrap_or_else(|| "Plain Text".to_string())
        }
    };

    Frame::none()
        .fill(theme.chrome_bg.to_color32())
        .stroke(Stroke::new(1.0_f32, border))
        .rounding(Rounding::same(5.0))
        .inner_margin(Margin::symmetric(10.0, 8.0))
        .show(ui, |ui| {
            ui.set_min_width((ui.available_width() - 4.0).max(120.0));
            if !lang_hint.is_empty() {
                ui.label(RichText::new(lang_hint.to_uppercase()).size(10.5 * zoom).strong().color(muted));
                ui.add_space(3.0);
            }
            let job = syntax.highlight_to_layout_job(
                code.trim_end_matches('\n'),
                &resolved_lang,
                theme,
                syn_theme,
                12.8 * zoom,
                Some((12.8 * zoom * 1.48).round()),
                f32::INFINITY,
                &[],
                false,
                false,
                false,
            );
            ScrollArea::horizontal()
                .id_salt(egui::Id::new("md_code_blk").with(code.len()).with(lang_hint))
                .show(ui, |ui| {
                    ui.label(layout_hangul(ui, job));
                });
        });
}

#[allow(clippy::too_many_arguments)]
fn render_gfm_table(
    ui: &mut Ui,
    headers: &[String],
    rows: &[Vec<String>],
    theme: &NppTheme,
    base_sz: f32,
    border: Color32,
    fg: Color32,
    accent: Color32,
) {
    let cols = headers.len().max(rows.first().map(|r| r.len()).unwrap_or(0));
    if cols == 0 {
        return;
    }
    Frame::none()
        .fill(theme.chrome_bg.to_color32())
        .stroke(Stroke::new(1.0_f32, border))
        .rounding(Rounding::same(4.0))
        .inner_margin(Margin::same(8.0))
        .show(ui, |ui| {
            egui::Grid::new(egui::Id::new("md_gfm_table").with(headers.len()).with(rows.len()))
                .striped(true)
                .spacing([16.0, 8.0])
                .show(ui, |ui| {
                    for h in headers {
                        ui.label(
                            RichText::new(normalize_display_text(h))
                                .strong()
                                .size(base_sz * 0.94)
                                .color(accent),
                        );
                    }
                    ui.end_row();
                    for row in rows {
                        for cell in row {
                            ui.label(
                                RichText::new(normalize_display_text(cell))
                                    .size(base_sz * 0.92)
                                    .color(fg),
                            );
                        }
                        ui.end_row();
                    }
                });
        });
}

// ---- Native Vector Mermaid Diagram Renderer ----

pub fn render_mermaid_card(ui: &mut Ui, diagram: &MermaidDiagram, theme: &NppTheme, zoom: f32) {
    let border = theme.border_color.to_color32();
    let card_bg = if theme.is_dark {
        theme.editor_bg.blend(crate::theme::npp_theme::NppColor::rgb(255, 255, 255), 0.03).to_color32()
    } else {
        theme.editor_bg.blend(crate::theme::npp_theme::NppColor::rgb(235, 240, 248), 0.45).to_color32()
    };

    Frame::none()
        .fill(card_bg)
        .stroke(Stroke::new(1.0_f32, border))
        .rounding(Rounding::same(6.0))
        .inner_margin(Margin::same(12.0))
        .show(ui, |ui| {
            ui.set_min_width((ui.available_width() - 4.0).max(240.0));
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("MERMAID")
                        .size(10.0)
                        .strong()
                        .color(theme.tab_accent.to_color32()),
                );
            });
            ui.add_space(4.0);
            ScrollArea::horizontal()
                .id_salt(egui::Id::new("mermaid_hscroll").with(ui.next_auto_id()))
                .show(ui, |ui| match diagram {
                    MermaidDiagram::Flowchart(fc) => paint_flowchart(ui, fc, theme, zoom),
                    MermaidDiagram::Sequence(seq) => paint_sequence(ui, seq, theme, zoom),
                    MermaidDiagram::Class(cls) => paint_class_diagram(ui, cls, theme, zoom),
                    MermaidDiagram::Pie(pie) => paint_pie(ui, pie, theme, zoom),
                    MermaidDiagram::Unsupported { header, raw } => {
                        ui.colored_label(
                            theme.text_muted.to_color32(),
                            format!("Mermaid diagram preview ({}) — raw source:", header),
                        );
                        ui.monospace(normalize_display_text(raw));
                    }
                });
        });
}

fn paint_flowchart(ui: &mut Ui, fc: &FlowchartDiagram, theme: &NppTheme, zoom: f32) {
    if fc.nodes.is_empty() {
        ui.weak("(empty flowchart)");
        return;
    }

    let z = zoom;
    let lbl_font = FontId::proportional(11.8 * z);
    let edge_font = FontId::proportional(10.6 * z);
    let has_subgraphs = !fc.subgraphs.is_empty();

    // Compute exact per-node bounding box from its measured label & shape so text
    // never overflows circles/diamonds or collides with neighbours.
    let mut node_sizes: HashMap<&str, Vec2> = HashMap::new();
    for n in &fc.nodes {
        let lbl = clean_label(&n.label);
        let tw = text_w(ui, &lbl, lbl_font.clone());
        let lines = lbl.lines().count().max(1) as f32;
        let th = lines * 16.5 * z;
        let sz = match n.shape {
            NodeShape::StartEnd => vec2(24.0 * z, 24.0 * z),
            NodeShape::Circle => {
                let d = (tw.max(th) + 28.0 * z).max(58.0 * z);
                vec2(d, d)
            }
            NodeShape::Diamond => {
                let w = (tw * 1.65 + 42.0 * z).max(112.0 * z);
                let h = (th * 1.7 + 34.0 * z).max(66.0 * z);
                vec2(w, h)
            }
            _ => {
                let w = (tw + 36.0 * z).max(118.0 * z);
                let h = (th + 26.0 * z).max(46.0 * z);
                vec2(w, h)
            }
        };
        node_sizes.insert(n.id.as_str(), sz);
    }

    let horizontal = matches!(fc.dir, FlowDir::LR | FlowDir::RL);
    let max_layer = fc.nodes.iter().map(|n| n.layer).max().unwrap_or(0);

    let sg_extra = if has_subgraphs { 26.0 * z } else { 0.0 };
    let mut gap_x = 72.0 * z + sg_extra;
    let mut gap_y = 70.0 * z + sg_extra;
    for e in &fc.edges {
        if let Some(l) = &e.label {
            let lbl = clean_label(l);
            let lw = text_w(ui, &lbl, edge_font.clone()) + 38.0 * z;
            let lh = (lbl.lines().count().max(1) as f32) * 15.0 * z + 34.0 * z;
            if horizontal {
                gap_x = gap_x.max(lw);
            } else {
                gap_y = gap_y.max(lh);
                gap_x = gap_x.max((lw * 0.65).min(160.0 * z));
            }
        }
    }
    let pad = if has_subgraphs { 56.0 * z } else { 42.0 * z };

    // Group nodes by effective layer and sort by `order`
    let mut layers: Vec<Vec<&crate::core::mermaid::FlowNode>> = vec![Vec::new(); max_layer + 1];
    let mut node_eff_layer: HashMap<&str, usize> = HashMap::new();
    for n in &fc.nodes {
        let eff_layer = match fc.dir {
            FlowDir::BT | FlowDir::RL => max_layer - n.layer,
            _ => n.layer,
        };
        layers[eff_layer].push(n);
        node_eff_layer.insert(n.id.as_str(), eff_layer);
    }
    for l in &mut layers {
        l.sort_by_key(|n| n.order);
    }

    // Per-layer primary-axis thickness and cross-axis total breadth
    let mut layer_primary: Vec<f32> = vec![0.0; max_layer + 1];
    let mut layer_breadth: Vec<f32> = vec![0.0; max_layer + 1];
    for (li, nodes_in_layer) in layers.iter().enumerate() {
        let mut max_p = 46.0 * z;
        let mut sum_b = 0.0_f32;
        for (idx, n) in nodes_in_layer.iter().enumerate() {
            let sz = node_sizes[n.id.as_str()];
            if horizontal {
                max_p = max_p.max(sz.x);
                sum_b += sz.y;
                if idx > 0 {
                    sum_b += gap_y;
                }
            } else {
                max_p = max_p.max(sz.y);
                sum_b += sz.x;
                if idx > 0 {
                    sum_b += gap_x;
                }
            }
        }
        layer_primary[li] = max_p;
        layer_breadth[li] = sum_b;
    }

    // Extra side margin for detoured skip-layer / back-edges
    let has_detour_edge = fc.edges.iter().any(|e| {
        if let (Some(&lf), Some(&lt)) = (node_eff_layer.get(e.from.as_str()), node_eff_layer.get(e.to.as_str())) {
            lf == lt || lt < lf || lt.abs_diff(lf) > 1
        } else {
            false
        }
    });
    let detour_margin = if has_detour_edge { 36.0 * z } else { 0.0 };

    let primary_span: f32 =
        layer_primary.iter().sum::<f32>() + (max_layer as f32) * if horizontal { gap_x } else { gap_y };
    let max_breadth: f32 = layer_breadth.iter().copied().fold(120.0 * z, f32::max);

    let total_w = if horizontal {
        pad * 2.0 + primary_span
    } else {
        pad * 2.0 + max_breadth + detour_margin * 2.0
    };
    let total_h = if horizontal {
        pad * 2.0 + max_breadth + detour_margin * 2.0
    } else {
        pad * 2.0 + primary_span
    };

    let (canvas, _) = ui.allocate_exact_size(vec2(total_w.max(280.0), total_h.max(140.0)), Sense::hover());
    let p = ui.painter_at(canvas);

    let accent = theme.tab_accent.to_color32();
    let fg = theme.editor_fg.to_color32();
    let node_fill = theme.chrome_bg.to_color32();
    let edge_col = theme.editor_fg.to_color32_alpha(185);
    let label_bg = theme.editor_bg.to_color32();

    // Compute exact non-overlapping node rects
    let mut rects: HashMap<&str, Rect> = HashMap::new();
    let mut primary_cursor = if horizontal { canvas.left() + pad } else { canvas.top() + pad };
    for (li, nodes_in_layer) in layers.iter().enumerate() {
        let p_thick = layer_primary[li];
        let b_span = layer_breadth[li];
        let mut cross_cursor = if horizontal {
            canvas.center().y - b_span * 0.5
        } else {
            canvas.center().x - b_span * 0.5
        };
        for n in nodes_in_layer {
            let sz = node_sizes[n.id.as_str()];
            let rect = if horizontal {
                let cx = primary_cursor + p_thick * 0.5;
                let cy = cross_cursor + sz.y * 0.5;
                cross_cursor += sz.y + gap_y;
                Rect::from_center_size(pos2(cx, cy), sz)
            } else {
                let cx = cross_cursor + sz.x * 0.5;
                let cy = primary_cursor + p_thick * 0.5;
                cross_cursor += sz.x + gap_x;
                Rect::from_center_size(pos2(cx, cy), sz)
            };
            rects.insert(n.id.as_str(), rect);
        }
        primary_cursor += p_thick + if horizontal { gap_x } else { gap_y };
    }

    // 1. Subgraph containers behind nodes (with dedicated top header clearance so
    //    the title never overlaps the first node inside the subgraph)
    for sg in &fc.subgraphs {
        let mut bbox: Option<Rect> = None;
        for n in &fc.nodes {
            if n.subgraph.as_deref() == Some(sg.as_str()) {
                if let Some(&r) = rects.get(n.id.as_str()) {
                    bbox = Some(match bbox {
                        Some(b) => b.union(r),
                        None => r,
                    });
                }
            }
        }
        if let Some(b) = bbox {
            let outer = Rect::from_min_max(
                pos2(b.left() - 16.0 * z, b.top() - 28.0 * z),
                pos2(b.right() + 16.0 * z, b.bottom() + 14.0 * z),
            );
            p.rect_filled(outer, 6.0, accent.linear_multiply(0.10));
            p.rect_stroke(outer, 6.0, Stroke::new(1.0_f32, accent));
            p.text(
                pos2(outer.left() + 10.0 * z, outer.top() + 6.0 * z),
                Align2::LEFT_TOP,
                normalize_display_text(sg),
                FontId::proportional(10.5 * z),
                accent,
            );
        }
    }

    // Count parallel/bidirectional edges between the same pair so they separate cleanly
    let mut pair_counts: HashMap<(&str, &str), usize> = HashMap::new();
    for e in &fc.edges {
        let key = if e.from <= e.to {
            (e.from.as_str(), e.to.as_str())
        } else {
            (e.to.as_str(), e.from.as_str())
        };
        *pair_counts.entry(key).or_insert(0) += 1;
    }
    let mut pair_seen: HashMap<(&str, &str), usize> = HashMap::new();

    // Track obstacles (nodes + placed edge labels) to prevent label overlaps
    let node_obstacles: Vec<Rect> = rects.values().map(|r| r.expand(4.0 * z)).collect();
    let mut placed_labels: Vec<Rect> = Vec::new();

    // 2. Edges & Arrowheads
    for (edge_idx, e) in fc.edges.iter().enumerate() {
        let (Some(&r_from), Some(&r_to)) = (rects.get(e.from.as_str()), rects.get(e.to.as_str())) else {
            continue;
        };
        let lf = node_eff_layer.get(e.from.as_str()).copied().unwrap_or(0);
        let lt = node_eff_layer.get(e.to.as_str()).copied().unwrap_or(0);

        let pair_key = if e.from <= e.to {
            (e.from.as_str(), e.to.as_str())
        } else {
            (e.to.as_str(), e.from.as_str())
        };
        let total_pair = pair_counts.get(&pair_key).copied().unwrap_or(1);
        let seen_idx = *pair_seen.entry(pair_key).and_modify(|c| *c += 1).or_insert(0);

        let (p0, p1) = anchor_points(r_from, r_to, horizontal);
        let stroke_w = if e.style == EdgeStyle::ThickArrow { 2.6_f32 } else { 1.5_f32 };
        let stroke = Stroke::new(stroke_w, edge_col);

        // Determine if this edge needs a curved detour (back-edge, skip-layer, same-layer, or parallel)
        let is_back = lt < lf;
        let is_skip = lt.abs_diff(lf) > 1;
        let is_same_layer = lf == lt;
        let d = p1 - p0;
        let len = d.length().max(1.0);
        let perp = Vec2::new(-d.y / len, d.x / len);

        let curve_offset = if is_back || is_skip || is_same_layer {
            let sign = if edge_idx % 2 == 0 { 1.0_f32 } else { -1.0_f32 };
            let base = if is_back {
                44.0 * z
            } else if is_skip {
                38.0 * z
            } else {
                32.0 * z
            };
            sign * (base + (seen_idx as f32) * 18.0 * z)
        } else if total_pair > 1 {
            let centered = seen_idx as f32 - (total_pair as f32 - 1.0) * 0.5;
            centered * 26.0 * z
        } else {
            0.0
        };

        let (mid_pt, arrow_from, arrow_to) = if curve_offset.abs() > 1.0 {
            let ctrl = pos2(
                (p0.x + p1.x) * 0.5 + perp.x * curve_offset,
                (p0.y + p1.y) * 0.5 + perp.y * curve_offset,
            );
            let steps = 16usize;
            let mut pts = Vec::with_capacity(steps + 1);
            for s in 0..=steps {
                let t = s as f32 / steps as f32;
                let omt = 1.0 - t;
                let x = omt * omt * p0.x + 2.0 * omt * t * ctrl.x + t * t * p1.x;
                let y = omt * omt * p0.y + 2.0 * omt * t * ctrl.y + t * t * p1.y;
                pts.push(pos2(x, y));
            }
            if e.style == EdgeStyle::DashedArrow {
                for seg in pts.windows(2) {
                    draw_dashed_line(&p, seg[0], seg[1], stroke, 6.0 * z, 4.0 * z);
                }
            } else {
                p.add(Shape::line(pts.clone(), stroke));
            }
            let mid = pts[steps / 2];
            let prev_end = pts[steps.saturating_sub(1)];
            (mid, prev_end, p1)
        } else {
            if e.style == EdgeStyle::DashedArrow {
                draw_dashed_line(&p, p0, p1, stroke, 6.0 * z, 4.0 * z);
            } else {
                p.line_segment([p0, p1], stroke);
            }
            (pos2((p0.x + p1.x) * 0.5, (p0.y + p1.y) * 0.5), p0, p1)
        };

        if !matches!(e.style, EdgeStyle::SolidLine) {
            draw_arrowhead(&p, arrow_from, arrow_to, edge_col, 8.0 * z);
        }
        if e.style == EdgeStyle::BiArrow {
            draw_arrowhead(&p, arrow_to, p0, edge_col, 8.0 * z);
        }

        if let Some(ref lbl) = e.label {
            let lbl = clean_label(lbl);
            let w = text_w(ui, &lbl, edge_font.clone()).max(16.0 * z) + 14.0;
            let h = (lbl.lines().count().max(1) as f32) * 14.5 * z + 6.0;
            let dir_n = d / len;
            let pill = find_free_label_rect(mid_pt, vec2(w, h), dir_n, perp, &node_obstacles, &placed_labels, z);
            placed_labels.push(pill.expand(2.0 * z));
            p.rect_filled(pill, 4.0, label_bg);
            p.rect_stroke(pill, 4.0, Stroke::new(0.8_f32, theme.border_color.to_color32()));
            p.text(pill.center(), Align2::CENTER_CENTER, lbl, edge_font.clone(), fg);
        }
    }

    // 3. Nodes
    for n in &fc.nodes {
        let Some(&r) = rects.get(n.id.as_str()) else {
            continue;
        };
        let stroke = Stroke::new(1.5_f32, accent);
        match n.shape {
            NodeShape::StartEnd => {
                p.circle_filled(r.center(), r.width() * 0.42, accent);
                p.circle_stroke(r.center(), r.width() * 0.50, Stroke::new(1.3_f32, fg));
            }
            NodeShape::Rect => {
                p.rect_filled(r, 3.0, node_fill);
                p.rect_stroke(r, 3.0, stroke);
            }
            NodeShape::Rounded => {
                p.rect_filled(r, 10.0 * z, node_fill);
                p.rect_stroke(r, 10.0 * z, stroke);
            }
            NodeShape::Stadium => {
                p.rect_filled(r, r.height() * 0.5, node_fill);
                p.rect_stroke(r, r.height() * 0.5, stroke);
            }
            NodeShape::Circle => {
                p.circle_filled(r.center(), r.width() * 0.5, node_fill);
                p.circle_stroke(r.center(), r.width() * 0.5, stroke);
            }
            NodeShape::Diamond => {
                let pts = vec![
                    pos2(r.center().x, r.top()),
                    pos2(r.right(), r.center().y),
                    pos2(r.center().x, r.bottom()),
                    pos2(r.left(), r.center().y),
                ];
                p.add(Shape::convex_polygon(pts, node_fill, stroke));
            }
            NodeShape::Database => {
                p.rect_filled(r, 6.0 * z, node_fill);
                p.rect_stroke(r, 6.0 * z, stroke);
                p.line_segment(
                    [pos2(r.left() + 4.0, r.top() + 8.0 * z), pos2(r.right() - 4.0, r.top() + 8.0 * z)],
                    Stroke::new(1.0_f32, accent),
                );
            }
            NodeShape::Subroutine => {
                p.rect_filled(r, 2.0, node_fill);
                p.rect_stroke(r, 2.0, stroke);
                p.line_segment([pos2(r.left() + 8.0 * z, r.top()), pos2(r.left() + 8.0 * z, r.bottom())], stroke);
                p.line_segment([pos2(r.right() - 8.0 * z, r.top()), pos2(r.right() - 8.0 * z, r.bottom())], stroke);
            }
        }
        if !n.label.is_empty() {
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                clean_label(&n.label),
                lbl_font.clone(),
                fg,
            );
        }
    }
}

fn find_free_label_rect(
    center: Pos2,
    size: Vec2,
    dir: Vec2,
    perp: Vec2,
    node_obstacles: &[Rect],
    placed_labels: &[Rect],
    z: f32,
) -> Rect {
    let candidates: [(f32, f32); 11] = [
        (0.0, 0.0),
        (0.0, 1.0),
        (0.0, -1.0),
        (1.0, 0.0),
        (-1.0, 0.0),
        (0.0, 2.0),
        (0.0, -2.0),
        (1.0, 1.0),
        (-1.0, -1.0),
        (1.5, -1.0),
        (-1.5, 1.0),
    ];
    let step_perp = size.y + 8.0 * z;
    let step_dir = size.x * 0.55 + 10.0 * z;
    for (td, tp) in candidates {
        let c = center + dir * (td * step_dir) + perp * (tp * step_perp);
        let r = Rect::from_center_size(c, size);
        let hits_node = node_obstacles.iter().any(|o| o.intersects(r));
        let hits_lbl = placed_labels.iter().any(|o| o.intersects(r));
        if !hits_node && !hits_lbl {
            return r;
        }
    }
    Rect::from_center_size(center, size)
}

fn paint_sequence(ui: &mut Ui, seq: &SequenceDiagram, theme: &NppTheme, zoom: f32) {
    if seq.participants.is_empty() {
        ui.weak("(empty sequenceDiagram)");
        return;
    }
    let z = zoom;
    let part_font = FontId::proportional(11.5 * z);
    let msg_font = FontId::proportional(11.0 * z);
    let note_font = FontId::proportional(10.6 * z);
    let loop_w = 36.0 * z;

    let mut box_w = 118.0 * z;
    let mut box_h = 36.0 * z;
    for part in &seq.participants {
        let lbl = clean_label(&part.label);
        box_w = box_w.max(text_w(ui, &lbl, part_font.clone()) + 28.0 * z);
        let lines = lbl.lines().count().max(1) as f32;
        box_h = box_h.max(lines * 15.5 * z + 18.0 * z);
    }

    let idx: HashMap<&str, usize> = seq
        .participants
        .iter()
        .enumerate()
        .map(|(i, q)| (q.id.as_str(), i))
        .collect();
    let last_part_idx = seq.participants.len().saturating_sub(1);

    let mut col_w = box_w + 34.0 * z;
    let mut extra_right_w = 0.0_f32;
    let mut row_heights: Vec<f32> = Vec::with_capacity(seq.messages.len());

    for m in &seq.messages {
        let lbl = clean_label(&m.label);
        let lines = lbl.lines().count().max(1) as f32;
        let lw = text_w(ui, &lbl, if m.is_note { note_font.clone() } else { msg_font.clone() });

        if m.is_note {
            let nh = lines * 15.5 * z + 18.0 * z;
            row_heights.push((nh + 18.0 * z).max(48.0 * z));
            if idx.get(m.from.as_str()) == Some(&last_part_idx) {
                extra_right_w = extra_right_w.max((lw + 28.0 * z) * 0.5);
            }
            continue;
        }

        let rh = (lines * 15.5 * z + 34.0 * z).max(50.0 * z);
        row_heights.push(rh);

        if let (Some(&a), Some(&b)) = (idx.get(m.from.as_str()), idx.get(m.to.as_str())) {
            if a == b {
                let need = lw + loop_w + 40.0 * z;
                if a == last_part_idx {
                    extra_right_w = extra_right_w.max(need - col_w * 0.5);
                } else {
                    col_w = col_w.max(need);
                }
            } else {
                let d = (a as i32 - b as i32).unsigned_abs() as f32;
                col_w = col_w.max((lw + 46.0 * z) / d);
            }
        }
    }

    let pad = 28.0 * z;
    let body_h: f32 = row_heights.iter().sum::<f32>().max(50.0 * z);
    let total_w = pad * 2.0 + seq.participants.len() as f32 * col_w + extra_right_w.max(0.0);
    let total_h = pad * 2.0 + box_h * 2.0 + body_h + 24.0 * z;

    let (canvas, _) = ui.allocate_exact_size(vec2(total_w.max(280.0), total_h.max(160.0)), Sense::hover());
    let p = ui.painter_at(canvas);

    let accent = theme.tab_accent.to_color32();
    let fg = theme.editor_fg.to_color32();
    let fill = theme.chrome_bg.to_color32();
    let label_bg = theme.editor_bg.to_color32();
    let line_col = theme.editor_fg.to_color32_alpha(180);

    let mut x_map: HashMap<&str, f32> = HashMap::new();
    let top_y = canvas.top() + pad;
    let bot_y = canvas.bottom() - pad - box_h;

    for (i, part) in seq.participants.iter().enumerate() {
        let cx = canvas.left() + pad + col_w * (i as f32 + 0.5);
        x_map.insert(part.id.as_str(), cx);

        // Lifeline
        draw_dashed_line(
            &p,
            pos2(cx, top_y + box_h),
            pos2(cx, bot_y),
            Stroke::new(1.1_f32, theme.border_color.to_color32()),
            5.0 * z,
            4.0 * z,
        );

        // Top & bottom participant boxes
        for y in [top_y, bot_y] {
            let r = Rect::from_center_size(pos2(cx, y + box_h * 0.5), vec2(box_w, box_h));
            p.rect_filled(r, if part.is_actor { 16.0 * z } else { 5.0 * z }, fill);
            p.rect_stroke(r, if part.is_actor { 16.0 * z } else { 5.0 * z }, Stroke::new(1.4_f32, accent));
            p.text(r.center(), Align2::CENTER_CENTER, clean_label(&part.label), part_font.clone(), fg);
        }
    }

    let mut cur_y = top_y + box_h + 12.0 * z;
    for (i, msg) in seq.messages.iter().enumerate() {
        let rh = row_heights.get(i).copied().unwrap_or(50.0 * z);
        let y = cur_y + rh * 0.55;
        cur_y += rh;

        let (Some(&x0), Some(&x1)) = (x_map.get(msg.from.as_str()), x_map.get(msg.to.as_str())) else {
            continue;
        };

        if msg.is_note {
            let nlbl = clean_label(&msg.label);
            let nw = (text_w(ui, &nlbl, note_font.clone()) + 22.0 * z).max(84.0 * z);
            let nh = (nlbl.lines().count().max(1) as f32) * 15.5 * z + 14.0 * z;
            let ncx = x0.clamp(
                canvas.left() + nw * 0.5 + 4.0,
                (canvas.right() - nw * 0.5 - 4.0).max(canvas.left() + nw * 0.5 + 4.0),
            );
            let nr = Rect::from_center_size(pos2(ncx, y), vec2(nw, nh));
            p.rect_filled(nr, 3.0, theme.brace_bg.to_color32_alpha(180));
            p.rect_stroke(nr, 3.0, Stroke::new(1.0_f32, accent));
            p.text(nr.center(), Align2::CENTER_CENTER, nlbl, note_font.clone(), fg);
            continue;
        }

        if (x0 - x1).abs() < 1.0 {
            // Self-message loop
            let loop_h = 20.0 * z;
            let pts = vec![
                pos2(x0, y - loop_h * 0.5),
                pos2(x0 + loop_w, y - loop_h * 0.5),
                pos2(x0 + loop_w, y + loop_h * 0.5),
                pos2(x0, y + loop_h * 0.5),
            ];
            p.add(Shape::line(pts, Stroke::new(1.4_f32, line_col)));
            draw_arrowhead(&p, pos2(x0 + loop_w, y + loop_h * 0.5), pos2(x0, y + loop_h * 0.5), line_col, 7.0 * z);
            let lbl = clean_label(&msg.label);
            let lw = text_w(ui, &lbl, msg_font.clone()) + 10.0;
            let lh = (lbl.lines().count().max(1) as f32) * 15.0 * z + 4.0;
            let pill = Rect::from_min_size(pos2(x0 + loop_w + 4.0, y - lh * 0.5), vec2(lw, lh));
            p.rect_filled(pill, 3.0, label_bg.linear_multiply(0.92));
            p.text(pos2(pill.left() + 5.0, y), Align2::LEFT_CENTER, lbl, msg_font.clone(), fg);
        } else {
            let p0 = pos2(x0, y);
            let p1 = pos2(x1, y);
            let st = Stroke::new(1.5_f32, line_col);
            if msg.dashed {
                draw_dashed_line(&p, p0, p1, st, 6.0 * z, 4.0 * z);
            } else {
                p.line_segment([p0, p1], st);
            }
            draw_arrowhead(&p, p0, p1, line_col, 8.0 * z);
            let lbl = clean_label(&msg.label);
            if !lbl.is_empty() {
                let lw = text_w(ui, &lbl, msg_font.clone()) + 12.0;
                let lh = (lbl.lines().count().max(1) as f32) * 15.0 * z + 4.0;
                let label_pos = pos2((x0 + x1) * 0.5, y - lh * 0.5 - 4.0 * z);
                let pill = Rect::from_center_size(label_pos, vec2(lw, lh));
                p.rect_filled(pill, 3.0, label_bg);
                p.text(label_pos, Align2::CENTER_CENTER, lbl, msg_font.clone(), fg);
            }
        }
    }
}

fn paint_class_diagram(ui: &mut Ui, cls: &ClassDiagram, theme: &NppTheme, zoom: f32) {
    if cls.classes.is_empty() {
        ui.weak("(empty class/ER diagram)");
        return;
    }
    let z = zoom;
    let cols = (cls.classes.len() as f32).sqrt().ceil().max(1.0) as usize;
    let mono = FontId::monospace(10.5 * z);
    let rel_font = FontId::proportional(10.5 * z);
    let mut card_w = 190.0 * z;
    for c in &cls.classes {
        card_w = card_w.max(text_w(ui, &c.name, FontId::proportional(12.0 * z)) + 28.0 * z);
        for a in c.attributes.iter().chain(c.methods.iter()) {
            card_w = card_w.max(text_w(ui, a, mono.clone()) + 24.0 * z);
        }
    }
    let mut gap = 72.0 * z;
    for rel in &cls.relations {
        if let Some(ref lbl) = rel.label {
            let lw = text_w(ui, &clean_label(lbl), rel_font.clone()) + 34.0 * z;
            gap = gap.max(lw.min(180.0 * z));
        }
    }
    let pad = 28.0 * z;
    let line_h = 17.5 * z;

    let card_heights: Vec<f32> = cls
        .classes
        .iter()
        .map(|c| {
            let rows = c.attributes.len() + c.methods.len();
            (36.0 * z) + (rows as f32 * line_h) + 16.0 * z
        })
        .collect();
    let max_card_h = card_heights.iter().copied().fold(78.0 * z, f32::max);
    let num_rows = (cls.classes.len() + cols - 1) / cols;

    let total_w = pad * 2.0 + cols as f32 * card_w + cols.saturating_sub(1) as f32 * gap;
    let total_h = pad * 2.0 + num_rows as f32 * max_card_h + num_rows.saturating_sub(1) as f32 * gap;

    let (canvas, _) = ui.allocate_exact_size(vec2(total_w.max(280.0), total_h.max(140.0)), Sense::hover());
    let p = ui.painter_at(canvas);
    let accent = theme.tab_accent.to_color32();
    let fg = theme.editor_fg.to_color32();
    let fill = theme.chrome_bg.to_color32();
    let border = theme.border_color.to_color32();
    let label_bg = theme.editor_bg.to_color32();

    let mut rects: HashMap<&str, Rect> = HashMap::new();
    for (i, c) in cls.classes.iter().enumerate() {
        let col = i % cols;
        let row = i / cols;
        let x = canvas.left() + pad + col as f32 * (card_w + gap);
        let y = canvas.top() + pad + row as f32 * (max_card_h + gap);
        rects.insert(c.name.as_str(), Rect::from_min_size(pos2(x, y), vec2(card_w, card_heights[i])));
    }

    let card_obstacles: Vec<Rect> = rects.values().map(|r| r.expand(3.0 * z)).collect();
    let mut placed_labels: Vec<Rect> = Vec::new();

    // Relations behind cards
    for rel in &cls.relations {
        if let (Some(&rf), Some(&rt)) = (rects.get(rel.from.as_str()), rects.get(rel.to.as_str())) {
            let horiz = (rt.center().x - rf.center().x).abs() >= (rt.center().y - rf.center().y).abs();
            let (p0, p1) = anchor_points(rf, rt, horiz);
            p.line_segment([p0, p1], Stroke::new(1.4_f32, theme.editor_fg.to_color32_alpha(165)));
            if let Some(ref lbl) = rel.label {
                let lbl = clean_label(lbl);
                let d = p1 - p0;
                let len = d.length().max(1.0);
                let dir_n = d / len;
                let perp = Vec2::new(-dir_n.y, dir_n.x);
                let mid = pos2((p0.x + p1.x) * 0.5, (p0.y + p1.y) * 0.5);
                let lw = text_w(ui, &lbl, rel_font.clone()) + 12.0;
                let lh = (lbl.lines().count().max(1) as f32) * 14.5 * z + 6.0;
                let pill = find_free_label_rect(mid, vec2(lw, lh), dir_n, perp, &card_obstacles, &placed_labels, z);
                placed_labels.push(pill.expand(2.0 * z));
                p.rect_filled(pill, 4.0, label_bg);
                p.rect_stroke(pill, 4.0, Stroke::new(0.8_f32, border));
                p.text(pill.center(), Align2::CENTER_CENTER, lbl, rel_font.clone(), accent);
            }
        }
    }

    // Class / Entity cards
    for c in &cls.classes {
        let Some(&r) = rects.get(c.name.as_str()) else {
            continue;
        };
        p.rect_filled(r, 4.0, fill);
        p.rect_stroke(r, 4.0, Stroke::new(1.4_f32, accent));
        let hdr_h = 26.0 * z;
        p.rect_filled(
            Rect::from_min_size(r.left_top(), vec2(r.width(), hdr_h)),
            Rounding { nw: 4.0, ne: 4.0, sw: 0.0, se: 0.0 },
            accent.linear_multiply(0.22),
        );
        p.line_segment([pos2(r.left(), r.top() + hdr_h), pos2(r.right(), r.top() + hdr_h)], Stroke::new(1.0_f32, border));
        p.text(
            pos2(r.center().x, r.top() + hdr_h * 0.5),
            Align2::CENTER_CENTER,
            normalize_display_text(&c.name),
            FontId::proportional(12.0 * z),
            fg,
        );

        let mut cy = r.top() + hdr_h + 6.0 * z;
        for a in &c.attributes {
            p.text(
                pos2(r.left() + 8.0, cy),
                Align2::LEFT_TOP,
                normalize_display_text(a),
                FontId::monospace(10.5 * z),
                fg,
            );
            cy += line_h;
        }
        if !c.attributes.is_empty() && !c.methods.is_empty() {
            p.line_segment([pos2(r.left(), cy), pos2(r.right(), cy)], Stroke::new(0.8_f32, border));
            cy += 4.0 * z;
        }
        for m in &c.methods {
            p.text(
                pos2(r.left() + 8.0, cy),
                Align2::LEFT_TOP,
                normalize_display_text(m),
                FontId::monospace(10.5 * z),
                theme.function.fg.to_color32(),
            );
            cy += line_h;
        }
    }
}

fn paint_pie(ui: &mut Ui, pie: &PieDiagram, theme: &NppTheme, zoom: f32) {
    let total: f64 = pie.slices.iter().map(|s| s.value).sum();
    if total <= 0.0 {
        ui.weak("(empty pie chart)");
        return;
    }
    let z = zoom;
    let fg = theme.editor_fg.to_color32();
    if !pie.title.is_empty() {
        ui.label(RichText::new(normalize_display_text(&pie.title)).strong().size(13.5 * z).color(fg));
        ui.add_space(4.0);
    }

    let palette = [
        Color32::from_rgb(76, 178, 128),
        Color32::from_rgb(86, 156, 224),
        Color32::from_rgb(235, 148, 72),
        Color32::from_rgb(176, 124, 238),
        Color32::from_rgb(235, 98, 114),
        Color32::from_rgb(232, 204, 88),
        Color32::from_rgb(78, 206, 204),
    ];

    let radius = 78.0 * z;
    let mut legend_w = 180.0 * z;
    for sl in &pie.slices {
        let txt = format!("{} ({:.1}%)", sl.label, sl.value / total * 100.0);
        legend_w = legend_w.max(text_w(ui, &txt, FontId::proportional(11.5 * z)) + 40.0 * z);
    }
    let total_w = radius * 2.0 + 48.0 * z + legend_w;
    let total_h = (radius * 2.0 + 32.0 * z).max(pie.slices.len() as f32 * 26.0 * z + 32.0 * z);

    let (canvas, _) = ui.allocate_exact_size(vec2(total_w, total_h), Sense::hover());
    let p = ui.painter_at(canvas);
    let center = pos2(canvas.left() + radius + 14.0 * z, canvas.center().y);

    let mut angle = -std::f32::consts::FRAC_PI_2;
    for (i, sl) in pie.slices.iter().enumerate() {
        let frac = (sl.value / total) as f32;
        let sweep = frac * std::f32::consts::TAU;
        let col = palette[i % palette.len()];

        let steps = ((sweep / 0.12).ceil() as usize).max(3);
        let mut pts = Vec::with_capacity(steps + 2);
        pts.push(center);
        for s in 0..=steps {
            let a = angle + sweep * (s as f32 / steps as f32);
            pts.push(pos2(center.x + a.cos() * radius, center.y + a.sin() * radius));
        }
        // Triangle fan: correct for slices larger than 180° (a convex polygon is not).
        let mut mesh = egui::Mesh::default();
        for pt in &pts {
            mesh.colored_vertex(*pt, col);
        }
        for k in 1..pts.len().saturating_sub(1) {
            mesh.add_triangle(0, k as u32, (k + 1) as u32);
        }
        p.add(Shape::mesh(mesh));
        p.add(Shape::closed_line(pts.clone(), Stroke::new(1.2_f32, theme.editor_bg.to_color32())));
        angle += sweep;

        // Legend row
        let lx = center.x + radius + 28.0 * z;
        let ly = canvas.top() + 20.0 * z + i as f32 * 26.0 * z;
        p.rect_filled(Rect::from_min_size(pos2(lx, ly), vec2(12.0 * z, 12.0 * z)), 2.5, col);
        p.text(
            pos2(lx + 18.0 * z, ly + 6.0 * z),
            Align2::LEFT_CENTER,
            format!("{} ({:.1}%)", normalize_display_text(&sl.label), frac * 100.0),
            FontId::proportional(11.5 * z),
            fg,
        );
    }
}

/// Convert Mermaid `<br>` line breaks into real newlines.
fn clean_label(s: &str) -> String {
    let mut out = s.to_string();
    for br in ["<br/>", "<br />", "<br>", "<BR/>", "<BR>"] {
        out = out.replace(br, "\n");
    }
    normalize_display_text(&out).into_owned()
}

/// Widest line of `s` (in points) when laid out with `font`.
fn text_w(ui: &Ui, s: &str, font: FontId) -> f32 {
    normalize_display_text(s).lines()
        .map(|l| {
            ui.fonts(|f| f.layout_no_wrap(l.to_string(), font.clone(), Color32::WHITE).size().x)
        })
        .fold(0.0_f32, f32::max)
}

fn anchor_points(from: Rect, to: Rect, horizontal: bool) -> (Pos2, Pos2) {
    if horizontal {
        if to.center().x >= from.center().x {
            (pos2(from.right(), from.center().y), pos2(to.left(), to.center().y))
        } else {
            (pos2(from.left(), from.center().y), pos2(to.right(), to.center().y))
        }
    } else if to.center().y >= from.center().y {
        (pos2(from.center().x, from.bottom()), pos2(to.center().x, to.top()))
    } else {
        (pos2(from.center().x, from.top()), pos2(to.center().x, to.bottom()))
    }
}

fn draw_arrowhead(p: &Painter, from: Pos2, to: Pos2, color: Color32, size: f32) {
    let d = to - from;
    let len = d.length();
    if len < 1.0 {
        return;
    }
    let dir = d / len;
    let perp = Vec2::new(-dir.y, dir.x);
    let base = to - dir * size;
    let pts = vec![to, base + perp * (size * 0.48), base - perp * (size * 0.48)];
    p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

fn draw_dashed_line(p: &Painter, a: Pos2, b: Pos2, stroke: Stroke, dash: f32, gap: f32) {
    let d = b - a;
    let len = d.length();
    if len < 1.0 {
        return;
    }
    let dir = d / len;
    let mut dist = 0.0;
    while dist < len {
        let end = (dist + dash).min(len);
        p.line_segment([a + dir * dist, a + dir * end], stroke);
        dist += dash + gap;
    }
}

/// Export Markdown + Mermaid source as a standalone styled HTML file (with Mermaid JS support in browsers).
pub fn export_markdown_mermaid_html(source: &str, title: &str, theme: &NppTheme) -> String {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);

    let bg = format!("#{}", theme.editor_bg.to_hex());
    let fg = format!("#{}", theme.editor_fg.to_hex());
    let accent = format!("#{}", theme.tab_accent.to_hex());
    let card = format!("#{}", theme.chrome_bg.to_hex());
    let border = format!("#{}", theme.border_color.to_hex());
    let mmd_theme = if theme.is_dark { "dark" } else { "default" };

    let body = if !source.contains("```") && looks_like_mermaid(source) {
        format!("<div class=\"mermaid\">{}</div>", escape_html(source))
    } else {
        // Convert markdown via pulldown-cmark HTML-ish emitter, turning ```mermaid into <div class="mermaid">
        let mut out = String::new();
        let mut in_mmd = false;
        let mut in_code = false;
        let mut buf = String::new();
        for ev in Parser::new_ext(source, opts) {
            match ev {
                Event::Start(Tag::Heading { level, .. }) => out.push_str(&format!("<h{}>", level as u8)),
                Event::End(TagEnd::Heading(level)) => out.push_str(&format!("</h{}>\n", level as u8)),
                Event::Start(Tag::Paragraph) => out.push_str("<p>"),
                Event::End(TagEnd::Paragraph) => out.push_str("</p>\n"),
                Event::Start(Tag::Strong) => out.push_str("<strong>"),
                Event::End(TagEnd::Strong) => out.push_str("</strong>"),
                Event::Start(Tag::Emphasis) => out.push_str("<em>"),
                Event::End(TagEnd::Emphasis) => out.push_str("</em>"),
                Event::Start(Tag::List(None)) => out.push_str("<ul>\n"),
                Event::End(TagEnd::List(false)) => out.push_str("</ul>\n"),
                Event::Start(Tag::List(Some(_))) => out.push_str("<ol>\n"),
                Event::End(TagEnd::List(true)) => out.push_str("</ol>\n"),
                Event::Start(Tag::Item) => out.push_str("<li>"),
                Event::End(TagEnd::Item) => out.push_str("</li>\n"),
                Event::Start(Tag::BlockQuote(_)) => out.push_str("<blockquote>"),
                Event::End(TagEnd::BlockQuote(_)) => out.push_str("</blockquote>\n"),
                Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => {
                    let l = info.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
                    buf.clear();
                    if l == "mermaid" || l == "mmd" {
                        in_mmd = true;
                    } else {
                        in_code = true;
                    }
                }
                Event::Start(Tag::CodeBlock(CodeBlockKind::Indented)) => {
                    buf.clear();
                    in_code = true;
                }
                Event::End(TagEnd::CodeBlock) => {
                    if in_mmd {
                        out.push_str(&format!("<div class=\"mermaid\">{}</div>\n", escape_html(&buf)));
                        in_mmd = false;
                    } else if in_code {
                        out.push_str(&format!("<pre><code>{}</code></pre>\n", escape_html(&buf)));
                        in_code = false;
                    }
                }
                Event::Text(t) => {
                    if in_mmd || in_code {
                        buf.push_str(&t);
                    } else {
                        out.push_str(&escape_html(&t));
                    }
                }
                Event::Code(c) => out.push_str(&format!("<code>{}</code>", escape_html(&c))),
                Event::Rule => out.push_str("<hr/>\n"),
                Event::SoftBreak => out.push('\n'),
                Event::HardBreak => out.push_str("<br/>\n"),
                _ => {}
            }
        }
        out
    };

    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>{title}</title>\
        <style>body{{background:{bg};color:{fg};font-family:-apple-system,BlinkMacSystemFont,sans-serif;\
        max-width:920px;margin:32px auto;padding:0 24px;line-height:1.65;}}\
        h1,h2{{color:{accent};border-bottom:1px solid {border};padding-bottom:6px;}}\
        pre,code{{background:{card};border-radius:4px;font-family:Menlo,monospace;}}\
        pre{{padding:14px;overflow-x:auto;border:1px solid {border};}}code{{padding:2px 5px;}}\
        blockquote{{border-left:4px solid {accent};margin:12px 0;padding:6px 14px;background:{card};}}\
        .mermaid{{background:{card};padding:16px;border-radius:6px;border:1px solid {border};margin:16px 0;}}</style>\
        <script type=\"module\">import mermaid from 'https://cdn.jsdelivr.net/npm/mermaid@11/dist/mermaid.esm.min.mjs';\
        mermaid.initialize({{startOnLoad:true,theme:'{mmd_theme}'}});</script></head><body>{body}</body></html>",
        title = escape_html(title),
        bg = bg,
        fg = fg,
        accent = accent,
        card = card,
        border = border,
        mmd_theme = mmd_theme,
        body = body,
    )
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
