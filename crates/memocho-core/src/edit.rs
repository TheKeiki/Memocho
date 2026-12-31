//! Changes to whole lines and words, worked out on a piece of the text.

use std::ops::Range;

/// Replace `range` with `text` and then select `selection`.
#[derive(Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub text: String,
    pub selection: Range<usize>,
}

/// Repeats the selection after itself or, without one, the line below.
///
/// Like the other functions here, `lines` are the whole lines that `selection`
/// touches, without the last line break.
pub fn duplicate(lines: &str, selection: Range<usize>) -> Edit {
    if selection.is_empty() {
        let cursor = lines.len() + 1 + selection.start;
        return Edit {
            range: lines.len()..lines.len(),
            text: format!("\n{lines}"),
            selection: cursor..cursor,
        };
    }
    let text = lines[selection.clone()].to_owned();
    Edit {
        range: selection.end..selection.end,
        selection: selection.end..selection.end + text.len(),
        text,
    }
}

/// Puts the lines in one, with spaces between them.
pub fn join(lines: &str, selection: Range<usize>) -> Option<Edit> {
    // A selection of whole lines ends at the start of the next one.
    let end = if !selection.is_empty() && lines[..selection.end].ends_with('\n') {
        selection.end - 1
    } else {
        lines.len()
    };
    let text = lines[..end].replace('\n', " ");
    (text != lines[..end]).then(|| Edit {
        range: 0..end,
        text,
        selection: selection.start..selection.end.min(end),
    })
}

/// Swaps the selected words, or the one at the cursor, with the next word of
/// the same lines, or the previous one.
pub fn move_words(lines: &str, selection: Range<usize>, right: bool) -> Option<Edit> {
    let is_word = |c: char| c.is_alphanumeric();
    let word_start = |at: usize| lines[..at].trim_end_matches(is_word).len();
    let word_end = |at: usize| lines.len() - lines[at..].trim_start_matches(is_word).len();

    // Only a selection that cuts a word takes in the rest of it.
    let cuts = |rest: Option<char>| selection.is_empty() || rest.is_some_and(is_word);
    let mut start = selection.start;
    if cuts(lines[start..].chars().next()) {
        start = word_start(start);
    }
    let mut end = selection.end;
    if cuts(lines[..end].chars().next_back()) {
        end = word_end(end);
    }
    // Without the punctuation and spaces that were selected around the words.
    let moved = &lines[start..end];
    let start = start + (moved.len() - moved.trim_start_matches(|c| !is_word(c)).len());
    let end = start + lines[start..end].trim_end_matches(|c| !is_word(c)).len();
    if start >= end {
        return None;
    }
    let moved = &lines[start..end];

    let (range, text, new_start) = if right {
        let other = lines.len() - lines[end..].trim_start_matches(|c| !is_word(c)).len();
        let other_end = word_end(other);
        if other == other_end {
            return None;
        }
        let (gap, other) = (&lines[end..other], &lines[other..other_end]);
        let new_start = start + other.len() + gap.len();
        (start..other_end, format!("{other}{gap}{moved}"), new_start)
    } else {
        let other_end = lines[..start].trim_end_matches(|c| !is_word(c)).len();
        let other = word_start(other_end);
        if other == other_end {
            return None;
        }
        let (word, gap) = (&lines[other..other_end], &lines[other_end..start]);
        (other..end, format!("{moved}{gap}{word}"), other)
    };
    // The selection goes along with the words.
    let place = |at: usize| new_start + at.clamp(start, end) - start;
    Some(Edit {
        range,
        text,
        selection: place(selection.start)..place(selection.end),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Selection marked with `[` and `]`, or a cursor with `|`.
    fn parse(marked: &str) -> (String, Range<usize>) {
        let text = marked.replace(['[', ']', '|'], "");
        if let Some(cursor) = marked.find('|') {
            return (text, cursor..cursor);
        }
        let start = marked.find('[').unwrap();
        (text, start..marked.find(']').unwrap() - 1)
    }

    fn apply(text: &str, edit: Edit) -> String {
        let mut text = text.to_owned();
        text.replace_range(edit.range, &edit.text);
        let Range { start, end } = edit.selection;
        if start == end {
            text.insert(start, '|');
        } else {
            text.insert(end, ']');
            text.insert(start, '[');
        }
        text
    }

    #[test]
    fn duplicates_lines_and_selections() {
        let run = |marked| {
            let (text, selection) = parse(marked);
            apply(&text, duplicate(&text, selection))
        };
        assert_eq!(run("añ|o"), "año\nañ|o");
        assert_eq!(run("|"), "\n|");
        assert_eq!(run("a[bc]d"), "abc[bc]d");
        assert_eq!(run("[uno\n]dos"), "uno\n[uno\n]dos");
    }

    #[test]
    fn joins_lines() {
        let run = |marked| {
            let (text, selection) = parse(marked);
            join(&text, selection).map(|edit| apply(&text, edit))
        };
        assert_eq!(run("a[aa\nbbb\nc]cc").unwrap(), "a[aa bbb c]cc");
        assert_eq!(run("[aaa\nbbb\n]ccc").unwrap(), "[aaa bbb]\nccc");
        assert_eq!(run("aa|a"), None);
        assert_eq!(run("[aaa\n]bbb"), None);
    }

    #[test]
    fn moves_words() {
        let run = |marked, right| {
            let (text, selection) = parse(marked);
            move_words(&text, selection, right).map(|edit| apply(&text, edit))
        };
        assert_eq!(run("uno, d|os tres", false).unwrap(), "d|os, uno tres");
        assert_eq!(run("uno, d|os tres", true).unwrap(), "uno, tres d|os");
        assert_eq!(run("añ|o 日本", true).unwrap(), "日本 añ|o");
        assert_eq!(run("a [bb cc] d", true).unwrap(), "a d [bb cc]");
        assert_eq!(run("a[ bb ]c", true).unwrap(), "a c [bb]");
        for (marked, right) in [("un|o dos", false), ("uno do|s", true), ("|", true)] {
            assert_eq!(run(marked, right), None, "{marked:?}");
        }
        assert_eq!(run("uno  |  dos", true), None);
    }
}
