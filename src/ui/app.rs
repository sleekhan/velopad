use crate::core::document::{CaseTransform, ColumnInsertSpec, Document, SortKind};
use crate::core::encoding::{EolMode, FileEncoding};
use crate::core::macro_engine::{run_macro_actions, MacroAction, MacroEngine};
use crate::core::search::{
    collect_hits_in_text, find_all_ranges, find_in_files_streaming, find_next,
    replace_all_in_text, replace_in_files_streaming, SearchHit, SearchJobUpdate, SearchQuery,
};
use crate::core::split_layout::{SplitDir, SplitNode, SplitPreset};
use crate::core::tools::{
    ascii_to_hex, base64_decode, base64_encode, execute_shell_command, expand_run_variables,
    hex_to_ascii, json_minify, json_pretty, md5_hex, parse_function_list, sha256_hex, url_decode,
    url_encode, xml_minify, xml_pretty,
};
use crate::core::updater::{
    check_latest_release_sync, download_and_prepare_install, is_newer_version, ReleaseInfo,
    UpdateEvent, UpdateState, CURRENT_VERSION,
};
use crate::i18n::{tr, Tr, UiLang};
use crate::platform::macos_bridge;
use crate::storage::backup::{
    backup_dir, load_session, read_tab_backup, save_default_multi_pane_snapshot,
    save_manual_session, SessionFile, SessionTab,
};
use crate::storage::config::{
    load_settings, macros_path, push_recent, save_settings, session_path, AppSettings,
};
use crate::storage::shortcuts::{load_shortcuts, ShortcutAction, ShortcutCategory, ShortcutMap};
use crate::theme::npp_theme::{builtin_themes, load_all_themes, save_theme_xml, NppTheme};
use crate::theme::syntax::SyntaxEngine;
use crate::ui::fonts::configure_fonts;
use crate::ui::icons::{paint_icon, toolbar_icon_btn, IconKind};
use crate::ui::normalize_display_text;
use crate::ui::panels as ui_panels;
use crate::ui::preferences::PreferencesCategory;
use crate::ui::preview::{export_markdown_mermaid_html, render_markdown_mermaid_pane};
use crate::ui::text_layout::layout_hangul;
use crate::ui::wysiwyg::{render_wysiwyg_editor, WysiwygState};
use std::sync::mpsc::{self, Receiver};
use chrono::Local;
use egui::text::{CCursor, CCursorRange};
use egui::{pos2, vec2, Align2, Color32, FontId, Key, Modifiers, Rect, RichText, ScrollArea, Sense, Stroke, TextEdit, Vec2};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindDialogTab {
    Find,
    Replace,
    FindInFiles,
    Mark,
}

#[derive(Debug, Clone)]
pub struct EditorPane {
    pub id: usize,
    pub docs: Vec<Document>,
    pub active: usize,
}

pub struct VeloPadApp {
    pub settings: AppSettings,
    pub themes: Vec<NppTheme>,
    pub active_theme_idx: usize,
    pub cached_syn_theme: syntect::highlighting::Theme,
    pub syntax: SyntaxEngine,
    pub next_doc_id: u64,
    pub next_untitled_num: usize,
    pub next_clone_group: u64,

    // Multi-pane recursive split view (Left/Right, Top/Bottom, Grid, 3+ panes)
    pub panes: Vec<EditorPane>,
    pub active_pane_id: usize,
    pub next_pane_id: usize,
    pub split_tree: SplitNode,
    pub shared_scroll_y: f32,

    // Search & Find
    pub search_query: SearchQuery,
    pub show_find_dialog: bool,
    pub find_tab: FindDialogTab,
    pub show_incremental_search: bool,
    pub search_results: Vec<SearchHit>,
    pub show_search_results: bool,
    pub bottom_dock_is_search: bool,
    pub search_status: String,
    pub egui_ctx: egui::Context,
    pub search_rx: Option<std::sync::mpsc::Receiver<SearchJobUpdate>>,
    pub search_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub search_in_progress: bool,
    pub search_job_label: String,

    // Dialogs
    pub show_style_configurator: bool,
    pub show_goto_dialog: bool,
    pub goto_input: String,
    pub goto_by_offset: bool,
    pub show_column_editor: bool,
    pub column_spec: ColumnInsertSpec,
    pub show_run_dialog: bool,
    pub run_command_input: String,
    pub run_output: String,
    pub show_run_console: bool,
    pub show_macro_dialog: bool,
    pub macro_run_times: usize,
    pub macro_run_until_eof: bool,
    pub macro_save_name: String,
    pub show_compare_window: bool,
    pub compare_left_idx: usize,
    pub compare_right_idx: usize,
    pub compare_against_disk: bool,
    pub show_hex_viewer: bool,
    pub show_summary_dialog: bool,
    pub preferences_category: Option<PreferencesCategory>,
    pub show_about_dialog: bool,
    pub show_markdown_preview: bool,
    pub show_wysiwyg: bool,
    pub wysiwyg: WysiwygState,
    pub preview_zoom: f32,
    pub preview_split_ratio: f32,
    pub left_panel_width: f32,
    pub right_panel_width: f32,
    pub bottom_panel_height: f32,
    pub distraction_free: bool,
    pub always_on_top: bool,

    // Panels state
    pub workspace_filter: String,
    pub function_filter: String,
    pub clipboard_history: Vec<String>,
    pub autocomplete_items: Vec<String>,
    pub show_autocomplete: bool,

    // Macro & Shortcuts engines
    pub macro_engine: MacroEngine,
    pub shortcuts: ShortcutMap,
    pub show_shortcut_mapper: bool,
    pub capturing_shortcut: Option<ShortcutAction>,
    pub shortcut_category_filter: Option<ShortcutCategory>,
    pub shortcut_filter: String,
    pub shortcut_conflict_msg: String,

    // Status & crash-safe auto-backup timers
    pub status_message: String,
    pub last_file_poll: Instant,
    pub last_backup_save: Instant,
    pub backup_dirty: bool,
    pub last_edit_at: Option<Instant>,
    pub last_state_fingerprint: u64,
    pub was_focused: bool,

    // Unsaved-changes close/quit confirmation flow
    pub close_queue: Vec<u64>,
    pub close_prompt_doc: Option<u64>,
    pub quit_after_close: bool,
    pub allow_quit: bool,
    pub request_quit_now: bool,
    // External file modification / deletion prompt: (doc id, deleted?)
    pub external_prompt: Option<(u64, bool)>,
    // Tab drag-reorder state: (pane_id, dragged index)
    pub tab_drag: Option<(usize, usize)>,
    /// Request keyboard focus for the active editor on the next frame.
    pub pending_editor_focus: bool,
    /// Timestamp of the last IME Commit that inserted a space (guards against
    /// macOS Korean IME emitting both Ime::Commit(" ") and Event::Text(" ")).
    pub last_ime_space_commit: Option<Instant>,
    // GitHub Releases auto-updater state
    pub show_update_dialog: bool,
    pub update_state: UpdateState,
    pub update_rx: Option<Receiver<UpdateEvent>>,
}

impl VeloPadApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial_paths: Vec<PathBuf>) -> Self {
        macos_bridge::register_egui_context(cc.egui_ctx.clone());
        macos_bridge::attach_delegate_open_methods();

        let mut settings = load_settings();
        // Resume automatic checks once the installed version reaches the skipped release.
        if settings
            .skipped_update_version
            .as_deref()
            .is_some_and(|version| !is_newer_version(CURRENT_VERSION, version))
        {
            settings.skipped_update_version = None;
            save_settings(&settings);
        }
        if settings.ui_lang.is_none() {
            settings.ui_lang = Some(UiLang::detect_default());
        }
        configure_fonts(&cc.egui_ctx, Some(&settings.font_family));
        let initial_status = tr(settings.ui_lang.unwrap_or(UiLang::Ko)).status_ready.to_string();
        let themes = load_all_themes();
        let active_theme_idx = themes
            .iter()
            .position(|t| t.name == settings.theme_name)
            .unwrap_or(0);
        let cached_syn_theme = themes[active_theme_idx].to_syntect_theme();

        let syntax = SyntaxEngine::new();
        let mut macro_engine = MacroEngine::default();
        macro_engine.load_from_file(&macros_path());
        let shortcuts = load_shortcuts();

        let mut app = Self {
            settings,
            themes,
            active_theme_idx,
            cached_syn_theme,
            syntax,
            next_doc_id: 1,
            next_untitled_num: 1,
            next_clone_group: 1,
            panes: vec![EditorPane {
                id: 0,
                docs: Vec::new(),
                active: 0,
            }],
            active_pane_id: 0,
            next_pane_id: 1,
            split_tree: SplitNode::Leaf(0),
            shared_scroll_y: 0.0,
            search_query: SearchQuery::default(),
            show_find_dialog: false,
            find_tab: FindDialogTab::Find,
            show_incremental_search: false,
            search_results: Vec::new(),
            show_search_results: false,
            bottom_dock_is_search: true,
            search_status: String::new(),
            egui_ctx: cc.egui_ctx.clone(),
            search_rx: None,
            search_cancel: None,
            search_in_progress: false,
            search_job_label: String::new(),
            show_style_configurator: false,
            show_goto_dialog: false,
            goto_input: String::new(),
            goto_by_offset: false,
            show_column_editor: false,
            column_spec: ColumnInsertSpec::default(),
            show_run_dialog: false,
            run_command_input: String::new(),
            run_output: String::new(),
            show_run_console: false,
            show_macro_dialog: false,
            macro_run_times: 1,
            macro_run_until_eof: false,
            macro_save_name: String::new(),
            show_compare_window: false,
            compare_left_idx: 0,
            compare_right_idx: 0,
            compare_against_disk: true,
            show_hex_viewer: false,
            show_summary_dialog: false,
            preferences_category: None,
            show_about_dialog: false,
            show_markdown_preview: false,
            show_wysiwyg: false,
            wysiwyg: WysiwygState::default(),
            preview_zoom: 1.0,
            preview_split_ratio: 0.5,
            left_panel_width: 235.0,
            right_panel_width: 240.0,
            bottom_panel_height: 185.0,
            distraction_free: false,
            always_on_top: false,
            workspace_filter: String::new(),
            function_filter: String::new(),
            clipboard_history: Vec::new(),
            autocomplete_items: Vec::new(),
            show_autocomplete: false,
            macro_engine,
            shortcuts,
            show_shortcut_mapper: false,
            capturing_shortcut: None,
            shortcut_category_filter: None,
            shortcut_filter: String::new(),
            shortcut_conflict_msg: String::new(),
            status_message: initial_status,
            last_file_poll: Instant::now(),
            last_backup_save: Instant::now(),
            backup_dirty: false,
            last_edit_at: None,
            last_state_fingerprint: 0,
            was_focused: true,
            close_queue: Vec::new(),
            close_prompt_doc: None,
            quit_after_close: false,
            allow_quit: false,
            request_quit_now: false,
            external_prompt: None,
            tab_drag: None,
            pending_editor_focus: false,
            last_ime_space_commit: None,
            show_update_dialog: false,
            update_state: UpdateState::Idle,
            update_rx: None,
        };

        if app.settings.restore_session {
            if let Some(session) = load_session(&session_path()) {
                app.apply_session(session);
            }
        }

        for p in initial_paths {
            app.open_path_or_folder(&p);
        }
        for p in macos_bridge::drain_pending_open_paths() {
            app.open_path_or_folder(&p);
        }

        if app.panes.iter().all(|p| p.docs.is_empty()) {
            app.new_tab();
        }

