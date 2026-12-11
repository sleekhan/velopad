use crate::storage::backup::atomic_write_bytes;
use crate::storage::config::app_data_dir;
use egui::{Key, Modifiers};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ShortcutAction {
    // File
    NewTab,
    OpenFile,
    Save,
    SaveAs,
    SaveAll,
    Print,
    CloseTab,
    NextTab,
    PrevTab,
    // Edit
    Undo,
    Redo,
    DuplicateLine,
    JoinLines,
    MoveLineUp,
    MoveLineDown,
    ToggleLineComment,
    ToggleBlockComment,
    ColumnEditor,
    AutoComplete,
    UpperCase,
    LowerCase,
    // Search
    Find,
    Replace,
    FindInFiles,
    FindNext,
    FindPrev,
    IncrementalSearch,
    Mark,
    GotoLine,
    MatchingBrace,
    GotoDefinition,
    FindReferences,
    ToggleBookmark,
    NextBookmark,
    PrevBookmark,
    // View
    WordWrap,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    SplitView,
    SplitDown,
    MarkdownPreview,
    MarkdownWysiwyg,
    // Tools / Macro / Settings
    CompareDiff,
    MacroToggleRecord,
    MacroPlayback,
    RunCommand,
    Preferences,
    StyleConfigurator,
    ShortcutMapper,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutCategory {
    File,
    Edit,
    Search,
    View,
    ToolsMacro,
}

impl ShortcutAction {
    pub fn all() -> &'static [ShortcutAction] {
        use ShortcutAction::*;
        &[
            NewTab,
            OpenFile,
            Save,
            SaveAs,
            SaveAll,
            Print,
            CloseTab,
            NextTab,
            PrevTab,
            Undo,
            Redo,
            DuplicateLine,
            JoinLines,
            MoveLineUp,
            MoveLineDown,
            ToggleLineComment,
            ToggleBlockComment,
            ColumnEditor,
            AutoComplete,
            UpperCase,
            LowerCase,
            Find,
            Replace,
            FindInFiles,
            FindNext,
            FindPrev,
            IncrementalSearch,
            Mark,
            GotoLine,
            MatchingBrace,
            GotoDefinition,
            FindReferences,
            ToggleBookmark,
            NextBookmark,
            PrevBookmark,
            WordWrap,
            ZoomIn,
            ZoomOut,
            ZoomReset,
            SplitView,
            SplitDown,
            MarkdownPreview,
            MarkdownWysiwyg,
            CompareDiff,
            MacroToggleRecord,
            MacroPlayback,
            RunCommand,
            Preferences,
            StyleConfigurator,
            ShortcutMapper,
        ]
    }

    pub fn category(self) -> ShortcutCategory {
        use ShortcutAction::*;
        match self {
            NewTab | OpenFile | Save | SaveAs | SaveAll | Print | CloseTab | NextTab | PrevTab => {
                ShortcutCategory::File
            }
            Undo | Redo | DuplicateLine | JoinLines | MoveLineUp | MoveLineDown
            | ToggleLineComment | ToggleBlockComment | ColumnEditor | AutoComplete
            | UpperCase | LowerCase => ShortcutCategory::Edit,
            Find | Replace | FindInFiles | FindNext | FindPrev | IncrementalSearch | Mark
            | GotoLine | MatchingBrace | GotoDefinition | FindReferences | ToggleBookmark
            | NextBookmark | PrevBookmark => {
                ShortcutCategory::Search
            }
            WordWrap | ZoomIn | ZoomOut | ZoomReset | SplitView | SplitDown | MarkdownPreview | MarkdownWysiwyg => {
                ShortcutCategory::View
            }
            CompareDiff | MacroToggleRecord | MacroPlayback | RunCommand | Preferences
            | StyleConfigurator | ShortcutMapper => ShortcutCategory::ToolsMacro,
        }
    }

    pub fn label_en(self) -> &'static str {
        use ShortcutAction::*;
        match self {
            NewTab => "New File",
            OpenFile => "Open File",
            Save => "Save",
            SaveAs => "Save As",
            SaveAll => "Save All",
            Print => "Print",
            CloseTab => "Close Tab",
            NextTab => "Next Tab",
            PrevTab => "Previous Tab",
            Undo => "Undo",
            Redo => "Redo",
            DuplicateLine => "Duplicate Line / Selection",
            JoinLines => "Join Lines",
            MoveLineUp => "Move Line Up",
            MoveLineDown => "Move Line Down",
            ToggleLineComment => "Toggle Line Comment",
            ToggleBlockComment => "Toggle Block Comment",
            ColumnEditor => "Column Editor",
            AutoComplete => "Word Auto-Completion",
            UpperCase => "Convert to UPPERCASE",
            LowerCase => "Convert to lowercase",
            Find => "Find",
            Replace => "Replace",
            FindInFiles => "Find in Files",
            FindNext => "Find Next",
            FindPrev => "Find Previous",
            IncrementalSearch => "Incremental Search",
            Mark => "Mark Matches",
            GotoLine => "Go to Line / Offset",
            MatchingBrace => "Go to Matching Brace",
            GotoDefinition => "Go to Function Definition",
            FindReferences => "Find Function References",
            ToggleBookmark => "Toggle Bookmark",
            NextBookmark => "Next Bookmark",
            PrevBookmark => "Previous Bookmark",
            WordWrap => "Toggle Word Wrap",
            ZoomIn => "Zoom In",
            ZoomOut => "Zoom Out",
            ZoomReset => "Reset Zoom",
            SplitView => "Split Right (Left / Right)",
            SplitDown => "Split Down (Top / Bottom)",
            MarkdownPreview => "Markdown / Mermaid Preview",
            MarkdownWysiwyg => "Markdown WYSIWYG Editor",
            CompareDiff => "Compare / Diff Tool",
            MacroToggleRecord => "Start / Stop Macro Recording",
            MacroPlayback => "Playback Macro",
            RunCommand => "Run Command",
            Preferences => "Preferences",
            StyleConfigurator => "Style Configurator (Themes)",
            ShortcutMapper => "Shortcut Mapper",
        }
    }

    pub fn label_ko(self) -> &'static str {
        use ShortcutAction::*;
        match self {
            NewTab => "새 파일",
            OpenFile => "파일 열기",
            Save => "저장",
            SaveAs => "다른 이름으로 저장",
            SaveAll => "모두 저장",
            Print => "인쇄",
            CloseTab => "탭 닫기",
            NextTab => "다음 탭",
            PrevTab => "이전 탭",
            Undo => "실행 취소",
            Redo => "다시 실행",
            DuplicateLine => "현재 줄 / 선택 복제",
            JoinLines => "줄 합치기",
            MoveLineUp => "현재 줄 위로 이동",
            MoveLineDown => "현재 줄 아래로 이동",
            ToggleLineComment => "한 줄 주석 토글",
            ToggleBlockComment => "블록 주석 토글",
            ColumnEditor => "열 편집기 (Column Editor)",
            AutoComplete => "단어 자동 완성",
            UpperCase => "대문자 변환 (UPPERCASE)",
            LowerCase => "소문자 변환 (lowercase)",
            Find => "찾기",
            Replace => "바꾸기",
            FindInFiles => "파일에서 찾기",
            FindNext => "다음 찾기",
            FindPrev => "이전 찾기",
            IncrementalSearch => "증분 검색",
            Mark => "표시 (Mark)",
            GotoLine => "줄 / 오프셋 이동",
            MatchingBrace => "짝 괄호로 이동",
            GotoDefinition => "함수 정의로 이동",
            FindReferences => "함수 참조 찾기",
            ToggleBookmark => "북마크 토글",
            NextBookmark => "다음 북마크",
            PrevBookmark => "이전 북마크",
            WordWrap => "자동 줄 바꿈 토글",
            ZoomIn => "확대",
            ZoomOut => "축소",
            ZoomReset => "기본 배율 복원",
            SplitView => "좌우 창 분할 (Split Right)",
            SplitDown => "상하 창 분할 (Split Down)",
            MarkdownPreview => "마크다운 / Mermaid 미리보기",
            MarkdownWysiwyg => "마크다운 WYSIWYG 에디터",
            CompareDiff => "문서 비교 / Diff",
            MacroToggleRecord => "매크로 녹화 시작 / 중지",
            MacroPlayback => "매크로 재생",
            RunCommand => "외부 명령 실행",
            Preferences => "환경 설정",
            StyleConfigurator => "스타일 설정 (테마)",
            ShortcutMapper => "단축키 설정 (Shortcut Mapper)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyChord {
    pub cmd: bool,
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
    pub key: String, // Canonical key name (e.g. "F", "F2", "ArrowUp", "Slash", "Space")
}

