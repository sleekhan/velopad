use icu_normalizer::ComposingNormalizer;
use std::borrow::Cow;

pub mod app;
pub mod fonts;
pub mod icons;
pub mod panels;
pub mod preferences;
pub mod preview;
pub mod wysiwyg;

/// Compose Unicode for file labels while keeping the original filesystem path for I/O.
fn normalize_path_label(label: &str) -> Cow<'_, str> {
    ComposingNormalizer::new_nfc().normalize(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn displays_decomposed_korean_path_as_composed_text() {
        let path = "문서/\u{1112}\u{1161}\u{11AB}\u{1100}\u{1173}\u{11AF}.txt";
        assert_eq!(normalize_path_label(path), "문서/한글.txt");
        assert_eq!(normalize_path_label("문서/한글.txt"), "문서/한글.txt");
        assert_eq!(normalize_path_label("ㄱ.txt"), "ㄱ.txt");
    }
}