        app.last_state_fingerprint = app.compute_state_fingerprint();
        app.apply_theme(&cc.egui_ctx);
        app.start_update_check(true);
        app
    }

    pub fn start_update_check(&mut self, silent: bool) {
        if silent
            && (!self.settings.auto_check_updates || self.settings.skipped_update_version.is_some())
        {
            return;
        }
        if matches!(
            self.update_state,
            UpdateState::Checking | UpdateState::Installing { .. }
        ) {
            if !silent {
                self.show_update_dialog = true;
            }
            return;
        }
        self.update_state = UpdateState::Checking;
        if !silent {
            self.show_update_dialog = true;
        }
        let (tx, rx) = mpsc::channel();
        self.update_rx = Some(rx);
        let proxy = self.settings.proxy.clone();
        std::thread::spawn(move || {
            let result = check_latest_release_sync(silent, &proxy);
            let _ = tx.send(UpdateEvent::CheckDone { silent, result });
        });
    }

    pub fn start_update_install(&mut self, info: ReleaseInfo) {
        self.update_state = UpdateState::Installing {
            info: info.clone(),
            stage: "Preparing download...".to_string(),
        };
        let (tx, rx) = mpsc::channel();
        self.update_rx = Some(rx);
        let proxy = self.settings.proxy.clone();
        std::thread::spawn(move || {
            download_and_prepare_install(&info, &proxy, &tx);
        });
    }

    pub fn poll_update_events(&mut self, ctx: &egui::Context) {
        let mut received = Vec::new();
        let mut finished = false;
        let mut disconnected = false;
        if let Some(ref rx) = self.update_rx {
            loop {
                match rx.try_recv() {
                    Ok(ev) => received.push(ev),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        finished = true;
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        for ev in received {
            match ev {
                UpdateEvent::CheckDone { silent, result } => {
                    finished = true;
                    match result {
                        Ok(Some(info)) => {
                            self.update_state = UpdateState::Available(info);
                            self.show_update_dialog = true;
                        }
                        Ok(None) => {
                            self.update_state = UpdateState::UpToDate;
                        }
                        Err(err) => {
                            if silent && !self.show_update_dialog {
                                self.update_state = UpdateState::Idle;
                            } else {
                                self.update_state = UpdateState::Error(err);
                            }
                        }
                    }
                }
                UpdateEvent::InstallStage(stage) => {
                    if let UpdateState::Installing { info, .. } = &self.update_state {
                        self.update_state = UpdateState::Installing {
                            info: info.clone(),
                            stage,
                        };
                    }
                }
                UpdateEvent::InstallReadyRelaunch {
                    script_path,
                    target_app: _,
                } => {
                    finished = true;
                    // Flush all crash-safe backups & settings before swapping the .app bundle
                    self.flush_backup_now();
                    save_settings(&self.settings);
                    let _ = std::process::Command::new("/bin/sh")
                        .arg(&script_path)
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .spawn();
                    self.allow_quit = true;
                    self.request_quit_now = true;
                }
                UpdateEvent::InstallOpenedDmg(path) => {
                    finished = true;
                    self.update_state = UpdateState::OpenedDmg(path);
                }
                UpdateEvent::InstallError(err) => {
                    finished = true;
                    self.update_state = UpdateState::Error(err);
                }
            }
            ctx.request_repaint();
        }
        if finished {
            if disconnected
                && matches!(
                    self.update_state,
                    UpdateState::Checking | UpdateState::Installing { .. }
                )
            {
                if self.show_update_dialog {
                    self.update_state =
                        UpdateState::Error("Update check was interrupted.".to_string());
                } else {
                    self.update_state = UpdateState::Idle;
                }
                ctx.request_repaint();
            }
            self.update_rx = None;
        } else if self.update_rx.is_some() {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }

    pub fn compute_state_fingerprint(&self) -> u64 {
        let mut h: u64 = 14695981039346656037;
        let mut mix = |v: u64| {
            h ^= v;
            h = h.wrapping_mul(1099511628211);
        };
        mix(self.panes.len() as u64);
        mix(self.active_pane_id as u64);
        for p in &self.panes {
            mix(p.id as u64);
            mix(p.docs.len() as u64);
            mix(p.active as u64);
        }
        for d in self.all_docs() {
            mix(d.id);
            mix(d.edit_revision);
            mix(d.text.len() as u64);
            mix(d.large_window_text.len() as u64);
            mix(d.large_window_dirty as u64);
            mix(d.cursor_char as u64);
            mix(d.bookmarks.len() as u64);
            mix(d.is_dirty as u64);
            mix(d.pinned as u64);
            mix(d.read_only as u64);
        }
        h
    }

    pub fn flush_backup_now(&mut self) {
        if !(self.settings.restore_session || self.settings.auto_backup) {
            return;
        }
        let pane_slices: Vec<(usize, &[Document], usize)> = self
            .panes
            .iter()
            .map(|p| (p.id, p.docs.as_slice(), p.active))
            .collect();
        if save_default_multi_pane_snapshot(
            &pane_slices,
            &self.split_tree,
            self.active_pane_id,
            self.settings.auto_backup,
        )
        .is_ok()
        {
            self.backup_dirty = false;
            self.last_edit_at = None;
            self.last_backup_save = Instant::now();
            self.last_state_fingerprint = self.compute_state_fingerprint();
        }
    }

    pub fn active_theme(&self) -> &NppTheme {
        &self.themes[self.active_theme_idx.min(self.themes.len().saturating_sub(1))]
    }

    pub fn ui_lang(&self) -> UiLang {
        self.settings.ui_lang.unwrap_or_else(UiLang::detect_default)
    }

    pub fn t(&self) -> Tr {
        tr(self.ui_lang())
    }

    /// Translate a secondary English UI phrase into the active UI language.
    pub fn tx(&self, en: &'static str) -> &'static str {
        crate::i18n::tx(self.ui_lang(), en)
    }

    pub fn set_ui_lang(&mut self, lang: UiLang) {
        self.settings.ui_lang = Some(lang);
        save_settings(&self.settings);
        self.status_message = format!("{} — {}", tr(lang).status_ready, lang.label());
    }

    pub fn select_theme_by_name(&mut self, name: &str, ctx: &egui::Context) {
        if let Some(idx) = self.themes.iter().position(|t| t.name == name) {
            self.active_theme_idx = idx;
            self.settings.theme_name = name.to_string();
            self.cached_syn_theme = self.themes[idx].to_syntect_theme();
            self.apply_theme(ctx);
            save_settings(&self.settings);
            self.status_message = format!("Theme: {}", name);
        }
    }

    pub fn update_active_theme(&mut self, updated: NppTheme, ctx: &egui::Context) {
        let idx = self.active_theme_idx.min(self.themes.len().saturating_sub(1));
        self.themes[idx] = updated;
        self.cached_syn_theme = self.themes[idx].to_syntect_theme();
        self.apply_theme(ctx);
    }

    pub fn install_or_replace_theme(&mut self, theme: NppTheme, ctx: &egui::Context) {
        let name = theme.name.clone();
        if let Some(idx) = self.themes.iter().position(|t| t.name == name) {
            self.themes[idx] = theme;
            self.active_theme_idx = idx;
        } else {
            self.themes.push(theme);
            self.active_theme_idx = self.themes.len() - 1;
        }
        self.settings.theme_name = name;
        self.cached_syn_theme = self.themes[self.active_theme_idx].to_syntect_theme();
        self.apply_theme(ctx);
        save_settings(&self.settings);
    }

    pub fn reset_active_theme_to_builtin(&mut self, ctx: &egui::Context) {
        let cur_name = self.active_theme().name.clone();
        if let Some(orig) = builtin_themes().into_iter().find(|t| t.name == cur_name) {
            self.update_active_theme(orig, ctx);
            self.status_message = format!("Reset '{}' to defaults.", cur_name);
        }
    }

    pub fn apply_theme(&self, ctx: &egui::Context) {
        let t = self.active_theme();
        let mut visuals = if t.is_dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        visuals.panel_fill = t.chrome_bg.to_color32();
        visuals.window_fill = t.chrome_bg.to_color32();
        visuals.extreme_bg_color = t.editor_bg.to_color32();
        visuals.faint_bg_color = t.toolbar_bg.to_color32();
        visuals.selection.bg_fill = t.selection_bg.to_color32();
        visuals.selection.stroke = Stroke::new(1.0_f32, t.tab_accent.to_color32());
        visuals.text_cursor.stroke = Stroke::new(1.8_f32, t.caret_fg.to_color32());
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, t.border_color.to_color32());
        visuals.window_stroke = Stroke::new(1.0_f32, t.border_color.to_color32());
        visuals.window_rounding = egui::Rounding::same(10.0);
        visuals.menu_rounding = egui::Rounding::same(6.0);
        visuals.window_shadow = egui::epaint::Shadow {
            offset: egui::vec2(0.0, 8.0),
            blur: 24.0,
            spread: 0.0,
            color: Color32::from_black_alpha(if t.is_dark { 150 } else { 60 }),
        };
        // Make buttons clearly look like buttons: filled, outlined, rounded, accent on hover.
        let chrome = t.chrome_bg.to_color32();
        let fg = t.editor_fg.to_color32();
        let mix = |a: Color32, b: Color32, f: f32| {
            let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f).round() as u8;
            Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
        };
        let accent = t.tab_accent.to_color32();
        let btn_r = egui::Rounding::same(6.0);
        visuals.widgets.inactive.weak_bg_fill = mix(chrome, fg, 0.10);
        visuals.widgets.inactive.bg_fill = mix(chrome, fg, 0.10);
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, mix(chrome, fg, 0.28));
        visuals.widgets.inactive.rounding = btn_r;
        visuals.widgets.hovered.weak_bg_fill = mix(chrome, accent, 0.30);
        visuals.widgets.hovered.bg_fill = mix(chrome, accent, 0.30);
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.2_f32, accent);
        visuals.widgets.hovered.rounding = btn_r;
        visuals.widgets.active.weak_bg_fill = mix(chrome, accent, 0.50);
        visuals.widgets.active.bg_fill = mix(chrome, accent, 0.50);
        visuals.widgets.active.bg_stroke = Stroke::new(1.2_f32, accent);
        visuals.widgets.active.rounding = btn_r;
        ctx.style_mut(|s| {
            s.spacing.button_padding = egui::vec2(12.0, 5.0);
            s.spacing.item_spacing = egui::vec2(8.0, 7.0);
            s.spacing.window_margin = egui::Margin::same(14.0);
            s.spacing.scroll.floating = false;
            s.interaction.resize_grab_radius_side = 4.0;
        });
        ctx.set_visuals(visuals);
    }

    pub fn is_split(&self) -> bool {
        self.panes.len() > 1
    }

    pub fn pane_index(&self, pane_id: usize) -> Option<usize> {
        self.panes.iter().position(|p| p.id == pane_id)
    }

    pub fn pane_by_id(&self, pane_id: usize) -> Option<&EditorPane> {
        self.panes.iter().find(|p| p.id == pane_id)
    }

    pub fn pane_by_id_mut(&mut self, pane_id: usize) -> Option<&mut EditorPane> {
        self.panes.iter_mut().find(|p| p.id == pane_id)
    }

    pub fn active_pane_index(&self) -> usize {
        self.pane_index(self.active_pane_id).unwrap_or(0)
    }

    pub fn all_docs(&self) -> impl Iterator<Item = &Document> {
        self.panes.iter().flat_map(|p| p.docs.iter())
    }

    pub fn all_docs_mut(&mut self) -> impl Iterator<Item = &mut Document> {
        self.panes.iter_mut().flat_map(|p| p.docs.iter_mut())
    }

    pub fn active_doc(&self) -> &Document {
        let pi = self.active_pane_index();
        let pane = &self.panes[pi];
        let i = pane.active.min(pane.docs.len().saturating_sub(1));
        &pane.docs[i]
    }

    pub fn active_doc_mut(&mut self) -> &mut Document {
        let pi = self.active_pane_index();
        let pane = &mut self.panes[pi];
        let i = pane.active.min(pane.docs.len().saturating_sub(1));
        &mut pane.docs[i]
    }

    pub fn new_tab(&mut self) {
        let id = self.next_doc_id;
        self.next_doc_id += 1;
        let num = self.next_untitled_num;
        self.next_untitled_num += 1;
        let doc = Document::new_untitled(id, num);
        let pi = self.active_pane_index();
        self.panes[pi].docs.push(doc);
        self.panes[pi].active = self.panes[pi].docs.len() - 1;
        self.flush_backup_now();
    }

    pub fn open_path_or_folder(&mut self, path: &Path) {
        // Resolve symlinks / trailing-slash variants so Finder-supplied folder
        // paths are recognised reliably.
        let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if resolved.is_dir() {
            self.settings.workspace_root = Some(resolved.clone());
            self.settings.show_folder_panel = true;
            // A leftover filter from the previous folder would hide the new tree.
            self.workspace_filter.clear();
            save_settings(&self.settings);
            self.status_message = format!("Opened folder: {}", resolved.display());
            return;
        }
        let (actual_path, goto_ln) = parse_path_with_line(&resolved);
        if actual_path.exists() {
            self.open_file_path(&actual_path);
            if let Some(ln) = goto_ln {
                self.active_doc_mut().goto_line(ln);
            }
        }
    }

    pub fn open_file_path(&mut self, path: &Path) {
        let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        for pane in &mut self.panes {
            if let Some(idx) = pane
                .docs
                .iter()
                .position(|d| d.path.as_deref() == Some(canon.as_path()))
            {
                pane.active = idx;
                self.active_pane_id = pane.id;
                return;
            }
        }

        let id = self.next_doc_id;
        self.next_doc_id += 1;
        match Document::from_file(id, &canon, &self.syntax) {
            Ok(doc) => {
                let pi = self.active_pane_index();
                let pane = &mut self.panes[pi];
                if pane.docs.len() == 1
                    && pane.docs[0].path.is_none()
                    && !pane.docs[0].is_dirty
                    && pane.docs[0].text.is_empty()
                {
                    pane.docs[0] = doc;
                    pane.active = 0;
                } else {
                    pane.docs.push(doc);
                    pane.active = pane.docs.len() - 1;
                }
                push_recent(&mut self.settings, &canon);
                save_settings(&self.settings);
                self.flush_backup_now();
                self.status_message = format!("Opened {}", canon.display());
            }
            Err(e) => self.status_message = e,
        }
    }

    pub fn open_file_dialog(&mut self) {
        if let Some(files) = rfd::FileDialog::new().pick_files() {
            for f in files {
                self.open_file_path(&f);
            }
        }
    }

    pub fn open_folder_dialog(&mut self) {
        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            self.settings.workspace_root = Some(dir.clone());
            self.settings.show_folder_panel = true;
            save_settings(&self.settings);
            self.status_message = format!("Workspace: {}", dir.display());
        }
    }

    pub fn save_active(&mut self, save_as: bool, copy_only: bool) {
        let existing_path = self.active_doc().path.clone();
        let default_name = self.active_doc().title.clone();
        let target = if save_as || copy_only || existing_path.is_none() {
            rfd::FileDialog::new()
                .set_file_name(&default_name)
                .save_file()
        } else {
            existing_path
        };

        if let Some(p) = target {
            let res = {
                let pi = self.active_pane_index();
                let i = self.panes[pi].active.min(self.panes[pi].docs.len().saturating_sub(1));
                self.panes[pi].docs[i].save_to_path(&p, !copy_only, &self.syntax)
            };
            match res {
                Ok(()) => {
                    if !copy_only {
                        push_recent(&mut self.settings, &p);
                        save_settings(&self.settings);
                        self.flush_backup_now();
                    }
                    self.status_message = format!("Saved {}", p.display());
                }
                Err(e) => self.status_message = e,
            }
        }
    }

    pub fn save_all(&mut self) {
        let mut count = 0usize;
        let syntax = &self.syntax;
        for pane in &mut self.panes {
            for doc in &mut pane.docs {
                if doc.is_dirty {
                    if let Some(p) = doc.path.clone() {
                        if doc.save_to_path(&p, true, syntax).is_ok() {
                            count += 1;
                        }
                    }
                }
            }
        }
        self.status_message = format!("Saved {} file(s).", count);
    }

    // ---- Close / Quit with unsaved-changes confirmation (Notepad++ "Save file?" prompt) ----

    pub fn find_doc_loc(&self, id: u64) -> Option<(usize, usize)> {
        for pane in &self.panes {
            if let Some(i) = pane.docs.iter().position(|d| d.id == id) {
                return Some((pane.id, i));
            }
        }
        None
    }

    pub fn doc_by_id(&self, id: u64) -> Option<&Document> {
        self.all_docs().find(|d| d.id == id)
    }

    pub fn focus_doc(&mut self, pane_id: usize, idx: usize) {
        if let Some(pane) = self.pane_by_id_mut(pane_id) {
            if !pane.docs.is_empty() {
                pane.active = idx.min(pane.docs.len() - 1);
            }
            self.active_pane_id = pane_id;
        }
    }

    /// Request closing a single tab (prompts if it has unsaved changes).
    pub fn close_tab(&mut self, pane_id: usize, idx: usize) {
        let Some(pane) = self.pane_by_id(pane_id) else {
            return;
        };
        if let Some(d) = pane.docs.get(idx) {
            if d.pinned {
                self.status_message = self.tx("Pinned tabs must be unpinned before closing.").to_string();
                return;
            }
            let id = d.id;
            self.request_close(vec![id], false);
        }
    }

    /// Close all tabs (optionally keeping the active one / only unchanged ones).
    pub fn close_all(&mut self, keep_active: bool, unchanged_only: bool) {
        let active_id = self.active_doc().id;
        let ids: Vec<u64> = self
            .all_docs()
            .filter(|d| !d.pinned && !(keep_active && d.id == active_id) && !(unchanged_only && d.is_dirty))
            .map(|d| d.id)
            .collect();
        self.request_close(ids, false);
    }

    /// Close every tab to the left/right of `idx` in the given pane.
    pub fn close_tabs_side(&mut self, pane_id: usize, idx: usize, to_right: bool) {
        let Some(pane) = self.pane_by_id(pane_id) else {
            return;
        };
        let ids: Vec<u64> = pane
            .docs
            .iter()
            .enumerate()
            .filter(|(i, d)| !d.pinned && if to_right { *i > idx } else { *i < idx })
            .map(|(_, d)| d.id)
            .collect();
        self.request_close(ids, false);
    }

    pub fn dirty_doc_ids(&self) -> Vec<u64> {
        self.all_docs()
            .filter(|d| d.is_dirty)
            .map(|d| d.id)
            .collect()
    }

    /// Quitting needs a prompt only when unsaved work would otherwise be lost
    /// (i.e. session snapshot + auto-backup are not both enabled).
    pub fn quit_needs_prompt(&self) -> bool {
        !(self.settings.restore_session && self.settings.auto_backup) && !self.dirty_doc_ids().is_empty()
    }

    pub fn request_close(&mut self, ids: Vec<u64>, quit: bool) {
        self.close_queue = ids;
        self.quit_after_close = quit;
        self.close_prompt_doc = None;
        self.process_close_queue();
    }

    /// Start the graceful application quit flow (Cmd+Q, File → Exit, window close button).
    pub fn begin_quit(&mut self) {
        if self.quit_needs_prompt() {
            let ids = self.dirty_doc_ids();
            self.request_close(ids, true);
        } else {
            self.allow_quit = true;
            self.request_quit_now = true;
        }
    }

    fn has_clone_twin(&self, id: u64) -> bool {
        let Some(g) = self.doc_by_id(id).and_then(|d| d.clone_group) else {
            return false;
        };
        self.all_docs()
            .any(|d| d.id != id && d.clone_group == Some(g))
    }

    pub fn process_close_queue(&mut self) {
        while let Some(&id) = self.close_queue.first() {
            let Some((pane_id, idx)) = self.find_doc_loc(id) else {
                self.close_queue.remove(0);
                continue;
            };
            let needs_prompt = {
                let d = &self.pane_by_id(pane_id).unwrap().docs[idx];
                d.is_dirty && !(d.path.is_none() && d.text.is_empty())
            } && (self.quit_after_close || !self.has_clone_twin(id));
            if needs_prompt {
                self.focus_doc(pane_id, idx);
                self.close_prompt_doc = Some(id);
                return;
            }
            self.close_queue.remove(0);
            if !self.quit_after_close {
                self.remove_tab(pane_id, idx);
            }
        }
        self.close_prompt_doc = None;
        if self.quit_after_close {
            self.quit_after_close = false;
            self.allow_quit = true;
            self.request_quit_now = true;
        }
    }

    /// 0 = Save, 1 = Don't Save, 2 = Cancel
    pub fn resolve_close_prompt(&mut self, choice: u8) {
        let Some(id) = self.close_prompt_doc else {
            return;
        };
        match choice {
            0 => {
                if let Some((pane_id, idx)) = self.find_doc_loc(id) {
                    self.focus_doc(pane_id, idx);
                    self.save_active(false, false);
                    let still_dirty = self.doc_by_id(id).map(|d| d.is_dirty).unwrap_or(false);
                    if still_dirty {
                        return;
                    }
                }
                self.close_prompt_doc = None;
                self.process_close_queue();
            }
            1 => {
                self.close_prompt_doc = None;
                if !self.close_queue.is_empty() {
                    self.close_queue.remove(0);
                }
                if let Some((pane_id, idx)) = self.find_doc_loc(id) {
                    if self.quit_after_close {
                        if let Some(p) = self.pane_by_id_mut(pane_id) {
                            p.docs[idx].is_dirty = false;
                        }
                    } else {
                        self.remove_tab(pane_id, idx);
                    }
                }
                self.process_close_queue();
            }
            _ => {
                self.close_queue.clear();
                self.close_prompt_doc = None;
                self.quit_after_close = false;
                macos_bridge::set_allow_terminate(false);
            }
        }
    }

    /// Unconditionally remove a tab (no prompt). Automatically collapses empty split panes.
    pub fn remove_tab(&mut self, pane_id: usize, idx: usize) {
        let Some(pi) = self.pane_index(pane_id) else {
            return;
        };
        if idx >= self.panes[pi].docs.len() {
            return;
        }
        self.panes[pi].docs.remove(idx);

        if self.panes[pi].docs.is_empty() {
            if self.panes.len() > 1 {
                let neighbor = self
                    .split_tree
                    .remove_pane(pane_id)
                    .unwrap_or_else(|| self.split_tree.first_leaf());
                self.panes.remove(pi);
                if self.active_pane_id == pane_id {
                    self.active_pane_id = neighbor;
                }
            } else {
                self.new_tab();
            }
        } else {
            if idx < self.panes[pi].active {
                self.panes[pi].active -= 1;
            }
            let len = self.panes[pi].docs.len();
            self.panes[pi].active = self.panes[pi].active.min(len - 1);
        }
        self.flush_backup_now();
    }

    /// Resolve external file modification/deletion prompt: 0 = Reload, 1 = Keep, 2 = Close Tab.
    pub fn resolve_external_prompt(&mut self, doc_id: u64, deleted: bool, choice: u8) {
        self.external_prompt = None;
        let Some((pane_id, idx)) = self.find_doc_loc(doc_id) else {
            return;
        };
        match choice {
            0 if !deleted => {
                let Some(pi) = self.pane_index(pane_id) else {
                    return;
                };
                let res = self.panes[pi].docs[idx].reload_from_disk(&self.syntax);
                match res {
                    Ok(()) => self.status_message = "Reloaded from disk.".to_string(),
                    Err(e) => self.status_message = e,
                }
            }
            2 if deleted => {
                self.remove_tab(pane_id, idx);
            }
            _ => {
                if let Some(p) = self.pane_by_id_mut(pane_id) {
                    let d = &mut p.docs[idx];
                    if deleted {
                        d.last_disk_mtime = None;
                        d.is_dirty = true;
                    } else if let Some(ref path) = d.path {
                        d.last_disk_mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
                    }
                }
            }
        }
    }

    // ---- Enhanced Multi-Pane Split View Operations ----

    fn clone_doc_linked(&mut self, pane_pos: usize, doc_idx: usize) -> Document {
        let gid = self.panes[pane_pos].docs[doc_idx]
            .clone_group
            .unwrap_or_else(|| {
                let g = self.next_clone_group;
                self.next_clone_group += 1;
                g
            });
        self.panes[pane_pos].docs[doc_idx].clone_group = Some(gid);
        let mut cloned = self.panes[pane_pos].docs[doc_idx].clone();
        cloned.id = self.next_doc_id;
        self.next_doc_id += 1;
        cloned
    }

    /// Split a specific pane (`pane_id`) along `dir` (Left/Right or Top/Bottom).
    pub fn split_pane(&mut self, pane_id: usize, dir: SplitDir, clone: bool) {
        let Some(pi) = self.pane_index(pane_id) else {
            return;
        };
        if self.panes[pi].docs.is_empty() {
            return;
        }
        let doc_idx = self.panes[pi].active.min(self.panes[pi].docs.len() - 1);
        let doc_for_new_pane = if !clone && self.panes[pi].docs.len() > 1 {
            let moved = self.panes[pi].docs.remove(doc_idx);
            let len = self.panes[pi].docs.len();
            self.panes[pi].active = self.panes[pi].active.min(len - 1);
            moved
        } else {
            self.clone_doc_linked(pi, doc_idx)
        };

        let new_id = self.next_pane_id;
        self.next_pane_id += 1;
        self.panes.push(EditorPane {
            id: new_id,
            docs: vec![doc_for_new_pane],
            active: 0,
        });
        self.split_tree.split_pane(pane_id, new_id, dir);
        self.active_pane_id = new_id;
        self.show_markdown_preview = false;
        self.flush_backup_now();
    }

    /// Split the currently focused pane along `dir`.
    pub fn split_active_pane(&mut self, dir: SplitDir, clone: bool) {
        self.split_pane(self.active_pane_id, dir, clone);
    }

    /// Close a split pane, safely merging any unique tabs into its surviving neighbor.
    pub fn close_pane(&mut self, pane_id: usize) {
        if self.panes.len() <= 1 {
            return;
        }
        let Some(pi) = self.pane_index(pane_id) else {
            return;
        };
        let Some(neighbor_id) = self.split_tree.remove_pane(pane_id) else {
            return;
        };
        let closing = self.panes.remove(pi);
        if let Some(ni) = self.pane_index(neighbor_id) {
            for doc in closing.docs {
                // Skip redundant synchronized clone if a twin is already open elsewhere
                let is_dup_clone = doc.clone_group.is_some()
                    && self
                        .panes
                        .iter()
                        .flat_map(|p| p.docs.iter())
                        .any(|other| other.clone_group == doc.clone_group);
                if !is_dup_clone {
                    self.panes[ni].docs.push(doc);
                }
            }
            if self.panes[ni].docs.is_empty() {
                let id = self.next_doc_id;
                self.next_doc_id += 1;
                let num = self.next_untitled_num;
                self.next_untitled_num += 1;
                self.panes[ni].docs.push(Document::new_untitled(id, num));
            }
            self.panes[ni].active = self.panes[ni]
                .active
                .min(self.panes[ni].docs.len() - 1);
            if self.active_pane_id == pane_id {
                self.active_pane_id = neighbor_id;
            }
        }
        self.flush_backup_now();
    }

    /// Apply a split layout preset (Single, 2-H, 2-V, 3-Col, 1+2, 2+1, 2x2 Grid) without losing tabs.
    pub fn apply_split_preset(&mut self, preset: SplitPreset) {
        let target_n = preset.pane_count();

        // Merge excess panes down to `target_n`
        while self.panes.len() > target_n {
            let last_id = self
                .split_tree
                .leaf_ids()
                .last()
                .copied()
                .unwrap_or(self.panes.last().unwrap().id);
            self.close_pane(last_id);
        }

        // Create additional panes if needed (populated with synchronized clones of the active doc)
        while self.panes.len() < target_n {
            let src_pi = self.active_pane_index();
            let src_di = self.panes[src_pi]
                .active
                .min(self.panes[src_pi].docs.len().saturating_sub(1));
            let cloned = self.clone_doc_linked(src_pi, src_di);
            let new_id = self.next_pane_id;
            self.next_pane_id += 1;
            self.panes.push(EditorPane {
                id: new_id,
                docs: vec![cloned],
                active: 0,
            });
        }

        let ordered_ids: Vec<usize> = self.panes.iter().map(|p| p.id).collect();
        self.split_tree = preset.build_tree(&ordered_ids);
        if !self.split_tree.contains(self.active_pane_id) {
            self.active_pane_id = self.split_tree.first_leaf();
        }
        if target_n > 1 {
            self.show_markdown_preview = false;
        }
        self.flush_backup_now();
    }

    /// Flip the active pane's parent split direction (Left/Right <-> Top/Bottom).
    pub fn flip_split_direction(&mut self) {
        if self.split_tree.flip_parent_dir(self.active_pane_id) {
            self.flush_backup_now();
        }
    }

    /// Reset all split divider ratios back to 50/50.
    pub fn reset_split_ratios(&mut self) {
        self.split_tree.reset_ratios();
        self.flush_backup_now();
    }

    /// Cycle keyboard focus to the next split pane.
    pub fn focus_next_pane(&mut self) {
        if self.panes.len() > 1 {
            self.active_pane_id = self.split_tree.next_pane(self.active_pane_id);
            self.pending_editor_focus = true;
        }
    }

    /// Move or clone the active tab to the next pane (creating a Left/Right split if currently single).
    pub fn move_to_other_view(&mut self, clone: bool) {
        if self.panes.len() <= 1 {
            self.split_active_pane(SplitDir::Horizontal, clone);
            return;
        }
        let src_id = self.active_pane_id;
        let dst_id = self.split_tree.next_pane(src_id);
        let Some(src_pi) = self.pane_index(src_id) else {
            return;
        };
        if self.panes[src_pi].docs.is_empty() {
            return;
        }
        let doc_idx = self.panes[src_pi]
            .active
            .min(self.panes[src_pi].docs.len() - 1);

        let moved_doc = if clone {
            self.clone_doc_linked(src_pi, doc_idx)
        } else {
            self.panes[src_pi].docs.remove(doc_idx)
        };

        if let Some(dst_pi) = self.pane_index(dst_id) {
            self.panes[dst_pi].docs.push(moved_doc);
            self.panes[dst_pi].active = self.panes[dst_pi].docs.len() - 1;
            self.active_pane_id = dst_id;
        }

        // Collapse source pane if moving its last tab left it empty
        if !clone {
            if let Some(pi) = self.pane_index(src_id) {
                if self.panes[pi].docs.is_empty() && self.panes.len() > 1 {
                    self.split_tree.remove_pane(src_id);
                    self.panes.remove(pi);
                } else if !self.panes[pi].docs.is_empty() {
                    let len = self.panes[pi].docs.len();
                    self.panes[pi].active = self.panes[pi].active.min(len - 1);
                }
            }
        }
        self.flush_backup_now();
    }

    pub fn sync_cloned_document(&mut self, source_id: u64, clone_group: Option<u64>, new_text: &str) {
        let Some(gid) = clone_group else {
            return;
        };
        for doc in self.all_docs_mut() {
            if doc.id != source_id && doc.clone_group == Some(gid) && doc.text != new_text {
                doc.text = new_text.to_string();
                doc.update_dirty();
            }
        }
    }

    // ---- Session Persistence & Crash Recovery ----

    pub fn build_session(&self) -> SessionFile {
        let mut tabs = Vec::new();
        let primary_id = self.panes.first().map(|p| p.id).unwrap_or(0);
        let mut pane_actives = Vec::with_capacity(self.panes.len());
        for pane in &self.panes {
            pane_actives.push((pane.id, pane.active));
            for d in &pane.docs {
                let backup = if self.settings.auto_backup && (d.path.is_none() || d.is_dirty) {
                    Some(d.text.clone())
                } else {
                    None
                };
                tabs.push(SessionTab {
                    doc_id: d.id,
                    title: d.title.clone(),
                    path: d.path.clone(),
                    backup_text: backup,
                    backup_file: None,
                    encoding: d.encoding,
                    eol: d.eol,
                    language: d.language.clone(),
                    cursor_char: d.cursor_char,
                    bookmarks: d.bookmarks.iter().copied().collect(),
                    pinned: d.pinned,
                    read_only: d.read_only,
                    in_secondary_view: pane.id != primary_id,
                    pane_id: pane.id,
                });
            }
        }
        let active_primary = self.panes.first().map(|p| p.active).unwrap_or(0);
        let active_secondary = self.panes.get(1).map(|p| p.active).unwrap_or(0);
        SessionFile {
            tabs,
            active_primary,
            active_secondary,
            split_view: self.panes.len() > 1,
            split_tree: Some(self.split_tree.clone()),
            pane_actives,
            active_pane_id: self.active_pane_id,
        }
    }

    pub fn apply_session(&mut self, session: SessionFile) {
        self.panes.clear();
        let bak_dir = backup_dir();
        let mut max_id = self.next_doc_id;
        let has_tree = session.split_tree.is_some();
        let mut pane_map: std::collections::BTreeMap<usize, Vec<Document>> =
            std::collections::BTreeMap::new();

        for tab in session.tabs {
            let id = if tab.doc_id > 0 {
                tab.doc_id
            } else {
                let nid = self.next_doc_id;
                self.next_doc_id += 1;
                nid
            };
            max_id = max_id.max(id + 1);

            let mut doc = if let Some(ref p) = tab.path {
                if p.exists() {
                    Document::from_file(id, p, &self.syntax)
                        .unwrap_or_else(|_| Document::new_untitled(id, self.next_untitled_num))
                } else {
                    let mut d = Document::new_untitled(id, self.next_untitled_num);
                    d.title = tab.title.clone();
                    d
                }
            } else {
                let num = self.next_untitled_num;
                self.next_untitled_num += 1;
                let mut d = Document::new_untitled(id, num);
                d.title = tab.title.clone();
                d
            };

            if let Some(backup) = read_tab_backup(&tab, &bak_dir) {
                doc.text = backup;
                doc.update_dirty();
            }
            doc.encoding = tab.encoding;
            doc.eol = tab.eol;
            doc.language = tab.language;
            doc.cursor_char = tab.cursor_char.min(doc.text.chars().count());
            doc.bookmarks = tab.bookmarks.into_iter().collect();
            doc.pinned = tab.pinned;
            doc.read_only = tab.read_only;

            let target_pane = if has_tree {
                tab.pane_id
            } else if tab.in_secondary_view {
                1
            } else {
                0
            };
            pane_map.entry(target_pane).or_default().push(doc);
        }

        self.next_doc_id = self.next_doc_id.max(max_id);

        if let Some(mut tree) = session.split_tree {
            // Prune any leaves that ended up with zero documents
            let leaves = tree.leaf_ids();
            for lid in leaves {
                let has_docs = pane_map.get(&lid).map(|v| !v.is_empty()).unwrap_or(false);
                if !has_docs && tree.leaf_count() > 1 {
                    tree.remove_pane(lid);
                }
            }
            let valid_leaves = tree.leaf_ids();
            let mut max_pid = 0usize;
            for lid in &valid_leaves {
                max_pid = max_pid.max(*lid);
                let docs = pane_map.remove(lid).unwrap_or_default();
                let saved_act = session
                    .pane_actives
                    .iter()
                    .find(|(pid, _)| pid == lid)
                    .map(|(_, a)| *a)
                    .unwrap_or(0);
                let active = saved_act.min(docs.len().saturating_sub(1));
                self.panes.push(EditorPane {
                    id: *lid,
                    docs,
                    active,
                });
            }
            // Append any orphan tabs into pane 0
            if let Some(first) = self.panes.first_mut() {
                for (_, mut extra) in pane_map {
                    first.docs.append(&mut extra);
                }
            }
            self.split_tree = tree;
            self.next_pane_id = max_pid + 1;
            self.active_pane_id = if self.split_tree.contains(session.active_pane_id) {
                session.active_pane_id
            } else {
                self.split_tree.first_leaf()
            };
        } else {
            // Legacy 2-pane session migration
            let pri = pane_map.remove(&0).unwrap_or_default();
            let sec = pane_map.remove(&1).unwrap_or_default();
            let act_p = session.active_primary.min(pri.len().saturating_sub(1));
            self.panes.push(EditorPane {
                id: 0,
                docs: pri,
                active: act_p,
            });
            if session.split_view && !sec.is_empty() {
                let act_s = session.active_secondary.min(sec.len().saturating_sub(1));
                self.panes.push(EditorPane {
                    id: 1,
                    docs: sec,
                    active: act_s,
                });
                self.split_tree = SplitPreset::TwoHorizontal.build_tree(&[0, 1]);
                self.next_pane_id = 2;
            } else {
                if !sec.is_empty() {
                    self.panes[0].docs.extend(sec);
                }
                self.split_tree = SplitNode::Leaf(0);
                self.next_pane_id = 1;
            }
            self.active_pane_id = 0;
        }

        if self.panes.is_empty() {
            self.panes.push(EditorPane {
                id: 0,
                docs: Vec::new(),
                active: 0,
            });
            self.split_tree = SplitNode::Leaf(0);
            self.active_pane_id = 0;
            self.next_pane_id = 1;
        }
    }

    // ---- Clipboard ----

    pub fn copy_to_clipboard(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if let Ok(mut cb) = arboard::Clipboard::new() {
            let _ = cb.set_text(text.to_string());
        }
        self.clipboard_history.retain(|s| s != text);
        self.clipboard_history.insert(0, text.to_string());
        self.clipboard_history.truncate(30);
    }

    pub fn paste_from_clipboard(&mut self) {
        if let Ok(mut cb) = arboard::Clipboard::new() {
            if let Ok(text) = cb.get_text() {
                self.active_doc_mut().replace_selection_or_insert(&text);
            }
        }
    }

    // ---- Search / Replace / Mark Actions ----

    pub fn open_find_dialog(&mut self, tab: FindDialogTab) {
        if let Some(sel) = self.active_doc().selected_text() {
            if !sel.contains('\n') && !sel.is_empty() {
                self.search_query.find_text = sel;
            }
        } else {
            let word = self.active_doc().current_word();
            if !word.is_empty() && self.search_query.find_text.is_empty() {
                self.search_query.find_text = word;
            }
        }
        if tab == FindDialogTab::FindInFiles && self.search_query.directory.is_empty() {
            if let Some(dir) = self
                .active_doc()
                .path
                .as_ref()
                .and_then(|p| p.parent())
                .or(self.settings.workspace_root.as_deref())
            {
                self.search_query.directory = dir.display().to_string();
            }
        }
        self.find_tab = tab;
        self.show_find_dialog = true;
    }

    pub fn action_find_next(&mut self, force_backward: bool) {
        let mut q = self.search_query.clone();
        if force_backward {
            q.backward = true;
        }
        let doc = self.active_doc_mut();
        doc.flush_large_window();
        let from_byte = if doc.is_large_file() {
            let (_, _, cur_b) = doc.display_cursor_line_col();
            if q.backward {
                cur_b.saturating_sub(1)
            } else {
                cur_b
            }
        } else if q.backward {
            doc.selected_byte_range()
                .map(|(s, _)| s)
                .unwrap_or_else(|| doc.char_to_byte(doc.cursor_char))
        } else {
            doc.selected_byte_range()
                .map(|(_, e)| e)
                .unwrap_or_else(|| doc.char_to_byte(doc.cursor_char))
        };

        match find_next(&doc.text, from_byte, &q) {
            Ok(Some((s, e))) => {
                doc.select_byte_range(s, e);
                let (ln, col, _) = doc.display_cursor_line_col();
                self.search_status = format!("Found at Line {}, Col {}", ln, col);
            }
            Ok(None) => self.search_status = format!("Can't find '{}'", q.find_text),
            Err(e) => self.search_status = e,
        }
    }

    pub fn action_count_matches(&mut self) {
        self.active_doc_mut().flush_large_window();
        match find_all_ranges(&self.active_doc().text, &self.search_query) {
            Ok(ranges) => {
                self.search_status = format!("Count: {} match(es) in current document.", ranges.len());
            }
            Err(e) => self.search_status = e,
        }
    }

    pub fn action_replace_one(&mut self) {
        let q = self.search_query.clone();
        let doc = self.active_doc_mut();
        if doc.read_only {
            return;
        }
        if let Some((s, e)) = doc.selected_byte_range() {
            let selected = doc.text[s..e].to_string();
            if let Ok((replaced, count)) = replace_all_in_text(&selected, &q) {
                if count > 0 {
                    doc.push_undo();
                    doc.text.replace_range(s..e, &replaced);
                    doc.cursor_char = doc.byte_to_char(s + replaced.len());
                    doc.selection_chars = None;
                    doc.pending_cursor_sync = true;
                    doc.update_dirty();
                    self.search_status = "Replaced 1 occurrence.".to_string();
                    self.action_find_next(false);
                    return;
                }
            }
        }
        self.action_find_next(false);
    }

    pub fn action_replace_all_current(&mut self) {
        let q = self.search_query.clone();
        self.macro_engine.record(MacroAction::ReplaceAll {
            find: q.find_text.clone(),
            replace: q.replace_text.clone(),
            match_case: q.match_case,
            regex: q.mode == crate::core::search::SearchMode::Regex,
        });
        let doc = self.active_doc_mut();
        if doc.read_only {
            return;
        }
        doc.flush_large_window();
        if q.in_selection {
            if let Some((s, e)) = doc.selected_byte_range() {
                match replace_all_in_text(&doc.text[s..e], &q) {
                    Ok((new_seg, count)) => {
                        if count > 0 {
                            doc.push_undo();
                            doc.text.replace_range(s..e, &new_seg);
                            doc.update_dirty();
                        }
                        self.search_status = format!("Replaced {} occurrence(s) in selection.", count);
                    }
                    Err(err) => self.search_status = err,
                }
                return;
            }
        }
        match replace_all_in_text(&doc.text, &q) {
            Ok((new_text, count)) => {
                if count > 0 {
                    if !doc.is_large_file() {
                        doc.push_undo();
                    }
                    doc.text = new_text;
                    doc.line_starts_cache.clear();
                    doc.large_window_line_count = 0;
                    doc.large_window_dirty = false;
                    if doc.is_large_file() {
                        let start = doc.large_window_start_line;
                        doc.load_large_window(start);
                    }
                    doc.update_dirty();
                }
                self.search_status = format!("Replace All: {} occurrence(s) replaced.", count);
            }
            Err(err) => self.search_status = err,
        }
    }

    pub fn action_replace_all_open(&mut self) {
        let q = self.search_query.clone();
        let mut total = 0usize;
        let mut docs_touched = 0usize;
        for doc in self.all_docs_mut() {
            if doc.read_only {
                continue;
            }
            if let Ok((new_text, count)) = replace_all_in_text(&doc.text, &q) {
                if count > 0 {
                    doc.push_undo();
                    doc.text = new_text;
                    doc.update_dirty();
                    total += count;
                    docs_touched += 1;
                }
            }
        }
        self.search_status = format!(
            "Replaced {} occurrence(s) across {} opened document(s).",
            total, docs_touched
        );
    }

    pub fn action_find_all_current(&mut self) {
        self.active_doc_mut().flush_large_window();
        let doc = self.active_doc();
        match collect_hits_in_text(&doc.text, Some(doc.id), doc.path.clone(), &doc.title, &self.search_query) {
            Ok(hits) => {
                let n = hits.len();
                self.search_results = hits;
                self.show_search_results = true;
                self.bottom_dock_is_search = true;
                self.search_status = format!("Found {} hit(s) in current document.", n);
            }
            Err(e) => self.search_status = e,
        }
    }

    pub fn action_find_all_open(&mut self) {
        let mut all = Vec::new();
        for doc in self.panes.iter().flat_map(|p| p.docs.iter()) {
            match collect_hits_in_text(&doc.text, Some(doc.id), doc.path.clone(), &doc.title, &self.search_query) {
                Ok(mut hits) => all.append(&mut hits),
                Err(e) => {
                    self.search_status = e;
                    return;
                }
            }
        }
        let n = all.len();
        self.search_results = all;
        self.show_search_results = true;
        self.bottom_dock_is_search = true;
        self.search_status = format!("Found {} hit(s) across all opened documents.", n);
    }

    pub fn cancel_background_search(&mut self) {
        if let Some(cancel) = self.search_cancel.take() {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.search_rx = None;
        self.search_in_progress = false;
        self.search_status = "Search cancelled.".to_string();
        self.status_message = "Search cancelled.".to_string();
    }

    pub fn poll_background_search(&mut self, ctx: &egui::Context) {
        let mut finished = false;
        let mut updates = Vec::new();
        if let Some(rx) = &self.search_rx {
            loop {
                match rx.try_recv() {
                    Ok(u) => updates.push(u),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        finished = true;
                        break;
                    }
                }
            }
        } else {
            return;
        }

        for upd in updates {
            match upd {
                SearchJobUpdate::Progress {
                    files_searched,
                    mut hits_batch,
                } => {
                    if !hits_batch.is_empty() {
                        self.search_results.append(&mut hits_batch);
                    }
                    let msg = format!(
                        "{}: searching... ({} files, {} hits)",
                        self.search_job_label,
                        files_searched,
                        self.search_results.len()
                    );
                    self.search_status = msg.clone();
                    self.status_message = msg;
                }
                SearchJobUpdate::FinishedFind {
                    files_searched,
                    total_hits,
                    cancelled,
                    truncated,
                } => {
                    let suffix = if cancelled {
                        " (cancelled)"
                    } else if truncated {
                        " (limit reached)"
                    } else {
                        ""
                    };
                    let msg = format!(
                        "{}: {} hit(s) in {} file(s){}.",
                        self.search_job_label, total_hits, files_searched, suffix
                    );
                    self.search_status = msg.clone();
                    self.status_message = msg;
                    finished = true;
                }
                SearchJobUpdate::FinishedReplace {
                    replacements,
                    files_modified,
                    cancelled,
                } => {
                    let suffix = if cancelled { " (cancelled)" } else { "" };
                    let msg = format!(
                        "Replace in Files: {} replacement(s) in {} file(s){}.",
                        replacements, files_modified, suffix
                    );
                    self.search_status = msg.clone();
                    self.status_message = msg;
                    finished = true;
                }
                SearchJobUpdate::Error(e) => {
                    self.search_status = e.clone();
                    self.status_message = e;
                    finished = true;
                }
            }
        }

        if finished {
            self.search_rx = None;
            self.search_cancel = None;
            self.search_in_progress = false;
        } else if self.search_in_progress {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
    }

    fn spawn_find_in_files(&mut self, q: SearchQuery, label: String) {
        if let Some(prev_cancel) = self.search_cancel.take() {
            prev_cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.search_results.clear();
        self.show_search_results = true;
        self.bottom_dock_is_search = true;
        self.search_job_label = label.clone();
        self.search_status = format!("{}: searching...", label);
        self.status_message = self.search_status.clone();

        let (tx, rx) = std::sync::mpsc::channel();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.search_rx = Some(rx);
        self.search_cancel = Some(cancel.clone());
        self.search_in_progress = true;

        let ctx = self.egui_ctx.clone();
        std::thread::spawn(move || {
            find_in_files_streaming(&q, cancel, tx, move || {
                ctx.request_repaint();
            });
        });
    }

    pub fn action_find_in_files(&mut self) {
        let q = self.search_query.clone();
        self.spawn_find_in_files(q, "Find in Files".to_string());
    }

    pub fn action_replace_in_files(&mut self) {
        if let Some(prev_cancel) = self.search_cancel.take() {
            prev_cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let q = self.search_query.clone();
        self.search_job_label = "Replace in Files".to_string();
        self.search_status = "Replace in Files: running...".to_string();
        self.status_message = self.search_status.clone();

        let (tx, rx) = std::sync::mpsc::channel();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.search_rx = Some(rx);
        self.search_cancel = Some(cancel.clone());
        self.search_in_progress = true;

        let ctx = self.egui_ctx.clone();
        std::thread::spawn(move || {
            replace_in_files_streaming(&q, cancel, tx, move || {
                ctx.request_repaint();
            });
        });
    }

    pub fn action_mark_all(&mut self) {
        let q = self.search_query.clone();
        let doc = self.active_doc_mut();
        if q.purge_previous_marks {
            doc.marks.clear();
        }
        match find_all_ranges(&doc.text, &q) {
            Ok(ranges) => {
                let n = ranges.len();
                if q.bookmark_line {
                    for &(s, _) in &ranges {
                        let ln0 = doc.text[..s].bytes().filter(|&b| b == b'\n').count();
                        doc.bookmarks.insert(ln0);
                    }
                }
                doc.marks.extend(ranges);
                self.search_status = format!("Mark: {} match(es) highlighted.", n);
            }
            Err(e) => self.search_status = e,
        }
    }

    pub fn action_copy_marked_text(&mut self) {
        let text = {
            let doc = self.active_doc();
            doc.marks
                .iter()
                .filter_map(|&(s, e)| doc.text.get(s..e))
                .collect::<Vec<_>>()
                .join("\n")
        };
        if !text.is_empty() {
            self.copy_to_clipboard(&text);
            self.search_status = "Copied marked text to clipboard.".to_string();
        }
    }

    pub fn jump_to_search_hit(&mut self, hit: &SearchHit) {
        if let Some(id) = hit.doc_id {
            if let Some((pane_id, idx)) = self.find_doc_loc(id) {
                self.focus_doc(pane_id, idx);
            }
        } else if let Some(ref p) = hit.path {
            self.open_file_path(p);
        }
        self.active_doc_mut()
            .select_byte_range(hit.byte_start, hit.byte_end);
    }

    // ---- Macro & Run ----

    pub fn action_playback_macro(&mut self, times: usize, until_eof: bool) {
        let actions = self.macro_engine.current.clone();
        if actions.is_empty() {
            self.status_message =
                "No macro recorded. Press Record, type your edits, then Stop.".to_string();
            return;
        }
        self.action_run_macro_actions(&actions, times, until_eof);
    }

    pub fn action_run_macro_actions(&mut self, actions: &[MacroAction], times: usize, until_eof: bool) {
        let tw = self.settings.tab_width;
        let sp = self.settings.replace_tab_by_space;
        let runs = {
            let doc = self.active_doc_mut();
            let runs = run_macro_actions(doc, actions, times, until_eof, tw, sp);
            if runs > 0 {
                // Make sure the freshly inserted text and caret are scrolled into view.
                let (line, _, _) = doc.cursor_line_col();
                doc.pending_cursor_sync = true;
                doc.pending_scroll_line = Some(line);
            }
            runs
        };
        self.status_message = if runs == 0 {
            "Macro did not change anything (read-only document or empty macro).".to_string()
        } else {
            format!("Macro executed {} time(s).", runs)
        };
    }

    pub fn execute_run_command(&mut self) {
        let raw = self.run_command_input.trim().to_string();
        if raw.is_empty() {
            return;
        }
        let (path, word, line_1) = {
            let d = self.active_doc();
            (d.path.clone(), d.current_word(), d.cursor_line_col().0)
        };
        let expanded = expand_run_variables(&raw, path.as_deref(), &word, line_1);
        let cwd = path
            .as_deref()
            .and_then(|p| p.parent())
            .or(self.settings.workspace_root.as_deref());
        let output = execute_shell_command(&expanded, cwd);
        self.run_output = output;
        self.show_run_console = true;
        self.bottom_dock_is_search = false;
        self.status_message = format!("Executed: {}", expanded);
    }

    // ---- Go to Definition / Find References (workspace-aware) ----

    fn symbol_search_root(&self) -> Option<PathBuf> {
        if let Some(root) = self.settings.workspace_root.as_ref() {
            if root.is_dir() {
                return Some(root.clone());
            }
        }
        let d = self.active_doc();
        d.path
            .as_ref()
            .and_then(|p| p.parent())
            .map(|p| p.to_path_buf())
    }

    /// Jump to the definition of the symbol under the caret, scanning the
    /// current file first and then the surrounding workspace.
    pub fn goto_symbol_definition(&mut self) {
        let word = self.active_doc().current_word().trim().to_string();
        if word.is_empty() {
            self.status_message =
                "Place the caret on a function or symbol name first.".to_string();
            return;
        }

        // 1) Fast path: the active document defines it.
        let (cur_lang, cur_text) = {
            let d = self.active_doc();
            (d.language.clone(), d.text.clone())
        };
        if let Some(sym) = parse_function_list(&cur_text, &cur_lang)
            .into_iter()
            .find(|s| s.name == word)
        {
            self.active_doc_mut().goto_line(sym.line_1);
            self.status_message = format!("Definition: {} (line {})", word, sym.line_1);
            self.pending_editor_focus = true;
            return;
        }

        // 2) Scan the workspace for the defining file.
        let Some(root) = self.symbol_search_root() else {
            self.status_message = format!("Definition of '{}' not found.", word);
            return;
        };
        let cur_path = self.active_doc().path.clone();
        if let Some((path, line_1)) =
            find_symbol_definition(&root, &word, &self.syntax, cur_path.as_deref())
        {
            self.open_file_path(&path);
            self.active_doc_mut().goto_line(line_1);
            self.status_message = format!(
                "Definition: {} — {}:{}",
                word,
                path.display(),
                line_1
            );
            self.pending_editor_focus = true;
        } else {
            self.status_message = format!(
                "Definition of '{}' not found in {}.",
                word,
                root.display()
            );
        }
    }

    /// Find every reference to the symbol under the caret across the workspace
    /// and show the results in the bottom search dock.
    pub fn find_symbol_references(&mut self) {
        let word = self.active_doc().current_word().trim().to_string();
        if word.is_empty() {
            self.status_message =
                "Place the caret on a function or symbol name first.".to_string();
            return;
        }
        let Some(root) = self.symbol_search_root() else {
            self.status_message = "No workspace folder to search.".to_string();
            return;
        };

        let q = SearchQuery {
            find_text: word.clone(),
            mode: crate::core::search::SearchMode::Normal,
            whole_word: true,
            match_case: false,
            wrap_around: false,
            directory: root.display().to_string(),
            filters: "*".to_string(),
            include_subfolders: true,
            ..Default::default()
        };

        self.show_find_dialog = false;
        self.spawn_find_in_files(q, format!("References to '{}'", word));
    }

    // ---- Dynamic Customizable Keyboard Shortcuts ----

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        // Do not fire normal shortcuts while user is capturing a new binding in Shortcut Mapper
        if self.capturing_shortcut.is_some() {
            return;
        }

        let mut triggered: Vec<ShortcutAction> = Vec::new();
        let mut capture_copy = false;
        let mut macro_events: Vec<MacroAction> = Vec::new();
        let tab_str = if self.settings.replace_tab_by_space {
            " ".repeat(self.settings.tab_width.max(1))
        } else {
            "\t".to_string()
        };
        let recording = self.macro_engine.recording && {
            let d = self.active_doc();
            let id = egui::Id::new(format!("code_edit_p{}_{}", self.active_pane_id, d.id));
            ctx.memory(|m| m.has_focus(id))
        };

        ctx.input_mut(|i| {
            if recording {
                // Record the user's edits in event order. Egui emits printable
                // characters as `Text`, while Enter/Backspace/Delete arrive as
                // `Key` events and paste as `Paste`.
                for ev in &i.events {
                    match ev {
                        egui::Event::Text(txt) | egui::Event::Paste(txt) => {
                            if !txt.is_empty() {
                                macro_events.push(MacroAction::InsertText(txt.clone()));
                            }
                        }
                        // IME composition (e.g. Korean/Japanese/Chinese input) is
                        // delivered as a Commit event rather than `Text`.
                        egui::Event::Ime(egui::ImeEvent::Commit(txt)) => {
                            if !txt.is_empty() {
                                macro_events.push(MacroAction::InsertText(txt.clone()));
                            }
                        }
                        egui::Event::Key {
                            key,
                            pressed: true,
                            modifiers,
                            ..
                        } if !modifiers.command && !modifiers.ctrl => match key {
                            Key::Enter => macro_events.push(MacroAction::NewLine),
                            Key::Backspace => macro_events.push(MacroAction::Backspace),
                            Key::Delete => macro_events.push(MacroAction::DeleteForward),
                            Key::ArrowLeft if !modifiers.shift && !modifiers.alt => macro_events.push(MacroAction::MoveLeft),
                            Key::ArrowRight if !modifiers.shift && !modifiers.alt => macro_events.push(MacroAction::MoveRight),
                            Key::ArrowUp if !modifiers.shift && !modifiers.alt => macro_events.push(MacroAction::MoveUp),
                            Key::ArrowDown if !modifiers.shift && !modifiers.alt => macro_events.push(MacroAction::MoveDown),
                            Key::Home if !modifiers.shift && !modifiers.alt => macro_events.push(MacroAction::LineStart),
                            Key::End if !modifiers.shift && !modifiers.alt => macro_events.push(MacroAction::LineEnd),
                            Key::Tab if !modifiers.shift && !modifiers.alt => macro_events.push(MacroAction::InsertText(tab_str.clone())),
                            _ => {}
                        },
                        _ => {}
                    }
                }
            }

            // Capture clipboard copy/cut into Clipboard History without consuming egui's native copy
            if i.modifiers.command && !i.modifiers.shift && (i.key_pressed(Key::C) || i.key_pressed(Key::X)) {
                capture_copy = true;
            }

            triggered = self.shortcuts.poll_triggered(i);
        });

        for act in macro_events {
            self.macro_engine.record(act);
        }

        if capture_copy {
            if let Some(sel) = self.active_doc().selected_text() {
                if !sel.is_empty() {
                    self.clipboard_history.retain(|s| s != &sel);
                    self.clipboard_history.insert(0, sel);
                    self.clipboard_history.truncate(30);
                }
            }
        }

        for act in triggered {
            self.dispatch_shortcut_action(act);
        }
    }

    /// Print the active document: writes syntax-highlighted, print-ready HTML to a temp
    /// file and opens it in the default browser, which shows the native macOS print dialog.
    pub fn print_active(&mut self) {
        let (html, title) = {
            let doc = self.active_doc();
            let light = crate::theme::npp_theme::builtin_default_light().to_syntect_theme();
            let html = self.syntax.export_print_html(
                &doc.text,
                &doc.language,
                &light,
                &doc.title,
                self.settings.show_line_numbers,
                9.5,
                self.settings.tab_width,
            );
            (html, doc.title.clone())
        };
        let safe: String = title
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' })
            .collect();
        let path = std::env::temp_dir().join(format!("VeloPad-print-{}-{}.html", std::process::id(), safe));
        match std::fs::write(&path, html) {
            Ok(_) => match std::process::Command::new("open").arg(&path).spawn() {
                Ok(_) => self.status_message = format!("Opened print view for {}", title),
                Err(e) => self.status_message = format!("Print failed: {}", e),
            },
            Err(e) => self.status_message = format!("Print failed: {}", e),
        }
    }

    pub fn dispatch_shortcut_action(&mut self, act: ShortcutAction) {
        use ShortcutAction::*;
        match act {
            NewTab => self.new_tab(),
            OpenFile => self.open_file_dialog(),
            Save => self.save_active(false, false),
            SaveAs => self.save_active(true, false),
            SaveAll => self.save_all(),
            Print => self.print_active(),
            CloseTab => {
                let pi = self.active_pane_index();
                let pane_id = self.panes[pi].id;
                let idx = self.panes[pi].active;
                self.close_tab(pane_id, idx);
            }
            NextTab => {
                let pi = self.active_pane_index();
                let len = self.panes[pi].docs.len();
                if len > 0 {
                    self.panes[pi].active = (self.panes[pi].active + 1) % len;
                }
            }
            PrevTab => {
                let pi = self.active_pane_index();
                let len = self.panes[pi].docs.len();
                if len > 0 {
                    self.panes[pi].active = (self.panes[pi].active + len - 1) % len;
                }
            }
            Undo => {
                self.active_doc_mut().undo();
            }
            Redo => {
                self.active_doc_mut().redo();
            }
            DuplicateLine => {
                self.macro_engine.record(MacroAction::DuplicateLine);
                self.active_doc_mut().duplicate_current_line_or_selection();
            }
            JoinLines => {
                self.macro_engine.record(MacroAction::JoinLines);
                self.active_doc_mut().join_lines();
            }
            MoveLineUp => {
                self.macro_engine.record(MacroAction::MoveLineUp);
                self.active_doc_mut().move_current_line(true);
            }
            MoveLineDown => {
                self.macro_engine.record(MacroAction::MoveLineDown);
                self.active_doc_mut().move_current_line(false);
            }
            ToggleLineComment => {
                self.macro_engine.record(MacroAction::ToggleLineComment);
                self.active_doc_mut().toggle_line_comment();
            }
            ToggleBlockComment => {
                self.active_doc_mut().toggle_block_comment();
            }
            ColumnEditor => self.show_column_editor = true,
            AutoComplete => {
                let word = self.active_doc().current_word();
                let items = self.active_doc().collect_completion_words(&word);
                if !items.is_empty() {
                    self.autocomplete_items = items;
                    self.show_autocomplete = true;
                }
            }
            UpperCase => {
                self.macro_engine.record(MacroAction::CaseUpper);
                self.active_doc_mut().convert_case(CaseTransform::Upper);
            }
            LowerCase => {
                self.macro_engine.record(MacroAction::CaseLower);
                self.active_doc_mut().convert_case(CaseTransform::Lower);
            }
            Find => self.open_find_dialog(FindDialogTab::Find),
            Replace => self.open_find_dialog(FindDialogTab::Replace),
            FindInFiles => self.open_find_dialog(FindDialogTab::FindInFiles),
            FindNext => self.action_find_next(false),
            FindPrev => self.action_find_next(true),
            IncrementalSearch => self.show_incremental_search = !self.show_incremental_search,
            Mark => self.open_find_dialog(FindDialogTab::Mark),
            GotoLine => {
                self.goto_input.clear();
                self.show_goto_dialog = true;
            }
            MatchingBrace => {
                if self.show_wysiwyg {
                    let pi = self.active_pane_index();
                    let di = self.panes[pi]
                        .active
                        .min(self.panes[pi].docs.len().saturating_sub(1));
                    let (doc_id, clone_group, new_text) = {
                        let doc = &mut self.panes[pi].docs[di];
                        self.wysiwyg.trigger_bold(doc);
                        (doc.id, doc.clone_group, doc.text.clone())
                    };
                    self.backup_dirty = true;
                    self.last_edit_at = Some(Instant::now());
                    self.sync_cloned_document(doc_id, clone_group, &new_text);
                } else {
                    self.active_doc_mut().goto_matching_brace(false);
                }
            }
            GotoDefinition => self.goto_symbol_definition(),
            FindReferences => self.find_symbol_references(),
            ToggleBookmark => self.active_doc_mut().toggle_bookmark_current_line(),
            NextBookmark => {
                self.active_doc_mut().next_bookmark();
            }
            PrevBookmark => {
                self.active_doc_mut().prev_bookmark();
            }
            WordWrap => self.settings.word_wrap = !self.settings.word_wrap,
            ZoomIn => self.settings.font_size = (self.settings.font_size + 1.0).min(36.0),
            ZoomOut => self.settings.font_size = (self.settings.font_size - 1.0).max(8.0),
            ZoomReset => self.settings.font_size = 13.5,
            SplitView => {
                self.split_active_pane(SplitDir::Horizontal, true);
            }
            SplitDown => {
                self.split_active_pane(SplitDir::Vertical, true);
            }
            MarkdownPreview => {
                self.show_markdown_preview = !self.show_markdown_preview;
                if self.show_markdown_preview {
                    self.show_wysiwyg = false;
                }
            }
            MarkdownWysiwyg => {
                self.show_wysiwyg = !self.show_wysiwyg;
                if self.show_wysiwyg {
                    self.show_markdown_preview = false;
                }
            }
            CompareDiff => self.show_compare_window = !self.show_compare_window,
            MacroToggleRecord => {
                if self.macro_engine.recording {
                    self.macro_engine.stop_recording();
                } else {
                    self.macro_engine.start_recording();
                }
                self.pending_editor_focus = true;
            }
            MacroPlayback => {
                self.action_playback_macro(1, false);
                self.pending_editor_focus = true;
            }
            RunCommand => self.show_run_dialog = true,
            Preferences => {
                self.preferences_category = if self.preferences_category.is_some() {
                    None
                } else {
                    Some(PreferencesCategory::default())
                };
            }
            StyleConfigurator => self.show_style_configurator = !self.show_style_configurator,
            ShortcutMapper => self.show_shortcut_mapper = !self.show_shortcut_mapper,
        }
    }

    // ---- Menu Bar ----

    fn render_menu_bar(&mut self, ctx: &egui::Context) {
        if self.distraction_free {
            return;
        }
        let t = self.t();
        let cur_ui_lang = self.ui_lang();
        let chrome_bg = self.active_theme().chrome_bg.to_color32();
        let border = self.active_theme().border_color.to_color32();
        let mut switch_theme: Option<String> = None;
        let mut switch_ui_lang: Option<UiLang> = None;
        let mut do_import_npp_xml = false;

        egui::TopBottomPanel::top("menu_bar_panel")
            .frame(
                egui::Frame::none()
                    .fill(chrome_bg)
                    .inner_margin(egui::Margin::symmetric(8.0, 3.0))
                    .stroke(Stroke::new(0.5_f32, border)),
            )
            .show(ctx, |ui| {
                egui::menu::bar(ui, |ui| {
                    // FILE
                    ui.menu_button(t.menu_file, |ui| {
                        if ui.button(t.file_new).clicked() {
                            self.new_tab();
                            ui.close_menu();
                        }
                        if ui.button(t.file_open).clicked() {
                            self.open_file_dialog();
                            ui.close_menu();
                        }
                        if ui.button(t.file_open_folder).clicked() {
                            self.open_folder_dialog();
                            ui.close_menu();
                        }
                        if ui.button(t.file_reveal_finder).clicked() {
                            if let Some(p) = self.active_doc().path.clone() {
                                macos_bridge::reveal_in_finder(&p);
                            }
                            ui.close_menu();
                        }
                        if ui.button(t.file_reload).clicked() {
                            let pi = self.active_pane_index();
                            let i = self.panes[pi]
                                .active
                                .min(self.panes[pi].docs.len().saturating_sub(1));
                            let res = self.panes[pi].docs[i].reload_from_disk(&self.syntax);
                            self.status_message = match res {
                                Ok(()) => "Reloaded from disk.".to_string(),
                                Err(e) => e,
                            };
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button(t.file_save).clicked() {
                            self.save_active(false, false);
                            ui.close_menu();
                        }
                        if ui.button(t.file_save_as).clicked() {
                            self.save_active(true, false);
                            ui.close_menu();
                        }
                        if ui.button(t.file_save_copy).clicked() {
                            self.save_active(true, true);
                            ui.close_menu();
                        }
                        if ui.button(t.file_save_all).clicked() {
                            self.save_all();
                            ui.close_menu();
                        }
                        if ui.button(t.file_trash).clicked() {
                            if let Some(p) = self.active_doc().path.clone() {
                                if macos_bridge::trash_file(&p) {
                                    let pi = self.active_pane_index();
                                    let pid = self.panes[pi].id;
                                    let idx = self.panes[pi].active;
                                    self.close_tab(pid, idx);
                                    self.status_message = format!("Moved to Trash: {}", p.display());
                                }
                            }
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button(t.file_close).clicked() {
                            let pi = self.active_pane_index();
                            let pid = self.panes[pi].id;
                            let idx = self.panes[pi].active;
                            self.close_tab(pid, idx);
                            ui.close_menu();
                        }
                        if ui.button(t.file_close_all).clicked() {
                            self.close_all(false, false);
                            ui.close_menu();
                        }
                        ui.menu_button(t.file_close_more, |ui| {
                            if ui.button(t.file_close_others).clicked() {
                                self.close_all(true, false);
                                ui.close_menu();
                            }
                            if ui.button(t.file_close_unchanged).clicked() {
                                self.close_all(false, true);
                                ui.close_menu();
                            }
                        });
                        ui.separator();
                        ui.menu_button(t.file_recent, |ui| {
                            let recent = self.settings.recent_files.clone();
                            if recent.is_empty() {
                                ui.weak("(Empty)");
                            } else {
                                for p in &recent {
                                    if ui
                                        .button(normalize_display_text(&p.to_string_lossy()))
                                        .clicked()
                                    {
                                        self.open_file_path(p);
                                        ui.close_menu();
                                    }
                                }
                                ui.separator();
                                if ui.button(t.file_open_all_recent).clicked() {
                                    for p in &recent {
                                        if p.exists() {
                                            self.open_file_path(p);
                                        }
                                    }
                                    ui.close_menu();
                                }
                                if ui.button(t.file_clear_recent).clicked() {
                                    self.settings.recent_files.clear();
                                    save_settings(&self.settings);
                                    ui.close_menu();
                                }
                            }
                        });
                        ui.menu_button(t.file_session, |ui| {
                            if ui.button(t.file_load_session).clicked() {
                                if let Some(p) = rfd::FileDialog::new()
                                    .add_filter("VeloPad Session", &["mpsession", "json"])
                                    .pick_file()
                                {
                                    if let Some(sess) = load_session(&p) {
                                        self.apply_session(sess);
                                        self.status_message = format!("Loaded session {}", p.display());
                                    }
                                }
                                ui.close_menu();
                            }
                            if ui.button(t.file_save_session).clicked() {
                                if let Some(p) = rfd::FileDialog::new()
                                    .set_file_name("workspace.vpsession")
                                    .save_file()
                                {
                                    let sess = self.build_session();
                                    if save_manual_session(&p, &sess).is_ok() {
                                        self.status_message = format!("Saved session {}", p.display());
                                    }
                                }
                                ui.close_menu();
                            }
                        });
                        if ui.button(t.file_print).clicked() {
                            self.print_active();
                            ui.close_menu();
                        }
                        if ui.button(t.file_export_html).clicked() {
                            let doc = self.active_doc();
                            let html = self.syntax.export_html(
                                &doc.text,
                                &doc.language,
                                self.active_theme(),
                                &self.cached_syn_theme,
                                &doc.title,
                            );
                            if let Some(p) = rfd::FileDialog::new()
                                .set_file_name(format!("{}.html", doc.title))
                                .save_file()
                            {
                                if std::fs::write(&p, html).is_ok() {
                                    self.status_message = format!("Exported HTML to {}", p.display());
                                }
                            }
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button(t.file_exit).clicked() {
                            self.begin_quit();
                            ui.close_menu();
                        }
                    });

                    // EDIT
                    ui.menu_button(t.menu_edit, |ui| {
                        if ui.button(t.edit_undo).clicked() {
                            self.active_doc_mut().undo();
                            ui.close_menu();
                        }
                        if ui.button(t.edit_redo).clicked() {
                            self.active_doc_mut().redo();
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button(t.edit_cut).clicked() {
                            if let Some(sel) = self.active_doc().selected_text() {
                                self.copy_to_clipboard(&sel);
                                self.active_doc_mut().replace_selection_or_insert("");
                            }
                            ui.close_menu();
                        }
                        if ui.button(t.edit_copy).clicked() {
                            if let Some(sel) = self.active_doc().selected_text() {
                                self.copy_to_clipboard(&sel);
                            }
                            ui.close_menu();
                        }
                        if ui.button(t.edit_paste).clicked() {
                            self.paste_from_clipboard();
                            ui.close_menu();
                        }
                        if ui.button(t.edit_select_all).clicked() {
                            let len = self.active_doc().text.chars().count();
                            let d = self.active_doc_mut();
                            d.selection_chars = Some((0, len));
                            d.cursor_char = len;
                            d.pending_cursor_sync = true;
                            ui.close_menu();
                        }
                        ui.separator();
                        ui.menu_button(t.edit_copy_to_cb, |ui| {
                            if ui.button(t.edit_copy_full_path).clicked() {
                                if let Some(p) = self.active_doc().path.clone() {
                                    self.copy_to_clipboard(&p.display().to_string());
                                }
                                ui.close_menu();
                            }
                            if ui.button(t.edit_copy_filename).clicked() {
                                let title = self.active_doc().title.clone();
                                self.copy_to_clipboard(&title);
                                ui.close_menu();
                            }
                            if ui.button(t.edit_copy_dir).clicked() {
                                if let Some(d) = self
                                    .active_doc()
                                    .path
                                    .as_ref()
                                    .and_then(|p| p.parent())
                                    .map(|p| p.display().to_string())
                                {
                                    self.copy_to_clipboard(&d);
                                }
                                ui.close_menu();
                            }
                        });
                        ui.menu_button(t.edit_indent_menu, |ui| {
                            let tw = self.settings.tab_width;
                            let sp = self.settings.replace_tab_by_space;
                            if ui.button(t.edit_indent_inc).clicked() {
                                self.macro_engine.record(MacroAction::Indent);
                                self.active_doc_mut().indent_lines(tw, sp);
                                ui.close_menu();
                            }
                            if ui.button(t.edit_indent_dec).clicked() {
                                self.macro_engine.record(MacroAction::Unindent);
                                self.active_doc_mut().unindent_lines(tw);
                                ui.close_menu();
                            }
                        });
                        ui.menu_button(t.edit_case_menu, |ui| {
                            for (label, kind, act) in [
                                ("UPPERCASE", CaseTransform::Upper, MacroAction::CaseUpper),
                                ("lowercase", CaseTransform::Lower, MacroAction::CaseLower),
                                ("Proper Case", CaseTransform::Proper, MacroAction::CaseProper),
                                ("Sentence case", CaseTransform::Sentence, MacroAction::CaseSentence),
                                ("iNVERT cASE", CaseTransform::Invert, MacroAction::CaseInvert),
                                ("rAnDoM cAsE", CaseTransform::Random, MacroAction::CaseInvert),
                            ] {
                                if ui.button(label).clicked() {
                                    self.macro_engine.record(act);
                                    self.active_doc_mut().convert_case(kind);
                                    ui.close_menu();
                                }
                            }
                        });
                        ui.menu_button(t.edit_line_ops, |ui| {
                            if ui.button(t.edit_dup_line).clicked() {
                                self.macro_engine.record(MacroAction::DuplicateLine);
                                self.active_doc_mut().duplicate_current_line_or_selection();
                                ui.close_menu();
                            }
                            if ui.button(t.edit_split_lines).clicked() {
                                self.active_doc_mut().split_lines_at_width(80);
                                ui.close_menu();
                            }
                            if ui.button(t.edit_join_lines).clicked() {
                                self.macro_engine.record(MacroAction::JoinLines);
                                self.active_doc_mut().join_lines();
                                ui.close_menu();
                            }
                            if ui.button(t.edit_move_up).clicked() {
                                self.macro_engine.record(MacroAction::MoveLineUp);
                                self.active_doc_mut().move_current_line(true);
                                ui.close_menu();
                            }
                            if ui.button(t.edit_move_down).clicked() {
                                self.macro_engine.record(MacroAction::MoveLineDown);
                                self.active_doc_mut().move_current_line(false);
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button(t.edit_ins_blank_above).clicked() {
                                self.active_doc_mut().insert_blank_line(true);
                                ui.close_menu();
                            }
                            if ui.button(t.edit_ins_blank_below).clicked() {
                                self.macro_engine.record(MacroAction::InsertBlankLineBelow);
                                self.active_doc_mut().insert_blank_line(false);
                                ui.close_menu();
                            }
                            if ui.button(t.edit_rm_blank).clicked() {
                                self.macro_engine.record(MacroAction::RemoveEmptyLines(true));
                                self.active_doc_mut().remove_empty_lines(true);
                                ui.close_menu();
                            }
                            if ui.button(t.edit_rm_dup).clicked() {
                                self.macro_engine.record(MacroAction::RemoveDuplicateLines(false));
                                self.active_doc_mut().remove_duplicate_lines(false);
                                ui.close_menu();
                            }
                            if ui.button(t.edit_rm_consec_dup).clicked() {
                                self.macro_engine.record(MacroAction::RemoveDuplicateLines(true));
                                self.active_doc_mut().remove_duplicate_lines(true);
                                ui.close_menu();
                            }
                            if ui.button(t.edit_reverse_lines).clicked() {
                                self.macro_engine.record(MacroAction::ReverseLines);
                                self.active_doc_mut().reverse_lines();
                                ui.close_menu();
                            }
                            ui.separator();
                            for (label, kind) in [
                                ("Sort Lexicographically Ascending", SortKind::LexAsc),
                                ("Sort Lexicographically Descending", SortKind::LexDesc),
                                ("Sort Lexicographically Asc (Ignore Case)", SortKind::LexAscIgnoreCase),
                                ("Sort Lexicographically Desc (Ignore Case)", SortKind::LexDescIgnoreCase),
                                ("Sort as Integers Ascending", SortKind::IntAsc),
                                ("Sort as Integers Descending", SortKind::IntDesc),
                                ("Sort as Decimals Ascending", SortKind::FloatAsc),
                                ("Sort as Decimals Descending", SortKind::FloatDesc),
                                ("Sort by Length Ascending", SortKind::LengthAsc),
                                ("Sort by Length Descending", SortKind::LengthDesc),
                            ] {
                                if ui.button(label).clicked() {
                                    self.active_doc_mut().sort_lines(kind);
                                    ui.close_menu();
                                }
                            }
                        });
                        ui.menu_button(t.edit_blank_ops, |ui| {
                            let tw = self.settings.tab_width;
                            if ui.button(t.edit_trim_trailing).clicked() {
                                self.macro_engine.record(MacroAction::TrimTrailing);
                                self.active_doc_mut().trim_trailing_space();
                                ui.close_menu();
                            }
                            if ui.button(t.edit_trim_leading).clicked() {
                                self.macro_engine.record(MacroAction::TrimLeading);
                                self.active_doc_mut().trim_leading_space();
                                ui.close_menu();
                            }
                            if ui.button(t.edit_trim_both).clicked() {
                                self.macro_engine.record(MacroAction::TrimBoth);
                                self.active_doc_mut().trim_both_space();
                                ui.close_menu();
                            }
                            if ui.button(t.edit_eol_to_space).clicked() {
                                self.active_doc_mut().eol_to_space();
                                ui.close_menu();
                            }
                            if ui.button(t.edit_rm_unnec_blank).clicked() {
                                self.active_doc_mut().remove_unnecessary_blank_and_eol();
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button(t.edit_tab_to_space).clicked() {
                                self.active_doc_mut().tab_to_space(tw);
                                ui.close_menu();
                            }
                            if ui.button(t.edit_space_to_tab_all).clicked() {
                                self.active_doc_mut().space_to_tab(tw, false);
                                ui.close_menu();
                            }
                            if ui.button(t.edit_space_to_tab_lead).clicked() {
                                self.active_doc_mut().space_to_tab(tw, true);
                                ui.close_menu();
                            }
                        });
                        ui.menu_button(t.edit_comment_menu, |ui| {
                            if ui.button(t.edit_toggle_line_comment).clicked() {
                                self.macro_engine.record(MacroAction::ToggleLineComment);
                                self.active_doc_mut().toggle_line_comment();
                                ui.close_menu();
                            }
                            if ui.button(t.edit_block_comment).clicked() {
                                self.active_doc_mut().toggle_block_comment();
                                ui.close_menu();
                            }
                        });
                        ui.menu_button(t.edit_eol_conv, |ui| {
                            let cur = self.active_doc().eol;
                            for mode in [EolMode::CrLf, EolMode::Lf, EolMode::Cr] {
                                if ui.selectable_label(cur == mode, mode.label()).clicked() {
                                    self.active_doc_mut().set_eol(mode);
                                    ui.close_menu();
                                }
                            }
                        });
                        ui.menu_button(t.edit_insert_datetime, |ui| {
                            let now = Local::now();
                            let short = now.format("%Y-%m-%d %H:%M:%S").to_string();
                            let iso = now.to_rfc3339();
                            if ui.button(format!("Short ({})", short)).clicked() {
                                self.active_doc_mut().replace_selection_or_insert(&short);
                                ui.close_menu();
                            }
                            if ui.button(format!("ISO-8601 ({})", iso)).clicked() {
                                self.active_doc_mut().replace_selection_or_insert(&iso);
                                ui.close_menu();
                            }
                        });
                        ui.separator();
                        if ui.button(t.edit_column_editor).clicked() {
                            self.show_column_editor = true;
                            ui.close_menu();
                        }
                        let mut ro = self.active_doc().read_only;
                        if ui.checkbox(&mut ro, t.edit_read_only).changed() {
                            self.active_doc_mut().read_only = ro;
                        }
                        if ui.button(t.edit_autocomplete).clicked() {
                            let w = self.active_doc().current_word();
                            self.autocomplete_items = self.active_doc().collect_completion_words(&w);
                            self.show_autocomplete = !self.autocomplete_items.is_empty();
                            ui.close_menu();
                        }
                    });

                    // SEARCH
                    ui.menu_button(t.menu_search, |ui| {
                        if ui.button(t.search_find).clicked() {
                            self.open_find_dialog(FindDialogTab::Find);
                            ui.close_menu();
                        }
                        if ui.button(t.search_find_in_files).clicked() {
                            self.open_find_dialog(FindDialogTab::FindInFiles);
                            ui.close_menu();
                        }
                        if ui.button(t.search_find_next).clicked() {
                            self.action_find_next(false);
                            ui.close_menu();
                        }
                        if ui.button(t.search_find_prev).clicked() {
                            self.action_find_next(true);
                            ui.close_menu();
                        }
                        if ui.button(t.search_replace).clicked() {
                            self.open_find_dialog(FindDialogTab::Replace);
                            ui.close_menu();
                        }
                        if ui.button(t.search_inc).clicked() {
                            self.show_incremental_search = !self.show_incremental_search;
                            ui.close_menu();
                        }
                        if ui.button(t.search_mark).clicked() {
                            self.open_find_dialog(FindDialogTab::Mark);
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button(t.search_goto).clicked() {
                            self.goto_input.clear();
                            self.show_goto_dialog = true;
                            ui.close_menu();
                        }
                        if ui.button(t.search_brace).clicked() {
                            self.active_doc_mut().goto_matching_brace(false);
                            ui.close_menu();
                        }
                        if ui.button(t.search_select_brace).clicked() {
                            self.active_doc_mut().goto_matching_brace(true);
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui
                            .button(crate::i18n::tx(cur_ui_lang, "Go to Definition (F12)"))
                            .clicked()
                        {
                            self.goto_symbol_definition();
                            ui.close_menu();
                        }
                        if ui
                            .button(crate::i18n::tx(cur_ui_lang, "Find References (Shift+F12)"))
                            .clicked()
                        {
                            self.find_symbol_references();
                            ui.close_menu();
                        }
                        ui.separator();
                        ui.menu_button(t.search_style_token, |ui| {
                            for sid in 1u8..=5u8 {
                                if ui.button(format!("Style #{} ({})", sid, ordinal(sid))).clicked() {
                                    let w = self.active_doc().current_word();
                                    self.active_doc_mut().style_token(sid, w);
                                    ui.close_menu();
                                }
                            }
                            ui.separator();
                            if ui.button(t.search_clear_styles).clicked() {
                                self.active_doc_mut().clear_style_token(None);
                                ui.close_menu();
                            }
                        });
                        ui.menu_button(t.search_bookmark, |ui| {
                            if ui.button(t.search_bm_toggle).clicked() {
                                self.active_doc_mut().toggle_bookmark_current_line();
                                ui.close_menu();
                            }
                            if ui.button(t.search_bm_next).clicked() {
                                self.active_doc_mut().next_bookmark();
                                ui.close_menu();
                            }
                            if ui.button(t.search_bm_prev).clicked() {
                                self.active_doc_mut().prev_bookmark();
                                ui.close_menu();
                            }
                            if ui.button(t.search_bm_clear).clicked() {
                                self.active_doc_mut().bookmarks.clear();
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button(t.search_bm_copy).clicked() {
                                let s = self.active_doc().extract_bookmarked_lines();
                                self.copy_to_clipboard(&s);
                                ui.close_menu();
                            }
                            if ui.button(t.search_bm_cut).clicked() {
                                let s = self.active_doc_mut().remove_bookmarked_lines(true);
                                self.copy_to_clipboard(&s);
                                ui.close_menu();
                            }
                            if ui.button(t.search_bm_rm).clicked() {
                                let _ = self.active_doc_mut().remove_bookmarked_lines(true);
                                ui.close_menu();
                            }
                            if ui.button(t.search_bm_rm_unmarked).clicked() {
                                let _ = self.active_doc_mut().remove_bookmarked_lines(false);
                                ui.close_menu();
                            }
                            if ui.button(t.search_bm_inverse).clicked() {
                                self.active_doc_mut().inverse_bookmarks();
                                ui.close_menu();
                            }
                        });
                    });

                    // VIEW
                    ui.menu_button(t.menu_view, |ui| {
                        if ui.checkbox(&mut self.always_on_top, t.view_always_on_top).changed() {
                            let lvl = if self.always_on_top {
                                egui::WindowLevel::AlwaysOnTop
                            } else {
                                egui::WindowLevel::Normal
                            };
                            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(lvl));
                        }
                        if ui.button(t.view_distraction_free).clicked() {
                            self.distraction_free = !self.distraction_free;
                            ui.close_menu();
                        }
                        ui.separator();
                        ui.checkbox(&mut self.settings.word_wrap, t.view_word_wrap);
                        ui.checkbox(&mut self.settings.show_edge_line, t.view_edge_guide);
                        ui.checkbox(&mut self.settings.show_indent_guide, crate::i18n::tx(cur_ui_lang, "Show Indent Guides"));
                        ui.checkbox(&mut self.settings.highlight_current_line, t.view_highlight_cur_line);
                        ui.checkbox(&mut self.settings.smart_highlighting, t.view_smart_highlight);
                        ui.menu_button(t.view_show_symbol, |ui| {
                            ui.checkbox(&mut self.settings.show_whitespace, t.view_show_ws);
                            ui.checkbox(&mut self.settings.show_eol, t.view_show_eol);
                            ui.checkbox(&mut self.settings.show_indent_guide, t.view_show_indent);
                            if ui.button(t.view_show_all_chars).clicked() {
                                self.settings.show_whitespace = true;
                                self.settings.show_eol = true;
                                ui.close_menu();
                            }
                        });
                        ui.menu_button(t.view_zoom, |ui| {
                            if ui.button(t.view_zoom_in).clicked() {
                                self.settings.font_size = (self.settings.font_size + 1.0).min(36.0);
                            }
                            if ui.button(t.view_zoom_out).clicked() {
                                self.settings.font_size = (self.settings.font_size - 1.0).max(8.0);
                            }
                            if ui.button(t.view_zoom_reset).clicked() {
                                self.settings.font_size = 13.5;
                            }
                        });
                        ui.menu_button(t.view_split_menu, |ui| {
                            if ui.button(format!("{}  (⌘\\)", self.tx("Split Right (Left / Right)"))).clicked() {
                                self.split_active_pane(SplitDir::Horizontal, true);
                                ui.close_menu();
                            }
                            if ui.button(format!("{}  (⇧⌘\\)", self.tx("Split Down (Top / Bottom)"))).clicked() {
                                self.split_active_pane(SplitDir::Vertical, true);
                                ui.close_menu();
                            }
                            ui.separator();
                            ui.menu_button(self.tx("Split Layout Presets"), |ui| {
                                if ui.button(self.tx("Single View (1)")).clicked() {
                                    self.apply_split_preset(SplitPreset::Single);
                                    ui.close_menu();
                                }
                                ui.separator();
                                if ui.button(self.tx("Left / Right (2)")).clicked() {
                                    self.apply_split_preset(SplitPreset::TwoHorizontal);
                                    ui.close_menu();
                                }
                                if ui.button(self.tx("Top / Bottom (2)")).clicked() {
                                    self.apply_split_preset(SplitPreset::TwoVertical);
                                    ui.close_menu();
                                }
                                ui.separator();
                                if ui.button(self.tx("3 Columns (3)")).clicked() {
                                    self.apply_split_preset(SplitPreset::ThreeColumns);
                                    ui.close_menu();
                                }
                                if ui.button(self.tx("Left 1 + Right 2 (3)")).clicked() {
                                    self.apply_split_preset(SplitPreset::LeftOneRightTwo);
                                    ui.close_menu();
                                }
                                if ui.button(self.tx("Top 1 + Bottom 2 (3)")).clicked() {
                                    self.apply_split_preset(SplitPreset::TopOneBottomTwo);
                                    ui.close_menu();
                                }
                                ui.separator();
                                if ui.button(self.tx("2x2 Grid (4)")).clicked() {
                                    self.apply_split_preset(SplitPreset::Grid2x2);
                                    ui.close_menu();
                                }
                            });
                            if self.is_split() {
                                if ui.button(self.tx("Flip Split Direction (H <-> V)")).clicked() {
                                    self.flip_split_direction();
                                    ui.close_menu();
                                }
                                if ui.button(self.tx("Reset Split Sizes")).clicked() {
                                    self.reset_split_ratios();
                                    ui.close_menu();
                                }
                                if ui.button(self.tx("Focus Next Pane")).clicked() {
                                    self.focus_next_pane();
                                    ui.close_menu();
                                }
                                if ui.button(self.tx("Close Active Pane")).clicked() {
                                    let pid = self.active_pane_id;
                                    self.close_pane(pid);
                                    ui.close_menu();
                                }
                                if ui.button(self.tx("Unsplit All (Merge into 1)")).clicked() {
                                    self.apply_split_preset(SplitPreset::Single);
                                    ui.close_menu();
                                }
                            }
                            ui.separator();
                            if ui.button(t.view_move_other).clicked() {
                                self.move_to_other_view(false);
                                ui.close_menu();
                            }
                            if ui.button(t.view_clone_other).clicked() {
                                self.move_to_other_view(true);
                                ui.close_menu();
                            }
                            ui.checkbox(&mut self.settings.sync_vertical_scroll, t.view_sync_vscroll);
                        });
                        ui.menu_button(t.view_folding, |ui| {
                            if ui.button(t.view_fold_all).clicked() {
                                self.active_doc_mut().fold_level(None);
                                ui.close_menu();
                            }
                            if ui.button(t.view_unfold_all).clicked() {
                                self.active_doc_mut().unfold_all();
                                ui.close_menu();
                            }
                            ui.separator();
                            for lvl in 1usize..=8usize {
                                if ui.button(format!("Level {}", lvl)).clicked() {
                                    self.active_doc_mut().fold_level(Some(lvl));
                                    ui.close_menu();
                                }
                            }
                        });
                        ui.separator();
                        ui.checkbox(&mut self.settings.show_folder_panel, t.view_folder_panel);
                        ui.checkbox(&mut self.settings.show_doc_list_panel, t.view_doc_list);
                        ui.checkbox(&mut self.settings.show_function_list, t.view_func_list);
                        ui.checkbox(&mut self.settings.show_minimap, t.view_minimap);
                        if ui.checkbox(&mut self.show_markdown_preview, t.view_md_preview).changed()
                            && self.show_markdown_preview
                        {
                            self.show_wysiwyg = false;
                        }
                        if ui.checkbox(&mut self.show_wysiwyg, t.view_md_wysiwyg).changed()
                            && self.show_wysiwyg
                        {
                            self.show_markdown_preview = false;
                        }
                        ui.checkbox(&mut self.settings.show_clipboard_panel, t.view_clipboard_panel);
                        ui.checkbox(&mut self.settings.show_ascii_panel, t.view_ascii_panel);
                        ui.checkbox(&mut self.settings.show_toolbar, t.view_toolbar);
                        ui.checkbox(&mut self.settings.show_status_bar, t.view_status_bar);
                        ui.separator();
                        let mut tail = self.active_doc().tail_monitoring;
                        if ui.checkbox(&mut tail, t.view_tail_mode).changed() {
                            self.active_doc_mut().tail_monitoring = tail;
                        }
                        if ui.button(t.view_summary).clicked() {
                            self.show_summary_dialog = true;
                            ui.close_menu();
                        }
                    });

                    // ENCODING
                    ui.menu_button(t.menu_encoding, |ui| {
                        let cur = self.active_doc().encoding;
                        ui.weak(t.enc_reinterpret);
                        for &enc in FileEncoding::all() {
                            if ui.selectable_label(cur == enc, enc.label()).clicked() {
                                self.active_doc_mut().reinterpret_encoding(enc);
                                self.status_message = format!("Reinterpreted as {}", enc.label());
                                ui.close_menu();
                            }
                        }
                        ui.separator();
                        ui.menu_button(t.enc_convert_on_save, |ui| {
                            for &enc in FileEncoding::all() {
                                if ui.selectable_label(cur == enc, enc.label()).clicked() {
                                    self.active_doc_mut().convert_encoding(enc);
                                    self.status_message = format!("Converted to {}", enc.label());
                                    ui.close_menu();
                                }
                            }
                        });
                    });

                    // LANGUAGE (Syntax — Quick Popular + Auto-Detect + A-Z)
                    ui.menu_button(t.menu_language, |ui| {
                        let cur_lang = self.active_doc().language.clone();
                        if ui.button(crate::i18n::tx(cur_ui_lang, "Auto-Detect from Content")).clicked() {
                            let detected = self
                                .syntax
                                .detect_language_from_content(&self.active_doc().text);
                            self.active_doc_mut().language = detected.clone();
                            self.status_message = format!("Language: {}", detected);
                            ui.close_menu();
                        }
                        if ui.selectable_label(cur_lang == "Plain Text", "Plain Text").clicked() {
                            self.active_doc_mut().language = "Plain Text".to_string();
                            ui.close_menu();
                        }
                        ui.separator();
                        ui.menu_button(crate::i18n::tx(cur_ui_lang, "Popular Languages"), |ui| {
                            ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                                for lang in self.syntax.popular_languages() {
                                    if ui.selectable_label(cur_lang == lang, &lang).clicked() {
                                        self.active_doc_mut().language = lang;
                                        ui.close_menu();
                                    }
                                }
                            });
                        });
                        ui.separator();
                        let grouped = self.syntax.languages_by_letter();
                        for (letter, langs) in grouped {
                            ui.menu_button(letter.to_string(), |ui| {
                                for lang in langs {
                                    if ui.selectable_label(cur_lang == lang, &lang).clicked() {
                                        self.active_doc_mut().language = lang;
                                        ui.close_menu();
                                    }
                                }
                            });
                        }
                    });

                    // SETTINGS (Preferences, Style Configurator, Localization!)
                    ui.menu_button(t.menu_settings, |ui| {
                        if ui.button(t.settings_prefs).clicked() {
                            self.preferences_category
                                .get_or_insert_with(PreferencesCategory::default);
                            ui.close_menu();
                        }
                        if ui.button(t.settings_style_config).clicked() {
                            self.show_style_configurator = true;
                            ui.close_menu();
                        }
                        if ui.button(t.settings_shortcut_mapper).clicked() {
                            self.show_shortcut_mapper = true;
                            ui.close_menu();
                        }
                        ui.menu_button(t.settings_ui_lang, |ui| {
                            for &lang in UiLang::all() {
                                if ui.selectable_label(cur_ui_lang == lang, lang.label()).clicked() {
                                    switch_ui_lang = Some(lang);
                                    ui.close_menu();
                                }
                            }
                        });
                        ui.separator();
                        let cur_name = self.settings.theme_name.clone();
                        let names: Vec<String> = self.themes.iter().map(|th| th.name.clone()).collect();
                        ui.menu_button(t.settings_select_theme, |ui| {
                            for name in names {
                                if ui
                                    .selectable_label(cur_name == name, normalize_display_text(&name))
                                    .clicked()
                                {
                                    switch_theme = Some(name);
                                    ui.close_menu();
                                }
                            }
                        });
                        if ui.button(t.settings_import_theme).clicked() {
                            do_import_npp_xml = true;
                            ui.close_menu();
                        }
                    });

                    // TOOLS
                    ui.menu_button(t.menu_tools, |ui| {
                        if ui.button(t.tools_compare).clicked() {
                            self.show_compare_window = true;
                            ui.close_menu();
                        }
                        if ui.button(t.tools_hex_viewer).clicked() {
                            self.show_hex_viewer = true;
                            ui.close_menu();
                        }
                        ui.separator();
                        ui.menu_button(t.tools_json, |ui| {
                            if ui.button(crate::i18n::tx(cur_ui_lang, "Pretty Print JSON")).clicked() {
                                let src = self
                                    .active_doc()
                                    .selected_text()
                                    .unwrap_or_else(|| self.active_doc().text.clone());
                                match json_pretty(&src) {
                                    Ok(pretty) => {
                                        self.active_doc_mut().transform_selection_or_all(|_| pretty);
                                        self.status_message = "JSON formatted.".to_string();
                                    }
                                    Err(e) => self.status_message = e,
                                }
                                ui.close_menu();
                            }
                            if ui.button(crate::i18n::tx(cur_ui_lang, "Minify JSON")).clicked() {
                                let src = self
                                    .active_doc()
                                    .selected_text()
                                    .unwrap_or_else(|| self.active_doc().text.clone());
                                match json_minify(&src) {
                                    Ok(mini) => {
                                        self.active_doc_mut().transform_selection_or_all(|_| mini);
                                        self.status_message = "JSON minified.".to_string();
                                    }
                                    Err(e) => self.status_message = e,
                                }
                                ui.close_menu();
                            }
                        });
                        ui.menu_button(t.tools_xml, |ui| {
                            if ui.button(crate::i18n::tx(cur_ui_lang, "Pretty Print XML")).clicked() {
                                let src = self
                                    .active_doc()
                                    .selected_text()
                                    .unwrap_or_else(|| self.active_doc().text.clone());
                                match xml_pretty(&src) {
                                    Ok(pretty) => {
                                        self.active_doc_mut().transform_selection_or_all(|_| pretty);
                                        self.status_message = "XML formatted.".to_string();
                                    }
                                    Err(e) => self.status_message = e,
                                }
                                ui.close_menu();
                            }
                            if ui.button(crate::i18n::tx(cur_ui_lang, "Minify XML")).clicked() {
                                let src = self
                                    .active_doc()
                                    .selected_text()
                                    .unwrap_or_else(|| self.active_doc().text.clone());
                                match xml_minify(&src) {
                                    Ok(mini) => {
                                        self.active_doc_mut().transform_selection_or_all(|_| mini);
                                        self.status_message = "XML minified.".to_string();
                                    }
                                    Err(e) => self.status_message = e,
                                }
                                ui.close_menu();
                            }
                        });
                        ui.menu_button(t.tools_mime, |ui| {
                            if ui.button(crate::i18n::tx(cur_ui_lang, "Base64 Encode")).clicked() {
                                self.active_doc_mut().transform_selection_or_all(base64_encode);
                                ui.close_menu();
                            }
                            if ui.button(crate::i18n::tx(cur_ui_lang, "Base64 Decode")).clicked() {
                                let src = self
                                    .active_doc()
                                    .selected_text()
                                    .unwrap_or_else(|| self.active_doc().text.clone());
                                match base64_decode(&src) {
                                    Ok(dec) => self.active_doc_mut().transform_selection_or_all(|_| dec),
                                    Err(e) => self.status_message = e,
                                }
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button(crate::i18n::tx(cur_ui_lang, "URL Encode")).clicked() {
                                self.active_doc_mut().transform_selection_or_all(url_encode);
                                ui.close_menu();
                            }
                            if ui.button(crate::i18n::tx(cur_ui_lang, "URL Decode")).clicked() {
                                let src = self
                                    .active_doc()
                                    .selected_text()
                                    .unwrap_or_else(|| self.active_doc().text.clone());
                                match url_decode(&src) {
                                    Ok(dec) => self.active_doc_mut().transform_selection_or_all(|_| dec),
                                    Err(e) => self.status_message = e,
                                }
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button(crate::i18n::tx(cur_ui_lang, "ASCII -> HEX")).clicked() {
                                self.active_doc_mut().transform_selection_or_all(ascii_to_hex);
                                ui.close_menu();
                            }
                            if ui.button(crate::i18n::tx(cur_ui_lang, "HEX -> ASCII")).clicked() {
                                let src = self
                                    .active_doc()
                                    .selected_text()
                                    .unwrap_or_else(|| self.active_doc().text.clone());
                                match hex_to_ascii(&src) {
                                    Ok(dec) => self.active_doc_mut().transform_selection_or_all(|_| dec),
                                    Err(e) => self.status_message = e,
                                }
                                ui.close_menu();
                            }
                        });
                        ui.menu_button(t.tools_hash, |ui| {
                            if ui.button(crate::i18n::tx(cur_ui_lang, "Copy SHA-256")).clicked() {
                                let src = self
                                    .active_doc()
                                    .selected_text()
                                    .unwrap_or_else(|| self.active_doc().text.clone());
                                let h = sha256_hex(&src);
                                self.copy_to_clipboard(&h);
                                self.status_message = format!("SHA-256 copied: {}", h);
                                ui.close_menu();
                            }
                            if ui.button(crate::i18n::tx(cur_ui_lang, "Copy MD5")).clicked() {
                                let src = self
                                    .active_doc()
                                    .selected_text()
                                    .unwrap_or_else(|| self.active_doc().text.clone());
                                let h = md5_hex(&src);
                                self.copy_to_clipboard(&h);
                                self.status_message = format!("MD5 copied: {}", h);
                                ui.close_menu();
                            }
                        });
                    });

                    // MACRO
                    ui.menu_button(t.menu_macro, |ui| {
                        if !self.macro_engine.recording {
                            if ui.button(t.macro_start).clicked() {
                                self.macro_engine.start_recording();
                                self.pending_editor_focus = true;
                                self.status_message = "Macro recording started...".to_string();
                                ui.close_menu();
                            }
                        } else if ui.button(t.macro_stop).clicked() {
                            self.macro_engine.stop_recording();
                            self.pending_editor_focus = true;
                            self.status_message = format!(
                                "Macro recording stopped ({} steps).",
                                self.macro_engine.current.len()
                            );
                            ui.close_menu();
                        }
                        if ui.button(t.macro_play).clicked() {
                            self.action_playback_macro(1, false);
                            self.pending_editor_focus = true;
                            ui.close_menu();
                        }
                        if ui.button(t.macro_multi).clicked() {
                            self.show_macro_dialog = true;
                            ui.close_menu();
                        }
                    });

                    // RUN
                    ui.menu_button(t.menu_run, |ui| {
                        if ui.button(t.run_cmd).clicked() {
                            self.show_run_dialog = true;
                            ui.close_menu();
                        }
                        if ui.button(t.run_console).clicked() {
                            self.show_run_console = !self.show_run_console;
                            self.bottom_dock_is_search = false;
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("python3 \"$(FULL_CURRENT_PATH)\"").clicked() {
                            self.run_command_input = "python3 \"$(FULL_CURRENT_PATH)\"".to_string();
                            self.execute_run_command();
                            ui.close_menu();
                        }
                        if ui.button("bash \"$(FULL_CURRENT_PATH)\"").clicked() {
                            self.run_command_input = "bash \"$(FULL_CURRENT_PATH)\"".to_string();
                            self.execute_run_command();
                            ui.close_menu();
                        }
                    });

                    // HELP
                    ui.menu_button(t.menu_help, |ui| {
                        let lang = self.ui_lang();
                        if ui
                            .button(crate::i18n::tx(lang, "Check for Updates..."))
                            .clicked()
                        {
                            self.start_update_check(false);
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button(t.help_about).clicked() {
                            self.show_about_dialog = true;
                            ui.close_menu();
                        }
                    });
                });
            });

        if let Some(lang) = switch_ui_lang {
            self.set_ui_lang(lang);
        }
        if let Some(name) = switch_theme {
            self.select_theme_by_name(&name, ctx);
        }
        if do_import_npp_xml {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Notepad++ Theme XML", &["xml"])
                .pick_file()
            {
                if let Ok(xml) = std::fs::read_to_string(&path) {
                    let name = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("ImportedTheme")
                        .to_string();
                    match NppTheme::from_npp_xml(name.clone(), &xml) {
                        Ok(theme) => {
                            let _ = save_theme_xml(&theme, None);
                            self.install_or_replace_theme(theme, ctx);
                            self.status_message = format!("Imported Notepad++ theme '{}'", name);
                        }
                        Err(e) => self.status_message = e,
                    }
                }
            }
        }
    }

    // ---- Sleek Vector Icon Toolbar ----

    fn render_toolbar(&mut self, ctx: &egui::Context) {
        if !self.settings.show_toolbar || self.distraction_free {
            return;
        }
        let tr = self.t();
        let t = self.active_theme().clone();
        let fg = t.status_fg.to_color32();
        let accent = t.tab_accent.to_color32();
        let border = t.border_color.to_color32();

        let mut switch_theme: Option<String> = None;

        egui::TopBottomPanel::top("toolbar_panel")
            .frame(
                egui::Frame::none()
                    .fill(t.toolbar_bg.to_color32())
                    .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                    .stroke(Stroke::new(0.5_f32, border)),
            )
            .exact_height(32.0)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;

                    if toolbar_icon_btn(ui, IconKind::NewFile, false, accent, fg, tr.file_new).clicked() {
                        self.new_tab();
                    }
                    if toolbar_icon_btn(ui, IconKind::OpenFolder, false, accent, fg, tr.file_open).clicked() {
                        self.open_file_dialog();
                    }
                    if toolbar_icon_btn(ui, IconKind::Save, false, accent, fg, tr.file_save).clicked() {
                        self.save_active(false, false);
                    }
                    if toolbar_icon_btn(ui, IconKind::SaveAll, false, accent, fg, tr.file_save_all).clicked() {
                        self.save_all();
                    }
                    toolbar_sep(ui, border);

                    if toolbar_icon_btn(ui, IconKind::Undo, false, accent, fg, tr.edit_undo).clicked() {
                        self.active_doc_mut().undo();
                    }
                    if toolbar_icon_btn(ui, IconKind::Redo, false, accent, fg, tr.edit_redo).clicked() {
                        self.active_doc_mut().redo();
                    }
                    if toolbar_icon_btn(ui, IconKind::Cut, false, accent, fg, tr.edit_cut).clicked() {
                        if let Some(sel) = self.active_doc().selected_text() {
                            self.copy_to_clipboard(&sel);
                            self.active_doc_mut().replace_selection_or_insert("");
                        }
                    }
                    if toolbar_icon_btn(ui, IconKind::Copy, false, accent, fg, tr.edit_copy).clicked() {
                        if let Some(sel) = self.active_doc().selected_text() {
                            self.copy_to_clipboard(&sel);
                        }
                    }
                    if toolbar_icon_btn(ui, IconKind::Paste, false, accent, fg, tr.edit_paste).clicked() {
                        self.paste_from_clipboard();
                    }
                    toolbar_sep(ui, border);

                    if toolbar_icon_btn(ui, IconKind::Find, self.show_find_dialog && self.find_tab == FindDialogTab::Find, accent, fg, tr.search_find).clicked() {
                        self.open_find_dialog(FindDialogTab::Find);
                    }
                    if toolbar_icon_btn(ui, IconKind::Replace, self.show_find_dialog && self.find_tab == FindDialogTab::Replace, accent, fg, tr.search_replace).clicked() {
                        self.open_find_dialog(FindDialogTab::Replace);
                    }
                    if toolbar_icon_btn(ui, IconKind::FindInFiles, self.show_find_dialog && self.find_tab == FindDialogTab::FindInFiles, accent, fg, tr.search_find_in_files).clicked() {
                        self.open_find_dialog(FindDialogTab::FindInFiles);
                    }
                    toolbar_sep(ui, border);

                    if toolbar_icon_btn(ui, IconKind::WordWrap, self.settings.word_wrap, accent, fg, tr.view_word_wrap).clicked() {
                        self.settings.word_wrap = !self.settings.word_wrap;
                    }
                    if toolbar_icon_btn(ui, IconKind::ShowSymbols, self.settings.show_whitespace, accent, fg, tr.view_show_ws).clicked() {
                        self.settings.show_whitespace = !self.settings.show_whitespace;
                    }
                    if toolbar_icon_btn(ui, IconKind::ZoomIn, false, accent, fg, tr.view_zoom_in).clicked() {
                        self.settings.font_size = (self.settings.font_size + 1.0).min(36.0);
                    }
                    if toolbar_icon_btn(ui, IconKind::ZoomOut, false, accent, fg, tr.view_zoom_out).clicked() {
                        self.settings.font_size = (self.settings.font_size - 1.0).max(8.0);
                    }
                    toolbar_sep(ui, border);

                    if toolbar_icon_btn(
                        ui,
                        IconKind::SplitView,
                        self.is_split(),
                        accent,
                        fg,
                        self.tx("Split Right (Left / Right)"),
                    )
                    .clicked()
                    {
                        self.split_active_pane(SplitDir::Horizontal, true);
                    }
                    if toolbar_icon_btn(
                        ui,
                        IconKind::SplitVertical,
                        self.is_split(),
                        accent,
                        fg,
                        self.tx("Split Down (Top / Bottom)"),
                    )
                    .clicked()
                    {
                        self.split_active_pane(SplitDir::Vertical, true);
                    }
                    ui.menu_button(
                        RichText::new(if self.is_split() {
                            format!("{}▾", self.panes.len())
                        } else {
                            "⊞▾".to_string()
                        })
                        .size(11.5)
                        .color(if self.is_split() { accent } else { fg }),
                        |ui| {
                            if ui.button(self.tx("Single View (1)")).clicked() {
                                self.apply_split_preset(SplitPreset::Single);
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button(self.tx("Left / Right (2)")).clicked() {
                                self.apply_split_preset(SplitPreset::TwoHorizontal);
                                ui.close_menu();
                            }
                            if ui.button(self.tx("Top / Bottom (2)")).clicked() {
                                self.apply_split_preset(SplitPreset::TwoVertical);
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button(self.tx("3 Columns (3)")).clicked() {
                                self.apply_split_preset(SplitPreset::ThreeColumns);
                                ui.close_menu();
                            }
                            if ui.button(self.tx("Left 1 + Right 2 (3)")).clicked() {
                                self.apply_split_preset(SplitPreset::LeftOneRightTwo);
                                ui.close_menu();
                            }
                            if ui.button(self.tx("Top 1 + Bottom 2 (3)")).clicked() {
                                self.apply_split_preset(SplitPreset::TopOneBottomTwo);
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button(self.tx("2x2 Grid (4)")).clicked() {
                                self.apply_split_preset(SplitPreset::Grid2x2);
                                ui.close_menu();
                            }
                            if self.is_split() {
                                ui.separator();
                                if ui.button(self.tx("Flip Split Direction (H <-> V)")).clicked() {
                                    self.flip_split_direction();
                                    ui.close_menu();
                                }
                                if ui.button(self.tx("Reset Split Sizes")).clicked() {
                                    self.reset_split_ratios();
                                    ui.close_menu();
                                }
                                if ui.button(self.tx("Close Active Pane")).clicked() {
                                    let pid = self.active_pane_id;
                                    self.close_pane(pid);
                                    ui.close_menu();
                                }
                            }
                        },
                    );
                    if toolbar_icon_btn(ui, IconKind::CompareDiff, self.show_compare_window, accent, fg, tr.tools_compare).clicked() {
                        self.show_compare_window = !self.show_compare_window;
                    }
                    if toolbar_icon_btn(ui, IconKind::MarkdownPreview, self.show_markdown_preview, accent, fg, tr.view_md_preview).clicked() {
                        self.show_markdown_preview = !self.show_markdown_preview;
                        if self.show_markdown_preview {
                            self.show_wysiwyg = false;
                        }
                    }
                    if toolbar_icon_btn(ui, IconKind::Wysiwyg, self.show_wysiwyg, accent, fg, tr.view_md_wysiwyg).clicked() {
                        self.show_wysiwyg = !self.show_wysiwyg;
                        if self.show_wysiwyg {
                            self.show_markdown_preview = false;
                        }
                    }
                    toolbar_sep(ui, border);

                    if toolbar_icon_btn(ui, IconKind::FolderTree, self.settings.show_folder_panel, accent, fg, tr.view_folder_panel).clicked() {
                        self.settings.show_folder_panel = !self.settings.show_folder_panel;
                    }
                    if toolbar_icon_btn(ui, IconKind::FunctionList, self.settings.show_function_list, accent, fg, tr.view_func_list).clicked() {
                        self.settings.show_function_list = !self.settings.show_function_list;
                    }
                    if toolbar_icon_btn(ui, IconKind::Minimap, self.settings.show_minimap, accent, fg, tr.view_minimap).clicked() {
                        self.settings.show_minimap = !self.settings.show_minimap;
                    }
                    toolbar_sep(ui, border);

                    if self.macro_engine.recording {
                        if toolbar_icon_btn(ui, IconKind::MacroStop, true, Color32::from_rgb(230, 72, 72), fg, tr.macro_stop).clicked() {
                            self.macro_engine.stop_recording();
                            self.pending_editor_focus = true;
                        }
                    } else if toolbar_icon_btn(ui, IconKind::MacroRecord, false, accent, fg, tr.macro_start).clicked() {
                        self.macro_engine.start_recording();
                        self.pending_editor_focus = true;
                    }
                    if toolbar_icon_btn(ui, IconKind::MacroPlay, false, accent, fg, tr.macro_play).clicked() {
                        self.action_playback_macro(1, false);
                        self.pending_editor_focus = true;
                    }
                    toolbar_sep(ui, border);

                    if toolbar_icon_btn(ui, IconKind::Palette, self.show_style_configurator, accent, fg, tr.settings_style_config).clicked() {
                        self.show_style_configurator = !self.show_style_configurator;
                    }
                    let toggle_icon = if t.is_dark { IconKind::ThemeSun } else { IconKind::ThemeMoon };
                    if toolbar_icon_btn(ui, toggle_icon, false, accent, fg, tr.settings_select_theme).clicked() {
                        switch_theme = Some(if t.is_dark {
                            "Default (stylers.xml)".to_string()
                        } else {
                            "DarkModeDefault".to_string()
                        });
                    }
                });
            });

        if let Some(name) = switch_theme {
            self.select_theme_by_name(&name, ctx);
        }
    }

    // ---- Sleek Flat Interactive Status Bar ----

    fn render_status_bar(&mut self, ctx: &egui::Context) {
        if !self.settings.show_status_bar || self.distraction_free {
            return;
        }
        let tr = self.t();
        let t = self.active_theme().clone();
        let (lang, bytes, lines, ln, col, pos, sel_len, eol, enc, ro, tail) = {
            let d = self.active_doc();
            let (ln, col, pos) = d.display_cursor_line_col();
            let sel_len = if d.is_large_file() {
                d.large_window_selection
                    .map(|(a, b)| b.saturating_sub(a))
                    .unwrap_or(0)
            } else {
                d.selected_text().map(|s| s.chars().count()).unwrap_or(0)
            };
            (
                d.language.clone(),
                d.text.len(),
                d.display_line_count(),
                ln,
                col,
                pos,
                sel_len,
                d.eol,
                d.encoding,
                d.read_only,
                d.tail_monitoring,
            )
        };
        let zoom_pct = ((self.settings.font_size / 13.5) * 100.0).round() as i32;
        let fg = t.status_fg.to_color32();
        let muted = t.text_muted.to_color32();
        let border = t.border_color.to_color32();

        egui::TopBottomPanel::bottom("status_bar_panel")
            .frame(
                egui::Frame::none()
                    .fill(t.status_bg.to_color32())
                    .inner_margin(egui::Margin::symmetric(10.0, 3.0))
                    .stroke(Stroke::new(0.5_f32, border)),
            )
            .exact_height(24.0)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;

                    ui.menu_button(RichText::new(&lang).size(11.5).strong().color(fg), |ui| {
                        ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                            for l in self.syntax.available_languages() {
                                if ui.selectable_label(lang == l, &l).clicked() {
                                    self.active_doc_mut().language = l;
                                    ui.close_menu();
                                }
                            }
                        });
                    });
                    status_sep(ui, border);

                    ui.label(
                        RichText::new(format!("{}: {}   {}: {}", tr.status_length, bytes, tr.status_lines, lines))
                            .size(11.5)
                            .color(fg),
                    );
                    status_sep(ui, border);

                    if ui
                        .add(
                            egui::Label::new(
                                RichText::new(format!("Ln: {}   Col: {}   Pos: {}   Sel: {}", ln, col, pos, sel_len))
                                    .size(11.5)
                                    .color(fg),
                            )
                            .sense(Sense::click()),
                        )
                        .on_hover_text(tr.search_goto)
                        .clicked()
                    {
                        self.show_goto_dialog = true;
                    }
                    status_sep(ui, border);

                    ui.menu_button(RichText::new(eol.short_label()).size(11.5).color(fg), |ui| {
                        for mode in [EolMode::CrLf, EolMode::Lf, EolMode::Cr] {
                            if ui.selectable_label(eol == mode, mode.label()).clicked() {
                                self.active_doc_mut().set_eol(mode);
                                ui.close_menu();
                            }
                        }
                    });
                    status_sep(ui, border);

                    ui.menu_button(RichText::new(enc.short_label()).size(11.5).color(fg), |ui| {
                        for &e in FileEncoding::all() {
                            if ui.selectable_label(enc == e, e.label()).clicked() {
                                self.active_doc_mut().convert_encoding(e);
                                ui.close_menu();
                            }
                        }
                    });
                    status_sep(ui, border);

                    if ui
                        .add(
                            egui::Label::new(RichText::new(format!("{}%", zoom_pct)).size(11.5).color(fg))
                                .sense(Sense::click()),
                        )
                        .on_hover_text(tr.view_zoom_reset)
                        .clicked()
                    {
                        self.settings.font_size = 13.5;
                    }

                    if ro {
                        status_sep(ui, border);
                        ui.label(RichText::new("RO").size(11.5).strong().color(Color32::from_rgb(235, 165, 50)));
                    }
                    if tail {
                        status_sep(ui, border);
                        ui.label(RichText::new("TAIL").size(11.5).strong().color(Color32::from_rgb(70, 190, 245)));
                    }
                    if self.macro_engine.recording {
                        status_sep(ui, border);
                        ui.label(RichText::new("REC").size(11.5).strong().color(Color32::from_rgb(235, 75, 75)));
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Label::new(
                                    RichText::new(normalize_display_text(&self.settings.theme_name))
                                        .size(11.5)
                                        .color(t.tab_accent.to_color32()),
                                )
                                .sense(Sense::click()),
                            )
                            .on_hover_text(tr.settings_style_config)
                            .clicked()
                        {
                            self.show_style_configurator = true;
                        }
                        status_sep(ui, border);
                        // Quick UI Language switcher right in status bar too!
                        let cur_lang = self.ui_lang();
                        let mut pick_lang: Option<UiLang> = None;
                        ui.menu_button(RichText::new(cur_lang.label().split(' ').next().unwrap_or("KO")).size(11.5).color(fg), |ui| {
                            for &l in UiLang::all() {
                                if ui.selectable_label(cur_lang == l, l.label()).clicked() {
                                    pick_lang = Some(l);
                                    ui.close_menu();
                                }
                            }
                        });
                        if let Some(l) = pick_lang {
                            self.set_ui_lang(l);
                        }
                        status_sep(ui, border);
                        ui.label(
                            RichText::new(normalize_display_text(&self.status_message))
                                .size(11.5)
                                .color(muted),
                        );
                    });
                });
            });
    }

    // ---- Seamless Tab Bar + Full-Height Editor View Pane ----

    fn render_view_pane(&mut self, ui: &mut egui::Ui, pane_id: usize) {
        let Some(pane_pos) = self.pane_index(pane_id) else {
            return;
        };
        let theme = self.active_theme().clone();
        let border = theme.border_color.to_color32();
        let accent = theme.tab_accent.to_color32();
        let is_split_now = self.is_split();

        // 1. Custom-Painted Connected Tab Bar (Zero double-blue pills!)
        let ui_lang = self.ui_lang();
        let mut clicked_tab: Option<usize> = None;
        let mut close_tab_idx: Option<usize> = None;
        let mut ctx_action: Option<(usize, &'static str)> = None;
        let mut reorder_swap: Option<(usize, usize)> = None;
        let active_drag = self.tab_drag;
        let mut next_drag = active_drag;

        egui::Frame::none()
            .fill(theme.tab_bar_bg.to_color32())
            .inner_margin(egui::Margin {
                left: 6.0,
                right: 6.0,
                top: 4.0,
                bottom: 0.0,
            })
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                let docs = &self.panes[pane_pos].docs;
                let active_idx = self.panes[pane_pos].active;
                let is_focused_view = self.active_pane_id == pane_id;

                ui.horizontal(|ui| {
                    let controls_w = if is_split_now { 76.0 } else { 52.0 };
                    let tabs_max_w = (ui.available_width() - controls_w).max(60.0);

                ScrollArea::horizontal()
                    .id_salt(("tabs_pane", pane_id))
                    .max_width(tabs_max_w)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            for (i, doc) in docs.iter().enumerate() {
                                let selected = i == active_idx;
                                let title = normalize_display_text(&doc.title);
                                let title_str = if doc.pinned {
                                    format!("[P] {}", title)
                                } else if doc.read_only {
                                    format!("[RO] {}", title)
                                } else {
                                    title.into_owned()
                                };
                                let title_w = (title_str.chars().count() as f32 * 7.4).clamp(52.0, 200.0);
                                let tab_w = title_w + (if doc.is_dirty { 14.0 } else { 0.0 }) + (if doc.pinned { 18.0 } else { 32.0 });
                                let tab_h = 27.0;

                                let (rect, resp) = ui.allocate_exact_size(vec2(tab_w, tab_h), Sense::click_and_drag());
                                if resp.drag_started() {
                                    next_drag = Some((pane_id, i));
                                }
                                if let Some((drag_pane, drag_idx)) = active_drag {
                                    if drag_pane == pane_id && drag_idx != i {
                                        if let Some(hp) = ui.ctx().pointer_hover_pos() {
                                            if rect.contains(hp) && ui.ctx().input(|inp| inp.pointer.primary_down()) {
                                                reorder_swap = Some((drag_idx, i));
                                                next_drag = Some((pane_id, i));
                                            }
                                        }
                                    }
                                }
                                if resp.drag_stopped() {
                                    next_drag = None;
                                }
                                let p = ui.painter();

                                let bg = if selected {
                                    theme.tab_active_bg.to_color32()
                                } else if resp.hovered() {
                                    theme.tab_inactive_bg.blend(theme.tab_active_bg, 0.55).to_color32()
                                } else {
                                    theme.tab_inactive_bg.to_color32()
                                };

                                // Tab body
                                p.rect_filled(
                                    rect,
                                    egui::Rounding {
                                        nw: 4.0,
                                        ne: 4.0,
                                        sw: 0.0,
                                        se: 0.0,
                                    },
                                    bg,
                                );

                                // Subtle side/top borders
                                p.line_segment([rect.left_bottom(), rect.left_top()], Stroke::new(1.0_f32, border));
                                p.line_segment([rect.right_top(), rect.right_bottom()], Stroke::new(1.0_f32, border));
                                if selected {
                                    // Iconic Notepad++ active tab top accent bar!
                                    let bar_col = if is_focused_view {
                                        accent
                                    } else {
                                        theme.text_muted.to_color32()
                                    };
                                    p.rect_filled(
                                        Rect::from_min_max(rect.left_top(), pos2(rect.right(), rect.top() + 2.5)),
                                        egui::Rounding {
                                            nw: 4.0,
                                            ne: 4.0,
                                            sw: 0.0,
                                            se: 0.0,
                                        },
                                        bar_col,
                                    );
                                } else {
                                    p.line_segment([rect.left_top(), rect.right_top()], Stroke::new(1.0_f32, border));
                                    p.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0_f32, border));
                                }

                                // Dirty dot
                                let mut text_x = rect.left() + 10.0;
                                if doc.is_dirty {
                                    p.circle_filled(
                                        pos2(text_x + 3.0, rect.center().y),
                                        3.2,
                                        Color32::from_rgb(235, 115, 75),
                                    );
                                    text_x += 12.0;
                                }

                                // Title text
                                let txt_col = if selected {
                                    theme.editor_fg.to_color32()
                                } else {
                                    theme.text_muted.to_color32()
                                };
                                p.text(
                                    pos2(text_x, rect.center().y),
                                    Align2::LEFT_CENTER,
                                    &title_str,
                                    FontId::proportional(12.2),
                                    txt_col,
                                );

                                // Close 'x' hotspot
                                let close_rect = Rect::from_center_size(
                                    pos2(rect.right() - 12.0, rect.center().y),
                                    vec2(15.0, 15.0),
                                );
                                let ptr_in_close = resp
                                    .hover_pos()
                                    .map(|hp| close_rect.contains(hp))
                                    .unwrap_or(false);

                                if !doc.pinned {
                                    if ptr_in_close {
                                        p.rect_filled(
                                            close_rect,
                                            3.0,
                                            Color32::from_rgba_unmultiplied(220, 80, 80, 55),
                                        );
                                    }
                                    let x_col = if ptr_in_close {
                                        Color32::from_rgb(235, 95, 95)
                                    } else {
                                        theme.text_muted.to_color32()
                                    };
                                    paint_icon(
                                        p,
                                        close_rect.shrink(3.5),
                                        IconKind::CloseSmall,
                                        x_col,
                                        accent,
                                    );
                                }

                                if resp.middle_clicked() && !doc.pinned {
                                    close_tab_idx = Some(i);
                                }
                                if resp.clicked() {
                                    if !doc.pinned && ptr_in_close {
                                        close_tab_idx = Some(i);
                                    } else {
                                        clicked_tab = Some(i);
                                    }
                                }

                                resp.context_menu(|ui| {
                                    if ui.button(crate::i18n::tx(ui_lang, "Close")).clicked() {
                                        ctx_action = Some((i, "close"));
                                        ui.close_menu();
                                    }
                                    if ui.button(crate::i18n::tx(ui_lang, "Close All BUT This")).clicked() {
                                        ctx_action = Some((i, "close_others"));
                                        ui.close_menu();
                                    }
                                    if ui.button(crate::i18n::tx(ui_lang, "Close Tabs to the Right")).clicked() {
                                        ctx_action = Some((i, "close_right"));
                                        ui.close_menu();
                                    }
                                    if ui.button(crate::i18n::tx(ui_lang, "Close Tabs to the Left")).clicked() {
                                        ctx_action = Some((i, "close_left"));
                                        ui.close_menu();
                                    }
                                    ui.separator();
                                    if ui
                                        .button(if doc.pinned {
                                            crate::i18n::tx(ui_lang, "Unpin Tab")
                                        } else {
                                            crate::i18n::tx(ui_lang, "Pin Tab")
                                        })
                                        .clicked()
                                    {
                                        ctx_action = Some((i, "pin"));
                                        ui.close_menu();
                                    }
                                    if ui.button(crate::i18n::tx(ui_lang, "Split Right (Left / Right)")).clicked() {
                                        ctx_action = Some((i, "split_right"));
                                        ui.close_menu();
                                    }
                                    if ui.button(crate::i18n::tx(ui_lang, "Split Down (Top / Bottom)")).clicked() {
                                        ctx_action = Some((i, "split_down"));
                                        ui.close_menu();
                                    }
                                    if ui.button(crate::i18n::tx(ui_lang, "Move to Other View")).clicked() {
                                        ctx_action = Some((i, "move_view"));
                                        ui.close_menu();
                                    }
                                    if ui.button(crate::i18n::tx(ui_lang, "Clone to Other View")).clicked() {
                                        ctx_action = Some((i, "clone_view"));
                                        ui.close_menu();
                                    }
                                    if doc.path.is_some() {
                                        ui.separator();
                                        if ui.button(crate::i18n::tx(ui_lang, "Reveal in Finder")).clicked() {
                                            ctx_action = Some((i, "finder"));
                                            ui.close_menu();
                                        }
                                        if ui.button(crate::i18n::tx(ui_lang, "Copy Full Path")).clicked() {
                                            ctx_action = Some((i, "copy_path"));
                                            ui.close_menu();
                                        }
                                    }
                                });
                            }

                            // New Tab '+' button
                            let (plus_r, plus_resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                            if plus_resp.hovered() {
                                ui.painter().rect_filled(
                                    plus_r,
                                    4.0,
                                    theme.editor_fg.to_color32_alpha(24),
                                );
                            }
                            paint_icon(
                                ui.painter(),
                                Rect::from_center_size(plus_r.center(), vec2(11.0, 11.0)),
                                IconKind::PlusSmall,
                                theme.text_muted.to_color32(),
                                accent,
                            );
                            if plus_resp
                                .on_hover_text(format!("{} (⌘ N)", crate::i18n::tx(ui_lang, "New Tab")))
                                .clicked()
                            {
                                ctx_action = Some((0, "new_tab"));
                            }
                        });
                    });

                    // Per-pane quick split controls (Split Right, Split Down, Close Pane)
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        let muted_col = theme.text_muted.to_color32();
                        if is_split_now {
                            let (cr, cresp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                            if cresp.hovered() {
                                ui.painter().rect_filled(
                                    cr,
                                    4.0,
                                    Color32::from_rgba_unmultiplied(220, 80, 80, 48),
                                );
                            }
                            paint_icon(
                                ui.painter(),
                                Rect::from_center_size(cr.center(), vec2(10.0, 10.0)),
                                IconKind::CloseSmall,
                                if cresp.hovered() {
                                    Color32::from_rgb(235, 95, 95)
                                } else {
                                    muted_col
                                },
                                accent,
                            );
                            if cresp
                                .on_hover_text(crate::i18n::tx(ui_lang, "Close Pane"))
                                .clicked()
                            {
                                ctx_action = Some((0, "close_pane"));
                            }
                        }

                        let (dr, dresp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                        if dresp.hovered() {
                            ui.painter().rect_filled(
                                dr,
                                4.0,
                                theme.editor_fg.to_color32_alpha(24),
                            );
                        }
                        paint_icon(
                            ui.painter(),
                            Rect::from_center_size(dr.center(), vec2(12.0, 12.0)),
                            IconKind::SplitVertical,
                            if dresp.hovered() { accent } else { muted_col },
                            accent,
                        );
                        if dresp
                            .on_hover_text(crate::i18n::tx(ui_lang, "Split Down (Top / Bottom)"))
                            .clicked()
                        {
                            ctx_action = Some((0, "split_down_pane"));
                        }

                        let (rr, rresp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                        if rresp.hovered() {
                            ui.painter().rect_filled(
                                rr,
                                4.0,
                                theme.editor_fg.to_color32_alpha(24),
                            );
                        }
                        paint_icon(
                            ui.painter(),
                            Rect::from_center_size(rr.center(), vec2(12.0, 12.0)),
                            IconKind::SplitView,
                            if rresp.hovered() { accent } else { muted_col },
                            accent,
                        );
                        if rresp
                            .on_hover_text(crate::i18n::tx(ui_lang, "Split Right (Left / Right)"))
                            .clicked()
                        {
                            ctx_action = Some((0, "split_right_pane"));
                        }
                    });
                });
            });

        self.tab_drag = if ui.ctx().input(|i| i.pointer.primary_down()) {
            next_drag
        } else {
            None
        };
        if let Some((from, to)) = reorder_swap {
            if let Some(pane) = self.pane_by_id_mut(pane_id) {
                if from < pane.docs.len() && to < pane.docs.len() {
                    let item = pane.docs.remove(from);
                    pane.docs.insert(to, item);
                    if pane.active == from {
                        pane.active = to;
                    } else if from < pane.active && pane.active <= to {
                        pane.active -= 1;
                    } else if to <= pane.active && pane.active < from {
                        pane.active += 1;
                    }
                }
            }
        }
        if let Some(i) = clicked_tab {
            self.focus_doc(pane_id, i);
        }
        if let Some(i) = close_tab_idx {
            self.close_tab(pane_id, i);
            return;
        }
        if let Some((i, act)) = ctx_action {
            match act {
                "new_tab" => {
                    self.active_pane_id = pane_id;
                    self.new_tab();
                }
                "close" => self.close_tab(pane_id, i),
                "close_others" => {
                    self.focus_doc(pane_id, i);
                    self.close_all(true, false);
                }
                "close_right" => self.close_tabs_side(pane_id, i, true),
                "close_left" => self.close_tabs_side(pane_id, i, false),
                "pin" => {
                    if let Some(pane) = self.pane_by_id_mut(pane_id) {
                        if let Some(d) = pane.docs.get_mut(i) {
                            d.pinned = !d.pinned;
                        }
                    }
                }
                "split_right" => {
                    self.focus_doc(pane_id, i);
                    self.split_pane(pane_id, SplitDir::Horizontal, true);
                }
                "split_down" => {
                    self.focus_doc(pane_id, i);
                    self.split_pane(pane_id, SplitDir::Vertical, true);
                }
                "split_right_pane" => {
                    self.split_pane(pane_id, SplitDir::Horizontal, true);
                }
                "split_down_pane" => {
                    self.split_pane(pane_id, SplitDir::Vertical, true);
                }
                "close_pane" => {
                    self.close_pane(pane_id);
                }
                "move_view" => {
                    self.focus_doc(pane_id, i);
                    self.move_to_other_view(false);
                }
                "clone_view" => {
                    self.focus_doc(pane_id, i);
                    self.move_to_other_view(true);
                }
                "finder" => {
                    if let Some(p) = self
                        .pane_by_id(pane_id)
                        .and_then(|pane| pane.docs.get(i))
                        .and_then(|d| d.path.as_ref())
                    {
                        macos_bridge::reveal_in_finder(p);
                    }
                }
                "copy_path" => {
                    let p_opt = self
                        .pane_by_id(pane_id)
                        .and_then(|pane| pane.docs.get(i))
                        .and_then(|d| d.path.as_ref())
                        .map(|p| p.display().to_string());
                    if let Some(ps) = p_opt {
                        self.copy_to_clipboard(&ps);
                    }
                }
                _ => {}
            }
            return;
        }

        // 2. Full-Height Seamless Editor Canvas + Flush Gutter
        let Some(pane_pos) = self.pane_index(pane_id) else {
            return;
        };
        let docs_len = self.panes[pane_pos].docs.len();
        if docs_len == 0 {
            return;
        }
        let doc_idx = self.panes[pane_pos].active.min(docs_len - 1);

        let is_large = self.panes[pane_pos].docs[doc_idx].is_large_file();
        if self.show_wysiwyg && pane_id == self.active_pane_id && !is_large {
            let ui_lang = self.ui_lang();
            let doc_id = self.panes[pane_pos].docs[doc_idx].id;
            let doc_title = self.panes[pane_pos].docs[doc_idx].title.clone();
            let act = render_wysiwyg_editor(
                ui,
                &mut self.panes[pane_pos].docs[doc_idx],
                &mut self.wysiwyg,
                &theme,
                &self.syntax,
                &self.cached_syn_theme,
                ui_lang,
            );
            if act.modified {
                self.backup_dirty = true;
                self.last_edit_at = Some(Instant::now());
                let clone_group = self.panes[pane_pos].docs[doc_idx].clone_group;
                let new_text = self.panes[pane_pos].docs[doc_idx].text.clone();
                self.sync_cloned_document(doc_id, clone_group, &new_text);
            }
            if act.copied_rich {
                self.status_message = "Copied rich text (RTF) to clipboard".to_string();
            }
            if act.switch_to_source {
                self.show_wysiwyg = false;
                self.pending_editor_focus = true;
            }
            if act.export_html {
                let src_text = self.panes[pane_pos].docs[doc_idx].text.clone();
                let html = export_markdown_mermaid_html(&src_text, &doc_title, &theme);
                if let Some(p) = rfd::FileDialog::new()
                    .set_file_name(format!("{}.preview.html", doc_title))
                    .save_file()
                {
                    if std::fs::write(&p, html).is_ok() {
                        self.status_message = format!("Exported HTML to {}", p.display());
                    }
                }
            }
            return;
        }
        if is_large {
            self.render_large_file_pane(ui, pane_id, doc_idx, &theme, border, accent);
            return;
        }

        let font_size = self.settings.font_size;
        let word_wrap = self.settings.word_wrap;
        let show_lines = self.settings.show_line_numbers;
        let show_ws = self.settings.show_whitespace;
        let show_eol = self.settings.show_eol;
        let show_edge = self.settings.show_edge_line && !self.show_markdown_preview;
        let show_indent_guide = self.settings.show_indent_guide;
        let edge_col = self.settings.edge_column;
        let highlight_cur_line = self.settings.highlight_current_line;
        let smart_hl = self.settings.smart_highlighting;
        let tab_width = self.settings.tab_width;
        let use_spaces = self.settings.replace_tab_by_space;
        let auto_indent = self.settings.auto_indent;
        let auto_close = self.settings.auto_close_brackets;
        let sync_scroll = self.settings.sync_vertical_scroll && self.is_split();

        let (
            doc_id,
            clone_group,
            language,
            overlays,
            line_count,
            cur_line_1,
            bookmarks,
            fold_regions,
            folded_starts,
            read_only,
            eol_badge,
            pending_scroll_line,
            max_line_chars,
        ) = {
            let doc = &self.panes[pane_pos].docs[doc_idx];
            let max_c = doc
                .text
                .split('\n')
                .take(400)
                .map(|l| l.chars().count())
                .max()
                .unwrap_or(80);
            let heavy_skip = doc.text.len() > 200_000;
            (
                doc.id,
                doc.clone_group,
                doc.language.clone(),
                if heavy_skip { Vec::new() } else { doc.collect_overlays(smart_hl) },
                doc.line_count(),
                doc.cursor_line_col().0,
                doc.bookmarks.clone(),
                if heavy_skip { Vec::new() } else { doc.compute_fold_regions() },
                doc.folded_starts.clone(),
                doc.read_only,
                doc.eol.short_label(),
                doc.pending_scroll_line,
                max_c,
            )
        };

        // Measure exact monospace row height & char width from egui's font metrics.
        // NOTE: `Fonts::row_height()` returns the *unrounded* font height, while the
        // text galley rounds every row height to a whole pixel.  Using the unrounded
        // value makes the gutter / current-line highlight drift by a fraction of a
        // pixel per line, which accumulates into visibly misaligned line numbers.
        // Lay out a single glyph and read the real (pixel-rounded) row height instead.
        let font_id = FontId::monospace(font_size);
        let line_spacing = self.settings.line_spacing.clamp(1.0, 2.5);
        let base_row_h = ui.fonts(|f| {
            let probe = f.layout_no_wrap("0".to_owned(), font_id.clone(), Color32::WHITE);
            probe
                .rows
                .first()
                .map(|r| r.rect.height())
                .unwrap_or_else(|| f.row_height(&font_id))
        });
        let target_line_h = (base_row_h * line_spacing).round().max(base_row_h);
        let row_h = ui.fonts(|f| {
            let mut probe_job = egui::text::LayoutJob::default();
            probe_job.append(
                "0",
                0.0,
                egui::text::TextFormat {
                    font_id: font_id.clone(),
                    color: Color32::WHITE,
                    line_height: Some(target_line_h),
                    valign: egui::Align::Center,
                    ..Default::default()
                },
            );
            let probe = f.layout_job(probe_job);
            probe
                .rows
                .first()
                .map(|r| r.rect.height())
                .unwrap_or(target_line_h)
        });
        let char_w = ui.fonts(|f| f.glyph_width(&font_id, '0'));
        let avail_size = ui.available_size();
        let digits = line_count.to_string().len().max(3);
        let gutter_w = if show_lines {
            (digits as f32 * char_w) + 34.0
        } else {
            0.0
        };

        // Handle Tab / Shift+Tab / Auto-Indent Enter BEFORE TextEdit consumes them when focused
        let edit_id = egui::Id::new(format!("code_edit_p{}_{}", pane_id, doc_id));

        let editor_has_focus = ui.ctx().memory(|m| m.has_focus(edit_id));

        // Restore keyboard focus to the editor after a toolbar/menu action such as
        // starting a macro recording, so the user's typing immediately appears.
        if self.pending_editor_focus && pane_id == self.active_pane_id {
            ui.ctx().memory_mut(|m| m.request_focus(edit_id));
            self.pending_editor_focus = false;
        }

        // ---- PageUp / PageDown (egui's TextEdit does not implement them) ----
        // Move the caret one viewport at a time while preserving the column.
        if editor_has_focus {
            // Keep at least two lines of context at the edge of the viewport,
            // mirroring the usual editor page-step behaviour.
            let page_rows = (((avail_size.y / row_h.max(1.0)).floor() as i32) - 2).max(1);
            let mut page_delta: Option<i32> = None;
            ui.ctx().input_mut(|i| {
                if i.consume_key(Modifiers::NONE, Key::PageUp) {
                    page_delta = Some(-page_rows);
                } else if i.consume_key(Modifiers::NONE, Key::PageDown) {
                    page_delta = Some(page_rows);
                }
            });
            if let Some(delta) = page_delta {
                let doc = &mut self.panes[pane_pos].docs[doc_idx];
                doc.move_cursor_vertical(delta);
            }
        }

        let mut deferred_tab: Option<bool> = None;
        let mut deferred_enter = false;
        let mut deferred_auto_close: Option<char> = None;

        if editor_has_focus && !read_only {
            let mut did_tab: Option<bool> = None;
            let mut did_enter = false;
            let mut auto_close_candidate: Option<char> = None;
            let mut has_ime_event = false;
            let mut has_prior_text_or_ime = false;
            ui.ctx().input_mut(|i| {
                has_ime_event = i.events.iter().any(|ev| matches!(ev, egui::Event::Ime(_)));
                has_prior_text_or_ime = i.events.iter().any(|ev| {
                    matches!(
                        ev,
                        egui::Event::Ime(_) | egui::Event::Text(_) | egui::Event::Paste(_)
                    )
                });
                // If IME is actively composing (non-empty Preedit without Commit/Disabled
                // in this frame), leave all keystrokes untouched for TextEdit/IME.
                let has_active_ime_preedit = i.events.iter().any(|ev| {
                    matches!(ev, egui::Event::Ime(egui::ImeEvent::Preedit(s)) if !s.is_empty())
                }) && !i.events.iter().any(|ev| {
                    matches!(
                        ev,
                        egui::Event::Ime(egui::ImeEvent::Commit(_) | egui::ImeEvent::Disabled)
                    )
                });
                if !has_active_ime_preedit {
                    if i.consume_key(Modifiers::SHIFT, Key::Tab) {
                        did_tab = Some(true);
                    } else if i.consume_key(Modifiers::NONE, Key::Tab) {
                        did_tab = Some(false);
                    } else if auto_indent && i.consume_key(Modifiers::NONE, Key::Enter) {
                        did_enter = true;
                    } else if auto_close {
                        for ev in &i.events {
                            if let egui::Event::Text(txt) = ev {
                                let mut chars = txt.chars();
                                if let (Some(ch), None) = (chars.next(), chars.next()) {
                                    if matches!(ch, '(' | '[' | '{' | ')' | ']' | '}' | '"' | '\'' | '`') {
                                        auto_close_candidate = Some(ch);
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
            });
            if let Some(shift) = did_tab {
                if has_prior_text_or_ime {
                    deferred_tab = Some(shift);
                } else {
                    let doc = &mut self.panes[pane_pos].docs[doc_idx];
                    doc.handle_tab_key(shift, tab_width, use_spaces);
                }
            } else if did_enter {
                if has_prior_text_or_ime {
                    deferred_enter = true;
                } else {
                    let doc = &mut self.panes[pane_pos].docs[doc_idx];
                    doc.handle_enter_auto_indent(tab_width, use_spaces);
                }
            } else if let Some(ch) = auto_close_candidate {
                if has_ime_event {
                    ui.ctx().input_mut(|i| {
                        let s = ch.to_string();
                        if let Some(pos) = i
                            .events
                            .iter()
                            .position(|ev| matches!(ev, egui::Event::Text(t) if *t == s))
                        {
                            i.events.remove(pos);
                        }
                    });
                    deferred_auto_close = Some(ch);
                } else {
                    let consumed = self.panes[pane_pos].docs[doc_idx].handle_auto_close_char(ch);
                    if consumed {
                        ui.ctx().input_mut(|i| {
                            let s = ch.to_string();
                            if let Some(pos) = i
                                .events
                                .iter()
                                .position(|ev| matches!(ev, egui::Event::Text(t) if *t == s))
                            {
                                i.events.remove(pos);
                            }
                        });
                    }
                }
            }
        }

        // Paint full editor background across the entire viewport (eliminates bottom gray void!)
        let canvas_rect = ui.available_rect_before_wrap();
        ui.painter()
            .rect_filled(canvas_rect, 0.0, theme.editor_bg.to_color32());
        if show_lines {
            let full_gutter_rect = Rect::from_min_max(
                canvas_rect.left_top(),
                pos2(canvas_rect.left() + gutter_w, canvas_rect.bottom()),
            );
            ui.painter()
                .rect_filled(full_gutter_rect, 0.0, theme.gutter_bg.to_color32());
            ui.painter().line_segment(
                [
                    pos2(full_gutter_rect.right(), canvas_rect.top()),
                    pos2(full_gutter_rect.right(), canvas_rect.bottom()),
                ],
                Stroke::new(1.0_f32, border),
            );
        }

        let mut scroll_area = ScrollArea::both()
            .id_salt(format!("editor_scroll_p{}_{}", pane_id, doc_id))
            .auto_shrink([false, false]);

        let mut toggle_bookmark_line: Option<usize> = None;
        let mut toggle_fold_line: Option<usize> = None;
        let mut edited_text_for_clone: Option<String> = None;
        let mut editor_ctx_cmd: Option<&'static str> = None;
        let ctx_tr = self.t();
        let has_file_path = self.panes[pane_pos].docs[doc_idx].path.is_some();
        let sel_preview = self.panes[pane_pos].docs[doc_idx].selected_text();
        let sel_is_url = sel_preview
            .as_deref()
            .map(|s| {
                let t = s.trim();
                t.starts_with("http://") || t.starts_with("https://")
            })
            .unwrap_or(false);

        let min_rows = ((avail_size.y / row_h).ceil() as usize).max(20);
        let editor_min_w = (avail_size.x - gutter_w - 14.0).max(200.0);
        let editor_desired_w = if word_wrap {
            editor_min_w
        } else {
            editor_min_w.max((max_line_chars as f32 + 12.0) * char_w)
        };

        // Precompute visual row offsets (exact alignment even when Word Wrap is ON) & per-line indents
        let (visual_row_starts, total_visual_rows, line_indents): (Vec<usize>, usize, Vec<usize>) = {
            let doc = &self.panes[pane_pos].docs[doc_idx];
            let cols_per_row = (editor_desired_w / char_w.max(1.0)).floor().max(12.0) as usize;
            let mut starts = Vec::with_capacity(line_count);
            let mut indents = Vec::with_capacity(if show_indent_guide { line_count } else { 0 });
            let mut cur_row = 0usize;
            for line in doc.text.split('\n') {
                starts.push(cur_row);
                if show_indent_guide {
                    let mut cols = 0usize;
                    for c in line.chars() {
                        if c == ' ' {
                            cols += 1;
                        } else if c == '\t' {
                            cols += tab_width.max(1);
                        } else {
                            break;
                        }
                    }
                    indents.push(cols);
                }
                if word_wrap {
                    let mut vis_cols = 0usize;
                    for c in normalize_display_text(line).chars() {
                        vis_cols += if c == '\t' {
                            tab_width.max(1)
                        } else if c as u32 > 0x2E80 {
                            2
                        } else {
                            1
                        };
                    }
                    cur_row += ((vis_cols.max(1) - 1) / cols_per_row) + 1;
                } else {
                    cur_row += 1;
                }
            }
            (starts, cur_row.max(1), indents)
        };

        // Active folded spans: (start_line_0, end_line_0)
        let active_folds: Vec<(usize, usize)> = fold_regions
            .iter()
            .filter(|(s, e, _)| *e > *s && folded_starts.contains(s))
            .map(|&(s, e, _)| (s, e))
            .collect();

        let latest_pending_scroll = {
            let doc = &mut self.panes[pane_pos].docs[doc_idx];
            doc.pending_scroll_line.take().or(pending_scroll_line)
        };
        if let Some(target_ln) = latest_pending_scroll {
            let target_vr = visual_row_starts
                .get(target_ln.saturating_sub(1))
                .copied()
                .unwrap_or_else(|| target_ln.saturating_sub(1));
            let max_scroll_y = ((total_visual_rows as f32) * row_h + 16.0 - avail_size.y).max(0.0);
            let target_y = ((target_vr as f32) * row_h - avail_size.y * 0.30).clamp(0.0, max_scroll_y);
            scroll_area = scroll_area.vertical_scroll_offset(target_y);
        } else if sync_scroll {
            scroll_area = scroll_area.vertical_scroll_offset(self.shared_scroll_y);
        }

        let mut gutter_slot: Option<(Rect, egui::Response)> = None;
        let mut editor_top_y: Option<f32> = None;
        let mut editor_viewport_y = (0.0_f32, avail_size.y);

        let scroll_out = ui
            .horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                if show_lines {
                    let (gutter_rect, gutter_resp) =
                        ui.allocate_exact_size(vec2(gutter_w, avail_size.y), Sense::click());
                    gutter_slot = Some((gutter_rect, gutter_resp));
                }
                scroll_area.show_viewport(ui, |ui, viewport| {
                    editor_viewport_y = (viewport.min.y, viewport.max.y);
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    ui.horizontal_top(|ui| {
                        // 2B. Seamless Borderless Code Editor Pane
                        ui.add_space(6.0);
                        let editor_origin = ui.cursor().min;
                        editor_top_y = Some(editor_origin.y);

                // Paint current-line highlight band, indent guides, folded-range tint & edge guide BEHIND text!
                if highlight_cur_line {
                    let cur_l0 = cur_line_1.saturating_sub(1);
                    let cur_vr = visual_row_starts.get(cur_l0).copied().unwrap_or(cur_l0);
                    let next_vr = visual_row_starts
                        .get(cur_l0 + 1)
                        .copied()
                        .unwrap_or(total_visual_rows);
                    let cur_h = ((next_vr.saturating_sub(cur_vr)).max(1) as f32) * row_h;
                    let cur_y = editor_origin.y + (cur_vr as f32) * row_h;
                    let band = Rect::from_min_size(
                        pos2(editor_origin.x - 6.0, cur_y),
                        vec2(editor_desired_w + 40.0, cur_h),
                    );
                    ui.painter()
                        .rect_filled(band, 0.0, theme.current_line_bg.to_color32());
                }
                if show_indent_guide && !line_indents.is_empty() {
                    let first_vr = ((viewport.min.y / row_h).floor() as usize).saturating_sub(2);
                    let last_vr = ((viewport.max.y / row_h).ceil() as usize) + 4;
                    let fl = visual_row_starts.partition_point(|&r| r < first_vr).saturating_sub(1);
                    let ll = visual_row_starts.partition_point(|&r| r <= last_vr).min(line_count);
                    let step = tab_width.max(1);
                    let guide_col = theme.border_color.to_color32_alpha(85);
                    for l0 in fl..ll {
                        let cols = line_indents[l0];
                        if cols >= step {
                            let vr = visual_row_starts[l0];
                            let y0 = editor_origin.y + (vr as f32) * row_h;
                            let mut c = step;
                            while c <= cols {
                                let gx = editor_origin.x + (c as f32) * char_w;
                                ui.painter().line_segment(
                                    [pos2(gx, y0), pos2(gx, y0 + row_h)],
                                    Stroke::new(1.0_f32, guide_col),
                                );
                                c += step;
                            }
                        }
                    }
                }
                if show_edge {
                    let edge_x = editor_origin.x + (edge_col as f32) * char_w;
                    let edge_h = (total_visual_rows as f32 * row_h + 16.0).max(avail_size.y);
                    ui.painter().line_segment(
                        [pos2(edge_x, editor_origin.y), pos2(edge_x, editor_origin.y + edge_h)],
                        Stroke::new(1.0_f32, theme.edge_line_fg.to_color32()),
                    );
                }

                let syntax = &self.syntax;
                let syn_theme = &self.cached_syn_theme;
                let is_active_pane = self.panes[pane_pos].id == self.active_pane_id;
                let doc = &mut self.panes[pane_pos].docs[doc_idx];

                // Apply pending programmatic cursor/selection jump into egui's TextEditState BEFORE rendering!
                let had_pending_cursor_sync = doc.pending_cursor_sync;
                if doc.pending_cursor_sync {
                    if let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), edit_id) {
                        let range = if let Some((a, b)) = doc.selection_chars {
                            CCursorRange::two(CCursor::new(a), CCursor::new(b))
                        } else {
                            CCursorRange::one(CCursor::new(doc.cursor_char))
                        };
                        state.cursor.set_char_range(Some(range));
                        state.store(ui.ctx(), edit_id);
                    }
                    doc.pending_cursor_sync = false;
                }

                let prev_text_snapshot = doc.text.clone();
                let prev_cursor = doc.cursor_char;

                let eol_is_crlf = eol_badge.contains("CRLF");
                let mut layouter = |ui: &egui::Ui, s: &str, wrap_w: f32| {
                    let effective_wrap = if word_wrap { wrap_w } else { f32::INFINITY };
                    let mut job = syntax.highlight_to_layout_job(
                        s,
                        &language,
                        &theme,
                        syn_theme,
                        font_size,
                        Some(target_line_h),
                        effective_wrap,
                        &overlays,
                        show_ws,
                        show_eol,
                        eol_is_crlf,
                    );
                    job.wrap.max_width = effective_wrap;
                    layout_hangul(ui, job)
                };

                let text_edit = TextEdit::multiline(&mut doc.text)
                    .id(edit_id)
                    .font(font_id.clone())
                    .code_editor()
                    .frame(false)
                    .margin(egui::Margin::ZERO)
                    .lock_focus(true)
                    .desired_width(editor_desired_w)
                    .desired_rows(min_rows)
                    .interactive(!read_only)
                    .layouter(&mut layouter);

                let pre_rc_selection = doc.selection_chars;
                let pre_rc_cursor = doc.cursor_char;
                let secondary_pointer = ui.input(|i| {
                    i.pointer.button_pressed(egui::PointerButton::Secondary)
                        || i.pointer.button_down(egui::PointerButton::Secondary)
                        || i.pointer.button_released(egui::PointerButton::Secondary)
                });

                let output = text_edit.show(ui);

                // egui 0.29's TextCursorState::pointer_interaction checks `pointer.any_pressed()`,
                // which collapses the active selection on right-click. Restore it immediately so
                // right-click context menu actions (Copy, Cut, Remove Empty Lines, etc.) keep it.
                let mut preserved_rc_selection = false;
                if (secondary_pointer || output.response.secondary_clicked())
                    && pre_rc_selection.is_some()
                {
                    if let Some((sa, sb)) = pre_rc_selection {
                        doc.selection_chars = Some((sa, sb));
                        doc.cursor_char = pre_rc_cursor;
                        if let Some(mut state) =
                            egui::text_edit::TextEditState::load(ui.ctx(), edit_id)
                        {
                            state.cursor.set_char_range(Some(CCursorRange::two(
                                CCursor::new(sa),
                                CCursor::new(sb),
                            )));
                            state.store(ui.ctx(), edit_id);
                        }
                        preserved_rc_selection = true;
                        ui.ctx().request_repaint();
                    }
                }

                // egui's TextEdit only draws its selection highlight while focused.
                // Keep the active selection visibly highlighted whenever focus moves to
                // the menu bar, toolbar, or side panels so selecting a menu never hides it.
                if !output.response.has_focus() {
                    if let Some((sa, sb)) = doc.selection_chars {
                        if sa < sb {
                            let sel_bg = theme.selection_bg.to_color32();
                            let hl = Color32::from_rgba_unmultiplied(
                                sel_bg.r(),
                                sel_bg.g(),
                                sel_bg.b(),
                                if theme.is_dark { 115 } else { 105 },
                            );
                            crate::ui::wysiwyg::paint_galley_selection_range(
                                ui.painter(),
                                output.galley_pos,
                                &output.galley,
                                sa,
                                sb,
                                hl,
                            );
                        }
                    }
                    if had_pending_cursor_sync
                        && is_active_pane
                        && ui.ctx().memory(|m| m.focused().is_none() && !m.any_popup_open())
                    {
                        output.response.request_focus();
                    }
                }

                // Visual fold overlay: dim folded body & paint crisp `[... N lines]` badge on fold header
                if !active_folds.is_empty() {
                    let p = ui.painter();
                    let scrim = if theme.is_dark {
                        Color32::from_rgba_unmultiplied(18, 20, 26, 175)
                    } else {
                        Color32::from_rgba_unmultiplied(235, 238, 244, 185)
                    };
                    for &(start_l, end_l) in &active_folds {
                        let start_vr = visual_row_starts.get(start_l).copied().unwrap_or(start_l);
                        let body_vr = visual_row_starts.get(start_l + 1).copied().unwrap_or(start_l + 1);
                        let end_vr = visual_row_starts
                            .get(end_l + 1)
                            .copied()
                            .unwrap_or(total_visual_rows);
                        let body_y0 = editor_origin.y + (body_vr as f32) * row_h;
                        let body_h = ((end_vr.saturating_sub(body_vr)).max(1) as f32) * row_h;
                        p.rect_filled(
                            Rect::from_min_size(pos2(editor_origin.x - 4.0, body_y0), vec2(editor_desired_w + 30.0, body_h)),
                            0.0,
                            scrim,
                        );
                        p.line_segment(
                            [pos2(editor_origin.x - 2.0, body_y0), pos2(editor_origin.x - 2.0, body_y0 + body_h)],
                            Stroke::new(2.0_f32, theme.tab_accent.to_color32_alpha(150)),
                        );
                        // Fold summary pill on header line
                        let hdr_y = editor_origin.y + (start_vr as f32) * row_h;
                        let badge = format!("⋯ {} lines", end_l - start_l);
                        let badge_w = (badge.chars().count() as f32 * 6.8) + 12.0;
                        let pill = Rect::from_min_size(
                            pos2((editor_origin.x + editor_min_w - badge_w - 8.0).max(editor_origin.x + 120.0), hdr_y + 1.5),
                            vec2(badge_w, (row_h - 3.0).max(12.0)),
                        );
                        p.rect_filled(pill, 4.0, theme.tab_accent.to_color32_alpha(45));
                        p.rect_stroke(pill, 4.0, Stroke::new(1.0_f32, theme.tab_accent.to_color32_alpha(140)));
                        p.text(
                            pill.center(),
                            Align2::CENTER_CENTER,
                            badge,
                            FontId::monospace((font_size * 0.78).max(9.5)),
                            accent,
                        );
                    }
                }

                if output.response.has_focus() || output.response.clicked() || output.response.secondary_clicked() {
                    self.active_pane_id = pane_id;
                }

                // Authentic Notepad++ Right-Click Context Menu!
                output.response.context_menu(|ui| {
                    ui.set_min_width(210.0);
                    if ui.button(ctx_tr.edit_undo).clicked() {
                        editor_ctx_cmd = Some("undo");
                        ui.close_menu();
                    }
                    if ui.button(ctx_tr.edit_redo).clicked() {
                        editor_ctx_cmd = Some("redo");
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button(ctx_tr.edit_cut).clicked() {
                        editor_ctx_cmd = Some("cut");
                        ui.close_menu();
                    }
                    if ui.button(ctx_tr.edit_copy).clicked() {
                        editor_ctx_cmd = Some("copy");
                        ui.close_menu();
                    }
                    if ui.button(ctx_tr.edit_paste).clicked() {
                        editor_ctx_cmd = Some("paste");
                        ui.close_menu();
                    }
                    if ui.button(ctx_tr.ctx_delete).clicked() {
                        editor_ctx_cmd = Some("delete");
                        ui.close_menu();
                    }
                    if ui.button(ctx_tr.edit_select_all).clicked() {
                        editor_ctx_cmd = Some("select_all");
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button(ctx_tr.ctx_find_selected).clicked() {
                        editor_ctx_cmd = Some("find_sel");
                        ui.close_menu();
                    }
                    if ui.button(ctx_tr.ctx_replace_selected).clicked() {
                        editor_ctx_cmd = Some("replace_sel");
                        ui.close_menu();
                    }
                    if ui
                        .button(crate::i18n::tx(ui_lang, "Go to Definition (F12)"))
                        .clicked()
                    {
                        editor_ctx_cmd = Some("goto_def");
                        ui.close_menu();
                    }
                    if ui
                        .button(crate::i18n::tx(ui_lang, "Find References (Shift+F12)"))
                        .clicked()
                    {
                        editor_ctx_cmd = Some("find_refs");
                        ui.close_menu();
                    }
                    if sel_preview.is_some() {
                        if ui
                            .button(crate::i18n::tx(ui_lang, "Remove Empty Lines in Selection"))
                            .clicked()
                        {
                            editor_ctx_cmd = Some("rm_empty");
                            ui.close_menu();
                        }
                    }
                    if sel_is_url {
                        if ui.button(ctx_tr.ctx_open_url).clicked() {
                            editor_ctx_cmd = Some("open_url");
                            ui.close_menu();
                        }
                    } else if sel_preview.is_some() {
                        if ui.button(ctx_tr.ctx_search_web).clicked() {
                            editor_ctx_cmd = Some("search_web");
                            ui.close_menu();
                        }
                    }
                    ui.separator();
                    ui.menu_button(ctx_tr.search_style_token, |ui| {
                        for (lbl, cmd) in [
                            ("Style #1 (Teal)", "style_1"),
                            ("Style #2 (Orange)", "style_2"),
                            ("Style #3 (Yellow)", "style_3"),
                            ("Style #4 (Purple)", "style_4"),
                            ("Style #5 (Green)", "style_5"),
                        ] {
                            if ui.button(crate::i18n::tx(ui_lang, lbl)).clicked() {
                                editor_ctx_cmd = Some(cmd);
                                ui.close_menu();
                            }
                        }
                        ui.separator();
                        if ui.button(ctx_tr.search_clear_styles).clicked() {
                            editor_ctx_cmd = Some("style_clear");
                            ui.close_menu();
                        }
                    });
                    ui.menu_button(ctx_tr.edit_comment_menu, |ui| {
                        if ui.button(ctx_tr.edit_toggle_line_comment).clicked() {
                            editor_ctx_cmd = Some("comment_line");
                            ui.close_menu();
                        }
                        if ui.button(ctx_tr.edit_block_comment).clicked() {
                            editor_ctx_cmd = Some("comment_block");
                            ui.close_menu();
                        }
                    });
                    ui.menu_button(ctx_tr.edit_case_menu, |ui| {
                        for (lbl, cmd) in [
                            ("UPPERCASE", "case_upper"),
                            ("lowercase", "case_lower"),
                            ("Proper Case", "case_proper"),
                            ("Sentence case", "case_sentence"),
                            ("iNVERT cASE", "case_invert"),
                        ] {
                            if ui.button(crate::i18n::tx(ui_lang, lbl)).clicked() {
                                editor_ctx_cmd = Some(cmd);
                                ui.close_menu();
                            }
                        }
                    });
                    ui.menu_button(ctx_tr.edit_line_ops, |ui| {
                        if ui.button(ctx_tr.edit_dup_line).clicked() {
                            editor_ctx_cmd = Some("dup_line");
                            ui.close_menu();
                        }
                        if ui.button(ctx_tr.edit_move_up).clicked() {
                            editor_ctx_cmd = Some("move_up");
                            ui.close_menu();
                        }
                        if ui.button(ctx_tr.edit_move_down).clicked() {
                            editor_ctx_cmd = Some("move_down");
                            ui.close_menu();
                        }
                        if ui.button(ctx_tr.edit_join_lines).clicked() {
                            editor_ctx_cmd = Some("join_lines");
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button(ctx_tr.edit_trim_trailing).clicked() {
                            editor_ctx_cmd = Some("trim_trailing");
                            ui.close_menu();
                        }
                        if ui.button(ctx_tr.edit_rm_blank).clicked() {
                            editor_ctx_cmd = Some("rm_empty");
                            ui.close_menu();
                        }
                        if ui.button(ctx_tr.edit_rm_dup).clicked() {
                            editor_ctx_cmd = Some("rm_dup");
                            ui.close_menu();
                        }
                        if ui.button(crate::i18n::tx(ui_lang, "Sort Lines Ascending")).clicked() {
                            editor_ctx_cmd = Some("sort_asc");
                            ui.close_menu();
                        }
                        if ui.button(crate::i18n::tx(ui_lang, "Sort Lines Descending")).clicked() {
                            editor_ctx_cmd = Some("sort_desc");
                            ui.close_menu();
                        }
                    });
                    ui.menu_button(ctx_tr.menu_tools, |ui| {
                        if ui.button(crate::i18n::tx(ui_lang, "Pretty Print JSON")).clicked() {
                            editor_ctx_cmd = Some("json_pretty");
                            ui.close_menu();
                        }
                        if ui.button(crate::i18n::tx(ui_lang, "Base64 Encode")).clicked() {
                            editor_ctx_cmd = Some("b64_enc");
                            ui.close_menu();
                        }
                        if ui.button(crate::i18n::tx(ui_lang, "Base64 Decode")).clicked() {
                            editor_ctx_cmd = Some("b64_dec");
                            ui.close_menu();
                        }
                        if ui.button(crate::i18n::tx(ui_lang, "URL Encode")).clicked() {
                            editor_ctx_cmd = Some("url_enc");
                            ui.close_menu();
                        }
                        if ui.button(crate::i18n::tx(ui_lang, "URL Decode")).clicked() {
                            editor_ctx_cmd = Some("url_dec");
                            ui.close_menu();
                        }
                        if ui.button(crate::i18n::tx(ui_lang, "Copy SHA-256")).clicked() {
                            editor_ctx_cmd = Some("sha256");
                            ui.close_menu();
                        }
                    });
                    ui.separator();
                    if ui.button(ctx_tr.search_bm_toggle).clicked() {
                        editor_ctx_cmd = Some("bm_toggle");
                        ui.close_menu();
                    }
                    if ui.button(ctx_tr.search_brace).clicked() {
                        editor_ctx_cmd = Some("brace");
                        ui.close_menu();
                    }
                    if ui.button(ctx_tr.edit_column_editor).clicked() {
                        editor_ctx_cmd = Some("col_editor");
                        ui.close_menu();
                    }
                    if ui.button(ctx_tr.view_md_preview).clicked() {
                        editor_ctx_cmd = Some("md_preview");
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button(ctx_tr.view_word_wrap).clicked() {
                        editor_ctx_cmd = Some("word_wrap");
                        ui.close_menu();
                    }
                    if ui.button(ctx_tr.edit_read_only).clicked() {
                        editor_ctx_cmd = Some("read_only");
                        ui.close_menu();
                    }
                    if has_file_path {
                        ui.separator();
                        if ui.button(ctx_tr.file_reveal_finder).clicked() {
                            editor_ctx_cmd = Some("reveal_finder");
                            ui.close_menu();
                        }
                        if ui.button(ctx_tr.edit_copy_full_path).clicked() {
                            editor_ctx_cmd = Some("copy_path");
                            ui.close_menu();
                        }
                    }
                });

                if !preserved_rc_selection {
                    if let Some(cc_range) = output.cursor_range {
                        let a = cc_range.primary.ccursor.index;
                        let b = cc_range.secondary.ccursor.index;
                        let prev_cursor = doc.cursor_char;
                        doc.cursor_char = a;
                        if a != b {
                            doc.selection_chars = Some((a.min(b), a.max(b)));
                        } else {
                            doc.selection_chars = None;
                        }
                        if a != prev_cursor {
                            // The current-line band & gutter number highlight were painted
                            // from the cursor position captured *before* this TextEdit pass.
                            // Repaint immediately so they snap to the line the user just
                            // clicked instead of lagging until the next blink frame.
                            ui.ctx().request_repaint();
                        }
                    }
                }

                if output.response.changed() && doc.text != prev_text_snapshot {
                    doc.record_typing_checkpoint(prev_text_snapshot, prev_cursor);
                    doc.update_dirty();
                    edited_text_for_clone = Some(doc.text.clone());
                }

                // Apply deferred Enter / Tab / auto-close AFTER TextEdit has processed
                // IME Commit / Text events in this frame (prevents Korean IME's last
                // composing character from moving onto the next line on Enter).
                if deferred_tab.is_some() || deferred_enter || deferred_auto_close.is_some() {
                    if let Some(shift) = deferred_tab {
                        doc.handle_tab_key(shift, tab_width, use_spaces);
                    } else if deferred_enter {
                        doc.handle_enter_auto_indent(tab_width, use_spaces);
                    } else if let Some(ch) = deferred_auto_close {
                        if !doc.handle_auto_close_char(ch) {
                            doc.replace_selection_or_insert(&ch.to_string());
                            doc.pending_cursor_sync = true;
                        }
                    }
                    if let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), edit_id) {
                        let range = if let Some((a, b)) = doc.selection_chars {
                            CCursorRange::two(CCursor::new(a), CCursor::new(b))
                        } else {
                            CCursorRange::one(CCursor::new(doc.cursor_char))
                        };
                        state.cursor.set_char_range(Some(range));
                        state.store(ui.ctx(), edit_id);
                    }
                    doc.pending_cursor_sync = false;
                    doc.update_dirty();
                    edited_text_for_clone = Some(doc.text.clone());
                    ui.ctx().request_repaint();
                }
                    });
                })
            })
            .inner;

        // 2A. Horizontally-fixed, vertically-synced Virtualized Gutter!
        if let Some((gutter_rect, gutter_resp)) = gutter_slot {
            let base_y = editor_top_y.unwrap_or_else(|| gutter_rect.top() - scroll_out.state.offset.y);
            let gp = ui.painter_at(gutter_rect);
            gp.rect_filled(gutter_rect, 0.0, theme.gutter_bg.to_color32());
            gp.line_segment(
                [gutter_rect.right_top(), gutter_rect.right_bottom()],
                Stroke::new(1.0_f32, border),
            );

            let first_vis_row = ((editor_viewport_y.0 / row_h).floor() as usize).saturating_sub(2);
            let last_vis_row = ((editor_viewport_y.1 / row_h).ceil() as usize) + 4;
            let first_vis = visual_row_starts
                .partition_point(|&r| r < first_vis_row)
                .saturating_sub(1);
            let last_vis = visual_row_starts
                .partition_point(|&r| r <= last_vis_row)
                .min(line_count);

            for line_0 in first_vis..last_vis {
                let vis_r = visual_row_starts.get(line_0).copied().unwrap_or(line_0);
                let next_vis_r = visual_row_starts
                    .get(line_0 + 1)
                    .copied()
                    .unwrap_or(total_visual_rows);
                let line_h = ((next_vis_r.saturating_sub(vis_r)).max(1) as f32) * row_h;
                let y = base_y + (vis_r as f32) * row_h;
                let is_cur = line_0 + 1 == cur_line_1;
                let is_bm = bookmarks.contains(&line_0);
                let fold_here = fold_regions.iter().any(|r| r.0 == line_0);
                let is_folded = folded_starts.contains(&line_0);
                let inside_fold = active_folds.iter().any(|&(s, e)| line_0 > s && line_0 <= e);

                if is_cur && highlight_cur_line {
                    gp.rect_filled(
                        Rect::from_min_size(pos2(gutter_rect.left(), y), vec2(gutter_w - 1.0, line_h)),
                        0.0,
                        theme.current_line_bg.to_color32(),
                    );
                }

                if is_bm {
                    gp.circle_filled(
                        pos2(gutter_rect.left() + 8.0, y + row_h * 0.5),
                        3.8,
                        Color32::from_rgb(65, 168, 255),
                    );
                }

                let num_col = if is_cur {
                    theme.gutter_active_fg.to_color32()
                } else if inside_fold {
                    theme.gutter_fg.to_color32_alpha(110)
                } else {
                    theme.gutter_fg.to_color32()
                };
                gp.text(
                    pos2(gutter_rect.right() - 16.0, y + row_h * 0.5),
                    Align2::RIGHT_CENTER,
                    format!("{}", line_0 + 1),
                    font_id.clone(),
                    num_col,
                );

                if fold_here {
                    let sym = if is_folded { ">" } else { "v" };
                    gp.text(
                        pos2(gutter_rect.right() - 7.0, y + row_h * 0.5),
                        Align2::CENTER_CENTER,
                        sym,
                        FontId::monospace((font_size * 0.78).max(9.0)),
                        if is_folded { accent } else { theme.gutter_fg.to_color32() },
                    );
                } else if inside_fold {
                    gp.line_segment(
                        [pos2(gutter_rect.right() - 7.0, y), pos2(gutter_rect.right() - 7.0, y + line_h)],
                        Stroke::new(1.5_f32, theme.tab_accent.to_color32_alpha(140)),
                    );
                }
            }

            if gutter_resp.clicked() {
                if let Some(pos) = gutter_resp.interact_pointer_pos() {
                    let clicked_row = (((pos.y - base_y) / row_h).floor() as isize)
                        .max(0) as usize;
                    let clicked_ln0 = visual_row_starts
                        .partition_point(|&r| r <= clicked_row)
                        .saturating_sub(1);
                    if clicked_ln0 < line_count {
                        if pos.x >= gutter_rect.right() - 14.0
                            && fold_regions.iter().any(|r| r.0 == clicked_ln0)
                        {
                            toggle_fold_line = Some(clicked_ln0);
                        } else {
                            toggle_bookmark_line = Some(clicked_ln0);
                        }
                    }
                }
            }
        }

        if sync_scroll {
            self.shared_scroll_y = scroll_out.state.offset.y;
        }

        if let Some(ln0) = toggle_bookmark_line {
            let doc = &mut self.panes[pane_pos].docs[doc_idx];
            if !doc.bookmarks.remove(&ln0) {
                doc.bookmarks.insert(ln0);
            }
        }
        if let Some(ln0) = toggle_fold_line {
            let doc = &mut self.panes[pane_pos].docs[doc_idx];
            if !doc.folded_starts.remove(&ln0) {
                doc.folded_starts.insert(ln0);
            }
        }
        if let Some(new_text) = edited_text_for_clone {
            self.sync_cloned_document(doc_id, clone_group, &new_text);
        }

        // Dispatch Editor Right-Click Context Menu action
        if let Some(cmd) = editor_ctx_cmd {
            self.active_pane_id = pane_id;
            match cmd {
                "undo" => {
                    self.active_doc_mut().undo();
                }
                "redo" => {
                    self.active_doc_mut().redo();
                }
                "cut" => {
                    if let Some(sel) = self.active_doc().selected_text() {
                        self.copy_to_clipboard(&sel);
                        self.active_doc_mut().replace_selection_or_insert("");
                    }
                }
                "copy" => {
                    if let Some(sel) = self.active_doc().selected_text() {
                        self.copy_to_clipboard(&sel);
                    }
                }
                "paste" => self.paste_from_clipboard(),
                "delete" => {
                    if self.active_doc().selected_text().is_some() {
                        self.active_doc_mut().replace_selection_or_insert("");
                    }
                }
                "select_all" => {
                    let len = self.active_doc().text.chars().count();
                    let d = self.active_doc_mut();
                    d.selection_chars = Some((0, len));
                    d.cursor_char = len;
                    d.pending_cursor_sync = true;
                }
                "find_sel" => self.open_find_dialog(FindDialogTab::Find),
                "replace_sel" => self.open_find_dialog(FindDialogTab::Replace),
                "goto_def" => self.goto_symbol_definition(),
                "find_refs" => self.find_symbol_references(),
                "open_url" => {
                    if let Some(u) = self.active_doc().selected_text() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(u.trim().to_string()));
                    }
                }
                "search_web" => {
                    if let Some(q) = self.active_doc().selected_text() {
                        let url = format!("https://www.google.com/search?q={}", url_encode(q.trim()));
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                }
                "style_1" => {
                    let w = self.active_doc().current_word();
                    self.active_doc_mut().style_token(1, w);
                }
                "style_2" => {
                    let w = self.active_doc().current_word();
                    self.active_doc_mut().style_token(2, w);
                }
                "style_3" => {
                    let w = self.active_doc().current_word();
                    self.active_doc_mut().style_token(3, w);
                }
                "style_4" => {
                    let w = self.active_doc().current_word();
                    self.active_doc_mut().style_token(4, w);
                }
                "style_5" => {
                    let w = self.active_doc().current_word();
                    self.active_doc_mut().style_token(5, w);
                }
                "style_clear" => self.active_doc_mut().clear_style_token(None),
                "comment_line" => self.active_doc_mut().toggle_line_comment(),
                "comment_block" => self.active_doc_mut().toggle_block_comment(),
                "case_upper" => self.active_doc_mut().convert_case(CaseTransform::Upper),
                "case_lower" => self.active_doc_mut().convert_case(CaseTransform::Lower),
                "case_proper" => self.active_doc_mut().convert_case(CaseTransform::Proper),
                "case_sentence" => self.active_doc_mut().convert_case(CaseTransform::Sentence),
                "case_invert" => self.active_doc_mut().convert_case(CaseTransform::Invert),
                "dup_line" => self.active_doc_mut().duplicate_current_line_or_selection(),
                "move_up" => self.active_doc_mut().move_current_line(true),
                "move_down" => self.active_doc_mut().move_current_line(false),
                "join_lines" => self.active_doc_mut().join_lines(),
                "trim_trailing" => self.active_doc_mut().trim_trailing_space(),
                "rm_empty" => self.active_doc_mut().remove_empty_lines(true),
                "rm_dup" => self.active_doc_mut().remove_duplicate_lines(false),
                "sort_asc" => self.active_doc_mut().sort_lines(SortKind::LexAsc),
                "sort_desc" => self.active_doc_mut().sort_lines(SortKind::LexDesc),
                "json_pretty" => {
                    let src = self
                        .active_doc()
                        .selected_text()
                        .unwrap_or_else(|| self.active_doc().text.clone());
                    match json_pretty(&src) {
                        Ok(p) => self.active_doc_mut().transform_selection_or_all(|_| p),
                        Err(e) => self.status_message = e,
                    }
                }
                "b64_enc" => self.active_doc_mut().transform_selection_or_all(base64_encode),
                "b64_dec" => {
                    let src = self
                        .active_doc()
                        .selected_text()
                        .unwrap_or_else(|| self.active_doc().text.clone());
                    match base64_decode(&src) {
                        Ok(d) => self.active_doc_mut().transform_selection_or_all(|_| d),
                        Err(e) => self.status_message = e,
                    }
                }
                "url_enc" => self.active_doc_mut().transform_selection_or_all(url_encode),
                "url_dec" => {
                    let src = self
                        .active_doc()
                        .selected_text()
                        .unwrap_or_else(|| self.active_doc().text.clone());
                    match url_decode(&src) {
                        Ok(d) => self.active_doc_mut().transform_selection_or_all(|_| d),
                        Err(e) => self.status_message = e,
                    }
                }
                "sha256" => {
                    let src = self
                        .active_doc()
                        .selected_text()
                        .unwrap_or_else(|| self.active_doc().text.clone());
                    let h = sha256_hex(&src);
                    self.copy_to_clipboard(&h);
                    self.status_message = format!("SHA-256 copied: {}", h);
                }
                "bm_toggle" => self.active_doc_mut().toggle_bookmark_current_line(),
                "brace" => {
                    self.active_doc_mut().goto_matching_brace(false);
                }
                "col_editor" => self.show_column_editor = true,
                "md_preview" => {
                    self.show_markdown_preview = !self.show_markdown_preview;
                    if self.show_markdown_preview {
                        self.show_wysiwyg = false;
                    }
                }
                "md_wysiwyg" => {
                    self.show_wysiwyg = !self.show_wysiwyg;
                    if self.show_wysiwyg {
                        self.show_markdown_preview = false;
                    }
                }
                "word_wrap" => self.settings.word_wrap = !self.settings.word_wrap,
                "read_only" => {
                    let d = self.active_doc_mut();
                    d.read_only = !d.read_only;
                }
                "reveal_finder" => {
                    if let Some(p) = self.active_doc().path.clone() {
                        macos_bridge::reveal_in_finder(&p);
                    }
                }
                "copy_path" => {
                    if let Some(p) = self.active_doc().path.clone() {
                        self.copy_to_clipboard(&p.display().to_string());
                    }
                }
                _ => {}
            }
        }
    }

    /// Windowed virtualized editor for large files (> 512 KB).
    /// Keeps typing, scrolling, searching, and saving smooth at 60 FPS even on 50 MB+ files
    /// by editing a 500-line slice at a time and splicing edits back transparently.
    fn render_large_file_pane(
        &mut self,
        ui: &mut egui::Ui,
        pane_id: usize,
        doc_idx: usize,
        theme: &NppTheme,
        border: Color32,
        accent: Color32,
    ) {
        let Some(pane_pos) = self.pane_index(pane_id) else {
            return;
        };
        let font_size = self.settings.font_size;
        let word_wrap = self.settings.word_wrap;
        let show_lines = self.settings.show_line_numbers;
        let highlight_cur_line = self.settings.highlight_current_line;
        let ui_lang = self.ui_lang();
        let window_step = crate::core::document::LARGE_WINDOW_LINES;

        // Ensure line index & editable window are ready
        {
            let doc = &mut self.panes[pane_pos].docs[doc_idx];
            if doc.large_window_line_count == 0 {
                doc.load_large_window(doc.large_window_start_line);
            }
        }

        // 1. Compact Large File Navigation Bar
        let mut nav_target_line: Option<usize> = None;
        let (doc_id, total_bytes, total_lines, win_start, win_lines, read_only, pending_scroll_line) = {
            let doc = &self.panes[pane_pos].docs[doc_idx];
            (
                doc.id,
                doc.text.len(),
                doc.display_line_count().max(1),
                doc.large_window_start_line,
                doc.large_window_line_count.max(1),
                doc.read_only,
                doc.pending_scroll_line,
            )
        };
        let win_end_1 = (win_start + win_lines).min(total_lines);
        let max_start = total_lines.saturating_sub(window_step);
        let size_mb = total_bytes as f64 / (1024.0 * 1024.0);

        egui::Frame::none()
            .fill(theme.toolbar_bg.to_color32())
            .inner_margin(egui::Margin::symmetric(10.0, 4.0))
            .stroke(Stroke::new(0.8_f32, border))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(
                        RichText::new(format!(
                            "⚡ {:.2} MB · {} lines",
                            size_mb, total_lines
                        ))
                        .size(11.5)
                        .strong()
                        .color(accent),
                    );
                    ui.label(
                        RichText::new(format!("({}–{})", win_start + 1, win_end_1))
                            .size(11.5)
                            .color(theme.text_muted.to_color32()),
                    );

                    if ui.small_button("⏮").on_hover_text("First lines").clicked() {
                        nav_target_line = Some(0);
                    }
                    if ui
                        .add_enabled(win_start > 0, egui::Button::new("◀").small())
                        .on_hover_text("Previous 500 lines")
                        .clicked()
                    {
                        nav_target_line = Some(win_start.saturating_sub(window_step));
                    }
                    let mut slider_val = win_start;
                    if max_start > 0 {
                        let resp = ui.add(
                            egui::Slider::new(&mut slider_val, 0..=max_start)
                                .show_value(false),
                        );
                        if resp.changed() {
                            nav_target_line = Some(slider_val);
                        }
                    }
                    if ui
                        .add_enabled(win_start < max_start, egui::Button::new("▶").small())
                        .on_hover_text("Next 500 lines")
                        .clicked()
                    {
                        nav_target_line = Some((win_start + window_step).min(max_start));
                    }
                    if ui.small_button("⏭").on_hover_text("Last lines").clicked() {
                        nav_target_line = Some(max_start);
                    }

                    ui.label(RichText::new(crate::i18n::tx(ui_lang, "Line")).size(11.5));
                    let doc = &mut self.panes[pane_pos].docs[doc_idx];
                    let jump_resp = ui.add(
                        egui::TextEdit::singleline(&mut doc.large_jump_input)
                            .desired_width(72.0)
                            .hint_text("1"),
                    );
                    let enter = jump_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if ui.small_button(crate::i18n::tx(ui_lang, "Go")).clicked() || enter {
                        if let Ok(ln_1) = doc.large_jump_input.trim().parse::<usize>() {
                            doc.goto_line(ln_1);
                        }
                    }
                });
            });

        if let Some(new_start) = nav_target_line {
            let doc = &mut self.panes[pane_pos].docs[doc_idx];
            doc.load_large_window(new_start);
            doc.pending_scroll_line = Some(1);
        }

        // Re-read window metadata after any navigation above
        let (win_start, local_line_count, local_cur_line_1, max_line_chars) = {
            let doc = &self.panes[pane_pos].docs[doc_idx];
            let local_lc = doc.large_window_text.bytes().filter(|&b| b == b'\n').count() + 1;
            let (global_ln, _, _) = doc.display_cursor_line_col();
            let local_cur = global_ln.saturating_sub(doc.large_window_start_line).max(1);
            let max_c = doc
                .large_window_text
                .split('\n')
                .map(|l| l.chars().count())
                .max()
                .unwrap_or(80);
            (doc.large_window_start_line, local_lc, local_cur, max_c)
        };

        let font_id = FontId::monospace(font_size);
        let line_spacing = self.settings.line_spacing.clamp(1.0, 2.5);
        let base_row_h = ui.fonts(|f| {
            let probe = f.layout_no_wrap("0".to_owned(), font_id.clone(), Color32::WHITE);
            probe
                .rows
                .first()
                .map(|r| r.rect.height())
                .unwrap_or_else(|| f.row_height(&font_id))
        });
        let target_line_h = (base_row_h * line_spacing).round().max(base_row_h);
        let row_h = ui.fonts(|f| {
            let mut probe_job = egui::text::LayoutJob::default();
            probe_job.append(
                "0",
                0.0,
                egui::text::TextFormat {
                    font_id: font_id.clone(),
                    color: Color32::WHITE,
                    line_height: Some(target_line_h),
                    valign: egui::Align::Center,
                    ..Default::default()
                },
            );
            let probe = f.layout_job(probe_job);
            probe
                .rows
                .first()
                .map(|r| r.rect.height())
                .unwrap_or(target_line_h)
        });
        let char_w = ui.fonts(|f| f.glyph_width(&font_id, '0'));
        let avail_size = ui.available_size();
        let digits = (win_start + local_line_count).to_string().len().max(4);
        let gutter_w = if show_lines {
            (digits as f32 * char_w) + 28.0
        } else {
            0.0
        };

        let edit_id = egui::Id::new(format!("code_edit_p{}_{}", pane_id, doc_id));
        if self.pending_editor_focus && pane_id == self.active_pane_id {
            ui.ctx().memory_mut(|m| m.request_focus(edit_id));
            self.pending_editor_focus = false;
        }

        let canvas_rect = ui.available_rect_before_wrap();
        ui.painter()
            .rect_filled(canvas_rect, 0.0, theme.editor_bg.to_color32());
        if show_lines {
            let full_gutter_rect = Rect::from_min_max(
                canvas_rect.left_top(),
                pos2(canvas_rect.left() + gutter_w, canvas_rect.bottom()),
            );
            ui.painter()
                .rect_filled(full_gutter_rect, 0.0, theme.gutter_bg.to_color32());
            ui.painter().line_segment(
                [
                    pos2(full_gutter_rect.right(), canvas_rect.top()),
                    pos2(full_gutter_rect.right(), canvas_rect.bottom()),
                ],
                Stroke::new(1.0_f32, border),
            );
        }

        let mut scroll_area = ScrollArea::both()
            .id_salt(format!("large_scroll_p{}_{}", pane_id, doc_id))
            .auto_shrink([false, false]);

        if let Some(target_local_ln) = pending_scroll_line {
            let target_y =
                ((target_local_ln.saturating_sub(1) as f32) * row_h - avail_size.y * 0.25).max(0.0);
            scroll_area = scroll_area.vertical_scroll_offset(target_y);
            let doc = &mut self.panes[pane_pos].docs[doc_idx];
            doc.pending_scroll_line = None;
        }

        let min_rows = ((avail_size.y / row_h).ceil() as usize).max(20);
        let editor_min_w = (avail_size.x - gutter_w - 14.0).max(200.0);
        let editor_desired_w = if word_wrap {
            editor_min_w
        } else {
            editor_min_w.max((max_line_chars as f32 + 12.0) * char_w)
        };
        let default_fg = theme.editor_fg.to_color32();

        let mut large_gutter_rect: Option<Rect> = None;
        let mut large_editor_top_y: Option<f32> = None;
        let mut large_viewport_y = (0.0_f32, avail_size.y);

        let large_scroll_out = ui
            .horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                if show_lines {
                    let (gutter_rect, _) =
                        ui.allocate_exact_size(vec2(gutter_w, avail_size.y), Sense::hover());
                    large_gutter_rect = Some(gutter_rect);
                }
                scroll_area.show_viewport(ui, |ui, viewport| {
                    large_viewport_y = (viewport.min.y, viewport.max.y);
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    ui.horizontal_top(|ui| {
                        ui.add_space(6.0);
                        let editor_origin = ui.cursor().min;
                        large_editor_top_y = Some(editor_origin.y);
                if highlight_cur_line {
                    let cur_y = editor_origin.y + (local_cur_line_1.saturating_sub(1) as f32) * row_h;
                    let band = Rect::from_min_size(
                        pos2(editor_origin.x - 6.0, cur_y),
                        vec2(editor_desired_w + 40.0, row_h),
                    );
                    ui.painter()
                        .rect_filled(band, 0.0, theme.current_line_bg.to_color32());
                }

                let doc = &mut self.panes[pane_pos].docs[doc_idx];

                if doc.pending_cursor_sync {
                    if let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), edit_id) {
                        let range = if let Some((a, b)) = doc.large_window_selection {
                            CCursorRange::two(CCursor::new(a), CCursor::new(b))
                        } else {
                            CCursorRange::one(CCursor::new(doc.large_window_cursor_char))
                        };
                        state.cursor.set_char_range(Some(range));
                        state.store(ui.ctx(), edit_id);
                    }
                    doc.pending_cursor_sync = false;
                }

                let mut layouter = |ui: &egui::Ui, s: &str, wrap_w: f32| {
                    let effective_wrap = if word_wrap { wrap_w } else { f32::INFINITY };
                    let mut job = egui::text::LayoutJob::default();
                    job.wrap.max_width = effective_wrap;
                    job.append(
                        s,
                        0.0,
                        egui::text::TextFormat {
                            font_id: font_id.clone(),
                            color: default_fg,
                            line_height: Some(target_line_h),
                            valign: egui::Align::Center,
                            ..Default::default()
                        },
                    );
                    layout_hangul(ui, job)
                };

                let pre_rc_sel = doc.large_window_selection;
                let pre_rc_cur = doc.large_window_cursor_char;
                let secondary_pointer = ui.input(|i| {
                    i.pointer.button_pressed(egui::PointerButton::Secondary)
                        || i.pointer.button_down(egui::PointerButton::Secondary)
                        || i.pointer.button_released(egui::PointerButton::Secondary)
                });

                let output = TextEdit::multiline(&mut doc.large_window_text)
                    .id(edit_id)
                    .font(font_id.clone())
                    .code_editor()
                    .frame(false)
                    .margin(egui::Margin::ZERO)
                    .lock_focus(true)
                    .desired_width(editor_desired_w)
                    .desired_rows(min_rows)
                    .interactive(!read_only)
                    .layouter(&mut layouter)
                    .show(ui);

                let mut preserved_rc_sel = false;
                if (secondary_pointer || output.response.secondary_clicked())
                    && pre_rc_sel.is_some()
                {
                    if let Some((sa, sb)) = pre_rc_sel {
                        doc.large_window_selection = Some((sa, sb));
                        doc.large_window_cursor_char = pre_rc_cur;
                        if let Some(mut state) =
                            egui::text_edit::TextEditState::load(ui.ctx(), edit_id)
                        {
                            state.cursor.set_char_range(Some(CCursorRange::two(
                                CCursor::new(sa),
                                CCursor::new(sb),
                            )));
                            state.store(ui.ctx(), edit_id);
                        }
                        preserved_rc_sel = true;
                        ui.ctx().request_repaint();
                    }
                }

                if !output.response.has_focus() {
                    if let Some((sa, sb)) = doc.large_window_selection {
                        if sa < sb {
                            let sel_bg = theme.selection_bg.to_color32();
                            let hl = Color32::from_rgba_unmultiplied(
                                sel_bg.r(),
                                sel_bg.g(),
                                sel_bg.b(),
                                if theme.is_dark { 115 } else { 105 },
                            );
                            crate::ui::wysiwyg::paint_galley_selection_range(
                                ui.painter(),
                                output.galley_pos,
                                &output.galley,
                                sa,
                                sb,
                                hl,
                            );
                        }
                    }
                }

                if !preserved_rc_sel {
                    if let Some(cc_range) = output.cursor_range {
                        let a = cc_range.primary.ccursor.index;
                        let b = cc_range.secondary.ccursor.index;
                        let prev = doc.large_window_cursor_char;
                        doc.large_window_cursor_char = a;
                        doc.large_window_selection = if a != b {
                            Some((a.min(b), a.max(b)))
                        } else {
                            None
                        };
                        if a != prev {
                            ui.ctx().request_repaint();
                        }
                    }
                }

                if output.response.changed() {
                    doc.large_window_dirty = true;
                    doc.is_dirty = true;
                    doc.edit_revision += 1;
                }
                    });
                })
            })
            .inner;

        // Horizontally-fixed, vertically-synced line numbers for the current 500-line window
        if let Some(gutter_rect) = large_gutter_rect {
            let base_y = large_editor_top_y
                .unwrap_or_else(|| gutter_rect.top() - large_scroll_out.state.offset.y);
            let gp = ui.painter_at(gutter_rect);
            gp.rect_filled(gutter_rect, 0.0, theme.gutter_bg.to_color32());
            gp.line_segment(
                [gutter_rect.right_top(), gutter_rect.right_bottom()],
                Stroke::new(1.0_f32, border),
            );
            let first_vis = ((large_viewport_y.0 / row_h).floor() as usize).saturating_sub(2);
            let last_vis = (((large_viewport_y.1 / row_h).ceil() as usize) + 4).min(local_line_count);
            for l0 in first_vis..last_vis {
                let y = base_y + (l0 as f32) * row_h;
                let is_cur = l0 + 1 == local_cur_line_1;
                if is_cur && highlight_cur_line {
                    gp.rect_filled(
                        Rect::from_min_size(pos2(gutter_rect.left(), y), vec2(gutter_w - 1.0, row_h)),
                        0.0,
                        theme.current_line_bg.to_color32(),
                    );
                }
                let num_col = if is_cur {
                    theme.gutter_active_fg.to_color32()
                } else {
                    theme.gutter_fg.to_color32()
                };
                gp.text(
                    pos2(gutter_rect.right() - 10.0, y + row_h * 0.5),
                    Align2::RIGHT_CENTER,
                    format!("{}", win_start + l0 + 1),
                    font_id.clone(),
                    num_col,
                );
            }
        }
    }
    /// Recursively render the binary split-pane layout tree with draggable splitters.
    #[allow(clippy::too_many_arguments)]
    fn render_split_node(
        &mut self,
        ui: &mut egui::Ui,
        node: &SplitNode,
        path: &mut Vec<bool>,
        size: Vec2,
        border: Color32,
        accent: Color32,
        ratio_updates: &mut Vec<(Vec<bool>, f32)>,
    ) {
        match node {
            SplitNode::Leaf(pane_id) => {
                ui.allocate_ui_with_layout(
                    size,
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        let clip = ui.clip_rect().intersect(ui.max_rect());
                        ui.set_clip_rect(clip);
                        self.render_view_pane(ui, *pane_id);
                    },
                );
            }
            SplitNode::Split {
                dir,
                ratio,
                first,
                second,
            } => {
                let div_thick = 5.0_f32;
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                match dir {
                    SplitDir::Horizontal => {
                        let avail_w = (size.x - div_thick).max(120.0);
                        let min_pane = 120.0_f32.min(avail_w * 0.45);
                        let first_w = (avail_w * *ratio)
                            .clamp(min_pane, (avail_w - min_pane).max(min_pane));
                        let second_w = (avail_w - first_w).max(min_pane);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            path.push(false);
                            self.render_split_node(
                                ui,
                                first,
                                path,
                                vec2(first_w, size.y),
                                border,
                                accent,
                                ratio_updates,
                            );
                            path.pop();

                            let (div_r, div_resp) = ui.allocate_exact_size(
                                vec2(div_thick, size.y),
                                Sense::click_and_drag(),
                            );
                            let active = div_resp.hovered() || div_resp.dragged();
                            if active {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                            }
                            if div_resp.dragged() {
                                let dx = div_resp.drag_delta().x;
                                if dx != 0.0 {
                                    ratio_updates.push((
                                        path.clone(),
                                        ((first_w + dx) / avail_w).clamp(0.15, 0.85),
                                    ));
                                }
                            } else if div_resp.double_clicked() {
                                ratio_updates.push((path.clone(), 0.5));
                            }
                            let cx = div_r.center().x;
                            let stroke = if active {
                                Stroke::new(2.0_f32, accent)
                            } else {
                                Stroke::new(1.0_f32, border)
                            };
                            ui.painter().line_segment(
                                [pos2(cx, div_r.top()), pos2(cx, div_r.bottom())],
                                stroke,
                            );

                            path.push(true);
                            self.render_split_node(
                                ui,
                                second,
                                path,
                                vec2(second_w, size.y),
                                border,
                                accent,
                                ratio_updates,
                            );
                            path.pop();
                        });
                    }
                    SplitDir::Vertical => {
                        let avail_h = (size.y - div_thick).max(120.0);
                        let min_pane = 100.0_f32.min(avail_h * 0.45);
                        let first_h = (avail_h * *ratio)
                            .clamp(min_pane, (avail_h - min_pane).max(min_pane));
                        let second_h = (avail_h - first_h).max(min_pane);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            path.push(false);
                            self.render_split_node(
                                ui,
                                first,
                                path,
                                vec2(size.x, first_h),
                                border,
                                accent,
                                ratio_updates,
                            );
                            path.pop();

                            let (div_r, div_resp) = ui.allocate_exact_size(
                                vec2(size.x, div_thick),
                                Sense::click_and_drag(),
                            );
                            let active = div_resp.hovered() || div_resp.dragged();
                            if active {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                            }
                            if div_resp.dragged() {
                                let dy = div_resp.drag_delta().y;
                                if dy != 0.0 {
                                    ratio_updates.push((
                                        path.clone(),
                                        ((first_h + dy) / avail_h).clamp(0.15, 0.85),
                                    ));
                                }
                            } else if div_resp.double_clicked() {
                                ratio_updates.push((path.clone(), 0.5));
                            }
                            let cy = div_r.center().y;
                            let stroke = if active {
                                Stroke::new(2.0_f32, accent)
                            } else {
                                Stroke::new(1.0_f32, border)
                            };
                            ui.painter().line_segment(
                                [pos2(div_r.left(), cy), pos2(div_r.right(), cy)],
                                stroke,
                            );

                            path.push(true);
                            self.render_split_node(
                                ui,
                                second,
                                path,
                                vec2(size.x, second_h),
                                border,
                                accent,
                                ratio_updates,
                            );
                            path.pop();
                        });
                    }
                }
            }
        }
    }
}

