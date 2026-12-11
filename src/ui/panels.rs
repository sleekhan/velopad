use crate::core::document::NumberRadix;
use crate::core::search::SearchMode;
use crate::core::tools::{compute_diff, format_hex_dump, parse_function_list, DiffTag};
use crate::i18n::{tx, UiLang};
use crate::storage::shortcuts::{save_shortcuts, ShortcutAction, ShortcutCategory, ShortcutMap};
use crate::theme::npp_theme::{save_theme_xml, NppColor, NppTheme, NppTokenStyle};
use crate::ui::app::{FindDialogTab, VeloPadApp};
use crate::ui::fonts::{configure_fonts, monospace_font_names, SYSTEM_FONT_LABEL};
use egui::{Color32, RichText, ScrollArea, Sense, Vec2};
use std::path::{Path, PathBuf};

/// Translate an English template containing `{0}`, `{1}`… placeholders and substitute `args`.
/// Standard dialog window: centred by default (egui remembers the last position once moved).
fn dlg_window<'a>(ctx: &egui::Context, title: impl ToString) -> egui::Window<'a> {
    let c = ctx.screen_rect().center();
    egui::Window::new(RichText::new(title.to_string()).size(13.0).strong())
        .collapsible(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(c)
}

fn txf(lang: UiLang, en: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    let mut s = tx(lang, en).to_string();
    for (i, a) in args.iter().enumerate() {
        s = s.replace(&format!("{{{}}}", i), &a.to_string());
    }
    s
}

fn color_edit_npp(ui: &mut egui::Ui, c: &mut NppColor) -> bool {
    let mut c32 = c.to_color32();
    let changed = ui.color_edit_button_srgba(&mut c32).changed();
    if changed {
        *c = NppColor::from_color32(c32);
    }
    changed
}

fn token_style_row(ui: &mut egui::Ui, label: &str, tok: &mut NppTokenStyle) -> bool {
    let mut changed = false;
    ui.label(label);
    changed |= color_edit_npp(ui, &mut tok.fg);
    changed |= ui.checkbox(&mut tok.bold, "B").changed();
    changed |= ui.checkbox(&mut tok.italic, "I").changed();
    changed |= ui.checkbox(&mut tok.underline, "U").changed();
    ui.end_row();
    changed
}

pub fn render_left_panels(app: &mut VeloPadApp, ctx: &egui::Context) {
    let lang = app.ui_lang();
    if !app.settings.show_folder_panel && !app.settings.show_doc_list_panel {
        return;
    }

    let tr = app.t();
    let chrome_bg = app.active_theme().chrome_bg.to_color32();
    let border = app.active_theme().border_color.to_color32();
    let accent = app.active_theme().tab_accent.to_color32();
    let muted = app.active_theme().text_muted.to_color32();

    let max_left_w = (ctx.screen_rect().width() * 0.45).max(220.0);
    let left_w = app.left_panel_width.clamp(170.0, max_left_w);

    egui::SidePanel::left("left_workspace_panel")
        .frame(
            egui::Frame::none()
                .fill(chrome_bg)
                .inner_margin(egui::Margin {
                    left: 8.0,
                    right: 6.0,
                    top: 6.0,
                    bottom: 6.0,
                }),
        )
        .show_separator_line(false)
        .resizable(false)
        .exact_width(left_w)
        .show(ctx, |ui| {
            if app.settings.show_folder_panel {
                ui.horizontal(|ui| {
                    ui.strong(tr.panel_workspace);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("x").clicked() {
                            app.settings.show_folder_panel = false;
                        }
                        if ui.small_button(tr.btn_open_folder).clicked() {
                            app.open_folder_dialog();
                        }
                    });
                });
                ui.add_space(3.0);
                ui.add(
                    egui::TextEdit::singleline(&mut app.workspace_filter)
                        .desired_width(f32::INFINITY)
                        .hint_text(tx(lang, "Filter files...")),
                );
                ui.add_space(4.0);
                ui.separator();

                let root = app.settings.workspace_root.clone();
                let mut file_to_open: Option<PathBuf> = None;

                let tree_h = if app.settings.show_doc_list_panel {
                    (ui.available_height() * 0.62).max(80.0)
                } else {
                    ui.available_height().max(80.0)
                };
                ScrollArea::both()
                    .id_salt("workspace_tree_scroll")
                    .auto_shrink([false, false])
                    .max_width(ui.available_width())
                    .max_height(tree_h)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        if let Some(root_path) = root {
                            let filter = app.workspace_filter.to_lowercase();
                            render_dir_tree(ui, &root_path, &filter, 0, accent, muted, &mut file_to_open);
                        } else {
                            ui.add_space(8.0);
                            ui.colored_label(muted, tx(lang, "No folder opened."));
                            ui.add_space(4.0);
                            if ui.button(tx(lang, "Open Folder...")).clicked() {
                                app.open_folder_dialog();
                            }
                        }
                    });

                if let Some(path) = file_to_open {
                    app.open_file_path(&path);
                }
            }

            if app.settings.show_folder_panel && app.settings.show_doc_list_panel {
                ui.separator();
            }

            if app.settings.show_doc_list_panel {
                ui.horizontal(|ui| {
                    ui.strong(tr.panel_documents);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("x").clicked() {
                            app.settings.show_doc_list_panel = false;
                        }
                    });
                });
                ui.separator();
                let mut select_idx: Option<(usize, usize)> = None;
                let leaf_ids = app.split_tree.leaf_ids();
                let show_pane_headers = leaf_ids.len() > 1;
                ScrollArea::vertical()
                    .id_salt("doc_list_scroll")
                    .auto_shrink([false, false])
                    .max_width(ui.available_width())
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        for (p_ord, pane_id) in leaf_ids.iter().enumerate() {
                            if let Some(pane) = app.pane_by_id(*pane_id) {
                                if show_pane_headers {
                                    if p_ord > 0 {
                                        ui.separator();
                                    }
                                    ui.colored_label(
                                        muted,
                                        format!("{} {}", tx(lang, "Pane"), p_ord + 1),
                                    );
                                }
                                for (i, doc) in pane.docs.iter().enumerate() {
                                    let is_active =
                                        app.active_pane_id == *pane_id && i == pane.active;
                                    let marker = if doc.is_dirty { "* " } else { "  " };
                                    let label = format!("{}{}", marker, doc.title);
                                    if ui.selectable_label(is_active, label).clicked() {
                                        select_idx = Some((*pane_id, i));
                                    }
                                }
                            }
                        }
                    });
                if let Some((pane_id, idx)) = select_idx {
                    app.focus_doc(pane_id, idx);
                }
            }
        });

    // Dedicated non-overlapping splitter strip for left panel (zero hover flicker)
    egui::SidePanel::left("left_workspace_splitter")
        .frame(egui::Frame::none().fill(chrome_bg))
        .show_separator_line(false)
        .resizable(false)
        .exact_width(5.0)
        .show(ctx, |ui| {
            let rect = ui.available_rect_before_wrap();
            let resp = ui.interact(rect, ui.id().with("drag"), Sense::click_and_drag());
            let active = resp.hovered() || resp.dragged();
            if active {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if resp.dragged() {
                app.left_panel_width =
                    (app.left_panel_width + resp.drag_delta().x).clamp(170.0, max_left_w);
            } else if resp.double_clicked() {
                app.left_panel_width = 235.0;
            }
            let cx = rect.center().x;
            let stroke = if active {
                egui::Stroke::new(2.0_f32, accent)
            } else {
                egui::Stroke::new(1.0_f32, border)
            };
            ui.painter()
                .line_segment([egui::pos2(cx, rect.top()), egui::pos2(cx, rect.bottom())], stroke);
        });
}

fn render_dir_tree(
    ui: &mut egui::Ui,
    dir: &Path,
    filter: &str,
    depth: usize,
    accent: Color32,
    muted: Color32,
    clicked_file: &mut Option<PathBuf>,
) {
    if depth > 6 {
        return;
    }
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return;
    };
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for entry in read_dir.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name == "target" || name == "node_modules" {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            dirs.push((name, path));
        } else if filter.is_empty() || name.to_lowercase().contains(filter) {
            files.push((name, path));
        }
    }
    dirs.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    files.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));

    for (name, path) in dirs {
        let id = ui.make_persistent_id(&path);
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, depth == 0)
            .show_header(ui, |ui| {
                ui.label(RichText::new(format!("{}/", name)).strong().color(accent));
            })
            .body(|ui| {
                render_dir_tree(ui, &path, filter, depth + 1, accent, muted, clicked_file);
            });
    }

    for (name, path) in files {
        if ui
            .selectable_label(false, &name)
            .on_hover_text(path.display().to_string())
            .clicked()
        {
            *clicked_file = Some(path);
        }
    }
}

