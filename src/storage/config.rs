use crate::i18n::UiLang;
use crate::storage::backup::atomic_write_bytes;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ProxyMode {
    /// Follow environment variables (`HTTPS_PROXY`/`HTTP_PROXY`/`ALL_PROXY`) or macOS System Proxy settings.
    #[default]
    System,
    /// Connect directly and bypass any system/environment proxy.
    None,
    /// Use a manually configured proxy server.
    Manual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProxySettings {
    pub mode: ProxyMode,
    /// Proxy server URL, e.g. `http://proxy.company.com:8080` or `socks5://127.0.0.1:1080`.
    pub url: String,
    /// Optional proxy authentication username.
    pub username: String,
    /// Optional proxy authentication password.
    pub password: String,
    /// Comma-separated hosts that bypass the proxy, e.g. `localhost,127.0.0.1,.local`.
    pub no_proxy: String,
}

impl Default for ProxySettings {
    fn default() -> Self {
        Self {
            mode: ProxyMode::System,
            url: String::new(),
            username: String::new(),
            password: String::new(),
            no_proxy: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub ui_lang: Option<UiLang>,
    pub theme_name: String,
    pub font_size: f32,
    pub line_spacing: f32,
    pub font_family: String,
    pub tab_width: usize,
    pub replace_tab_by_space: bool,
    pub word_wrap: bool,
    pub show_line_numbers: bool,
    pub show_whitespace: bool,
    pub show_eol: bool,
    pub show_indent_guide: bool,
    pub show_edge_line: bool,
    pub edge_column: usize,
    pub highlight_current_line: bool,
    pub smart_highlighting: bool,
    pub auto_indent: bool,
    pub auto_close_brackets: bool,
    pub show_toolbar: bool,
    pub show_status_bar: bool,
    pub show_folder_panel: bool,
    pub show_doc_list_panel: bool,
    pub show_function_list: bool,
    pub show_minimap: bool,
    pub show_clipboard_panel: bool,
    pub show_ascii_panel: bool,
    pub sync_vertical_scroll: bool,
    pub restore_session: bool,
    pub auto_backup: bool,
    pub recent_files: Vec<PathBuf>,
    pub workspace_root: Option<PathBuf>,
    pub window_pos: Option<[f32; 2]>,
    pub window_size: Option<[f32; 2]>,
    pub window_maximized: bool,
    pub auto_check_updates: bool,
    pub skipped_update_version: Option<String>,
    pub proxy: ProxySettings,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            ui_lang: None,
            theme_name: "DarkModeDefault".to_string(),
            font_size: 13.5,
            line_spacing: 1.1,
            font_family: String::new(),
            tab_width: 4,
            replace_tab_by_space: true,
            word_wrap: false,
            show_line_numbers: true,
            show_whitespace: false,
            show_eol: false,
            show_indent_guide: true,
            show_edge_line: true,
            edge_column: 100,
            highlight_current_line: true,
            smart_highlighting: true,
            auto_indent: true,
            auto_close_brackets: true,
            show_toolbar: true,
            show_status_bar: true,
            show_folder_panel: false,
            show_doc_list_panel: false,
            show_function_list: false,
            show_minimap: true,
            show_clipboard_panel: false,
            show_ascii_panel: false,
            sync_vertical_scroll: false,
            restore_session: true,
            auto_backup: true,
            recent_files: Vec::new(),
            workspace_root: None,
            window_pos: None,
            window_size: None,
            window_maximized: false,
            auto_check_updates: true,
            skipped_update_version: None,
            proxy: ProxySettings::default(),
        }
    }
}

pub fn app_data_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("VeloPad")
}

pub fn settings_path() -> PathBuf {
    app_data_dir().join("settings.json")
}

pub fn session_path() -> PathBuf {
    app_data_dir().join("session.json")
}

pub fn macros_path() -> PathBuf {
    app_data_dir().join("macros.json")
}

pub fn load_settings() -> AppSettings {
    let p = settings_path();
    if let Ok(s) = std::fs::read_to_string(p) {
        if let Ok(cfg) = serde_json::from_str::<AppSettings>(&s) {
            return cfg;
        }
    }
    AppSettings::default()
}

pub fn save_settings(cfg: &AppSettings) {
    let p = settings_path();
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let _ = atomic_write_bytes(&p, json.as_bytes());
    }
}

pub fn push_recent(cfg: &mut AppSettings, path: &Path) {
    cfg.recent_files.retain(|p| p != path);
    cfg.recent_files.insert(0, path.to_path_buf());
    cfg.recent_files.truncate(20);
}
