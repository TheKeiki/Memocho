//! What is typed in the search fields, turned into what the editor looks for.
//!
//! The editor keeps every line break as `\n`, whatever the file uses.

use crate::LineEnding;

/// The three search modes of Notepad++.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchMode {
    /// The text as it is.
    #[default]
    Normal,
    /// With `\n`, `\t` and the other escapes of [`unescape`].
    Extended,
    /// A regular expression.
    Regex,
}

impl SearchMode {
    /// The text or pattern to look for.
    pub fn query(self, typed: &str, line_ending: LineEnding) -> String {
        match self {
            Self::Normal => typed.to_owned(),
            Self::Extended => line_breaks(unescape(typed), line_ending),
            Self::Regex => pattern(typed),
        }
    }

    /// The text to put in place of a match. With an expression it may still
    /// name groups, as `$1`.
    pub fn replacement(self, typed: &str, line_ending: LineEnding) -> String {
        let text = match self {
            Self::Normal => return typed.to_owned(),
            Self::Extended => unescape(typed),
            Self::Regex => replace_escapes(typed, simple_escape),
        };
        line_breaks(text, line_ending)
    }

    /// What to type in this mode to find `text`.
    pub fn typed(self, text: &str) -> String {
        let special: &[char] = match self {
            Self::Normal => return text.to_owned(),
            Self::Extended => &['\\'],
            Self::Regex => &[
                '\\', '.', '+', '*', '?', '(', ')', '|', '[', ']', '{', '}', '^', '$',
            ],
        };
        let mut typed = String::with_capacity(text.len());
        for character in text.chars() {
            match character {
                '\n' => typed.push_str("\\n"),
                '\r' => typed.push_str("\\r"),
                '\t' => typed.push_str("\\t"),
                _ => {
                    if special.contains(&character) {
                        typed.push('\\');
                    }
                    typed.push(character);
                }
            }
        }
        typed
    }
}

/// Reads the escapes of the extended mode of Notepad++: `\n`, `\r`, `\t`, `\0`,
/// `\\`, and characters by number as `\x41`, `\u0041`, `\d065`, `\o101` and
/// `\b01000001`. Anything else stays as it was typed.
fn unescape(typed: &str) -> String {
    replace_escapes(typed, |rest| {
        simple_escape(rest).or_else(|| {
            let (radix, digits) = match rest.chars().next()? {
                '0' => return Some(('\0', 1)),
                'b' => (2, 8),
                'o' => (8, 3),
                'd' => (10, 3),
                'x' => (16, 2),
                'u' => (16, 4),
                _ => return None,
            };
            let number = rest.get(1..=digits)?;
            if !number.chars().all(|digit| digit.is_digit(radix)) {
                return None;
            }
            let number = u32::from_str_radix(number, radix).ok()?;
            // All but `\u` stand for one byte.
            let fits = digits == 4 || number <= 0xFF;
            Some((char::from_u32(number).filter(|_| fits)?, digits + 1))
        })
    })
}

fn simple_escape(rest: &str) -> Option<(char, usize)> {
    let character = match rest.chars().next()? {
        'n' => '\n',
        'r' => '\r',
        't' => '\t',
        '\\' => '\\',
        _ => return None,
    };
    Some((character, 1))
}

/// `read` gets what follows a backslash and returns the character it stands
/// for, and how many bytes it took.
fn replace_escapes(typed: &str, read: impl Fn(&str) -> Option<(char, usize)>) -> String {
    let mut text = String::with_capacity(typed.len());
    let mut rest = typed;
    while let Some(at) = rest.find('\\') {
        text.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        if let Some((character, length)) = read(rest) {
            text.push(character);
            rest = &rest[length..];
        } else {
            text.push('\\');
        }
    }
    text + rest
}

fn line_breaks(text: String, line_ending: LineEnding) -> String {
    let text = text.replace("\r\n", "\n");
    if line_ending == LineEnding::Cr {
        text.replace('\r', "\n")
    } else {
        text
    }
}

/// `\r\n` and `\R` are just `\n` in the editor.
fn pattern(typed: &str) -> String {
    let mut pattern = String::with_capacity(typed.len());
    let mut rest = typed;
    while let Some(at) = rest.find('\\') {
        pattern.push_str(&rest[..at]);
        rest = &rest[at..];
        let line_break = [r"\r\n", r"\R"]
            .into_iter()
            .find_map(|escape| rest.strip_prefix(escape));
        if let Some(after) = line_break {
            pattern.push_str(r"\n");
            rest = after;
        } else {
            // With the character it escapes, so that `\\r` is not taken for `\r`.
            let length = 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
            pattern.push_str(&rest[..length]);
            rest = &rest[length..];
        }
    }
    pattern + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_escapes_like_notepad_plus_plus() {
        let read = |typed| SearchMode::Extended.query(typed, LineEnding::Lf);
        assert_eq!(read(r"uno\ndos\tñ"), "uno\ndos\tñ");
        assert_eq!(read(r"\x41\u263A\d065\o101\b01000001\0"), "A☺AAA\0");
        assert_eq!(read(r"C:\\nuevo"), r"C:\nuevo");
        // Not escapes, or cut short.
        for typed in [r"\q", r"\", r"\x4", r"\xñ1", r"\d999", r"\uD800", r"\x+1"] {
            assert_eq!(read(typed), typed);
        }
        assert_eq!(SearchMode::Normal.query(r"\n", LineEnding::Lf), r"\n");
    }

    #[test]
    fn line_breaks_are_those_of_the_editor() {
        let read = |typed, ending| SearchMode::Extended.query(typed, ending);
        assert_eq!(read(r"a\r\n", LineEnding::CrLf), "a\n");
        assert_eq!(read(r"a\r", LineEnding::Cr), "a\n");
        assert_eq!(read(r"a\r", LineEnding::Lf), "a\r");
        let pattern = |typed| SearchMode::Regex.query(typed, LineEnding::CrLf);
        assert_eq!(pattern(r"a\r\n\d+\R"), r"a\n\d+\n");
        assert_eq!(pattern(r"\\r\ñ\"), r"\\r\ñ\");
    }

    #[test]
    fn reads_replacements() {
        let read = |mode: SearchMode, typed| mode.replacement(typed, LineEnding::Lf);
        assert_eq!(read(SearchMode::Normal, r"\n"), r"\n");
        assert_eq!(read(SearchMode::Extended, r"\r\n\x41"), "\nA");
        assert_eq!(read(SearchMode::Regex, r"$1\n\x41\\n"), "$1\n\\x41\\n");
    }

    #[test]
    fn what_is_selected_can_be_typed() {
        let text = "a.b\\n\t(ñ)\n";
        let extended = SearchMode::Extended;
        assert_eq!(extended.typed(text), r"a.b\\n\t(ñ)\n");
        assert_eq!(extended.query(&extended.typed(text), LineEnding::Lf), text);
        assert_eq!(SearchMode::Regex.typed(text), r"a\.b\\n\t\(ñ\)\n");
    }
}
