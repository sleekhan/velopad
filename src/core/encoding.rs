use chardetng::EncodingDetector;
use encoding_rs::{
    BIG5, EUC_JP, EUC_KR, GB18030, GBK, SHIFT_JIS, UTF_16BE, UTF_16LE, UTF_8, WINDOWS_1252,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileEncoding {
    Utf8,
    Utf8Bom,
    Utf16LeBom,
    Utf16BeBom,
    Ansi,
    Iso8859_1,
    EucKr,
    ShiftJis,
    EucJp,
    Gbk,
    Gb18030,
    Big5,
}

impl FileEncoding {
    pub fn all() -> &'static [FileEncoding] {
        &[
            FileEncoding::Utf8,
            FileEncoding::Utf8Bom,
            FileEncoding::Utf16LeBom,
            FileEncoding::Utf16BeBom,
            FileEncoding::Ansi,
            FileEncoding::Iso8859_1,
            FileEncoding::EucKr,
            FileEncoding::ShiftJis,
            FileEncoding::EucJp,
            FileEncoding::Gbk,
            FileEncoding::Gb18030,
            FileEncoding::Big5,
        ]
    }

    pub fn label(&self) -> &'static str {
        match self {
            FileEncoding::Utf8 => "UTF-8",
            FileEncoding::Utf8Bom => "UTF-8-BOM",
            FileEncoding::Utf16LeBom => "UCS-2 LE BOM",
            FileEncoding::Utf16BeBom => "UCS-2 BE BOM",
            FileEncoding::Ansi => "ANSI (Windows-1252)",
            FileEncoding::Iso8859_1 => "ISO-8859-1",
            FileEncoding::EucKr => "Korean (EUC-KR / CP949)",
            FileEncoding::ShiftJis => "Japanese (Shift-JIS)",
            FileEncoding::EucJp => "Japanese (EUC-JP)",
            FileEncoding::Gbk => "Chinese Simplified (GBK)",
            FileEncoding::Gb18030 => "Chinese (GB18030)",
            FileEncoding::Big5 => "Chinese Traditional (Big5)",
        }
    }

    pub fn short_label(&self) -> &'static str {
        match self {
            FileEncoding::Utf8 => "UTF-8",
            FileEncoding::Utf8Bom => "UTF-8-BOM",
            FileEncoding::Utf16LeBom => "UTF-16 LE",
            FileEncoding::Utf16BeBom => "UTF-16 BE",
            FileEncoding::Ansi => "ANSI",
            FileEncoding::Iso8859_1 => "ISO-8859-1",
            FileEncoding::EucKr => "EUC-KR",
            FileEncoding::ShiftJis => "Shift-JIS",
            FileEncoding::EucJp => "EUC-JP",
            FileEncoding::Gbk => "GBK",
            FileEncoding::Gb18030 => "GB18030",
            FileEncoding::Big5 => "Big5",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EolMode {
    Lf,
    CrLf,
    Cr,
}

impl EolMode {
    pub fn label(&self) -> &'static str {
        match self {
            EolMode::CrLf => "Windows (CR LF)",
            EolMode::Lf => "Unix (LF)",
            EolMode::Cr => "Macintosh (CR)",
        }
    }

    pub fn short_label(&self) -> &'static str {
        match self {
            EolMode::CrLf => "Windows (CRLF)",
            EolMode::Lf => "Unix (LF)",
            EolMode::Cr => "Mac (CR)",
        }
    }

    #[allow(dead_code)]
    pub fn as_str(&self) -> &'static str {
        match self {
            EolMode::CrLf => "\r\n",
            EolMode::Lf => "\n",
            EolMode::Cr => "\r",
        }
    }
}

/// Detect encoding from raw bytes using BOM first, then UTF-8 validation, then chardetng.
pub fn detect_encoding(bytes: &[u8]) -> FileEncoding {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return FileEncoding::Utf8Bom;
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return FileEncoding::Utf16LeBom;
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return FileEncoding::Utf16BeBom;
    }
    if std::str::from_utf8(bytes).is_ok() {
        return FileEncoding::Utf8;
    }

    let mut detector = EncodingDetector::new();
    detector.feed(bytes, true);
    let enc = detector.guess(None, true);
    if enc == EUC_KR {
        FileEncoding::EucKr
    } else if enc == SHIFT_JIS {
        FileEncoding::ShiftJis
    } else if enc == EUC_JP {
        FileEncoding::EucJp
    } else if enc == GBK {
        FileEncoding::Gbk
    } else if enc == GB18030 {
        FileEncoding::Gb18030
    } else if enc == BIG5 {
        FileEncoding::Big5
    } else if enc == UTF_16LE {
        FileEncoding::Utf16LeBom
    } else if enc == UTF_16BE {
        FileEncoding::Utf16BeBom
    } else if enc == UTF_8 {
        FileEncoding::Utf8
    } else {
        FileEncoding::Ansi
    }
}

