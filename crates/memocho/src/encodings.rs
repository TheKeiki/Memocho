//! The encodings on offer and what they are called.

use memocho_core::Format;
use memocho_core::encoding::*;

use crate::strings::{fill_in, strings};

/// By writing system; `Strings::encoding_groups` names them in this order.
pub const GROUPS: [&[&Encoding]; 14] = [
    &[
        WINDOWS_1252,
        ISO_8859_15,
        ISO_8859_14,
        ISO_8859_3,
        MACINTOSH,
    ],
    &[SHIFT_JIS, EUC_JP, ISO_2022_JP],
    &[GBK, GB18030],
    &[BIG5],
    &[EUC_KR],
    &[
        WINDOWS_1251,
        KOI8_R,
        KOI8_U,
        ISO_8859_5,
        IBM866,
        X_MAC_CYRILLIC,
    ],
    &[WINDOWS_1250, ISO_8859_2, ISO_8859_16],
    &[WINDOWS_1257, ISO_8859_4, ISO_8859_10, ISO_8859_13],
    &[WINDOWS_1253, ISO_8859_7],
    &[WINDOWS_1254],
    &[WINDOWS_1255, ISO_8859_8, ISO_8859_8_I],
    &[WINDOWS_1256, ISO_8859_6],
    &[WINDOWS_874],
    &[WINDOWS_1258],
];

pub fn name(encoding: &'static Encoding, bom: bool) -> String {
    let name = if encoding == UTF_16LE {
        "UTF-16 LE"
    } else if encoding == UTF_16BE {
        "UTF-16 BE"
    } else {
        encoding.name()
    };
    if bom {
        fill_in(strings().with_bom, name)
    } else {
        name.to_owned()
    }
}

pub fn name_of(format: Format) -> String {
    name(format.encoding, format.bom)
}
