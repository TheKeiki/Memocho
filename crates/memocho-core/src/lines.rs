//! Very long lines, which the GPUI Kit editor handles badly (docs/FASE-0.md).

const SLOW_CHARS: usize = 20_000;
const FREEZING_CHARS: usize = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LineRisk {
    None,
    /// Typing will stutter.
    Slow,
    /// The window would stop responding.
    Freezes,
}

pub fn line_risk(text: &str) -> LineRisk {
    text.split('\n')
        // Fewer bytes than that cannot hold enough characters.
        .filter(|line| line.len() > SLOW_CHARS)
        .map(|line| match line.chars().count() {
            n if n >= FREEZING_CHARS && !line.is_ascii() => LineRisk::Freezes,
            n if n > SLOW_CHARS => LineRisk::Slow,
            _ => LineRisk::None,
        })
        .max()
        .unwrap_or(LineRisk::None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_by_longest_line() {
        assert_eq!(line_risk(""), LineRisk::None);
        assert_eq!(line_risk(&"corta\n".repeat(100_000)), LineRisk::None);
        assert_eq!(line_risk(&"日".repeat(20_000)), LineRisk::None);
        assert_eq!(line_risk(&"a".repeat(20_001)), LineRisk::Slow);
        assert_eq!(line_risk(&"a".repeat(1_000_000)), LineRisk::Slow);
        let freezing = format!("a\n{}\nb", "日".repeat(1_000_000));
        assert_eq!(line_risk(&freezing), LineRisk::Freezes);
    }
}
