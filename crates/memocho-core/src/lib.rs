//! Memocho's documents, without any user interface.

mod edit;
mod file;
mod lines;
mod recent;
mod search;
mod session;
mod settings;
mod text;

pub use edit::{Edit, duplicate, join, move_words};
pub use encoding_rs as encoding;
pub use file::{LoadError, Loaded, OnDisk, SaveError, Stamp, check, load, rename, resolve, save};
pub use lines::{LineRisk, line_risk};
pub use recent::Recent;
pub use search::SearchMode;
pub use session::{Recovered, Restored, Session, Tab, Text};
pub use settings::{
    Accent, Indent, Language, NewEncoding, SearchEngine, Settings, Theme, is_search_template,
};
pub use text::{DecodeError, Format, LineEnding, Unencodable, decode, encode};
