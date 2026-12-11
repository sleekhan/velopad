//! Confluence-style Markdown WYSIWYG block model, parser, serializer,
//! inline formatting utilities, and Markdown input rules.

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalloutKind {
    Info,
    Tip,
    Warning,
    Note,
}

impl CalloutKind {
    pub fn all() -> &'static [CalloutKind] {
        &[
            CalloutKind::Info,
            CalloutKind::Tip,
            CalloutKind::Warning,
            CalloutKind::Note,
        ]
    }

    pub fn tag(self) -> &'static str {
        match self {
            CalloutKind::Info => "INFO",
            CalloutKind::Tip => "TIP",
            CalloutKind::Warning => "WARNING",
            CalloutKind::Note => "NOTE",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CalloutKind::Info => "Info",
            CalloutKind::Tip => "Tip",
            CalloutKind::Warning => "Warning",
            CalloutKind::Note => "Note",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            CalloutKind::Info => "ℹ",
            CalloutKind::Tip => "✔",
            CalloutKind::Warning => "⚠",
            CalloutKind::Note => "✎",
        }
    }

    pub fn from_tag(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "INFO" => Some(CalloutKind::Info),
            "TIP" | "SUCCESS" | "CHECK" => Some(CalloutKind::Tip),
            "WARNING" | "CAUTION" | "DANGER" | "ERROR" => Some(CalloutKind::Warning),
            "NOTE" | "IMPORTANT" => Some(CalloutKind::Note),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WysiwygBlock {
    Heading {
        level: u8, // 1..=6
        text: String,
    },
    Paragraph {
        text: String,
    },
    BulletItem {
        indent: usize,
        text: String,
    },
    OrderedItem {
        indent: usize,
        number: u64,
        text: String,
    },
    TaskItem {
        indent: usize,
        checked: bool,
        text: String,
    },
    Blockquote {
        text: String,
    },
    Callout {
        kind: CalloutKind,
        title: String,
        text: String,
    },
    CodeBlock {
        language: String,
        code: String,
    },
    Table {
        headers: Vec<String>,
        alignments: Vec<TableAlign>,
        rows: Vec<Vec<String>>,
    },
    Image {
        alt: String,
        src: String,
    },
    Divider,
}

impl WysiwygBlock {
    pub fn empty_paragraph() -> Self {
        WysiwygBlock::Paragraph {
            text: String::new(),
        }
    }

    pub fn is_list_like(&self) -> bool {
        matches!(
            self,
            WysiwygBlock::BulletItem { .. }
                | WysiwygBlock::OrderedItem { .. }
                | WysiwygBlock::TaskItem { .. }
        )
    }

    pub fn is_text_empty(&self) -> bool {
        match self {
            WysiwygBlock::Heading { text, .. }
            | WysiwygBlock::Paragraph { text }
            | WysiwygBlock::BulletItem { text, .. }
            | WysiwygBlock::OrderedItem { text, .. }
            | WysiwygBlock::TaskItem { text, .. }
            | WysiwygBlock::Blockquote { text } => text.is_empty(),
            WysiwygBlock::Callout { title, text, .. } => title.is_empty() && text.is_empty(),
            WysiwygBlock::CodeBlock { code, .. } => code.is_empty(),
            WysiwygBlock::Table { .. } | WysiwygBlock::Image { .. } | WysiwygBlock::Divider => false,
        }
    }

    pub fn text_mut(&mut self) -> Option<&mut String> {
        match self {
            WysiwygBlock::Heading { text, .. }
            | WysiwygBlock::Paragraph { text }
            | WysiwygBlock::BulletItem { text, .. }
            | WysiwygBlock::OrderedItem { text, .. }
            | WysiwygBlock::TaskItem { text, .. }
            | WysiwygBlock::Blockquote { text }
            | WysiwygBlock::Callout { text, .. } => Some(text),
            WysiwygBlock::CodeBlock { code, .. } => Some(code),
            WysiwygBlock::Table { .. } | WysiwygBlock::Image { .. } | WysiwygBlock::Divider => None,
        }
    }

    pub fn text_ref(&self) -> Option<&str> {
        match self {
            WysiwygBlock::Heading { text, .. }
            | WysiwygBlock::Paragraph { text }
            | WysiwygBlock::BulletItem { text, .. }
            | WysiwygBlock::OrderedItem { text, .. }
            | WysiwygBlock::TaskItem { text, .. }
            | WysiwygBlock::Blockquote { text }
            | WysiwygBlock::Callout { text, .. } => Some(text),
            WysiwygBlock::CodeBlock { code, .. } => Some(code),
            WysiwygBlock::Table { .. } | WysiwygBlock::Image { .. } | WysiwygBlock::Divider => None,
        }
    }

    pub fn block_type_label(&self) -> &'static str {
        match self {
            WysiwygBlock::Heading { level: 1, .. } => "Heading 1",
            WysiwygBlock::Heading { level: 2, .. } => "Heading 2",
            WysiwygBlock::Heading { level: 3, .. } => "Heading 3",
            WysiwygBlock::Heading { level: 4, .. } => "Heading 4",
            WysiwygBlock::Heading { level: 5, .. } => "Heading 5",
            WysiwygBlock::Heading { .. } => "Heading 6",
            WysiwygBlock::Paragraph { .. } => "Normal text",
            WysiwygBlock::BulletItem { .. } => "Bullet list",
            WysiwygBlock::OrderedItem { .. } => "Numbered list",
            WysiwygBlock::TaskItem { .. } => "Task list",
            WysiwygBlock::Blockquote { .. } => "Quote",
            WysiwygBlock::Callout { kind, .. } => kind.label(),
            WysiwygBlock::CodeBlock { .. } => "Code block",
            WysiwygBlock::Table { .. } => "Table",
            WysiwygBlock::Image { .. } => "Image",
            WysiwygBlock::Divider => "Divider",
        }
    }

    pub fn default_table() -> Self {
        WysiwygBlock::Table {
            headers: vec![
                "Column 1".to_string(),
                "Column 2".to_string(),
                "Column 3".to_string(),
            ],
            alignments: vec![TableAlign::Left, TableAlign::Left, TableAlign::Left],
            rows: vec![
                vec![String::new(), String::new(), String::new()],
                vec![String::new(), String::new(), String::new()],
            ],
        }
    }

    pub fn default_mermaid() -> Self {
        WysiwygBlock::CodeBlock {
            language: "mermaid".to_string(),
            code: "flowchart LR\n    A[Start] --> B[Process]\n    B --> C[Done]".to_string(),
        }
    }
}

// ---- Markdown -> Vec<WysiwygBlock> Parser ----

