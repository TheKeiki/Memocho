//! Hears about changes to the open files made by other programs.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use futures::channel::mpsc::UnboundedSender;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};

/// Watches folders and not files, because most programs save by replacing the
/// file, which ends a watch on the file itself.
pub struct Watcher {
    inner: RecommendedWatcher,
    folders: HashSet<PathBuf>,
    names: Arc<Mutex<HashSet<OsString>>>,
}

impl Watcher {
    /// Sends to `changes` whenever one of the files may have changed.
    pub fn new(changes: UnboundedSender<()>) -> notify::Result<Self> {
        let names = Arc::new(Mutex::new(HashSet::new()));
        let watched = names.clone();
        let inner = notify::recommended_watcher(move |event: notify::Result<Event>| {
            let relevant = match event {
                // Checking a file reads it, which would never end.
                Ok(event) if matches!(event.kind, EventKind::Access(_)) => false,
                Ok(event) => {
                    let names = watched.lock().unwrap_or_else(PoisonError::into_inner);
                    let mut paths = event.paths.iter().filter_map(|path| path.file_name());
                    event.need_rescan() || paths.any(|name| names.contains(name))
                }
                Err(_) => true,
            };
            if relevant {
                changes.unbounded_send(()).ok();
            }
        })?;
        Ok(Self {
            inner,
            folders: HashSet::new(),
            names,
        })
    }

    /// The real paths of the open files, without symbolic links.
    pub fn set_files(&mut self, files: &[PathBuf]) {
        let names = files.iter().filter_map(|file| file.file_name());
        *self.names.lock().unwrap_or_else(PoisonError::into_inner) =
            names.map(OsString::from).collect();

        let folders: HashSet<PathBuf> = files
            .iter()
            .filter_map(|file| file.parent().map(PathBuf::from))
            .collect();
        for gone in self.folders.difference(&folders) {
            self.inner.unwatch(gone).ok();
        }
        // The ones that fail are tried again next time.
        self.folders = folders
            .into_iter()
            .filter(|folder| {
                self.folders.contains(folder)
                    || self
                        .inner
                        .watch(folder, RecursiveMode::NonRecursive)
                        .is_ok()
            })
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;

    #[test]
    fn hears_about_edits_replacements_and_deletions() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().canonicalize().unwrap();
        let file = folder.join("a.txt");
        fs::write(&file, "a").unwrap();
        let (sender, mut changes) = futures::channel::mpsc::unbounded();
        let mut watcher = Watcher::new(sender).unwrap();
        watcher.set_files(std::slice::from_ref(&file));

        let mut heard = || {
            std::thread::sleep(Duration::from_millis(700));
            std::iter::from_fn(|| changes.try_recv().ok()).count() > 0
        };
        heard();
        fs::read(&file).unwrap();
        fs::write(folder.join("other.txt"), "x").unwrap();
        assert!(!heard(), "reading, or another file");
        fs::write(&file, "b").unwrap();
        assert!(heard(), "an edit");
        fs::rename(folder.join("other.txt"), &file).unwrap();
        assert!(heard(), "a replacement");
        fs::remove_file(&file).unwrap();
        assert!(heard(), "a deletion");
    }
}