pub fn render_right_panels(app: &mut VeloPadApp, ctx: &egui::Context) {
    let any_right = app.settings.show_minimap
        || app.settings.show_function_list
        || app.settings.show_clipboard_panel
        || app.settings.show_ascii_panel;
    if !any_right {
        return;
    }

    let tr = app.t();
    let lang = app.ui_lang();
    let theme = app.active_theme().clone();
    let default_w = if app.settings.show_function_list
        || app.settings.show_clipboard_panel
        || app.settings.show_ascii_panel
    {
        220.0
    } else {
        112.0
    };

    let max_right_w = (ctx.screen_rect().width() * 0.48).max(240.0);
    let right_w = app.right_panel_width.clamp(110.0, max_right_w);

    egui::SidePanel::right("right_tools_panel")
        .frame(
            egui::Frame::none()
                .fill(theme.chrome_bg.to_color32())
                .inner_margin(egui::Margin {
                    left: 6.0,
                    right: 6.0,
                    top: 6.0,
                    bottom: 6.0,
                }),
        )
        .show_separator_line(false)
        .resizable(false)
        .exact_width(right_w)
        .show(ctx, |ui| {
            let mut has_section_above = false;
            // Document Map / Minimap
            if app.settings.show_minimap {
                has_section_above = true;
                ui.horizontal(|ui| {
                    ui.small(RichText::new(tr.panel_map).strong().color(theme.text_muted.to_color32()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("x").clicked() {
                            app.settings.show_minimap = false;
                        }
                    });
                });
                ui.add_space(3.0);

                let (lines_preview, cur_line, total_lines) = {
                    let doc = app.active_doc();
                    let cur = doc.display_cursor_line_col().0;
                    let total = doc.display_line_count().max(1);
                    let mut preview = Vec::new();
                    if doc.is_large_file() && !doc.line_starts_cache.is_empty() {
                        let step = (total / 260).max(1);
                        let bytes = doc.text.as_bytes();
                        let mut i = 0;
                        while i < total {
                            let s = doc.line_starts_cache[i];
                            let e = if i + 1 < total {
                                doc.line_starts_cache[i + 1].saturating_sub(1)
                            } else {
                                bytes.len()
                            };
                            let slice = &bytes[s..e.min(s + 200)];
                            let indent = slice.iter().take_while(|&&b| b == b' ' || b == b'\t').count();
                            let len = slice.len().saturating_sub(indent);
                            let has_bm = doc.bookmarks.contains(&i);
                            preview.push((i + 1, indent, len, has_bm));
                            i += step;
                        }
                    } else {
                        let step = (total / 260).max(1);
                        for (i, line) in doc.text.split('\n').enumerate() {
                            if i % step == 0 {
                                let indent = line.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
                                let len = line.trim().len();
                                let has_bm = doc.bookmarks.contains(&i);
                                preview.push((i + 1, indent, len, has_bm));
                            }
                        }
                    }
                    (preview, cur, total)
                };

                let map_h = if app.settings.show_function_list
                    || app.settings.show_clipboard_panel
                    || app.settings.show_ascii_panel
                {
                    175.0
                } else {
                    (ui.available_height() - 6.0).max(140.0)
                };

                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), map_h), Sense::click_and_drag());
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 3.0, theme.editor_bg.to_color32());
                painter.rect_stroke(rect, 3.0, egui::Stroke::new(1.0_f32, theme.border_color.to_color32()));

                let map_top = rect.top() + 3.0;
                let avail_map_h = (rect.height() - 6.0).max(1.0);
                let n_rows = lines_preview.len().max(1) as f32;
                let row_h = (avail_map_h / n_rows).clamp(1.5, 3.0);
                let content_h = (n_rows * row_h).min(avail_map_h).max(1.0);

                for (idx, (line_no, indent, len, has_bm)) in lines_preview.iter().enumerate() {
                    let y = map_top + (idx as f32) * row_h;
                    if y > map_top + content_h {
                        break;
                    }
                    let x0 = rect.left() + 4.0 + (*indent as f32 * 1.4).min(rect.width() * 0.45);
                    let w = (*len as f32 * 1.15).min(rect.right() - x0 - 4.0);
                    if w > 0.5 {
                        let col = if *has_bm {
                            Color32::from_rgb(70, 175, 255)
                        } else if *line_no == cur_line {
                            theme.tab_accent.to_color32()
                        } else {
                            theme.editor_fg.to_color32_alpha(105)
                        };
                        painter.rect_filled(
                            egui::Rect::from_min_size(egui::pos2(x0, y), Vec2::new(w, (row_h - 0.5).max(1.0))),
                            0.0,
                            col,
                        );
                    }
                }

                // Current cursor viewport band — mapped strictly to the drawn map content height
                let cur_frac = if total_lines <= 1 {
                    0.0
                } else {
                    ((cur_line.saturating_sub(1) as f32) / (total_lines - 1) as f32).clamp(0.0, 1.0)
                };
                let band_h = (row_h * 6.0).clamp(8.0, 20.0).min(content_h);
                let band_y = map_top + cur_frac * (content_h - band_h).max(0.0);
                painter.rect_filled(
                    egui::Rect::from_min_size(egui::pos2(rect.left() + 1.0, band_y), Vec2::new(rect.width() - 2.0, band_h)),
                    0.0,
                    theme.tab_accent.to_color32_alpha(45),
                );

                if (response.clicked() || response.dragged()) && response.interact_pointer_pos().is_some() {
                    let pos = response.interact_pointer_pos().unwrap();
                    let frac = ((pos.y - map_top) / content_h).clamp(0.0, 1.0);
                    let target_line = if total_lines <= 1 {
                        1
                    } else {
                        1 + (frac * (total_lines - 1) as f32).round() as usize
                    };
                    app.active_doc_mut().goto_line(target_line);
                }
                ui.add_space(4.0);
            }

            // Function List (Columnar table, dynamically fills resized panel width & height)
            if app.settings.show_function_list {
                if has_section_above {
                    ui.separator();
                }
                has_section_above = true;
                ui.horizontal(|ui| {
                    ui.small(RichText::new(tr.panel_functions).strong().color(theme.text_muted.to_color32()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("x").clicked() {
                            app.settings.show_function_list = false;
                        }
                    });
                });
                ui.add_space(2.0);
                ui.add(
                    egui::TextEdit::singleline(&mut app.function_filter)
                        .desired_width(ui.available_width())
                        .hint_text(tx(lang, "Filter symbols...")),
                );
                ui.add_space(4.0);

                let filter = app.function_filter.to_lowercase();
                let symbols: Vec<_> = {
                    let doc = app.active_doc();
                    parse_function_list(&doc.text, &doc.language)
                        .into_iter()
                        .filter(|s| filter.is_empty() || s.name.to_lowercase().contains(&filter))
                        .collect()
                };

                let below_sections =
                    (app.settings.show_clipboard_panel as usize) + (app.settings.show_ascii_panel as usize);
                let avail_w = ui.available_width().max(100.0);
                let col_kind_w = 50.0_f32.min(avail_w * 0.28);
                let col_ln_w = 44.0_f32.min(avail_w * 0.24);
                let col_name_w = (avail_w - col_kind_w - col_ln_w - 8.0).max(40.0);
                let row_w = col_kind_w + col_name_w + col_ln_w;
                let row_h = 20.0_f32;

                let border_c = theme.border_color.to_color32();
                let hdr_bg = theme.toolbar_bg.to_color32();
                let fg = theme.editor_fg.to_color32();
                let muted = theme.text_muted.to_color32();
                let accent = theme.tab_accent.to_color32();
                let zebra_bg = if theme.is_dark {
                    Color32::from_rgba_unmultiplied(255, 255, 255, 7)
                } else {
                    Color32::from_rgba_unmultiplied(0, 0, 0, 7)
                };
                let hover_bg = accent.linear_multiply(0.18);
                let hdr_font = egui::FontId::proportional(11.0);
                let kind_font = egui::FontId::monospace(11.0);
                let name_font = egui::FontId::monospace(11.8);

                // Sticky Column Header: Kind | Name | Ln
                let (hdr_rect, _) =
                    ui.allocate_exact_size(egui::vec2(row_w, 21.0), Sense::hover());
                let hp = ui.painter_at(hdr_rect);
                hp.rect_filled(hdr_rect, 2.0, hdr_bg);
                hp.line_segment(
                    [hdr_rect.left_bottom(), hdr_rect.right_bottom()],
                    egui::Stroke::new(1.0_f32, border_c),
                );
                let hx0 = hdr_rect.left();
                let hx1 = hx0 + col_kind_w;
                let hx2 = hx1 + col_name_w;
                let hcy = hdr_rect.center().y;
                for &vx in &[hx1, hx2] {
                    hp.line_segment(
                        [egui::pos2(vx, hdr_rect.top() + 3.0), egui::pos2(vx, hdr_rect.bottom() - 3.0)],
                        egui::Stroke::new(1.0_f32, border_c),
                    );
                }
                hp.text(egui::pos2(hx0 + 4.0, hcy), egui::Align2::LEFT_CENTER, tx(lang, "Kind"), hdr_font.clone(), muted);
                hp.text(egui::pos2(hx1 + 5.0, hcy), egui::Align2::LEFT_CENTER, tx(lang, "Name"), hdr_font.clone(), muted);
                hp.text(egui::pos2(hdr_rect.right() - 4.0, hcy), egui::Align2::RIGHT_CENTER, tx(lang, "Ln"), hdr_font, muted);

                let list_h = if below_sections == 0 {
                    (ui.available_height() - 4.0).max(80.0)
                } else {
                    (ui.available_height() / (below_sections + 1) as f32).max(120.0)
                };

                let mut jump_line = None;
                ScrollArea::vertical()
                    .id_salt("func_list_scroll")
                    .auto_shrink([false, false])
                    .max_height(list_h)
                    .show_rows(ui, row_h, symbols.len().max(1), |ui, row_range| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        if symbols.is_empty() {
                            ui.add_space(6.0);
                            ui.colored_label(muted, tx(lang, "No symbols detected."));
                            return;
                        }
                        for i in row_range {
                            let Some(sym) = symbols.get(i) else {
                                break;
                            };
                            let (rect, resp) =
                                ui.allocate_exact_size(egui::vec2(row_w, row_h), Sense::click());
                            if resp.hovered() {
                                ui.painter().rect_filled(rect, 2.0, hover_bg);
                            } else if i % 2 == 1 {
                                ui.painter().rect_filled(rect, 0.0, zebra_bg);
                            }

                            let rx0 = rect.left();
                            let rx1 = rx0 + col_kind_w;
                            let rx2 = rx1 + col_name_w;
                            let rcy = rect.center().y;
                            let div_stroke = egui::Stroke::new(0.5_f32, border_c.linear_multiply(0.55));
                            for &vx in &[rx1, rx2] {
                                ui.painter().line_segment(
                                    [egui::pos2(vx, rect.top()), egui::pos2(vx, rect.bottom())],
                                    div_stroke,
                                );
                            }

                            let kind_clip = egui::Rect::from_min_max(
                                egui::pos2(rx0 + 2.0, rect.top()),
                                egui::pos2(rx1 - 2.0, rect.bottom()),
                            );
                            ui.painter_at(kind_clip).text(
                                egui::pos2(rx0 + 4.0, rcy),
                                egui::Align2::LEFT_CENTER,
                                &sym.kind,
                                kind_font.clone(),
                                accent,
                            );

                            let name_clip = egui::Rect::from_min_max(
                                egui::pos2(rx1 + 3.0, rect.top()),
                                egui::pos2(rx2 - 3.0, rect.bottom()),
                            );
                            ui.painter_at(name_clip).text(
                                egui::pos2(rx1 + 5.0, rcy),
                                egui::Align2::LEFT_CENTER,
                                &sym.name,
                                name_font.clone(),
                                fg,
                            );

                            let ln_clip = egui::Rect::from_min_max(
                                egui::pos2(rx2 + 2.0, rect.top()),
                                egui::pos2(rect.right() - 2.0, rect.bottom()),
                            );
                            ui.painter_at(ln_clip).text(
                                egui::pos2(rect.right() - 4.0, rcy),
                                egui::Align2::RIGHT_CENTER,
                                format!("{}", sym.line_1),
                                kind_font.clone(),
                                muted,
                            );

                            if resp.clicked() {
                                jump_line = Some(sym.line_1);
                            }
                            resp.on_hover_text(format!("{} {} (Ln {})", sym.kind, sym.name, sym.line_1));
                        }
                    });
                if let Some(ln) = jump_line {
                    app.active_doc_mut().goto_line(ln);
                    app.status_message = txf(lang, "Jumped to line {0}", &[&ln]);
                }
            }

            // Clipboard History Panel
            if app.settings.show_clipboard_panel {
                if has_section_above {
                    ui.separator();
                }
                has_section_above = true;
                ui.horizontal(|ui| {
                    ui.small(RichText::new(tr.panel_clipboard).strong().color(theme.text_muted.to_color32()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("x").clicked() {
                            app.settings.show_clipboard_panel = false;
                        }
                        if ui.small_button(tr.btn_clear).clicked() {
                            app.clipboard_history.clear();
                        }
                    });
                });
                let mut insert_clip: Option<String> = None;
                let clip_h = if app.settings.show_ascii_panel {
                    (ui.available_height() * 0.5).max(100.0)
                } else {
                    (ui.available_height() - 4.0).max(80.0)
                };
                ScrollArea::vertical()
                    .id_salt("clip_hist_scroll")
                    .auto_shrink([false, false])
                    .max_height(clip_h)
                    .show(ui, |ui| {
                        if app.clipboard_history.is_empty() {
                            ui.colored_label(theme.text_muted.to_color32(), tx(lang, "Copy text to populate history."));
                        }
                        for (idx, item) in app.clipboard_history.iter().enumerate() {
                            let one_line: String = item.replace('\n', " ").chars().take(36).collect();
                            if ui
                                .selectable_label(false, format!("{}. {}", idx + 1, one_line))
                                .on_hover_text(tx(lang, "Click to insert at cursor"))
                                .clicked()
                            {
                                insert_clip = Some(item.clone());
                            }
                        }
                    });
                if let Some(text) = insert_clip {
                    app.active_doc_mut().replace_selection_or_insert(&text);
                }
            }

            // Character Panel (ASCII Insertion Panel)
            if app.settings.show_ascii_panel {
                if has_section_above {
                    ui.separator();
                }
                ui.horizontal(|ui| {
                    ui.small(RichText::new(tr.panel_ascii).strong().color(theme.text_muted.to_color32()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("x").clicked() {
                            app.settings.show_ascii_panel = false;
                        }
                    });
                });
                let mut insert_char: Option<String> = None;
                ScrollArea::vertical()
                    .id_salt("ascii_panel_scroll")
                    .auto_shrink([false, false])
                    .max_width(ui.available_width())
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        egui::Grid::new("ascii_grid")
                            .striped(true)
                            .min_col_width(34.0)
                            .show(ui, |ui| {
                                ui.strong("Dec");
                                ui.strong("Hex");
                                ui.strong(tx(lang, "Char"));
                                ui.end_row();
                                for code in 32u8..=126u8 {
                                    let ch = code as char;
                                    ui.monospace(format!("{:3}", code));
                                    ui.monospace(format!("{:02X}", code));
                                    let disp = if code == 32 {
                                        "SPC".to_string()
                                    } else {
                                        ch.to_string()
                                    };
                                    if ui.small_button(disp).clicked() {
                                        insert_char = Some(ch.to_string());
                                    }
                                    ui.end_row();
                                }
                            });
                    });
                if let Some(ch) = insert_char {
                    app.active_doc_mut().replace_selection_or_insert(&ch);
                }
            }
        });

    // Dedicated non-overlapping splitter strip for right panel (zero hover flicker)
    let r_chrome = theme.chrome_bg.to_color32();
    let r_border = theme.border_color.to_color32();
    let r_accent = theme.tab_accent.to_color32();
    egui::SidePanel::right("right_tools_splitter")
        .frame(egui::Frame::none().fill(r_chrome))
        .show_separator_line(false)
        .resizable(false)
        .exact_width(5.0)
        .show(ctx, |ui| {
            let rect = ui.available_rect_before_wrap();
            let resp = ui.interact(rect, ui.id().with("drag"), Sense::click_and_drag());
            let active = resp.hovered() || resp.dragged();
            if active {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if resp.dragged() {
                app.right_panel_width =
                    (app.right_panel_width - resp.drag_delta().x).clamp(110.0, max_right_w);
            } else if resp.double_clicked() {
                app.right_panel_width = default_w;
            }
            let cx = rect.center().x;
            let stroke = if active {
                egui::Stroke::new(2.0_f32, r_accent)
            } else {
                egui::Stroke::new(1.0_f32, r_border)
            };
            ui.painter()
                .line_segment([egui::pos2(cx, rect.top()), egui::pos2(cx, rect.bottom())], stroke);
        });
}

