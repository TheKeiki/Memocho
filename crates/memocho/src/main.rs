//! Memocho, a small notepad.
//!
//! `memocho [--tint 0..1] [FILE]...`

mod actions;
mod clock;
mod document;
mod encodings;
mod instance;
mod platform;
mod preferences;
mod prompt;
mod recent;
mod strings;
mod watch;
mod workspace;

use std::path::PathBuf;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui_kit::component::TitleBar;
use gpui_kit::prelude::*;
use gpui_kit::{Bounds, WindowBounds, WindowDecorations, WindowOptions, px, size};

use instance::Launch;
use memocho_core::Session;
use workspace::Workspace;

const APP_ID: &str = "io.github.TheKeiki.Memocho";

struct Arguments {
    tint: Option<f32>,
    paths: Vec<PathBuf>,
}

fn arguments() -> Option<Arguments> {
    let mut tint = None;
    let mut paths = Vec::new();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--tint" {
            let value = args.next()?.to_str()?.parse().ok()?;
            if !(0.0..=1.0).contains(&value) {
                return None;
            }
            tint = Some(value);
        } else if arg == "--" {
            paths.extend(args.by_ref().map(PathBuf::from));
        } else {
            paths.push(arg.into());
        }
    }
    // Another process may do the opening, from another folder.
    let paths = paths
        .into_iter()
        .map(|path| std::path::absolute(&path).unwrap_or(path))
        .collect();
    Some(Arguments { tint, paths })
}

fn main() {
    let Some(Arguments { tint, paths }) = arguments() else {
        eprintln!("memocho [--tint 0..1] [FILE]...");
        std::process::exit(2);
    };
    let (requests, mut incoming) = mpsc::unbounded::<Vec<PathBuf>>();
    let (session, recent) = match instance::launch(APP_ID, &paths) {
        Ok(Launch::HandedOver) => return,
        Ok(Launch::Primary(primary)) => {
            primary.listen(requests.clone());
            (
                platform::session_folder(APP_ID),
                platform::recent_file(APP_ID),
            )
        }
        // Better a second window than none, but it must not touch the session
        // or the recent files, which may belong to another process.
        Err(error) => {
            eprintln!("memocho: {error}");
            (None, None)
        }
    };

    let app = gpui_kit::application().with_assets(gpui_kit::assets::Assets);
    // Files opened from Finder.
    app.on_open_urls(move |urls| {
        let paths = urls
            .iter()
            .filter_map(|url| url::Url::parse(url).ok()?.to_file_path().ok())
            .collect();
        requests.unbounded_send(paths).ok();
    });
    app.run(move |cx| {
        gpui_kit::init(cx);
        preferences::install(platform::settings_file(APP_ID), tint, cx);
        recent::install(recent, cx);
        prompt::install(cx);
        actions::bind_keys(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(960.), px(640.)), cx);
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
                    cx.update(|cx| cx.quit());
                    return;
                }
            };
            let restored = window.update(cx, |_, window, cx| {
                workspace.update(cx, |workspace, cx| {
                    workspace.watch(window, cx);
                    preferences::show_notice(window, cx);
                    session.map(|folder| workspace.restore(Session::new(folder), window, cx))
                })
            });
            if let Ok(Some(restored)) = restored {
                restored.await;
            }
            let mut request = Some(paths);
            while let Some(paths) = request {
                let shown = window.update(cx, |_, window, cx| {
                    window.activate_window();
                    workspace.update(cx, |workspace, cx| {
                        workspace.open_paths(paths, window, cx).detach();
                    });
                });
                if shown.is_err() {
                    break;
                }
                request = incoming.next().await;
            }
        })
        .detach();
    });
}