impl KeyChord {
    pub fn new(cmd: bool, shift: bool, alt: bool, ctrl: bool, key: &str) -> Self {
        Self {
            cmd,
            shift,
            alt,
            ctrl,
            key: key.to_string(),
        }
    }

    pub fn display_str(&self) -> String {
        let mut parts: Vec<&str> = Vec::with_capacity(5);
        if self.ctrl {
            parts.push("⌃");
        }
        if self.alt {
            parts.push("⌥");
        }
        if self.shift {
            parts.push("⇧");
        }
        if self.cmd {
            parts.push("⌘");
        }
        let nice_key = match self.key.as_str() {
            "ArrowUp" => "↑",
            "ArrowDown" => "↓",
            "ArrowLeft" => "←",
            "ArrowRight" => "→",
            "Slash" => "/",
            "Plus" | "Equals" => "+",
            "Minus" => "-",
            "Comma" => ",",
            "Period" => ".",
            "Space" => "Space",
            "Tab" => "Tab",
            "Num0" => "0",
            "Num1" => "1",
            "Num2" => "2",
            "Num3" => "3",
            "Num4" => "4",
            "Num5" => "5",
            "Num6" => "6",
            "Num7" => "7",
            "Num8" => "8",
            "Num9" => "9",
            other => other,
        };
        parts.push(nice_key);
        parts.join(" ")
    }

