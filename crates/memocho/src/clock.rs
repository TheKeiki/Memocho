//! The date and time as the user's region writes them.

use std::fmt::Display;

use chrono::format::{Fixed, Item, Numeric, StrftimeItems};
use chrono::{DateTime, Local, Locale, TimeZone};

pub fn now() -> String {
    write(Local::now(), region())
}

/// The formats of Linux set the date apart from the language; macOS has one
/// setting for both and gives it as `es-MX`.
fn region() -> Locale {
    ["LC_ALL", "LC_TIME", "LANG"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.is_empty())
        .or_else(sys_locale::get_locale)
        .and_then(|name| parse(&name))
        .unwrap_or(Locale::en_US)
}

fn parse(name: &str) -> Option<Locale> {
    let name = name.split(['.', '@']).next()?.replace('-', "_");
    // The script, as in `zh_Hans_CN`, is not part of these names.
    let parts: Vec<_> = name.split('_').filter(|part| part.len() != 4).collect();
    Locale::try_from(parts.join("_").as_str()).ok()
}

fn write<Tz: TimeZone<Offset: Display>>(time: DateTime<Tz>, locale: Locale) -> String {
    let items = StrftimeItems::new_with_locale("%x %X", locale)
        // The time zone and two digits for the year help nobody in a note.
        .filter(|item| !matches!(item, Item::Fixed(Fixed::TimezoneName)))
        .map(|item| match item {
            Item::Numeric(Numeric::YearMod100, pad) => Item::Numeric(Numeric::Year, pad),
            item => item,
        });
    let text = time.format_localized_with_items(items, locale).to_string();
    text.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    #[test]
    fn follows_the_region() {
        let time = Utc.with_ymd_and_hms(2026, 12, 30, 22, 5, 9).unwrap();
        let write = |name| write(time, parse(name).unwrap());
        assert_eq!(write("es_MX.UTF-8"), "30/12/2026 22:05:09");
        assert_eq!(write("es-MX"), "30/12/2026 22:05:09");
        assert_eq!(write("en_US.UTF-8"), "12/30/2026 10:05:09 PM");
        assert_eq!(write("ja-JP"), "2026年12月30日 22時05分09秒");
        assert!(parse("zh-Hans-CN").is_some());
        assert!(parse("C").is_none());
    }
}
