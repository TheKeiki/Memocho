//! The open windows, and what goes to which.

use std::path::{Path, PathBuf};

use gpui_kit::component::TitleBar;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyWindowHandle, App, Bounds, Entity, Global, Task, WeakEntity, WindowBounds,
    WindowDecorations, WindowOptions, point, px, size,
};
use memocho_core::Session;

use crate::workspace::Workspace;
use crate::{APP_ID, platform, preferences};

#[derive(Clone)]
struct Entry {
    window: AnyWindowHandle,
    workspace: WeakEntity<Workspace>,
}

#[derive(Default)]
struct Windows {
    /// The one that was active last goes last.
    open: Vec<Entry>,
    /// Where the first window keeps its session; the others go beside it.
    /// `None` if none is to be kept.
    session: Option<PathBuf>,
    /// The folders that some window has had since the program started.
    used: Vec<PathBuf>,
    /// All of them are closing, to come back in the next launch.
    quitting: bool,
}

impl Global for Windows {}

pub fn install(session: Option<PathBuf>, cx: &mut App) {
    cx.set_global(Windows {
        session,
        ..Windows::default()
    });
    cx.on_window_closed(|cx, id| {
        let open = &mut cx.global_mut::<Windows>().open;
        open.retain(|entry| entry.window.window_id() != id);
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
}

fn entries(cx: &App) -> &[Entry] {
    cx.try_global::<Windows>()
        .map_or(&[], |windows| &windows.open)
}

/// Brings back the windows of the last time, or opens an empty one. Resolves
/// to whether there is any.
pub fn open_previous(cx: &mut App) -> Task<bool> {
    let first = cx.global::<Windows>().session.clone();
    cx.spawn(async move |cx| {
        let stored = cx.background_spawn(async move {
            let mut stored = first
                .map(|first| stored_sessions(&first))
                .unwrap_or_default();
            stored.retain(|folder| {
                let session = Session::new(folder.clone());
                let blank = session.is_blank();
                if blank && let Err(error) = session.remove() {
                    eprintln!("memocho: {}: {error}", folder.display());
                }
                !blank
            });
            stored
        });
        let mut any = false;
        for folder in stored.await {
            any |= cx
                .update(|cx| open_with(Some(folder), Vec::new(), cx))
                .await;
        }
        any || cx.update(|cx| open(Vec::new(), cx)).await
    })
}

/// `session`, `session-2`, `session-3`… but not the damaged ones put aside.
fn stored_sessions(first: &Path) -> Vec<PathBuf> {
    let (Some(folder), Some(name)) = (first.parent(), first.file_name()) else {
        return Vec::new();
    };
    let name = name.to_string_lossy();
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut numbers: Vec<u32> = entries
        .filter_map(|entry| {
            let entry = entry.file_name();
            let rest = entry.to_str()?.strip_prefix(&*name)?;
            if rest.is_empty() {
                return Some(1);
            }
            let number = rest.strip_prefix('-')?.parse().ok()?;
            (number > 1).then_some(number)
        })
        .collect();
    numbers.sort_unstable();
    numbers
        .into_iter()
        .map(|number| session_folder(first, number))
        .collect()
}

fn session_folder(first: &Path, number: u32) -> PathBuf {
    if number == 1 {
        return first.to_owned();
    }
    let mut name = first.file_name().unwrap_or_default().to_owned();
    name.push(format!("-{number}"));
    first.with_file_name(name)
}

/// Opens a window with these files. Resolves to whether it could.
pub fn open(paths: Vec<PathBuf>, cx: &mut App) -> Task<bool> {
    let windows = cx.global::<Windows>();
    let session = windows.session.as_ref().and_then(|first| {
        (1..)
            .map(|number| session_folder(first, number))
            .find(|folder| !windows.used.contains(folder) && !folder.exists())
    });
    open_with(session, paths, cx)
}

fn open_with(session: Option<PathBuf>, paths: Vec<PathBuf>, cx: &mut App) -> Task<bool> {
    cx.global_mut::<Windows>().used.extend(session.clone());
    // One right on top of another would hide it, where we get to choose.
    let step = px(28. * (entries(cx).len() % 8) as f32);
    let mut bounds = Bounds::centered(None, size(px(960.), px(640.)), cx);
    bounds.origin += point(step, step);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_background: platform::window_background(preferences::tint(cx)),
        window_decorations: Some(WindowDecorations::Client),
        window_min_size: Some(size(px(360.), px(240.))),
        app_id: Some(APP_ID.to_owned()),
        ..TitleBar::window_options()
    };
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        preferences::apply(window, cx);
        window
            .observe_window_appearance(preferences::apply)
            .detach();
        cx.new(|cx| Workspace::new(window, cx))
    });
    cx.spawn(async move |cx| {
        let (window, workspace) = match opened.await {
            Ok(opened) => opened,
            Err(error) => {
                eprintln!("memocho: {error:#}");
                return false;
            }
        };
        let restored = cx.update(|cx| {
            cx.global_mut::<Windows>().open.push(Entry {
                window,
                workspace: workspace.downgrade(),
            });
            window.update(cx, |_, window, cx| {
                window.activate_window();
                workspace.update(cx, |workspace, cx| {
                    workspace.watch(window, cx);
                    preferences::show_notice(window, cx);
                    session.map(|folder| workspace.restore(Session::new(folder), window, cx))
                })
            })
        });
        if let Ok(Some(restored)) = restored {
            restored.await;
        }
        window
            .update(cx, |_, window, cx| {
                workspace.update(cx, |workspace, cx| {
                    workspace.open_paths(paths, window, cx).detach();
                });
            })
            .is_ok()
    })
}

