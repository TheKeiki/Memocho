//! Memocho's documents, without any user interface.

mod edit;
mod file;
mod lines;
mod session;
mod text;

pub use edit::{Edit, duplicate, join, move_words};
pub use encoding_rs as encoding;
pub use file::{LoadError, Loaded, OnDisk, SaveError, Stamp, check, load, resolve, save};
pub use lines::{LineRisk, line_risk};
pub use session::{Recovered, Restored, Session, Tab, Text};
pub use text::{DecodeError, Format, LineEnding, Unencodable, decode, encode};
