use crate::i18n::{tx, UiLang};
use crate::storage::config::{save_settings, ProxyMode, ProxySettings};
use crate::ui::app::VeloPadApp;
use crate::ui::fonts::{configure_fonts, monospace_font_names, SYSTEM_FONT_LABEL};
use crate::ui::normalize_display_text;
use crate::ui::text_layout::layout_hangul_singleline;
use egui::{Align, Align2, ComboBox, Grid, Id, Layout, ScrollArea, Slider, TextEdit};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum PreferencesCategory {
    #[default]
    Appearance,
    Editing,
    EditorDisplay,
    SessionAndBackup,
    UpdatesAndNetwork,
}

impl PreferencesCategory {
    const ALL: [Self; 5] = [
        Self::Appearance,
        Self::Editing,
        Self::EditorDisplay,
        Self::SessionAndBackup,
        Self::UpdatesAndNetwork,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Editing => "Editing",
            Self::EditorDisplay => "Editor Display",
            Self::SessionAndBackup => "Session and Backup",
            Self::UpdatesAndNetwork => "Updates and Network",
        }
    }
}

pub(super) fn render_preferences(app: &mut VeloPadApp, ctx: &egui::Context) {
    let Some(mut category) = app.preferences_category else {
        return;
    };

    let lang = app.ui_lang();
    let tr = app.t();
    let mut open = true;
    let mut close_now = false;

    preferences_window(ctx, tr.dlg_prefs_title)
        .open(&mut open)
        .show(ctx, |ui| {
            show_sections(ui, lang, &mut category, |ui, category| {
                show_category(ui, app, ctx, category);
            });
            show_actions(ui, |ui| {
                if ui.button(tr.dlg_save_prefs).clicked() {
                    save_settings(&app.settings);
                    app.status_message = tx(lang, "Preferences saved.").to_string();
                    close_now = true;
                }
                if category == PreferencesCategory::Appearance
                    && ui.button(tr.settings_style_config).clicked()
                {
                    app.show_style_configurator = true;
                    close_now = true;
                }
            });
        });

    app.preferences_category = (open && !close_now).then_some(category);
}

fn preferences_window<'open>(ctx: &egui::Context, title: &str) -> egui::Window<'open> {
    let mut frame = egui::Frame::window(&ctx.style());
    frame.inner_margin.top = 7.0;
    frame.inner_margin.bottom = 7.0;
    egui::Window::new(title)
        .id(Id::new("preferences"))
        .frame(frame)
        .collapsible(false)
        .auto_sized()
        .default_width(640.0)
        .min_width(640.0)
        .pivot(Align2::CENTER_CENTER)
        .default_pos(ctx.screen_rect().center())
}

fn show_sections(
    ui: &mut egui::Ui,
    lang: UiLang,
    category: &mut PreferencesCategory,
    show_options: impl FnOnce(&mut egui::Ui, PreferencesCategory),
) {
    let navigation = ui.horizontal_wrapped(|ui| {
        for item in PreferencesCategory::ALL {
            ui.selectable_value(category, item, tx(lang, item.label()));
        }
    });
    ui.add(egui::Separator::default().spacing(1.0));

    // Leave room for the navigation, title bar and save button.
    let max_height =
        (ui.ctx().screen_rect().height() - navigation.response.rect.height() - 120.0).max(60.0);
    ScrollArea::vertical()
        .id_salt(category.label())
        .max_height(max_height)
        .auto_shrink([false, true])
        .show(ui, |ui| show_options(ui, *category));
}

fn show_actions(ui: &mut egui::Ui, add_buttons: impl FnOnce(&mut egui::Ui)) {
    ui.add(egui::Separator::default().spacing(1.0));
    // Top-align the buttons so the footer doesn't use the remaining window height.
    ui.with_layout(Layout::right_to_left(Align::Min), add_buttons);
}