/// Parse a Markdown document into a sequence of editable `WysiwygBlock`s.
pub fn parse_markdown_blocks(md: &str) -> Vec<WysiwygBlock> {
    let lines: Vec<&str> = md.lines().collect();
    let mut blocks = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();

        // Skip blank lines between blocks
        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        // 1. Fenced code block (``` or ~~~)
        if let Some((fence_char, fence_len, lang)) = parse_fence_open(trimmed) {
            i += 1;
            let mut code_lines = Vec::new();
            while i < lines.len() {
                if is_fence_close(lines[i].trim(), fence_char, fence_len) {
                    i += 1;
                    break;
                }
                code_lines.push(lines[i]);
                i += 1;
            }
            blocks.push(WysiwygBlock::CodeBlock {
                language: lang,
                code: code_lines.join("\n"),
            });
            continue;
        }

        // 2. Horizontal rule (---, ***, ___)
        if is_thematic_break(trimmed) {
            blocks.push(WysiwygBlock::Divider);
            i += 1;
            continue;
        }

        // 3. ATX Heading (# .. ######)
        if let Some((level, text)) = parse_atx_heading(trimmed) {
            blocks.push(WysiwygBlock::Heading { level, text });
            i += 1;
            continue;
        }

        // 3b. Standalone Image (![alt](src))
        if let Some((alt, src)) = parse_image_block(trimmed) {
            blocks.push(WysiwygBlock::Image { alt, src });
            i += 1;
            continue;
        }

        // 4. GFM Table (header line + separator line)
        if i + 1 < lines.len() && is_table_separator(lines[i + 1]) && lines[i].contains('|') {
            let headers = split_table_row(lines[i]);
            let mut alignments = parse_table_alignments(lines[i + 1]);
            let col_count = headers.len().max(alignments.len()).max(1);
            let mut norm_headers = headers;
            norm_headers.resize(col_count, String::new());
            alignments.resize(col_count, TableAlign::Left);

            i += 2;
            let mut rows = Vec::new();
            while i < lines.len() {
                let r_trim = lines[i].trim();
                if r_trim.is_empty() || !r_trim.contains('|') {
                    break;
                }
                let mut row = split_table_row(lines[i]);
                row.resize(col_count, String::new());
                rows.push(row);
                i += 1;
            }
            blocks.push(WysiwygBlock::Table {
                headers: norm_headers,
                alignments,
                rows,
            });
            continue;
        }

        // 5. Blockquote or Confluence/GFM Callout (> [!INFO] ...)
        if trimmed.starts_with('>') {
            let mut q_lines = Vec::new();
            while i < lines.len() {
                let qt = lines[i].trim_start();
                if let Some(rest) = qt.strip_prefix('>') {
                    q_lines.push(rest.strip_prefix(' ').unwrap_or(rest));
                    i += 1;
                } else {
                    break;
                }
            }
            if let Some((kind, title, body)) = parse_callout_lines(&q_lines) {
                blocks.push(WysiwygBlock::Callout {
                    kind,
                    title,
                    text: body,
                });
            } else {
                blocks.push(WysiwygBlock::Blockquote {
                    text: q_lines.join("\n"),
                });
            }
            continue;
        }

        // 6. Task item (- [ ] / - [x] / * [ ])
        if let Some((indent, checked, text)) = parse_task_item(line) {
            blocks.push(WysiwygBlock::TaskItem {
                indent,
                checked,
                text,
            });
            i += 1;
            continue;
        }

        // 7. Bullet item (- / * / +)
        if let Some((indent, text)) = parse_bullet_item(line) {
            blocks.push(WysiwygBlock::BulletItem { indent, text });
            i += 1;
            continue;
        }

        // 8. Ordered list item (1. / 2) )
        if let Some((indent, number, text)) = parse_ordered_item(line) {
            blocks.push(WysiwygBlock::OrderedItem {
                indent,
                number,
                text,
            });
            i += 1;
            continue;
        }

        // 9. Paragraph (collect contiguous plain lines until blank or block starter)
        let mut para_lines = vec![line];
        i += 1;
        while i < lines.len() {
            let next = lines[i];
            let nt = next.trim();
            if nt.is_empty()
                || parse_fence_open(nt).is_some()
                || is_thematic_break(nt)
                || parse_atx_heading(nt).is_some()
                || parse_image_block(nt).is_some()
                || nt.starts_with('>')
                || parse_task_item(next).is_some()
                || parse_bullet_item(next).is_some()
                || parse_ordered_item(next).is_some()
                || (i + 1 < lines.len()
                    && is_table_separator(lines[i + 1])
                    && next.contains('|'))
            {
                break;
            }
            para_lines.push(next);
            i += 1;
        }
        blocks.push(WysiwygBlock::Paragraph {
            text: para_lines.join("\n"),
        });
    }

    if blocks.is_empty() {
        blocks.push(WysiwygBlock::empty_paragraph());
    }

    blocks
}

fn parse_fence_open(trimmed: &str) -> Option<(char, usize, String)> {
    let first = trimmed.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|&c| c == first).count();
    if count < 3 {
        return None;
    }
    let rest = trimmed[count..].trim();
    // Backtick info strings cannot contain backticks
    if first == '`' && rest.contains('`') {
        return None;
    }
    let lang = rest.split_whitespace().next().unwrap_or("").to_string();
    Some((first, count, lang))
}

fn is_fence_close(trimmed: &str, fence_char: char, fence_len: usize) -> bool {
    let count = trimmed.chars().take_while(|&c| c == fence_char).count();
    count >= fence_len && trimmed[count..].trim().is_empty()
}

fn is_thematic_break(trimmed: &str) -> bool {
    let no_space: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    if no_space.len() < 3 {
        return false;
    }
    let first = no_space.chars().next().unwrap();
    matches!(first, '-' | '*' | '_') && no_space.chars().all(|c| c == first)
}

