use egui::{pos2, vec2, Color32, Painter, Rect, Response, Sense, Stroke, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    NewFile,
    OpenFolder,
    Save,
    SaveAll,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Find,
    Replace,
    FindInFiles,
    WordWrap,
    ShowSymbols,
    ZoomIn,
    ZoomOut,
    SplitView,
    SplitVertical,
    SplitGrid,
    CompareDiff,
    MarkdownPreview,
    Wysiwyg,
    FolderTree,
    FunctionList,
    Minimap,
    MacroRecord,
    MacroStop,
    MacroPlay,
    ThemeSun,
    ThemeMoon,
    Palette,
    CloseSmall,
    PlusSmall,
}

/// Draw a sleek toolbar icon button with optional toggle active highlight and hover tooltip.
pub fn toolbar_icon_btn(
    ui: &mut Ui,
    kind: IconKind,
    active: bool,
    accent: Color32,
    fg: Color32,
    tooltip: &str,
) -> Response {
    let size = vec2(26.0, 24.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let bg = if active {
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 44)
        } else if response.is_pointer_button_down_on() {
            Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), 34)
        } else if response.hovered() {
            Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), 20)
        } else {
            Color32::TRANSPARENT
        };
        if bg != Color32::TRANSPARENT {
            p.rect_filled(rect, 4.0, bg);
        }
        if active {
            p.rect_stroke(
                rect,
                4.0,
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 145)),
            );
        }

        let icon_color = if active { accent } else { fg };
        let icon_rect = Rect::from_center_size(rect.center(), vec2(14.0, 14.0));
        paint_icon(p, icon_rect, kind, icon_color, accent);
    }

    response.on_hover_text(tooltip)
}

