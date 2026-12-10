use crate::core::document::{CaseTransform, Document, SortKind};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum MacroAction {
    InsertText(String),
    NewLine,
    Backspace,
    DeleteForward,
    DuplicateLine,
    MoveLineUp,
    MoveLineDown,
    TrimTrailing,
    TrimLeading,
    TrimBoth,
    RemoveEmptyLines(bool),
    RemoveDuplicateLines(bool),
    ReverseLines,
    ToggleLineComment,
    Indent,
    Unindent,
    JoinLines,
    CaseUpper,
    CaseLower,
    CaseProper,
    CaseSentence,
    CaseInvert,
    SortLexAsc,
    SortLexDesc,
    GotoNextLine,
    InsertBlankLineBelow,
    MoveLeft,
    MoveRight,
    MoveUp,
    MoveDown,
    LineStart,
    LineEnd,
    ReplaceAll {
        find: String,
        replace: String,
        match_case: bool,
        regex: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedMacro {
    pub name: String,
    pub actions: Vec<MacroAction>,
}

#[derive(Debug, Default)]
pub struct MacroEngine {
    pub recording: bool,
    pub current: Vec<MacroAction>,
    pub saved: Vec<SavedMacro>,
}

impl MacroEngine {
    pub fn start_recording(&mut self) {
        self.current.clear();
        self.recording = true;
    }

    pub fn stop_recording(&mut self) {
        self.recording = false;
    }

    pub fn record(&mut self, action: MacroAction) {
        if self.recording {
            self.current.push(action);
        }
    }

    pub fn save_current(&mut self, name: String) -> bool {
        if self.current.is_empty() || name.trim().is_empty() {
            return false;
        }
        let clean = name.trim().to_string();
        if let Some(existing) = self.saved.iter_mut().find(|m| m.name == clean) {
            existing.actions = self.current.clone();
        } else {
            self.saved.push(SavedMacro {
                name: clean,
                actions: self.current.clone(),
            });
        }
        true
    }

    pub fn load_from_file(&mut self, path: &Path) {
        if let Ok(data) = std::fs::read_to_string(path) {
            if let Ok(list) = serde_json::from_str::<Vec<SavedMacro>>(&data) {
                self.saved = list;
            }
        }
    }

    pub fn persist_to_file(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&self.saved) {
            let _ = std::fs::write(path, json);
        }
    }
}

pub fn run_macro_actions(
    doc: &mut Document,
    actions: &[MacroAction],
    times: usize,
    until_eof: bool,
    tab_width: usize,
    use_spaces: bool,
) -> usize {
    if actions.is_empty() || doc.read_only {
        return 0;
    }
    let mut executed = 0usize;
    let limit = if until_eof { 5000 } else { times };

    for _ in 0..limit {
        let prev_line = doc.cursor_line_col().0;
        let prev_len = doc.text.len();
        for act in actions {
            apply_single_action(doc, act, tab_width, use_spaces);
        }
        executed += 1;
        if until_eof {
            let cur_line = doc.cursor_line_col().0;
            if cur_line >= doc.line_count() || (cur_line == prev_line && doc.text.len() == prev_len) {
                break;
            }
        }
    }
    executed
}

fn line_bounds(chars: &[char], c: usize) -> (usize, usize) {
    let c = c.min(chars.len());
    let s = chars[..c].iter().rposition(|&ch| ch == '\n').map(|i| i + 1).unwrap_or(0);
    let e = chars[c..].iter().position(|&ch| ch == '\n').map(|i| c + i).unwrap_or(chars.len());
    (s, e)
}

fn move_caret(doc: &mut Document, f: impl Fn(&[char], usize, ()) -> usize) {
    let chars: Vec<char> = doc.text.chars().collect();
    doc.cursor_char = f(&chars, doc.cursor_char.min(chars.len()), ());
    doc.selection_chars = None;
    doc.pending_cursor_sync = true;
}

fn apply_single_action(doc: &mut Document, act: &MacroAction, tab_width: usize, use_spaces: bool) {
    match act {
        MacroAction::InsertText(s) => doc.replace_selection_or_insert(s),
        MacroAction::NewLine => doc.replace_selection_or_insert("\n"),
        MacroAction::Backspace => {
            doc.delete_backward();
        }
        MacroAction::DeleteForward => {
            doc.delete_forward();
        }
        MacroAction::DuplicateLine => doc.duplicate_current_line_or_selection(),
        MacroAction::MoveLineUp => doc.move_current_line(true),
        MacroAction::MoveLineDown => doc.move_current_line(false),
        MacroAction::TrimTrailing => doc.trim_trailing_space(),
        MacroAction::TrimLeading => doc.trim_leading_space(),
        MacroAction::TrimBoth => doc.trim_both_space(),
        MacroAction::RemoveEmptyLines(b) => doc.remove_empty_lines(*b),
        MacroAction::RemoveDuplicateLines(c) => doc.remove_duplicate_lines(*c),
        MacroAction::ReverseLines => doc.reverse_lines(),
        MacroAction::ToggleLineComment => doc.toggle_line_comment(),
        MacroAction::Indent => doc.indent_lines(tab_width, use_spaces),
        MacroAction::Unindent => doc.unindent_lines(tab_width),
        MacroAction::JoinLines => doc.join_lines(),
        MacroAction::CaseUpper => doc.convert_case(CaseTransform::Upper),
        MacroAction::CaseLower => doc.convert_case(CaseTransform::Lower),
        MacroAction::CaseProper => doc.convert_case(CaseTransform::Proper),
        MacroAction::CaseSentence => doc.convert_case(CaseTransform::Sentence),
        MacroAction::CaseInvert => doc.convert_case(CaseTransform::Invert),
        MacroAction::SortLexAsc => doc.sort_lines(SortKind::LexAsc),
        MacroAction::SortLexDesc => doc.sort_lines(SortKind::LexDesc),
        MacroAction::GotoNextLine => {
            let cur = doc.cursor_line_col().0;
            doc.goto_line(cur + 1);
        }
        MacroAction::InsertBlankLineBelow => doc.insert_blank_line(false),
        MacroAction::MoveLeft => move_caret(doc, |_, c, _| c.saturating_sub(1)),
        MacroAction::MoveRight => move_caret(doc, |chars, c, _| (c + 1).min(chars.len())),
        MacroAction::LineStart => move_caret(doc, |chars, c, _| line_bounds(chars, c).0),
        MacroAction::LineEnd => move_caret(doc, |chars, c, _| line_bounds(chars, c).1),
        MacroAction::MoveUp => move_caret(doc, |chars, c, _| {
            let (s, _) = line_bounds(chars, c);
            if s == 0 {
                return c;
            }
            let col = c - s;
            let (ps, pe) = line_bounds(chars, s - 1);
            (ps + col).min(pe)
        }),
        MacroAction::MoveDown => move_caret(doc, |chars, c, _| {
            let (s, e) = line_bounds(chars, c);
            if e >= chars.len() {
                return c;
            }
            let col = c - s;
            let (ns, ne) = line_bounds(chars, e + 1);
            (ns + col).min(ne)
        }),
        MacroAction::ReplaceAll {
            find,
            replace,
            match_case,
            regex,
        } => {
            let mut q = crate::core::search::SearchQuery::default();
            q.find_text = find.clone();
            q.replace_text = replace.clone();
            q.match_case = *match_case;
            q.mode = if *regex {
                crate::core::search::SearchMode::Regex
            } else {
                crate::core::search::SearchMode::Normal
            };
            if let Ok((new_text, count)) = crate::core::search::replace_all_in_text(&doc.text, &q) {
                if count > 0 {
                    doc.push_undo();
                    doc.text = new_text;
                    doc.update_dirty();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_text_newline_and_backspace_replay() {
        let mut doc = Document::new_untitled(1, 1);
        let actions = vec![
            MacroAction::InsertText("hello".to_string()),
            MacroAction::NewLine,
            MacroAction::InsertText("worldx".to_string()),
            MacroAction::Backspace,
        ];
        let runs = run_macro_actions(&mut doc, &actions, 1, false, 4, true);
        assert_eq!(runs, 1);
        assert_eq!(doc.text, "hello\nworld");
        assert_eq!(doc.cursor_char, doc.text.chars().count());
    }

    #[test]
    fn empty_macro_is_a_noop() {
        let mut doc = Document::new_untitled(1, 1);
        doc.text = "keep".to_string();
        assert_eq!(run_macro_actions(&mut doc, &[], 3, false, 4, true), 0);
        assert_eq!(doc.text, "keep");
    }
}