    pub fn to_egui_key(&self) -> Option<Key> {
        str_to_egui_key(&self.key)
    }

    pub fn to_modifiers(&self) -> Modifiers {
        Modifiers {
            alt: self.alt,
            ctrl: self.ctrl,
            shift: self.shift,
            mac_cmd: self.cmd,
            command: self.cmd,
        }
    }

    pub fn matches_exact_modifiers(&self, actual: Modifiers) -> bool {
        actual.command == self.cmd
            && actual.shift == self.shift
            && actual.alt == self.alt
            && (actual.ctrl == self.ctrl || (cfg!(not(target_os = "macos")) && self.cmd && actual.ctrl))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShortcutMap {
    pub bindings: BTreeMap<ShortcutAction, Option<KeyChord>>,
}

impl Default for ShortcutMap {
    fn default() -> Self {
        use ShortcutAction::*;
        let mut b = BTreeMap::new();
        let defaults: &[(ShortcutAction, KeyChord)] = &[
            (NewTab, KeyChord::new(true, false, false, false, "N")),
            (OpenFile, KeyChord::new(true, false, false, false, "O")),
            (Save, KeyChord::new(true, false, false, false, "S")),
            (SaveAs, KeyChord::new(true, true, false, false, "S")),
            (SaveAll, KeyChord::new(true, false, true, false, "S")),
            (Print, KeyChord::new(true, false, false, false, "P")),
            (CloseTab, KeyChord::new(true, false, false, false, "W")),
            (NextTab, KeyChord::new(true, false, true, false, "ArrowRight")),
            (PrevTab, KeyChord::new(true, false, true, false, "ArrowLeft")),
            (Undo, KeyChord::new(true, false, false, false, "Z")),
            (Redo, KeyChord::new(true, true, false, false, "Z")),
            (DuplicateLine, KeyChord::new(true, false, false, false, "D")),
            (JoinLines, KeyChord::new(true, false, false, false, "J")),
            (MoveLineUp, KeyChord::new(true, true, false, false, "ArrowUp")),
            (MoveLineDown, KeyChord::new(true, true, false, false, "ArrowDown")),
            (ToggleLineComment, KeyChord::new(true, false, false, false, "Slash")),
            (ToggleBlockComment, KeyChord::new(true, true, false, false, "Slash")),
            (ColumnEditor, KeyChord::new(false, false, true, false, "C")),
            (AutoComplete, KeyChord::new(false, false, false, true, "Space")),
            (UpperCase, KeyChord::new(true, true, false, false, "U")),
            (LowerCase, KeyChord::new(true, false, false, false, "U")),
            (Find, KeyChord::new(true, false, false, false, "F")),
            (Replace, KeyChord::new(true, false, false, false, "H")),
            (FindInFiles, KeyChord::new(true, true, false, false, "F")),
            (FindNext, KeyChord::new(false, false, false, false, "F3")),
            (FindPrev, KeyChord::new(false, true, false, false, "F3")),
            (IncrementalSearch, KeyChord::new(true, false, true, false, "I")),
            (Mark, KeyChord::new(true, false, false, false, "M")),
            (GotoLine, KeyChord::new(true, false, false, false, "G")),
            (MatchingBrace, KeyChord::new(true, false, false, false, "B")),
            (GotoDefinition, KeyChord::new(false, false, false, false, "F12")),
            (FindReferences, KeyChord::new(false, true, false, false, "F12")),
            (ToggleBookmark, KeyChord::new(true, false, false, false, "F2")),
            (NextBookmark, KeyChord::new(false, false, false, false, "F2")),
            (PrevBookmark, KeyChord::new(false, true, false, false, "F2")),
            (WordWrap, KeyChord::new(false, false, true, false, "Z")),
            (ZoomIn, KeyChord::new(true, false, false, false, "Equals")),
            (ZoomOut, KeyChord::new(true, false, false, false, "Minus")),
            (ZoomReset, KeyChord::new(true, false, false, false, "Num0")),
            (SplitView, KeyChord::new(true, false, false, false, "Backslash")),
            (SplitDown, KeyChord::new(true, true, false, false, "Backslash")),
            (MarkdownPreview, KeyChord::new(true, true, false, false, "M")),
            (MarkdownWysiwyg, KeyChord::new(true, true, false, false, "E")),
            (CompareDiff, KeyChord::new(false, false, true, false, "D")),
            (MacroToggleRecord, KeyChord::new(true, true, false, false, "R")),
            (MacroPlayback, KeyChord::new(true, true, false, false, "P")),
            (RunCommand, KeyChord::new(false, false, false, false, "F5")),
            (Preferences, KeyChord::new(true, false, false, false, "Comma")),
            (StyleConfigurator, KeyChord::new(true, true, false, false, "T")),
            (ShortcutMapper, KeyChord::new(true, true, false, false, "K")),
        ];
        for (act, chord) in defaults {
            b.insert(*act, Some(chord.clone()));
        }
        Self { bindings: b }
    }
}

impl ShortcutMap {
    pub fn display_for(&self, action: ShortcutAction) -> String {
        self.bindings
            .get(&action)
            .and_then(|o| o.as_ref())
            .map(|c| c.display_str())
            .unwrap_or_default()
    }

    pub fn set(&mut self, action: ShortcutAction, chord: Option<KeyChord>) {
        self.bindings.insert(action, chord);
    }

    pub fn reset_action(&mut self, action: ShortcutAction) {
        let def = Self::default();
        self.bindings
            .insert(action, def.bindings.get(&action).cloned().flatten());
    }

    pub fn find_conflict(&self, for_action: ShortcutAction, chord: &KeyChord) -> Option<ShortcutAction> {
        for (&act, opt) in &self.bindings {
            if act != for_action {
                if let Some(existing) = opt {
                    if existing == chord {
                        return Some(act);
                    }
                }
            }
        }
        None
    }

    /// Capture a pressed key chord from egui input (used in Shortcut Mapper live recording).
    pub fn capture_from_input(i: &egui::InputState) -> Option<KeyChord> {
        for ev in &i.events {
            if let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = ev
            {
                if *key == Key::Escape {
                    return None;
                }
                if let Some(kname) = egui_key_to_str(*key) {
                    return Some(KeyChord {
                        cmd: modifiers.command,
                        shift: modifiers.shift,
                        alt: modifiers.alt,
                        ctrl: modifiers.ctrl && !modifiers.command,
                        key: kname.to_string(),
                    });
                }
            }
        }
        None
    }

    /// Consume matching shortcuts from egui InputState and return triggered actions.
    pub fn poll_triggered(&self, i: &mut egui::InputState) -> Vec<ShortcutAction> {
        let mut out = Vec::new();
        let actual_mods = i.modifiers;

        for (&act, opt) in &self.bindings {
            let Some(chord) = opt else {
                continue;
            };
            let Some(key) = chord.to_egui_key() else {
                continue;
            };
            if chord.matches_exact_modifiers(actual_mods)
                && i.consume_key(chord.to_modifiers(), key)
            {
                out.push(act);
            } else if act == ShortcutAction::ZoomIn
                && chord.cmd
                && actual_mods.command
                && i.consume_key(Modifiers::COMMAND, Key::Plus)
            {
                out.push(act);
            } else if act == ShortcutAction::Redo
                && actual_mods.command
                && !actual_mods.shift
                && !actual_mods.alt
                && i.consume_key(Modifiers::COMMAND, Key::Y)
            {
                out.push(act);
            }
        }
        out
    }
}

pub fn shortcuts_path() -> PathBuf {
    app_data_dir().join("shortcuts.json")
}

pub fn load_shortcuts() -> ShortcutMap {
    let mut base = ShortcutMap::default();
    if let Ok(raw) = std::fs::read_to_string(shortcuts_path()) {
        if let Ok(saved) = serde_json::from_str::<ShortcutMap>(&raw) {
            for (k, v) in saved.bindings {
                base.bindings.insert(k, v);
            }
        }
    }
    base
}

pub fn save_shortcuts(map: &ShortcutMap) {
    if let Ok(json) = serde_json::to_string_pretty(map) {
        let _ = atomic_write_bytes(&shortcuts_path(), json.as_bytes());
    }
}

pub fn egui_key_to_str(k: Key) -> Option<&'static str> {
    Some(match k {
        Key::A => "A",
        Key::B => "B",
        Key::C => "C",
        Key::D => "D",
        Key::E => "E",
        Key::F => "F",
        Key::G => "G",
        Key::H => "H",
        Key::I => "I",
        Key::J => "J",
        Key::K => "K",
        Key::L => "L",
        Key::M => "M",
        Key::N => "N",
        Key::O => "O",
        Key::P => "P",
        Key::Q => "Q",
        Key::R => "R",
        Key::S => "S",
        Key::T => "T",
        Key::U => "U",
        Key::V => "V",
        Key::W => "W",
        Key::X => "X",
        Key::Y => "Y",
        Key::Z => "Z",
        Key::Num0 => "Num0",
        Key::Num1 => "Num1",
        Key::Num2 => "Num2",
        Key::Num3 => "Num3",
        Key::Num4 => "Num4",
        Key::Num5 => "Num5",
        Key::Num6 => "Num6",
        Key::Num7 => "Num7",
        Key::Num8 => "Num8",
        Key::Num9 => "Num9",
        Key::F1 => "F1",
        Key::F2 => "F2",
        Key::F3 => "F3",
        Key::F4 => "F4",
        Key::F5 => "F5",
        Key::F6 => "F6",
        Key::F7 => "F7",
        Key::F8 => "F8",
        Key::F9 => "F9",
        Key::F10 => "F10",
        Key::F11 => "F11",
        Key::F12 => "F12",
        Key::ArrowUp => "ArrowUp",
        Key::ArrowDown => "ArrowDown",
        Key::ArrowLeft => "ArrowLeft",
        Key::ArrowRight => "ArrowRight",
        Key::Slash => "Slash",
        Key::Backslash => "Backslash",
        Key::Plus => "Plus",
        Key::Equals => "Equals",
        Key::Minus => "Minus",
        Key::Comma => "Comma",
        Key::Period => "Period",
        Key::Space => "Space",
        Key::Tab => "Tab",
        Key::Home => "Home",
        Key::End => "End",
        Key::PageUp => "PageUp",
        Key::PageDown => "PageDown",
        Key::Delete => "Delete",
        Key::Backspace => "Backspace",
        _ => return None,
    })
}

pub fn str_to_egui_key(s: &str) -> Option<Key> {
    Some(match s {
        "A" => Key::A,
        "B" => Key::B,
        "C" => Key::C,
        "D" => Key::D,
        "E" => Key::E,
        "F" => Key::F,
        "G" => Key::G,
        "H" => Key::H,
        "I" => Key::I,
        "J" => Key::J,
        "K" => Key::K,
        "L" => Key::L,
        "M" => Key::M,
        "N" => Key::N,
        "O" => Key::O,
        "P" => Key::P,
        "Q" => Key::Q,
        "R" => Key::R,
        "S" => Key::S,
        "T" => Key::T,
        "U" => Key::U,
        "V" => Key::V,
        "W" => Key::W,
        "X" => Key::X,
        "Y" => Key::Y,
        "Z" => Key::Z,
        "Num0" => Key::Num0,
        "Num1" => Key::Num1,
        "Num2" => Key::Num2,
        "Num3" => Key::Num3,
        "Num4" => Key::Num4,
        "Num5" => Key::Num5,
        "Num6" => Key::Num6,
        "Num7" => Key::Num7,
        "Num8" => Key::Num8,
        "Num9" => Key::Num9,
        "F1" => Key::F1,
        "F2" => Key::F2,
        "F3" => Key::F3,
        "F4" => Key::F4,
        "F5" => Key::F5,
        "F6" => Key::F6,
        "F7" => Key::F7,
        "F8" => Key::F8,
        "F9" => Key::F9,
        "F10" => Key::F10,
        "F11" => Key::F11,
        "F12" => Key::F12,
        "ArrowUp" => Key::ArrowUp,
        "ArrowDown" => Key::ArrowDown,
        "ArrowLeft" => Key::ArrowLeft,
        "ArrowRight" => Key::ArrowRight,
        "Slash" => Key::Slash,
        "Backslash" => Key::Backslash,
        "Plus" => Key::Plus,
        "Equals" => Key::Equals,
        "Minus" => Key::Minus,
        "Comma" => Key::Comma,
        "Period" => Key::Period,
        "Space" => Key::Space,
        "Tab" => Key::Tab,
        "Home" => Key::Home,
        "End" => Key::End,
        "PageUp" => Key::PageUp,
        "PageDown" => Key::PageDown,
        "Delete" => Key::Delete,
        "Backspace" => Key::Backspace,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_shortcut_map_defaults_and_conflict_detection() {
        let mut map = ShortcutMap::default();
        assert_eq!(map.display_for(ShortcutAction::Find), "⌘ F");
        assert_eq!(map.display_for(ShortcutAction::MarkdownPreview), "⇧ ⌘ M");

        let conflict = map.find_conflict(
            ShortcutAction::Save,
            &KeyChord::new(true, false, false, false, "F"),
        );
        assert_eq!(conflict, Some(ShortcutAction::Find));

        map.set(
            ShortcutAction::Find,
            Some(KeyChord::new(true, false, true, false, "F")),
        );
        assert_eq!(map.display_for(ShortcutAction::Find), "⌥ ⌘ F");
        map.reset_action(ShortcutAction::Find);
        assert_eq!(map.display_for(ShortcutAction::Find), "⌘ F");
    }
}
