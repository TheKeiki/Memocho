//! The user's settings, kept as JSON that can also be edited by hand.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE};
use serde::{Deserialize, Serialize};

use crate::file::{SaveError, save};
use crate::text::{Format, LineEnding};

/// What is missing from the file has its default value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub accent: Accent,
    /// From 0 to 1. `None` is the platform's own.
    pub opacity: Option<f32>,
    pub language: Language,
    /// `None` is the platform's monospaced one.
    pub font: Option<String>,
    pub font_size: f32,
    pub word_wrap: bool,
    pub line_numbers: bool,
    pub highlight_line: bool,
    pub indent: Indent,
    pub line_ending: LineEnding,
    pub encoding: NewEncoding,
    pub recovery: bool,
    pub status_bar: bool,
    /// Files opened from outside go to a window of their own.
    pub new_window: bool,
    pub search_engine: SearchEngine,
    /// With `%s` where the words go.
    pub search_url: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            accent: Accent::System,
            opacity: None,
            language: Language::System,
            font: None,
            font_size: 14.,
            word_wrap: false,
            line_numbers: false,
            highlight_line: false,
            indent: Indent::Tab,
            line_ending: LineEnding::default(),
            encoding: NewEncoding::Utf8,
            recovery: true,
            status_bar: true,
            new_window: false,
            search_engine: SearchEngine::DuckDuckGo,
            search_url: String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Theme {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Accent {
    System,
    /// 0xRRGGBB.
    Color(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Language {
    System,
    Spanish,
    English,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Indent {
    Tab,
    Spaces(u8),
}

/// The encodings that can write any text, for new documents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NewEncoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SearchEngine {
    DuckDuckGo,
    Google,
    Bing,
    Custom,
}

impl NewEncoding {
    pub const ALL: [Self; 4] = [Self::Utf8, Self::Utf8Bom, Self::Utf16Le, Self::Utf16Be];

    /// The encoding, and whether it has a BOM.
    pub fn parts(self) -> (&'static Encoding, bool) {
        match self {
            Self::Utf8 => (UTF_8, false),
            Self::Utf8Bom => (UTF_8, true),
            Self::Utf16Le => (UTF_16LE, true),
            Self::Utf16Be => (UTF_16BE, true),
        }
    }
}

impl Settings {
    /// For new documents.
    pub fn format(&self) -> Format {
        let (encoding, bom) = self.encoding.parts();
        Format {
            encoding,
            bom,
            line_ending: self.line_ending,
        }
    }

    /// The address to search the web at, with `%s` where the words go.
    pub fn search_template(&self) -> &str {
        const DUCKDUCKGO: &str = "https://duckduckgo.com/?q=%s";
        match self.search_engine {
            SearchEngine::DuckDuckGo => DUCKDUCKGO,
            SearchEngine::Google => "https://www.google.com/search?q=%s",
            SearchEngine::Bing => "https://www.bing.com/search?q=%s",
            SearchEngine::Custom if is_search_template(&self.search_url) => &self.search_url,
            SearchEngine::Custom => DUCKDUCKGO,
        }
    }

    /// Whoever edits the file by hand may write anything.
    fn within_limits(mut self) -> Self {
        let limit = |value: f32, low, high, default| {
            if value.is_finite() {
                value.clamp(low, high)
            } else {
                default
            }
        };
        self.font_size = limit(self.font_size, 6., 72., 14.);
        self.opacity = self.opacity.map(|opacity| limit(opacity, 0.3, 1., 1.));
        if let Indent::Spaces(count) = &mut self.indent {
            *count = (*count).clamp(1, 16);
        }
        if let Accent::Color(color) = &mut self.accent {
            *color &= 0xFF_FFFF;
        }
        self
    }

    /// Without a file these are the default ones. A file that makes no sense is
    /// put aside, and the path it has now comes back too.
    pub fn load(path: &Path) -> io::Result<(Self, Option<PathBuf>)> {
        let contents = match fs::read(path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Default::default()),
            Err(error) => return Err(error),
        };
        if let Ok(settings) = serde_json::from_slice::<Self>(&contents) {
            return Ok((settings.within_limits(), None));
        }
        let aside = (1..)
            .map(|n| path.with_file_name(format!("settings-damaged-{n}.json")))
            .find(|aside| !aside.exists())
            .unwrap_or_default();
        fs::rename(path, &aside)?;
        Ok((Self::default(), Some(aside)))
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let text = serde_json::to_string_pretty(self)? + "\n";
        match save(path, &text, Format::default()) {
            Ok(_) => Ok(()),
            Err(SaveError::Io { source, .. }) => Err(source),
            Err(SaveError::Unencodable(_)) => unreachable!("UTF-8 has every character"),
        }
    }
}

pub fn is_search_template(address: &str) -> bool {
    let address = address.trim();
    let site = address
        .strip_prefix("https://")
        .or_else(|| address.strip_prefix("http://"));
    site.is_some_and(|site| site.contains("%s") && !site.starts_with(['%', '/']))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comes_back_the_same() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a/settings.json");
        assert_eq!(Settings::load(&path).unwrap(), (Settings::default(), None));
        let settings = Settings {
            accent: Accent::Color(0x22B8CF),
            indent: Indent::Spaces(2),
            opacity: Some(0.5),
            font: Some("Ñandú Mono".into()),
            encoding: NewEncoding::Utf16Le,
            line_ending: LineEnding::CrLf,
            ..Settings::default()
        };
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), (settings, None));
    }

    #[test]
    fn a_partial_file_keeps_what_it_has() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("settings.json");
        fs::write(&path, r#"{"theme": "dark", "font_size": 900, "later": 1}"#).unwrap();
        let (settings, damaged) = Settings::load(&path).unwrap();
        assert_eq!((settings.theme, settings.font_size), (Theme::Dark, 72.));
        assert!(settings.recovery && damaged.is_none());
    }

    #[test]
    fn a_damaged_file_is_put_aside() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("settings.json");
        for n in 1..3 {
            fs::write(&path, "{ no").unwrap();
            let (settings, damaged) = Settings::load(&path).unwrap();
            let aside = folder.path().join(format!("settings-damaged-{n}.json"));
            assert_eq!(
                (settings, damaged),
                (Settings::default(), Some(aside.clone()))
            );
            assert_eq!(fs::read(aside).unwrap(), b"{ no");
        }
    }

    #[test]
    fn only_web_addresses_with_a_place_for_the_words() {
        assert!(is_search_template("https://a.mx/?q=%s"));
        for bad in [
            "",
            "https://a.mx/",
            "file:///%s",
            "%s",
            "https://%s",
            "a.mx/%s",
        ] {
            assert!(!is_search_template(bad), "{bad}");
        }
        let settings = Settings {
            search_engine: SearchEngine::Custom,
            ..Settings::default()
        };
        assert!(settings.search_template().starts_with("https://duck"));
    }
}
