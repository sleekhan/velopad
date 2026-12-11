use crate::core::document::Document;
use crate::core::encoding::{EolMode, FileEncoding};
use crate::core::split_layout::SplitNode;
use crate::storage::config::{app_data_dir, session_path};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionTab {
    pub doc_id: u64,
    pub title: String,
    pub path: Option<PathBuf>,
    /// Legacy inline backup text (supported for backwards compatibility with older sessions)
    #[serde(default)]
    pub backup_text: Option<String>,
    /// External per-tab atomic backup snapshot filename inside `backup/`
    #[serde(default)]
    pub backup_file: Option<String>,
    pub encoding: FileEncoding,
    pub eol: EolMode,
    pub language: String,
    pub cursor_char: usize,
    pub bookmarks: Vec<usize>,
    pub pinned: bool,
    pub read_only: bool,
    pub in_secondary_view: bool,
    #[serde(default)]
    pub pane_id: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SessionFile {
    pub tabs: Vec<SessionTab>,
    pub active_primary: usize,
    pub active_secondary: usize,
    pub split_view: bool,
    #[serde(default)]
    pub split_tree: Option<SplitNode>,
    #[serde(default)]
    pub pane_actives: Vec<(usize, usize)>,
    #[serde(default)]
    pub active_pane_id: usize,
}

pub fn backup_dir() -> PathBuf {
    app_data_dir().join("backup")
}

/// Crash-safe atomic file write: write to `.tmp`, flush + `sync_all()`, then atomically `rename()`.
/// Even under `kill -9` or sudden power loss, the target file is never partially written or corrupted.
pub fn atomic_write_bytes(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Failed to create dir: {}", e))?;
    }
    let tmp = path.with_extension(format!(
        "{}.tmp",
        path.extension().and_then(|e| e.to_str()).unwrap_or("bak")
    ));
    {
        let mut f = std::fs::File::create(&tmp).map_err(|e| format!("Create temp failed: {}", e))?;
        f.write_all(data).map_err(|e| format!("Write temp failed: {}", e))?;
        f.sync_all().map_err(|e| format!("Sync temp failed: {}", e))?;
    }
    std::fs::rename(&tmp, path).map_err(|e| format!("Atomic rename failed: {}", e))?;
    Ok(())
}

