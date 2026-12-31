//! Reading and saving files without ever leaving a half-written one.

use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{self, Read as _, Seek as _, Write};
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

use encoding_rs::Encoding;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::text::{DecodeError, Format, Unencodable, decode, encode};

#[derive(Debug)]
pub enum LoadError {
    Io(io::Error),
    /// A folder, a device, a pipe…
    NotAFile,
    Text(DecodeError),
}

impl From<io::Error> for LoadError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

#[derive(Debug)]
pub enum SaveError {
    Io {
        source: io::Error,
        /// A complete copy of the text, when the file itself may be damaged.
        recovery: Option<PathBuf>,
    },
    /// Nothing was written: the encoding lacks this character.
    Unencodable(char),
}

impl From<io::Error> for SaveError {
    fn from(source: io::Error) -> Self {
        Self::Io {
            source,
            recovery: None,
        }
    }
}

/// Tells whether a file is still the one that was read or written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    modified: (i64, i64),
    len: u64,
    inode: u64,
}

impl From<&fs::Metadata> for Stamp {
    fn from(metadata: &fs::Metadata) -> Self {
        Self {
            modified: (metadata.mtime(), metadata.mtime_nsec()),
            len: metadata.len(),
            inode: metadata.ino(),
        }
    }
}

#[derive(Debug)]
pub struct Loaded {
    pub text: String,
    pub format: Format,
    pub stamp: Stamp,
}

/// Without an `encoding`, it is detected.
pub fn load(path: &Path, encoding: Option<&'static Encoding>) -> Result<Loaded, LoadError> {
    // Checked before opening: a pipe would block and a device might never end.
    if !fs::metadata(path)?.is_file() {
        return Err(LoadError::NotAFile);
    }
    let mut file = File::open(path)?;
    // Taken before reading, so that a change made meanwhile is noticed later.
    let stamp = Stamp::from(&file.metadata()?);
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let (text, format) = decode(&bytes, encoding).map_err(LoadError::Text)?;
    Ok(Loaded {
        text,
        format,
        stamp,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnDisk {
    /// As we left it. The stamp is new if only the date changed.
    Same(Option<Stamp>),
    Changed,
    Missing,
}

/// Compares the file with the text it had when it was last read or written.
/// A `stamp` of `None` means that there was no file.
///
/// `text` is only asked for when the file looks different.
pub fn check(
    path: &Path,
    stamp: Option<Stamp>,
    text: impl FnOnce() -> String,
    format: Format,
) -> OnDisk {
    let current = match fs::metadata(path) {
        Ok(metadata) => Stamp::from(&metadata),
        Err(error) => {
            use io::ErrorKind::{NotADirectory, NotFound};
            let gone = matches!(error.kind(), NotFound | NotADirectory);
            return if gone && stamp.is_some() {
                OnDisk::Missing
            } else {
                OnDisk::Same(stamp)
            };
        }
    };
    if stamp == Some(current) {
        return OnDisk::Same(stamp);
    }
    match load(path, Some(format.encoding)) {
        // Text that was pasted and saved may still have its own CRLF here.
        Ok(loaded) if loaded.format == format && loaded.text == text().replace("\r\n", "\n") => {
            OnDisk::Same(Some(loaded.stamp))
        }
        _ => OnDisk::Changed,
    }
}

/// The absolute path a save will really write to, following symbolic links even
/// when the last one points to a file that does not exist yet.
pub fn resolve(path: &Path) -> io::Result<PathBuf> {
    const MAX_LINKS: usize = 40;
    let mut path = std::path::absolute(path)?;
    for _ in 0..MAX_LINKS {
        match fs::canonicalize(&path) {
            Ok(real) => return Ok(real),
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            Err(_) => {}
        }
        let parent = fs::canonicalize(parent_of(&path)?)?;
        match fs::read_link(&path) {
            Ok(target) => path = parent.join(target),
            Err(_) => {
                let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
                return Ok(parent.join(name));
            }
        }
    }
    Err(io::Error::other("too many symbolic links"))
}

/// Gives a file another name. It never takes the place of another one.
pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    use rustix::io::Errno;

    // Where case does not count, "A.txt" already exists: it is "a.txt".
    if cfg!(target_os = "macos")
        && from.to_string_lossy().to_lowercase() == to.to_string_lossy().to_lowercase()
        && let (Ok(old), Ok(new)) = (from.symlink_metadata(), to.symlink_metadata())
        && (old.dev(), old.ino()) == (new.dev(), new.ino())
    {
        return fs::rename(from, to);
    }
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        // Some file systems cannot check and rename in one step.
        Err(error) if [Errno::INVAL, Errno::NOSYS, Errno::NOTSUP].contains(&error) => {
            if to.symlink_metadata().is_ok() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            fs::rename(from, to)
        }
        result => Ok(result?),
    }
}

fn parent_of(path: &Path) -> io::Result<&Path> {
    path.parent()
        .ok_or_else(|| io::ErrorKind::InvalidInput.into())
}

/// Writes a temporary file next to the target and renames it over, so the file
/// always holds either the old text or the new one.
///
/// A rename would break hard links and can change the owner. Those files are
/// overwritten in place instead, after leaving a complete copy elsewhere.
pub fn save(path: &Path, text: &str, format: Format) -> Result<Stamp, SaveError> {
    let path = resolve(path)?;
    let bytes = encode(text, format).map_err(|Unencodable(c)| SaveError::Unencodable(c))?;
    let folder = parent_of(&path)?;

    // Opening for writing respects read-only files, which a rename ignores.
    let current = match OpenOptions::new().write(true).open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let mut temp = temp_file(folder, 0o666)?;
            write_synced(temp.as_file_mut(), &bytes)?;
            return Ok(replace(temp, &path, folder)?);
        }
        Err(error) => return Err(error.into()),
    };
    let metadata = current.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
    }

    if metadata.nlink() == 1
        && let Ok(mut temp) = temp_file(folder, 0o600)
        && copy_attributes(&current, &metadata, temp.as_file()).is_ok()
    {
        write_synced(temp.as_file_mut(), &bytes)?;
        return Ok(replace(temp, &path, folder)?);
    }
    overwrite(current, &bytes)
}