fn show_category(
    ui: &mut egui::Ui,
    app: &mut VeloPadApp,
    ctx: &egui::Context,
    category: PreferencesCategory,
) {
    let lang = app.ui_lang();
    let t = |key| tx(lang, key);
    let tr = app.t();
    let settings = &mut app.settings;
    match category {
        PreferencesCategory::Appearance => show_appearance(ui, app, ctx),
        PreferencesCategory::Editing => {
            ui.horizontal(|ui| {
                ui.label(t("Tab Width:"));
                ui.add(Slider::new(&mut settings.tab_width, 1..=16));
            });
            ui.checkbox(
                &mut settings.replace_tab_by_space,
                t("Replace Tab by Spaces"),
            );
            ui.checkbox(&mut settings.auto_indent, t("Auto-Indent on Enter"));
            ui.checkbox(
                &mut settings.auto_close_brackets,
                t("Auto-Close Brackets & Quotes"),
            );
        }
        PreferencesCategory::EditorDisplay => {
            Grid::new("preferences_display")
                .num_columns(2)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    ui.label(t("Line Spacing:"));
                    ui.add(
                        Slider::new(&mut settings.line_spacing, 1.0..=2.2)
                            .step_by(0.05)
                            .fixed_decimals(2),
                    );
                    ui.end_row();

                    ui.label(t("Vertical Edge Column:"));
                    ui.add(Slider::new(&mut settings.edge_column, 40..=200));
                    ui.end_row();
                });
            ui.add_space(6.0);
            ui.checkbox(&mut settings.word_wrap, tr.view_word_wrap);
            ui.checkbox(
                &mut settings.show_line_numbers,
                t("Show Line Numbers Gutter"),
            );
            ui.checkbox(&mut settings.show_indent_guide, t("Show Indent Guides"));
            ui.checkbox(
                &mut settings.highlight_current_line,
                tr.view_highlight_cur_line,
            );
            ui.checkbox(&mut settings.smart_highlighting, tr.view_smart_highlight);
            ui.checkbox(&mut settings.show_edge_line, tr.view_edge_guide);
            ui.checkbox(&mut settings.show_whitespace, tr.view_show_ws);
            ui.checkbox(&mut settings.show_eol, tr.view_show_eol);
        }
        PreferencesCategory::SessionAndBackup => {
            ui.checkbox(
                &mut settings.restore_session,
                t("Remember Current Session for Next Launch"),
            );
            ui.checkbox(
                &mut settings.auto_backup,
                t("Enable Session Snapshot & Periodic Backup"),
            );
        }
        PreferencesCategory::UpdatesAndNetwork => {
            ui.checkbox(
                &mut settings.auto_check_updates,
                t("Check for Updates Automatically on Startup"),
            );
            ui.add_space(8.0);
            ui.strong(t("Network Proxy"));
            show_proxy(ui, &mut settings.proxy, lang);
        }
    }
}

fn show_appearance(ui: &mut egui::Ui, app: &mut VeloPadApp, ctx: &egui::Context) {
    let lang = app.ui_lang();
    let tr = app.t();
    let mut selected_lang = lang;
    let mut selected_theme = app.settings.theme_name.clone();
    let mut selected_font = app.settings.font_family.clone();

    Grid::new("preferences_appearance")
        .num_columns(2)
        .spacing([12.0, 6.0])
        .show(ui, |ui| {
            ui.label(tr.settings_ui_lang);
            ComboBox::from_id_salt("preference_language")
                .width(210.0)
                .selected_text(lang.label())
                .show_ui(ui, |ui| {
                    for &option in UiLang::all() {
                        ui.selectable_value(&mut selected_lang, option, option.label());
                    }
                });
            ui.end_row();

            ui.label(tr.dlg_select_theme);
            ComboBox::from_id_salt("preference_theme")
                .width(210.0)
                .selected_text(normalize_display_text(&selected_theme))
                .show_ui(ui, |ui| {
                    for theme in &app.themes {
                        ui.selectable_value(
                            &mut selected_theme,
                            theme.name.clone(),
                            normalize_display_text(&theme.name),
                        );
                    }
                });
            ui.end_row();

            ui.label(tx(lang, "Editor Font:"));
            let font_label = if selected_font.trim().is_empty() {
                SYSTEM_FONT_LABEL
            } else {
                &selected_font
            };
            ComboBox::from_id_salt("preference_font")
                .width(210.0)
                .selected_text(font_label)
                .show_ui(ui, |ui| {
                    for name in monospace_font_names() {
                        let value = if name == SYSTEM_FONT_LABEL {
                            String::new()
                        } else {
                            name.clone()
                        };
                        ui.selectable_value(&mut selected_font, value, name);
                    }
                });
            ui.end_row();

            ui.label(tx(lang, "Editor Font Size:"));
            ui.add(Slider::new(&mut app.settings.font_size, 9.0..=32.0));
            ui.end_row();
        });

    if selected_lang != lang {
        app.set_ui_lang(selected_lang);
    }
    if selected_theme != app.settings.theme_name {
        app.select_theme_by_name(&selected_theme, ctx);
    }
    if selected_font != app.settings.font_family {
        app.settings.font_family = selected_font;
        configure_fonts(ctx, Some(&app.settings.font_family));
        save_settings(&app.settings);
        let name = if app.settings.font_family.is_empty() {
            SYSTEM_FONT_LABEL
        } else {
            &app.settings.font_family
        };
        app.status_message = format!("Editor font: {}", name);
    }
}

