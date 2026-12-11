use crate::core::encoding::{decode_bytes, detect_encoding, encode_text, EolMode, FileEncoding};
use crate::theme::syntax::{HighlightOverlay, OverlaySpan, SyntaxEngine};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaseTransform {
    Upper,
    Lower,
    Proper,
    Sentence,
    Invert,
    Random,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortKind {
    LexAsc,
    LexDesc,
    LexAscIgnoreCase,
    LexDescIgnoreCase,
    IntAsc,
    IntDesc,
    FloatAsc,
    FloatDesc,
    LengthAsc,
    LengthDesc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberRadix {
    Dec,
    Hex,
    Oct,
    Bin,
}

#[derive(Debug, Clone)]
pub struct ColumnInsertSpec {
    pub insert_text_mode: bool,
    pub text: String,
    pub initial_number: i64,
    pub increase_by: i64,
    pub repeat: usize,
    pub leading_zeros: bool,
    pub radix: NumberRadix,
}

impl Default for ColumnInsertSpec {
    fn default() -> Self {
        Self {
            insert_text_mode: true,
            text: String::new(),
            initial_number: 1,
            increase_by: 1,
            repeat: 1,
            leading_zeros: false,
            radix: NumberRadix::Dec,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DocSummary {
    pub title: String,
    pub path: Option<PathBuf>,
    pub chars_total: usize,
    pub chars_without_blanks: usize,
    pub words: usize,
    pub lines: usize,
    pub bytes_encoded: usize,
    pub selected_chars: usize,
    pub selected_lines: usize,
    pub encoding: FileEncoding,
    pub eol: EolMode,
    pub language: String,
}

pub const LARGE_FILE_BYTES: usize = 512 * 1024;
pub const LARGE_WINDOW_LINES: usize = 500;

#[derive(Debug, Clone)]
pub struct UndoSnapshot {
    pub text: String,
    pub cursor_char: usize,
}

#[derive(Debug, Clone)]
pub struct Document {
    pub id: u64,
    pub title: String,
    pub path: Option<PathBuf>,
    pub text: String,
    pub raw_disk_bytes: Vec<u8>,
    pub encoding: FileEncoding,
    pub eol: EolMode,
    pub language: String,
    pub is_dirty: bool,
    pub read_only: bool,
    pub pinned: bool,
    pub tail_monitoring: bool,
    pub last_disk_mtime: Option<SystemTime>,

    // Cursor & selection (char indices)
    pub cursor_char: usize,
    pub selection_chars: Option<(usize, usize)>,
    pub pending_cursor_sync: bool,
    pub pending_scroll_line: Option<usize>,

    // Undo / Redo
    pub undo_stack: Vec<UndoSnapshot>,
    pub redo_stack: Vec<UndoSnapshot>,
    pub saved_text_hash: u64,
    pub last_typing_undo: Option<Instant>,

    // Notepad++ annotations
    pub bookmarks: BTreeSet<usize>, // 0-based line indices
    pub marks: Vec<(usize, usize)>, // byte ranges from Search -> Mark
    pub style_tokens: BTreeMap<u8, Vec<String>>, // 1..=5 -> tokens
    pub folded_starts: BTreeSet<usize>, // 0-based start line indices currently folded
    pub clone_group: Option<u64>,   // shared ID if cloned to other view

    // Performance & Large-File Mode (windowed editing for files > 512 KB)
    pub edit_revision: u64,
    pub line_starts_cache: Vec<usize>,
    pub large_window_start_line: usize,
    pub large_window_line_count: usize,
    pub large_window_byte_range: (usize, usize),
    pub large_window_text: String,
    pub large_window_dirty: bool,
    pub large_window_cursor_char: usize,
    pub large_window_selection: Option<(usize, usize)>,
    pub large_jump_input: String,
}

impl Document {
    pub fn new_untitled(id: u64, index: usize) -> Self {
        let text = String::new();
        let hash = simple_hash(&text);
        Self {
            id,
            title: format!("new {}", index),
            path: None,
            text,
            raw_disk_bytes: Vec::new(),
            encoding: FileEncoding::Utf8,
            eol: EolMode::Lf,
            language: "Plain Text".to_string(),
            is_dirty: false,
            read_only: false,
            pinned: false,
            tail_monitoring: false,
            last_disk_mtime: None,
            cursor_char: 0,
            selection_chars: None,
            pending_cursor_sync: false,
            pending_scroll_line: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            saved_text_hash: hash,
            last_typing_undo: None,
            bookmarks: BTreeSet::new(),
            marks: Vec::new(),
            style_tokens: BTreeMap::new(),
            folded_starts: BTreeSet::new(),
            clone_group: None,
            edit_revision: 0,
            line_starts_cache: Vec::new(),
            large_window_start_line: 0,
            large_window_line_count: 0,
            large_window_byte_range: (0, 0),
            large_window_text: String::new(),
            large_window_dirty: false,
            large_window_cursor_char: 0,
            large_window_selection: None,
            large_jump_input: String::new(),
        }
    }

    pub fn from_file(id: u64, path: &Path, syntax: &SyntaxEngine) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("Failed to read {}: {}", path.display(), e))?;
        let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        let enc = detect_encoding(&bytes);
        let (text, eol) = decode_bytes(&bytes, enc);
        let first_line = text.lines().next().unwrap_or("");
        let language = syntax.detect_language(Some(path), first_line);
        let title = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Untitled")
            .to_string();
        let is_large = text.len() > LARGE_FILE_BYTES;
        let hash = if is_large { 0 } else { simple_hash(&text) };
        let keep_raw = if bytes.len() <= 2 * 1024 * 1024 { bytes } else { Vec::new() };

        let mut doc = Self {
            id,
            title,
            path: Some(path.to_path_buf()),
            text,
            raw_disk_bytes: keep_raw,
            encoding: enc,
            eol,
            language,
            is_dirty: false,
            read_only: false,
            pinned: false,
            tail_monitoring: false,
            last_disk_mtime: mtime,
            cursor_char: 0,
            selection_chars: None,
            pending_cursor_sync: true,
            pending_scroll_line: Some(1),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            saved_text_hash: hash,
            last_typing_undo: None,
            bookmarks: BTreeSet::new(),
            marks: Vec::new(),
            style_tokens: BTreeMap::new(),
            folded_starts: BTreeSet::new(),
            clone_group: None,
            edit_revision: 0,
            line_starts_cache: Vec::new(),
            large_window_start_line: 0,
            large_window_line_count: 0,
            large_window_byte_range: (0, 0),
            large_window_text: String::new(),
            large_window_dirty: false,
            large_window_cursor_char: 0,
            large_window_selection: None,
            large_jump_input: String::new(),
        };
        if doc.is_large_file() {
            doc.load_large_window(0);
        }
        Ok(doc)
    }

    pub fn reload_from_disk(&mut self, syntax: &SyntaxEngine) -> Result<(), String> {
        let Some(path) = self.path.clone() else {
            return Err("Document has not been saved to disk yet.".to_string());
        };
        let bytes = std::fs::read(&path).map_err(|e| format!("Reload failed: {}", e))?;
        let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let enc = detect_encoding(&bytes);
        let (text, eol) = decode_bytes(&bytes, enc);
        let first_line = text.lines().next().unwrap_or("");
        self.language = syntax.detect_language(Some(&path), first_line);
        self.raw_disk_bytes = if bytes.len() <= 2 * 1024 * 1024 { bytes } else { Vec::new() };
        self.encoding = enc;
        self.eol = eol;
        self.text = text;
        self.saved_text_hash = if self.is_large_file() { 0 } else { simple_hash(&self.text) };
        self.is_dirty = false;
        self.last_disk_mtime = mtime;
        self.marks.clear();
        self.line_starts_cache.clear();
        self.large_window_dirty = false;
        self.large_window_line_count = 0;
        self.large_window_text.clear();
        self.edit_revision += 1;
        if self.is_large_file() {
            self.load_large_window(self.large_window_start_line);
        }
        Ok(())
    }

    pub fn save_to_path(&mut self, target: &Path, update_path: bool, syntax: &SyntaxEngine) -> Result<(), String> {
        self.flush_large_window();
        let bytes = encode_text(&self.text, self.encoding, self.eol);
        std::fs::write(target, &bytes).map_err(|e| format!("Save failed: {}", e))?;
        if update_path {
            self.path = Some(target.to_path_buf());
            self.title = target
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Untitled")
                .to_string();
            let first_line = self.text.lines().next().unwrap_or("");
            self.language = syntax.detect_language(Some(target), first_line);
            self.raw_disk_bytes = if bytes.len() <= 2 * 1024 * 1024 { bytes } else { Vec::new() };
            self.saved_text_hash = if self.is_large_file() { 0 } else { simple_hash(&self.text) };
            self.is_dirty = false;
            self.edit_revision += 1;
            self.last_disk_mtime = std::fs::metadata(target).and_then(|m| m.modified()).ok();
        }
        Ok(())
    }

    /// Reinterpret existing raw bytes (or re-encoded bytes if unsaved) under a different encoding.
    pub fn reinterpret_encoding(&mut self, new_enc: FileEncoding) {
        self.flush_large_window();
        let disk_bytes;
        let src: &[u8] = if !self.raw_disk_bytes.is_empty() {
            &self.raw_disk_bytes
        } else if let Some(ref p) = self.path {
            if let Ok(b) = std::fs::read(p) {
                disk_bytes = b;
                &disk_bytes
            } else {
                self.encoding = new_enc;
                return;
            }
        } else {
            self.encoding = new_enc;
            return;
        };
        let (decoded, eol) = decode_bytes(src, new_enc);
        self.push_undo();
        self.encoding = new_enc;
        self.eol = eol;
        self.text = decoded;
        self.line_starts_cache.clear();
        self.large_window_line_count = 0;
        if self.is_large_file() {
            self.load_large_window(0);
        }
        self.pending_cursor_sync = true;
        self.update_dirty();
    }

    /// Convert current decoded text so it will be saved in `new_enc`.
    pub fn convert_encoding(&mut self, new_enc: FileEncoding) {
        if self.encoding != new_enc {
            self.encoding = new_enc;
            self.is_dirty = true;
        }
    }

    pub fn set_eol(&mut self, new_eol: EolMode) {
        if self.eol != new_eol {
            self.eol = new_eol;
            self.is_dirty = true;
        }
    }

    pub fn push_undo(&mut self) {
        if let Some(last) = self.undo_stack.last() {
            if last.text == self.text {
                return;
            }
        }
        self.undo_stack.push(UndoSnapshot {
            text: self.text.clone(),
            cursor_char: self.cursor_char,
        });
        if self.undo_stack.len() > 200 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    pub fn push_undo_snapshot(&mut self, text: String, cursor_char: usize) {
        if let Some(last) = self.undo_stack.last() {
            if last.text == text {
                return;
            }
        }
        self.undo_stack.push(UndoSnapshot { text, cursor_char });
        if self.undo_stack.len() > 250 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    pub fn record_typing_checkpoint(&mut self, prev_text: String, prev_cursor: usize) {
        let should_push = match self.last_typing_undo {
            None => true,
            Some(t) => t.elapsed() > Duration::from_millis(650),
        };
        if should_push {
            self.push_undo_snapshot(prev_text, prev_cursor);
            self.last_typing_undo = Some(Instant::now());
        }
    }

    pub fn undo(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        if let Some(prev) = self.undo_stack.pop() {
            self.redo_stack.push(UndoSnapshot {
                text: self.text.clone(),
                cursor_char: self.cursor_char,
            });
            self.text = prev.text;
            self.cursor_char = prev.cursor_char.min(self.text.chars().count());
            self.selection_chars = None;
            self.pending_cursor_sync = true;
            self.last_typing_undo = None;
            self.update_dirty();
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(UndoSnapshot {
                text: self.text.clone(),
                cursor_char: self.cursor_char,
            });
            self.text = next.text;
            self.cursor_char = next.cursor_char.min(self.text.chars().count());
            self.selection_chars = None;
            self.pending_cursor_sync = true;
            self.last_typing_undo = None;
            self.update_dirty();
            true
        } else {
            false
        }
    }

    pub fn is_large_file(&self) -> bool {
        self.text.len() > LARGE_FILE_BYTES
    }

    pub fn ensure_line_starts(&mut self) {
        if !self.line_starts_cache.is_empty() {
            return;
        }
        let mut starts = Vec::with_capacity((self.text.len() / 48).max(16));
        starts.push(0);
        for (i, &b) in self.text.as_bytes().iter().enumerate() {
            if b == b'\n' {
                starts.push(i + 1);
            }
        }
        self.line_starts_cache = starts;
    }

    pub fn display_line_count(&self) -> usize {
        if !self.line_starts_cache.is_empty() {
            self.line_starts_cache.len()
        } else {
            self.line_count()
        }
    }

    /// Fast cursor `(line_1, col_1, byte_offset)` that stays O(window_size) in Large File Mode.
    pub fn display_cursor_line_col(&self) -> (usize, usize, usize) {
        if self.is_large_file() && self.large_window_line_count > 0 {
            let local_byte = self
                .large_window_text
                .char_indices()
                .nth(self.large_window_cursor_char)
                .map(|(b, _)| b)
                .unwrap_or(self.large_window_text.len());
            let prefix = &self.large_window_text[..local_byte];
            let local_ln0 = prefix.bytes().filter(|&b| b == b'\n').count();
            let last_nl = prefix.rfind('\n').map(|i| i + 1).unwrap_or(0);
            let col_1 = prefix[last_nl..].chars().count() + 1;
            let global_line_1 = self.large_window_start_line + local_ln0 + 1;
            let global_byte = self.large_window_byte_range.0 + local_byte;
            (global_line_1, col_1, global_byte)
        } else {
            self.cursor_line_col()
        }
    }

    /// Splice any uncommitted edits from `large_window_text` back into `self.text`.
    pub fn flush_large_window(&mut self) {
        if !self.large_window_dirty {
            return;
        }
        let (s, e) = self.large_window_byte_range;
        if s <= e && e <= self.text.len() {
            self.text.replace_range(s..e, &self.large_window_text);
            self.large_window_byte_range = (s, s + self.large_window_text.len());
            self.large_window_dirty = false;
            self.line_starts_cache.clear();
            self.ensure_line_starts();
            self.large_window_line_count =
                self.large_window_text.bytes().filter(|&b| b == b'\n').count() + 1;
            self.is_dirty = true;
            self.edit_revision += 1;
        }
    }

    /// Load a `LARGE_WINDOW_LINES`-line editable slice starting at 0-based `start_line_0`.
    pub fn load_large_window(&mut self, start_line_0: usize) {
        if self.large_window_dirty {
            self.flush_large_window();
        }
        self.ensure_line_starts();
        let total = self.line_starts_cache.len().max(1);
        let start = start_line_0.min(total.saturating_sub(1));
        let end_line = (start + LARGE_WINDOW_LINES).min(total);
        let byte_start = self.line_starts_cache[start];
        let byte_end = if end_line < total {
            self.line_starts_cache[end_line].saturating_sub(1)
        } else {
            self.text.len()
        };
        let byte_end = byte_end.max(byte_start).min(self.text.len());
        self.large_window_start_line = start;
        self.large_window_line_count = end_line.saturating_sub(start).max(1);
        self.large_window_byte_range = (byte_start, byte_end);
        self.large_window_text = self.text[byte_start..byte_end].to_string();
        self.large_window_dirty = false;
        self.large_window_cursor_char = 0;
        self.large_window_selection = None;
        self.pending_cursor_sync = true;
    }

    pub fn update_dirty(&mut self) {
        self.edit_revision += 1;
        if self.is_large_file() {
            self.is_dirty = true;
        } else {
            self.is_dirty = simple_hash(&self.text) != self.saved_text_hash;
        }
    }

    pub fn check_external_change(&self) -> bool {
        let Some(path) = &self.path else {
            return false;
        };
        let Ok(meta) = std::fs::metadata(path) else {
            return false;
        };
        let Ok(mtime) = meta.modified() else {
            return false;
        };
        match self.last_disk_mtime {
            Some(prev) => mtime > prev,
            None => false,
        }
    }

    pub fn line_count(&self) -> usize {
        self.text.bytes().filter(|&b| b == b'\n').count() + 1
    }

    pub fn char_to_byte(&self, char_idx: usize) -> usize {
        self.text
            .char_indices()
            .nth(char_idx)
            .map(|(b, _)| b)
            .unwrap_or(self.text.len())
    }

    pub fn byte_to_char(&self, byte_idx: usize) -> usize {
        let clamped = byte_idx.min(self.text.len());
        let mut idx = clamped;
        while idx > 0 && !self.text.is_char_boundary(idx) {
            idx -= 1;
        }
        self.text[..idx].chars().count()
    }

    /// Returns 1-based (line, col) and 0-based byte_pos for current cursor.
    pub fn cursor_line_col(&self) -> (usize, usize, usize) {
        let byte_pos = self.char_to_byte(self.cursor_char);
        let prefix = &self.text[..byte_pos];
        let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
        let last_nl = prefix.rfind('\n').map(|i| i + 1).unwrap_or(0);
        let col = prefix[last_nl..].chars().count() + 1;
        (line, col, byte_pos)
    }

    pub fn line_start_byte(&self, line_0: usize) -> usize {
        if line_0 == 0 {
            return 0;
        }
        let mut cur = 0usize;
        for (i, b) in self.text.bytes().enumerate() {
            if b == b'\n' {
                cur += 1;
                if cur == line_0 {
                    return i + 1;
                }
            }
        }
        self.text.len()
    }

    pub fn line_range_bytes(&self, line_0: usize) -> (usize, usize) {
        let start = self.line_start_byte(line_0);
        let end = self.text[start..]
            .find('\n')
            .map(|rel| start + rel)
            .unwrap_or(self.text.len());
        (start, end)
    }

    pub fn goto_line(&mut self, line_1: usize) {
        if self.is_large_file() {
            self.flush_large_window();
            self.ensure_line_starts();
            let total = self.line_starts_cache.len().max(1);
            let target_0 = line_1.saturating_sub(1).min(total - 1);
            let win_end = self.large_window_start_line + self.large_window_line_count;
            if self.large_window_line_count == 0
                || target_0 < self.large_window_start_line
                || target_0 >= win_end
            {
                self.load_large_window(target_0.saturating_sub(25));
            }
            let global_byte = self.line_starts_cache[target_0];
            let local_byte = global_byte
                .saturating_sub(self.large_window_byte_range.0)
                .min(self.large_window_text.len());
            self.large_window_cursor_char = self.large_window_text[..local_byte].chars().count();
            self.large_window_selection = None;
            self.pending_cursor_sync = true;
            let local_ln_1 = target_0.saturating_sub(self.large_window_start_line) + 1;
            self.pending_scroll_line = Some(local_ln_1);
            return;
        }
        let target_0 = line_1.saturating_sub(1).min(self.line_count().saturating_sub(1));
        let b = self.line_start_byte(target_0);
        self.cursor_char = self.byte_to_char(b);
        self.selection_chars = None;
        self.pending_cursor_sync = true;
        self.pending_scroll_line = Some(target_0 + 1);
    }

    pub fn goto_offset(&mut self, byte_offset: usize) {
        self.cursor_char = self.byte_to_char(byte_offset);
        self.selection_chars = None;
        self.pending_cursor_sync = true;
        let (ln, _, _) = self.cursor_line_col();
        self.pending_scroll_line = Some(ln);
    }

    /// Move the caret `delta` lines up/down (PageUp / PageDown), preserving the
    /// preferred column where possible and keeping the caret scrolled into view.
    pub fn move_cursor_vertical(&mut self, delta: i32) {
        if delta == 0 {
            return;
        }
        let (line_1, col_1, _) = self.cursor_line_col();
        let last_line = self.line_count().max(1);
        let target_1 = ((line_1 as i32 + delta).clamp(1, last_line as i32)) as usize;
        if target_1 == line_1 {
            return;
        }
        let (ls, le) = self.line_range_bytes(target_1 - 1);
        let line_str = &self.text[ls..le];
        let max_col0 = line_str.chars().count();
        let want_col0 = col_1.saturating_sub(1).min(max_col0);
        let rel_byte = line_str
            .char_indices()
            .nth(want_col0)
            .map(|(b, _)| b)
            .unwrap_or(line_str.len());
        self.cursor_char = self.byte_to_char(ls + rel_byte);
        self.selection_chars = None;
        self.pending_cursor_sync = true;
        self.pending_scroll_line = Some(target_1);
    }

    pub fn select_byte_range(&mut self, start: usize, end: usize) {
        if self.is_large_file() {
            self.flush_large_window();
            self.ensure_line_starts();
            let s_clamped = start.min(self.text.len());
            let e_clamped = end.min(self.text.len()).max(s_clamped);
            let target_0 = match self.line_starts_cache.binary_search(&s_clamped) {
                Ok(i) => i,
                Err(i) => i.saturating_sub(1),
            };
            let win_end = self.large_window_start_line + self.large_window_line_count;
            if self.large_window_line_count == 0
                || target_0 < self.large_window_start_line
                || target_0 >= win_end
            {
                self.load_large_window(target_0.saturating_sub(25));
            }
            let base = self.large_window_byte_range.0;
            let ls = s_clamped.saturating_sub(base).min(self.large_window_text.len());
            let le = e_clamped.saturating_sub(base).min(self.large_window_text.len());
            let mut lsc = ls;
            while lsc > 0 && !self.large_window_text.is_char_boundary(lsc) {
                lsc -= 1;
            }
            let mut lec = le;
            while lec > lsc && !self.large_window_text.is_char_boundary(lec) {
                lec -= 1;
            }
            let cs = self.large_window_text[..lsc].chars().count();
            let ce = self.large_window_text[..lec].chars().count();
            self.large_window_selection = Some((cs, ce));
            self.large_window_cursor_char = ce;
            self.pending_cursor_sync = true;
            let local_ln_1 = target_0.saturating_sub(self.large_window_start_line) + 1;
            self.pending_scroll_line = Some(local_ln_1);
            return;
        }
        let cs = self.byte_to_char(start);
        let ce = self.byte_to_char(end);
        self.selection_chars = Some((cs, ce));
        self.cursor_char = ce;
        self.pending_cursor_sync = true;
        let (ln, _, _) = self.cursor_line_col();
        self.pending_scroll_line = Some(ln);
    }

    pub fn handle_tab_key(&mut self, shift: bool, tab_width: usize, use_spaces: bool) {
        if self.read_only {
            return;
        }
        if shift {
            self.unindent_lines(tab_width);
            self.pending_cursor_sync = true;
            return;
        }
        if let Some((s, e)) = self.selected_byte_range() {
            if self.text[s..e].contains('\n') {
                self.indent_lines(tab_width, use_spaces);
                self.pending_cursor_sync = true;
                return;
            }
        }
        let pad = if use_spaces {
            " ".repeat(tab_width.max(1))
        } else {
            "\t".to_string()
        };
        self.replace_selection_or_insert(&pad);
        self.pending_cursor_sync = true;
    }

    pub fn handle_enter_auto_indent(&mut self, tab_width: usize, use_spaces: bool) {
        if self.read_only {
            return;
        }
        let b = self.char_to_byte(self.cursor_char);
        let line_start = self.text[..b].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let prefix = &self.text[line_start..b];
        let base_indent: String = prefix
            .chars()
            .take_while(|&c| c == ' ' || c == '\t')
            .collect();
        let trimmed = prefix.trim_end();
        let extra = if trimmed.ends_with('{') || trimmed.ends_with(':') || trimmed.ends_with('(') {
            if use_spaces {
                " ".repeat(tab_width.max(1))
            } else {
                "\t".to_string()
            }
        } else {
            String::new()
        };
        let insert = format!("\n{}{}", base_indent, extra);
        self.replace_selection_or_insert(&insert);
        self.pending_cursor_sync = true;
    }

    /// Auto-close brackets/quotes or skip over an already-present closing delimiter.
    /// Returns `true` if the keystroke was handled and should be consumed.
    pub fn handle_auto_close_char(&mut self, ch: char) -> bool {
        if self.read_only {
            return false;
        }
        let closing_for = |c: char| -> Option<char> {
            match c {
                '(' => Some(')'),
                '[' => Some(']'),
                '{' => Some('}'),
                '"' => Some('"'),
                '\'' => Some('\''),
                '`' => Some('`'),
                _ => None,
            }
        };

        // 1. If there is a non-empty selection and an opening bracket/quote is typed, wrap selection!
        if let Some((s, e)) = self.selected_byte_range() {
            if let Some(close_ch) = closing_for(ch) {
                let inner = self.text[s..e].to_string();
                let start_char = self.byte_to_char(s);
                let inner_chars = inner.chars().count();
                self.push_undo();
                let wrapped = format!("{}{}{}", ch, inner, close_ch);
                self.text.replace_range(s..e, &wrapped);
                self.selection_chars = Some((start_char + 1, start_char + 1 + inner_chars));
                self.cursor_char = start_char + 1 + inner_chars;
                self.pending_cursor_sync = true;
                self.update_dirty();
                return true;
            }
            return false;
        }

        let b = self.char_to_byte(self.cursor_char);
        let next_ch = self.text[b..].chars().next();

        // 2. Skip over an existing closing bracket/quote right at the cursor
        if matches!(ch, ')' | ']' | '}' | '"' | '\'' | '`') && next_ch == Some(ch) {
            self.cursor_char += 1;
            self.selection_chars = None;
            self.pending_cursor_sync = true;
            return true;
        }

        // 3. Auto-insert matching closing char when next char is EOF, whitespace, or delimiter
        if let Some(close_ch) = closing_for(ch) {
            let can_pair = match next_ch {
                None => true,
                Some(nc) => nc.is_whitespace() || matches!(nc, ')' | ']' | '}' | ',' | ';' | ':'),
            };
            // Avoid pairing apostrophes right after an identifier char (e.g. "don't", Rust lifetimes)
            if ch == '\'' {
                let prev_ch = self.text[..b].chars().next_back();
                if prev_ch.map(|c| c.is_alphanumeric() || c == '_').unwrap_or(false) {
                    return false;
                }
            }
            if can_pair {
                self.push_undo();
                let pair = format!("{}{}", ch, close_ch);
                self.text.insert_str(b, &pair);
                self.cursor_char += 1;
                self.selection_chars = None;
                self.pending_cursor_sync = true;
                self.update_dirty();
                return true;
            }
        }
        false
    }

    pub fn selected_byte_range(&self) -> Option<(usize, usize)> {
        let (a, b) = self.selection_chars?;
        let lo = a.min(b);
        let hi = a.max(b);
        if lo == hi {
            return None;
        }
        Some((self.char_to_byte(lo), self.char_to_byte(hi)))
    }

    pub fn selected_text(&self) -> Option<String> {
        let (s, e) = self.selected_byte_range()?;
        Some(self.text[s..e].to_string())
    }

    pub fn current_word(&self) -> String {
        if let Some(sel) = self.selected_text() {
            if !sel.contains('\n') && !sel.is_empty() {
                return sel;
            }
        }
        let b = self.char_to_byte(self.cursor_char);
        let before = &self.text[..b];
        let after = &self.text[b..];
        let start = before
            .char_indices()
            .rev()
            .take_while(|&(_, c)| is_word_char(c))
            .last()
            .map(|(i, _)| i)
            .unwrap_or(b);
        let end = after
            .char_indices()
            .take_while(|&(_, c)| is_word_char(c))
            .last()
            .map(|(i, c)| b + i + c.len_utf8())
            .unwrap_or(b);
        self.text[start..end].to_string()
    }

    pub fn replace_selection_or_insert(&mut self, replacement: &str) {
        if self.read_only {
            return;
        }
        self.push_undo();
        if let Some((s, e)) = self.selected_byte_range() {
            self.text.replace_range(s..e, replacement);
            self.cursor_char = self.byte_to_char(s + replacement.len());
            self.selection_chars = None;
        } else {
            let b = self.char_to_byte(self.cursor_char);
            self.text.insert_str(b, replacement);
            self.cursor_char = self.byte_to_char(b + replacement.len());
        }
        self.update_dirty();
        self.pending_cursor_sync = true;
    }

    /// Delete the character before the caret (or the active selection).
    /// Returns `true` if anything was deleted.
    pub fn delete_backward(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        if let Some((s, e)) = self.selected_byte_range() {
            self.push_undo();
            self.text.replace_range(s..e, "");
            self.cursor_char = self.byte_to_char(s);
            self.selection_chars = None;
            self.update_dirty();
            self.pending_cursor_sync = true;
            return true;
        }
        let b = self.char_to_byte(self.cursor_char);
        if b == 0 {
            return false;
        }
        let prev = self.text[..b]
            .char_indices()
            .last()
            .map(|(i, _)| i)
            .unwrap_or(0);
        self.push_undo();
        self.text.replace_range(prev..b, "");
        self.cursor_char = self.byte_to_char(prev);
        self.update_dirty();
        self.pending_cursor_sync = true;
        true
    }

    /// Delete the character after the caret (or the active selection).
    /// Returns `true` if anything was deleted.
    pub fn delete_forward(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        if let Some((s, e)) = self.selected_byte_range() {
            self.push_undo();
            self.text.replace_range(s..e, "");
            self.cursor_char = self.byte_to_char(s);
            self.selection_chars = None;
            self.update_dirty();
            self.pending_cursor_sync = true;
            return true;
        }
        let b = self.char_to_byte(self.cursor_char);
        if b >= self.text.len() {
            return false;
        }
        let next = self.text[b..]
            .char_indices()
            .nth(0)
            .map(|(_, c)| b + c.len_utf8())
            .unwrap_or(self.text.len());
        self.push_undo();
        self.text.replace_range(b..next, "");
        self.cursor_char = self.byte_to_char(b);
        self.update_dirty();
        self.pending_cursor_sync = true;
        true
    }

    /// Transform selection if active, otherwise the entire document.
    pub fn transform_selection_or_all<F: FnOnce(&str) -> String>(&mut self, f: F) {
        if self.read_only {
            return;
        }
        self.push_undo();
        if let Some((s, e)) = self.selected_byte_range() {
            let new_slice = f(&self.text[s..e]);
            self.text.replace_range(s..e, &new_slice);
            let start_c = self.byte_to_char(s);
            let end_c = self.byte_to_char(s + new_slice.len());
            self.selection_chars = Some((start_c, end_c));
            self.cursor_char = end_c;
        } else {
            self.text = f(&self.text);
        }
        self.pending_cursor_sync = true;
        self.update_dirty();
    }

    pub fn convert_case(&mut self, kind: CaseTransform) {
        self.transform_selection_or_all(|input| apply_case(input, kind));
    }

    // ---- Line Operations ----

    pub fn duplicate_current_line_or_selection(&mut self) {
        if self.read_only {
            return;
        }
        self.push_undo();
        if let Some((s, e)) = self.selected_byte_range() {
            let snippet = self.text[s..e].to_string();
            self.text.insert_str(e, &snippet);
            self.cursor_char = self.byte_to_char(e + snippet.len());
        } else {
            let (line_1, _, _) = self.cursor_line_col();
            let (ls, le) = self.line_range_bytes(line_1 - 1);
            let line_str = self.text[ls..le].to_string();
            self.text.insert_str(le, &format!("\n{}", line_str));
            self.cursor_char = self.byte_to_char(le + 1 + line_str.len());
        }
        self.pending_cursor_sync = true;
        self.update_dirty();
    }

    pub fn move_current_line(&mut self, up: bool) {
        if self.read_only {
            return;
        }
        let (line_1, col_1, _) = self.cursor_line_col();
        let mut lines: Vec<String> = self.text.split('\n').map(|s| s.to_string()).collect();
        let idx = line_1.saturating_sub(1);
        if up {
            if idx == 0 || idx >= lines.len() {
                return;
            }
            self.push_undo();
            lines.swap(idx - 1, idx);
            self.text = lines.join("\n");
            let new_b = self.line_start_byte(idx - 1);
            self.cursor_char = self.byte_to_char(new_b) + col_1.saturating_sub(1);
        } else {
            if idx + 1 >= lines.len() {
                return;
            }
            self.push_undo();
            lines.swap(idx, idx + 1);
            self.text = lines.join("\n");
            let new_b = self.line_start_byte(idx + 1);
            self.cursor_char = self.byte_to_char(new_b) + col_1.saturating_sub(1);
        }
        self.pending_cursor_sync = true;
        self.update_dirty();
    }

    pub fn insert_blank_line(&mut self, above: bool) {
        if self.read_only {
            return;
        }
        self.push_undo();
        let (line_1, _, _) = self.cursor_line_col();
        let (ls, le) = self.line_range_bytes(line_1 - 1);
        if above {
            self.text.insert(ls, '\n');
            self.cursor_char = self.byte_to_char(ls);
        } else {
            self.text.insert(le, '\n');
            self.cursor_char = self.byte_to_char(le + 1);
        }
        self.pending_cursor_sync = true;
        self.update_dirty();
    }

    pub fn join_lines(&mut self) {
        if self.read_only {
            return;
        }
        self.push_undo();
        if let Some((s, e)) = self.selected_byte_range() {
            let joined = self.text[s..e]
                .split('\n')
                .map(|l| l.trim())
                .collect::<Vec<_>>()
                .join(" ");
            self.text.replace_range(s..e, &joined);
        } else {
            let (line_1, _, _) = self.cursor_line_col();
            let (_, le) = self.line_range_bytes(line_1 - 1);
            if le < self.text.len() {
                let next_start = le + 1;
                let ws_len = self.text[next_start..]
                    .bytes()
                    .take_while(|&b| b == b' ' || b == b'\t')
                    .count();
                self.text.replace_range(le..(next_start + ws_len), " ");
            }
        }
        self.pending_cursor_sync = true;
        self.update_dirty();
    }

    pub fn split_lines_at_width(&mut self, max_cols: usize) {
        if self.read_only || max_cols < 4 {
            return;
        }
        self.transform_selection_or_all(|input| {
            let mut out = Vec::new();
            for line in input.split('\n') {
                if line.chars().count() <= max_cols {
                    out.push(line.to_string());
                } else {
                    let mut cur = String::new();
                    for word in line.split_whitespace() {
                        if !cur.is_empty() && cur.chars().count() + 1 + word.chars().count() > max_cols {
                            out.push(cur);
                            cur = word.to_string();
                        } else {
                            if !cur.is_empty() {
                                cur.push(' ');
                            }
                            cur.push_str(word);
                        }
                    }
                    if !cur.is_empty() {
                        out.push(cur);
                    }
                }
            }
            out.join("\n")
        });
    }

    pub fn remove_empty_lines(&mut self, include_blank_only: bool) {
        self.transform_selection_or_all(|input| {
            let has_trailing_nl = input.ends_with('\n');
            let body = input.strip_suffix('\n').unwrap_or(input);
            let mut out = body
                .split('\n')
                .filter(|line| {
                    if include_blank_only {
                        !line.trim().is_empty()
                    } else {
                        !line.is_empty()
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            if has_trailing_nl && !out.is_empty() {
                out.push('\n');
            }
            out
        });
    }

    pub fn reverse_lines(&mut self) {
        self.transform_selection_or_all(|input| {
            let mut lines: Vec<&str> = input.split('\n').collect();
            lines.reverse();
            lines.join("\n")
        });
    }

    pub fn sort_lines(&mut self, kind: SortKind) {
        self.transform_selection_or_all(|input| {
            let mut lines: Vec<&str> = input.split('\n').collect();
            match kind {
                SortKind::LexAsc => lines.sort(),
                SortKind::LexDesc => lines.sort_by(|a, b| b.cmp(a)),
                SortKind::LexAscIgnoreCase => {
                    lines.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()))
                }
                SortKind::LexDescIgnoreCase => {
                    lines.sort_by(|a, b| b.to_lowercase().cmp(&a.to_lowercase()))
                }
                SortKind::IntAsc => lines.sort_by(|a, b| extract_i64(a).cmp(&extract_i64(b))),
                SortKind::IntDesc => lines.sort_by(|a, b| extract_i64(b).cmp(&extract_i64(a))),
                SortKind::FloatAsc => lines.sort_by(|a, b| {
                    extract_f64(a)
                        .partial_cmp(&extract_f64(b))
                        .unwrap_or(std::cmp::Ordering::Equal)
                }),
                SortKind::FloatDesc => lines.sort_by(|a, b| {
                    extract_f64(b)
                        .partial_cmp(&extract_f64(a))
                        .unwrap_or(std::cmp::Ordering::Equal)
                }),
                SortKind::LengthAsc => lines.sort_by_key(|l| l.chars().count()),
                SortKind::LengthDesc => {
                    lines.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()))
                }
            }
            lines.join("\n")
        });
    }

    pub fn remove_duplicate_lines(&mut self, consecutive_only: bool) {
        self.transform_selection_or_all(|input| {
            let mut out = Vec::new();
            if consecutive_only {
                let mut prev: Option<&str> = None;
                for line in input.split('\n') {
                    if prev != Some(line) {
                        out.push(line);
                        prev = Some(line);
                    }
                }
            } else {
                let mut seen = std::collections::HashSet::new();
                for line in input.split('\n') {
                    if seen.insert(line) {
                        out.push(line);
                    }
                }
            }
            out.join("\n")
        });
    }

    // ---- Blank Operations ----

    pub fn trim_trailing_space(&mut self) {
        self.transform_selection_or_all(|input| {
            input
                .split('\n')
                .map(|l| l.trim_end_matches(|c| c == ' ' || c == '\t'))
                .collect::<Vec<_>>()
                .join("\n")
        });
    }

    pub fn trim_leading_space(&mut self) {
        self.transform_selection_or_all(|input| {
            input
                .split('\n')
                .map(|l| l.trim_start_matches(|c| c == ' ' || c == '\t'))
                .collect::<Vec<_>>()
                .join("\n")
        });
    }

    pub fn trim_both_space(&mut self) {
        self.transform_selection_or_all(|input| {
            input
                .split('\n')
                .map(|l| l.trim_matches(|c| c == ' ' || c == '\t'))
                .collect::<Vec<_>>()
                .join("\n")
        });
    }

    pub fn eol_to_space(&mut self) {
        self.transform_selection_or_all(|input| input.replace('\n', " "));
    }

    pub fn remove_unnecessary_blank_and_eol(&mut self) {
        self.transform_selection_or_all(|input| {
            input.split_whitespace().collect::<Vec<_>>().join(" ")
        });
    }

    pub fn tab_to_space(&mut self, tab_width: usize) {
        let spaces = " ".repeat(tab_width.max(1));
        self.transform_selection_or_all(|input| input.replace('\t', &spaces));
    }

    pub fn space_to_tab(&mut self, tab_width: usize, leading_only: bool) {
        let tw = tab_width.max(1);
        let spaces = " ".repeat(tw);
        self.transform_selection_or_all(|input| {
            if leading_only {
                input
                    .split('\n')
                    .map(|l| {
                        let lead_spaces = l.bytes().take_while(|&b| b == b' ').count();
                        let tabs = lead_spaces / tw;
                        let rem = lead_spaces % tw;
                        format!("{}{}{}", "\t".repeat(tabs), " ".repeat(rem), &l[lead_spaces..])
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                input.replace(&spaces, "\t")
            }
        });
    }

    // ---- Indent & Comments ----

    pub fn indent_lines(&mut self, tab_width: usize, use_spaces: bool) {
        if self.read_only {
            return;
        }
        let pad = if use_spaces {
            " ".repeat(tab_width.max(1))
        } else {
            "\t".to_string()
        };
        let (start_line, end_line) = self.selected_line_span();
        self.push_undo();
        let mut lines: Vec<String> = self.text.split('\n').map(|s| s.to_string()).collect();
        for l in lines.iter_mut().take(end_line + 1).skip(start_line) {
            l.insert_str(0, &pad);
        }
        self.text = lines.join("\n");
        self.pending_cursor_sync = true;
        self.update_dirty();
    }

    pub fn unindent_lines(&mut self, tab_width: usize) {
        if self.read_only {
            return;
        }
        let tw = tab_width.max(1);
        let (start_line, end_line) = self.selected_line_span();
        self.push_undo();
        let mut lines: Vec<String> = self.text.split('\n').map(|s| s.to_string()).collect();
        for l in lines.iter_mut().take(end_line + 1).skip(start_line) {
            if l.starts_with('\t') {
                l.remove(0);
            } else {
                let remove_n = l.bytes().take(tw).take_while(|&b| b == b' ').count();
                l.drain(..remove_n);
            }
        }
        self.text = lines.join("\n");
        self.pending_cursor_sync = true;
        self.update_dirty();
    }

    pub fn toggle_line_comment(&mut self) {
        if self.read_only {
            return;
        }
        let (prefix, _) = SyntaxEngine::comment_tokens(&self.language);
        let prefix_trimmed = prefix.trim_end();
        let (start_line, end_line) = self.selected_line_span();
        self.push_undo();
        let mut lines: Vec<String> = self.text.split('\n').map(|s| s.to_string()).collect();
        let all_commented = lines
            .iter()
            .take(end_line + 1)
            .skip(start_line)
            .filter(|l| !l.trim().is_empty())
            .all(|l| l.trim_start().starts_with(prefix_trimmed));

        for l in lines.iter_mut().take(end_line + 1).skip(start_line) {
            if all_commented {
                if let Some(pos) = l.find(prefix) {
                    l.replace_range(pos..(pos + prefix.len()), "");
                } else if let Some(pos) = l.find(prefix_trimmed) {
                    l.replace_range(pos..(pos + prefix_trimmed.len()), "");
                }
            } else if !l.trim().is_empty() {
                let indent = l.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
                l.insert_str(indent, prefix);
            }
        }
        self.text = lines.join("\n");
        self.pending_cursor_sync = true;
        self.update_dirty();
    }

    pub fn toggle_block_comment(&mut self) {
        if self.read_only {
            return;
        }
        let (_, block) = SyntaxEngine::comment_tokens(&self.language);
        let (open, close) = block.unwrap_or(("/*", "*/"));
        self.transform_selection_or_all(|input| {
            let trimmed = input.trim();
            if trimmed.starts_with(open) && trimmed.ends_with(close) && trimmed.len() >= open.len() + close.len() {
                trimmed[open.len()..(trimmed.len() - close.len())].to_string()
            } else {
                format!("{}{}{}", open, input, close)
            }
        });
    }

    pub fn selected_line_span(&self) -> (usize, usize) {
        if let Some((s, e)) = self.selected_byte_range() {
            let l1 = self.text[..s].bytes().filter(|&b| b == b'\n').count();
            let l2 = self.text[..e].bytes().filter(|&b| b == b'\n').count();
            (l1, l2)
        } else {
            let (l1, _, _) = self.cursor_line_col();
            let idx = l1.saturating_sub(1);
            (idx, idx)
        }
    }

    // ---- Column Editor (Notepad++ Alt+C) ----

    pub fn apply_column_editor(&mut self, spec: &ColumnInsertSpec) {
        if self.read_only {
            return;
        }
        self.push_undo();
        let (_, col_1, _) = self.cursor_line_col();
        let target_col = col_1.saturating_sub(1);
        let (start_line, end_line) = if self.selection_chars.is_some() {
            self.selected_line_span()
        } else {
            (0, self.line_count().saturating_sub(1))
        };

        let mut lines: Vec<String> = self.text.split('\n').map(|s| s.to_string()).collect();
        let total_lines = end_line.saturating_sub(start_line) + 1;
        let repeat = spec.repeat.max(1);
        let max_num = spec.initial_number
            + ((total_lines.saturating_sub(1) / repeat) as i64) * spec.increase_by;
        let max_width = format_number(max_num, spec.radix, 0).len().max(format_number(spec.initial_number, spec.radix, 0).len());

        for (offset, line) in lines.iter_mut().take(end_line + 1).skip(start_line).enumerate() {
            let insertion = if spec.insert_text_mode {
                spec.text.clone()
            } else {
                let num = spec.initial_number + ((offset / repeat) as i64) * spec.increase_by;
                format_number(num, spec.radix, if spec.leading_zeros { max_width } else { 0 })
            };
            let cur_chars = line.chars().count();
            if cur_chars < target_col {
                line.push_str(&" ".repeat(target_col - cur_chars));
                line.push_str(&insertion);
            } else {
                let byte_pos = line
                    .char_indices()
                    .nth(target_col)
                    .map(|(i, _)| i)
                    .unwrap_or(line.len());
                line.insert_str(byte_pos, &insertion);
            }
        }
        self.text = lines.join("\n");
        self.pending_cursor_sync = true;
        self.update_dirty();
    }

    // ---- Bookmarks ----

    pub fn toggle_bookmark_current_line(&mut self) {
        let (line_1, _, _) = self.cursor_line_col();
        let l0 = line_1.saturating_sub(1);
        if !self.bookmarks.remove(&l0) {
            self.bookmarks.insert(l0);
        }
    }

    pub fn next_bookmark(&mut self) -> bool {
        if self.bookmarks.is_empty() {
            return false;
        }
        let (line_1, _, _) = self.cursor_line_col();
        let cur = line_1.saturating_sub(1);
        let next = self
            .bookmarks
            .range((cur + 1)..)
            .next()
            .or_else(|| self.bookmarks.iter().next())
            .copied();
        if let Some(target) = next {
            self.goto_line(target + 1);
            true
        } else {
            false
        }
    }

    pub fn prev_bookmark(&mut self) -> bool {
        if self.bookmarks.is_empty() {
            return false;
        }
        let (line_1, _, _) = self.cursor_line_col();
        let cur = line_1.saturating_sub(1);
        let prev = self
            .bookmarks
            .range(..cur)
            .next_back()
            .or_else(|| self.bookmarks.iter().next_back())
            .copied();
        if let Some(target) = prev {
            self.goto_line(target + 1);
            true
        } else {
            false
        }
    }

    pub fn inverse_bookmarks(&mut self) {
        let total = self.line_count();
        let mut next = BTreeSet::new();
        for i in 0..total {
            if !self.bookmarks.contains(&i) {
                next.insert(i);
            }
        }
        self.bookmarks = next;
    }

    pub fn extract_bookmarked_lines(&self) -> String {
        self.text
            .split('\n')
            .enumerate()
            .filter(|(i, _)| self.bookmarks.contains(i))
            .map(|(_, l)| l)
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn remove_bookmarked_lines(&mut self, remove_marked: bool) -> String {
        if self.read_only {
            return String::new();
        }
        self.push_undo();
        let mut removed = Vec::new();
        let mut kept = Vec::new();
        for (i, line) in self.text.split('\n').enumerate() {
            let is_marked = self.bookmarks.contains(&i);
            if is_marked == remove_marked {
                removed.push(line.to_string());
            } else {
                kept.push(line.to_string());
            }
        }
        self.text = kept.join("\n");
        self.bookmarks.clear();
        self.update_dirty();
        removed.join("\n")
    }

    // ---- Matching Brace ----

    pub fn find_matching_brace(&self) -> Option<(usize, usize)> {
        let bytes = self.text.as_bytes();
        if bytes.is_empty() {
            return None;
        }
        let b = self.char_to_byte(self.cursor_char);
        let candidate = if b < bytes.len() && is_brace(bytes[b]) {
            Some(b)
        } else if b > 0 && is_brace(bytes[b - 1]) {
            Some(b - 1)
        } else {
            None
        }?;

        let ch = bytes[candidate];
        let (target, forward) = match ch {
            b'(' => (b')', true),
            b'[' => (b']', true),
            b'{' => (b'}', true),
            b'<' => (b'>', true),
            b')' => (b'(', false),
            b']' => (b'[', false),
            b'}' => (b'{', false),
            b'>' => (b'<', false),
            _ => return None,
        };

        let mut depth = 0i32;
        if forward {
            for (i, &cur) in bytes.iter().enumerate().skip(candidate) {
                if cur == ch {
                    depth += 1;
                } else if cur == target {
                    depth -= 1;
                    if depth == 0 {
                        return Some((candidate, i));
                    }
                }
            }
        } else {
            for i in (0..=candidate).rev() {
                let cur = bytes[i];
                if cur == ch {
                    depth += 1;
                } else if cur == target {
                    depth -= 1;
                    if depth == 0 {
                        return Some((candidate, i));
                    }
                }
            }
        }
        None
    }

    pub fn goto_matching_brace(&mut self, select_between: bool) -> bool {
        if let Some((a, b)) = self.find_matching_brace() {
            let ca = self.byte_to_char(a);
            let cb = self.byte_to_char(b);
            if select_between {
                let lo = ca.min(cb);
                let hi = ca.max(cb) + 1;
                self.selection_chars = Some((lo, hi));
                self.cursor_char = hi;
            } else {
                self.cursor_char = cb;
                self.selection_chars = None;
            }
            self.pending_cursor_sync = true;
            let (ln, _, _) = self.cursor_line_col();
            self.pending_scroll_line = Some(ln);
            true
        } else {
            false
        }
    }

    // ---- Code Folding ----

    /// Compute foldable regions as (start_line_0, end_line_0, level_1_based) from braces & indentation.
    pub fn compute_fold_regions(&self) -> Vec<(usize, usize, usize)> {
        let lines: Vec<&str> = self.text.split('\n').collect();
        let mut regions = Vec::new();
        let mut brace_stack: Vec<(usize, usize)> = Vec::new();
        let mut depth = 0usize;

        for (i, line) in lines.iter().enumerate() {
            for ch in line.chars() {
                if ch == '{' {
                    depth += 1;
                    brace_stack.push((i, depth));
                } else if ch == '}' {
                    if let Some((start_line, lvl)) = brace_stack.pop() {
                        if i > start_line {
                            regions.push((start_line, i, lvl));
                        }
                    }
                    depth = depth.saturating_sub(1);
                }
            }
        }

        // Indentation fallback for Python/YAML/Markdown when no brace folds exist
        if regions.is_empty() {
            for i in 0..lines.len() {
                let l = lines[i];
                if l.trim().is_empty() {
                    continue;
                }
                let base_indent = l.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
                let mut end = i;
                for (j, next) in lines.iter().enumerate().skip(i + 1) {
                    if next.trim().is_empty() {
                        continue;
                    }
                    let ind = next.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
                    if ind > base_indent {
                        end = j;
                    } else {
                        break;
                    }
                }
                if end > i {
                    let level = (base_indent / 2) + 1;
                    regions.push((i, end, level));
                }
            }
        }

        regions.sort_by_key(|r| (r.0, r.1));
        regions
    }

    pub fn fold_level(&mut self, max_level: Option<usize>) {
        let regions = self.compute_fold_regions();
        for (start, _, lvl) in regions {
            if max_level.map(|m| lvl == m).unwrap_or(true) {
                self.folded_starts.insert(start);
            }
        }
    }

    pub fn unfold_all(&mut self) {
        self.folded_starts.clear();
    }

    // ---- Style Tokens & Overlays ----

    pub fn style_token(&mut self, style_id: u8, token: String) {
        if token.is_empty() {
            return;
        }
        let list = self.style_tokens.entry(style_id).or_default();
        if !list.contains(&token) {
            list.push(token);
        }
    }

    pub fn clear_style_token(&mut self, style_id: Option<u8>) {
        match style_id {
            Some(id) => {
                self.style_tokens.remove(&id);
            }
            None => self.style_tokens.clear(),
        }
    }

    pub fn collect_overlays(&self, enable_smart_highlight: bool) -> Vec<OverlaySpan> {
        let mut spans = Vec::new();

        // Notepad++ Smart Highlighting: when a single word is selected, highlight all matching whole-word occurrences
        if enable_smart_highlight {
            if let Some((sel_s, sel_e)) = self.selected_byte_range() {
                let word = &self.text[sel_s..sel_e];
                if word.len() >= 2
                    && word.len() <= 64
                    && word.chars().all(is_word_char)
                {
                    let mut offset = 0usize;
                    while let Some(pos) = self.text[offset..].find(word) {
                        let s = offset + pos;
                        let e = s + word.len();
                        let left_ok = s == 0
                            || !self.text[..s]
                                .chars()
                                .next_back()
                                .map(is_word_char)
                                .unwrap_or(false);
                        let right_ok = e == self.text.len()
                            || !self.text[e..]
                                .chars()
                                .next()
                                .map(is_word_char)
                                .unwrap_or(false);
                        if left_ok && right_ok && !(s == sel_s && e == sel_e) {
                            spans.push(OverlaySpan {
                                start: s,
                                end: e,
                                kind: HighlightOverlay::SmartHighlight,
                            });
                        }
                        offset = e;
                        if spans.len() > 2000 {
                            break;
                        }
                    }
                }
            }
        }

        for &(s, e) in &self.marks {
            if s < e && e <= self.text.len() {
                spans.push(OverlaySpan {
                    start: s,
                    end: e,
                    kind: HighlightOverlay::Mark,
                });
            }
        }

        for (&style_id, tokens) in &self.style_tokens {
            for tok in tokens {
                if tok.is_empty() {
                    continue;
                }
                let mut offset = 0usize;
                while let Some(pos) = self.text[offset..].find(tok.as_str()) {
                    let s = offset + pos;
                    let e = s + tok.len();
                    spans.push(OverlaySpan {
                        start: s,
                        end: e,
                        kind: HighlightOverlay::StyleToken(style_id),
                    });
                    offset = e;
                    if spans.len() > 4000 {
                        break;
                    }
                }
            }
        }

        if let Some((a, b)) = self.find_matching_brace() {
            spans.push(OverlaySpan {
                start: a,
                end: a + 1,
                kind: HighlightOverlay::BraceMatch,
            });
            spans.push(OverlaySpan {
                start: b,
                end: b + 1,
                kind: HighlightOverlay::BraceMatch,
            });
        }

        spans
    }

    pub fn summary(&self) -> DocSummary {
        let chars_total = self.text.chars().count();
        let chars_without_blanks = self.text.chars().filter(|c| !c.is_whitespace()).count();
        let words = self.text.split_whitespace().count();
        let lines = self.line_count();
        let bytes_encoded = encode_text(&self.text, self.encoding, self.eol).len();
        let (selected_chars, selected_lines) = if let Some(sel) = self.selected_text() {
            let sc = sel.chars().count();
            let sl = sel.bytes().filter(|&b| b == b'\n').count() + 1;
            (sc, sl)
        } else {
            (0, 0)
        };
        DocSummary {
            title: self.title.clone(),
            path: self.path.clone(),
            chars_total,
            chars_without_blanks,
            words,
            lines,
            bytes_encoded,
            selected_chars,
            selected_lines,
            encoding: self.encoding,
            eol: self.eol,
            language: self.language.clone(),
        }
    }

    pub fn collect_completion_words(&self, prefix: &str) -> Vec<String> {
        let mut set = BTreeSet::new();
        let p_low = prefix.to_lowercase();
        for tok in self.text.split(|c: char| !is_word_char(c)) {
            if tok.len() >= 2 && tok != prefix && tok.to_lowercase().starts_with(&p_low) {
                set.insert(tok.to_string());
                if set.len() >= 30 {
                    break;
                }
            }
        }
        set.into_iter().collect()
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_brace(b: u8) -> bool {
    matches!(b, b'(' | b')' | b'[' | b']' | b'{' | b'}' | b'<' | b'>')
}

fn extract_i64(s: &str) -> i64 {
    s.trim()
        .split(|c: char| !c.is_ascii_digit() && c != '-' && c != '+')
        .find(|part| !part.is_empty())
        .and_then(|p| p.parse::<i64>().ok())
        .unwrap_or(i64::MAX)
}

fn extract_f64(s: &str) -> f64 {
    s.trim()
        .split(|c: char| !c.is_ascii_digit() && c != '-' && c != '+' && c != '.')
        .find(|part| !part.is_empty())
        .and_then(|p| p.parse::<f64>().ok())
        .unwrap_or(f64::INFINITY)
}

fn format_number(n: i64, radix: NumberRadix, pad_width: usize) -> String {
    let raw = match radix {
        NumberRadix::Dec => format!("{}", n),
        NumberRadix::Hex => format!("{:X}", n),
        NumberRadix::Oct => format!("{:o}", n),
        NumberRadix::Bin => format!("{:b}", n),
    };
    if pad_width > raw.len() {
        format!("{}{}", "0".repeat(pad_width - raw.len()), raw)
    } else {
        raw
    }
}

pub fn apply_case(input: &str, kind: CaseTransform) -> String {
    match kind {
        CaseTransform::Upper => input.to_uppercase(),
        CaseTransform::Lower => input.to_lowercase(),
        CaseTransform::Proper => {
            let mut out = String::with_capacity(input.len());
            let mut new_word = true;
            for ch in input.chars() {
                if ch.is_alphanumeric() {
                    if new_word {
                        out.extend(ch.to_uppercase());
                        new_word = false;
                    } else {
                        out.extend(ch.to_lowercase());
                    }
                } else {
                    out.push(ch);
                    new_word = true;
                }
            }
            out
        }
        CaseTransform::Sentence => {
            let mut out = String::with_capacity(input.len());
            let mut cap = true;
            for ch in input.chars() {
                if ch.is_alphabetic() {
                    if cap {
                        out.extend(ch.to_uppercase());
                        cap = false;
                    } else {
                        out.extend(ch.to_lowercase());
                    }
                } else {
                    out.push(ch);
                    if matches!(ch, '.' | '!' | '?' | '\n') {
                        cap = true;
                    }
                }
            }
            out
        }
        CaseTransform::Invert => input
            .chars()
            .flat_map(|c| {
                if c.is_uppercase() {
                    c.to_lowercase().collect::<Vec<_>>()
                } else if c.is_lowercase() {
                    c.to_uppercase().collect::<Vec<_>>()
                } else {
                    vec![c]
                }
            })
            .collect(),
        CaseTransform::Random => {
            let mut state: u64 = 0x9E3779B97F4A7C15 ^ (input.len() as u64);
            input
                .chars()
                .flat_map(|c| {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    if state & 1 == 0 {
                        c.to_uppercase().collect::<Vec<_>>()
                    } else {
                        c.to_lowercase().collect::<Vec<_>>()
                    }
                })
                .collect()
        }
    }
}

pub fn simple_hash(s: &str) -> u64 {
    let mut h: u64 = 14695981039346656037;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_line_sort_dedup_and_blank_ops() {
        let mut doc = Document::new_untitled(1, 1);
        doc.text = "10 apple  \n2 banana\n10 apple  \n\n30 cherry\t".to_string();
        doc.trim_trailing_space();
        assert_eq!(doc.text, "10 apple\n2 banana\n10 apple\n\n30 cherry");
        doc.remove_empty_lines(true);
        assert_eq!(doc.text, "10 apple\n2 banana\n10 apple\n30 cherry");
        doc.remove_duplicate_lines(false);
        assert_eq!(doc.text, "10 apple\n2 banana\n30 cherry");
        doc.sort_lines(SortKind::IntAsc);
        assert_eq!(doc.text, "2 banana\n10 apple\n30 cherry");
    }

    #[test]
    fn test_remove_empty_lines_in_selection() {
        let mut doc = Document::new_untitled(1, 1);
        doc.text = "keep1\n\na\n\n   \nb\n\nkeep2".to_string();
        // Select "a\n\n   \nb\n" (with trailing newline)
        let start = doc.text.find("a\n").unwrap();
        let end = doc.text.find("\nkeep2").unwrap();
        doc.selection_chars = Some((doc.byte_to_char(start), doc.byte_to_char(end)));
        doc.pending_cursor_sync = false;

        doc.remove_empty_lines(true);
        assert_eq!(doc.text, "keep1\n\na\nb\n\nkeep2");
        assert!(doc.pending_cursor_sync);
    }

    #[test]
    fn test_column_editor_numbers() {
        let mut doc = Document::new_untitled(1, 1);
        doc.text = "a\nb\nc".to_string();
        doc.cursor_char = 0;
        let spec = ColumnInsertSpec {
            insert_text_mode: false,
            text: String::new(),
            initial_number: 1,
            increase_by: 1,
            repeat: 1,
            leading_zeros: true,
            radix: NumberRadix::Dec,
        };
        doc.apply_column_editor(&spec);
        assert_eq!(doc.text, "1a\n2b\n3c");
    }

    #[test]
    fn test_matching_brace_and_undo() {
        let mut doc = Document::new_untitled(1, 1);
        doc.text = "fn main() { println!(\"hi\"); }".to_string();
        doc.cursor_char = 10; // '{'
        assert_eq!(doc.find_matching_brace(), Some((10, 28)));
        doc.convert_case(CaseTransform::Upper);
        assert!(doc.text.starts_with("FN MAIN"));
        assert!(doc.undo());
        assert!(doc.text.starts_with("fn main"));
    }

    #[test]
    fn test_bookmarks_and_comment_toggle() {
        let mut doc = Document::new_untitled(1, 1);
        doc.language = "Rust".to_string();
        doc.text = "let a = 1;\nlet b = 2;\nlet c = 3;".to_string();
        doc.bookmarks.insert(1);
        assert_eq!(doc.extract_bookmarked_lines(), "let b = 2;");
        doc.selection_chars = Some((0, doc.text.len()));
        doc.toggle_line_comment();
        assert_eq!(doc.text, "// let a = 1;\n// let b = 2;\n// let c = 3;");
        doc.toggle_line_comment();
        assert_eq!(doc.text, "let a = 1;\nlet b = 2;\nlet c = 3;");
    }

    #[test]
    fn test_auto_close_brackets_and_wrap() {
        let mut doc = Document::new_untitled(1, 1);
        doc.text = "fn foo".to_string();
        doc.cursor_char = 6;
        assert!(doc.handle_auto_close_char('('));
        assert_eq!(doc.text, "fn foo()");
        assert_eq!(doc.cursor_char, 7);
        // Over-typing ')' skips over it instead of duplicating
        assert!(doc.handle_auto_close_char(')'));
        assert_eq!(doc.text, "fn foo()");
        assert_eq!(doc.cursor_char, 8);
        // Wrapping selection with quotes
        doc.text = "hello world".to_string();
        doc.selection_chars = Some((0, 5));
        doc.cursor_char = 5;
        assert!(doc.handle_auto_close_char('"'));
        assert_eq!(doc.text, "\"hello\" world");
        assert_eq!(doc.selection_chars, Some((1, 6)));
    }

    #[test]
    fn test_page_vertical_move_preserves_column() {
        let mut doc = Document::new_untitled(1, 1);
        doc.text = "abcdef\nxy\n123456\n".to_string();
        // Place caret at column 6 on line 1.
        doc.cursor_char = 5;
        doc.move_cursor_vertical(1);
        let (line, col, _) = doc.cursor_line_col();
        assert_eq!(line, 2);
        // Line 2 only has 2 chars, so the caret clamps to its end.
        assert_eq!(col, 3);
        doc.move_cursor_vertical(1);
        let (line, col, _) = doc.cursor_line_col();
        assert_eq!(line, 3);
        // Column stays where it was (end of previous short line).
        assert_eq!(col, 3);
        doc.move_cursor_vertical(-10);
        let (line, _, _) = doc.cursor_line_col();
        assert_eq!(line, 1);

        // Already at top: PageUp should be a no-op (no scroll/cursor sync flicker).
        doc.pending_scroll_line = None;
        doc.pending_cursor_sync = false;
        doc.move_cursor_vertical(-10);
        assert_eq!(doc.pending_scroll_line, None);
        assert!(!doc.pending_cursor_sync);

        // Move to very last line, then PageDown again: should be a no-op.
        doc.move_cursor_vertical(100);
        doc.pending_scroll_line = None;
        doc.pending_cursor_sync = false;
        doc.move_cursor_vertical(10);
        assert_eq!(doc.pending_scroll_line, None);
        assert!(!doc.pending_cursor_sync);
    }

    #[test]
    fn test_delete_backward_and_forward() {
        let mut doc = Document::new_untitled(1, 1);
        doc.text = "abc".to_string();
        doc.cursor_char = 1;
        assert!(doc.delete_forward());
        assert_eq!(doc.text, "ac");
        assert_eq!(doc.cursor_char, 1);
        assert!(doc.delete_backward());
        assert_eq!(doc.text, "c");
        assert_eq!(doc.cursor_char, 0);
    }

    #[test]
    fn test_large_file_windowed_edit_and_flush() {
        let mut doc = Document::new_untitled(1, 1);
        // Generate > 512 KB of lines (~1200 lines of ~500 bytes each)
        let mut buf = String::with_capacity(600_000);
        for i in 1..=1200 {
            buf.push_str(&format!("line {:04}: {}\n", i, "x".repeat(480)));
        }
        doc.text = buf;
        assert!(doc.is_large_file());

        // Load first window (lines 1..=500), edit line 1, flush, and verify line 501 is intact
        doc.load_large_window(0);
        assert_eq!(doc.large_window_start_line, 0);
        assert!(doc.large_window_text.starts_with("line 0001:"));
        doc.large_window_text = doc.large_window_text.replacen("line 0001:", "EDITED 0001:", 1);
        doc.large_window_dirty = true;

        // Jumping to line 900 should auto-flush the edit and shift the window
        doc.goto_line(900);
        assert!(!doc.large_window_dirty);
        assert!(doc.text.starts_with("EDITED 0001:"));
        assert!(doc.text.contains("line 0501:"));
        let (ln, _, _) = doc.display_cursor_line_col();
        assert_eq!(ln, 900);
    }
}
