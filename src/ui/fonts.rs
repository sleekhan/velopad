use egui::{FontData, FontDefinitions, FontFamily};
use std::path::Path;

/// Label used in the Preferences dialog for the automatic / system default face.
pub const SYSTEM_FONT_LABEL: &str = "System Monospace";

/// Curated monospace font families that ship with (or are commonly installed on)
/// macOS. `font_family` in the settings stores one of these display names.
/// The third tuple element is the face index for `.ttc` collections.
pub const MONO_FONTS: &[(&str, &str, u32)] = &[
    ("SF Mono", "/System/Library/Fonts/SFNSMono.ttf", 0),
    ("Menlo", "/System/Library/Fonts/Menlo.ttc", 0),
    ("Monaco", "/System/Library/Fonts/Monaco.ttf", 0),
    ("Courier New", "/System/Library/Fonts/Supplemental/Courier New.ttf", 0),
    ("Andale Mono", "/System/Library/Fonts/Supplemental/Andale Mono.ttf", 0),
    ("PT Mono", "/Library/Fonts/PT Mono.ttf", 0),
    ("D2Coding", "/Library/Fonts/D2Coding.ttf", 0),
    ("Nanum Gothic Coding", "/Library/Fonts/NanumGothicCoding.ttf", 0),
    ("JetBrains Mono", "/Library/Fonts/JetBrainsMono-Regular.ttf", 0),
    ("Fira Code", "/Library/Fonts/FiraCode-Regular.ttf", 0),
    ("Hack", "/Library/Fonts/Hack-Regular.ttf", 0),
    ("Source Code Pro", "/Library/Fonts/SourceCodePro-Regular.ttf", 0),
    ("IBM Plex Mono", "/Library/Fonts/IBMPlexMono-Regular.ttf", 0),
    ("Cascadia Code", "/Library/Fonts/CascadiaCode.ttf", 0),
];

/// Names of the monospace faces that can actually be loaded on this machine,
/// preceded by the automatic "System Monospace" entry.
pub fn monospace_font_names() -> Vec<String> {
    let mut names = vec![SYSTEM_FONT_LABEL.to_string()];
    for (name, path, _) in MONO_FONTS {
        if Path::new(path).exists() && !names.iter().any(|n| n == name) {
            names.push((*name).to_string());
        }
    }
    names
}

/// Load macOS system monospace & pure-TTF Korean/Japanese/Chinese fallback fonts
/// so UI labels and editor text render crisply in KO/EN/JA/ZH without tofu boxes.
///
/// `preferred` is the `font_family` from the settings. It may be empty (automatic
/// system default), the [`SYSTEM_FONT_LABEL`] sentinel, or one of the names in
/// [`MONO_FONTS`].
pub fn configure_fonts(ctx: &egui::Context, preferred: Option<&str>) {
    let mut fonts = FontDefinitions::default();
    let preferred = preferred.unwrap_or("").trim();

    // 1. Primary editor monospace face (user-selected or automatic default).
    let mut mono_loaded = false;
    if !preferred.is_empty() && preferred != SYSTEM_FONT_LABEL {
        if let Some(&(_, path, index)) = MONO_FONTS.iter().find(|(name, _, _)| *name == preferred) {
            if let Ok(bytes) = std::fs::read(path) {
                let mut fd = FontData::from_owned(bytes);
                fd.index = index;
                fonts.font_data.insert("user_mono".to_owned(), fd);
                fonts
                    .families
                    .entry(FontFamily::Monospace)
                    .or_default()
                    .insert(0, "user_mono".to_owned());
                mono_loaded = true;
            }
        }
    }

    // Automatic default: first available system monospace file.
    if !mono_loaded {
        for (_, path, index) in MONO_FONTS {
            if let Ok(bytes) = std::fs::read(path) {
                let mut fd = FontData::from_owned(bytes);
                fd.index = *index;
                fonts.font_data.insert("sys_mono".to_owned(), fd);
                fonts
                    .families
                    .entry(FontFamily::Monospace)
                    .or_default()
                    .insert(0, "sys_mono".to_owned());
                mono_loaded = true;
                break;
            }
        }
    }

    // Linux / other-platform fallback.
    if !mono_loaded {
        if let Ok(bytes) = std::fs::read("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf") {
            fonts
                .font_data
                .insert("sys_mono".to_owned(), FontData::from_owned(bytes));
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .insert(0, "sys_mono".to_owned());
        }
    }

    // 2. Pure-TTF CJK fonts (ab_glyph/egui 0.29 handles .ttf 100% reliably!)
    //    - AppleGothic.ttf: crisp Korean Hangul
    //    - Arial Unicode.ttf: comprehensive Korean + Japanese + Chinese + Unicode symbols
    let cjk_ttf_candidates = [
        ("sys_korean", "/System/Library/Fonts/Supplemental/AppleGothic.ttf"),
        ("sys_unicode", "/System/Library/Fonts/Supplemental/Arial Unicode.ttf"),
        ("sys_nanum", "/Library/Fonts/NanumGothic.ttf"),
    ];

    let mut loaded_any_cjk = false;
    for (key, path) in cjk_ttf_candidates {
        if let Ok(bytes) = std::fs::read(Path::new(path)) {
            fonts
                .font_data
                .insert(key.to_owned(), FontData::from_owned(bytes));
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .push(key.to_owned());
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .push(key.to_owned());
            loaded_any_cjk = true;
        }
    }

    // Fallback to .ttc with explicit face index 0 only if no .ttf was present
    if !loaded_any_cjk {
        for (key, path) in [
            ("sys_sdgothic", "/System/Library/Fonts/AppleSDGothicNeo.ttc"),
            ("sys_hiragino", "/System/Library/Fonts/Hiragino Sans GB.ttc"),
        ] {
            if let Ok(bytes) = std::fs::read(Path::new(path)) {
                let mut fd = FontData::from_owned(bytes);
                fd.index = 0;
                fonts.font_data.insert(key.to_owned(), fd);
                fonts
                    .families
                    .entry(FontFamily::Proportional)
                    .or_default()
                    .push(key.to_owned());
                fonts
                    .families
                    .entry(FontFamily::Monospace)
                    .or_default()
                    .push(key.to_owned());
            }
        }
    }

    ctx.set_fonts(fonts);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_font_is_always_offered() {
        assert_eq!(monospace_font_names()[0], SYSTEM_FONT_LABEL);
    }
}