fn parse_atx_heading(trimmed: &str) -> Option<(u8, String)> {
    let hashes = trimmed.chars().take_while(|&c| c == '#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = &trimmed[hashes..];
    if !rest.is_empty() && !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    let text = rest.trim().trim_end_matches('#').trim_end().to_string();
    Some((hashes as u8, text))
}

fn parse_image_block(trimmed: &str) -> Option<(String, String)> {
    let rest = trimmed.strip_prefix("![")?;
    let close_bracket = rest.find("](")?;
    let alt = rest[..close_bracket].to_string();
    let after = &rest[close_bracket + 2..];
    let src_raw = after.strip_suffix(')')?;
    let src_trim = src_raw.trim();
    let src = if src_trim.starts_with('<') && src_trim.ends_with('>') && src_trim.len() >= 2 {
        src_trim[1..src_trim.len() - 1].to_string()
    } else {
        src_trim.to_string()
    };
    if src.is_empty() {
        return None;
    }
    Some((alt, src))
}

fn parse_callout_lines(q_lines: &[&str]) -> Option<(CalloutKind, String, String)> {
    let first = q_lines.first()?.trim();
    let rest = first.strip_prefix("[!")?;
    let close = rest.find(']')?;
    let tag = &rest[..close];
    let kind = CalloutKind::from_tag(tag)?;
    let title = rest[close + 1..].trim().to_string();
    let body = if q_lines.len() > 1 {
        q_lines[1..].join("\n")
    } else {
        String::new()
    };
    Some((kind, title, body))
}

fn leading_indent_level(line: &str) -> (usize, &str) {
    let mut spaces = 0usize;
    let mut byte_idx = 0usize;
    for (idx, ch) in line.char_indices() {
        match ch {
            ' ' => {
                spaces += 1;
                byte_idx = idx + 1;
            }
            '\t' => {
                spaces += 2;
                byte_idx = idx + 1;
            }
            _ => break,
        }
    }
    (spaces / 2, &line[byte_idx..])
}

fn parse_task_item(line: &str) -> Option<(usize, bool, String)> {
    let (indent, rest) = leading_indent_level(line);
    let after_bullet = rest
        .strip_prefix("- ")
        .or_else(|| rest.strip_prefix("* "))
        .or_else(|| rest.strip_prefix("+ "))?;
    if let Some(t) = after_bullet.strip_prefix("[ ] ") {
        Some((indent, false, t.to_string()))
    } else if after_bullet == "[ ]" {
        Some((indent, false, String::new()))
    } else if let Some(t) = after_bullet
        .strip_prefix("[x] ")
        .or_else(|| after_bullet.strip_prefix("[X] "))
    {
        Some((indent, true, t.to_string()))
    } else if after_bullet == "[x]" || after_bullet == "[X]" {
        Some((indent, true, String::new()))
    } else {
        None
    }
}

fn parse_bullet_item(line: &str) -> Option<(usize, String)> {
    let (indent, rest) = leading_indent_level(line);
    let text = rest
        .strip_prefix("- ")
        .or_else(|| rest.strip_prefix("* "))
        .or_else(|| rest.strip_prefix("+ "))?;
    Some((indent, text.to_string()))
}

fn parse_ordered_item(line: &str) -> Option<(usize, u64, String)> {
    let (indent, rest) = leading_indent_level(line);
    let digit_end = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digit_end == 0 || digit_end > 9 {
        return None;
    }
    let num: u64 = rest[..digit_end].parse().ok()?;
    let after_digits = &rest[digit_end..];
    let text = after_digits
        .strip_prefix(". ")
        .or_else(|| after_digits.strip_prefix(") "))?;
    Some((indent, num, text.to_string()))
}

fn is_table_separator(line: &str) -> bool {
    let trimmed = line.trim();
    if !trimmed.contains('-') || !trimmed.contains('|') {
        return false;
    }
    let inner = trimmed
        .strip_prefix('|')
        .unwrap_or(trimmed)
        .strip_suffix('|')
        .unwrap_or(trimmed);
    let cells: Vec<&str> = inner.split('|').collect();
    if cells.is_empty() {
        return false;
    }
    cells.iter().all(|cell| {
        let c = cell.trim();
        if c.is_empty() {
            return false;
        }
        let s = c.strip_prefix(':').unwrap_or(c);
        let s = s.strip_suffix(':').unwrap_or(s);
        !s.is_empty() && s.chars().all(|ch| ch == '-')
    })
}

fn parse_table_alignments(line: &str) -> Vec<TableAlign> {
    let trimmed = line.trim();
    let inner = trimmed
        .strip_prefix('|')
        .unwrap_or(trimmed)
        .strip_suffix('|')
        .unwrap_or(trimmed);
    inner
        .split('|')
        .map(|cell| {
            let c = cell.trim();
            let left = c.starts_with(':');
            let right = c.ends_with(':');
            match (left, right) {
                (true, true) => TableAlign::Center,
                (false, true) => TableAlign::Right,
                _ => TableAlign::Left,
            }
        })
        .collect()
}

fn split_table_row(line: &str) -> Vec<String> {
    let mut trimmed = line.trim();
    if let Some(s) = trimmed.strip_prefix('|') {
        trimmed = s;
    }
    if let Some(s) = trimmed.strip_suffix('|') {
        // Only strip trailing pipe if not escaped
        if !s.ends_with('\\') {
            trimmed = s;
        }
    }
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut escaped = false;
    for ch in trimmed.chars() {
        if escaped {
            if ch == '|' {
                cur.push('|');
            } else {
                cur.push('\\');
                cur.push(ch);
            }
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '|' {
            cells.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    if escaped {
        cur.push('\\');
    }
    cells.push(cur.trim().to_string());
    cells
}

// ---- Vec<WysiwygBlock> -> Markdown Serializer ----

/// Serialize `WysiwygBlock`s back into clean, standard CommonMark + GFM Markdown.
pub fn serialize_markdown_blocks(blocks: &[WysiwygBlock]) -> String {
    let mut out = String::new();
    for (idx, block) in blocks.iter().enumerate() {
        if idx > 0 {
            let prev = &blocks[idx - 1];
            let tight_list = prev.is_list_like() && block.is_list_like();
            if tight_list {
                out.push('\n');
            } else {
                out.push_str("\n\n");
            }
        }
        match block {
            WysiwygBlock::Heading { level, text } => {
                let lvl = (*level).clamp(1, 6) as usize;
                for _ in 0..lvl {
                    out.push('#');
                }
                out.push(' ');
                out.push_str(text);
            }
            WysiwygBlock::Paragraph { text } => {
                out.push_str(text);
            }
            WysiwygBlock::BulletItem { indent, text } => {
                for _ in 0..(*indent * 2) {
                    out.push(' ');
                }
                out.push_str("- ");
                out.push_str(text);
            }
            WysiwygBlock::OrderedItem {
                indent,
                number,
                text,
            } => {
                for _ in 0..(*indent * 2) {
                    out.push(' ');
                }
                out.push_str(&format!("{}. {}", number, text));
            }
            WysiwygBlock::TaskItem {
                indent,
                checked,
                text,
            } => {
                for _ in 0..(*indent * 2) {
                    out.push(' ');
                }
                if *checked {
                    out.push_str("- [x] ");
                } else {
                    out.push_str("- [ ] ");
                }
                out.push_str(text);
            }
            WysiwygBlock::Blockquote { text } => {
                if text.is_empty() {
                    out.push_str("> ");
                } else {
                    for (li, l) in text.split('\n').enumerate() {
                        if li > 0 {
                            out.push('\n');
                        }
                        if l.is_empty() {
                            out.push('>');
                        } else {
                            out.push_str("> ");
                            out.push_str(l);
                        }
                    }
                }
            }
            WysiwygBlock::Callout { kind, title, text } => {
                out.push_str("> [!");
                out.push_str(kind.tag());
                out.push(']');
                if !title.trim().is_empty() {
                    out.push(' ');
                    out.push_str(title.trim());
                }
                if !text.is_empty() {
                    for l in text.split('\n') {
                        out.push('\n');
                        if l.is_empty() {
                            out.push('>');
                        } else {
                            out.push_str("> ");
                            out.push_str(l);
                        }
                    }
                }
            }
            WysiwygBlock::CodeBlock { language, code } => {
                let fence = if code.contains("```") { "````" } else { "```" };
                out.push_str(fence);
                out.push_str(language.trim());
                out.push('\n');
                out.push_str(code);
                if !code.is_empty() && !code.ends_with('\n') {
                    out.push('\n');
                }
                out.push_str(fence);
            }
            WysiwygBlock::Table {
                headers,
                alignments,
                rows,
            } => {
                let cols = headers.len().max(1);
                out.push('|');
                for c in 0..cols {
                    let h = headers.get(c).map(|s| s.as_str()).unwrap_or("");
                    out.push(' ');
                    out.push_str(&escape_table_cell(h));
                    out.push_str(" |");
                }
                out.push('\n');
                out.push('|');
                for c in 0..cols {
                    let align = alignments.get(c).copied().unwrap_or(TableAlign::Left);
                    match align {
                        TableAlign::Left => out.push_str(" --- |"),
                        TableAlign::Center => out.push_str(" :---: |"),
                        TableAlign::Right => out.push_str(" ---: |"),
                    }
                }
                for row in rows {
                    out.push('\n');
                    out.push('|');
                    for c in 0..cols {
                        let cell = row.get(c).map(|s| s.as_str()).unwrap_or("");
                        out.push(' ');
                        out.push_str(&escape_table_cell(cell));
                        out.push_str(" |");
                    }
                }
            }
            WysiwygBlock::Image { alt, src } => {
                out.push_str("![");
                out.push_str(alt);
                out.push_str("](");
                if src.contains(' ') {
                    out.push('<');
                    out.push_str(src);
                    out.push('>');
                } else {
                    out.push_str(src);
                }
                out.push(')');
            }
            WysiwygBlock::Divider => {
                out.push_str("---");
            }
        }
    }
    out
}

fn escape_table_cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

/// Renumber consecutive ordered list items at the same indent level (1, 2, 3...).
pub fn renumber_ordered_lists(blocks: &mut [WysiwygBlock]) {
    let mut counters: Vec<u64> = Vec::new();
    for block in blocks.iter_mut() {
        match block {
            WysiwygBlock::OrderedItem { indent, number, .. } => {
                let lvl = *indent;
                if counters.len() <= lvl {
                    counters.resize(lvl + 1, 0);
                } else {
                    counters.truncate(lvl + 1);
                }
                counters[lvl] += 1;
                *number = counters[lvl];
            }
            WysiwygBlock::BulletItem { .. } | WysiwygBlock::TaskItem { .. } => {
                // Keep outer list counters intact if nested, otherwise reset
            }
            _ => {
                counters.clear();
            }
        }
    }
}

// ---- Confluence-style Markdown Input Rules ----

/// Inspect a `Paragraph` block and auto-convert it if the user typed a Markdown
/// block shortcut prefix (e.g., `# `, `## `, `- `, `1. `, `[] `, `> `, ```` ``` ````, `---`).
/// Returns `true` if the block was converted.
pub fn apply_markdown_input_rule(block: &mut WysiwygBlock) -> bool {
    let WysiwygBlock::Paragraph { text } = block else {
        return false;
    };

    // Headings: `# ` .. `###### `
    let hashes = text.chars().take_while(|&c| c == '#').count();
    if (1..=6).contains(&hashes) {
        if let Some(rest) = text[hashes..].strip_prefix(' ') {
            *block = WysiwygBlock::Heading {
                level: hashes as u8,
                text: rest.to_string(),
            };
            return true;
        }
    }

    // Task list: `[] `, `[ ] `, `[x] `, `[X] `, `- [ ] `, `- [x] `
    if let Some(rest) = text
        .strip_prefix("[] ")
        .or_else(|| text.strip_prefix("[ ] "))
        .or_else(|| text.strip_prefix("- [ ] "))
    {
        *block = WysiwygBlock::TaskItem {
            indent: 0,
            checked: false,
            text: rest.to_string(),
        };
        return true;
    }
    if let Some(rest) = text
        .strip_prefix("[x] ")
        .or_else(|| text.strip_prefix("[X] "))
        .or_else(|| text.strip_prefix("- [x] "))
        .or_else(|| text.strip_prefix("- [X] "))
    {
        *block = WysiwygBlock::TaskItem {
            indent: 0,
            checked: true,
            text: rest.to_string(),
        };
        return true;
    }

    // Bullet list: `- `, `* `, `+ `
    if let Some(rest) = text
        .strip_prefix("- ")
        .or_else(|| text.strip_prefix("* "))
        .or_else(|| text.strip_prefix("+ "))
    {
        *block = WysiwygBlock::BulletItem {
            indent: 0,
            text: rest.to_string(),
        };
        return true;
    }

    // Ordered list: `1. `
    let digits = text.chars().take_while(|c| c.is_ascii_digit()).count();
    if (1..=6).contains(&digits) {
        if let Some(rest) = text[digits..].strip_prefix(". ") {
            if let Ok(num) = text[..digits].parse::<u64>() {
                *block = WysiwygBlock::OrderedItem {
                    indent: 0,
                    number: num,
                    text: rest.to_string(),
                };
                return true;
            }
        }
    }

    // Blockquote: `> `
    if let Some(rest) = text.strip_prefix("> ") {
        *block = WysiwygBlock::Blockquote {
            text: rest.to_string(),
        };
        return true;
    }

    // Code block: ``` or ```lang followed by space or newline
    if let Some(after) = text.strip_prefix("```") {
        if after.ends_with(' ') || after.ends_with('\n') {
            let lang = after.trim().to_string();
            *block = WysiwygBlock::CodeBlock {
                language: lang,
                code: String::new(),
            };
            return true;
        }
    }

    // Divider: `---` (or `--- `)
    if text == "---" || text == "--- " {
        *block = WysiwygBlock::Divider;
        return true;
    }

    false
}

// ---- Inline Formatting Utilities ----

fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

/// Wrap or unwrap the selected character range in `text` with `marker` (e.g. `**`, `*`, `~~`, `` ` ``).
/// If no selection (or empty selection), inserts `{marker}{placeholder}{marker}` at cursor (or end).
/// Returns the new inner selection `(start_char, end_char)`.
pub fn toggle_inline_wrap(
    text: &mut String,
    sel: Option<(usize, usize)>,
    marker: &str,
    placeholder: &str,
) -> (usize, usize) {
    let total_chars = text.chars().count();
    let m_chars = marker.chars().count();

    let (start_c, end_c) = match sel {
        Some((a, b)) => {
            let lo = a.min(b).min(total_chars);
            let hi = a.max(b).min(total_chars);
            (lo, hi)
        }
        None => (total_chars, total_chars),
    };

    if start_c == end_c {
        let insert_b = char_to_byte_idx(text, start_c);
        let snippet = format!("{}{}{}", marker, placeholder, marker);
        text.insert_str(insert_b, &snippet);
        let inner_start = start_c + m_chars;
        let inner_end = inner_start + placeholder.chars().count();
        return (inner_start, inner_end);
    }

    let start_b = char_to_byte_idx(text, start_c);
    let end_b = char_to_byte_idx(text, end_c);
    let selected = &text[start_b..end_b];

    // Case 1: Selected text itself starts and ends with marker -> unwrap
    if selected.len() >= marker.len() * 2
        && selected.starts_with(marker)
        && selected.ends_with(marker)
    {
        let inner = selected[marker.len()..selected.len() - marker.len()].to_string();
        let inner_chars = inner.chars().count();
        text.replace_range(start_b..end_b, &inner);
        return (start_c, start_c + inner_chars);
    }

    // Case 2: Surrounding characters match marker -> unwrap surrounding
    if start_c >= m_chars && end_c + m_chars <= total_chars {
        let pre_b = char_to_byte_idx(text, start_c - m_chars);
        let post_b = char_to_byte_idx(text, end_c + m_chars);
        if &text[pre_b..start_b] == marker && &text[end_b..post_b] == marker {
            let inner = text[start_b..end_b].to_string();
            let inner_chars = inner.chars().count();
            text.replace_range(pre_b..post_b, &inner);
            let new_start = start_c - m_chars;
            return (new_start, new_start + inner_chars);
        }
    }

    // Case 3: Wrap selected text
    let wrapped = format!("{}{}{}", marker, selected, marker);
    let sel_chars = end_c - start_c;
    text.replace_range(start_b..end_b, &wrapped);
    (start_c + m_chars, start_c + m_chars + sel_chars)
}

/// Insert a Markdown link `[label](url)` at selection or end of `text`.
/// If a non-empty selection exists, uses the selected text as the link label.
pub fn insert_markdown_link(
    text: &mut String,
    sel: Option<(usize, usize)>,
    default_label: &str,
    url: &str,
) -> (usize, usize) {
    let total_chars = text.chars().count();
    let (start_c, end_c) = match sel {
        Some((a, b)) => (a.min(b).min(total_chars), a.max(b).min(total_chars)),
        None => (total_chars, total_chars),
    };
    let start_b = char_to_byte_idx(text, start_c);
    let end_b = char_to_byte_idx(text, end_c);
    let label = if start_c < end_c {
        text[start_b..end_b].to_string()
    } else {
        default_label.to_string()
    };
    let snippet = format!("[{}]({})", label, url);
    text.replace_range(start_b..end_b, &snippet);
    let url_start = start_c + 1 + label.chars().count() + 2;
    let url_end = url_start + url.chars().count();
    (url_start, url_end)
}

// ---- Inline Markdown Span Parser (for rich unfocused block rendering) ----

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineSpan {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
}

/// Parse inline Markdown (bold, italic, strikethrough, inline code, links) into styled spans.
pub fn parse_inline_spans(text: &str) -> Vec<InlineSpan> {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_STRIKETHROUGH);

    let parser = Parser::new_ext(text, opts);
    let mut spans = Vec::new();
    let mut bold = false;
    let mut italic = false;
    let mut strike = false;
    let mut link: Option<String> = None;

    for ev in parser {
        match ev {
            Event::Start(Tag::Strong) => bold = true,
            Event::End(TagEnd::Strong) => bold = false,
            Event::Start(Tag::Emphasis) => italic = true,
            Event::End(TagEnd::Emphasis) => italic = false,
            Event::Start(Tag::Strikethrough) => strike = true,
            Event::End(TagEnd::Strikethrough) => strike = false,
            Event::Start(Tag::Link { dest_url, .. }) => link = Some(dest_url.to_string()),
            Event::End(TagEnd::Link) => link = None,
            Event::Text(t) => {
                spans.push(InlineSpan {
                    text: t.to_string(),
                    bold,
                    italic,
                    strike,
                    code: false,
                    link: link.clone(),
                });
            }
            Event::Code(c) => {
                spans.push(InlineSpan {
                    text: c.to_string(),
                    bold,
                    italic,
                    strike,
                    code: true,
                    link: link.clone(),
                });
            }
            Event::SoftBreak | Event::HardBreak => {
                spans.push(InlineSpan {
                    text: "\n".to_string(),
                    bold: false,
                    italic: false,
                    strike: false,
                    code: false,
                    link: None,
                });
            }
            _ => {}
        }
    }

    spans
}

// ---- Unified Multi-Line Document Editing Helpers ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinePrefixKind {
    Normal,
    Heading(u8),
    Bullet,
    Ordered,
    Task,
    Quote,
}

/// Strip any leading Markdown block prefix (`# `, `- [ ] `, `- `, `1. `, `> `) from a single line.
fn strip_line_block_prefix(line: &str) -> &str {
    let trimmed = line.trim_start_matches([' ', '\t']);
    // Headings
    let hashes = trimmed.chars().take_while(|&c| c == '#').count();
    if (1..=6).contains(&hashes) {
        if let Some(rest) = trimmed[hashes..].strip_prefix(' ') {
            return rest;
        }
    }
    // Task list
    for pat in ["- [ ] ", "- [x] ", "- [X] ", "* [ ] ", "* [x] ", "* [X] "] {
        if let Some(rest) = trimmed.strip_prefix(pat) {
            return rest;
        }
    }
    // Bullet list
    for pat in ["- ", "* ", "+ "] {
        if let Some(rest) = trimmed.strip_prefix(pat) {
            return rest;
        }
    }
    // Ordered list
    let digits = trimmed.chars().take_while(|c| c.is_ascii_digit()).count();
    if (1..=6).contains(&digits) {
        if let Some(rest) = trimmed[digits..]
            .strip_prefix(". ")
            .or_else(|| trimmed[digits..].strip_prefix(") "))
        {
            return rest;
        }
    }
    // Quote
    if let Some(rest) = trimmed.strip_prefix("> ") {
        return rest;
    }
    if let Some(rest) = trimmed.strip_prefix('>') {
        return rest;
    }
    line
}

/// Return the byte range `[start_byte, end_byte]` covering all full lines touched by `sel`.
pub fn line_byte_range_for_selection(text: &str, sel: Option<(usize, usize)>) -> (usize, usize) {
    let total_chars = text.chars().count();
    let (lo_c, hi_c) = match sel {
        Some((a, b)) => (a.min(b).min(total_chars), a.max(b).min(total_chars)),
        None => (total_chars, total_chars),
    };
    let lo_b = char_to_byte_idx(text, lo_c);
    let hi_b = char_to_byte_idx(text, hi_c);
    let line_start = text[..lo_b].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let line_end = text[hi_b..]
        .find('\n')
        .map(|off| hi_b + off)
        .unwrap_or(text.len());
    (line_start, line_end)
}

/// Toggle or apply a Markdown line prefix across all lines touched by `sel` (single or multi-line).
/// Returns the new character selection covering the modified lines.
pub fn toggle_lines_prefix(
    text: &mut String,
    sel: Option<(usize, usize)>,
    kind: LinePrefixKind,
) -> (usize, usize) {
    let (start_b, end_b) = line_byte_range_for_selection(text, sel);
    let slice = &text[start_b..end_b];
    let lines: Vec<&str> = slice.split('\n').collect();

    // Check if all non-empty lines already have this prefix -> if so, toggle off to Normal
    let already_has = match kind {
        LinePrefixKind::Normal => false,
        LinePrefixKind::Heading(lvl) => {
            let pat = format!("{} ", "#".repeat(lvl.clamp(1, 6) as usize));
            lines.iter().all(|l| l.trim_start().starts_with(&pat))
        }
        LinePrefixKind::Bullet => lines
            .iter()
            .all(|l| {
                let t = l.trim_start();
                (t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ "))
                    && !t.starts_with("- [")
            }),
        LinePrefixKind::Ordered => lines
            .iter()
            .all(|l| parse_ordered_item(l).is_some()),
        LinePrefixKind::Task => lines
            .iter()
            .all(|l| parse_task_item(l).is_some()),
        LinePrefixKind::Quote => lines
            .iter()
            .all(|l| l.trim_start().starts_with('>')),
    };

    let effective = if already_has {
        LinePrefixKind::Normal
    } else {
        kind
    };

    let mut out_lines = Vec::with_capacity(lines.len());
    for (idx, line) in lines.iter().enumerate() {
        let stripped = strip_line_block_prefix(line);
        let new_line = match effective {
            LinePrefixKind::Normal => stripped.to_string(),
            LinePrefixKind::Heading(lvl) => {
                format!("{} {}", "#".repeat(lvl.clamp(1, 6) as usize), stripped)
            }
            LinePrefixKind::Bullet => format!("- {}", stripped),
            LinePrefixKind::Ordered => format!("{}. {}", idx + 1, stripped),
            LinePrefixKind::Task => format!("- [ ] {}", stripped),
            LinePrefixKind::Quote => format!("> {}", stripped),
        };
        out_lines.push(new_line);
    }

    let replacement = out_lines.join("\n");
    let start_c = text[..start_b].chars().count();
    let repl_chars = replacement.chars().count();
    text.replace_range(start_b..end_b, &replacement);
    (start_c, start_c + repl_chars)
}

/// Insert a standalone Markdown block snippet cleanly around the current cursor line.
/// Returns the new cursor range inside/after the inserted block.
pub fn insert_block_at_cursor(
    text: &mut String,
    sel: Option<(usize, usize)>,
    snippet: &str,
) -> (usize, usize) {
    let total_chars = text.chars().count();
    let cursor_c = sel
        .map(|(a, b)| a.max(b).min(total_chars))
        .unwrap_or(total_chars);
    let cursor_b = char_to_byte_idx(text, cursor_c);

    // Find end of current line so we don't split a sentence mid-word
    let insert_b = text[cursor_b..]
        .find('\n')
        .map(|off| cursor_b + off)
        .unwrap_or(text.len());

    let prefix = if insert_b == 0 {
        ""
    } else if text[..insert_b].ends_with("\n\n") {
        ""
    } else if text[..insert_b].ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let suffix = if insert_b < text.len() && text[insert_b..].starts_with("\n\n") {
        ""
    } else if insert_b < text.len() && text[insert_b..].starts_with('\n') {
        "\n"
    } else {
        "\n\n"
    };

    let full = format!("{}{}{}", prefix, snippet, suffix);
    let caret_c = text[..insert_b].chars().count()
        + prefix.chars().count()
        + snippet.chars().count();
    text.insert_str(insert_b, &full);
    (caret_c, caret_c)
}

/// Inspect the line containing `cursor_char` and return a human-readable block style label.
pub fn current_line_style_label(text: &str, cursor_char: usize) -> &'static str {
    let (start_b, end_b) = line_byte_range_for_selection(text, Some((cursor_char, cursor_char)));
    let line = &text[start_b..end_b];
    let trimmed = line.trim();
    if let Some((lvl, _)) = parse_atx_heading(trimmed) {
        return match lvl {
            1 => "Heading 1",
            2 => "Heading 2",
            3 => "Heading 3",
            4 => "Heading 4",
            5 => "Heading 5",
            _ => "Heading 6",
        };
    }
    if parse_task_item(line).is_some() {
        return "Task list";
    }
    if parse_bullet_item(line).is_some() {
        return "Bullet list";
    }
    if parse_ordered_item(line).is_some() {
        return "Numbered list";
    }
    if trimmed.starts_with("> [!") {
        return "Callout panel";
    }
    if trimmed.starts_with('>') {
        return "Quote";
    }
    if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
        return "Code block";
    }
    if parse_image_block(trimmed).is_some() {
        return "Image";
    }
    "Normal text"
}

/// Toggle `- [ ]` <-> `- [x]` on a specific 0-based line index. Returns true if toggled.
pub fn toggle_task_checkbox_on_line(text: &mut String, line_idx: usize) -> bool {
    let mut cur_line = 0usize;
    let mut byte_pos = 0usize;
    for line in text.split('\n') {
        if cur_line == line_idx {
            if let Some(pos) = line.find("[ ]") {
                let abs = byte_pos + pos;
                text.replace_range(abs..abs + 3, "[x]");
                return true;
            } else if let Some(pos) = line.find("[x]").or_else(|| line.find("[X]")) {
                let abs = byte_pos + pos;
                text.replace_range(abs..abs + 3, "[ ]");
                return true;
            }
            return false;
        }
        byte_pos += line.len() + 1;
        cur_line += 1;
    }
    false
}

/// Embedded visual media items (images and Mermaid diagrams) extracted from a Markdown document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocumentMedia {
    Image {
        line_idx: usize,
        alt: String,
        src: String,
    },
    Mermaid {
        line_idx: usize,
        code: String,
    },
}

