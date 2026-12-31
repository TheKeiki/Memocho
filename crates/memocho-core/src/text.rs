//! Between the bytes on disk and the text in the editor, which always uses LF.

use std::borrow::Cow;
use std::collections::HashSet;

use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use encoding_rs::{Encoding, ISO_2022_JP, UTF_8, UTF_16BE, UTF_16LE};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineEnding {
    #[default]
    Lf,
    CrLf,
    Cr,
}

/// What has to be put back when saving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub encoding: &'static Encoding,
    /// Only for the Unicode encodings.
    pub bom: bool,
    pub line_ending: LineEnding,
}

impl Default for Format {
    fn default() -> Self {
        Self {
            encoding: UTF_8,
            bom: false,
            line_ending: LineEnding::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// It looks like something other than text.
    Binary,
    /// Some bytes mean nothing in the encoding that was asked for.
    Malformed,
}

/// The first character that the encoding does not have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unencodable(pub char);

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

/// Reads the bytes in `encoding`, or in the one they seem to be in.
///
/// It never replaces bytes it does not understand: saving would lose them.
pub fn decode(
    bytes: &[u8],
    encoding: Option<&'static Encoding>,
) -> Result<(String, Format), DecodeError> {
    let marked = Encoding::for_bom(bytes);
    let encoding = match (encoding, marked) {
        (Some(encoding), _) => encoding,
        (None, Some((encoding, _))) => encoding,
        (None, None) => guess(bytes)?,
    };
    let bom = marked.filter(|(marked, _)| *marked == encoding);
    let text = &bytes[bom.map_or(0, |(_, len)| len)..];
    let text = encoding
        .decode_without_bom_handling_and_without_replacement(text)
        .ok_or(DecodeError::Malformed)?;
    let line_ending = detect(&text);
    let text = match line_ending {
        LineEnding::Lf => text.into_owned(),
        LineEnding::CrLf => text.replace("\r\n", "\n"),
        LineEnding::Cr => text.replace('\r', "\n"),
    };
    let format = Format {
        encoding,
        bom: bom.is_some(),
        line_ending,
    };
    Ok((text, format))
}

fn guess(bytes: &[u8]) -> Result<&'static Encoding, DecodeError> {
    // Before UTF-8: plain English in UTF-16 is also valid UTF-8, full of NULs.
    if let Some(encoding) = guess_utf16(bytes) {
        return Ok(encoding);
    }
    let utf8 = std::str::from_utf8(bytes).is_ok();
    // ISO-2022-JP only uses ASCII bytes, with escapes between alphabets.
    let escapes = bytes.windows(2).any(|pair| pair == b"\x1B$");
    if utf8 && !escapes {
        return Ok(UTF_8);
    }
    if !utf8 && bytes.contains(&0) {
        return Err(DecodeError::Binary);
    }
    let mut detector = EncodingDetector::new(Iso2022JpDetection::Allow);
    detector.feed(bytes, true);
    let encoding = detector.guess(None, Utf8Detection::Deny);
    if utf8 && encoding != ISO_2022_JP {
        return Ok(UTF_8);
    }
    Ok(encoding)
}

/// Western text in UTF-16 has a NUL in one half of nearly every pair of bytes.
fn guess_utf16(bytes: &[u8]) -> Option<&'static Encoding> {
    if bytes.is_empty() || !bytes.len().is_multiple_of(2) {
        return None;
    }
    let (pairs, _) = bytes.as_chunks::<2>();
    let first = pairs.iter().filter(|pair| pair[0] == 0).count();
    let second = pairs.iter().filter(|pair| pair[1] == 0).count();
    let half = pairs.len() / 2;
    let encoding = if second > half && first * 10 < second {
        UTF_16LE
    } else if first > half && second * 10 < first {
        UTF_16BE
    } else {
        return None;
    };
    encoding
        .decode_without_bom_handling_and_without_replacement(bytes)
        .map(|_| encoding)
}

pub fn encode(text: &str, format: Format) -> Result<Vec<u8>, Unencodable> {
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
    let bom = if format.bom { "\u{FEFF}" } else { "" };
    let units = || bom.encode_utf16().chain(text.encode_utf16());
    // encoding_rs only decodes UTF-16.
    Ok(if format.encoding == UTF_8 {
        [bom.as_bytes(), text.as_bytes()].concat()
    } else if format.encoding == UTF_16LE {
        units().flat_map(u16::to_le_bytes).collect()
    } else if format.encoding == UTF_16BE {
        units().flat_map(u16::to_be_bytes).collect()
    } else {
        encode_legacy(&text, format.encoding)?
    })
}

