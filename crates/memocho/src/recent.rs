//! The recent files while the program runs.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::{App, Global, Task};
use memocho_core::Recent;

use crate::actions;

/// Opening many files at once saves the list only once.
const SAVE_DELAY: Duration = Duration::from_millis(300);

#[derive(Default)]
struct RecentFiles {
    recent: Recent,
    /// `None` if the list is not to be kept.
    file: Option<PathBuf>,
    saving: Option<Task<()>>,
}

impl Global for RecentFiles {}

pub fn install(file: Option<PathBuf>, cx: &mut App) {
    let mut files = RecentFiles::default();
    if let Some(file) = file {
        match Recent::load(&file) {
            Ok(recent) => {
                files.recent = recent;
                files.file = Some(file);
            }
            Err(error) => eprintln!("memocho: {}: {error}", file.display()),
        }
    }
    cx.set_global(files);
    actions::set_menu_bar(cx);
    cx.on_app_quit(|cx| {
        if cx.global_mut::<RecentFiles>().saving.take().is_some() {
            save(cx);
        }
        async {}
    })
    .detach();
}

/// The latest one first.
pub fn paths(cx: &App) -> &[PathBuf] {
    cx.try_global::<RecentFiles>()
        .map_or(&[], |files| files.recent.paths())
}

pub fn add(path: PathBuf, cx: &mut App) {
    change(cx, |recent| recent.add(path));
}

pub fn remove(path: &Path, cx: &mut App) {
    change(cx, |recent| recent.remove(path));
}

pub fn clear(cx: &mut App) {
    change(cx, |recent| *recent = Recent::default());
}

fn change(cx: &mut App, edit: impl FnOnce(&mut Recent)) {
    let files = cx.global_mut::<RecentFiles>();
    let before = files.recent.clone();
    edit(&mut files.recent);
    if files.recent == before {
        return;
    }
    let saving = cx.spawn(async move |cx| {
        cx.background_executor().timer(SAVE_DELAY).await;
        cx.update(|cx| {
            save(cx);
            cx.global_mut::<RecentFiles>().saving = None;
        });
    });
    cx.global_mut::<RecentFiles>().saving = Some(saving);
    actions::set_menu_bar(cx);
}

fn save(cx: &App) {
    let files = cx.global::<RecentFiles>();
    if let Some(file) = &files.file
        && let Err(error) = files.recent.save(file)
    {
        eprintln!("memocho: {}: {error}", file.display());
    }
}
