use globset::{Glob, GlobSet, GlobSetBuilder};
use regex::{Regex, RegexBuilder};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};
use walkdir::WalkDir;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchMode {
    Normal,
    Extended,
    Regex,
}

#[derive(Debug, Clone)]
pub struct SearchQuery {
    pub find_text: String,
    pub replace_text: String,
    pub mode: SearchMode,
    pub match_case: bool,
    pub whole_word: bool,
    pub wrap_around: bool,
    pub dot_matches_newline: bool,
    pub in_selection: bool,
    pub backward: bool,
    pub bookmark_line: bool,
    pub purge_previous_marks: bool,
    // Find in files fields
    pub directory: String,
    pub filters: String,
    pub include_subfolders: bool,
}

impl Default for SearchQuery {
    fn default() -> Self {
        Self {
            find_text: String::new(),
            replace_text: String::new(),
            mode: SearchMode::Normal,
            match_case: false,
            whole_word: false,
            wrap_around: true,
            dot_matches_newline: false,
            in_selection: false,
            backward: false,
            bookmark_line: false,
            purge_previous_marks: true,
            directory: String::new(),
            filters: "*.*".to_string(),
            include_subfolders: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SearchHit {
    pub doc_id: Option<u64>,
    pub path: Option<PathBuf>,
    pub title: String,
    pub line_1: usize,
    pub col_1: usize,
    pub byte_start: usize,
    pub byte_end: usize,
    pub line_preview: String,
}

pub fn unescape_extended(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('0') => out.push('\0'),
                Some('\\') => out.push('\\'),
                Some('x') => {
                    let h1 = chars.next();
                    let h2 = chars.next();
                    if let (Some(a), Some(b)) = (h1, h2) {
                        let hex_s: String = [a, b].into_iter().collect();
                        if let Ok(val) = u8::from_str_radix(&hex_s, 16) {
                            out.push(val as char);
                        }
                    }
                }
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn build_regex(q: &SearchQuery) -> Result<Regex, String> {
    if q.find_text.is_empty() {
        return Err("Search pattern is empty.".to_string());
    }
    let raw_pattern = match q.mode {
        SearchMode::Normal => regex::escape(&q.find_text),
        SearchMode::Extended => regex::escape(&unescape_extended(&q.find_text)),
        SearchMode::Regex => q.find_text.clone(),
    };
    let final_pattern = if q.whole_word {
        format!(r"\b(?:{})\b", raw_pattern)
    } else {
        raw_pattern
    };
    RegexBuilder::new(&final_pattern)
        .case_insensitive(!q.match_case)
        .dot_matches_new_line(q.dot_matches_newline)
        .multi_line(true)
        .build()
        .map_err(|e| format!("Invalid search pattern: {}", e))
}

pub fn find_all_ranges(text: &str, q: &SearchQuery) -> Result<Vec<(usize, usize)>, String> {
    let re = build_regex(q)?;
    Ok(re.find_iter(text).map(|m| (m.start(), m.end())).collect())
}

pub fn find_next(
    text: &str,
    from_byte: usize,
    q: &SearchQuery,
) -> Result<Option<(usize, usize)>, String> {
    let re = build_regex(q)?;
    let clamped = from_byte.min(text.len());
    // Ensure `clamped` is on a UTF-8 char boundary.
    let mut start = clamped;
    while start > 0 && !text.is_char_boundary(start) {
        start -= 1;
    }

    if q.backward {
        if let Some(m) = re.find_iter(&text[..start]).last() {
            return Ok(Some((m.start(), m.end())));
        }
        if q.wrap_around {
            if let Some(m) = re.find_iter(text).last() {
                return Ok(Some((m.start(), m.end())));
            }
        }
        Ok(None)
    } else {
        if let Some(m) = re.find_at(text, start) {
            return Ok(Some((m.start(), m.end())));
        }
        if q.wrap_around {
            if let Some(m) = re.find(text) {
                return Ok(Some((m.start(), m.end())));
            }
        }
        Ok(None)
    }
}

pub fn replacement_string(q: &SearchQuery) -> String {
    match q.mode {
        SearchMode::Normal => q.replace_text.clone(),
        SearchMode::Extended => unescape_extended(&q.replace_text),
        SearchMode::Regex => q.replace_text.clone(),
    }
}

pub fn replace_all_in_text(text: &str, q: &SearchQuery) -> Result<(String, usize), String> {
    let re = build_regex(q)?;
    let count = re.find_iter(text).count();
    if count == 0 {
        return Ok((text.to_string(), 0));
    }
    let rep = replacement_string(q);
    let replaced = match q.mode {
        SearchMode::Regex => re.replace_all(text, rep.as_str()).into_owned(),
        SearchMode::Normal | SearchMode::Extended => {
            re.replace_all(text, regex::NoExpand(&rep)).into_owned()
        }
    };
    Ok((replaced, count))
}

/// Truncate very long single-line previews (e.g., minified JS/JSON) so the
/// Search Results panel stays fast and never hangs rendering a 500 KB line.
fn truncate_preview(line: &str, match_offset_in_line: usize) -> String {
    const MAX_CHARS: usize = 220;
    let trimmed = line.trim_end_matches('\r');
    if trimmed.len() <= MAX_CHARS {
        return trimmed.to_string();
    }
    // Slice around the match position on valid char boundaries.
    let mut start = match_offset_in_line.saturating_sub(60).min(trimmed.len());
    while start > 0 && !trimmed.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = (start + MAX_CHARS).min(trimmed.len());
    while end > start && !trimmed.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = String::with_capacity(end - start + 8);
    if start > 0 {
        out.push_str("...");
    }
    out.push_str(&trimmed[start..end]);
    if end < trimmed.len() {
        out.push_str("...");
    }
    out
}

pub fn collect_hits_with_regex(
    text: &str,
    doc_id: Option<u64>,
    path: Option<PathBuf>,
    title: &str,
    re: &Regex,
    max_hits: usize,
) -> Vec<SearchHit> {
    if max_hits == 0 {
        return Vec::new();
    }
    let mut hits = Vec::new();
    let mut line_starts: Option<Vec<usize>> = None;

    for m in re.find_iter(text) {
        let starts = line_starts.get_or_insert_with(|| {
            let mut v = vec![0usize];
            for (i, b) in text.bytes().enumerate() {
                if b == b'\n' {
                    v.push(i + 1);
                }
            }
            v
        });
        let line_idx = match starts.binary_search(&m.start()) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        let line_start = starts[line_idx];
        let line_end = starts
            .get(line_idx + 1)
            .map(|&n| n.saturating_sub(1))
            .unwrap_or(text.len());
        let col_1 = text[line_start..m.start()].chars().count() + 1;
        let preview = truncate_preview(&text[line_start..line_end], m.start() - line_start);
        hits.push(SearchHit {
            doc_id,
            path: path.clone(),
            title: title.to_string(),
            line_1: line_idx + 1,
            col_1,
            byte_start: m.start(),
            byte_end: m.end(),
            line_preview: preview,
        });
        if hits.len() >= max_hits {
            break;
        }
    }
    hits
}

pub fn collect_hits_in_text(
    text: &str,
    doc_id: Option<u64>,
    path: Option<PathBuf>,
    title: &str,
    q: &SearchQuery,
) -> Result<Vec<SearchHit>, String> {
    let re = build_regex(q)?;
    Ok(collect_hits_with_regex(text, doc_id, path, title, &re, 10_000))
}

#[derive(Debug, Clone)]
pub enum SearchJobUpdate {
    Progress {
        files_searched: usize,
        hits_batch: Vec<SearchHit>,
    },
    FinishedFind {
        files_searched: usize,
        total_hits: usize,
        cancelled: bool,
        truncated: bool,
    },
    FinishedReplace {
        replacements: usize,
        files_modified: usize,
        cancelled: bool,
    },
    Error(String),
}

fn should_skip_dir_name(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | ".hg"
            | ".svn"
            | "target"
            | "node_modules"
            | ".venv"
            | "venv"
            | "__pycache__"
            | "DerivedData"
            | ".next"
            | ".nuxt"
            | ".cache"
            | "Pods"
    )
}

fn build_filter_globset(filters_raw: &str) -> Result<GlobSet, String> {
    let mut glob_builder = GlobSetBuilder::new();
    let filters = if filters_raw.trim().is_empty() {
        "*.*"
    } else {
        filters_raw.trim()
    };
    for part in filters.split(|c| c == ';' || c == ',' || c == ' ') {
        let p = part.trim();
        if !p.is_empty() {
            let pat = if p == "*.*" { "*" } else { p };
            if let Ok(g) = Glob::new(pat) {
                glob_builder.add(g);
            }
        }
    }
    glob_builder
        .build()
        .map_err(|e| format!("Invalid file filter: {}", e))
}

pub fn find_in_files_streaming(
    q: &SearchQuery,
    cancel: Arc<AtomicBool>,
    tx: Sender<SearchJobUpdate>,
    notify: impl Fn() + Send + 'static,
) {
    const MAX_TOTAL_HITS: usize = 10_000;
    let dir = Path::new(q.directory.trim());
    if !dir.is_dir() {
        let _ = tx.send(SearchJobUpdate::Error(format!(
            "Directory does not exist: {}",
            dir.display()
        )));
        notify();
        return;
    }
    let re = match build_regex(q) {
        Ok(r) => r,
        Err(e) => {
            let _ = tx.send(SearchJobUpdate::Error(e));
            notify();
            return;
        }
    };
    let globset = match build_filter_globset(&q.filters) {
        Ok(g) => g,
        Err(e) => {
            let _ = tx.send(SearchJobUpdate::Error(e));
            notify();
            return;
        }
    };

    let walker = if q.include_subfolders {
        WalkDir::new(dir)
    } else {
        WalkDir::new(dir).max_depth(1)
    };

    let mut pending_batch: Vec<SearchHit> = Vec::new();
    let mut total_hits = 0usize;
    let mut files_searched = 0usize;
    let mut cancelled = false;
    let mut truncated = false;
    let mut last_flush = Instant::now();

    for entry in walker
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            if e.file_type().is_dir() {
                let name = e.file_name().to_string_lossy();
                return !should_skip_dir_name(&name);
            }
            true
        })
        .flatten()
    {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let fname = entry.file_name().to_string_lossy();
        if !globset.is_match(fname.as_ref()) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.len() > 16 * 1024 * 1024 {
            continue; // skip huge >16MB files in directory scan
        }
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        if bytes.iter().take(4096).any(|&b| b == 0) {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        files_searched += 1;
        let remaining = MAX_TOTAL_HITS.saturating_sub(total_hits);
        let title = path.display().to_string();
        let mut hits = collect_hits_with_regex(&text, None, Some(path.to_path_buf()), &title, &re, remaining);
        total_hits += hits.len();
        pending_batch.append(&mut hits);

        if pending_batch.len() >= 100 || last_flush.elapsed() >= Duration::from_millis(60) {
            let batch = std::mem::take(&mut pending_batch);
            if tx
                .send(SearchJobUpdate::Progress {
                    files_searched,
                    hits_batch: batch,
                })
                .is_err()
            {
                return;
            }
            notify();
            last_flush = Instant::now();
        }

        if total_hits >= MAX_TOTAL_HITS {
            truncated = true;
            break;
        }
    }

    if !pending_batch.is_empty() {
        let _ = tx.send(SearchJobUpdate::Progress {
            files_searched,
            hits_batch: pending_batch,
        });
    }
    let _ = tx.send(SearchJobUpdate::FinishedFind {
        files_searched,
        total_hits,
        cancelled,
        truncated,
    });
    notify();
}

pub fn replace_in_files_streaming(
    q: &SearchQuery,
    cancel: Arc<AtomicBool>,
    tx: Sender<SearchJobUpdate>,
    notify: impl Fn() + Send + 'static,
) {
    let dir = Path::new(q.directory.trim());
    if !dir.is_dir() {
        let _ = tx.send(SearchJobUpdate::Error(format!(
            "Directory does not exist: {}",
            dir.display()
        )));
        notify();
        return;
    }
    let re = match build_regex(q) {
        Ok(r) => r,
        Err(e) => {
            let _ = tx.send(SearchJobUpdate::Error(e));
            notify();
            return;
        }
    };
    let globset = match build_filter_globset(&q.filters) {
        Ok(g) => g,
        Err(e) => {
            let _ = tx.send(SearchJobUpdate::Error(e));
            notify();
            return;
        }
    };
    let rep = replacement_string(q);

    let walker = if q.include_subfolders {
        WalkDir::new(dir)
    } else {
        WalkDir::new(dir).max_depth(1)
    };

    let mut total_replacements = 0usize;
    let mut files_modified = 0usize;
    let mut files_searched = 0usize;
    let mut cancelled = false;
    let mut last_flush = Instant::now();

    for entry in walker
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            if e.file_type().is_dir() {
                let name = e.file_name().to_string_lossy();
                return !should_skip_dir_name(&name);
            }
            true
        })
        .flatten()
    {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let fname = entry.file_name().to_string_lossy();
        if !globset.is_match(fname.as_ref()) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.len() > 16 * 1024 * 1024 {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        if text.as_bytes().iter().take(4096).any(|&b| b == 0) {
            continue;
        }
        files_searched += 1;
        let count = re.find_iter(&text).count();
        if count > 0 {
            let new_text = match q.mode {
                SearchMode::Regex => re.replace_all(&text, rep.as_str()).into_owned(),
                SearchMode::Normal | SearchMode::Extended => {
                    re.replace_all(&text, regex::NoExpand(&rep)).into_owned()
                }
            };
            if std::fs::write(path, new_text).is_ok() {
                total_replacements += count;
                files_modified += 1;
            }
        }
        if last_flush.elapsed() >= Duration::from_millis(80) {
            let _ = tx.send(SearchJobUpdate::Progress {
                files_searched,
                hits_batch: Vec::new(),
            });
            notify();
            last_flush = Instant::now();
        }
    }

    let _ = tx.send(SearchJobUpdate::FinishedReplace {
        replacements: total_replacements,
        files_modified,
        cancelled,
    });
    notify();
}

pub fn find_in_files(q: &SearchQuery) -> Result<(Vec<SearchHit>, usize), String> {
    let dir = Path::new(q.directory.trim());
    if !dir.is_dir() {
        return Err(format!("Directory does not exist: {}", dir.display()));
    }
    let re = build_regex(q)?;
    let globset = build_filter_globset(&q.filters)?;

    let walker = if q.include_subfolders {
        WalkDir::new(dir)
    } else {
        WalkDir::new(dir).max_depth(1)
    };

    let mut all_hits = Vec::new();
    let mut files_searched = 0usize;

    for entry in walker
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            if e.file_type().is_dir() {
                let name = e.file_name().to_string_lossy();
                return !should_skip_dir_name(&name);
            }
            true
        })
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let fname = entry.file_name().to_string_lossy();
        if !globset.is_match(fname.as_ref()) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.len() > 16 * 1024 * 1024 {
            continue;
        }
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        if bytes.iter().take(4096).any(|&b| b == 0) {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        files_searched += 1;
        let title = path.display().to_string();
        let remaining = 10_000usize.saturating_sub(all_hits.len());
        let mut hits = collect_hits_with_regex(&text, None, Some(path.to_path_buf()), &title, &re, remaining);
        all_hits.append(&mut hits);
        if all_hits.len() >= 10_000 {
            break;
        }
    }

    Ok((all_hits, files_searched))
}