fn encode_legacy(text: &str, encoding: &'static Encoding) -> Result<Vec<u8>, Unencodable> {
    // Some encoders quietly pick a lookalike (`¥` becomes `\` in Shift_JIS), so
    // what counts is whether the same text comes back.
    let convert = |text: &str| {
        let (bytes, _, replaced) = encoding.encode(text);
        let back = encoding.decode_without_bom_handling_and_without_replacement(&bytes);
        (!replaced && back.is_some_and(|back| back == text)).then(|| bytes.into_owned())
    };
    if let Some(bytes) = convert(text) {
        return Ok(bytes);
    }
    let mut seen = HashSet::new();
    let culprit = text
        .chars()
        .filter(|c| seen.insert(*c))
        .find(|c| convert(c.encode_utf8(&mut [0; 4])).is_none());
    Err(Unencodable(culprit.unwrap_or(char::REPLACEMENT_CHARACTER)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use encoding_rs::{BIG5, EUC_JP, EUC_KR, GB18030, SHIFT_JIS, WINDOWS_1251, WINDOWS_1252};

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
            "\u{1B}[31mrojo\u{1B}[0m\n",
        ] {
            let bytes = original.as_bytes();
            let (text, format) = decode(bytes, None).unwrap();
            assert_eq!(format.encoding, UTF_8);
            assert!(!text.contains("\r\n"));
            assert_eq!(encode(&text, format).unwrap(), bytes, "{original:?}");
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
        let encode = |text, line_ending| {
            let format = Format {
                line_ending,
                ..Format::default()
            };
            encode(text, format).unwrap()
        };
        assert_eq!(encode("a\r\nb\n", LineEnding::Lf), b"a\nb\n");
        assert_eq!(encode("a\r\nb\n", LineEnding::CrLf), b"a\r\nb\r\n");
        assert_eq!(encode("a\r\nb\n", LineEnding::Cr), b"a\rb\r");
    }

    #[test]
    fn detects_encodings_and_puts_them_back() {
        let japanese = "これは日本語のテキストです。メモ帳で開きます。\n";
        for (encoding, text) in [
            (SHIFT_JIS, japanese),
            (EUC_JP, japanese),
            (ISO_2022_JP, japanese),
            (
                WINDOWS_1252,
                "El ñandú comió plátanos. ¿Cuántos? Más de 10 €.\n",
            ),
            (WINDOWS_1251, "Это обычный русский текст для проверки.\n"),
            (
                EUC_KR,
                "이것은 한국어 텍스트 파일입니다. 메모장으로 엽니다.\n",
            ),
            (GB18030, "这是一个简体中文的文本文件，用记事本打开。\n"),
            (BIG5, "這是一個繁體中文的文字檔案，用記事本開啟。\n"),
        ] {
            let format = Format {
                encoding,
                bom: false,
                line_ending: LineEnding::CrLf,
            };
            let bytes = encode(text, format).unwrap();
            let (read, found) = decode(&bytes, None).unwrap();
            assert_eq!(read, text, "{}", encoding.name());
            assert_eq!(encode(&read, found).unwrap(), bytes, "{}", encoding.name());
        }
    }

    #[test]
    fn utf16_with_and_without_bom() {
        for (encoding, bom) in [
            (UTF_16LE, true),
            (UTF_16BE, true),
            (UTF_16LE, false),
            (UTF_16BE, false),
        ] {
            let format = Format {
                encoding,
                bom,
                line_ending: LineEnding::CrLf,
            };
            let text = "Hola, ñandú 😀\nadiós\n";
            let bytes = encode(text, format).unwrap();
            assert_eq!(decode(&bytes, None), Ok((text.into(), format)));
        }
        let little = Format {
            encoding: UTF_16LE,
            bom: true,
            line_ending: LineEnding::Lf,
        };
        assert_eq!(encode("日", little).unwrap(), b"\xFF\xFE\xE5\x65");
    }

    #[test]
    fn never_replaces_characters() {
        let format = |encoding| Format {
            encoding,
            ..Format::default()
        };
        let error = |text, encoding| encode(text, format(encoding)).unwrap_err().0;
        assert_eq!(error("año 日本", WINDOWS_1252), '日');
        assert_eq!(error("100 ¥", SHIFT_JIS), '¥');
        assert_eq!(error("😀", ISO_2022_JP), '😀');
        assert!(encode("año €", format(WINDOWS_1252)).is_ok());
    }

    #[test]
    fn never_replaces_bytes() {
        assert_eq!(decode(b"a\xF1o", Some(UTF_8)), Err(DecodeError::Malformed));
        assert_eq!(decode(b"\xFF\xFEabc", None), Err(DecodeError::Malformed));
        let png = b"\x89PNG\r\n\x1A\n\0\0\0\rIHDR\0\0";
        assert_eq!(decode(png, None), Err(DecodeError::Binary));
        // Every single byte survives as windows-1252.
        let all: Vec<u8> = (1..=255).filter(|b| !b"\r\n".contains(b)).collect();
        let (text, format) = decode(&all, Some(WINDOWS_1252)).unwrap();
        assert_eq!(encode(&text, format).unwrap(), all);
    }

    #[test]
    fn short_spanish_text_is_western() {
        for text in ["año", "¿Qué?", "señor", "Canción"] {
            let (bytes, ..) = WINDOWS_1252.encode(text);
            let (read, _) = decode(&bytes, None).unwrap();
            assert_eq!(read, text);
        }
    }
}