impl eframe::App for VeloPadApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Deduplicate double spaces emitted by macOS Korean IME (Ime::Commit + Event::Text(" "))
        let now = Instant::now();
        ctx.input_mut(|i| {
            deduplicate_ime_space_events(&mut i.events, &mut self.last_ime_space_commit, now);
        });

        self.poll_background_search(ctx);
        self.poll_update_events(ctx);
        for path in macos_bridge::drain_pending_open_paths() {
            self.open_path_or_folder(&path);
        }

        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        for p in dropped {
            self.open_path_or_folder(&p);
        }

        if self.last_file_poll.elapsed() > Duration::from_millis(1500) {
            self.last_file_poll = Instant::now();
            let syntax = &self.syntax;
            let mut ext_detected: Option<(u64, bool)> = None;
            for pane in &mut self.panes {
                for doc in &mut pane.docs {
                    if doc.tail_monitoring {
                        if doc.check_external_change() {
                            if doc.reload_from_disk(syntax).is_ok() {
                                let end = doc.text.chars().count();
                                doc.cursor_char = end;
                                doc.pending_cursor_sync = true;
                                doc.pending_scroll_line = Some(doc.line_count());
                            }
                        }
                    } else if ext_detected.is_none() && self.external_prompt.is_none() {
                        if let Some(ref p) = doc.path {
                            if doc.last_disk_mtime.is_some() && !p.exists() {
                                ext_detected = Some((doc.id, true));
                            } else if doc.check_external_change() {
                                ext_detected = Some((doc.id, false));
                            }
                        }
                    }
                }
            }
            if let Some(ev) = ext_detected {
                self.external_prompt = Some(ev);
            }
        }

        // Track live window position, size & maximized state so they are restored on next launch
        ctx.input(|i| {
            let vp = i.viewport();
            if !vp.minimized.unwrap_or(false) {
                let is_max = vp.maximized.unwrap_or(false);
                self.settings.window_maximized = is_max;
                if !is_max {
                    if let Some(outer) = vp.outer_rect {
                        let p = outer.min;
                        if p.x.is_finite() && p.y.is_finite() {
                            self.settings.window_pos = Some([p.x, p.y]);
                        }
                    }
                    if let Some(inner) = vp.inner_rect {
                        let sz = inner.size();
                        if sz.x.is_finite() && sz.y.is_finite() && sz.x >= 720.0 && sz.y >= 480.0 {
                            self.settings.window_size = Some([sz.x, sz.y]);
                        }
                    }
                }
            }
        });

        // Handle macOS Cmd+Q / Dock Quit and window close button with unsaved-changes safety
        if macos_bridge::take_quit_request() {
            self.begin_quit();
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            if !self.allow_quit && self.quit_needs_prompt() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.begin_quit();
            }
        }
        macos_bridge::set_allow_terminate(self.allow_quit || !self.quit_needs_prompt());
        if self.request_quit_now {
            self.request_quit_now = false;
            self.flush_backup_now();
            save_settings(&self.settings);
            macos_bridge::set_allow_terminate(true);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        // Crash-safe debounced + focus-loss + periodic auto-backup!
        if self.settings.auto_backup || self.settings.restore_session {
            let fp = self.compute_state_fingerprint();
            if fp != self.last_state_fingerprint {
                self.backup_dirty = true;
                self.last_edit_at = Some(Instant::now());
                self.last_state_fingerprint = fp;
            }
            let focused_now = ctx.input(|i| i.focused);
            let lost_focus = self.was_focused && !focused_now;
            self.was_focused = focused_now;

            let debounce_ready = self
                .last_edit_at
                .map(|t| t.elapsed() >= Duration::from_millis(800))
                .unwrap_or(false);
            let max_interval_hit =
                self.backup_dirty && self.last_backup_save.elapsed() >= Duration::from_secs(3);
            let periodic_sweep = self.last_backup_save.elapsed() >= Duration::from_secs(10);

            if (self.backup_dirty && (debounce_ready || max_interval_hit || lost_focus))
                || periodic_sweep
            {
                self.flush_backup_now();
            } else if self.backup_dirty {
                ctx.request_repaint_after(Duration::from_millis(850));
            }
        }

        let win_title = {
            let d = self.active_doc();
            let star = if d.is_dirty { "* " } else { "" };
            let full = d
                .path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| d.title.clone());
            format!("{}{} — VeloPad", star, normalize_display_text(&full))
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(win_title));

        self.handle_shortcuts(ctx);
        self.render_menu_bar(ctx);
        self.render_toolbar(ctx);
        self.render_status_bar(ctx);
        ui_panels::render_left_panels(self, ctx);
        ui_panels::render_right_panels(self, ctx);
        ui_panels::render_bottom_panels(self, ctx);

        // Zero-margin seamless CentralPanel filled with active theme editor background!
        let editor_bg = self.active_theme().editor_bg.to_color32();
        let border = self.active_theme().border_color.to_color32();
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(editor_bg))
            .show(ctx, |ui| {
                if self.distraction_free {
                    ui.horizontal(|ui| {
                        ui.add_space(6.0);
                        if ui.small_button(self.tx("Exit Distraction-Free Mode")).clicked() {
                            self.distraction_free = false;
                        }
                    });
                }
                if self.show_markdown_preview {
                    let div_w = 6.0;
                    let avail_w = (ui.available_width() - div_w).max(200.0);
                    let min_pane = 160.0_f32.min(avail_w * 0.4);
                    let left_w = (avail_w * self.preview_split_ratio)
                        .clamp(min_pane, (avail_w - min_pane).max(min_pane));
                    let right_w = (avail_w - left_w).max(min_pane);
                    let h = ui.available_height();
                    let theme = self.active_theme().clone();
                    let accent = theme.tab_accent.to_color32();
                    let tr_hdr = self.t().panel_preview;
                    let preview_lang = self.ui_lang();
                    let (src_text, ext_str, doc_title) = {
                        let d = self.active_doc();
                        (
                            d.text.clone(),
                            d.path
                                .as_ref()
                                .and_then(|p| p.extension())
                                .and_then(|e| e.to_str())
                                .map(|s| s.to_ascii_lowercase()),
                            d.title.clone(),
                        )
                    };
                    let mut preview_close = false;
                    let mut preview_export = false;
                    let mut preview_copied_rich = false;
                    let mut new_ratio: Option<f32> = None;

                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(
                            Vec2::new(left_w, h),
                            egui::Layout::top_down(egui::Align::LEFT),
                            |ui| {
                                // Keep editor overlays (edge guide, indent guides) inside the left pane.
                                let clip = ui.clip_rect().intersect(ui.max_rect());
                                ui.set_clip_rect(clip);
                                self.render_view_pane(ui, self.active_pane_id);
                            },
                        );

                        // Draggable splitter handle (double-click to reset 50/50)
                        let (div_r, div_resp) =
                            ui.allocate_exact_size(vec2(div_w, h), Sense::click_and_drag());
                        let active = div_resp.hovered() || div_resp.dragged();
                        if active {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                        }
                        if div_resp.dragged() {
                            let delta_x = div_resp.drag_delta().x;
                            if delta_x != 0.0 {
                                new_ratio = Some(((left_w + delta_x) / avail_w).clamp(0.15, 0.85));
                            }
                        } else if div_resp.double_clicked() {
                            new_ratio = Some(0.5);
                        }
                        let cx = div_r.center().x;
                        let stroke = if active {
                            Stroke::new(2.0_f32, accent)
                        } else {
                            Stroke::new(1.5_f32, border)
                        };
                        ui.painter()
                            .line_segment([pos2(cx, div_r.top()), pos2(cx, div_r.bottom())], stroke);

                        ui.allocate_ui_with_layout(
                            Vec2::new(right_w, h),
                            egui::Layout::top_down(egui::Align::LEFT),
                            |ui| {
                                let clip = ui.clip_rect().intersect(ui.max_rect());
                                ui.set_clip_rect(clip);
                                let act = render_markdown_mermaid_pane(
                                    ui,
                                    &src_text,
                                    ext_str.as_deref(),
                                    &theme,
                                    &self.syntax,
                                    &self.cached_syn_theme,
                                    &mut self.preview_zoom,
                                    tr_hdr,
                                    preview_lang,
                                );
                                preview_close = act.close;
                                preview_export = act.export_html;
                                preview_copied_rich = act.copied_rich;
                            },
                        );
                    });

                    if let Some(r) = new_ratio {
                        self.preview_split_ratio = r;
                    }

                    if preview_copied_rich {
                        self.status_message = "Copied rich text (RTF) to clipboard".to_string();
                    }
                    if preview_close {
                        self.show_markdown_preview = false;
                    }
                    if preview_export {
                        let html = export_markdown_mermaid_html(&src_text, &doc_title, &theme);
                        if let Some(p) = rfd::FileDialog::new()
                            .set_file_name(format!("{}.preview.html", doc_title))
                            .save_file()
                        {
                            if std::fs::write(&p, html).is_ok() {
                                self.status_message = format!("Exported HTML to {}", p.display());
                            }
                        }
                    }
                } else if self.is_split() {
                    let tree = self.split_tree.clone();
                    let accent = self.active_theme().tab_accent.to_color32();
                    let avail = ui.available_size();
                    let mut ratio_updates: Vec<(Vec<bool>, f32)> = Vec::new();
                    let mut path = Vec::new();
                    self.render_split_node(
                        ui,
                        &tree,
                        &mut path,
                        avail,
                        border,
                        accent,
                        &mut ratio_updates,
                    );
                    for (p, r) in ratio_updates {
                        self.split_tree.set_ratio_at_path(&p, r);
                    }
                } else {
                    let root_id = self.split_tree.first_leaf();
                    self.render_view_pane(ui, root_id);
                }
            });

        // Auto-Completion Popup
        if self.show_autocomplete {
            let mut open = self.show_autocomplete;
            let mut chosen: Option<String> = None;
            egui::Window::new(self.tx("Auto-Complete"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(220.0)
                .show(ctx, |ui| {
                    ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                        for item in &self.autocomplete_items {
                            if ui.selectable_label(false, item).clicked() {
                                chosen = Some(item.clone());
                            }
                        }
                    });
                });
            if let Some(word) = chosen {
                let prefix = self.active_doc().current_word();
                if let Some(rest) = word.strip_prefix(&prefix) {
                    self.active_doc_mut().replace_selection_or_insert(rest);
                } else {
                    self.active_doc_mut().replace_selection_or_insert(&word);
                }
                open = false;
            }
            self.show_autocomplete = open;
        }

        ui_panels::render_dialogs(self, ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.flush_backup_now();
        save_settings(&self.settings);
    }
}