pub fn render_bottom_panels(app: &mut VeloPadApp, ctx: &egui::Context) {
    let tr = app.t();
    let lang = app.ui_lang();
    let theme = app.active_theme().clone();

    // Incremental Search Bar
    if app.show_incremental_search {
        egui::TopBottomPanel::bottom("inc_search_bar")
            .frame(
                egui::Frame::none()
                    .fill(theme.toolbar_bg.to_color32())
                    .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                    .stroke(egui::Stroke::new(1.0_f32, theme.border_color.to_color32())),
            )
            .exact_height(30.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.small_button("x").clicked() {
                        app.show_incremental_search = false;
                    }
                    ui.label(tx(lang, "Find:"));
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut app.search_query.find_text)
                            .desired_width(240.0),
                    );
                    if resp.changed() {
                        app.action_find_next(false);
                    }
                    if ui.small_button(tx(lang, "Next")).clicked() {
                        app.action_find_next(false);
                    }
                    if ui.small_button(tx(lang, "Prev")).clicked() {
                        app.action_find_next(true);
                    }
                    ui.checkbox(&mut app.search_query.match_case, tx(lang, "Match case"));
                    ui.colored_label(theme.text_muted.to_color32(), &app.search_status);
                });
            });
    }

    // Search Results & Run Output Console
    if app.show_search_results || app.show_run_console {
        let max_bottom_h = (ctx.screen_rect().height() * 0.72).max(180.0);
        let bottom_h = app.bottom_panel_height.clamp(90.0, max_bottom_h);
        egui::TopBottomPanel::bottom("bottom_dock_panel")
            .frame(
                egui::Frame::none()
                    .fill(theme.chrome_bg.to_color32())
                    .inner_margin(egui::Margin::symmetric(8.0, 6.0)),
            )
            .show_separator_line(false)
            .resizable(false)
            .exact_height(bottom_h)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(
                            app.bottom_dock_is_search,
                            format!("{} ({})", tr.panel_search_results, app.search_results.len()),
                        )
                        .clicked()
                    {
                        app.bottom_dock_is_search = true;
                        app.show_search_results = true;
                    }
                    if ui
                        .selectable_label(!app.bottom_dock_is_search, tr.panel_output_console)
                        .clicked()
                    {
                        app.bottom_dock_is_search = false;
                        app.show_run_console = true;
                    }
                    if app.search_in_progress && app.bottom_dock_is_search {
                        ui.spinner();
                        if ui.small_button(tx(lang, "Stop")).clicked() {
                            app.cancel_background_search();
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("x").clicked() {
                            app.show_search_results = false;
                            app.show_run_console = false;
                        }
                        if app.bottom_dock_is_search {
                            if ui.small_button(tr.btn_clear).clicked() {
                                app.search_results.clear();
                            }
                        } else if ui.small_button(tr.btn_clear).clicked() {
                            app.run_output.clear();
                        }
                    });
                });
                ui.separator();

                if app.bottom_dock_is_search {
                    let mut jump_hit = None;
                    let total_hits = app.search_results.len();
                    let avail_w = ui.available_width().max(320.0);
                    let col_file_w = (avail_w * 0.26).clamp(140.0, 300.0);
                    let col_ln_w = 56.0_f32;
                    let col_col_w = 46.0_f32;
                    let col_prev_w = (avail_w - col_file_w - col_ln_w - col_col_w - 14.0).max(120.0);
                    let row_w = col_file_w + col_ln_w + col_col_w + col_prev_w;
                    let row_h = 20.0_f32;

                    let border_c = theme.border_color.to_color32();
                    let hdr_bg = theme.toolbar_bg.to_color32();
                    let fg = theme.editor_fg.to_color32();
                    let muted = theme.text_muted.to_color32();
                    let accent = theme.tab_accent.to_color32();
                    let zebra_bg = if theme.is_dark {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 7)
                    } else {
                        Color32::from_rgba_unmultiplied(0, 0, 0, 7)
                    };
                    let hover_bg = accent.linear_multiply(0.18);
                    let hdr_font = egui::FontId::proportional(11.5);
                    let mono_font = egui::FontId::monospace(12.0);
                    let file_font = egui::FontId::proportional(12.0);

                    // Sticky Column Header
                    let (hdr_rect, _) =
                        ui.allocate_exact_size(egui::vec2(row_w, 22.0), Sense::hover());
                    let hp = ui.painter_at(hdr_rect);
                    hp.rect_filled(hdr_rect, 2.0, hdr_bg);
                    hp.line_segment(
                        [hdr_rect.left_bottom(), hdr_rect.right_bottom()],
                        egui::Stroke::new(1.0_f32, border_c),
                    );
                    let x0 = hdr_rect.left();
                    let x1 = x0 + col_file_w;
                    let x2 = x1 + col_ln_w;
                    let x3 = x2 + col_col_w;
                    let cy = hdr_rect.center().y;
                    for &vx in &[x1, x2, x3] {
                        hp.line_segment(
                            [egui::pos2(vx, hdr_rect.top() + 3.0), egui::pos2(vx, hdr_rect.bottom() - 3.0)],
                            egui::Stroke::new(1.0_f32, border_c),
                        );
                    }
                    hp.text(egui::pos2(x0 + 6.0, cy), egui::Align2::LEFT_CENTER, tx(lang, "File"), hdr_font.clone(), muted);
                    hp.text(egui::pos2(x2 - 6.0, cy), egui::Align2::RIGHT_CENTER, tx(lang, "Ln"), hdr_font.clone(), muted);
                    hp.text(egui::pos2(x3 - 6.0, cy), egui::Align2::RIGHT_CENTER, tx(lang, "Col"), hdr_font.clone(), muted);
                    hp.text(egui::pos2(x3 + 8.0, cy), egui::Align2::LEFT_CENTER, tx(lang, "Preview"), hdr_font, muted);

                    let avail_h = ui.available_height().max(24.0);
                    ScrollArea::vertical()
                        .id_salt("search_results_scroll")
                        .auto_shrink([false, false])
                        .max_height(avail_h)
                        .show_rows(ui, row_h, total_hits, |ui, row_range| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for i in row_range {
                                let hit = &app.search_results[i];
                                let (rect, resp) =
                                    ui.allocate_exact_size(egui::vec2(row_w, row_h), Sense::click());
                                if resp.hovered() {
                                    ui.painter().rect_filled(rect, 2.0, hover_bg);
                                } else if i % 2 == 1 {
                                    ui.painter().rect_filled(rect, 0.0, zebra_bg);
                                }

                                let rx0 = rect.left();
                                let rx1 = rx0 + col_file_w;
                                let rx2 = rx1 + col_ln_w;
                                let rx3 = rx2 + col_col_w;
                                let rcy = rect.center().y;

                                // Subtle vertical column dividers
                                let div_stroke = egui::Stroke::new(0.5_f32, border_c.linear_multiply(0.55));
                                for &vx in &[rx1, rx2, rx3] {
                                    ui.painter().line_segment(
                                        [egui::pos2(vx, rect.top()), egui::pos2(vx, rect.bottom())],
                                        div_stroke,
                                    );
                                }

                                // 1. File column (basename, clipped to column)
                                let short_name = hit
                                    .path
                                    .as_ref()
                                    .and_then(|p| p.file_name())
                                    .and_then(|n| n.to_str())
                                    .unwrap_or(&hit.title);
                                let file_clip = egui::Rect::from_min_max(
                                    egui::pos2(rx0 + 4.0, rect.top()),
                                    egui::pos2(rx1 - 4.0, rect.bottom()),
                                );
                                ui.painter_at(file_clip).text(
                                    egui::pos2(rx0 + 6.0, rcy),
                                    egui::Align2::LEFT_CENTER,
                                    short_name,
                                    file_font.clone(),
                                    accent,
                                );

                                // 2. Line column (right-aligned)
                                let ln_clip = egui::Rect::from_min_max(
                                    egui::pos2(rx1 + 2.0, rect.top()),
                                    egui::pos2(rx2 - 2.0, rect.bottom()),
                                );
                                ui.painter_at(ln_clip).text(
                                    egui::pos2(rx2 - 6.0, rcy),
                                    egui::Align2::RIGHT_CENTER,
                                    format!("{}", hit.line_1),
                                    mono_font.clone(),
                                    muted,
                                );

                                // 3. Col column (right-aligned)
                                let col_clip = egui::Rect::from_min_max(
                                    egui::pos2(rx2 + 2.0, rect.top()),
                                    egui::pos2(rx3 - 2.0, rect.bottom()),
                                );
                                ui.painter_at(col_clip).text(
                                    egui::pos2(rx3 - 6.0, rcy),
                                    egui::Align2::RIGHT_CENTER,
                                    format!("{}", hit.col_1),
                                    mono_font.clone(),
                                    muted,
                                );

                                // 4. Preview column (clipped cleanly to remaining width)
                                let prev_clip = egui::Rect::from_min_max(
                                    egui::pos2(rx3 + 4.0, rect.top()),
                                    egui::pos2(rect.right() - 4.0, rect.bottom()),
                                );
                                ui.painter_at(prev_clip).text(
                                    egui::pos2(rx3 + 8.0, rcy),
                                    egui::Align2::LEFT_CENTER,
                                    hit.line_preview.trim_start(),
                                    mono_font.clone(),
                                    fg,
                                );

                                if resp.clicked() {
                                    jump_hit = Some(i);
                                }
                                if hit.path.is_some() {
                                    resp.on_hover_text(&hit.title);
                                }
                            }
                        });
                    if let Some(idx) = jump_hit {
                        if let Some(hit) = app.search_results.get(idx).cloned() {
                            app.jump_to_search_hit(&hit);
                        }
                    }
                } else {
                    let avail_h = ui.available_height().max(24.0);
                    ScrollArea::both()
                        .id_salt("run_console_scroll")
                        .auto_shrink([false, false])
                        .max_height(avail_h)
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut app.run_output)
                                    .font(egui::TextStyle::Monospace)
                                    .frame(false)
                                    .desired_rows(1)
                                    .desired_width(f32::INFINITY)
                                    .interactive(false),
                            );
                        });
                }
            });

        // Dedicated non-overlapping splitter strip for bottom dock (zero hover flicker)
        let b_chrome = theme.chrome_bg.to_color32();
        let b_border = theme.border_color.to_color32();
        let b_accent = theme.tab_accent.to_color32();
        egui::TopBottomPanel::bottom("bottom_dock_splitter")
            .frame(egui::Frame::none().fill(b_chrome))
            .show_separator_line(false)
            .resizable(false)
            .exact_height(5.0)
            .show(ctx, |ui| {
                let rect = ui.available_rect_before_wrap();
                let resp = ui.interact(rect, ui.id().with("drag"), Sense::click_and_drag());
                let active = resp.hovered() || resp.dragged();
                if active {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                }
                if resp.dragged() {
                    app.bottom_panel_height =
                        (app.bottom_panel_height - resp.drag_delta().y).clamp(90.0, max_bottom_h);
                } else if resp.double_clicked() {
                    app.bottom_panel_height = 185.0;
                }
                let cy = rect.center().y;
                let stroke = if active {
                    egui::Stroke::new(2.0_f32, b_accent)
                } else {
                    egui::Stroke::new(1.0_f32, b_border)
                };
                ui.painter()
                    .line_segment([egui::pos2(rect.left(), cy), egui::pos2(rect.right(), cy)], stroke);
            });
    }
}

