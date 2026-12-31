//! Phase 0 technical spike: custom title bar, tabs and the GPUI Kit editor.
//!
//! `memocho [--tint 0..1] [FILE]` opens the test window. `memocho --bench FILE`
//! scrolls and types on its own, prints timings and quits.

mod platform;
mod stats;
mod strings;

use std::time::{Duration, Instant};

use gpui_kit::component::input::{Editor, EditorState};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{ActiveTheme as _, Theme, TitleBar};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, Context, Entity, Pixels, SharedString, Window, WindowBounds, WindowDecorations,
    WindowOptions, canvas, div, fill, point, px, size, transparent_black,
};

use stats::summarize;
use strings::strings;

const APP_ID: &str = "io.github.TheKeiki.Memocho";
const BENCH_FRAMES: usize = 300;
/// Slow files stop here instead of finishing every frame.
const BENCH_BUDGET: Duration = Duration::from_secs(6);

struct Document {
    title: SharedString,
    editor: Entity<EditorState>,
}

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

struct Workspace {
    documents: Vec<Document>,
    active: usize,
}

impl Workspace {
    fn new(texts: Vec<(String, String)>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let documents = texts
            .into_iter()
            .map(|(title, text)| Document {
                title: title.into(),
                editor: cx.new(|cx| {
                    let mut state = EditorState::new(window, cx).default_value(text);
                    state.set_soft_wrap(false, window, cx);
                    // The gutter needs an opaque fill to hide text scrolled
                    // under it, which would show as a band over the tint.
                    state.line_number(false)
                }),
            })
            .collect();
        let this = Self {
            documents,
            active: 0,
        };
        this.focus_active(window, cx);
        this
    }

    fn focus_active(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.documents[self.active]
            .editor
            .update(cx, |editor, cx| editor.focus(window, cx));
    }

    fn activate(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.active = index;
        self.focus_active(window, cx);
        cx.notify();
    }

    fn reorder(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let active = self.documents[self.active].editor.entity_id();
        let document = self.documents.remove(from);
        self.documents.insert(to, document);
        self.active = self
            .documents
            .iter()
            .position(|d| d.editor.entity_id() == active)
            .unwrap_or(0);
        cx.notify();
    }
}

/// Vertical lines one physical pixel wide. They turn into flat grey if the
/// compositor resamples the window, which makes blurry scaling obvious.
fn pixel_pattern() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |bounds: Bounds<Pixels>, _, window: &mut Window, cx: &mut App| {
            let scale = window.scale_factor();
            let color = cx.theme().foreground;
            let left = (f32::from(bounds.left()) * scale).round();
            let columns = (f32::from(bounds.size.width) * scale) as usize;
            for column in (0..columns).step_by(2) {
                let origin = point(px((left + column as f32) / scale), bounds.top());
                let line = Bounds::new(origin, size(px(1.0 / scale), bounds.size.height));
                window.paint_quad(fill(line, color));
            }
        },
    )
    .w(px(80.))
    .h(px(12.))
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = strings();
        let viewport = window.viewport_size();
        let status = format!(
            "{} {:.0} %  ·  {} {:.0}×{:.0}",
            s.scale,
            window.scale_factor() * 100.0,
            s.window,
            f32::from(viewport.width),
            f32::from(viewport.height),
        );
        let this = cx.entity().downgrade();
        let on_reorder = move |from: usize, to: usize, _: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| this.reorder(from, to, cx)).ok();
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .text_color(cx.theme().foreground)
            .child(
                TitleBar::new().bg(transparent_black()).child(
                    TabBar::new("tabs")
                        .selected_index(self.active)
                        .on_click(cx.listener(|this, index: &usize, window, cx| {
                            this.activate(*index, window, cx);
                        }))
                        .on_reorder(on_reorder)
                        .children(
                            self.documents
                                .iter()
                                .map(|d| Tab::new().label(d.title.clone())),
                        ),
                ),
            )
            .child(
                div().flex_1().min_h_0().child(
                    Editor::new(&self.documents[self.active].editor)
                        .appearance(false)
                        .bordered(false)
                        .size_full(),
                ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(24.))
                    .px_3()
                    .text_xs()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(status)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(s.pixel_pattern)
                            .child(pixel_pattern()),
                    ),
            )
    }
}