/// Extract all images (`![alt](src)`) and fenced Mermaid blocks from a Markdown document.
pub fn extract_document_media(text: &str) -> Vec<DocumentMedia> {
    let mut media = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        if let Some((fc, fl, lang)) = parse_fence_open(trimmed) {
            let start_line = i;
            i += 1;
            let mut buf = Vec::new();
            while i < lines.len() {
                if is_fence_close(lines[i].trim(), fc, fl) {
                    i += 1;
                    break;
                }
                buf.push(lines[i]);
                i += 1;
            }
            if lang.eq_ignore_ascii_case("mermaid") {
                media.push(DocumentMedia::Mermaid {
                    line_idx: start_line,
                    code: buf.join("\n"),
                });
            }
            continue;
        }
        if let Some((alt, src)) = parse_image_block(trimmed) {
            media.push(DocumentMedia::Image {
                line_idx: i,
                alt,
                src,
            });
        }
        i += 1;
    }
    media
}

// ---- Cross-Block Multi-Line Selection Engine (Confluence-style) ----

/// A continuous selection spanning one or more `WysiwygBlock`s.
/// Each endpoint is `(block_idx, source_char_idx)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MultiBlockSelection {
    pub anchor: (usize, usize),
    pub head: (usize, usize),
}

impl MultiBlockSelection {
    pub fn ordered(self) -> ((usize, usize), (usize, usize)) {
        if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }

