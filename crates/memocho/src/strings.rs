//! User-facing text, in Spanish and English.

pub struct Strings {
    pub untitled: &'static str,
    pub scale: &'static str,
    pub window: &'static str,
    pub pixel_pattern: &'static str,
    pub sample: &'static str,
}

const ES: Strings = Strings {
    untitled: "Sin título.txt",
    scale: "Escala",
    window: "Ventana",
    pixel_pattern: "Patrón de 1 px",
    sample: "Memocho · prueba de nitidez\n\nEl pingüino Wenceslao hizo kilómetros bajo exhaustiva lluvia y frío, añoraba a su querido cachorro.\nIl1| O0o rn m cl d {}[]() <= => != -> 0123456789\n\nメモ帳で日本語を書く。漢字、ひらがな、カタカナ、ＡＢＣ。\n「東京」と「京都」、がぎぐげご ぱぴぷぺぽ\n\nPrueba el IME en la línea siguiente:\n\n",
};

const EN: Strings = Strings {
    untitled: "Untitled.txt",
    scale: "Scale",
    window: "Window",
    pixel_pattern: "1 px pattern",
    sample: "Memocho · sharpness test\n\nThe quick brown fox jumps over the lazy dog.\nIl1| O0o rn m cl d {}[]() <= => != -> 0123456789\n\nメモ帳で日本語を書く。漢字、ひらがな、カタカナ、ＡＢＣ。\n「東京」と「京都」、がぎぐげご ぱぴぷぺぽ\n\nTry the IME on the next line:\n\n",
};

/// Picks the language from the usual POSIX locale variables; English otherwise.
pub fn strings() -> &'static Strings {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.is_empty())
        .unwrap_or_default();
    for_locale(&locale)
}

fn for_locale(locale: &str) -> &'static Strings {
    if locale.starts_with("es") { &ES } else { &EN }
}

#[cfg(test)]
mod tests {
    use super::for_locale;

    #[test]
    fn picks_language_from_locale() {
        assert_eq!(for_locale("es_MX.UTF-8").untitled, "Sin título.txt");
        assert_eq!(for_locale("en_US.UTF-8").untitled, "Untitled.txt");
        assert_eq!(for_locale("").untitled, "Untitled.txt");
    }
}