/// One measured pass: `step` runs once per frame until `BENCH_FRAMES` frames or
/// `BENCH_BUDGET`, whichever comes first.
#[derive(Default)]
struct Pass {
    work: Vec<Duration>,
    frames: Vec<Duration>,
    last: Option<Instant>,
}

impl Pass {
    fn report(&self, name: &str) {
        for (kind, samples) in [("update", &self.work), ("frame", &self.frames)] {
            if let Some(s) = summarize(samples) {
                println!(
                    "{name:<7} {kind:<7} n={:<4} p50={:>7.2} ms  p95={:>7.2} ms  max={:>7.2} ms",
                    s.count, s.p50_ms, s.p95_ms, s.max_ms
                );
            }
        }
    }
}

type Step = fn(usize, &mut EditorState, &mut Window, &mut Context<EditorState>);

fn scroll_step(_: usize, editor: &mut EditorState, _: &mut Window, cx: &mut Context<EditorState>) {
    editor.scroll_by_y_f64(-400.0, cx);
}

fn type_step(
    n: usize,
    editor: &mut EditorState,
    window: &mut Window,
    cx: &mut Context<EditorState>,
) {
    let text = ["a", "ñ", "日", " "][n % 4];
    editor.insert(text, window, cx);
}

fn run_pass(
    mut pass: Pass,
    queue: &'static [(&'static str, Step)],
    editor: Entity<EditorState>,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(((name, step), rest)) = queue.split_first() else {
        cx.quit();
        return;
    };
    let now = Instant::now();
    if let Some(last) = pass.last.replace(now) {
        pass.frames.push(now - last);
    }
    let over_budget = pass.frames.iter().sum::<Duration>() > BENCH_BUDGET;
    let next = if pass.work.len() == BENCH_FRAMES || over_budget {
        pass.report(name);
        pass = Pass::default();
        rest
    } else {
        let n = pass.work.len();
        editor.update(cx, |editor, cx| step(n, editor, window, cx));
        pass.work.push(now.elapsed());
        queue
    };
    window.on_next_frame(move |window, cx| run_pass(pass, next, editor, window, cx));
    window.refresh();
}

fn main() {
    let started = Instant::now();
    let mut args: Vec<_> = std::env::args_os().skip(1).collect();
    let bench = args.first().is_some_and(|arg| arg == "--bench");
    if bench {
        args.remove(0);
    }
    let mut tint = platform::default_tint();
    if args.first().is_some_and(|arg| arg == "--tint") {
        args.remove(0);
        let value = (!args.is_empty()).then(|| args.remove(0));
        match value.and_then(|v| v.to_str()?.parse::<f32>().ok()) {
            Some(value) if (0.0..=1.0).contains(&value) => tint = value,
            _ => {
                eprintln!("--tint 0..1");
                std::process::exit(2);
            }
        }
    }

    let s = strings();
    let mut texts = vec![
        (s.untitled.to_owned(), s.sample.to_owned()),
        (format!("2 · {}", s.untitled), String::new()),
    ];
    if let Some(path) = args.first() {
        match std::fs::read_to_string(path) {
            Ok(text) => texts.insert(0, (path.to_string_lossy().into_owned(), text)),
            Err(error) => {
                eprintln!("{}: {error}", path.to_string_lossy());
                std::process::exit(1);
            }
        }
    }

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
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
                app_id: Some(APP_ID.to_owned()),
                ..TitleBar::window_options()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                apply_theme(tint, window, cx);
                window
                    .observe_window_appearance(move |window, cx| apply_theme(tint, window, cx))
                    .detach();
                let workspace = cx.new(|cx| Workspace::new(texts, window, cx));
                if bench {
                    let editor = workspace.read(cx).documents[0].editor.clone();
                    // The second frame callback runs after the first full draw.
                    window.on_next_frame(move |window, _| {
                        window.on_next_frame(move |window, cx| {
                            println!("open    {:.0} ms", started.elapsed().as_secs_f64() * 1000.0);
                            const QUEUE: &[(&str, Step)] =
                                &[("scroll", scroll_step), ("type", type_step)];
                            run_pass(Pass::default(), QUEUE, editor, window, cx);
                        });
                        window.refresh();
                    });
                }
                workspace
            })
            .detach_and_log_err(cx);
        });
}