fn show_proxy(ui: &mut egui::Ui, proxy: &mut ProxySettings, lang: UiLang) {
    let t = |key| tx(lang, key);
    let mode_label = |mode| match mode {
        ProxyMode::System => t("System Proxy (Auto)"),
        ProxyMode::None => t("No Proxy (Direct)"),
        ProxyMode::Manual => t("Manual Proxy"),
    };
    Grid::new("preferences_proxy")
        .num_columns(2)
        .spacing([12.0, 6.0])
        .show(ui, |ui| {
            ui.label(t("Proxy Mode:"));
            ComboBox::from_id_salt("preference_proxy_mode")
                .width(220.0)
                .selected_text(mode_label(proxy.mode))
                .show_ui(ui, |ui| {
                    for mode in [ProxyMode::System, ProxyMode::None, ProxyMode::Manual] {
                        ui.selectable_value(&mut proxy.mode, mode, mode_label(mode));
                    }
                });
            ui.end_row();

            if proxy.mode == ProxyMode::Manual {
                ui.label(t("Proxy URL:"));
                ui.add(
                    TextEdit::singleline(&mut proxy.url)
                        .layouter(&mut layout_hangul_singleline)
                        .desired_width(220.0)
                        .hint_text("http://proxy.company.com:8080"),
                );
                ui.end_row();

                ui.label(t("Username (Optional):"));
                ui.add(
                    TextEdit::singleline(&mut proxy.username)
                        .layouter(&mut layout_hangul_singleline)
                        .desired_width(220.0),
                );
                ui.end_row();

                ui.label(t("Password (Optional):"));
                ui.add(
                    TextEdit::singleline(&mut proxy.password)
                        .desired_width(220.0)
                        .password(true),
                );
                ui.end_row();

                ui.label(t("No Proxy (Optional):"));
                ui.add(
                    TextEdit::singleline(&mut proxy.no_proxy)
                        .layouter(&mut layout_hangul_singleline)
                        .desired_width(220.0)
                        .hint_text("localhost,127.0.0.1"),
                );
                ui.end_row();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_shrinks_after_switching_to_a_short_category() {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(720.0, 480.0));
        let ctx = egui::Context::default();
        configure_fonts(&ctx, None);
        ctx.style_mut(|style| {
            style.spacing.button_padding = egui::vec2(12.0, 5.0);
            style.spacing.item_spacing = egui::vec2(8.0, 7.0);
            style.spacing.window_margin = egui::Margin::same(14.0);
        });

        for &lang in UiLang::all() {
            let measure = |mut category, rows| {
                let mut height = 0.0;
                let mut open = true;
                for _ in 0..3 {
                    let _ = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(screen),
                            ..Default::default()
                        },
                        |ctx| {
                            height = preferences_window(ctx, crate::i18n::tr(lang).dlg_prefs_title)
                                .open(&mut open)
                                .show(ctx, |ui| {
                                    show_sections(ui, lang, &mut category, |ui, _| {
                                        for _ in 0..rows {
                                            let mut enabled = false;
                                            ui.checkbox(&mut enabled, "Preference");
                                        }
                                    });
                                    show_actions(ui, |ui| {
                                        let _ = ui.button("Save Preferences");
                                    });
                                })
                                .unwrap()
                                .response
                                .rect
                                .height();
                        },
                    );
                }
                height
            };

            let compact = measure(PreferencesCategory::SessionAndBackup, 2);
            let editor = measure(PreferencesCategory::EditorDisplay, 10);
            let long = measure(PreferencesCategory::UpdatesAndNetwork, 50);
            assert!(
                compact < 180.0,
                "{lang:?}: compact dialog is {compact} points high"
            );
            assert!(
                compact < editor && editor < long && long <= screen.height(),
                "{lang:?}: measured heights {compact}, {editor}, {long}"
            );
            assert_eq!(measure(PreferencesCategory::SessionAndBackup, 2), compact);
        }
    }
}
