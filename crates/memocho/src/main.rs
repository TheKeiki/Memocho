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
mod windows;
mod workspace;

use std::path::PathBuf;

use futures::StreamExt as _;
use futures::channel::mpsc;

use instance::Launch;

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
        windows::install(session, cx);
        let opened = windows::open_previous(cx);
        cx.spawn(async move |cx| {
            if !opened.await {
                cx.update(|cx| cx.quit());
                return;
            }
            cx.update(|cx| windows::receive(paths, true, cx));
            while let Some(paths) = incoming.next().await {
                cx.update(|cx| windows::receive(paths, false, cx));
            }
        })
        .detach();
    });
}