    pub fn is_single_block(self) -> bool {
        self.anchor.0 == self.head.0
    }

    pub fn is_empty(self) -> bool {
        self.anchor == self.head
    }

    pub fn block_range(self) -> (usize, usize) {
        let ((sb, _), (eb, _)) = self.ordered();
        (sb, eb)
    }

    /// Return the selected source char range `(start_c, end_c)` inside `block_idx`,
    /// or `None` if `block_idx` is not part of the selection.
    pub fn char_range_in_block(
        self,
        block_idx: usize,
        block_char_len: usize,
    ) -> Option<(usize, usize)> {
        let ((sb, sc), (eb, ec)) = self.ordered();
        if block_idx < sb || block_idx > eb {
            return None;
        }
        if sb == eb {
            let lo = sc.min(block_char_len);
            let hi = ec.min(block_char_len);
            return Some((lo, hi));
        }
        if block_idx == sb {
            Some((sc.min(block_char_len), block_char_len))
        } else if block_idx == eb {
            Some((0, ec.min(block_char_len)))
        } else {
            Some((0, block_char_len))
        }
    }
}

fn slice_chars(s: &str, start_c: usize, end_c: usize) -> String {
    let total = s.chars().count();
    let lo = start_c.min(total);
    let hi = end_c.min(total).max(lo);
    let b0 = char_to_byte_idx(s, lo);
    let b1 = char_to_byte_idx(s, hi);
    s[b0..b1].to_string()
}

