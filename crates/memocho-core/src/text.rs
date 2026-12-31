//! Between the bytes on disk and the text in the editor, which always uses LF.

use std::borrow::Cow;

const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineEnding {
    #[default]
    Lf,
    CrLf,
    Cr,
}

/// What has to be put back when saving.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Format {
    pub bom: bool,
    pub line_ending: LineEnding,
}

#[derive(Debug, PartialEq, Eq)]
pub struct NotUtf8;

/// Notepads treats any lone CR as a sign of a CR file. Here CR only counts when
/// there is no LF at all: otherwise saving a log with a stray CR would turn
/// every one of its line breaks into CR.
fn detect(text: &str) -> LineEnding {
    if text.contains("\r\n") {
        LineEnding::CrLf
    } else if text.contains('\r') && !text.contains('\n') {
        LineEnding::Cr
    } else {
        LineEnding::Lf
    }
}

pub fn decode(bytes: Vec<u8>) -> Result<(String, Format), NotUtf8> {
    let bom = bytes.starts_with(UTF8_BOM);
    let mut text = String::from_utf8(bytes).map_err(|_| NotUtf8)?;
    if bom {
        text.drain(..UTF8_BOM.len());
    }
    let line_ending = detect(&text);
    let text = match line_ending {
        LineEnding::Lf => text,
        LineEnding::CrLf => text.replace("\r\n", "\n"),
        LineEnding::Cr => text.replace('\r', "\n"),
    };
    Ok((text, Format { bom, line_ending }))
}

pub fn encode(text: &str, format: Format) -> Vec<u8> {
    // Pasted text can bring its own CRLF.
    let text = if text.contains("\r\n") {
        Cow::Owned(text.replace("\r\n", "\n"))
    } else {
        Cow::Borrowed(text)
    };
    let text = match format.line_ending {
        LineEnding::Lf => text,
        LineEnding::CrLf => Cow::Owned(text.replace('\n', "\r\n")),
        LineEnding::Cr => Cow::Owned(text.replace('\n', "\r")),
    };
    let mut bytes = Vec::with_capacity(text.len() + UTF8_BOM.len());
    if format.bom {
        bytes.extend_from_slice(UTF8_BOM);
    }
    bytes.extend_from_slice(text.as_bytes());
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniform_files_round_trip_byte_for_byte() {
        for original in [
            "",
            "sin salto",
            "uno\ndos\n",
            "uno\r\ndos\r\n",
            "uno\rdos\r",
            "\u{FEFF}con BOM\r\nñ 日本語\r\n",
            "\u{FEFF}",
            "log\n10%\r20%\r100%\nfin\n",
            "nulo\0dentro\n",
        ] {
            let bytes = original.as_bytes().to_vec();
            let (text, format) = decode(bytes.clone()).unwrap();
            assert!(!text.contains("\r\n"));
            assert_eq!(encode(&text, format), bytes, "{original:?}");
        }
    }

    #[test]
    fn detects_line_endings() {
        assert_eq!(detect("a\nb"), LineEnding::Lf);
        assert_eq!(detect("a\r\nb\nc"), LineEnding::CrLf);
        assert_eq!(detect("a\rb"), LineEnding::Cr);
        assert_eq!(detect("a\rb\nc"), LineEnding::Lf);
        assert_eq!(detect(""), LineEnding::Lf);
    }

    #[test]
    fn pasted_crlf_takes_the_files_line_ending() {
        let format = |line_ending| Format {
            bom: false,
            line_ending,
        };
        assert_eq!(encode("a\r\nb\n", format(LineEnding::Lf)), b"a\nb\n");
        assert_eq!(encode("a\r\nb\n", format(LineEnding::CrLf)), b"a\r\nb\r\n");
        assert_eq!(encode("a\r\nb\n", format(LineEnding::Cr)), b"a\rb\r");
    }

    #[test]
    fn rejects_other_encodings() {
        assert_eq!(decode(b"a\xF1o".to_vec()), Err(NotUtf8));
        assert_eq!(decode(b"\xFF\xFEa\0".to_vec()), Err(NotUtf8));
    }
}