/// Files from another launch or from the system. Without any, Memocho was just
/// asked to show up. `launching` if it is the launch of this process.
pub fn receive(paths: Vec<PathBuf>, launching: bool, cx: &mut App) {
    let asked = !paths.is_empty();
    let rest: Vec<_> = paths
        .into_iter()
        .filter(|path| !show_open(path, None, cx))
        .collect();
    if asked && rest.is_empty() {
        return;
    }
    let last = entries(cx).last().cloned();
    let Some((last, workspace)) =
        last.and_then(|last| Some((last.window, last.workspace.upgrade()?)))
    else {
        open(rest, cx).detach();
        return;
    };
    let wants_new = preferences::settings(cx).new_window && !(launching && rest.is_empty());
    if wants_new && !workspace.read(cx).is_blank(cx) {
        open(rest, cx).detach();
        return;
    }
    last.update(cx, |_, window, cx| {
        window.activate_window();
        workspace.update(cx, |workspace, cx| {
            workspace.open_paths(rest, window, cx).detach();
        });
    })
    .ok();
}

/// The window that has this file open, other than `except`.
pub fn with_file(
    path: &Path,
    except: Option<AnyWindowHandle>,
    cx: &App,
) -> Option<(AnyWindowHandle, Entity<Workspace>)> {
    entries(cx).iter().find_map(|entry| {
        if Some(entry.window) == except {
            return None;
        }
        let workspace = entry.workspace.upgrade()?;
        let has_it = workspace.read(cx).index_of_path(path).is_some();
        has_it.then_some((entry.window, workspace))
    })
}

/// Brings to the front the window that has this file open, if any.
pub fn show_open(path: &Path, except: Option<AnyWindowHandle>, cx: &mut App) -> bool {
    let Some((window, workspace)) = with_file(path, except, cx) else {
        return false;
    };
    window
        .update(cx, |_, window, cx| {
            window.activate_window();
            workspace.update(cx, |workspace, cx| {
                workspace.activate_open(path, window, cx)
            })
        })
        .unwrap_or(false)
}

pub fn activated(window: AnyWindowHandle, cx: &mut App) {
    if cx.has_global::<Windows>() {
        let open = &mut cx.global_mut::<Windows>().open;
        if let Some(index) = open.iter().position(|entry| entry.window == window) {
            let entry = open.remove(index);
            open.push(entry);
        }
    }
}

/// Whether what is in this window should come back in the next launch when it
/// closes: if it is the last one, or all of them are closing.
pub fn comes_back(window: AnyWindowHandle, cx: &App) -> bool {
    cx.try_global::<Windows>().is_none_or(|windows| {
        windows.quitting || windows.open.iter().all(|entry| entry.window == window)
    })
}

/// Closes every window, unless the user cancels in one that has to ask.
pub fn quit(cx: &mut App) {
    // The window that asked for it is busy until later.
    cx.defer(|cx| {
        cx.global_mut::<Windows>().quitting = true;
        for entry in entries(cx).to_vec() {
            entry
                .window
                .update(cx, |_, window, cx| {
                    entry
                        .workspace
                        .update(cx, |workspace, cx| workspace.close_window(window, cx))
                })
                .ok();
        }
    });
}

pub fn keep_running(cx: &mut App) {
    if cx.has_global::<Windows>() {
        cx.global_mut::<Windows>().quitting = false;
    }
}

#[cfg(test)]
pub fn all(cx: &mut App) -> Vec<(AnyWindowHandle, Entity<Workspace>)> {
    let entries = entries(cx).iter();
    entries
        .filter_map(|entry| Some((entry.window, entry.workspace.upgrade()?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_stored_sessions() {
        let folder = tempfile::tempdir().unwrap();
        let first = folder.path().join("session");
        assert!(stored_sessions(&first).is_empty());
        for name in [
            "session-10",
            "session-2",
            "session",
            "session-damaged-1",
            "session-2-damaged-1",
            "session-1",
            "sessions",
        ] {
            std::fs::create_dir(folder.path().join(name)).unwrap();
        }
        let names: Vec<_> = stored_sessions(&first)
            .into_iter()
            .map(|path| path.file_name().unwrap().to_owned())
            .collect();
        assert_eq!(names, ["session", "session-2", "session-10"]);
    }
}
