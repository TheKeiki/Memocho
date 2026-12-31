//! Keeps a single Memocho per user: later launches hand over their files.

use std::fs::{self, File, TryLockError};
use std::io::{self, Read as _, Write as _};
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures::channel::mpsc::UnboundedSender;

const MAX_REQUEST: u64 = 1024 * 1024;
const ACK: &[u8] = b"ok";

/// Holds the lock that makes this process the one others talk to.
pub struct Primary {
    _lock: File,
    listener: UnixListener,
}

pub enum Launch {
    Primary(Primary),
    /// Another Memocho took the files.
    HandedOver,
}

/// A folder only this user can reach.
fn runtime_folder() -> Option<PathBuf> {
    let variable = if cfg!(target_os = "macos") {
        "TMPDIR"
    } else {
        "XDG_RUNTIME_DIR"
    };
    let folder = std::env::var_os(variable)
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())?;
    // Each launch of a Flatpak has its own runtime folder, except for this.
    Some(match std::env::var_os("FLATPAK_ID") {
        Some(id) => folder.join("app").join(id),
        None => folder,
    })
}

pub fn launch(app_id: &str, paths: &[PathBuf]) -> io::Result<Launch> {
    let folder = runtime_folder().ok_or(io::ErrorKind::NotFound)?;
    launch_in(&folder, app_id, paths)
}

fn launch_in(folder: &Path, app_id: &str, paths: &[PathBuf]) -> io::Result<Launch> {
    let socket = folder.join(format!("{app_id}.sock"));
    let lock = File::create(folder.join(format!("{app_id}.lock")))?;
    match lock.try_lock() {
        Ok(()) => {
            // Left behind by a process that no longer runs, or we would not hold the lock.
            if let Err(error) = fs::remove_file(&socket)
                && error.kind() != io::ErrorKind::NotFound
            {
                return Err(error);
            }
            let listener = UnixListener::bind(&socket)?;
            Ok(Launch::Primary(Primary {
                _lock: lock,
                listener,
            }))
        }
        Err(TryLockError::WouldBlock) => {
            hand_over(&socket, paths)?;
            Ok(Launch::HandedOver)
        }
        Err(TryLockError::Error(error)) => Err(error),
    }
}

fn hand_over(socket: &Path, paths: &[PathBuf]) -> io::Result<()> {
    // The other process may have taken the lock and not be listening yet.
    let mut attempts = 20;
    let mut stream = loop {
        match UnixStream::connect(socket) {
            Ok(stream) => break stream,
            Err(error) if attempts == 0 => return Err(error),
            Err(_) => {
                attempts -= 1;
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    };
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    let request: Vec<_> = paths.iter().map(|p| p.as_os_str().as_bytes()).collect();
    stream.write_all(&request.join(&0))?;
    stream.shutdown(std::net::Shutdown::Write)?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer)?;
    if answer == ACK {
        Ok(())
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}

impl Primary {
    /// Sends the files of every later launch, which may be none, to `requests`.
    pub fn listen(self, requests: UnboundedSender<Vec<PathBuf>>) {
        let Self { _lock, listener } = self;
        std::thread::spawn(move || {
            // A closure only captures what it names, and the lock has to last.
            let _lock = _lock;
            for stream in listener.incoming().flatten() {
                if let Ok(paths) = receive(&stream)
                    && requests.unbounded_send(paths).is_ok()
                {
                    (&stream).write_all(ACK).ok();
                }
            }
        });
    }
}

fn receive(stream: &UnixStream) -> io::Result<Vec<PathBuf>> {
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    let mut request = Vec::new();
    stream.take(MAX_REQUEST).read_to_end(&mut request)?;
    Ok(request
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| PathBuf::from(std::ffi::OsString::from_vec(path.to_vec())))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt as _;
    use futures::executor::block_on;

    #[test]
    fn later_launches_hand_over_their_files() {
        let dir = tempfile::tempdir().unwrap();
        // A socket left behind by a crash must not get in the way.
        drop(UnixListener::bind(dir.path().join("test.sock")).unwrap());

        let Launch::Primary(primary) = launch_in(dir.path(), "test", &[]).unwrap() else {
            panic!("the first launch must be the primary");
        };
        let (sender, mut requests) = futures::channel::mpsc::unbounded();
        primary.listen(sender);

        let paths = vec![PathBuf::from("/a/ñ 日本.txt"), PathBuf::from("/b\nc")];
        let second = launch_in(dir.path(), "test", &paths).unwrap();
        assert!(matches!(second, Launch::HandedOver));
        assert_eq!(block_on(requests.next()), Some(paths));

        launch_in(dir.path(), "test", &[]).unwrap();
        assert_eq!(block_on(requests.next()), Some(Vec::new()));
    }
}