/// Decode raw bytes with the specified encoding, returning normalized LF string + detected EOL mode.
pub fn decode_bytes(bytes: &[u8], enc: FileEncoding) -> (String, EolMode) {
    let raw = match enc {
        FileEncoding::Utf8 => {
            let (cow, _, _) = UTF_8.decode(bytes);
            cow.into_owned()
        }
        FileEncoding::Utf8Bom => {
            let stripped = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
            let (cow, _, _) = UTF_8.decode(stripped);
            cow.into_owned()
        }
        FileEncoding::Utf16LeBom => {
            let stripped = bytes.strip_prefix(&[0xFF, 0xFE]).unwrap_or(bytes);
            let (cow, _, _) = UTF_16LE.decode(stripped);
            cow.into_owned()
        }
        FileEncoding::Utf16BeBom => {
            let stripped = bytes.strip_prefix(&[0xFE, 0xFF]).unwrap_or(bytes);
            let (cow, _, _) = UTF_16BE.decode(stripped);
            cow.into_owned()
        }
        FileEncoding::Ansi => {
            let (cow, _, _) = WINDOWS_1252.decode(bytes);
            cow.into_owned()
        }
        FileEncoding::Iso8859_1 => bytes.iter().map(|&b| b as char).collect(),
        FileEncoding::EucKr => {
            let (cow, _, _) = EUC_KR.decode(bytes);
            cow.into_owned()
        }
        FileEncoding::ShiftJis => {
            let (cow, _, _) = SHIFT_JIS.decode(bytes);
            cow.into_owned()
        }
        FileEncoding::EucJp => {
            let (cow, _, _) = EUC_JP.decode(bytes);
            cow.into_owned()
        }
        FileEncoding::Gbk => {
            let (cow, _, _) = GBK.decode(bytes);
            cow.into_owned()
        }
        FileEncoding::Gb18030 => {
            let (cow, _, _) = GB18030.decode(bytes);
            cow.into_owned()
        }
        FileEncoding::Big5 => {
            let (cow, _, _) = BIG5.decode(bytes);
            cow.into_owned()
        }
    };

    let eol = detect_eol(&raw);
    let normalized = normalize_to_lf(&raw);
    (normalized, eol)
}

pub fn detect_eol(text: &str) -> EolMode {
    if text.contains("\r\n") {
        EolMode::CrLf
    } else if text.contains('\n') {
        EolMode::Lf
    } else if text.contains('\r') {
        EolMode::Cr
    } else {
        EolMode::Lf
    }
}

pub fn normalize_to_lf(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_string();
    }
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Encode internal LF-normalized text to raw bytes with target EOL and target encoding.
pub fn encode_text(text_lf: &str, enc: FileEncoding, eol: EolMode) -> Vec<u8> {
    let with_eol = match eol {
        EolMode::Lf => text_lf.to_string(),
        EolMode::CrLf => text_lf.replace('\n', "\r\n"),
        EolMode::Cr => text_lf.replace('\n', "\r"),
    };

    match enc {
        FileEncoding::Utf8 => with_eol.into_bytes(),
        FileEncoding::Utf8Bom => {
            let mut out = vec![0xEF, 0xBB, 0xBF];
            out.extend_from_slice(with_eol.as_bytes());
            out
        }
        FileEncoding::Utf16LeBom => {
            let mut out = vec![0xFF, 0xFE];
            for u in with_eol.encode_utf16() {
                out.extend_from_slice(&u.to_le_bytes());
            }
            out
        }
        FileEncoding::Utf16BeBom => {
            let mut out = vec![0xFE, 0xFF];
            for u in with_eol.encode_utf16() {
                out.extend_from_slice(&u.to_be_bytes());
            }
            out
        }
        FileEncoding::Ansi => WINDOWS_1252.encode(&with_eol).0.into_owned(),
        FileEncoding::Iso8859_1 => with_eol
            .chars()
            .map(|c| if (c as u32) <= 0xFF { c as u8 } else { b'?' })
            .collect(),
        FileEncoding::EucKr => EUC_KR.encode(&with_eol).0.into_owned(),
        FileEncoding::ShiftJis => SHIFT_JIS.encode(&with_eol).0.into_owned(),
        FileEncoding::EucJp => EUC_JP.encode(&with_eol).0.into_owned(),
        FileEncoding::Gbk => GBK.encode(&with_eol).0.into_owned(),
        FileEncoding::Gb18030 => GB18030.encode(&with_eol).0.into_owned(),
        FileEncoding::Big5 => BIG5.encode(&with_eol).0.into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_utf8_and_bom_roundtrip() {
        let sample = "안녕하세요\nHello VeloPad\n";
        let bytes = encode_text(sample, FileEncoding::Utf8Bom, EolMode::CrLf);
        assert_eq!(detect_encoding(&bytes), FileEncoding::Utf8Bom);
        let (decoded, eol) = decode_bytes(&bytes, FileEncoding::Utf8Bom);
        assert_eq!(eol, EolMode::CrLf);
        assert_eq!(decoded, sample);
    }

    #[test]
    fn test_utf16_and_euckr_roundtrip() {
        let sample = "한글 테스트\nLine 2";
        let u16_bytes = encode_text(sample, FileEncoding::Utf16LeBom, EolMode::Lf);
        assert_eq!(detect_encoding(&u16_bytes), FileEncoding::Utf16LeBom);
        let (decoded, eol) = decode_bytes(&u16_bytes, FileEncoding::Utf16LeBom);
        assert_eq!(decoded, sample);
        assert_eq!(eol, EolMode::Lf);

        let kr_bytes = encode_text(sample, FileEncoding::EucKr, EolMode::CrLf);
        let (kr_decoded, kr_eol) = decode_bytes(&kr_bytes, FileEncoding::EucKr);
        assert_eq!(kr_decoded, sample);
        assert_eq!(kr_eol, EolMode::CrLf);
    }
}
