use egui::Color32;
use quick_xml::events::Event;
use quick_xml::Reader;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use syntect::highlighting::{
    Color as SynColor, FontStyle, ScopeSelectors, StyleModifier, Theme, ThemeItem, ThemeSettings,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NppColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl NppColor {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn from_hex(s: &str) -> Option<Self> {
        let h = s.trim().trim_start_matches('#');
        if h.len() != 6 {
            return None;
        }
        let r = u8::from_str_radix(&h[0..2], 16).ok()?;
        let g = u8::from_str_radix(&h[2..4], 16).ok()?;
        let b = u8::from_str_radix(&h[4..6], 16).ok()?;
        Some(Self { r, g, b })
    }

    pub fn to_hex(self) -> String {
        format!("{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    pub fn to_color32(self) -> Color32 {
        Color32::from_rgb(self.r, self.g, self.b)
    }

    pub fn to_color32_alpha(self, a: u8) -> Color32 {
        Color32::from_rgba_unmultiplied(self.r, self.g, self.b, a)
    }

    pub fn to_syntect(self) -> SynColor {
        SynColor {
            r: self.r,
            g: self.g,
            b: self.b,
            a: 0xFF,
        }
    }

    pub fn from_color32(c: Color32) -> Self {
        Self {
            r: c.r(),
            g: c.g(),
            b: c.b(),
        }
    }

    pub fn is_dark(self) -> bool {
        let lum = 0.299 * (self.r as f32) + 0.587 * (self.g as f32) + 0.114 * (self.b as f32);
        lum < 128.0
    }

    pub fn blend(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            r: ((self.r as f32) * (1.0 - t) + (other.r as f32) * t).round() as u8,
            g: ((self.g as f32) * (1.0 - t) + (other.g as f32) * t).round() as u8,
            b: ((self.b as f32) * (1.0 - t) + (other.b as f32) * t).round() as u8,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NppTokenStyle {
    pub fg: NppColor,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

impl NppTokenStyle {
    pub const fn new(r: u8, g: u8, b: u8, bold: bool, italic: bool) -> Self {
        Self {
            fg: NppColor::rgb(r, g, b),
            bold,
            italic,
            underline: false,
        }
    }

    pub fn font_style_bits(self) -> u8 {
        (if self.bold { 1 } else { 0 })
            | (if self.italic { 2 } else { 0 })
            | (if self.underline { 4 } else { 0 })
    }

    pub fn apply_bits(&mut self, bits: u8) {
        self.bold = (bits & 1) != 0;
        self.italic = (bits & 2) != 0;
        self.underline = (bits & 4) != 0;
    }

    pub fn to_syntect_font_style(self) -> FontStyle {
        let mut fs = FontStyle::empty();
        if self.bold {
            fs |= FontStyle::BOLD;
        }
        if self.italic {
            fs |= FontStyle::ITALIC;
        }
        if self.underline {
            fs |= FontStyle::UNDERLINE;
        }
        fs
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NppTheme {
    pub name: String,
    pub is_dark: bool,
    // Editor & Global Styles
    pub editor_bg: NppColor,
    pub editor_fg: NppColor,
    pub current_line_bg: NppColor,
    pub selection_bg: NppColor,
    pub gutter_bg: NppColor,
    pub gutter_fg: NppColor,
    pub gutter_active_fg: NppColor,
    pub fold_margin_bg: NppColor,
    pub caret_fg: NppColor,
    pub brace_bg: NppColor,
    pub brace_fg: NppColor,
    pub indent_guide_fg: NppColor,
    pub edge_line_fg: NppColor,
    pub smart_highlight_bg: NppColor,
    pub mark_bg: NppColor,
    // Chrome / UI colors derived or customized
    pub chrome_bg: NppColor,
    pub toolbar_bg: NppColor,
    pub tab_bar_bg: NppColor,
    pub tab_active_bg: NppColor,
    pub tab_inactive_bg: NppColor,
    pub tab_accent: NppColor,
    pub border_color: NppColor,
    pub status_bg: NppColor,
    pub status_fg: NppColor,
    pub text_muted: NppColor,
    // Syntax token styles
    pub keyword: NppTokenStyle,
    pub type_name: NppTokenStyle,
    pub string: NppTokenStyle,
    pub comment: NppTokenStyle,
    pub number: NppTokenStyle,
    pub function: NppTokenStyle,
    pub operator: NppTokenStyle,
    pub preprocessor: NppTokenStyle,
    pub tag: NppTokenStyle,
    pub attribute: NppTokenStyle,
    pub variable: NppTokenStyle,
}

impl NppTheme {
    pub fn derive_chrome_from_editor(&mut self) {
        self.is_dark = self.editor_bg.is_dark();
        if self.is_dark {
            self.chrome_bg = self.editor_bg.blend(NppColor::rgb(12, 14, 18), 0.35);
            self.toolbar_bg = self.editor_bg.blend(NppColor::rgb(255, 255, 255), 0.05);
            self.tab_bar_bg = self.editor_bg.blend(NppColor::rgb(0, 0, 0), 0.28);
            self.tab_active_bg = self.editor_bg;
            self.tab_inactive_bg = self.editor_bg.blend(NppColor::rgb(0, 0, 0), 0.14);
            self.border_color = self.editor_bg.blend(NppColor::rgb(255, 255, 255), 0.14);
            self.status_bg = self.editor_bg.blend(NppColor::rgb(0, 0, 0), 0.32);
            self.status_fg = self.editor_fg.blend(NppColor::rgb(180, 190, 205), 0.3);
            self.text_muted = self.editor_fg.blend(self.editor_bg, 0.45);
        } else {
            self.chrome_bg = self.editor_bg.blend(NppColor::rgb(228, 232, 238), 0.75);
            self.toolbar_bg = self.editor_bg.blend(NppColor::rgb(238, 241, 246), 0.85);
            self.tab_bar_bg = self.editor_bg.blend(NppColor::rgb(220, 225, 232), 0.80);
            self.tab_active_bg = self.editor_bg;
            self.tab_inactive_bg = self.editor_bg.blend(NppColor::rgb(230, 234, 240), 0.72);
            self.border_color = self.editor_bg.blend(NppColor::rgb(165, 174, 188), 0.55);
            self.status_bg = self.editor_bg.blend(NppColor::rgb(232, 236, 242), 0.85);
            self.status_fg = NppColor::rgb(42, 48, 58);
            self.text_muted = NppColor::rgb(112, 120, 134);
        }
    }

    pub fn to_syntect_theme(&self) -> Theme {
        let mut items = Vec::new();
        let diff_added = NppTokenStyle::new(
            if self.is_dark { 115 } else { 24 },
            if self.is_dark { 225 } else { 136 },
            if self.is_dark { 135 } else { 52 },
            false,
            false,
        );
        let diff_removed = NppTokenStyle::new(
            if self.is_dark { 245 } else { 195 },
            if self.is_dark { 110 } else { 32 },
            if self.is_dark { 110 } else { 32 },
            false,
            false,
        );
        let rules: &[(&str, NppTokenStyle)] = &[
            ("comment, punctuation.definition.comment", self.comment),
            ("string, punctuation.definition.string, string.quoted, markup.inline.raw, markup.raw", self.string),
            ("constant.numeric, constant.language, constant.character.escape, constant.other.symbol", self.number),
            ("keyword, storage.type, storage.modifier, keyword.control, keyword.other, storage", self.keyword),
            ("entity.name.type, entity.name.class, entity.name.struct, entity.name.enum, entity.name.trait, entity.other.inherited-class, support.type, support.class", self.type_name),
            ("entity.name.function, support.function, meta.function-call, variable.function", self.function),
            ("keyword.operator, punctuation.separator, punctuation.accessor", self.operator),
            ("meta.preprocessor, entity.name.macro, meta.annotation, meta.decorator, support.macro, variable.annotation", self.preprocessor),
            ("entity.name.tag, meta.tag, markup.heading, entity.name.section", self.tag),
            ("entity.other.attribute-name, support.type.property-name, meta.mapping.key, entity.name.tag.yaml", self.attribute),
            ("variable, variable.parameter, variable.other, variable.language, support.constant", self.variable),
            ("markup.bold", NppTokenStyle { fg: self.keyword.fg, bold: true, italic: false, underline: false }),
            ("markup.italic, markup.quote", NppTokenStyle { fg: self.comment.fg, bold: false, italic: true, underline: false }),
            ("markup.underline.link", NppTokenStyle { fg: self.function.fg, bold: false, italic: false, underline: true }),
            ("markup.inserted, meta.diff.header.to-file", diff_added),
            ("markup.deleted, meta.diff.header.from-file", diff_removed),
            ("markup.changed, meta.diff.range", self.preprocessor),
            ("invalid, invalid.illegal", diff_removed),
        ];

        for &(sel_str, tok) in rules {
            if let Ok(scope) = ScopeSelectors::from_str(sel_str) {
                items.push(ThemeItem {
                    scope,
                    style: StyleModifier {
                        foreground: Some(tok.fg.to_syntect()),
                        background: None,
                        font_style: Some(tok.to_syntect_font_style()),
                    },
                });
            }
        }

        let mut settings = ThemeSettings::default();
        settings.background = Some(self.editor_bg.to_syntect());
        settings.foreground = Some(self.editor_fg.to_syntect());
        settings.caret = Some(self.caret_fg.to_syntect());
        settings.line_highlight = Some(self.current_line_bg.to_syntect());
        settings.selection = Some(self.selection_bg.to_syntect());
        settings.gutter = Some(self.gutter_bg.to_syntect());
        settings.gutter_foreground = Some(self.gutter_fg.to_syntect());

        Theme {
            name: Some(self.name.clone()),
            author: Some("VeloPad Notepad++ Theme Engine".to_string()),
            settings,
            scopes: items,
        }
    }

    /// Parse a Notepad++-compatible XML theme (`stylers.xml` or `themes/*.xml`).
    pub fn from_npp_xml(name: String, xml: &str) -> Result<Self, String> {
        let mut theme = builtin_dark_mode_default();
        theme.name = name;

        let mut reader = Reader::from_str(xml);
        reader.config_mut().trim_text(true);
        let mut in_global = false;
        let mut seen_default = false;

        loop {
            match reader.read_event() {
                Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                    let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                    if tag == "GlobalStyles" {
                        in_global = true;
                    } else if tag == "WidgetStyle" && in_global {
                        let (wname, fg, bg, fstyle) = extract_style_attrs(e);
                        let low = wname.to_ascii_lowercase();
                        if low == "default style" || low == "global override" {
                            if !seen_default || low == "default style" {
                                if let Some(c) = fg {
                                    theme.editor_fg = c;
                                }
                                if let Some(c) = bg {
                                    theme.editor_bg = c;
                                }
                                seen_default = true;
                            }
                        } else if low.contains("current line background") {
                            if let Some(c) = bg {
                                theme.current_line_bg = c;
                            }
                        } else if low.contains("selected text") {
                            if let Some(c) = bg {
                                theme.selection_bg = c;
                            }
                        } else if low.contains("line number margin") {
                            if let Some(c) = fg {
                                theme.gutter_fg = c;
                            }
                            if let Some(c) = bg {
                                theme.gutter_bg = c;
                            }
                        } else if low == "fold margin" {
                            if let Some(c) = bg.or(fg) {
                                theme.fold_margin_bg = c;
                            }
                        } else if low.contains("caret") {
                            if let Some(c) = fg {
                                theme.caret_fg = c;
                            }
                        } else if low.contains("brace highlight") {
                            if let Some(c) = fg {
                                theme.brace_fg = c;
                            }
                            if let Some(c) = bg {
                                theme.brace_bg = c;
                            }
                        } else if low.contains("indent guideline") {
                            if let Some(c) = fg {
                                theme.indent_guide_fg = c;
                            }
                        } else if low.contains("edge colour") || low.contains("edge color") {
                            if let Some(c) = fg {
                                theme.edge_line_fg = c;
                            }
                        } else if low.contains("smart highlighting") {
                            if let Some(c) = bg.or(fg) {
                                theme.smart_highlight_bg = c;
                            }
                        } else if low.contains("find mark") {
                            if let Some(c) = bg.or(fg) {
                                theme.mark_bg = c;
                            }
                        } else if low.contains("active tab focused") {
                            if let Some(c) = fg.or(bg) {
                                theme.tab_accent = c;
                            }
                        }
                        let _ = fstyle;
                    } else if tag == "WordsStyle" {
                        let (wname, fg, _bg, fstyle) = extract_style_attrs(e);
                        let low = wname.to_ascii_lowercase();
                        if let Some(c) = fg {
                            let apply = |target: &mut NppTokenStyle| {
                                target.fg = c;
                                if let Some(bits) = fstyle {
                                    target.apply_bits(bits);
                                }
                            };
                            if low.contains("instruction") || low == "keyword" || low == "keywords" {
                                apply(&mut theme.keyword);
                            } else if low.contains("type word") || low == "class" || low == "typedef" {
                                apply(&mut theme.type_name);
                            } else if low == "string" || low.contains("double quoted") || low == "character" {
                                apply(&mut theme.string);
                            } else if low == "comment" || low == "comment line" || low == "commentline" {
                                apply(&mut theme.comment);
                            } else if low == "number" {
                                apply(&mut theme.number);
                            } else if low.contains("function") || low == "method" {
                                apply(&mut theme.function);
                            } else if low == "operator" {
                                apply(&mut theme.operator);
                            } else if low.contains("preprocessor") || low == "macro" {
                                apply(&mut theme.preprocessor);
                            } else if low == "tag" || low == "tagname" {
                                apply(&mut theme.tag);
                            } else if low == "attribute" {
                                apply(&mut theme.attribute);
                            } else if low == "variable" || low == "identifier" {
                                apply(&mut theme.variable);
                            }
                        }
                    }
                }
                Ok(Event::End(ref e)) => {
                    if e.name().as_ref() == b"GlobalStyles" {
                        in_global = false;
                    }
                }
                Ok(Event::Eof) => break,
                Err(e) => return Err(format!("Invalid Notepad++ XML theme: {}", e)),
                _ => {}
            }
        }

        if !seen_default {
            return Err("XML file does not contain Notepad++ <GlobalStyles> Default Style.".to_string());
        }
        theme.gutter_active_fg = theme.tab_accent;
        theme.derive_chrome_from_editor();
        Ok(theme)
    }

    /// Export this theme in Notepad++-compatible XML format (`<NotepadPlus>`).
    pub fn to_npp_xml(&self) -> String {
        let mut s = String::new();
        s.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n");
        s.push_str("<NotepadPlus>\n");
        s.push_str("    <LexerStyles>\n");
        s.push_str("        <LexerType name=\"rust\" desc=\"Rust\" ext=\"rs\">\n");
        let words = [
            ("INSTRUCTION WORD", self.keyword),
            ("TYPE WORD", self.type_name),
            ("STRING", self.string),
            ("COMMENT LINE", self.comment),
            ("NUMBER", self.number),
            ("FUNCTION", self.function),
            ("OPERATOR", self.operator),
            ("PREPROCESSOR", self.preprocessor),
            ("TAG", self.tag),
            ("ATTRIBUTE", self.attribute),
            ("IDENTIFIER", self.variable),
        ];
        for (idx, (wname, tok)) in words.iter().enumerate() {
            s.push_str(&format!(
                "            <WordsStyle name=\"{}\" styleID=\"{}\" fgColor=\"{}\" bgColor=\"{}\" fontName=\"\" fontStyle=\"{}\" fontSize=\"\" />\n",
                wname,
                idx + 1,
                tok.fg.to_hex(),
                self.editor_bg.to_hex(),
                tok.font_style_bits()
            ));
        }
        s.push_str("        </LexerType>\n");
        s.push_str("    </LexerStyles>\n");
        s.push_str("    <GlobalStyles>\n");
        let globals = [
            ("Default Style", 32, self.editor_fg, self.editor_bg),
            ("Indent guideline style", 37, self.indent_guide_fg, self.editor_bg),
            ("Brace highlight style", 34, self.brace_fg, self.brace_bg),
            ("Line number margin", 33, self.gutter_fg, self.gutter_bg),
            ("Fold margin", 0, self.fold_margin_bg, self.fold_margin_bg),
            ("Current line background colour", 0, self.editor_fg, self.current_line_bg),
            ("Selected text colour", 0, self.editor_fg, self.selection_bg),
            ("Caret colour", 2069, self.caret_fg, self.editor_bg),
            ("Edge colour", 0, self.edge_line_fg, self.editor_bg),
            ("Smart HighLighting", 29, self.editor_fg, self.smart_highlight_bg),
            ("Find Mark Style", 31, self.editor_fg, self.mark_bg),
            ("Active tab focused indicator", 0, self.tab_accent, self.tab_active_bg),
        ];
        for (gname, sid, fg, bg) in globals {
            s.push_str(&format!(
                "        <WidgetStyle name=\"{}\" styleID=\"{}\" fgColor=\"{}\" bgColor=\"{}\" fontName=\"\" fontStyle=\"0\" fontSize=\"\" />\n",
                gname,
                sid,
                fg.to_hex(),
                bg.to_hex()
            ));
        }
        s.push_str("    </GlobalStyles>\n");
        s.push_str("</NotepadPlus>\n");
        s
    }
}

fn extract_style_attrs(
    e: &quick_xml::events::BytesStart<'_>,
) -> (String, Option<NppColor>, Option<NppColor>, Option<u8>) {
    let mut name = String::new();
    let mut fg = None;
    let mut bg = None;
    let mut font_style = None;

    for attr in e.attributes().flatten() {
        let key = String::from_utf8_lossy(attr.key.as_ref());
        let val = String::from_utf8_lossy(&attr.value);
        match key.as_ref() {
            "name" => name = val.into_owned(),
            "fgColor" => fg = NppColor::from_hex(&val),
            "bgColor" => bg = NppColor::from_hex(&val),
            "fontStyle" => font_style = val.trim().parse::<u8>().ok(),
            _ => {}
        }
    }
    (name, fg, bg, font_style)
}

pub fn themes_dir() -> PathBuf {
    crate::storage::config::app_data_dir().join("themes")
}

pub fn load_all_themes() -> Vec<NppTheme> {
    let mut themes = builtin_themes();
    let dir = themes_dir();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()).map(|s| s.eq_ignore_ascii_case("xml")) == Some(true) {
                if let Ok(xml) = std::fs::read_to_string(&p) {
                    let name = p
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Custom")
                        .to_string();
                    if let Ok(t) = NppTheme::from_npp_xml(name.clone(), &xml) {
                        if let Some(existing) = themes.iter_mut().find(|x| x.name == name) {
                            *existing = t;
                        } else {
                            themes.push(t);
                        }
                    }
                }
            }
        }
    }
    themes
}

pub fn save_theme_xml(theme: &NppTheme, target_path: Option<&Path>) -> Result<PathBuf, String> {
    let path = match target_path {
        Some(p) => p.to_path_buf(),
        None => {
            let dir = themes_dir();
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let safe_name: String = theme
                .name
                .chars()
                .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' })
                .collect();
            dir.join(format!("{}.xml", safe_name.trim()))
        }
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, theme.to_npp_xml()).map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn builtin_themes() -> Vec<NppTheme> {
    vec![
        builtin_dark_mode_default(),
        builtin_default_light(),
        builtin_obsidian(),
        builtin_monokai(),
        builtin_dracula(),
        builtin_vs2015_dark(),
        builtin_nord(),
        builtin_solarized_dark(),
        builtin_solarized_light(),
        builtin_zenburn(),
        builtin_bespin(),
        builtin_deep_black(),
    ]
}

fn make_theme(
    name: &str,
    editor_bg: NppColor,
    editor_fg: NppColor,
    current_line_bg: NppColor,
    selection_bg: NppColor,
    gutter_bg: NppColor,
    gutter_fg: NppColor,
    tab_accent: NppColor,
    keyword: NppTokenStyle,
    type_name: NppTokenStyle,
    string: NppTokenStyle,
    comment: NppTokenStyle,
    number: NppTokenStyle,
    function: NppTokenStyle,
    operator: NppTokenStyle,
    preprocessor: NppTokenStyle,
    tag: NppTokenStyle,
    attribute: NppTokenStyle,
    variable: NppTokenStyle,
) -> NppTheme {
    let is_dark = editor_bg.is_dark();
    let mut t = NppTheme {
        name: name.to_string(),
        is_dark,
        editor_bg,
        editor_fg,
        current_line_bg,
        selection_bg,
        gutter_bg,
        gutter_fg,
        gutter_active_fg: tab_accent,
        fold_margin_bg: gutter_bg,
        caret_fg: if is_dark {
            NppColor::rgb(240, 244, 250)
        } else {
            NppColor::rgb(20, 24, 30)
        },
        brace_bg: if is_dark {
            NppColor::rgb(78, 72, 34)
        } else {
            NppColor::rgb(255, 236, 150)
        },
        brace_fg: tab_accent,
        indent_guide_fg: if is_dark {
            editor_bg.blend(NppColor::rgb(255, 255, 255), 0.14)
        } else {
            editor_bg.blend(NppColor::rgb(120, 130, 145), 0.25)
        },
        edge_line_fg: if is_dark {
            editor_bg.blend(NppColor::rgb(255, 255, 255), 0.11)
        } else {
            editor_bg.blend(NppColor::rgb(130, 140, 155), 0.24)
        },
        smart_highlight_bg: if is_dark {
            NppColor::rgb(46, 118, 72)
        } else {
            NppColor::rgb(165, 238, 178)
        },
        mark_bg: if is_dark {
            NppColor::rgb(190, 62, 62)
        } else {
            NppColor::rgb(255, 140, 140)
        },
        chrome_bg: editor_bg,
        toolbar_bg: editor_bg,
        tab_bar_bg: editor_bg,
        tab_active_bg: editor_bg,
        tab_inactive_bg: editor_bg,
        tab_accent,
        border_color: editor_bg,
        status_bg: editor_bg,
        status_fg: editor_fg,
        text_muted: gutter_fg,
        keyword,
        type_name,
        string,
        comment,
        number,
        function,
        operator,
        preprocessor,
        tag,
        attribute,
        variable,
    };
    t.derive_chrome_from_editor();
    t
}

pub fn builtin_dark_mode_default() -> NppTheme {
    make_theme(
        "DarkModeDefault",
        NppColor::rgb(30, 32, 36),
        NppColor::rgb(220, 224, 230),
        NppColor::rgb(40, 44, 52),
        NppColor::rgb(52, 86, 134),
        NppColor::rgb(25, 27, 31),
        NppColor::rgb(112, 120, 134),
        NppColor::rgb(74, 198, 118),
        NppTokenStyle::new(86, 156, 214, true, false),
        NppTokenStyle::new(78, 201, 176, false, false),
        NppTokenStyle::new(214, 157, 133, false, false),
        NppTokenStyle::new(106, 153, 85, false, true),
        NppTokenStyle::new(181, 206, 168, false, false),
        NppTokenStyle::new(220, 220, 170, false, false),
        NppTokenStyle::new(212, 212, 212, false, false),
        NppTokenStyle::new(197, 134, 192, false, false),
        NppTokenStyle::new(86, 156, 214, false, false),
        NppTokenStyle::new(156, 220, 254, false, false),
        NppTokenStyle::new(156, 220, 254, false, false),
    )
}

pub fn builtin_default_light() -> NppTheme {
    make_theme(
        "Default (stylers.xml)",
        NppColor::rgb(255, 255, 255),
        NppColor::rgb(24, 28, 34),
        NppColor::rgb(232, 242, 254),
        NppColor::rgb(179, 215, 255),
        NppColor::rgb(242, 244, 248),
        NppColor::rgb(122, 132, 146),
        NppColor::rgb(235, 130, 35), // Classic Notepad++ orange active tab bar!
        NppTokenStyle::new(0, 0, 205, true, false),
        NppTokenStyle::new(43, 145, 175, false, false),
        NppTokenStyle::new(163, 21, 21, false, false),
        NppTokenStyle::new(0, 128, 0, false, true),
        NppTokenStyle::new(210, 95, 0, false, false),
        NppTokenStyle::new(121, 94, 38, false, false),
        NppTokenStyle::new(0, 0, 128, true, false),
        NppTokenStyle::new(128, 64, 0, false, false),
        NppTokenStyle::new(0, 0, 220, false, false),
        NppTokenStyle::new(205, 30, 30, false, false),
        NppTokenStyle::new(30, 36, 44, false, false),
    )
}

pub fn builtin_obsidian() -> NppTheme {
    make_theme(
        "Obsidian",
        NppColor::rgb(41, 49, 52),
        NppColor::rgb(224, 226, 228),
        NppColor::rgb(47, 57, 60),
        NppColor::rgb(104, 118, 135),
        NppColor::rgb(35, 42, 45),
        NppColor::rgb(129, 150, 154),
        NppColor::rgb(147, 199, 99),
        NppTokenStyle::new(147, 199, 99, true, false),
        NppTokenStyle::new(103, 140, 177, false, false),
        NppTokenStyle::new(236, 118, 0, false, false),
        NppTokenStyle::new(102, 116, 123, false, true),
        NppTokenStyle::new(255, 205, 34, false, false),
        NppTokenStyle::new(103, 140, 177, false, false),
        NppTokenStyle::new(232, 226, 183, false, false),
        NppTokenStyle::new(160, 130, 189, false, false),
        NppTokenStyle::new(147, 199, 99, false, false),
        NppTokenStyle::new(180, 210, 115, false, false),
        NppTokenStyle::new(224, 226, 228, false, false),
    )
}

pub fn builtin_monokai() -> NppTheme {
    make_theme(
        "Monokai",
        NppColor::rgb(39, 40, 34),
        NppColor::rgb(248, 248, 242),
        NppColor::rgb(54, 55, 47),
        NppColor::rgb(73, 72, 62),
        NppColor::rgb(32, 33, 28),
        NppColor::rgb(143, 144, 138),
        NppColor::rgb(166, 226, 46),
        NppTokenStyle::new(249, 38, 114, true, false),
        NppTokenStyle::new(102, 217, 239, false, true),
        NppTokenStyle::new(230, 219, 116, false, false),
        NppTokenStyle::new(117, 113, 94, false, true),
        NppTokenStyle::new(174, 129, 255, false, false),
        NppTokenStyle::new(166, 226, 46, false, false),
        NppTokenStyle::new(249, 38, 114, false, false),
        NppTokenStyle::new(253, 151, 31, false, false),
        NppTokenStyle::new(249, 38, 114, false, false),
        NppTokenStyle::new(166, 226, 46, false, false),
        NppTokenStyle::new(253, 151, 31, false, false),
    )
}

pub fn builtin_dracula() -> NppTheme {
    make_theme(
        "Dracula",
        NppColor::rgb(40, 42, 54),
        NppColor::rgb(248, 248, 242),
        NppColor::rgb(52, 55, 70),
        NppColor::rgb(68, 71, 90),
        NppColor::rgb(33, 34, 44),
        NppColor::rgb(98, 114, 164),
        NppColor::rgb(189, 147, 249),
        NppTokenStyle::new(255, 121, 198, true, false),
        NppTokenStyle::new(139, 233, 253, false, true),
        NppTokenStyle::new(241, 250, 140, false, false),
        NppTokenStyle::new(98, 114, 164, false, true),
        NppTokenStyle::new(189, 147, 249, false, false),
        NppTokenStyle::new(80, 250, 123, false, false),
        NppTokenStyle::new(255, 121, 198, false, false),
        NppTokenStyle::new(255, 184, 108, false, false),
        NppTokenStyle::new(255, 121, 198, false, false),
        NppTokenStyle::new(80, 250, 123, false, false),
        NppTokenStyle::new(255, 184, 108, false, false),
    )
}

pub fn builtin_vs2015_dark() -> NppTheme {
    make_theme(
        "VS2015-Dark",
        NppColor::rgb(30, 30, 30),
        NppColor::rgb(220, 220, 220),
        NppColor::rgb(42, 42, 42),
        NppColor::rgb(38, 79, 120),
        NppColor::rgb(24, 24, 24),
        NppColor::rgb(133, 133, 133),
        NppColor::rgb(0, 122, 204),
        NppTokenStyle::new(86, 156, 214, false, false),
        NppTokenStyle::new(78, 201, 176, false, false),
        NppTokenStyle::new(214, 157, 133, false, false),
        NppTokenStyle::new(87, 166, 74, false, false),
        NppTokenStyle::new(181, 206, 168, false, false),
        NppTokenStyle::new(220, 220, 170, false, false),
        NppTokenStyle::new(180, 180, 180, false, false),
        NppTokenStyle::new(155, 155, 155, false, false),
        NppTokenStyle::new(86, 156, 214, false, false),
        NppTokenStyle::new(156, 220, 254, false, false),
        NppTokenStyle::new(156, 220, 254, false, false),
    )
}

pub fn builtin_nord() -> NppTheme {
    make_theme(
        "Nord",
        NppColor::rgb(46, 52, 64),
        NppColor::rgb(216, 222, 233),
        NppColor::rgb(59, 66, 82),
        NppColor::rgb(67, 76, 94),
        NppColor::rgb(39, 44, 54),
        NppColor::rgb(107, 118, 140),
        NppColor::rgb(136, 192, 208),
        NppTokenStyle::new(129, 161, 193, true, false),
        NppTokenStyle::new(143, 188, 187, false, false),
        NppTokenStyle::new(163, 190, 140, false, false),
        NppTokenStyle::new(97, 110, 136, false, true),
        NppTokenStyle::new(180, 142, 173, false, false),
        NppTokenStyle::new(136, 192, 208, false, false),
        NppTokenStyle::new(129, 161, 193, false, false),
        NppTokenStyle::new(208, 135, 112, false, false),
        NppTokenStyle::new(129, 161, 193, false, false),
        NppTokenStyle::new(143, 188, 187, false, false),
        NppTokenStyle::new(216, 222, 233, false, false),
    )
}

pub fn builtin_solarized_dark() -> NppTheme {
    make_theme(
        "Solarized",
        NppColor::rgb(0, 43, 54),
        NppColor::rgb(131, 148, 150),
        NppColor::rgb(7, 54, 66),
        NppColor::rgb(22, 76, 92),
        NppColor::rgb(4, 49, 60),
        NppColor::rgb(88, 110, 117),
        NppColor::rgb(38, 139, 210),
        NppTokenStyle::new(133, 153, 0, true, false),
        NppTokenStyle::new(181, 137, 0, false, false),
        NppTokenStyle::new(42, 161, 152, false, false),
        NppTokenStyle::new(88, 110, 117, false, true),
        NppTokenStyle::new(211, 54, 130, false, false),
        NppTokenStyle::new(38, 139, 210, false, false),
        NppTokenStyle::new(147, 161, 161, false, false),
        NppTokenStyle::new(203, 75, 22, false, false),
        NppTokenStyle::new(38, 139, 210, false, false),
        NppTokenStyle::new(147, 161, 161, false, false),
        NppTokenStyle::new(147, 161, 161, false, false),
    )
}

pub fn builtin_solarized_light() -> NppTheme {
    make_theme(
        "Solarized-light",
        NppColor::rgb(253, 246, 227),
        NppColor::rgb(101, 123, 131),
        NppColor::rgb(238, 232, 213),
        NppColor::rgb(212, 206, 186),
        NppColor::rgb(242, 236, 218),
        NppColor::rgb(147, 161, 161),
        NppColor::rgb(203, 75, 22),
        NppTokenStyle::new(133, 153, 0, true, false),
        NppTokenStyle::new(181, 137, 0, false, false),
        NppTokenStyle::new(42, 161, 152, false, false),
        NppTokenStyle::new(147, 161, 161, false, true),
        NppTokenStyle::new(211, 54, 130, false, false),
        NppTokenStyle::new(38, 139, 210, false, false),
        NppTokenStyle::new(88, 110, 117, false, false),
        NppTokenStyle::new(203, 75, 22, false, false),
        NppTokenStyle::new(38, 139, 210, false, false),
        NppTokenStyle::new(101, 123, 131, false, false),
        NppTokenStyle::new(88, 110, 117, false, false),
    )
}

pub fn builtin_zenburn() -> NppTheme {
    make_theme(
        "Zenburn",
        NppColor::rgb(63, 63, 63),
        NppColor::rgb(220, 220, 204),
        NppColor::rgb(79, 79, 79),
        NppColor::rgb(95, 112, 95),
        NppColor::rgb(52, 52, 52),
        NppColor::rgb(143, 143, 130),
        NppColor::rgb(240, 223, 175),
        NppTokenStyle::new(240, 223, 175, true, false),
        NppTokenStyle::new(223, 223, 191, false, false),
        NppTokenStyle::new(204, 147, 147, false, false),
        NppTokenStyle::new(127, 159, 127, false, true),
        NppTokenStyle::new(140, 208, 211, false, false),
        NppTokenStyle::new(239, 239, 143, false, false),
        NppTokenStyle::new(240, 239, 208, false, false),
        NppTokenStyle::new(255, 207, 175, false, false),
        NppTokenStyle::new(232, 147, 147, false, false),
        NppTokenStyle::new(223, 175, 143, false, false),
        NppTokenStyle::new(220, 220, 204, false, false),
    )
}

pub fn builtin_bespin() -> NppTheme {
    make_theme(
        "Bespin",
        NppColor::rgb(40, 33, 28),
        NppColor::rgb(186, 174, 158),
        NppColor::rgb(54, 46, 40),
        NppColor::rgb(85, 72, 60),
        NppColor::rgb(34, 28, 24),
        NppColor::rgb(138, 126, 114),
        NppColor::rgb(249, 238, 152),
        NppTokenStyle::new(249, 238, 152, true, false),
        NppTokenStyle::new(147, 113, 33, false, false),
        NppTokenStyle::new(84, 190, 13, false, false),
        NppTokenStyle::new(102, 102, 102, false, true),
        NppTokenStyle::new(207, 106, 76, false, false),
        NppTokenStyle::new(94, 166, 234, false, false),
        NppTokenStyle::new(186, 174, 158, false, false),
        NppTokenStyle::new(155, 133, 157, false, false),
        NppTokenStyle::new(94, 166, 234, false, false),
        NppTokenStyle::new(207, 106, 76, false, false),
        NppTokenStyle::new(186, 174, 158, false, false),
    )
}

pub fn builtin_deep_black() -> NppTheme {
    make_theme(
        "Deep Black",
        NppColor::rgb(14, 14, 16),
        NppColor::rgb(218, 222, 228),
        NppColor::rgb(26, 28, 34),
        NppColor::rgb(45, 76, 122),
        NppColor::rgb(8, 8, 10),
        NppColor::rgb(100, 106, 116),
        NppColor::rgb(0, 210, 160),
        NppTokenStyle::new(80, 180, 255, true, false),
        NppTokenStyle::new(110, 235, 195, false, false),
        NppTokenStyle::new(255, 180, 100, false, false),
        NppTokenStyle::new(105, 135, 105, false, true),
        NppTokenStyle::new(255, 125, 155, false, false),
        NppTokenStyle::new(245, 225, 120, false, false),
        NppTokenStyle::new(200, 205, 215, false, false),
        NppTokenStyle::new(205, 145, 255, false, false),
        NppTokenStyle::new(80, 180, 255, false, false),
        NppTokenStyle::new(140, 230, 255, false, false),
        NppTokenStyle::new(218, 222, 228, false, false),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_npp_xml_roundtrip_and_syntect_conversion() {
        let orig = builtin_obsidian();
        let xml = orig.to_npp_xml();
        let parsed = NppTheme::from_npp_xml("Obsidian Copy".to_string(), &xml).unwrap();
        assert_eq!(parsed.editor_bg, orig.editor_bg);
        assert_eq!(parsed.editor_fg, orig.editor_fg);
        assert_eq!(parsed.keyword.fg, orig.keyword.fg);
        assert_eq!(parsed.string.fg, orig.string.fg);
        assert_eq!(parsed.tab_accent, orig.tab_accent);
        let syn_theme = parsed.to_syntect_theme();
        assert!(!syn_theme.scopes.is_empty());
    }
}