/// Persist full session manifest + individual `.bak` snapshots for every unsaved or modified tab.
pub fn save_snapshot(
    manifest_path: &Path,
    bak_dir: &Path,
    primary_docs: &[Document],
    secondary_docs: &[Document],
    active_primary: usize,
    active_secondary: usize,
    split_view: bool,
    enable_backup: bool,
) -> Result<(), String> {
    std::fs::create_dir_all(bak_dir).map_err(|e| format!("Create backup dir failed: {}", e))?;

    let mut tabs = Vec::with_capacity(primary_docs.len() + secondary_docs.len());
    let mut live_bak_files = HashSet::new();

    for (in_sec, list) in [(false, primary_docs), (true, secondary_docs)] {
        for d in list {
            let needs_backup =
                enable_backup && (d.path.is_none() || d.is_dirty) && d.text.len() <= 16 * 1024 * 1024;
            let backup_file = if needs_backup {
                let fname = format!("tab_{}.bak", d.id);
                let bak_path = bak_dir.join(&fname);
                atomic_write_bytes(&bak_path, d.text.as_bytes())?;
                live_bak_files.insert(fname.clone());
                Some(fname)
            } else {
                None
            };

            tabs.push(SessionTab {
                doc_id: d.id,
                title: d.title.clone(),
                path: d.path.clone(),
                backup_text: None,
                backup_file,
                encoding: d.encoding,
                eol: d.eol,
                language: d.language.clone(),
                cursor_char: d.cursor_char,
                bookmarks: d.bookmarks.iter().copied().collect(),
                pinned: d.pinned,
                read_only: d.read_only,
                in_secondary_view: in_sec,
                pane_id: if in_sec { 1 } else { 0 },
            });
        }
    }

    let session = SessionFile {
        tabs,
        active_primary,
        active_secondary,
        split_view,
        split_tree: None,
        pane_actives: Vec::new(),
        active_pane_id: 0,
    };

    let json = serde_json::to_string_pretty(&session).map_err(|e| e.to_string())?;
    atomic_write_bytes(manifest_path, json.as_bytes())?;

    // Clean up orphaned `.bak` files from tabs that were saved or closed
    if let Ok(entries) = std::fs::read_dir(bak_dir) {
        for entry in entries.flatten() {
            let fname = entry.file_name().to_string_lossy().into_owned();
            if fname.ends_with(".bak") && !live_bak_files.contains(&fname) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    Ok(())
}

pub fn save_default_snapshot(
    primary_docs: &[Document],
    secondary_docs: &[Document],
    active_primary: usize,
    active_secondary: usize,
    split_view: bool,
    enable_backup: bool,
) -> Result<(), String> {
    save_snapshot(
        &session_path(),
        &backup_dir(),
        primary_docs,
        secondary_docs,
        active_primary,
        active_secondary,
        split_view,
        enable_backup,
    )
}

/// Persist multi-pane session manifest + individual `.bak` snapshots for every unsaved/modified tab.
pub fn save_multi_pane_snapshot(
    manifest_path: &Path,
    bak_dir: &Path,
    panes: &[(usize, &[Document], usize)],
    split_tree: &SplitNode,
    active_pane_id: usize,
    enable_backup: bool,
) -> Result<(), String> {
    std::fs::create_dir_all(bak_dir).map_err(|e| format!("Create backup dir failed: {}", e))?;

    let mut tabs = Vec::new();
    let mut live_bak_files = HashSet::new();
    let mut pane_actives = Vec::with_capacity(panes.len());

    let primary_id = panes.first().map(|(id, _, _)| *id).unwrap_or(0);
    let mut active_primary = 0usize;
    let mut active_secondary = 0usize;

    for (idx, &(pane_id, list, act)) in panes.iter().enumerate() {
        pane_actives.push((pane_id, act));
        if idx == 0 {
            active_primary = act;
        } else if idx == 1 {
            active_secondary = act;
        }
        for d in list {
            let needs_backup =
                enable_backup && (d.path.is_none() || d.is_dirty) && d.text.len() <= 16 * 1024 * 1024;
            let backup_file = if needs_backup {
                let fname = format!("tab_{}.bak", d.id);
                let bak_path = bak_dir.join(&fname);
                atomic_write_bytes(&bak_path, d.text.as_bytes())?;
                live_bak_files.insert(fname.clone());
                Some(fname)
            } else {
                None
            };

            tabs.push(SessionTab {
                doc_id: d.id,
                title: d.title.clone(),
                path: d.path.clone(),
                backup_text: None,
                backup_file,
                encoding: d.encoding,
                eol: d.eol,
                language: d.language.clone(),
                cursor_char: d.cursor_char,
                bookmarks: d.bookmarks.iter().copied().collect(),
                pinned: d.pinned,
                read_only: d.read_only,
                in_secondary_view: pane_id != primary_id,
                pane_id,
            });
        }
    }

    let session = SessionFile {
        tabs,
        active_primary,
        active_secondary,
        split_view: panes.len() > 1,
        split_tree: Some(split_tree.clone()),
        pane_actives,
        active_pane_id,
    };

    let json = serde_json::to_string_pretty(&session).map_err(|e| e.to_string())?;
    atomic_write_bytes(manifest_path, json.as_bytes())?;

    if let Ok(entries) = std::fs::read_dir(bak_dir) {
        for entry in entries.flatten() {
            let fname = entry.file_name().to_string_lossy().into_owned();
            if fname.ends_with(".bak") && !live_bak_files.contains(&fname) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    Ok(())
}

pub fn save_default_multi_pane_snapshot(
    panes: &[(usize, &[Document], usize)],
    split_tree: &SplitNode,
    active_pane_id: usize,
    enable_backup: bool,
) -> Result<(), String> {
    save_multi_pane_snapshot(
        &session_path(),
        &backup_dir(),
        panes,
        split_tree,
        active_pane_id,
        enable_backup,
    )
}

pub fn load_session(path: &Path) -> Option<SessionFile> {
    let data = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&data).ok()
}

/// Resolve backed-up text for a tab (prefers per-tab `.bak` file, falls back to legacy inline text).
pub fn read_tab_backup(tab: &SessionTab, bak_dir: &Path) -> Option<String> {
    if let Some(ref fname) = tab.backup_file {
        let p = bak_dir.join(fname);
        if let Ok(s) = std::fs::read_to_string(&p) {
            return Some(s);
        }
    }
    tab.backup_text.clone()
}

pub fn save_manual_session(path: &Path, session: &SessionFile) -> Result<(), String> {
    let json = serde_json::to_string_pretty(session).map_err(|e| e.to_string())?;
    atomic_write_bytes(path, json.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::syntax::SyntaxEngine;

    #[test]
    fn test_crash_recovery_unsaved_and_modified_files() {
        let tmp_root = std::env::temp_dir().join(format!(
            "velopad_backup_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp_root);
        let bak_dir = tmp_root.join("backup");
        let manifest = tmp_root.join("session.json");
        let disk_file = tmp_root.join("notes.txt");
        std::fs::create_dir_all(&tmp_root).unwrap();
        std::fs::write(&disk_file, "original on disk").unwrap();

        let syntax = SyntaxEngine::new();

        // Tab 1: Completely unsaved buffer ("new 1")
        let mut d1 = Document::new_untitled(10, 1);
        d1.text = "저장 안 한 메모 내용\n갑자기 종료되어도 남아야 함".to_string();
        d1.cursor_char = 5;
        d1.bookmarks.insert(1);
        d1.update_dirty();

        // Tab 2: Disk-backed file with unsaved edits
        let mut d2 = Document::from_file(11, &disk_file, &syntax).unwrap();
        d2.text = "original on disk\n+ unsaved edit before kill -9".to_string();
        d2.update_dirty();
        assert!(d2.is_dirty);

        // Snapshot atomically (simulating background auto-backup right before kill -9)
        save_snapshot(&manifest, &bak_dir, &[d1, d2], &[], 1, 0, false, true).unwrap();

        // Simulate fresh relaunch after kill -9
        let recovered = load_session(&manifest).unwrap();
        assert_eq!(recovered.tabs.len(), 2);
        assert_eq!(recovered.active_primary, 1);

        let r1_text = read_tab_backup(&recovered.tabs[0], &bak_dir).unwrap();
        assert_eq!(r1_text, "저장 안 한 메모 내용\n갑자기 종료되어도 남아야 함");
        assert_eq!(recovered.tabs[0].cursor_char, 5);
        assert_eq!(recovered.tabs[0].bookmarks, vec![1]);

        let r2_text = read_tab_backup(&recovered.tabs[1], &bak_dir).unwrap();
        assert_eq!(r2_text, "original on disk\n+ unsaved edit before kill -9");
        // Disk file itself remained untouched until user explicitly saves!
        assert_eq!(std::fs::read_to_string(&disk_file).unwrap(), "original on disk");

        // Now simulate closing Tab 1 -> orphan tab_10.bak must be cleaned up
        let d2_clean = Document::from_file(11, &disk_file, &syntax).unwrap();
        save_snapshot(&manifest, &bak_dir, &[d2_clean], &[], 0, 0, false, true).unwrap();
        assert!(!bak_dir.join("tab_10.bak").exists());
        assert!(!bak_dir.join("tab_11.bak").exists());

        let _ = std::fs::remove_dir_all(&tmp_root);
    }
}
