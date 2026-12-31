//! What was open and not saved yet, to bring it back after closing or a crash.
//!
//! A folder holds the texts, one file each and never rewritten, and an index
//! that names them. Replacing the index is what makes a new session current, so
//! a crash at any point leaves the previous one whole.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs::{self, DirBuilder, File, Permissions};
use std::io::{self, Write as _};
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use encoding_rs::Encoding;
use serde::{Deserialize, Serialize};

use crate::file::Stamp;
use crate::lines::{LineRisk, line_risk};
use crate::text::{Format, LineEnding};

const VERSION: u32 = 1;
const INDEX: &str = "session.json";
const TEXT_PREFIX: &str = "text-";

/// Everything about a tab except its texts, which are `T`.
#[derive(Clone, Debug, PartialEq)]
pub struct Tab<T> {
    pub path: Option<PathBuf>,
    pub format: Format,
    pub saved_format: Format,
    pub stamp: Option<Stamp>,
    pub selection: (usize, usize),
    pub scroll: (f32, f64),
    pub wrap: bool,
    pub zoom: u32,
    /// What is on disk and what the editor has. Only for unsaved changes.
    pub texts: Option<(T, T)>,
}

impl<T> Tab<T> {
    pub fn map_texts<U>(self, change: impl Fn(T) -> U) -> Tab<U> {
        Tab {
            path: self.path,
            format: self.format,
            saved_format: self.saved_format,
            stamp: self.stamp,
            selection: self.selection,
            scroll: self.scroll,
            wrap: self.wrap,
            zoom: self.zoom,
            texts: self.texts.map(|(a, b)| (change(a), change(b))),
        }
    }
}

/// A text to store. Equal keys promise equal texts, so each is written once.
pub struct Text<'a> {
    pub key: u64,
    pub read: Box<dyn Fn() -> String + Send + 'a>,
}

#[derive(Debug, PartialEq)]
pub struct Restored {
    pub tabs: Vec<Tab<String>>,
    pub active: usize,
}

#[derive(Debug, Default, PartialEq)]
pub struct Recovered {
    pub session: Option<Restored>,
    /// Where the previous session was put aside, if any of it was damaged.
    pub damaged: Option<PathBuf>,
}

#[derive(Serialize, Deserialize)]
struct Index {
    version: u32,
    active: usize,
    tabs: Vec<StoredTab>,
}