pub fn replace_in_files(q: &SearchQuery) -> Result<(usize, usize), String> {
    let (hits, _) = find_in_files(q)?;
    let mut unique_paths: Vec<PathBuf> = hits.into_iter().filter_map(|h| h.path).collect();
    unique_paths.sort();
    unique_paths.dedup();

    let mut total_replacements = 0usize;
    let mut files_modified = 0usize;
    for path in unique_paths {
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok((new_text, count)) = replace_all_in_text(&text, q) {
                if count > 0 && std::fs::write(&path, new_text).is_ok() {
                    total_replacements += count;
                    files_modified += 1;
                }
            }
        }
    }
    Ok((total_replacements, files_modified))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extended_and_regex_replace() {
        let mut q = SearchQuery::default();
        q.find_text = r"(\w+)=(\d+)".to_string();
        q.replace_text = "$1: $2".to_string();
        q.mode = SearchMode::Regex;
        let (out, count) = replace_all_in_text("a=1\nb=22", &q).unwrap();
        assert_eq!(count, 2);
        assert_eq!(out, "a: 1\nb: 22");

        let mut q2 = SearchQuery::default();
        q2.find_text = r"\n".to_string();
        q2.replace_text = r",\t".to_string();
        q2.mode = SearchMode::Extended;
        let (out2, count2) = replace_all_in_text("x\ny\nz", &q2).unwrap();
        assert_eq!(count2, 2);
        assert_eq!(out2, "x,\ty,\tz");
    }

    #[test]
    fn test_fast_find_next_forward_backward_wrap() {
        let mut q = SearchQuery::default();
        q.find_text = "abc".to_string();
        let text = "000 abc 111 abc 222";
        assert_eq!(find_next(text, 0, &q).unwrap(), Some((4, 7)));
        assert_eq!(find_next(text, 7, &q).unwrap(), Some((12, 15)));
        assert_eq!(find_next(text, 15, &q).unwrap(), Some((4, 7))); // wraps
        q.backward = true;
        assert_eq!(find_next(text, 12, &q).unwrap(), Some((4, 7)));
        assert_eq!(find_next(text, 4, &q).unwrap(), Some((12, 15))); // wraps backward
    }
}
