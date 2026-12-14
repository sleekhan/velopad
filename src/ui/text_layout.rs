use egui::text::{Galley, LayoutJob};
use egui::{Color32, FontId, FontSelection, Ui};
use icu_normalizer::properties::CanonicalComposition;
use std::ops::Range;
use std::sync::Arc;

struct ComposedSyllable {
    glyph_index: usize,
    source: Range<usize>,
    removed_bytes: usize,
}

pub(super) fn layout_hangul_singleline(ui: &Ui, text: &str, width: f32) -> Arc<Galley> {
    hangul_singleline_style(
        FontSelection::Default.resolve(ui.style()),
        ui.visuals()
            .override_text_color
            .unwrap_or_else(|| ui.visuals().widgets.inactive.text_color()),
    )(ui, text, width)
}

pub(super) fn hangul_singleline_style(
    font: FontId,
    color: Color32,
) -> impl FnMut(&Ui, &str, f32) -> Arc<Galley> {
    move |ui, text, _width| {
        layout_hangul(
            ui,
            LayoutJob::simple_singleline(text.to_owned(), font.clone(), color),
        )
    }
}

/// Render modern Hangul syllables while retaining the source character offsets for selection.
pub(super) fn layout_hangul(ui: &Ui, job: LayoutJob) -> Arc<Galley> {
    if job.text.is_ascii()
        || !job
            .text
            .contains(|c| matches!(c, '\u{1161}'..='\u{1175}' | '\u{11a8}'..='\u{11c2}'))
    {
        return ui.fonts(|fonts| fonts.layout_job(job));
    }

    let composer = CanonicalComposition::new();
    let mut display = String::with_capacity(job.text.len());
    let mut syllables = Vec::new();
    let mut chars = job.text.char_indices().peekable();
    let mut glyph_index = 0;
    let mut removed_bytes = 0;
    while let Some((start, first)) = chars.next() {
        let mut glyph = first;
        while let Some(composed) = chars
            .peek()
            .filter(|(_, next)| matches!(next, '\u{1161}'..='\u{1175}' | '\u{11a8}'..='\u{11c2}'))
            .and_then(|&(_, next)| composer.compose(glyph, next))
        {
            glyph = composed;
            chars.next();
        }
        if glyph != first {
            let end = chars.peek().map_or(job.text.len(), |&(index, _)| index);
            syllables.push(ComposedSyllable {
                glyph_index,
                source: start..end,
                removed_bytes,
            });
            removed_bytes += end - start - glyph.len_utf8();
        }
        display.push(glyph);
        glyph_index += 1;
    }
    if syllables.is_empty() {
        return ui.fonts(|fonts| fonts.layout_job(job));
    }

    // Every modern Hangul component and composed syllable occupies three UTF-8 bytes.
    // Keep the first component's style when a syllable spans multiple sections.
    let display_byte = |index: usize| {
        let position = syllables.partition_point(|s| s.source.start < index);
        if let Some(syllable) = position.checked_sub(1).map(|i| &syllables[i]) {
            let removed = index.min(syllable.source.end) - (syllable.source.start + 3);
            index - syllable.removed_bytes - removed
        } else {
            index
        }
    };
    let mut display_job = LayoutJob {
        text: display,
        ..job.clone()
    };
    for section in &mut display_job.sections {
        section.byte_range =
            display_byte(section.byte_range.start)..display_byte(section.byte_range.end);
    }

    let mut galley = ui.fonts(|fonts| fonts.layout_job(display_job));
    let galley_mut = Arc::make_mut(&mut galley);
    let mut composed = syllables.iter().peekable();
    let mut row_start = 0;
    for row in &mut galley_mut.rows {
        let row_end = row_start + row.glyphs.len();
        if composed.peek().is_some_and(|s| s.glyph_index < row_end) {
            let glyphs = std::mem::take(&mut row.glyphs);
            row.glyphs.reserve(glyphs.len());
            for (index, mut glyph) in (row_start..row_end).zip(glyphs) {
                if let Some(syllable) = composed.next_if(|s| s.glyph_index == index) {
                    // Restore the source characters as cursor positions. The row mesh
                    // still paints the single composed glyph produced by egui.
                    let mut source = job.text[syllable.source.clone()].chars();
                    glyph.chr = source.next().unwrap();
                    row.glyphs.push(glyph);
                    glyph.pos.x = glyph.max_x();
                    glyph.advance_width = 0.0;
                    glyph.uv_rect = Default::default();
                    row.glyphs.extend(source.map(|chr| {
                        let mut continuation = glyph;
                        continuation.chr = chr;
                        continuation
                    }));
                } else {
                    row.glyphs.push(glyph);
                }
            }
        }
        row_start = row_end + usize::from(row.ends_with_newline);
    }
    galley_mut.job = Arc::new(job);
    galley
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::text::{CCursor, TextFormat};

    #[test]
    fn composed_glyphs_keep_original_offsets_and_styles_across_wraps() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let source = "a\u{1112}\u{1161}\u{11ab}b long ASCII line\n그\u{11af}!";
                let base = TextFormat::simple(FontId::monospace(14.0), Color32::WHITE);
                let accent = TextFormat::simple(FontId::monospace(14.0), Color32::RED);
                let mut job = LayoutJob::default();
                job.wrap.max_width = 24.0;
                job.wrap.break_anywhere = true;
                job.append("a\u{1112}", 0.0, base.clone());
                job.append("\u{1161}\u{11ab}b long ASCII line", 0.0, accent.clone());
                job.append("\n그\u{11af}!", 0.0, base.clone());
                let mut composed = job.clone();
                composed.text.clear();
                composed.sections.clear();
                composed.append("a한", 0.0, base.clone());
                composed.append("b long ASCII line", 0.0, accent);
                composed.append("\n글!", 0.0, base);

                let expected = ui.fonts(|fonts| fonts.layout_job(composed));
                let galley = layout_hangul(ui, job);
                assert_eq!(galley.text(), source);
                assert_eq!(galley.rows.len(), expected.rows.len());
                assert!(galley.rows.len() > source.lines().count());
                let mut displayed_source = String::new();
                for (row, expected_row) in galley.rows.iter().zip(&expected.rows) {
                    assert_eq!(row.visuals, expected_row.visuals);
                    displayed_source.push_str(&row.text());
                    if row.ends_with_newline {
                        displayed_source.push('\n');
                    }
                }
                assert_eq!(displayed_source, source);
                assert_eq!(galley.end().ccursor.index, source.chars().count());
                let source_b = galley.from_ccursor(CCursor::new(4));
                let composed_b = expected.from_ccursor(CCursor::new(2));
                assert_eq!(
                    galley.pos_from_cursor(&source_b),
                    expected.pos_from_cursor(&composed_b)
                );
            });
        });
    }
}