/// Extract selected content across one or more blocks as clean Markdown / text for Copy/Cut.
pub fn extract_multi_selection_markdown(
    blocks: &[WysiwygBlock],
    sel: MultiBlockSelection,
) -> String {
    if blocks.is_empty() || sel.is_empty() {
        return String::new();
    }
    let ((sb, sc), (eb, ec)) = sel.ordered();
    let sb = sb.min(blocks.len() - 1);
    let eb = eb.min(blocks.len() - 1);

    if sb == eb {
        if let Some(t) = blocks[sb].text_ref() {
            return slice_chars(t, sc, ec);
        }
        return serialize_markdown_blocks(&blocks[sb..=sb]);
    }

    let mut selected_blocks: Vec<WysiwygBlock> = Vec::new();
    for (idx, block) in blocks.iter().enumerate().take(eb + 1).skip(sb) {
        if idx == sb {
            if let Some(t) = block.text_ref() {
                let len = t.chars().count();
                let mut cloned = block.clone();
                if let Some(mt) = cloned.text_mut() {
                    *mt = slice_chars(t, sc, len);
                }
                selected_blocks.push(cloned);
            } else {
                selected_blocks.push(block.clone());
            }
        } else if idx == eb {
            if let Some(t) = block.text_ref() {
                if ec > 0 {
                    let mut cloned = block.clone();
                    if let Some(mt) = cloned.text_mut() {
                        *mt = slice_chars(t, 0, ec);
                    }
                    selected_blocks.push(cloned);
                }
            } else if ec > 0 {
                selected_blocks.push(block.clone());
            }
        } else {
            selected_blocks.push(block.clone());
        }
    }

    serialize_markdown_blocks(&selected_blocks)
}

/// Delete the selected range across one or more blocks, merging boundary text blocks
/// cleanly (Confluence-style). Returns `(caret_block_idx, caret_char_idx)`.
pub fn delete_multi_selection(
    blocks: &mut Vec<WysiwygBlock>,
    sel: MultiBlockSelection,
) -> (usize, usize) {
    if blocks.is_empty() {
        blocks.push(WysiwygBlock::empty_paragraph());
        return (0, 0);
    }
    let ((sb, sc), (eb, ec)) = sel.ordered();
    let sb = sb.min(blocks.len() - 1);
    let eb = eb.min(blocks.len() - 1);

    if sb == eb {
        if let Some(t) = blocks[sb].text_mut() {
            let total = t.chars().count();
            let lo = sc.min(total);
            let hi = ec.min(total).max(lo);
            let b0 = char_to_byte_idx(t, lo);
            let b1 = char_to_byte_idx(t, hi);
            t.replace_range(b0..b1, "");
            return (sb, lo);
        } else if ec > sc {
            blocks.remove(sb);
            if blocks.is_empty() {
                blocks.push(WysiwygBlock::empty_paragraph());
            }
            let target = sb.min(blocks.len() - 1);
            return (target, 0);
        }
        return (sb, 0);
    }

    // Cross-block deletion
    let start_is_text = blocks[sb].text_ref().is_some();
    let end_suffix: Option<String> = blocks[eb].text_ref().map(|t| {
        let total = t.chars().count();
        slice_chars(t, ec.min(total), total)
    });

    if start_is_text {
        let prefix = {
            let t = blocks[sb].text_ref().unwrap();
            slice_chars(t, 0, sc)
        };
        let caret_c = prefix.chars().count();
        let merged = if let Some(suf) = end_suffix {
            format!("{}{}", prefix, suf)
        } else {
            prefix
        };
        if let Some(mt) = blocks[sb].text_mut() {
            *mt = merged;
        }
        // Remove (sb + 1)..=eb
        blocks.drain((sb + 1)..=eb);
        (sb, caret_c)
    } else {
        // Start block is non-text (Image / Table / Divider)
        if let Some(suf) = end_suffix {
            blocks.drain(sb..=eb);
            blocks.insert(sb, WysiwygBlock::Paragraph { text: suf });
            (sb, 0)
        } else {
            blocks.drain(sb..=eb);
            if blocks.is_empty() {
                blocks.push(WysiwygBlock::empty_paragraph());
            }
            let target = sb.min(blocks.len() - 1);
            (target, 0)
        }
    }
}

