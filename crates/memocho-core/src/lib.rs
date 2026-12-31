//! Memocho's documents, without any user interface.

mod file;
mod lines;
mod text;

pub use file::{LoadError, SaveError, load, resolve, save};
pub use lines::{LineRisk, line_risk};
pub use text::{Format, LineEnding, NotUtf8, decode, encode};