#[derive(Serialize, Deserialize)]
struct StoredTab {
    /// As bytes when it is not UTF-8.
    path: Option<StoredPath>,
    format: StoredFormat,
    saved_format: StoredFormat,
    stamp: Option<Stamp>,
    selection: (usize, usize),
    scroll: (f32, f64),
    wrap: bool,
    zoom: u32,
    texts: Option<(String, String)>,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum StoredPath {
    Text(String),
    Bytes(Vec<u8>),
}

#[derive(Serialize, Deserialize)]
struct StoredFormat {
    encoding: String,
    bom: bool,
    line_ending: LineEnding,
}

impl From<Format> for StoredFormat {
    fn from(format: Format) -> Self {
        Self {
            encoding: format.encoding.name().to_owned(),
            bom: format.bom,
            line_ending: format.line_ending,
        }
    }
}

impl StoredFormat {
    fn restore(self) -> Option<Format> {
        Some(Format {
            encoding: Encoding::for_label(self.encoding.as_bytes())?,
            bom: self.bom,
            line_ending: self.line_ending,
        })
    }
}

/// Only one process may use the folder at a time.
pub struct Session {
    folder: PathBuf,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    turn: u64,
    /// The file of each text of the current session.
    files: HashMap<u64, String>,
}

impl Session {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            state: Mutex::default(),
        }
    }

    /// Replaces the stored session, unless a later `turn` got there first.
    pub fn save(&self, turn: u64, active: usize, tabs: &[Tab<Text>]) -> io::Result<()> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if turn < state.turn {
            return Ok(());
        }
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.folder)?;
        fs::set_permissions(&self.folder, Permissions::from_mode(0o700))?;

        let mut files = HashMap::new();
        let mut store = |text: &Text| -> io::Result<String> {
            let known = files.get(&text.key).or_else(|| state.files.get(&text.key));
            let name = match known {
                Some(name) if self.folder.join(name).exists() => name.clone(),
                _ => self.write_text(&(text.read)())?,
            };
            files.insert(text.key, name.clone());
            Ok(name)
        };
        let mut stored = Vec::with_capacity(tabs.len());
        for tab in tabs {
            let texts = match &tab.texts {
                Some((saved, current)) => Some((store(saved)?, store(current)?)),
                None => None,
            };
            stored.push(StoredTab {
                path: tab.path.as_ref().map(|path| match path.to_str() {
                    Some(path) => StoredPath::Text(path.to_owned()),
                    None => StoredPath::Bytes(path.as_os_str().as_bytes().to_vec()),
                }),
                format: tab.format.into(),
                saved_format: tab.saved_format.into(),
                stamp: tab.stamp,
                selection: tab.selection,
                scroll: tab.scroll,
                wrap: tab.wrap,
                zoom: tab.zoom,
                texts,
            });
        }
        let index = Index {
            version: VERSION,
            active,
            tabs: stored,
        };
        let mut file = tempfile::Builder::new()
            .prefix(TEXT_PREFIX)
            .tempfile_in(&self.folder)?;
        file.write_all(&serde_json::to_vec_pretty(&index)?)?;
        file.as_file().sync_all()?;
        file.persist(self.folder.join(INDEX))
            .map_err(|error| error.error)?;
        File::open(&self.folder).and_then(|f| f.sync_all()).ok();
        state.turn = turn;
        state.files = files;
        self.remove_leftovers(&state.files).ok();
        Ok(())
    }

    fn write_text(&self, text: &str) -> io::Result<String> {
        let mut file = tempfile::Builder::new()
            .prefix(TEXT_PREFIX)
            .suffix(".txt")
            .tempfile_in(&self.folder)?;
        file.write_all(text.as_bytes())?;
        file.as_file().sync_all()?;
        let (_, path) = file.keep().map_err(|error| error.error)?;
        let name = path.file_name().unwrap_or_default();
        Ok(name.to_string_lossy().into_owned())
    }

    fn remove_leftovers(&self, files: &HashMap<u64, String>) -> io::Result<()> {
        let used: HashSet<&str> = files.values().map(String::as_str).collect();
        for entry in fs::read_dir(&self.folder)? {
            let entry = entry?;
            let name = entry.file_name();
            if let Some(name) = name.to_str()
                && name.starts_with(TEXT_PREFIX)
                && !used.contains(name)
            {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    /// Reads the stored session. If anything in it cannot be used, the whole
    /// folder is kept under another name and the rest is still returned.
    pub fn restore(&self) -> io::Result<Recovered> {
        let index = match fs::read(self.folder.join(INDEX)) {
            Ok(index) => index,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Recovered::default());
            }
            Err(error) => return Err(error),
        };
        let index = serde_json::from_slice::<Index>(&index)
            .ok()
            .filter(|index| index.version == VERSION);
        let Some(index) = index else {
            return Ok(Recovered {
                session: None,
                damaged: Some(self.put_aside()?),
            });
        };
        let mut whole = true;
        let mut active = 0;
        let mut tabs = Vec::new();
        for (position, stored) in index.tabs.into_iter().enumerate() {
            match self.restore_tab(stored) {
                Some(tab) => {
                    if position <= index.active {
                        active = tabs.len();
                    }
                    tabs.push(tab);
                }
                None => whole = false,
            }
        }
        let damaged = if whole { None } else { Some(self.put_aside()?) };
        Ok(Recovered {
            session: (!tabs.is_empty()).then_some(Restored { tabs, active }),
            damaged,
        })
    }

    /// Whether there is nothing in it to bring back.
    pub fn is_blank(&self) -> bool {
        let index = match fs::read(self.folder.join(INDEX)) {
            Ok(index) => index,
            Err(error) => return error.kind() == io::ErrorKind::NotFound,
        };
        serde_json::from_slice::<Index>(&index).is_ok_and(|index| {
            let mut tabs = index.tabs.iter();
            index.version == VERSION && tabs.all(|tab| tab.path.is_none() && tab.texts.is_none())
        })
    }

    /// Deletes the stored session. From then on, nothing more is saved.
    pub fn remove(&self) -> io::Result<()> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.turn = u64::MAX;
        state.files.clear();
        match fs::remove_file(self.folder.join(INDEX)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        match self.remove_leftovers(&state.files) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        // It stays if there is anything else in it, which is not ours.
        fs::remove_dir(&self.folder).ok();
        Ok(())
    }

    fn restore_tab(&self, stored: StoredTab) -> Option<Tab<String>> {
        let read = |name: String| {
            // The name must not lead out of the folder.
            let name = Path::new(&name).file_name()?;
            fs::read_to_string(self.folder.join(name)).ok()
        };
        let texts = match stored.texts {
            Some((saved, current)) => {
                let texts = (read(saved)?, read(current)?);
                // It would freeze every launch from now on.
                if line_risk(&texts.1) == LineRisk::Freezes {
                    return None;
                }
                Some(texts)
            }
            None => None,
        };
        Some(Tab {
            path: stored.path.map(|path| match path {
                StoredPath::Text(path) => path.into(),
                StoredPath::Bytes(path) => OsString::from_vec(path).into(),
            }),
            format: stored.format.restore()?,
            saved_format: stored.saved_format.restore()?,
            stamp: stored.stamp,
            selection: stored.selection,
            scroll: stored.scroll,
            wrap: stored.wrap,
            zoom: stored.zoom,
            texts,
        })
    }

    fn put_aside(&self) -> io::Result<PathBuf> {
        let name = self.folder.file_name().unwrap_or_default();
        for n in 1.. {
            let mut name = name.to_owned();
            name.push(format!("-damaged-{n}"));
            let aside = self.folder.with_file_name(name);
            if !aside.try_exists()? {
                fs::rename(&self.folder, &aside)?;
                return Ok(aside);
            }
        }
        unreachable!("the loop only ends by returning")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab<T>(path: Option<&str>, texts: Option<(T, T)>) -> Tab<T> {
        Tab {
            path: path.map(PathBuf::from),
            format: Format {
                encoding: encoding_rs::SHIFT_JIS,
                bom: false,
                line_ending: LineEnding::CrLf,
            },
            saved_format: Format::default(),
            stamp: None,
            selection: (3, 5),
            scroll: (0., -120.5),
            wrap: true,
            zoom: 120,
            texts,
        }
    }

    fn text(key: u64, text: &str) -> Text<'_> {
        Text {
            key,
            read: Box::new(move || text.to_owned()),
        }
    }

    fn texts(folder: &Path) -> usize {
        let names = fs::read_dir(folder).unwrap();
        names
            .filter(|e| {
                let name = e.as_ref().unwrap().file_name();
                name.to_str().unwrap().starts_with(TEXT_PREFIX)
            })
            .count()
    }

    #[test]
    fn comes_back_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("a/session");
        let session = Session::new(folder.clone());
        assert_eq!(session.restore().unwrap(), Recovered::default());

        let mut odd = tab(None, None);
        odd.path = Some(OsString::from_vec(b"/a\xFF".to_vec()).into());
        let tabs = [
            tab(Some("/a/ñ.txt"), None),
            tab(None, Some((text(1, ""), text(2, "sin guardar 日本\r\n")))),
            odd,
        ];
        session.save(1, 1, &tabs).unwrap();
        assert_eq!(
            fs::metadata(&folder).unwrap().permissions().mode() & 0o777,
            0o700
        );

        let recovered = Session::new(folder).restore().unwrap();
        assert_eq!(recovered.damaged, None);
        let restored = recovered.session.unwrap();
        assert_eq!(restored.active, 1);
        assert_eq!(restored.tabs[0], tab(Some("/a/ñ.txt"), None));
        let expected = (String::new(), "sin guardar 日本\r\n".to_owned());
        assert_eq!(restored.tabs[1], tab(None, Some(expected)));
        assert_eq!(restored.tabs[2].path, tabs[2].path);
    }

    #[test]
    fn writes_each_text_once_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let session = Session::new(dir.path().to_owned());
        session
            .save(1, 0, &[tab(None, Some((text(1, "a"), text(2, "b"))))])
            .unwrap();
        assert_eq!(texts(dir.path()), 2);
        let unread = Text {
            key: 1,
            read: Box::new(|| panic!("it was already written")),
        };
        session
            .save(3, 0, &[tab(None, Some((unread, text(3, "c"))))])
            .unwrap();
        assert_eq!(texts(dir.path()), 2);
        // A slow save that started earlier.
        session.save(2, 0, &[]).unwrap();
        let restored = session.restore().unwrap().session.unwrap();
        assert_eq!(restored.tabs[0].texts, Some(("a".into(), "c".into())));
        session.save(4, 0, &[]).unwrap();
        assert_eq!(texts(dir.path()), 0);
        assert_eq!(session.restore().unwrap(), Recovered::default());
    }

    #[test]
    fn a_removed_session_does_not_come_back() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("session");
        let session = Session::new(folder.clone());
        assert!(session.is_blank());
        session.save(1, 0, &[tab(None, None)]).unwrap();
        assert!(session.is_blank());
        let changed = [tab(None, Some((text(1, ""), text(2, "x"))))];
        session.save(2, 0, &changed).unwrap();
        assert!(!session.is_blank());
        session.remove().unwrap();
        assert!(!folder.exists());
        // A slow save that ends later.
        session.save(3, 0, &changed).unwrap();
        assert!(!folder.exists());
        session.remove().unwrap();

        fs::create_dir(&folder).unwrap();
        fs::write(folder.join(INDEX), "{").unwrap();
        assert!(!Session::new(folder).is_blank(), "damaged is not blank");
    }

    #[test]
    fn damage_is_put_aside_and_the_rest_comes_back() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("session");
        let session = Session::new(folder.clone());
        let save = |turn| {
            let first = tab(None, Some((text(turn, ""), text(turn + 1, "perdido"))));
            let second = tab(None, Some((text(turn + 2, ""), text(turn + 3, "intacto"))));
            session.save(turn, 1, &[first, second]).unwrap();
        };
        save(10);
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if fs::read(&path).unwrap() == b"perdido" {
                fs::remove_file(path).unwrap();
            }
        }
        let recovered = session.restore().unwrap();
        let aside = recovered.damaged.unwrap();
        assert!(aside.join(INDEX).exists());
        let restored = recovered.session.unwrap();
        assert_eq!((restored.tabs.len(), restored.active), (1, 0));
        assert_eq!(restored.tabs[0].texts.as_ref().unwrap().1, "intacto");

        let session = Session::new(folder.clone());
        session
            .save(1, 0, &[tab(None, Some((text(1, ""), text(2, "x"))))])
            .unwrap();
        fs::write(folder.join(INDEX), b"{\"version\": 1, \"act").unwrap();
        let recovered = session.restore().unwrap();
        assert_eq!(recovered.session, None);
        let second = recovered.damaged.unwrap();
        assert_ne!(second, aside);
        assert_eq!(texts(&second), 2);
    }
}