pub fn render_dialogs(app: &mut VeloPadApp, ctx: &egui::Context) {
    let tr = app.t();
    let lang = app.ui_lang();

    // 1. Unified Find / Replace / Find in Files / Mark Dialog
    if app.show_find_dialog {
        let mut open = app.show_find_dialog;
        dlg_window(ctx, tr.dlg_find_title)
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(530.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut app.find_tab, FindDialogTab::Find, tr.dlg_tab_find);
                    ui.selectable_value(&mut app.find_tab, FindDialogTab::Replace, tr.dlg_tab_replace);
                    ui.selectable_value(&mut app.find_tab, FindDialogTab::FindInFiles, tr.dlg_tab_find_files);
                    ui.selectable_value(&mut app.find_tab, FindDialogTab::Mark, tr.dlg_tab_mark);
                });
                ui.separator();

                let mut trigger_enter_find = false;
                egui::Grid::new("find_fields_grid")
                    .num_columns(2)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(tr.dlg_find_what);
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut app.search_query.find_text)
                                .desired_width(370.0),
                        );
                        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            trigger_enter_find = true;
                        }
                        ui.end_row();

                        if matches!(app.find_tab, FindDialogTab::Replace | FindDialogTab::FindInFiles) {
                            ui.label(tr.dlg_replace_with);
                            ui.add(
                                egui::TextEdit::singleline(&mut app.search_query.replace_text)
                                    .desired_width(370.0),
                            );
                            ui.end_row();
                        }

                        if app.find_tab == FindDialogTab::FindInFiles {
                            ui.label(tr.dlg_filters);
                            ui.add(
                                egui::TextEdit::singleline(&mut app.search_query.filters)
                                    .desired_width(370.0)
                                    .hint_text(tx(lang, "*.rs;*.toml;*.md or *.*")),
                            );
                            ui.end_row();

                            ui.label(tr.dlg_directory);
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut app.search_query.directory)
                                        .desired_width(295.0),
                                );
                                if ui.button(tr.dlg_browse).clicked() {
                                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                        app.search_query.directory = dir.display().to_string();
                                    }
                                }
                            });
                            ui.end_row();
                        }
                    });

                if trigger_enter_find {
                    if app.find_tab == FindDialogTab::FindInFiles {
                        app.action_find_in_files();
                    } else {
                        app.action_find_next(false);
                    }
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.group(|ui| {
                        ui.vertical(|ui| {
                            ui.strong(tr.dlg_search_mode);
                            ui.radio_value(&mut app.search_query.mode, SearchMode::Normal, tx(lang, "Normal"));
                            ui.radio_value(
                                &mut app.search_query.mode,
                                SearchMode::Extended,
                                tx(lang, r"Extended (\n, \r, \t, \0, \x..)"),
                            );
                            ui.radio_value(&mut app.search_query.mode, SearchMode::Regex, tx(lang, "Regular expression"));
                            if app.search_query.mode == SearchMode::Regex {
                                ui.checkbox(&mut app.search_query.dot_matches_newline, tx(lang, ". matches newline"));
                            }
                        });
                    });

                    ui.group(|ui| {
                        ui.vertical(|ui| {
                            ui.strong(tr.dlg_options);
                            ui.checkbox(&mut app.search_query.whole_word, tr.dlg_whole_word);
                            ui.checkbox(&mut app.search_query.match_case, tr.dlg_match_case);
                            ui.checkbox(&mut app.search_query.wrap_around, tr.dlg_wrap_around);
                            if app.find_tab == FindDialogTab::Find {
                                ui.checkbox(&mut app.search_query.backward, tr.dlg_backward);
                            }
                            if app.find_tab == FindDialogTab::Replace {
                                ui.checkbox(&mut app.search_query.in_selection, tr.dlg_in_selection);
                            }
                            if app.find_tab == FindDialogTab::FindInFiles {
                                ui.checkbox(&mut app.search_query.include_subfolders, tr.dlg_subfolders);
                            }
                            if app.find_tab == FindDialogTab::Mark {
                                ui.checkbox(&mut app.search_query.bookmark_line, tr.dlg_bookmark_line);
                                ui.checkbox(&mut app.search_query.purge_previous_marks, tr.dlg_purge_marks);
                            }
                        });
                    });
                });

                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| match app.find_tab {
                    FindDialogTab::Find => {
                        if ui.button(tr.dlg_btn_find_next).clicked() {
                            app.action_find_next(false);
                        }
                        if ui.button(tr.dlg_btn_find_prev).clicked() {
                            app.action_find_next(true);
                        }
                        if ui.button(tr.dlg_btn_count).clicked() {
                            app.action_count_matches();
                        }
                        if ui.button(tr.dlg_btn_find_all_cur).clicked() {
                            app.action_find_all_current();
                        }
                        if ui.button(tr.dlg_btn_find_all_open).clicked() {
                            app.action_find_all_open();
                        }
                    }
                    FindDialogTab::Replace => {
                        if ui.button(tr.dlg_btn_find_next).clicked() {
                            app.action_find_next(false);
                        }
                        if ui.button(tr.dlg_btn_replace).clicked() {
                            app.action_replace_one();
                        }
                        if ui.button(tr.dlg_btn_replace_all).clicked() {
                            app.action_replace_all_current();
                        }
                        if ui.button(tr.dlg_btn_replace_all_open).clicked() {
                            app.action_replace_all_open();
                        }
                    }
                    FindDialogTab::FindInFiles => {
                        if ui.add_enabled(!app.search_in_progress, egui::Button::new(tr.dlg_btn_find_all_cur)).clicked() {
                            app.action_find_in_files();
                        }
                        if ui.add_enabled(!app.search_in_progress, egui::Button::new(tr.dlg_btn_replace_all)).clicked() {
                            app.action_replace_in_files();
                        }
                        if app.search_in_progress {
                            ui.spinner();
                            if ui.button(tx(lang, "Stop")).clicked() {
                                app.cancel_background_search();
                            }
                        }
                        if ui.button(tx(lang, "Follow Current Doc")).clicked() {
                            if let Some(dir) = app.active_doc().path.as_ref().and_then(|p| p.parent()) {
                                app.search_query.directory = dir.display().to_string();
                            }
                        }
                    }
                    FindDialogTab::Mark => {
                        if ui.button(tr.dlg_btn_mark_all).clicked() {
                            app.action_mark_all();
                        }
                        if ui.button(tr.dlg_btn_clear_marks).clicked() {
                            app.active_doc_mut().marks.clear();
                            app.search_status = tx(lang, "Cleared all marks.").to_string();
                        }
                        if ui.button(tr.dlg_btn_copy_marked).clicked() {
                            app.action_copy_marked_text();
                        }
                    }
                });

                if !app.search_status.is_empty() {
                    ui.separator();
                    ui.label(
                        RichText::new(&app.search_status)
                            .color(app.active_theme().tab_accent.to_color32()),
                    );
                }
            });
        app.show_find_dialog = open;
    }

    // 2. Notepad++ Style Configurator (Full XML Theme Editor & Importer!)
    if app.show_style_configurator {
        let mut open = app.show_style_configurator;
        let mut close_now = false;
        let mut selected_theme_switch: Option<String> = None;
        let mut theme_modified = false;
        let mut do_import_xml = false;
        let mut do_export_xml = false;
        let mut do_save_theme = false;
        let mut do_reset_theme = false;

        let theme_names: Vec<String> = app.themes.iter().map(|t| t.name.clone()).collect();
        let current_name = app.settings.theme_name.clone();

        dlg_window(ctx, tr.dlg_style_title)
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([620.0, 520.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.strong(tr.dlg_select_theme);
                    egui::ComboBox::from_id_salt("npp_style_theme_combo")
                        .width(210.0)
                        .selected_text(&current_name)
                        .show_ui(ui, |ui| {
                            for name in &theme_names {
                                if ui.selectable_label(*name == current_name, name).clicked() {
                                    selected_theme_switch = Some(name.clone());
                                }
                            }
                        });
                    if ui.button(tr.dlg_import_xml).clicked() {
                        do_import_xml = true;
                    }
                    if ui.button(tr.dlg_export_xml).clicked() {
                        do_export_xml = true;
                    }
                });
                ui.separator();

                let mut edited_theme = app.active_theme().clone();

                ScrollArea::vertical()
                    .id_salt("style_config_scroll")
                    .max_height(390.0)
                    .show(ui, |ui| {
                        ui.columns(2, |cols| {
                            cols[0].strong(tr.dlg_global_styles);
                            cols[0].add_space(4.0);
                            egui::Grid::new("global_style_grid")
                                .num_columns(2)
                                .spacing([10.0, 6.0])
                                .show(&mut cols[0], |ui| {
                                    ui.label(tx(lang, "Editor Background:"));
                                    theme_modified |= color_edit_npp(ui, &mut edited_theme.editor_bg);
                                    ui.end_row();
                                    ui.label(tx(lang, "Default Foreground:"));
                                    theme_modified |= color_edit_npp(ui, &mut edited_theme.editor_fg);
                                    ui.end_row();
                                    ui.label(tx(lang, "Current Line BG:"));
                                    theme_modified |= color_edit_npp(ui, &mut edited_theme.current_line_bg);
                                    ui.end_row();
                                    ui.label(tx(lang, "Selection BG:"));
                                    theme_modified |= color_edit_npp(ui, &mut edited_theme.selection_bg);
                                    ui.end_row();
                                    ui.label(tx(lang, "Line Number BG:"));
                                    theme_modified |= color_edit_npp(ui, &mut edited_theme.gutter_bg);
                                    ui.end_row();
                                    ui.label(tx(lang, "Line Number FG:"));
                                    theme_modified |= color_edit_npp(ui, &mut edited_theme.gutter_fg);
                                    ui.end_row();
                                    ui.label(tx(lang, "Active Tab Accent:"));
                                    theme_modified |= color_edit_npp(ui, &mut edited_theme.tab_accent);
                                    ui.end_row();
                                    ui.label(tx(lang, "Caret Colour:"));
                                    theme_modified |= color_edit_npp(ui, &mut edited_theme.caret_fg);
                                    ui.end_row();
                                    ui.label(tx(lang, "Brace Match BG:"));
                                    theme_modified |= color_edit_npp(ui, &mut edited_theme.brace_bg);
                                    ui.end_row();
                                    ui.label(tx(lang, "Smart Highlight BG:"));
                                    theme_modified |= color_edit_npp(ui, &mut edited_theme.smart_highlight_bg);
                                    ui.end_row();
                                    ui.label(tx(lang, "Find Mark BG:"));
                                    theme_modified |= color_edit_npp(ui, &mut edited_theme.mark_bg);
                                    ui.end_row();
                                    ui.label(tx(lang, "Edge Guide Colour:"));
                                    theme_modified |= color_edit_npp(ui, &mut edited_theme.edge_line_fg);
                                    ui.end_row();
                                });

                            cols[1].strong(tr.dlg_syntax_styles);
                            cols[1].add_space(4.0);
                            egui::Grid::new("token_style_grid")
                                .num_columns(5)
                                .spacing([6.0, 6.0])
                                .show(&mut cols[1], |ui| {
                                    theme_modified |= token_style_row(ui, tx(lang, "Keyword"), &mut edited_theme.keyword);
                                    theme_modified |= token_style_row(ui, tx(lang, "Type / Class"), &mut edited_theme.type_name);
                                    theme_modified |= token_style_row(ui, tx(lang, "String"), &mut edited_theme.string);
                                    theme_modified |= token_style_row(ui, tx(lang, "Comment"), &mut edited_theme.comment);
                                    theme_modified |= token_style_row(ui, tx(lang, "Number"), &mut edited_theme.number);
                                    theme_modified |= token_style_row(ui, tx(lang, "Function"), &mut edited_theme.function);
                                    theme_modified |= token_style_row(ui, tx(lang, "Operator"), &mut edited_theme.operator);
                                    theme_modified |= token_style_row(ui, tx(lang, "Preprocessor"), &mut edited_theme.preprocessor);
                                    theme_modified |= token_style_row(ui, tx(lang, "HTML / XML Tag"), &mut edited_theme.tag);
                                    theme_modified |= token_style_row(ui, tx(lang, "Attribute"), &mut edited_theme.attribute);
                                    theme_modified |= token_style_row(ui, tx(lang, "Variable"), &mut edited_theme.variable);
                                });
                        });
                    });

                if theme_modified {
                    edited_theme.gutter_active_fg = edited_theme.tab_accent;
                    edited_theme.derive_chrome_from_editor();
                    app.update_active_theme(edited_theme, ctx);
                }

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button(tr.dlg_save_close).clicked() {
                        do_save_theme = true;
                        close_now = true;
                    }
                    if ui.button(tr.dlg_reset_defaults).clicked() {
                        do_reset_theme = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.small(
                            RichText::new("Notepad++ themes/*.xml & stylers.xml")
                                .color(app.active_theme().text_muted.to_color32()),
                        );
                    });
                });
            });

        if let Some(name) = selected_theme_switch {
            app.select_theme_by_name(&name, ctx);
        }
        if do_import_xml {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter(tx(lang, "Notepad++ Theme XML"), &["xml"])
                .pick_file()
            {
                if let Ok(xml) = std::fs::read_to_string(&path) {
                    let name = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("ImportedTheme")
                        .to_string();
                    match NppTheme::from_npp_xml(name.clone(), &xml) {
                        Ok(theme) => {
                            let _ = save_theme_xml(&theme, None);
                            app.install_or_replace_theme(theme, ctx);
                            app.status_message = txf(lang, "Imported Notepad++ theme '{0}'", &[&name]);
                        }
                        Err(e) => app.status_message = e,
                    }
                }
            }
        }
        if do_export_xml {
            let t = app.active_theme().clone();
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name(format!("{}.xml", t.name))
                .save_file()
            {
                match save_theme_xml(&t, Some(&path)) {
                    Ok(p) => app.status_message = txf(lang, "Exported Notepad++ XML to {0}", &[&p.display()]),
                    Err(e) => app.status_message = e,
                }
            }
        }
        if do_save_theme {
            let t = app.active_theme().clone();
            let _ = save_theme_xml(&t, None);
            crate::storage::config::save_settings(&app.settings);
            app.status_message = txf(lang, "Saved theme '{0}'", &[&t.name]);
        }
        if do_reset_theme {
            app.reset_active_theme_to_builtin(ctx);
        }
        app.show_style_configurator = open && !close_now;
    }

    // 3. Go to Line / Offset Dialog
    if app.show_goto_dialog {
        let mut open = app.show_goto_dialog;
        let mut close_now = false;
        dlg_window(ctx, tr.dlg_goto_title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut app.goto_by_offset, false, tx(lang, "Line"));
                    ui.radio_value(&mut app.goto_by_offset, true, tx(lang, "Offset (byte)"));
                });
                let (cur_l, _, cur_b) = app.active_doc().cursor_line_col();
                let max_l = app.active_doc().line_count();
                let max_b = app.active_doc().text.len();
                if app.goto_by_offset {
                    ui.label(format!("{}: {} / {}: {}", tx(lang, "Current offset"), cur_b, tx(lang, "Max"), max_b));
                } else {
                    ui.label(format!("{}: {} / {}: {}", tx(lang, "Current line"), cur_l, tx(lang, "Max"), max_l));
                }
                let resp = ui.text_edit_singleline(&mut app.goto_input);
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button(tx(lang, "Go")).clicked() || enter {
                    if let Ok(val) = app.goto_input.trim().parse::<usize>() {
                        if app.goto_by_offset {
                            app.active_doc_mut().goto_offset(val);
                        } else {
                            app.active_doc_mut().goto_line(val);
                        }
                        close_now = true;
                    }
                }
            });
        app.show_goto_dialog = open && !close_now;
    }

    // 4. Column Editor Dialog (Notepad++ Alt+C)
    if app.show_column_editor {
        let mut open = app.show_column_editor;
        let mut close_now = false;
        dlg_window(ctx, tr.dlg_col_title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.radio_value(&mut app.column_spec.insert_text_mode, true, tx(lang, "Text to Insert"));
                ui.add_enabled(
                    app.column_spec.insert_text_mode,
                    egui::TextEdit::singleline(&mut app.column_spec.text),
                );
                ui.separator();
                ui.radio_value(&mut app.column_spec.insert_text_mode, false, tx(lang, "Number to Insert"));
                ui.add_enabled_ui(!app.column_spec.insert_text_mode, |ui| {
                    egui::Grid::new("col_num_grid").num_columns(2).show(ui, |ui| {
                        ui.label(tx(lang, "Initial number:"));
                        ui.add(egui::DragValue::new(&mut app.column_spec.initial_number));
                        ui.end_row();
                        ui.label(tx(lang, "Increase by:"));
                        ui.add(egui::DragValue::new(&mut app.column_spec.increase_by));
                        ui.end_row();
                        ui.label(tx(lang, "Repeat:"));
                        ui.add(egui::DragValue::new(&mut app.column_spec.repeat).range(1..=1000));
                        ui.end_row();
                    });
                    ui.checkbox(&mut app.column_spec.leading_zeros, tx(lang, "Leading zeros"));
                    ui.horizontal(|ui| {
                        ui.label(tx(lang, "Format:"));
                        ui.radio_value(&mut app.column_spec.radix, NumberRadix::Dec, "Dec");
                        ui.radio_value(&mut app.column_spec.radix, NumberRadix::Hex, "Hex");
                        ui.radio_value(&mut app.column_spec.radix, NumberRadix::Oct, "Oct");
                        ui.radio_value(&mut app.column_spec.radix, NumberRadix::Bin, "Bin");
                    });
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button(tr.btn_apply).clicked() {
                        let spec = app.column_spec.clone();
                        app.active_doc_mut().apply_column_editor(&spec);
                        app.status_message = tx(lang, "Column edit applied.").to_string();
                        close_now = true;
                    }
                    if ui.button(tr.btn_cancel).clicked() {
                        close_now = true;
                    }
                });
            });
        app.show_column_editor = open && !close_now;
    }

    // 5. Run Command Dialog (F5)
    if app.show_run_dialog {
        let mut open = app.show_run_dialog;
        let mut close_now = false;
        dlg_window(ctx, tr.dlg_run_title)
            .open(&mut open)
            .collapsible(false)
            .default_width(480.0)
            .show(ctx, |ui| {
                ui.label(tx(lang, "The Program / Shell Command to Run:"));
                ui.add(
                    egui::TextEdit::singleline(&mut app.run_command_input)
                        .desired_width(f32::INFINITY)
                        .hint_text(tx(lang, "e.g. python3 \"$(FULL_CURRENT_PATH)\"")),
                );
                ui.add_space(4.0);
                ui.weak(tx(lang, "Click a Notepad++ variable to insert:"));
                ui.horizontal_wrapped(|ui| {
                    for var in [
                        "$(FULL_CURRENT_PATH)",
                        "$(CURRENT_DIRECTORY)",
                        "$(FILE_NAME)",
                        "$(NAME_PART)",
                        "$(EXT_PART)",
                        "$(CURRENT_WORD)",
                        "$(CURRENT_LINE)",
                    ] {
                        if ui.small_button(var).clicked() {
                            if !app.run_command_input.is_empty()
                                && !app.run_command_input.ends_with(' ')
                            {
                                app.run_command_input.push(' ');
                            }
                            app.run_command_input.push_str(var);
                        }
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button(tx(lang, "Run!")).clicked() {
                        app.execute_run_command();
                        close_now = true;
                    }
                    if ui.button(tx(lang, "Cancel")).clicked() {
                        close_now = true;
                    }
                });
            });
        app.show_run_dialog = open && !close_now;
    }

    // 6. Macro Run Multiple / Save Dialog
    if app.show_macro_dialog {
        let mut open = app.show_macro_dialog;
        dlg_window(ctx, tr.dlg_macro_title)
            .open(&mut open)
            .collapsible(false)
            .default_width(370.0)
            .show(ctx, |ui| {
                ui.label(txf(lang, "Current recorded steps: {0}", &[&app.macro_engine.current.len()]));
                ui.horizontal(|ui| {
                    ui.radio_value(&mut app.macro_run_until_eof, false, tx(lang, "Run"));
                    ui.add_enabled(
                        !app.macro_run_until_eof,
                        egui::DragValue::new(&mut app.macro_run_times).range(1..=5000),
                    );
                    ui.label(tx(lang, "times"));
                });
                ui.radio_value(&mut app.macro_run_until_eof, true, tx(lang, "Run until the end of file"));
                if ui.button(tx(lang, "Run Current Macro")).clicked() {
                    app.action_playback_macro(app.macro_run_times, app.macro_run_until_eof);
                    app.pending_editor_focus = true;
                }
                ui.separator();
                ui.label(tx(lang, "Save Currently Recorded Macro as:"));
                ui.horizontal(|ui| {
                    ui.text_edit_singleline(&mut app.macro_save_name);
                    if ui.button(tx(lang, "Save")).clicked() {
                        let name = app.macro_save_name.clone();
                        if app.macro_engine.save_current(name) {
                            app.macro_engine.persist_to_file(&crate::storage::config::macros_path());
                            app.status_message = tx(lang, "Macro saved.").to_string();
                            app.macro_save_name.clear();
                        }
                    }
                });
                if !app.macro_engine.saved.is_empty() {
                    ui.separator();
                    ui.strong(tx(lang, "Saved Macros:"));
                    let mut run_saved_idx = None;
                    let mut del_saved_idx = None;
                    for (i, m) in app.macro_engine.saved.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(txf(lang, "{0} ({1} steps)", &[&m.name, &m.actions.len()]));
                            if ui.small_button(tx(lang, "Run")).clicked() {
                                run_saved_idx = Some(i);
                            }
                            if ui.small_button(tx(lang, "Delete")).clicked() {
                                del_saved_idx = Some(i);
                            }
                        });
                    }
                    if let Some(idx) = run_saved_idx {
                        let actions = app.macro_engine.saved[idx].actions.clone();
                        app.action_run_macro_actions(&actions, app.macro_run_times, app.macro_run_until_eof);
                        app.pending_editor_focus = true;
                    }
                    if let Some(idx) = del_saved_idx {
                        app.macro_engine.saved.remove(idx);
                        app.macro_engine.persist_to_file(&crate::storage::config::macros_path());
                    }
                }
            });
        app.show_macro_dialog = open;
    }

    // 7. Compare / Diff Viewer Window
    if app.show_compare_window {
        let mut open = app.show_compare_window;
        let dark = app.active_theme().is_dark;
        dlg_window(ctx, tr.dlg_compare_title)
            .open(&mut open)
            .default_size([780.0, 500.0])
            .resizable(true)
            .show(ctx, |ui| {
                let titles: Vec<String> = app
                    .all_docs()
                    .enumerate()
                    .map(|(i, d)| format!("#{}: {}", i + 1, d.title))
                    .collect();

                ui.horizontal(|ui| {
                    ui.checkbox(&mut app.compare_against_disk, tx(lang, "Compare active tab vs saved disk file"));
                    if !app.compare_against_disk && !titles.is_empty() {
                        app.compare_left_idx = app.compare_left_idx.min(titles.len() - 1);
                        app.compare_right_idx = app.compare_right_idx.min(titles.len() - 1);
                        egui::ComboBox::from_label(tx(lang, "Left"))
                            .selected_text(&titles[app.compare_left_idx])
                            .show_ui(ui, |ui| {
                                for (i, t) in titles.iter().enumerate() {
                                    ui.selectable_value(&mut app.compare_left_idx, i, t);
                                }
                            });
                        egui::ComboBox::from_label(tx(lang, "Right"))
                            .selected_text(&titles[app.compare_right_idx])
                            .show_ui(ui, |ui| {
                                for (i, t) in titles.iter().enumerate() {
                                    ui.selectable_value(&mut app.compare_right_idx, i, t);
                                }
                            });
                    }
                });

                let (left_text, right_text) = if app.compare_against_disk {
                    let doc = app.active_doc();
                    let disk = if !doc.raw_disk_bytes.is_empty() {
                        crate::core::encoding::decode_bytes(&doc.raw_disk_bytes, doc.encoding).0
                    } else {
                        String::new()
                    };
                    (disk, doc.text.clone())
                } else {
                    let l = app
                        .all_docs()
                        .nth(app.compare_left_idx)
                        .map(|d| d.text.clone())
                        .unwrap_or_default();
                    let r = app
                        .all_docs()
                        .nth(app.compare_right_idx)
                        .map(|d| d.text.clone())
                        .unwrap_or_default();
                    (l, r)
                };

                let (diff_lines, added, removed) = compute_diff(&left_text, &right_text);
                ui.horizontal(|ui| {
                    ui.colored_label(Color32::from_rgb(80, 200, 115), txf(lang, "+{0} added", &[&added]));
                    ui.colored_label(Color32::from_rgb(235, 95, 95), txf(lang, "-{0} removed", &[&removed]));
                });
                ui.separator();

                ScrollArea::both().id_salt("compare_diff_scroll").show(ui, |ui| {
                    for dl in diff_lines {
                        let (prefix, bg, fg) = match dl.tag {
                            DiffTag::Equal => (
                                " ",
                                Color32::TRANSPARENT,
                                if dark { Color32::LIGHT_GRAY } else { Color32::BLACK },
                            ),
                            DiffTag::Insert => (
                                "+",
                                if dark {
                                    Color32::from_rgba_unmultiplied(40, 120, 60, 90)
                                } else {
                                    Color32::from_rgba_unmultiplied(185, 245, 198, 165)
                                },
                                if dark {
                                    Color32::from_rgb(140, 245, 165)
                                } else {
                                    Color32::from_rgb(15, 100, 35)
                                },
                            ),
                            DiffTag::Delete => (
                                "-",
                                if dark {
                                    Color32::from_rgba_unmultiplied(145, 45, 45, 95)
                                } else {
                                    Color32::from_rgba_unmultiplied(255, 195, 195, 175)
                                },
                                if dark {
                                    Color32::from_rgb(255, 145, 145)
                                } else {
                                    Color32::from_rgb(150, 20, 20)
                                },
                            ),
                        };
                        let l_str = dl.left_line.map(|n| format!("{:4}", n)).unwrap_or_else(|| "    ".into());
                        let r_str = dl.right_line.map(|n| format!("{:4}", n)).unwrap_or_else(|| "    ".into());
                        let row = format!("{} | {} | {} {}", l_str, r_str, prefix, dl.content);
                        ui.label(RichText::new(row).monospace().size(12.5).color(fg).background_color(bg));
                    }
                });
            });
        app.show_compare_window = open;
    }

    // 8. Hex Viewer Window
    if app.show_hex_viewer {
        let mut open = app.show_hex_viewer;
        dlg_window(ctx, tr.dlg_hex_title)
            .open(&mut open)
            .default_size([700.0, 430.0])
            .resizable(true)
            .show(ctx, |ui| {
                let doc = app.active_doc();
                let bytes = crate::core::encoding::encode_text(&doc.text, doc.encoding, doc.eol);
                ui.label(txf(
                    lang,
                    "Document: {0} | Encoding: {1} | {2} bytes (first 64 KB)",
                    &[&doc.title, &doc.encoding.label(), &bytes.len()],
                ));
                ui.separator();
                let mut dump = format_hex_dump(&bytes, 65_536);
                ScrollArea::both().id_salt("hex_viewer_scroll").show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut dump)
                            .font(egui::TextStyle::Monospace)
                            .frame(false)
                            .desired_width(f32::INFINITY)
                            .interactive(false),
                    );
                });
            });
        app.show_hex_viewer = open;
    }

    // 9. Document Summary Dialog
    if app.show_summary_dialog {
        let mut open = app.show_summary_dialog;
        let s = app.active_doc().summary();
        dlg_window(ctx, tr.dlg_summary_title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                egui::Grid::new("summary_grid").striped(true).num_columns(2).show(ui, |ui| {
                    ui.strong(tx(lang, "Title:"));
                    ui.label(&s.title);
                    ui.end_row();
                    ui.strong(tx(lang, "Full Path:"));
                    ui.label(
                        s.path
                            .as_ref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_else(|| tx(lang, "(Unsaved)").to_string()),
                    );
                    ui.end_row();
                    ui.strong(tx(lang, "Language:"));
                    ui.label(&s.language);
                    ui.end_row();
                    ui.strong(tx(lang, "Encoding / EOL:"));
                    ui.label(format!("{} / {}", s.encoding.label(), s.eol.label()));
                    ui.end_row();
                    ui.strong(tx(lang, "Characters (total):"));
                    ui.label(s.chars_total.to_string());
                    ui.end_row();
                    ui.strong(tx(lang, "Characters (without blanks):"));
                    ui.label(s.chars_without_blanks.to_string());
                    ui.end_row();
                    ui.strong(tx(lang, "Words:"));
                    ui.label(s.words.to_string());
                    ui.end_row();
                    ui.strong(tx(lang, "Lines:"));
                    ui.label(s.lines.to_string());
                    ui.end_row();
                    ui.strong(tx(lang, "Encoded Byte Size:"));
                    ui.label(txf(lang, "{0} bytes", &[&s.bytes_encoded]));
                    ui.end_row();
                    ui.strong(tx(lang, "Selected:"));
                    ui.label(txf(lang, "{0} chars / {1} lines", &[&s.selected_chars, &s.selected_lines]));
                    ui.end_row();
                });
            });
        app.show_summary_dialog = open;
    }

    // 10. Preferences Dialog
    if app.show_preferences_dialog {
        let mut open = app.show_preferences_dialog;
        let mut close_now = false;
        let mut switch_theme: Option<String> = None;
        let mut switch_lang: Option<UiLang> = None;
        let theme_names: Vec<String> = app.themes.iter().map(|t| t.name.clone()).collect();
        let cur_theme = app.settings.theme_name.clone();
        let cur_lang = app.ui_lang();
        let cur_font = if app.settings.font_family.trim().is_empty() {
            SYSTEM_FONT_LABEL.to_string()
        } else {
            app.settings.font_family.clone()
        };
        let font_names = monospace_font_names();
        let mut switch_font: Option<String> = None;

        dlg_window(ctx, tr.dlg_prefs_title)
            .open(&mut open)
            .collapsible(false)
            .default_width(440.0)
            .show(ctx, |ui| {
                egui::Grid::new("prefs_grid")
                    .num_columns(2)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(tr.settings_ui_lang);
                        egui::ComboBox::from_id_salt("pref_lang_combo")
                            .width(210.0)
                            .selected_text(cur_lang.label())
                            .show_ui(ui, |ui| {
                                for &l in UiLang::all() {
                                    if ui.selectable_label(cur_lang == l, l.label()).clicked() {
                                        switch_lang = Some(l);
                                    }
                                }
                            });
                        ui.end_row();

                        ui.label(tr.dlg_select_theme);
                        egui::ComboBox::from_id_salt("pref_theme_combo")
                            .width(210.0)
                            .selected_text(&cur_theme)
                            .show_ui(ui, |ui| {
                                for name in &theme_names {
                                    if ui.selectable_label(*name == cur_theme, name).clicked() {
                                        switch_theme = Some(name.clone());
                                    }
                                }
                            });
                        ui.end_row();

                        ui.label(tx(lang, "Editor Font Size:"));
                        ui.add(egui::Slider::new(&mut app.settings.font_size, 9.0..=32.0));
                        ui.end_row();

                        ui.label(tx(lang, "Line Spacing:"));
                        ui.add(
                            egui::Slider::new(&mut app.settings.line_spacing, 1.0..=2.2)
                                .step_by(0.05)
                                .fixed_decimals(2),
                        );
                        ui.end_row();

                        ui.label(tx(lang, "Editor Font:"));
                        egui::ComboBox::from_id_salt("pref_font_combo")
                            .width(210.0)
                            .selected_text(&cur_font)
                            .show_ui(ui, |ui| {
                                for name in &font_names {
                                    if ui.selectable_label(name == &cur_font, name).clicked() {
                                        switch_font = Some(name.clone());
                                    }
                                }
                            });
                        ui.end_row();

                        ui.label(tx(lang, "Tab Width:"));
                        ui.add(egui::Slider::new(&mut app.settings.tab_width, 1..=16));
                        ui.end_row();

                        ui.label(tx(lang, "Vertical Edge Column:"));
                        ui.add(egui::Slider::new(&mut app.settings.edge_column, 40..=200));
                        ui.end_row();
                    });
                ui.separator();
                ui.checkbox(&mut app.settings.replace_tab_by_space, tx(lang, "Replace Tab by Spaces"));
                ui.checkbox(&mut app.settings.auto_indent, tx(lang, "Auto-Indent on Enter"));
                ui.checkbox(&mut app.settings.auto_close_brackets, tx(lang, "Auto-Close Brackets & Quotes"));
                ui.checkbox(&mut app.settings.word_wrap, tr.view_word_wrap);
                ui.checkbox(&mut app.settings.show_line_numbers, tx(lang, "Show Line Numbers Gutter"));
                ui.checkbox(&mut app.settings.show_indent_guide, tx(lang, "Show Indent Guides"));
                ui.checkbox(&mut app.settings.highlight_current_line, tr.view_highlight_cur_line);
                ui.checkbox(&mut app.settings.smart_highlighting, tr.view_smart_highlight);
                ui.checkbox(&mut app.settings.show_edge_line, tr.view_edge_guide);
                ui.checkbox(&mut app.settings.show_whitespace, tr.view_show_ws);
                ui.checkbox(&mut app.settings.show_eol, tr.view_show_eol);
                ui.checkbox(&mut app.settings.restore_session, tx(lang, "Remember Current Session for Next Launch"));
                ui.checkbox(&mut app.settings.auto_backup, tx(lang, "Enable Session Snapshot & Periodic Backup"));
                ui.checkbox(&mut app.settings.auto_check_updates, tx(lang, "Check for Updates Automatically on Startup"));
                ui.separator();
                ui.strong(tx(lang, "Network Proxy"));
                {
                    use crate::storage::config::ProxyMode;
                    let mode_label = |m: ProxyMode| match m {
                        ProxyMode::System => tx(lang, "System Proxy (Auto)"),
                        ProxyMode::None => tx(lang, "No Proxy (Direct)"),
                        ProxyMode::Manual => tx(lang, "Manual Proxy"),
                    };
                    egui::Grid::new("prefs_proxy_grid")
                        .num_columns(2)
                        .spacing([12.0, 6.0])
                        .show(ui, |ui| {
                            ui.label(tx(lang, "Proxy Mode:"));
                            egui::ComboBox::from_id_salt("pref_proxy_mode_combo")
                                .width(220.0)
                                .selected_text(mode_label(app.settings.proxy.mode))
                                .show_ui(ui, |ui| {
                                    for m in [ProxyMode::System, ProxyMode::None, ProxyMode::Manual]
                                    {
                                        ui.selectable_value(
                                            &mut app.settings.proxy.mode,
                                            m,
                                            mode_label(m),
                                        );
                                    }
                                });
                            ui.end_row();

                            if app.settings.proxy.mode == ProxyMode::Manual {
                                ui.label(tx(lang, "Proxy URL:"));
                                ui.add(
                                    egui::TextEdit::singleline(&mut app.settings.proxy.url)
                                        .desired_width(220.0)
                                        .hint_text("http://proxy.company.com:8080"),
                                );
                                ui.end_row();

                                ui.label(tx(lang, "Username (Optional):"));
                                ui.add(
                                    egui::TextEdit::singleline(&mut app.settings.proxy.username)
                                        .desired_width(220.0),
                                );
                                ui.end_row();

                                ui.label(tx(lang, "Password (Optional):"));
                                ui.add(
                                    egui::TextEdit::singleline(&mut app.settings.proxy.password)
                                        .password(true)
                                        .desired_width(220.0),
                                );
                                ui.end_row();

                                ui.label(tx(lang, "No Proxy (Optional):"));
                                ui.add(
                                    egui::TextEdit::singleline(&mut app.settings.proxy.no_proxy)
                                        .desired_width(220.0)
                                        .hint_text("localhost,127.0.0.1"),
                                );
                                ui.end_row();
                            }
                        });
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button(tr.dlg_save_prefs).clicked() {
                        crate::storage::config::save_settings(&app.settings);
                        app.status_message = tx(lang, "Preferences saved.").to_string();
                        close_now = true;
                    }
                    if ui.button(tr.settings_style_config).clicked() {
                        app.show_style_configurator = true;
                        close_now = true;
                    }
                });
            });
        if let Some(l) = switch_lang {
            app.set_ui_lang(l);
        }
        if let Some(name) = switch_theme {
            app.select_theme_by_name(&name, ctx);
        }
        if let Some(name) = switch_font {
            app.settings.font_family = if name == SYSTEM_FONT_LABEL {
                String::new()
            } else {
                name.clone()
            };
            configure_fonts(ctx, Some(&app.settings.font_family));
            crate::storage::config::save_settings(&app.settings);
            app.status_message = format!("Editor font: {}", name);
        }
        app.show_preferences_dialog = open && !close_now;
    }

    // 11. About & Finder Guide Dialog
    if app.show_about_dialog {
        let mut open = app.show_about_dialog;
        dlg_window(ctx, tr.dlg_about_title)
            .open(&mut open)
            .collapsible(false)
            .default_width(450.0)
            .show(ctx, |ui| {
                ui.heading(concat!("VeloPad v", env!("VELOPAD_APP_VERSION")));
                ui.label(tx(lang, "Fast, native Rust text and code editor for macOS with XML theme compatibility."));
                ui.small(
                    RichText::new(tx(
                        lang,
                        "VeloPad is an independent open-source project (MIT) and is not affiliated with or endorsed by Notepad++.",
                    ))
                    .color(app.active_theme().text_muted.to_color32()),
                );
                ui.separator();
                ui.strong(tx(lang, "macOS Finder Integration:"));
                ui.label(tx(lang, "- Right-click any file in Finder -> Open With -> VeloPad"));
                ui.label(tx(lang, "- Finder -> Get Info (Cmd+I) -> Open With: VeloPad -> Change All"));
                ui.label(tx(lang, "- Drag & drop files or folders onto the VeloPad Dock icon or window"));
                ui.label(tx(lang, "- Services menu: Right-click -> Services -> Open in VeloPad"));
                ui.label(tx(lang, "- Terminal: open -a VeloPad <file>"));
                ui.separator();
                ui.strong(tx(lang, "Themes & Shortcuts:"));
                ui.label(tx(lang, "- Settings -> Style Configurator... to customize or import XML themes"));
                ui.label(tx(lang, "- Settings -> Shortcut Mapper... (Shift+Cmd+K) to customize keyboard shortcuts"));
                ui.separator();
                if ui.button(tx(lang, "Check for Updates...")).clicked() {
                    app.start_update_check(false);
                }
            });
        app.show_about_dialog = open;
    }

    // 11b. GitHub Releases Auto-Update Dialog
    if app.show_update_dialog {
        use crate::core::updater::{UpdateState, CURRENT_VERSION};
        let mut open = app.show_update_dialog;
        let mut close_now = false;
        let mut do_recheck = false;
        let mut do_install: Option<crate::core::updater::ReleaseInfo> = None;
        let mut do_skip: Option<String> = None;
        let mut do_open_url: Option<String> = None;
        let mut do_open_proxy_prefs = false;
        let accent = app.active_theme().tab_accent.to_color32();
        let muted = app.active_theme().text_muted.to_color32();
        let state_snapshot = app.update_state.clone();

        dlg_window(ctx, tx(lang, "Software Update"))
            .open(&mut open)
            .collapsible(false)
            .default_width(470.0)
            .show(ctx, |ui| match &state_snapshot {
                UpdateState::Idle => {
                    ui.label(tx(lang, "Ready to check for updates."));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(tx(lang, "Check Again")).clicked() {
                            do_recheck = true;
                        }
                        if ui.button(tx(lang, "Close")).clicked() {
                            close_now = true;
                        }
                    });
                }
                UpdateState::Checking => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tx(lang, "Checking GitHub Releases for updates..."));
                    });
                }
                UpdateState::UpToDate => {
                    ui.heading(tx(lang, "VeloPad is up to date."));
                    ui.add_space(4.0);
                    ui.label(txf(
                        lang,
                        "You are running the latest version (v{0}).",
                        &[&CURRENT_VERSION],
                    ));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button(tx(lang, "Check Again")).clicked() {
                            do_recheck = true;
                        }
                        if ui.button(tx(lang, "Close")).clicked() {
                            close_now = true;
                        }
                    });
                }
                UpdateState::Available(info) => {
                    ui.heading(
                        RichText::new(txf(
                            lang,
                            "New version v{0} is available!",
                            &[&info.version],
                        ))
                        .color(accent),
                    );
                    ui.small(
                        RichText::new(txf(
                            lang,
                            "Current version: v{0}  ->  Latest: v{1}",
                            &[&CURRENT_VERSION, &info.version],
                        ))
                        .color(muted),
                    );
                    ui.separator();
                    ui.strong(tx(lang, "Release Notes:"));
                    egui::ScrollArea::vertical()
                        .id_salt("update_release_notes")
                        .max_height(210.0)
                        .show(ui, |ui| {
                            let notes = if info.body.trim().is_empty() {
                                tx(lang, "(No release notes provided.)")
                            } else {
                                info.body.as_str()
                            };
                            ui.label(notes);
                        });
                    ui.separator();
                    ui.horizontal(|ui| {
                        if info.dmg_url.is_some() {
                            if ui
                                .button(RichText::new(tx(lang, "Update & Restart")).strong())
                                .clicked()
                            {
                                do_install = Some(info.clone());
                            }
                        }
                        if ui.button(tx(lang, "Open GitHub Release")).clicked() {
                            do_open_url = Some(info.html_url.clone());
                        }
                        if ui.button(tx(lang, "Skip This Version")).clicked() {
                            do_skip = Some(info.tag_name.clone());
                            close_now = true;
                        }
                        if ui.button(tx(lang, "Later")).clicked() {
                            close_now = true;
                        }
                    });
                }
                UpdateState::Installing { info, stage } => {
                    ui.heading(txf(lang, "Updating to v{0}...", &[&info.version]));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(stage);
                    });
                    ui.add_space(4.0);
                    ui.small(
                        RichText::new(tx(
                            lang,
                            "Your open tabs and unsaved changes will be saved automatically before restarting.",
                        ))
                        .color(muted),
                    );
                }
                UpdateState::OpenedDmg(path) => {
                    ui.heading(tx(lang, "Update DMG Downloaded"));
                    ui.add_space(4.0);
                    ui.label(tx(
                        lang,
                        "The verified DMG has been opened in Finder. Drag VeloPad.app to Applications to finish updating.",
                    ));
                    ui.small(RichText::new(path.display().to_string()).color(muted));
                    ui.add_space(8.0);
                    if ui.button(tx(lang, "Close")).clicked() {
                        close_now = true;
                    }
                }
                UpdateState::Error(err) => {
                    ui.heading(tx(lang, "Update Check Failed"));
                    ui.add_space(4.0);
                    ui.label(RichText::new(err).color(Color32::from_rgb(235, 110, 110)));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(tx(lang, "Retry")).clicked() {
                            do_recheck = true;
                        }
                        if ui.button(tx(lang, "Proxy Settings...")).clicked() {
                            do_open_proxy_prefs = true;
                            close_now = true;
                        }
                        if ui.button(tx(lang, "Close")).clicked() {
                            close_now = true;
                        }
                    });
                }
            });

        if do_recheck {
            app.start_update_check(false);
        }
        if do_open_proxy_prefs {
            app.show_preferences_dialog = true;
        }
        if let Some(info) = do_install {
            app.start_update_install(info);
        }
        if let Some(tag) = do_skip {
            app.settings.skipped_update_version = Some(tag);
            crate::storage::config::save_settings(&app.settings);
        }
        if let Some(url) = do_open_url {
            ctx.open_url(egui::OpenUrl::new_tab(url));
        }
        app.show_update_dialog = open && !close_now;
    }

    // 12. Notepad++ Shortcut Mapper Dialog (Live Key Capture & Conflict Detection)
    if app.show_shortcut_mapper {
        let mut open = app.show_shortcut_mapper;
        let is_ko = app.ui_lang() == UiLang::Ko;
        let accent = app.active_theme().tab_accent.to_color32();
        let muted = app.active_theme().text_muted.to_color32();

        // If actively capturing a shortcut for a selected action, listen for key press
        if let Some(target_act) = app.capturing_shortcut {
            let mut esc_pressed = false;
            let captured = ctx.input(|i| {
                if i.key_pressed(egui::Key::Escape) {
                    esc_pressed = true;
                    None
                } else {
                    ShortcutMap::capture_from_input(i)
                }
            });
            if esc_pressed {
                app.capturing_shortcut = None;
                app.shortcut_conflict_msg.clear();
            } else if let Some(chord) = captured {
                if let Some(conflict) = app.shortcuts.find_conflict(target_act, &chord) {
                    let conflict_name = if is_ko {
                        conflict.label_ko()
                    } else {
                        conflict.label_en()
                    };
                    // Reassign cleanly: clear conflicting action & assign to target, show notice
                    app.shortcuts.set(conflict, None);
                    app.shortcut_conflict_msg = txf(
                        lang,
                        "Shortcut '{0}' reassigned from '{1}'.",
                        &[&chord.display_str(), &conflict_name],
                    );
                } else {
                    app.shortcut_conflict_msg.clear();
                }
                app.shortcuts.set(target_act, Some(chord));
                save_shortcuts(&app.shortcuts);
                app.capturing_shortcut = None;
            }
        }

        dlg_window(ctx, tr.dlg_shortcut_title)
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([620.0, 520.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut app.shortcut_category_filter, None, tx(lang, "All"));
                    ui.selectable_value(&mut app.shortcut_category_filter, Some(ShortcutCategory::File), tr.menu_file);
                    ui.selectable_value(&mut app.shortcut_category_filter, Some(ShortcutCategory::Edit), tr.menu_edit);
                    ui.selectable_value(&mut app.shortcut_category_filter, Some(ShortcutCategory::Search), tr.menu_search);
                    ui.selectable_value(&mut app.shortcut_category_filter, Some(ShortcutCategory::View), tr.menu_view);
                    ui.selectable_value(&mut app.shortcut_category_filter, Some(ShortcutCategory::ToolsMacro), tr.menu_tools);
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(tx(lang, "Filter:"));
                    ui.add(
                        egui::TextEdit::singleline(&mut app.shortcut_filter)
                            .desired_width(240.0)
                            .hint_text(tx(lang, "command or shortcut...")),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(tx(lang, "Reset All Defaults")).clicked() {
                            app.shortcuts = ShortcutMap::default();
                            save_shortcuts(&app.shortcuts);
                            app.capturing_shortcut = None;
                            app.shortcut_conflict_msg.clear();
                        }
                    });
                });

                if let Some(target) = app.capturing_shortcut {
                    let name = if is_ko { target.label_ko() } else { target.label_en() };
                    ui.colored_label(
                        accent,
                        txf(lang, "Press new key combination for '{0}'... (Esc to cancel)", &[&name]),
                    );
                } else if !app.shortcut_conflict_msg.is_empty() {
                    ui.colored_label(Color32::from_rgb(240, 175, 65), &app.shortcut_conflict_msg);
                }
                ui.separator();

                let filt = app.shortcut_filter.to_lowercase();
                let cat_filt = app.shortcut_category_filter;
                let mut start_capture: Option<ShortcutAction> = None;
                let mut clear_act: Option<ShortcutAction> = None;
                let mut reset_act: Option<ShortcutAction> = None;

                ScrollArea::vertical()
                    .id_salt("shortcut_mapper_scroll")
                    .max_height(390.0)
                    .show(ui, |ui| {
                        egui::Grid::new("shortcut_mapper_grid")
                            .striped(true)
                            .num_columns(4)
                            .spacing([12.0, 6.0])
                            .min_col_width(60.0)
                            .show(ui, |ui| {
                                ui.strong(tx(lang, "Command"));
                                ui.strong(tx(lang, "Shortcut"));
                                ui.strong("");
                                ui.strong("");
                                ui.end_row();

                                for &act in ShortcutAction::all() {
                                    if let Some(c) = cat_filt {
                                        if act.category() != c {
                                            continue;
                                        }
                                    }
                                    let label = if is_ko { act.label_ko() } else { act.label_en() };
                                    let disp = app.shortcuts.display_for(act);
                                    if !filt.is_empty()
                                        && !label.to_lowercase().contains(&filt)
                                        && !act.label_en().to_lowercase().contains(&filt)
                                        && !disp.to_lowercase().contains(&filt)
                                    {
                                        continue;
                                    }
                                    ui.label(label);
                                    let is_cap = app.capturing_shortcut == Some(act);
                                    let none_lbl = tx(lang, "(none)");
                                    let key_txt = if is_cap {
                                        tx(lang, "[Press keys...]").to_string()
                                    } else if disp.is_empty() {
                                        none_lbl.to_string()
                                    } else {
                                        disp
                                    };
                                    let is_none = key_txt == none_lbl;
                                    ui.monospace(RichText::new(&key_txt).color(if is_cap {
                                        accent
                                    } else if is_none {
                                        muted
                                    } else {
                                        app.active_theme().editor_fg.to_color32()
                                    }));
                                    if ui.small_button(tx(lang, "Modify")).clicked() {
                                        start_capture = Some(act);
                                    }
                                    ui.horizontal(|ui| {
                                        if ui.small_button(tx(lang, "Clear")).clicked() {
                                            clear_act = Some(act);
                                        }
                                        if ui.small_button(tx(lang, "Reset")).clicked() {
                                            reset_act = Some(act);
                                        }
                                    });
                                    ui.end_row();
                                }
                            });
                    });

                if let Some(a) = start_capture {
                    app.capturing_shortcut = Some(a);
                }
                if let Some(a) = clear_act {
                    app.shortcuts.set(a, None);
                    save_shortcuts(&app.shortcuts);
                }
                if let Some(a) = reset_act {
                    app.shortcuts.reset_action(a);
                    save_shortcuts(&app.shortcuts);
                }
            });

        if !open {
            app.capturing_shortcut = None;
        }
        app.show_shortcut_mapper = open;
    }

    // 13. Unsaved Changes Close/Quit Confirmation Dialog
    if let Some(doc_id) = app.close_prompt_doc {
        if let Some(title) = app.doc_by_id(doc_id).map(|d| d.title.clone()) {
            let mut choice: Option<u8> = None;
            dlg_window(ctx, tx(lang, "Unsaved Changes"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.add_space(4.0);
                    ui.label(txf(lang, "Save changes to '{0}' before closing?", &[&title]));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button(tx(lang, "Save")).clicked() {
                            choice = Some(0);
                        }
                        if ui.button(tx(lang, "Don't Save")).clicked() {
                            choice = Some(1);
                        }
                        if ui.button(tx(lang, "Cancel")).clicked() {
                            choice = Some(2);
                        }
                    });
                });
            if let Some(c) = choice {
                app.resolve_close_prompt(c);
            }
        } else {
            app.close_prompt_doc = None;
        }
    }

    // 14. External File Modified / Deleted on Disk Prompt (Notepad++ behavior)
    if let Some((doc_id, deleted)) = app.external_prompt {
        if let Some(title) = app.doc_by_id(doc_id).map(|d| d.title.clone()) {
            let mut action: Option<u8> = None;
            dlg_window(ctx, tx(lang, "File Changed on Disk"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.add_space(4.0);
                    if deleted {
                        ui.label(txf(
                            lang,
                            "'{0}' was deleted or moved on disk. Keep it open in the editor?",
                            &[&title],
                        ));
                    } else {
                        ui.label(txf(
                            lang,
                            "'{0}' was modified by another program. Reload from disk?",
                            &[&title],
                        ));
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if deleted {
                            if ui.button(tx(lang, "Keep in Editor")).clicked() {
                                action = Some(1);
                            }
                            if ui.button(tx(lang, "Close Tab")).clicked() {
                                action = Some(2);
                            }
                        } else {
                            if ui.button(tx(lang, "Reload")).clicked() {
                                action = Some(0);
                            }
                            if ui.button(tx(lang, "Keep Current")).clicked() {
                                action = Some(1);
                            }
                        }
                    });
                });
            if let Some(act) = action {
                app.resolve_external_prompt(doc_id, deleted, act);
            }
        } else {
            app.external_prompt = None;
        }
    }
}
