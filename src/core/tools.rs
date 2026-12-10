use base64::Engine as _;
use md5::Md5;
use quick_xml::events::Event as XmlEvent;
use quick_xml::{Reader as XmlReader, Writer as XmlWriter};
use regex::Regex;
use sha2::{Digest, Sha256};
use similar::{ChangeTag, TextDiff};
use std::io::Cursor;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone)]
pub struct FunctionSymbol {
    pub name: String,
    pub kind: String,
    pub line_1: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffTag {
    Equal,
    Delete,
    Insert,
}

#[derive(Debug, Clone)]
pub struct DiffLine {
    pub tag: DiffTag,
    pub left_line: Option<usize>,
    pub right_line: Option<usize>,
    pub content: String,
}

/// Extract function / class / struct / heading symbols for the Function List panel.
pub fn parse_function_list(text: &str, language: &str) -> Vec<FunctionSymbol> {
    let l = language.to_ascii_lowercase();
    let patterns: &[(&str, &str)] = if l.contains("rust") {
        &[
            (r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:unsafe\s+)?fn\s+([A-Za-z_]\w*)", "fn"),
            (r"^\s*(?:pub(?:\([^)]*\))?\s+)?struct\s+([A-Za-z_]\w*)", "struct"),
            (r"^\s*(?:pub(?:\([^)]*\))?\s+)?enum\s+([A-Za-z_]\w*)", "enum"),
            (r"^\s*(?:pub(?:\([^)]*\))?\s+)?trait\s+([A-Za-z_]\w*)", "trait"),
            (r"^\s*impl(?:<[^>]*>)?\s+([A-Za-z_][\w:<>,\s]*?)\s*\{", "impl"),
        ]
    } else if l.contains("python") {
        &[
            (r"^\s*(?:async\s+)?def\s+([A-Za-z_]\w*)", "def"),
            (r"^\s*class\s+([A-Za-z_]\w*)", "class"),
        ]
    } else if l.contains("javascript") || l.contains("typescript") {
        &[
            (r"^\s*(?:export\s+)?(?:async\s+)?function\s+([A-Za-z_$][\w$]*)", "fn"),
            (r"^\s*(?:export\s+)?class\s+([A-Za-z_$][\w$]*)", "class"),
            (r"^\s*(?:export\s+)?(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*=\s*(?:async\s+)?(?:\([^)]*\)|[A-Za-z_$]\w*)\s*=>", "=>"),
        ]
    } else if l.contains("go") {
        &[
            (r"^\s*func\s+(?:\([^)]*\)\s*)?([A-Za-z_]\w*)", "func"),
            (r"^\s*type\s+([A-Za-z_]\w*)\s+(?:struct|interface)", "type"),
        ]
    } else if l.contains("markdown") {
        &[(r"^(#{1,6}\s+.+)$", "H")]
    } else if l.contains("sql") {
        &[
            (r"(?i)^\s*CREATE\s+(?:OR\s+REPLACE\s+)?(?:TABLE|VIEW|FUNCTION|PROCEDURE)\s+([A-Za-z_][\w.]*)", "SQL"),
        ]
    } else if l.contains("shell") || l.contains("bash") {
        &[(r"^\s*(?:function\s+)?([A-Za-z_]\w*)\s*\(\s*\)\s*\{?", "sh")]
    } else if l.contains("json") {
        &[(r#"^\s{2}"([^"]+)"\s*:\s*[\{\[]"#, "key")]
    } else {
        // Generic C / C++ / Java / C# / PHP / Swift fallback
        &[
            (r"^\s*(?:public|private|protected|static|virtual|async|inline|extern|\s)*[\w:<>\[\]*&]+\s+([A-Za-z_]\w*)\s*\([^;]*\)\s*(?:const\s*)?\{", "fn"),
            (r"^\s*(?:public\s+|private\s+|internal\s+)?(?:class|struct|interface|enum)\s+([A-Za-z_]\w*)", "type"),
        ]
    };

    let compiled: Vec<(Regex, &str)> = patterns
        .iter()
        .filter_map(|(pat, kind)| Regex::new(pat).ok().map(|re| (re, *kind)))
        .collect();

    let mut out = Vec::new();
    for (idx, line) in text.split('\n').enumerate() {
        for (re, kind) in &compiled {
            if let Some(caps) = re.captures(line) {
                if let Some(m) = caps.get(1) {
                    out.push(FunctionSymbol {
                        name: m.as_str().trim().to_string(),
                        kind: (*kind).to_string(),
                        line_1: idx + 1,
                    });
                    break;
                }
            }
        }
    }
    out
}

pub fn compute_diff(left: &str, right: &str) -> (Vec<DiffLine>, usize, usize) {
    let diff = TextDiff::from_lines(left, right);
    let mut lines = Vec::new();
    let mut added = 0usize;
    let mut removed = 0usize;
    let mut l_no = 1usize;
    let mut r_no = 1usize;

    for change in diff.iter_all_changes() {
        let content = change.to_string_lossy().trim_end_matches('\n').to_string();
        match change.tag() {
            ChangeTag::Equal => {
                lines.push(DiffLine {
                    tag: DiffTag::Equal,
                    left_line: Some(l_no),
                    right_line: Some(r_no),
                    content,
                });
                l_no += 1;
                r_no += 1;
            }
            ChangeTag::Delete => {
                removed += 1;
                lines.push(DiffLine {
                    tag: DiffTag::Delete,
                    left_line: Some(l_no),
                    right_line: None,
                    content,
                });
                l_no += 1;
            }
            ChangeTag::Insert => {
                added += 1;
                lines.push(DiffLine {
                    tag: DiffTag::Insert,
                    left_line: None,
                    right_line: Some(r_no),
                    content,
                });
                r_no += 1;
            }
        }
    }
    (lines, added, removed)
}

pub fn base64_encode(input: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(input.as_bytes())
}

pub fn base64_decode(input: &str) -> Result<String, String> {
    let cleaned: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(cleaned.as_bytes())
        .map_err(|e| format!("Base64 decode error: {}", e))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

pub fn url_decode(input: &str) -> Result<String, String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex_str = std::str::from_utf8(&bytes[i + 1..i + 3])
                .map_err(|_| "Invalid UTF-8 in URL escape")?;
            let val = u8::from_str_radix(hex_str, 16)
                .map_err(|_| format!("Invalid hex escape %{}", hex_str))?;
            out.push(val);
            i += 3;
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

pub fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn md5_hex(input: &str) -> String {
    let mut hasher = Md5::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn ascii_to_hex(input: &str) -> String {
    input
        .as_bytes()
        .iter()
        .map(|b| format!("{:02X}", b))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn hex_to_ascii(input: &str) -> Result<String, String> {
    let clean: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = hex::decode(&clean).map_err(|e| format!("Hex decode error: {}", e))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

pub fn json_pretty(input: &str) -> Result<String, String> {
    let val: serde_json::Value =
        serde_json::from_str(input).map_err(|e| format!("Invalid JSON: {}", e))?;
    serde_json::to_string_pretty(&val).map_err(|e| format!("JSON format error: {}", e))
}

pub fn json_minify(input: &str) -> Result<String, String> {
    let val: serde_json::Value =
        serde_json::from_str(input).map_err(|e| format!("Invalid JSON: {}", e))?;
    serde_json::to_string(&val).map_err(|e| format!("JSON minify error: {}", e))
}

pub fn xml_pretty(input: &str) -> Result<String, String> {
    let mut reader = XmlReader::from_str(input);
    reader.config_mut().trim_text(true);
    let mut writer = XmlWriter::new_with_indent(Cursor::new(Vec::new()), b' ', 2);
    loop {
        match reader.read_event() {
            Ok(XmlEvent::Eof) => break,
            Ok(ev) => writer
                .write_event(ev)
                .map_err(|e| format!("XML write error: {}", e))?,
            Err(e) => return Err(format!("Invalid XML at {}: {}", reader.error_position(), e)),
        }
    }
    let bytes = writer.into_inner().into_inner();
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

pub fn xml_minify(input: &str) -> Result<String, String> {
    let mut reader = XmlReader::from_str(input);
    reader.config_mut().trim_text(true);
    let mut writer = XmlWriter::new(Cursor::new(Vec::new()));
    loop {
        match reader.read_event() {
            Ok(XmlEvent::Eof) => break,
            Ok(ev) => writer
                .write_event(ev)
                .map_err(|e| format!("XML write error: {}", e))?,
            Err(e) => return Err(format!("Invalid XML at {}: {}", reader.error_position(), e)),
        }
    }
    let bytes = writer.into_inner().into_inner();
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Generate classic 16-byte-per-row Hex + ASCII dump.
pub fn format_hex_dump(bytes: &[u8], max_bytes: usize) -> String {
    let slice = &bytes[..bytes.len().min(max_bytes)];
    let mut out = String::new();
    for (row_idx, chunk) in slice.chunks(16).enumerate() {
        let offset = row_idx * 16;
        out.push_str(&format!("{:08X}  ", offset));
        for i in 0..16 {
            if i == 8 {
                out.push(' ');
            }
            if let Some(&b) = chunk.get(i) {
                out.push_str(&format!("{:02X} ", b));
            } else {
                out.push_str("   ");
            }
        }
        out.push_str(" |");
        for &b in chunk {
            if b.is_ascii_graphic() || b == b' ' {
                out.push(b as char);
            } else {
                out.push('.');
            }
        }
        out.push_str("|\n");
    }
    if bytes.len() > max_bytes {
        out.push_str(&format!(
            "\n... ({} more bytes omitted; total {} bytes)\n",
            bytes.len() - max_bytes,
            bytes.len()
        ));
    }
    out
}

pub fn expand_run_variables(
    cmd: &str,
    path: Option<&Path>,
    current_word: &str,
    current_line: usize,
) -> String {
    let full_path = path.map(|p| p.display().to_string()).unwrap_or_default();
    let dir = path
        .and_then(|p| p.parent())
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let file_name = path
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name_part = path
        .and_then(|p| p.file_stem())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext_part = path
        .and_then(|p| p.extension())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();

    cmd.replace("$(FULL_CURRENT_PATH)", &full_path)
        .replace("$(CURRENT_DIRECTORY)", &dir)
        .replace("$(FILE_NAME)", &file_name)
        .replace("$(NAME_PART)", &name_part)
        .replace("$(EXT_PART)", &ext_part)
        .replace("$(CURRENT_WORD)", current_word)
        .replace("$(CURRENT_LINE)", &current_line.to_string())
}

pub fn execute_shell_command(command: &str, working_dir: Option<&Path>) -> String {
    let mut cmd = Command::new("/bin/sh");
    cmd.arg("-c").arg(command);
    if let Some(dir) = working_dir {
        if dir.is_dir() {
            cmd.current_dir(dir);
        }
    }
    match cmd.output() {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            format!(
                "$ {}\n[exit status: {}]\n{}{}",
                command,
                out.status.code().unwrap_or(-1),
                stdout,
                if stderr.is_empty() {
                    String::new()
                } else {
                    format!("\n--- stderr ---\n{}", stderr)
                }
            )
        }
        Err(e) => format!("Failed to execute command: {}", e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_converters_and_json_xml() {
        assert_eq!(base64_decode(&base64_encode("VeloPad 한글")).unwrap(), "VeloPad 한글");
        assert_eq!(url_decode(&url_encode("a b+c=한글")).unwrap(), "a b+c=한글");
        assert_eq!(hex_to_ascii(&ascii_to_hex("ABC")).unwrap(), "ABC");
        assert_eq!(json_minify("{ \"a\" : 1 }").unwrap(), "{\"a\":1}");
        assert!(xml_pretty("<root><a>1</a></root>").unwrap().contains('\n'));
    }

    #[test]
    fn test_function_list_and_diff() {
        let rust_src = "pub struct Foo {}\npub async fn bar() {}\n";
        let syms = parse_function_list(rust_src, "Rust");
        assert_eq!(syms.len(), 2);
        assert_eq!(syms[0].name, "Foo");
        assert_eq!(syms[1].name, "bar");

        let (diff, added, removed) = compute_diff("a\nb\n", "a\nc\nd\n");
        assert_eq!(added, 2);
        assert_eq!(removed, 1);
        assert!(!diff.is_empty());
    }
}