/// Replace a multi-block selection with typed or pasted text (supports multi-line Markdown).
/// Returns `(caret_block_idx, caret_char_idx)`.
pub fn replace_multi_selection_with_text(
    blocks: &mut Vec<WysiwygBlock>,
    sel: MultiBlockSelection,
    replacement: &str,
) -> (usize, usize) {
    let (caret_b, caret_c) = delete_multi_selection(blocks, sel);
    if replacement.is_empty() {
        return (caret_b, caret_c);
    }

    // Single-line text: insert directly into the caret block if text-capable
    if !replacement.contains('\n') {
        if let Some(t) = blocks.get_mut(caret_b).and_then(|b| b.text_mut()) {
            let b_idx = char_to_byte_idx(t, caret_c);
            t.insert_str(b_idx, replacement);
            return (caret_b, caret_c + replacement.chars().count());
        }
    }

    // Multi-line or non-text caret block: parse pasted Markdown into blocks and splice
    let mut pasted = parse_markdown_blocks(replacement);
    if pasted.is_empty() {
        return (caret_b, caret_c);
    }

    if let Some(cur_text) = blocks[caret_b].text_ref().map(|s| s.to_string()) {
        let prefix = slice_chars(&cur_text, 0, caret_c);
        let suffix = slice_chars(&cur_text, caret_c, cur_text.chars().count());

        if let Some(first_t) = pasted[0].text_mut() {
            if !prefix.is_empty() {
                first_t.insert_str(0, &prefix);
            }
        } else if !prefix.is_empty() {
            pasted.insert(0, WysiwygBlock::Paragraph { text: prefix });
        }

        let last_idx = pasted.len() - 1;
        let final_c = if let Some(last_t) = pasted[last_idx].text_mut() {
            let end_before_suf = last_t.chars().count();
            if !suffix.is_empty() {
                last_t.push_str(&suffix);
            }
            end_before_suf
        } else {
            if !suffix.is_empty() {
                pasted.push(WysiwygBlock::Paragraph { text: suffix });
            }
            0
        };

        let pasted_len = pasted.len();
        blocks.splice(caret_b..=caret_b, pasted);
        (caret_b + pasted_len - 1, final_c)
    } else {
        let pasted_len = pasted.len();
        let final_c = pasted
            .last()
            .and_then(|b| b.text_ref())
            .map(|s| s.chars().count())
            .unwrap_or(0);
        let insert_at = (caret_b + 1).min(blocks.len());
        blocks.splice(insert_at..insert_at, pasted);
        (insert_at + pasted_len - 1, final_c)
    }
}

/// Build a mapping table between visual characters (with inline Markdown delimiters
/// hidden via `parse_inline_spans`) and source characters in `source`.
/// Returns `visual_to_source: Vec<usize>` where `visual_to_source[v]` is the source
/// char index corresponding to visual char `v` (length = `visual_chars + 1`).
pub fn build_visual_source_char_map(source: &str) -> Vec<usize> {
    let spans = parse_inline_spans(source);
    let src_chars: Vec<char> = source.chars().collect();
    let mut map = Vec::new();
    let mut src_pos = 0usize;

    for sp in &spans {
        for v_ch in sp.text.chars() {
            // Find matching character forward in `src_chars` (skipping Markdown syntax delimiters)
            let mut found = None;
            let mut scan = src_pos;
            while scan < src_chars.len() {
                if src_chars[scan] == v_ch {
                    found = Some(scan);
                    break;
                }
                scan += 1;
            }
            if let Some(pos) = found {
                map.push(pos);
                src_pos = pos + 1;
            } else {
                map.push(src_pos.min(src_chars.len()));
            }
        }
    }
    map.push(src_chars.len());
    map
}

/// Map a visual character index (from pure WYSIWYG rich galley) to source char index.
pub fn visual_to_source_char_idx(source: &str, visual_idx: usize) -> usize {
    let map = build_visual_source_char_map(source);
    map.get(visual_idx)
        .copied()
        .unwrap_or_else(|| source.chars().count())
}