fn toolbar_sep(ui: &mut egui::Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(8.0, 18.0), Sense::hover());
    ui.painter().line_segment(
        [pos2(r.center().x, r.top() + 2.0), pos2(r.center().x, r.bottom() - 2.0)],
        Stroke::new(1.0_f32, color),
    );
}

fn status_sep(ui: &mut egui::Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(2.0, 14.0), Sense::hover());
    ui.painter().line_segment(
        [pos2(r.center().x, r.top()), pos2(r.center().x, r.bottom())],
        Stroke::new(1.0_f32, color),
    );
}

/// Scan `root` for the first file whose function/symbol list contains `word`.
/// Files larger than 2 MB and binary files are skipped.
fn find_symbol_definition(
    root: &Path,
    word: &str,
    syntax: &SyntaxEngine,
    skip: Option<&Path>,
) -> Option<(PathBuf, usize)> {
    let walker = walkdir::WalkDir::new(root)
        .max_depth(12)
        .into_iter()
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            !(name.starts_with('.') || name == "target" || name == "node_modules")
        });
    for entry in walker.flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if Some(path) == skip {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            if meta.len() > 2 * 1024 * 1024 {
                continue;
            }
        }
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        if bytes.iter().take(4096).any(|&b| b == 0) {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        let first_line = text.lines().next().unwrap_or("");
        let lang = syntax.detect_language(Some(path), first_line);
        if lang == "Plain Text" {
            continue;
        }
        if let Some(sym) = parse_function_list(&text, &lang)
            .into_iter()
            .find(|s| s.name == word)
        {
            return Some((path.to_path_buf(), sym.line_1));
        }
    }
    None
}

