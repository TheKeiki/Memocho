//! Memocho, a small notepad.
//!
//! `memocho [--tint 0..1] [FILE]...`

mod actions;
mod clock;
mod document;
mod encodings;
mod instance;
mod platform;
mod prompt;
mod strings;
mod watch;
mod workspace;

use std::path::PathBuf;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui_kit::component::{Theme, TitleBar};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, Window, WindowBounds, WindowDecorations, WindowOptions, px, size,
    transparent_black,
};

use instance::Launch;
use memocho_core::Session;
use workspace::Workspace;

const APP_ID: &str = "io.github.TheKeiki.Memocho";

/// Follows the system's light or dark mode and leaves a single tinted surface.
///
/// GPUI Kit's window root always paints the theme background, so the tint has
/// to live there; every surface above it must be see-through.
fn apply_theme(tint: f32, window: &mut Window, cx: &mut App) {
    Theme::sync_system_appearance(Some(window), cx);
    Theme::update(cx, |theme| {
        theme.background = theme.background.opacity(tint);
        theme.title_bar = transparent_black();
        theme.tab_bar = transparent_black();
        theme.tab_active = theme.foreground.opacity(0.08);
    });
}

struct Arguments {
    tint: f32,
    paths: Vec<PathBuf>,
}

fn arguments() -> Option<Arguments> {
    let mut tint = platform::default_tint();
    let mut paths = Vec::new();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--tint" {
            tint = args.next()?.to_str()?.parse().ok()?;
            if !(0.0..=1.0).contains(&tint) {
                return None;
            }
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
    let session = match instance::launch(APP_ID, &paths) {
        Ok(Launch::HandedOver) => return,
        Ok(Launch::Primary(primary)) => {
            primary.listen(requests.clone());
            platform::session_folder(APP_ID)
        }
        // Better a second window than none, but it must not touch the session,
        // which may belong to another process.
        Err(error) => {
            eprintln!("memocho: {error}");
            None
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
        gpui_kit::component::set_locale(strings::strings().language);
        prompt::install(cx);
        actions::bind_keys(cx);
        actions::set_menu_bar(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(960.), px(640.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_background: platform::window_background(tint),
            window_decorations: Some(WindowDecorations::Client),
            window_min_size: Some(size(px(360.), px(240.))),
            app_id: Some(APP_ID.to_owned()),
            ..TitleBar::window_options()
        };
        let opened = gpui_kit::open_window(options, cx, move |window, cx| {
            apply_theme(tint, window, cx);
            window
                .observe_window_appearance(move |window, cx| apply_theme(tint, window, cx))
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
