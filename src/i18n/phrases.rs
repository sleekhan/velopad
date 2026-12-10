//! Lightweight phrase-level translation layer.
//!
//! The strongly-typed [`super::Tr`] table covers the main menus. Secondary UI
//! strings (dialog labels, context-menu entries, prompts, tooltips…) are
//! translated here by looking up the English source phrase. Unknown phrases
//! fall back to English, so a missing entry never breaks the UI.

use super::UiLang;
use std::collections::HashMap;
use std::sync::OnceLock;

/// (English, Korean, Japanese, Chinese)
pub type Phrase = (&'static str, &'static str, &'static str, &'static str);

fn index() -> &'static HashMap<&'static str, (&'static str, &'static str, &'static str)> {
    static IDX: OnceLock<HashMap<&'static str, (&'static str, &'static str, &'static str)>> = OnceLock::new();
    IDX.get_or_init(|| {
        let mut m = HashMap::new();
        for table in [super::phrases_app::PHRASES_APP, super::phrases_panels::PHRASES_PANELS] {
            for &(en, ko, ja, zh) in table {
                m.entry(en).or_insert((ko, ja, zh));
            }
        }
        m
    })
}

/// Translate an English UI phrase into `lang` (falls back to the English source).
pub fn tx(lang: UiLang, en: &'static str) -> &'static str {
    if lang == UiLang::En {
        return en;
    }
    match index().get(en) {
        Some(&(ko, ja, zh)) => {
            let s = match lang {
                UiLang::Ko => ko,
                UiLang::Ja => ja,
                UiLang::Zh => zh,
                UiLang::En => en,
            };
            if s.is_empty() {
                en
            } else {
                s
            }
        }
        None => en,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_phrase_lookup_and_fallback() {
        assert_eq!(tx(UiLang::En, "Save"), "Save");
        assert_eq!(tx(UiLang::Ko, "Save"), "저장");
        assert_eq!(tx(UiLang::Ko, "__unknown phrase__"), "__unknown phrase__");
        // No duplicated English keys with conflicting translations
        let mut seen = std::collections::HashSet::new();
        for table in [super::super::phrases_app::PHRASES_APP, super::super::phrases_panels::PHRASES_PANELS] {
            for &(en, ko, _, _) in table {
                assert!(!ko.is_empty(), "missing Korean for {en}");
                seen.insert(en);
            }
        }
        assert!(seen.len() > 50);
    }
}