fn parse_path_with_line(p: &Path) -> (PathBuf, Option<usize>) {
    if p.exists() {
        return (p.to_path_buf(), None);
    }
    if let Some(s) = p.to_str() {
        if let Some((file_part, line_part)) = s.rsplit_once(':') {
            if let Ok(ln) = line_part.parse::<usize>() {
                let pb = PathBuf::from(file_part);
                if pb.exists() {
                    return (pb, Some(ln));
                }
            }
        }
    }
    (p.to_path_buf(), None)
}

fn ordinal(n: u8) -> &'static str {
    match n {
        1 => "1st",
        2 => "2nd",
        3 => "3rd",
        4 => "4th",
        _ => "5th",
    }
}

/// Prevent macOS Korean IME from inserting two spaces on a single Space keypress.
/// Depending on macOS/winit timing, Space while Korean IME is active can emit both
/// an `ImeEvent::Commit` containing a trailing/standalone space AND a duplicate
/// `ImeEvent::Commit(" ")` or `Event::Text(" ")` in the same or immediate next frame.
fn deduplicate_ime_space_events(
    events: &mut Vec<egui::Event>,
    last_ime_space_commit: &mut Option<Instant>,
    now: Instant,
) {
    let has_ime_event = events.iter().any(|ev| matches!(ev, egui::Event::Ime(_)));
    let has_ime_space_commit = events.iter().any(|ev| {
        matches!(ev, egui::Event::Ime(egui::ImeEvent::Commit(s)) if s == " " || s.ends_with(' '))
    });
    let recent_ime_space = last_ime_space_commit
        .map(|t| now.saturating_duration_since(t) <= Duration::from_millis(35))
        .unwrap_or(false);

    if has_ime_space_commit {
        let mut kept_space_commit = false;
        events.retain(|ev| match ev {
            egui::Event::Ime(egui::ImeEvent::Commit(s)) if s == " " => {
                if kept_space_commit {
                    false
                } else {
                    kept_space_commit = true;
                    true
                }
            }
            egui::Event::Ime(egui::ImeEvent::Commit(s)) if s.ends_with(' ') => {
                kept_space_commit = true;
                true
            }
            egui::Event::Text(t) if t == " " => false,
            _ => true,
        });
        *last_ime_space_commit = Some(now);
    } else if recent_ime_space {
        let mut dropped = false;
        events.retain(|ev| {
            if !dropped && matches!(ev, egui::Event::Text(t) if t == " ") {
                dropped = true;
                false
            } else {
                true
            }
        });
        if dropped {
            *last_ime_space_commit = None;
        }
    } else if has_ime_event {
        let mut kept_text_space = false;
        events.retain(|ev| match ev {
            egui::Event::Text(t) if t == " " => {
                if kept_text_space {
                    false
                } else {
                    kept_text_space = true;
                    true
                }
            }
            _ => true,
        });
    }
}