fn temp_file(folder: &Path, mode: u32) -> io::Result<NamedTempFile> {
    tempfile::Builder::new()
        .prefix(".memocho-")
        .permissions(Permissions::from_mode(mode))
        .tempfile_in(folder)
}

fn write_synced(file: &mut File, bytes: &[u8]) -> io::Result<()> {
    file.write_all(bytes)?;
    file.sync_all()
}

fn replace(temp: NamedTempFile, path: &Path, folder: &Path) -> io::Result<Stamp> {
    let file = temp.persist(path).map_err(|error| error.error)?;
    // The new text is already in place; some file systems cannot sync folders.
    File::open(folder).and_then(|folder| folder.sync_all()).ok();
    Ok(Stamp::from(&file.metadata()?))
}

/// Makes `to` indistinguishable from `from` apart from its contents, or fails.
fn copy_attributes(from: &File, metadata: &fs::Metadata, to: &File) -> io::Result<()> {
    let created = to.metadata()?;
    if (created.uid(), created.gid()) != (metadata.uid(), metadata.gid()) {
        std::os::unix::fs::fchown(to, Some(metadata.uid()), Some(metadata.gid()))?;
    }
    copy_xattrs(from, to)?;
    // Last, because changing the owner clears some mode bits.
    to.set_permissions(Permissions::from_mode(metadata.mode() & 0o7777))
}