/// Map a source character index to visual character index (for painting selection over pure WYSIWYG galley).
pub fn source_to_visual_char_idx(source: &str, source_idx: usize) -> usize {
    let map = build_visual_source_char_map(source);
    match map.binary_search(&source_idx) {
        Ok(v) => v,
        Err(v) => v.min(map.len().saturating_sub(1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_all_confluence_blocks() {
        let md = "\
# 프로젝트 개요

이 문서는 **VeloPad**의 *Confluence 스타일* `WYSIWYG` 에디터 테스트입니다.

- 첫 번째 항목
  - 중첩 항목
- [ ] 미완료 할 일
- [x] 완료된 할 일
1. 순서 1
2. 순서 2

> 일반 인용구입니다.

> [!INFO] 안내 사항
> 컨플루언스 스타일의 정보 패널입니다.

> [!WARNING] 주의
> 중요한 경고 메시지입니다.

```rust
fn main() {
    println!(\"hello\");
}
```

| 기능 | 상태 | 비고 |
| --- | :---: | ---: |
| WYSIWYG | 완료 | 100% |
| Mermaid | 완료 | 지원 |

---";

        let blocks = parse_markdown_blocks(md);
        assert_eq!(blocks.len(), 14);
        assert!(matches!(&blocks[0], WysiwygBlock::Heading { level: 1, text } if text == "프로젝트 개요"));
        assert!(matches!(&blocks[1], WysiwygBlock::Paragraph { .. }));
        assert!(matches!(&blocks[2], WysiwygBlock::BulletItem { indent: 0, text } if text == "첫 번째 항목"));
        assert!(matches!(&blocks[3], WysiwygBlock::BulletItem { indent: 1, text } if text == "중첩 항목"));
        assert!(matches!(&blocks[4], WysiwygBlock::TaskItem { checked: false, .. }));
        assert!(matches!(&blocks[5], WysiwygBlock::TaskItem { checked: true, .. }));
        assert!(matches!(&blocks[6], WysiwygBlock::OrderedItem { number: 1, .. }));
        assert!(matches!(&blocks[7], WysiwygBlock::OrderedItem { number: 2, .. }));
        assert!(matches!(&blocks[8], WysiwygBlock::Blockquote { text } if text == "일반 인용구입니다."));
        assert!(matches!(&blocks[9], WysiwygBlock::Callout { kind: CalloutKind::Info, title, .. } if title == "안내 사항"));
        assert!(matches!(&blocks[10], WysiwygBlock::Callout { kind: CalloutKind::Warning, title, .. } if title == "주의"));
        assert!(matches!(&blocks[11], WysiwygBlock::CodeBlock { language, .. } if language == "rust"));
        assert!(matches!(&blocks[12], WysiwygBlock::Table { headers, rows, .. } if headers.len() == 3 && rows.len() == 2));
        assert!(matches!(&blocks[13], WysiwygBlock::Divider));

        let serialized = serialize_markdown_blocks(&blocks);
        let reparsed = parse_markdown_blocks(&serialized);
        assert_eq!(blocks, reparsed);
    }

    #[test]
    fn input_rules_convert_markdown_shortcuts() {
        let mut b = WysiwygBlock::Paragraph {
            text: "## 제목 테스트".to_string(),
        };
        assert!(apply_markdown_input_rule(&mut b));
        assert_eq!(
            b,
            WysiwygBlock::Heading {
                level: 2,
                text: "제목 테스트".to_string()
            }
        );

        let mut b = WysiwygBlock::Paragraph {
            text: "- 항목".to_string(),
        };
        assert!(apply_markdown_input_rule(&mut b));
        assert_eq!(
            b,
            WysiwygBlock::BulletItem {
                indent: 0,
                text: "항목".to_string()
            }
        );

        let mut b = WysiwygBlock::Paragraph {
            text: "[] 체크박스".to_string(),
        };
        assert!(apply_markdown_input_rule(&mut b));
        assert_eq!(
            b,
            WysiwygBlock::TaskItem {
                indent: 0,
                checked: false,
                text: "체크박스".to_string()
            }
        );

        let mut b = WysiwygBlock::Paragraph {
            text: "1. 번호".to_string(),
        };
        assert!(apply_markdown_input_rule(&mut b));
        assert_eq!(
            b,
            WysiwygBlock::OrderedItem {
                indent: 0,
                number: 1,
                text: "번호".to_string()
            }
        );

        let mut b = WysiwygBlock::Paragraph {
            text: "> 인용".to_string(),
        };
        assert!(apply_markdown_input_rule(&mut b));
        assert_eq!(
            b,
            WysiwygBlock::Blockquote {
                text: "인용".to_string()
            }
        );

        let mut b = WysiwygBlock::Paragraph {
            text: "```mermaid ".to_string(),
        };
        assert!(apply_markdown_input_rule(&mut b));
        assert_eq!(
            b,
            WysiwygBlock::CodeBlock {
                language: "mermaid".to_string(),
                code: String::new()
            }
        );

        let mut b = WysiwygBlock::Paragraph {
            text: "---".to_string(),
        };
        assert!(apply_markdown_input_rule(&mut b));
        assert_eq!(b, WysiwygBlock::Divider);
    }

    #[test]
    fn toggle_inline_wrap_utf8_korean() {
        let mut s = "안녕 세상".to_string();
        // Wrap "세상" (chars 3..5)
        let sel = toggle_inline_wrap(&mut s, Some((3, 5)), "**", "bold");
        assert_eq!(s, "안녕 **세상**");
        assert_eq!(sel, (5, 7));

        // Unwrap surrounding "**"
        let sel2 = toggle_inline_wrap(&mut s, Some(sel), "**", "bold");
        assert_eq!(s, "안녕 세상");
        assert_eq!(sel2, (3, 5));
    }

    #[test]
    fn parse_inline_spans_rich() {
        let spans = parse_inline_spans("일반 **굵게** *기울임* ~~취소~~ `코드` [링크](https://example.com)");
        assert!(spans.iter().any(|sp| sp.bold && sp.text == "굵게"));
        assert!(spans.iter().any(|sp| sp.italic && sp.text == "기울임"));
        assert!(spans.iter().any(|sp| sp.strike && sp.text == "취소"));
        assert!(spans.iter().any(|sp| sp.code && sp.text == "코드"));
        assert!(spans
            .iter()
            .any(|sp| sp.link.as_deref() == Some("https://example.com") && sp.text == "링크"));
    }

    #[test]
    fn roundtrip_image_blocks_with_and_without_spaces() {
        let md = "![아키텍처](assets/arch.png)\n\n![스크린샷](</Users/test/My Photos/shot 1.png>)";
        let blocks = parse_markdown_blocks(md);
        assert_eq!(blocks.len(), 2);
        assert_eq!(
            blocks[0],
            WysiwygBlock::Image {
                alt: "아키텍처".to_string(),
                src: "assets/arch.png".to_string()
            }
        );
        assert_eq!(
            blocks[1],
            WysiwygBlock::Image {
                alt: "스크린샷".to_string(),
                src: "/Users/test/My Photos/shot 1.png".to_string()
            }
        );
        let ser = serialize_markdown_blocks(&blocks);
        assert_eq!(parse_markdown_blocks(&ser), blocks);
    }

    #[test]
    fn toggle_lines_prefix_multiline_selection() {
        let mut doc = "첫째 줄\n둘째 줄\n셋째 줄".to_string();
        // Select across lines 1 and 2
        let sel = toggle_lines_prefix(&mut doc, Some((1, 8)), LinePrefixKind::Bullet);
        assert_eq!(doc, "- 첫째 줄\n- 둘째 줄\n셋째 줄");
        assert_eq!(sel, (0, 13));

        // Toggling bullet again removes it cleanly
        toggle_lines_prefix(&mut doc, Some(sel), LinePrefixKind::Bullet);
        assert_eq!(doc, "첫째 줄\n둘째 줄\n셋째 줄");

        // Ordered list across all 3 lines
        let all_len = doc.chars().count();
        toggle_lines_prefix(&mut doc, Some((0, all_len)), LinePrefixKind::Ordered);
        assert_eq!(doc, "1. 첫째 줄\n2. 둘째 줄\n3. 셋째 줄");
    }

    #[test]
    fn extract_media_and_toggle_checkbox() {
        let mut doc = "- [ ] 작업 1\n![다이어그램](img/a.png)\n```mermaid\nflowchart LR\nA-->B\n```".to_string();
        assert!(toggle_task_checkbox_on_line(&mut doc, 0));
        assert!(doc.starts_with("- [x] 작업 1"));

        let media = extract_document_media(&doc);
        assert_eq!(media.len(), 2);
        assert!(matches!(&media[0], DocumentMedia::Image { alt, src, .. } if alt == "다이어그램" && src == "img/a.png"));
        assert!(matches!(&media[1], DocumentMedia::Mermaid { code, .. } if code.contains("A-->B")));
    }

    #[test]
    fn multi_block_selection_extract_delete_and_replace() {
        let mut blocks = parse_markdown_blocks("# 제목입니다\n\n첫째 문단입니다\n\n둘째 문단입니다\n\n셋째 문단입니다");
        assert_eq!(blocks.len(), 4);

        // Select from block 1 char 3 ("문단입니다") across block 2 to block 3 char 3 ("셋째 ")
        let sel = MultiBlockSelection {
            anchor: (1, 3),
            head: (3, 3),
        };
        let copied = extract_multi_selection_markdown(&blocks, sel);
        assert_eq!(copied, "문단입니다\n\n둘째 문단입니다\n\n셋째 ");

        // Delete selection -> merges prefix of block 1 ("첫째 ") + suffix of block 3 ("문단입니다")
        let (cb, cc) = delete_multi_selection(&mut blocks, sel);
        assert_eq!((cb, cc), (1, 3));
        assert_eq!(blocks.len(), 2);
        assert_eq!(
            blocks[1],
            WysiwygBlock::Paragraph {
                text: "첫째 문단입니다".to_string()
            }
        );

        // Replace across block 0 and block 1 with pasted Markdown
        let sel2 = MultiBlockSelection {
            anchor: (0, 2),
            head: (1, 3),
        };
        let (rb, rc) = replace_multi_selection_with_text(&mut blocks, sel2, " 교체됨");
        assert_eq!((rb, rc), (0, 6));
        assert_eq!(blocks.len(), 1);
        assert_eq!(
            blocks[0],
            WysiwygBlock::Heading {
                level: 1,
                text: "제목 교체됨문단입니다".to_string()
            }
        );
    }

    #[test]
    fn visual_source_char_mapping_hides_markdown_markers() {
        let src = "안녕 **굵은** 글씨";
        // Visual text is "안녕 굵은 글씨" (8 chars)
        // Visual index 3 ('굵') maps to source index 5 ('굵' after "안녕 **")
        assert_eq!(visual_to_source_char_idx(src, 0), 0);
        assert_eq!(visual_to_source_char_idx(src, 3), 5);
        assert_eq!(visual_to_source_char_idx(src, 5), 9); // ' ' after "**"
        assert_eq!(source_to_visual_char_idx(src, 5), 3);
    }
}