#[cfg(test)]
mod ime_space_tests {
    use super::*;
    use egui::{Event, ImeEvent};

    #[test]
    fn deduplicates_commit_space_and_text_space_in_same_frame() {
        let mut last = None;
        let now = Instant::now();
        let mut events = vec![
            Event::Ime(ImeEvent::Commit("글".to_string())),
            Event::Ime(ImeEvent::Commit(" ".to_string())),
            Event::Text(" ".to_string()),
        ];
        deduplicate_ime_space_events(&mut events, &mut last, now);
        assert_eq!(events.len(), 2);
        assert!(matches!(&events[0], Event::Ime(ImeEvent::Commit(s)) if s == "글"));
        assert!(matches!(&events[1], Event::Ime(ImeEvent::Commit(s)) if s == " "));
        assert!(last.is_some());
    }

    #[test]
    fn deduplicates_trailing_space_commit_and_extra_commit_space() {
        let mut last = None;
        let now = Instant::now();
        let mut events = vec![
            Event::Ime(ImeEvent::Commit("글 ".to_string())),
            Event::Ime(ImeEvent::Commit(" ".to_string())),
            Event::Text(" ".to_string()),
        ];
        deduplicate_ime_space_events(&mut events, &mut last, now);
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], Event::Ime(ImeEvent::Commit(s)) if s == "글 "));
    }

    #[test]
    fn suppresses_stray_text_space_immediately_after_ime_space_commit() {
        let now = Instant::now();
        let mut last = Some(now);
        let mut events = vec![Event::Text(" ".to_string())];
        deduplicate_ime_space_events(&mut events, &mut last, now + Duration::from_millis(10));
        assert!(events.is_empty());
        assert!(last.is_none());

        // Normal space after >35ms is preserved
        let mut last2 = Some(now);
        let mut events2 = vec![Event::Text(" ".to_string())];
        deduplicate_ime_space_events(&mut events2, &mut last2, now + Duration::from_millis(120));
        assert_eq!(events2.len(), 1);
    }
}