/// Draw a small standalone icon (e.g., inside tabs, file tree, or panel headers).
pub fn paint_icon(p: &Painter, r: Rect, kind: IconKind, fg: Color32, accent: Color32) {
    let s = Stroke::new(1.35_f32, fg);
    let s_thin = Stroke::new(1.1_f32, fg);
    let s_acc = Stroke::new(1.4_f32, accent);
    let l = r.left();
    let t = r.top();
    let w = r.width();
    let h = r.height();
    let cx = r.center().x;
    let cy = r.center().y;

    match kind {
        IconKind::NewFile => {
            // Page outline with folded corner + small '+'
            let fold = w * 0.30;
            let pts = vec![
                pos2(l + w * 0.16, t + h * 0.08),
                pos2(l + w * 0.84 - fold, t + h * 0.08),
                pos2(l + w * 0.84, t + h * 0.08 + fold),
                pos2(l + w * 0.84, t + h * 0.92),
                pos2(l + w * 0.16, t + h * 0.92),
                pos2(l + w * 0.16, t + h * 0.08),
            ];
            p.add(egui::Shape::line(pts, s));
            p.line_segment(
                [pos2(l + w * 0.84 - fold, t + h * 0.08), pos2(l + w * 0.84 - fold, t + h * 0.08 + fold)],
                s_thin,
            );
            p.line_segment(
                [pos2(l + w * 0.84 - fold, t + h * 0.08 + fold), pos2(l + w * 0.84, t + h * 0.08 + fold)],
                s_thin,
            );
            p.line_segment([pos2(cx, cy - h * 0.05), pos2(cx, cy + h * 0.27)], s_acc);
            p.line_segment([pos2(cx - w * 0.16, cy + h * 0.11), pos2(cx + w * 0.16, cy + h * 0.11)], s_acc);
        }
        IconKind::OpenFolder => {
            let pts = vec![
                pos2(l + w * 0.08, t + h * 0.22),
                pos2(l + w * 0.42, t + h * 0.22),
                pos2(l + w * 0.52, t + h * 0.34),
                pos2(l + w * 0.92, t + h * 0.34),
                pos2(l + w * 0.92, t + h * 0.84),
                pos2(l + w * 0.08, t + h * 0.84),
                pos2(l + w * 0.08, t + h * 0.22),
            ];
            p.add(egui::Shape::line(pts, s));
        }
        IconKind::Save => {
            let box_r = Rect::from_min_max(pos2(l + w * 0.12, t + h * 0.12), pos2(l + w * 0.88, t + h * 0.88));
            p.rect_stroke(box_r, 1.5, s);
            // Top shutter
            let top_r = Rect::from_min_max(pos2(l + w * 0.28, t + h * 0.12), pos2(l + w * 0.70, t + h * 0.40));
            p.rect_stroke(top_r, 0.5, s_thin);
            // Bottom label
            let bot_r = Rect::from_min_max(pos2(l + w * 0.26, t + h * 0.56), pos2(l + w * 0.74, t + h * 0.88));
            p.rect_stroke(bot_r, 0.5, s_thin);
        }
        IconKind::SaveAll => {
            // Back floppy offset
            p.line_segment([pos2(l + w * 0.28, t + h * 0.08), pos2(l + w * 0.92, t + h * 0.08)], s_thin);
            p.line_segment([pos2(l + w * 0.92, t + h * 0.08), pos2(l + w * 0.92, t + h * 0.72)], s_thin);
            let front = Rect::from_min_max(pos2(l + w * 0.08, t + h * 0.24), pos2(l + w * 0.76, t + h * 0.92));
            p.rect_stroke(front, 1.2, s);
            p.rect_stroke(
                Rect::from_min_max(pos2(l + w * 0.22, t + h * 0.24), pos2(l + w * 0.58, t + h * 0.48)),
                0.5,
                s_thin,
            );
        }
        IconKind::Undo => {
            let pts = vec![
                pos2(l + w * 0.20, t + h * 0.40),
                pos2(l + w * 0.68, t + h * 0.40),
                pos2(l + w * 0.84, t + h * 0.54),
                pos2(l + w * 0.84, t + h * 0.70),
                pos2(l + w * 0.68, t + h * 0.82),
                pos2(l + w * 0.36, t + h * 0.82),
            ];
            p.add(egui::Shape::line(pts, s));
            p.line_segment([pos2(l + w * 0.20, t + h * 0.40), pos2(l + w * 0.40, t + h * 0.20)], s);
            p.line_segment([pos2(l + w * 0.20, t + h * 0.40), pos2(l + w * 0.40, t + h * 0.58)], s);
        }
        IconKind::Redo => {
            let pts = vec![
                pos2(l + w * 0.80, t + h * 0.40),
                pos2(l + w * 0.32, t + h * 0.40),
                pos2(l + w * 0.16, t + h * 0.54),
                pos2(l + w * 0.16, t + h * 0.70),
                pos2(l + w * 0.32, t + h * 0.82),
                pos2(l + w * 0.64, t + h * 0.82),
            ];
            p.add(egui::Shape::line(pts, s));
            p.line_segment([pos2(l + w * 0.80, t + h * 0.40), pos2(l + w * 0.60, t + h * 0.20)], s);
            p.line_segment([pos2(l + w * 0.80, t + h * 0.40), pos2(l + w * 0.60, t + h * 0.58)], s);
        }
        IconKind::Cut => {
            p.circle_stroke(pos2(l + w * 0.28, t + h * 0.76), w * 0.14, s_thin);
            p.circle_stroke(pos2(l + w * 0.72, t + h * 0.76), w * 0.14, s_thin);
            p.line_segment([pos2(l + w * 0.35, t + h * 0.64), pos2(l + w * 0.76, t + h * 0.16)], s);
            p.line_segment([pos2(l + w * 0.65, t + h * 0.64), pos2(l + w * 0.24, t + h * 0.16)], s);
        }
        IconKind::Copy => {
            let back = Rect::from_min_max(pos2(l + w * 0.32, t + h * 0.10), pos2(l + w * 0.88, t + h * 0.70));
            let front = Rect::from_min_max(pos2(l + w * 0.12, t + h * 0.30), pos2(l + w * 0.68, t + h * 0.90));
            p.rect_stroke(back, 1.2, s_thin);
            p.rect_stroke(front, 1.2, s);
        }
        IconKind::Paste => {
            let board = Rect::from_min_max(pos2(l + w * 0.18, t + h * 0.20), pos2(l + w * 0.82, t + h * 0.90));
            let clip = Rect::from_min_max(pos2(l + w * 0.34, t + h * 0.10), pos2(l + w * 0.66, t + h * 0.28));
            p.rect_stroke(board, 1.5, s);
            p.rect_stroke(clip, 1.0, s_thin);
            p.line_segment([pos2(l + w * 0.32, t + h * 0.52), pos2(l + w * 0.68, t + h * 0.52)], s_thin);
            p.line_segment([pos2(l + w * 0.32, t + h * 0.70), pos2(l + w * 0.60, t + h * 0.70)], s_thin);
        }
        IconKind::Find => {
            let center = pos2(l + w * 0.43, t + h * 0.43);
            p.circle_stroke(center, w * 0.28, s);
            p.line_segment([pos2(l + w * 0.64, t + h * 0.64), pos2(l + w * 0.90, t + h * 0.90)], Stroke::new(1.7_f32, fg));
        }
        IconKind::Replace => {
            // Double swap arrows
            p.line_segment([pos2(l + w * 0.14, t + h * 0.32), pos2(l + w * 0.84, t + h * 0.32)], s);
            p.line_segment([pos2(l + w * 0.66, t + h * 0.16), pos2(l + w * 0.84, t + h * 0.32)], s);
            p.line_segment([pos2(l + w * 0.66, t + h * 0.48), pos2(l + w * 0.84, t + h * 0.32)], s);
            p.line_segment([pos2(l + w * 0.86, t + h * 0.68), pos2(l + w * 0.16, t + h * 0.68)], s_acc);
            p.line_segment([pos2(l + w * 0.34, t + h * 0.52), pos2(l + w * 0.16, t + h * 0.68)], s_acc);
            p.line_segment([pos2(l + w * 0.34, t + h * 0.84), pos2(l + w * 0.16, t + h * 0.68)], s_acc);
        }
        IconKind::FindInFiles => {
            // Folder + small magnifier
            let pts = vec![
                pos2(l + w * 0.08, t + h * 0.22),
                pos2(l + w * 0.40, t + h * 0.22),
                pos2(l + w * 0.48, t + h * 0.32),
                pos2(l + w * 0.84, t + h * 0.32),
                pos2(l + w * 0.84, t + h * 0.52),
            ];
            p.add(egui::Shape::line(pts, s_thin));
            p.line_segment([pos2(l + w * 0.08, t + h * 0.22), pos2(l + w * 0.08, t + h * 0.78)], s_thin);
            p.line_segment([pos2(l + w * 0.08, t + h * 0.78), pos2(l + w * 0.44, t + h * 0.78)], s_thin);
            p.circle_stroke(pos2(l + w * 0.66, t + h * 0.66), w * 0.19, s_acc);
            p.line_segment([pos2(l + w * 0.80, t + h * 0.80), pos2(l + w * 0.94, t + h * 0.94)], s_acc);
        }
        IconKind::WordWrap => {
            p.line_segment([pos2(l + w * 0.12, t + h * 0.22), pos2(l + w * 0.88, t + h * 0.22)], s);
            let pts = vec![
                pos2(l + w * 0.12, t + h * 0.50),
                pos2(l + w * 0.80, t + h * 0.50),
                pos2(l + w * 0.88, t + h * 0.60),
                pos2(l + w * 0.88, t + h * 0.70),
                pos2(l + w * 0.80, t + h * 0.78),
                pos2(l + w * 0.44, t + h * 0.78),
            ];
            p.add(egui::Shape::line(pts, s));
            p.line_segment([pos2(l + w * 0.44, t + h * 0.78), pos2(l + w * 0.58, t + h * 0.66)], s);
            p.line_segment([pos2(l + w * 0.44, t + h * 0.78), pos2(l + w * 0.58, t + h * 0.90)], s);
        }
        IconKind::ShowSymbols => {
            // Classic Pilcrow ¶
            p.line_segment([pos2(l + w * 0.54, t + h * 0.16), pos2(l + w * 0.54, t + h * 0.88)], s);
            p.line_segment([pos2(l + w * 0.74, t + h * 0.16), pos2(l + w * 0.74, t + h * 0.88)], s);
            p.line_segment([pos2(l + w * 0.40, t + h * 0.16), pos2(l + w * 0.82, t + h * 0.16)], s);
            p.circle_stroke(pos2(l + w * 0.40, t + h * 0.34), w * 0.16, s);
        }
        IconKind::ZoomIn => {
            let c = pos2(l + w * 0.44, t + h * 0.44);
            p.circle_stroke(c, w * 0.30, s);
            p.line_segment([pos2(c.x - w * 0.14, c.y), pos2(c.x + w * 0.14, c.y)], s_thin);
            p.line_segment([pos2(c.x, c.y - h * 0.14), pos2(c.x, c.y + h * 0.14)], s_thin);
            p.line_segment([pos2(l + w * 0.66, t + h * 0.66), pos2(l + w * 0.90, t + h * 0.90)], Stroke::new(1.6_f32, fg));
        }
        IconKind::ZoomOut => {
            let c = pos2(l + w * 0.44, t + h * 0.44);
            p.circle_stroke(c, w * 0.30, s);
            p.line_segment([pos2(c.x - w * 0.14, c.y), pos2(c.x + w * 0.14, c.y)], s_thin);
            p.line_segment([pos2(l + w * 0.66, t + h * 0.66), pos2(l + w * 0.90, t + h * 0.90)], Stroke::new(1.6_f32, fg));
        }
        IconKind::SplitView => {
            let frame = Rect::from_min_max(pos2(l + w * 0.10, t + h * 0.16), pos2(l + w * 0.90, t + h * 0.84));
            p.rect_stroke(frame, 1.5, s);
            p.line_segment([pos2(cx, t + h * 0.16), pos2(cx, t + h * 0.84)], s);
        }
        IconKind::SplitVertical => {
            let frame = Rect::from_min_max(pos2(l + w * 0.10, t + h * 0.16), pos2(l + w * 0.90, t + h * 0.84));
            p.rect_stroke(frame, 1.5, s);
            p.line_segment([pos2(l + w * 0.10, cy), pos2(l + w * 0.90, cy)], s);
        }
        IconKind::SplitGrid => {
            let frame = Rect::from_min_max(pos2(l + w * 0.10, t + h * 0.16), pos2(l + w * 0.90, t + h * 0.84));
            p.rect_stroke(frame, 1.5, s);
            p.line_segment([pos2(cx, t + h * 0.16), pos2(cx, t + h * 0.84)], s_thin);
            p.line_segment([pos2(l + w * 0.10, cy), pos2(l + w * 0.90, cy)], s_thin);
        }
        IconKind::CompareDiff => {
            // +/- diff bars
            p.line_segment([pos2(l + w * 0.14, t + h * 0.32), pos2(l + w * 0.44, t + h * 0.32)], s_acc);
            p.line_segment([pos2(l + w * 0.29, t + h * 0.17), pos2(l + w * 0.29, t + h * 0.47)], s_acc);
            p.line_segment([pos2(l + w * 0.56, t + h * 0.32), pos2(l + w * 0.88, t + h * 0.32)], s);
            p.line_segment([pos2(l + w * 0.14, t + h * 0.72), pos2(l + w * 0.44, t + h * 0.72)], Stroke::new(1.4_f32, Color32::from_rgb(230, 95, 95)));
            p.line_segment([pos2(l + w * 0.56, t + h * 0.72), pos2(l + w * 0.88, t + h * 0.72)], s);
        }
        IconKind::MarkdownPreview => {
            // Crisp eye outline + pupil (Preview icon)
            let top_arc = vec![
                pos2(l + w * 0.08, cy),
                pos2(l + w * 0.30, t + h * 0.24),
                pos2(cx, t + h * 0.18),
                pos2(l + w * 0.70, t + h * 0.24),
                pos2(l + w * 0.92, cy),
            ];
            let bot_arc = vec![
                pos2(l + w * 0.08, cy),
                pos2(l + w * 0.30, t + h * 0.76),
                pos2(cx, t + h * 0.82),
                pos2(l + w * 0.70, t + h * 0.76),
                pos2(l + w * 0.92, cy),
            ];
            p.add(egui::Shape::line(top_arc, s));
            p.add(egui::Shape::line(bot_arc, s));
            p.circle_filled(r.center(), w * 0.16, accent);
        }
        IconKind::Wysiwyg => {
            // Confluence-style rich document page with heading bar + lines + accent pen
            let page = Rect::from_min_max(pos2(l + w * 0.14, t + h * 0.10), pos2(l + w * 0.86, t + h * 0.90));
            p.rect_stroke(page, 1.8, s);
            // Bold heading bar
            p.line_segment([pos2(l + w * 0.26, t + h * 0.30), pos2(l + w * 0.64, t + h * 0.30)], Stroke::new(2.0_f32, accent));
            // Body lines
            p.line_segment([pos2(l + w * 0.26, t + h * 0.50), pos2(l + w * 0.74, t + h * 0.50)], s_thin);
            p.line_segment([pos2(l + w * 0.26, t + h * 0.66), pos2(l + w * 0.58, t + h * 0.66)], s_thin);
            // Small check/accent dot bottom-right
            p.circle_filled(pos2(l + w * 0.72, t + h * 0.72), w * 0.09, accent);
        }
        IconKind::FolderTree => {
            let box_r = Rect::from_min_max(pos2(l + w * 0.10, t + h * 0.14), pos2(l + w * 0.90, t + h * 0.86));
            p.rect_stroke(box_r, 1.5, s);
            p.line_segment([pos2(l + w * 0.38, t + h * 0.14), pos2(l + w * 0.38, t + h * 0.86)], s_thin);
            p.line_segment([pos2(l + w * 0.18, t + h * 0.34), pos2(l + w * 0.30, t + h * 0.34)], s_thin);
            p.line_segment([pos2(l + w * 0.18, t + h * 0.52), pos2(l + w * 0.30, t + h * 0.52)], s_thin);
            p.line_segment([pos2(l + w * 0.18, t + h * 0.70), pos2(l + w * 0.30, t + h * 0.70)], s_thin);
        }
        IconKind::FunctionList => {
            // Curly braces { }
            p.text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                "fx",
                egui::FontId::monospace(11.5),
                fg,
            );
        }
        IconKind::Minimap => {
            let box_r = Rect::from_min_max(pos2(l + w * 0.10, t + h * 0.14), pos2(l + w * 0.90, t + h * 0.86));
            p.rect_stroke(box_r, 1.5, s);
            p.line_segment([pos2(l + w * 0.64, t + h * 0.14), pos2(l + w * 0.64, t + h * 0.86)], s_thin);
            p.rect_filled(
                Rect::from_min_max(pos2(l + w * 0.69, t + h * 0.24), pos2(l + w * 0.85, t + h * 0.48)),
                1.0,
                accent,
            );
        }
        IconKind::MacroRecord => {
            p.circle_filled(r.center(), w * 0.30, Color32::from_rgb(228, 72, 72));
            p.circle_stroke(r.center(), w * 0.40, Stroke::new(1.1_f32, Color32::from_rgb(228, 72, 72)));
        }
        IconKind::MacroStop => {
            let sq = Rect::from_center_size(r.center(), vec2(w * 0.56, h * 0.56));
            p.rect_filled(sq, 1.5, Color32::from_rgb(228, 72, 72));
        }
        IconKind::MacroPlay => {
            let tri = vec![
                pos2(l + w * 0.26, t + h * 0.18),
                pos2(l + w * 0.84, cy),
                pos2(l + w * 0.26, t + h * 0.82),
            ];
            p.add(egui::Shape::convex_polygon(tri, accent, Stroke::NONE));
        }
        IconKind::ThemeSun => {
            p.circle_stroke(r.center(), w * 0.22, s);
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let p0 = pos2(cx + ang.cos() * w * 0.32, cy + ang.sin() * h * 0.32);
                let p1 = pos2(cx + ang.cos() * w * 0.44, cy + ang.sin() * h * 0.44);
                p.line_segment([p0, p1], s_thin);
            }
        }
        IconKind::ThemeMoon => {
            p.circle_stroke(pos2(cx - w * 0.04, cy), w * 0.32, s);
            p.circle_filled(pos2(cx + w * 0.14, cy - h * 0.10), w * 0.22, Color32::TRANSPARENT);
            // Simple crescent stroke
            let pts = vec![
                pos2(cx + w * 0.14, t + h * 0.18),
                pos2(cx + w * 0.02, t + h * 0.40),
                pos2(cx + w * 0.14, t + h * 0.64),
                pos2(cx + w * 0.34, t + h * 0.72),
            ];
            p.add(egui::Shape::line(pts, s_thin));
        }
        IconKind::Palette => {
            p.circle_stroke(r.center(), w * 0.38, s);
            p.circle_filled(pos2(cx - w * 0.14, cy - h * 0.10), 1.6, Color32::from_rgb(235, 95, 95));
            p.circle_filled(pos2(cx + w * 0.10, cy - h * 0.14), 1.6, Color32::from_rgb(90, 195, 115));
            p.circle_filled(pos2(cx + w * 0.14, cy + h * 0.10), 1.6, Color32::from_rgb(85, 160, 240));
        }
        IconKind::CloseSmall => {
            p.line_segment([pos2(l + w * 0.22, t + h * 0.22), pos2(l + w * 0.78, t + h * 0.78)], s_thin);
            p.line_segment([pos2(l + w * 0.78, t + h * 0.22), pos2(l + w * 0.22, t + h * 0.78)], s_thin);
        }
        IconKind::PlusSmall => {
            p.line_segment([pos2(cx, t + h * 0.20), pos2(cx, t + h * 0.80)], s);
            p.line_segment([pos2(l + w * 0.20, cy), pos2(l + w * 0.80, cy)], s);
        }
    }
}