/// Access control lists, Finder tags and the like.
fn copy_xattrs(from: &File, to: &File) -> io::Result<()> {
    use rustix::fs::{XattrFlags, fgetxattr, flistxattr, fsetxattr};
    use rustix::io::Errno;

    let mut names = vec![0_u8; 64 * 1024];
    let len = match flistxattr(from, &mut names) {
        Ok(len) => len,
        Err(Errno::NOTSUP) => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    let mut value = vec![0_u8; 64 * 1024];
    for name in names[..len].split(|b| *b == 0).filter(|n| !n.is_empty()) {
        let len = fgetxattr(from, name, &mut value)?;
        let mut existing = vec![0_u8; len + 1];
        // Security labels are usually inherited already and not ours to set.
        if fgetxattr(to, name, &mut existing).is_ok_and(|n| existing[..n] == value[..len]) {
            continue;
        }
        fsetxattr(to, name, &value[..len], XattrFlags::empty())?;
    }
    Ok(())
}

fn overwrite(mut file: File, bytes: &[u8]) -> Result<Stamp, SaveError> {
    let mut copy = tempfile::Builder::new()
        .prefix("memocho-recovery-")
        .suffix(".txt")
        .tempfile()?;
    write_synced(copy.as_file_mut(), bytes)?;
    let result = file
        .rewind()
        .and_then(|()| file.set_len(0))
        .and_then(|()| write_synced(&mut file, bytes));
    match result {
        Ok(()) => Ok(Stamp::from(&file.metadata()?)),
        Err(source) => Err(SaveError::Io {
            source,
            recovery: copy.keep().ok().map(|(_, path)| path),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::LineEnding;
    use std::os::unix::fs::symlink;

    const LF: Format = Format {
        encoding: encoding_rs::UTF_8,
        bom: false,
        line_ending: LineEnding::Lf,
    };

    fn folder() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().mode() & 0o7777
    }

    #[test]
    fn saves_and_loads_keeping_the_format() {
        let dir = folder();
        let path = dir.path().join("ñandú 日本.txt");
        let format = Format {
            encoding: encoding_rs::UTF_8,
            bom: true,
            line_ending: LineEnding::CrLf,
        };
        let stamp = save(&path, "uno\ndos\n", format).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"\xEF\xBB\xBFuno\r\ndos\r\n");
        let loaded = load(&path, None).unwrap();
        assert_eq!((&*loaded.text, loaded.format), ("uno\ndos\n", format));
        assert_eq!(loaded.stamp, stamp);
        assert_eq!(names(dir.path()), ["ñandú 日本.txt"]);
    }

    #[test]
    fn new_files_get_ordinary_permissions() {
        let dir = folder();
        let plain = dir.path().join("plain");
        File::create(&plain).unwrap();
        let saved = dir.path().join("saved");
        save(&saved, "x", LF).unwrap();
        assert_eq!(mode(&saved), mode(&plain));
    }

    #[test]
    fn replaces_atomically_and_keeps_permissions() {
        let dir = folder();
        let path = dir.path().join("script.sh");
        fs::write(&path, "old").unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o751)).unwrap();
        let before = fs::metadata(&path).unwrap().ino();
        save(&path, "new", LF).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(mode(&path), 0o751);
        assert_ne!(fs::metadata(&path).unwrap().ino(), before);
        assert_eq!(names(dir.path()), ["script.sh"]);
    }

    #[test]
    fn keeps_symbolic_links() {
        let dir = folder();
        fs::create_dir(dir.path().join("real")).unwrap();
        let real = dir.path().join("real/file");
        fs::write(&real, "old").unwrap();
        let link = dir.path().join("link");
        symlink("real/file", &link).unwrap();
        save(&link, "new", LF).unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(fs::read(&real).unwrap(), b"new");

        let dangling = dir.path().join("dangling");
        symlink("real/later", &dangling).unwrap();
        save(&dangling, "made", LF).unwrap();
        assert!(fs::symlink_metadata(&dangling).unwrap().is_symlink());
        assert_eq!(fs::read(dir.path().join("real/later")).unwrap(), b"made");

        let cycle = dir.path().join("cycle");
        symlink("cycle", &cycle).unwrap();
        assert!(save(&cycle, "x", LF).is_err());
    }

    #[test]
    fn keeps_hard_links() {
        let dir = folder();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        fs::write(&a, "a longer old text").unwrap();
        fs::hard_link(&a, &b).unwrap();
        save(&a, "new", LF).unwrap();
        assert_eq!(fs::read(&b).unwrap(), b"new");
    }

    #[test]
    fn keeps_extended_attributes() {
        use rustix::fs::{XattrFlags, getxattr, setxattr};
        let dir = folder();
        let path = dir.path().join("tagged");
        fs::write(&path, "old").unwrap();
        if setxattr(&path, "user.memocho", b"tag", XattrFlags::empty()).is_err() {
            return; // Not every file system has them.
        }
        save(&path, "new", LF).unwrap();
        let mut value = [0_u8; 8];
        assert_eq!(getxattr(&path, "user.memocho", &mut value), Ok(3));
        assert_eq!(&value[..3], b"tag");
    }

    #[test]
    fn read_only_files_and_folders() {
        if fs::metadata("/proc/self").is_ok_and(|m| m.uid() == 0) {
            return;
        }
        let dir = folder();
        let locked = dir.path().join("locked");
        fs::write(&locked, "old").unwrap();
        fs::set_permissions(&locked, Permissions::from_mode(0o444)).unwrap();
        let error = save(&locked, "new", LF).unwrap_err();
        assert!(matches!(
            error,
            SaveError::Io { source, .. } if source.kind() == io::ErrorKind::PermissionDenied
        ));
        assert_eq!(fs::read(&locked).unwrap(), b"old");
        assert_eq!(names(dir.path()), ["locked"]);

        // No new files allowed here, but the file itself is writable.
        let sub = dir.path().join("sub");
        fs::create_dir(&sub).unwrap();
        fs::write(sub.join("file"), "a longer old text").unwrap();
        fs::set_permissions(&sub, Permissions::from_mode(0o555)).unwrap();
        let existing = save(&sub.join("file"), "new", LF);
        let created = save(&sub.join("other"), "new", LF);
        fs::set_permissions(&sub, Permissions::from_mode(0o755)).unwrap();
        existing.unwrap();
        assert!(created.is_err());
        assert_eq!(fs::read(sub.join("file")).unwrap(), b"new");
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_full_disk_leaves_a_recovery_copy() {
        let full = OpenOptions::new().write(true).open("/dev/full").unwrap();
        // /dev/full cannot be truncated, so only the write path is exercised.
        let error = overwrite(full, b"precious").unwrap_err();
        let SaveError::Io { recovery, .. } = error else {
            panic!("{error:?}");
        };
        let recovery = recovery.unwrap();
        assert_eq!(fs::read(&recovery).unwrap(), b"precious");
        fs::remove_file(recovery).unwrap();
    }

    #[test]
    fn refuses_what_is_not_a_text_file() {
        let dir = folder();
        assert!(matches!(load(dir.path(), None), Err(LoadError::NotAFile)));
        assert!(matches!(
            load(Path::new("/dev/null"), None),
            Err(LoadError::NotAFile)
        ));
        assert!(save(Path::new("/dev/null"), "x", LF).is_err());
        let missing = load(&dir.path().join("missing"), None);
        assert!(matches!(missing, Err(LoadError::Io(_))));
    }

    #[test]
    fn an_unencodable_character_leaves_the_file_alone() {
        let dir = folder();
        let path = dir.path().join("latin");
        fs::write(&path, b"a\xF1o").unwrap();
        let loaded = load(&path, None).unwrap();
        assert_eq!(loaded.text, "año");
        let error = save(&path, "año 日", loaded.format).unwrap_err();
        assert!(matches!(error, SaveError::Unencodable('日')));
        assert_eq!(fs::read(&path).unwrap(), b"a\xF1o");
    }

    #[test]
    fn notices_what_other_programs_do() {
        let dir = folder();
        let path = dir.path().join("file");
        let uno = || "uno\n".to_owned();
        assert_eq!(check(&path, None, String::new, LF), OnDisk::Same(None));
        let stamp = Some(save(&path, "uno\n", LF).unwrap());
        assert_eq!(check(&path, stamp, uno, LF), OnDisk::Same(stamp));

        // Rewritten with the same contents.
        fs::remove_file(&path).unwrap();
        fs::write(&path, "uno\n").unwrap();
        let OnDisk::Same(Some(touched)) = check(&path, stamp, uno, LF) else {
            panic!("the contents are the same");
        };

        fs::write(&path, "uno\r\n").unwrap();
        assert_eq!(check(&path, Some(touched), uno, LF), OnDisk::Changed);
        assert_eq!(check(&path, None, String::new, LF), OnDisk::Changed);
        fs::remove_file(&path).unwrap();
        assert_eq!(check(&path, stamp, uno, LF), OnDisk::Missing);
    }

    #[test]
    fn renaming_never_replaces() {
        let dir = tempfile::tempdir().unwrap();
        let [a, b, c] = ["a.txt", "b.txt", "c.txt"].map(|name| dir.path().join(name));
        fs::write(&a, "a").unwrap();
        fs::write(&b, "b").unwrap();
        let error = rename(&a, &b).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&b).unwrap(), b"b");
        rename(&a, &c).unwrap();
        assert!(!a.exists());
        assert_eq!(fs::read(&c).unwrap(), b"a");
        let capital = dir.path().join("C.txt");
        rename(&c, &capital).unwrap();
        assert_eq!(fs::read(&capital).unwrap(), b"a");
        assert_eq!(rename(&a, &c).unwrap_err().kind(), io::ErrorKind::NotFound);
    }
}
