use std::fs;
use std::path::{Path, PathBuf};

use gpui_kit::{Entity, TestAppContext, VisualTestContext};

use super::*;

struct Fixture {
    folder: tempfile::TempDir,
    workspace: Entity<Workspace>,
}

fn start(cx: &mut TestAppContext) -> (Fixture, &mut VisualTestContext) {
    // Saving and loading run on real threads and touch the real disk.
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        actions::bind_keys(cx);
    });
    let mut workspace = None;
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|cx| Workspace::new(window, cx));
        workspace = Some(view.clone());
        gpui_kit::base::Root::new(view, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    cx.run_until_parked();
    let fixture = Fixture {
        folder: tempfile::tempdir().unwrap(),
        workspace: workspace.unwrap(),
    };
    (fixture, cx)
}

impl Fixture {
    fn file(&self, name: &str, contents: impl AsRef<[u8]>) -> PathBuf {
        let path = self.folder.path().join(name);
        fs::write(&path, contents).unwrap();
        path
    }

    fn open(&self, paths: &[&Path], cx: &mut VisualTestContext) {
        let paths = paths.iter().map(|path| path.to_path_buf()).collect();
        self.workspace.update_in(cx, |workspace, window, cx| {
            workspace.open_paths(paths, window, cx).detach();
        });
        cx.run_until_parked();
    }

    /// Tab names, with `*` after the unsaved ones and `>` before the active one.
    fn tabs(&self, cx: &mut VisualTestContext) -> Vec<String> {
        self.workspace.read_with(cx, |workspace, _| {
            let tabs = workspace.documents.iter().enumerate();
            tabs.map(|(index, document)| {
                let active = if index == workspace.active { ">" } else { "" };
                let dirty = if document.dirty { "*" } else { "" };
                format!("{active}{}{dirty}", document.name())
            })
            .collect()
        })
    }
}

/// `secondary` stands for Cmd on macOS and Ctrl elsewhere.
fn press(cx: &mut VisualTestContext, keys: &str) {
    let key = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    cx.simulate_keystrokes(&keys.replace("secondary", key));
}

fn untitled(before: &str, after: &str) -> String {
    format!("{before}{}{after}", strings().untitled)
}

fn is_open(cx: &mut VisualTestContext) -> bool {
    cx.run_until_parked();
    !cx.windows().is_empty()
}

fn answer(cx: &mut VisualTestContext, button: &str) {
    cx.run_until_parked();
    assert!(cx.has_pending_prompt(), "nothing asked before {button:?}");
    cx.simulate_prompt_answer(button);
    cx.run_until_parked();
}

#[gpui_kit::test]
fn typing_marks_changes_and_undoing_clears_them(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    let path = f.file("a.txt", "hola");
    f.open(&[&path], cx);
    assert_eq!(f.tabs(cx), [">a.txt"]);
    cx.simulate_input("ñ");
    assert_eq!(f.tabs(cx), [">a.txt*"]);
    press(cx, "secondary-z");
    assert_eq!(f.tabs(cx), [">a.txt"]);
}

#[gpui_kit::test]
fn saving_keeps_bom_and_line_endings(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    let path = f.file("a.txt", "\u{FEFF}uno\r\ndos\r\n");
    f.open(&[&path], cx);
    cx.simulate_input("x");
    press(cx, "enter secondary-s");
    cx.run_until_parked();
    assert_eq!(f.tabs(cx), [">a.txt"]);
    let saved = fs::read_to_string(&path).unwrap();
    assert_eq!(saved, "\u{FEFF}x\r\nuno\r\ndos\r\n");
}

#[gpui_kit::test]
fn a_new_document_asks_for_a_name(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    cx.simulate_input("hola");
    press(cx, "secondary-s");
    cx.run_until_parked();
    cx.simulate_new_path_selection(|_| None);
    cx.run_until_parked();
    assert_eq!(f.tabs(cx), [untitled(">", "*")]);

    let path = f.folder.path().join("nueva.txt");
    press(cx, "secondary-s");
    cx.run_until_parked();
    cx.simulate_new_path_selection({
        let path = path.clone();
        move |_| Some(path)
    });
    cx.run_until_parked();
    assert_eq!(f.tabs(cx), [">nueva.txt"]);
    assert_eq!(fs::read(&path).unwrap(), b"hola");
}

#[gpui_kit::test]
fn closing_a_changed_tab_asks(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    let s = strings();
    let (a, b) = (f.file("a.txt", "a"), f.file("b.txt", "b"));
    f.open(&[&a, &b], cx);
    cx.simulate_input("x");
    assert_eq!(f.tabs(cx), ["a.txt", ">b.txt*"]);

    press(cx, "secondary-w");
    answer(cx, s.cancel);
    assert_eq!(f.tabs(cx), ["a.txt", ">b.txt*"]);
    assert_eq!(fs::read(&b).unwrap(), b"b");

    press(cx, "secondary-w");
    answer(cx, s.save);
    assert_eq!(f.tabs(cx), [">a.txt"]);
    assert_eq!(fs::read(&b).unwrap(), b"xb");

    cx.simulate_input("y");
    press(cx, "secondary-w");
    answer(cx, s.dont_save);
    assert_eq!(f.tabs(cx), [untitled(">", "")]);
    assert_eq!(fs::read(&a).unwrap(), b"a");

    // An empty document stays.
    press(cx, "secondary-w");
    assert_eq!(f.tabs(cx), [untitled(">", "")]);
    assert!(is_open(cx));
}

#[gpui_kit::test]
fn a_failed_save_keeps_the_text_and_the_window(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    let (f, cx) = start(cx);
    let s = strings();
    let path = f.file("a.txt", "a");
    f.open(&[&path], cx);
    cx.simulate_input("x");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();
    if fs::OpenOptions::new().write(true).open(&path).is_ok() {
        return; // Running as root.
    }
    assert!(!cx.simulate_close());
    answer(cx, s.save);
    answer(cx, s.accept);
    assert!(is_open(cx));
    assert_eq!(f.tabs(cx), [">a.txt*"]);
    assert_eq!(fs::read(&path).unwrap(), b"a");

    // And it can be asked again.
    assert!(!cx.simulate_close());
    answer(cx, s.dont_save);
    assert!(!is_open(cx));
}

#[gpui_kit::test]
fn closing_the_window_with_several_changes(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    let s = strings();
    let (a, b) = (f.file("a.txt", "a"), f.file("b.txt", "b"));
    f.open(&[&a, &b], cx);
    cx.simulate_input("x");
    press(cx, "secondary-1");
    cx.simulate_input("y");
    assert_eq!(f.tabs(cx), [">a.txt*", "b.txt*"]);

    assert!(!cx.simulate_close());
    answer(cx, s.cancel);
    assert!(is_open(cx));
    assert!(!cx.simulate_close());
    answer(cx, s.save_all);
    assert!(!is_open(cx));
    assert_eq!(fs::read(&a).unwrap(), b"ya");
    assert_eq!(fs::read(&b).unwrap(), b"xb");
}

#[gpui_kit::test]
fn an_unchanged_window_closes_right_away(cx: &mut TestAppContext) {
    let (_f, cx) = start(cx);
    assert!(cx.simulate_close());
    assert!(!cx.has_pending_prompt());
}

#[gpui_kit::test]
fn opening_an_open_file_shows_its_tab(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    let (a, b) = (f.file("a.txt", "a"), f.file("b.txt", "b"));
    let link = f.folder.path().join("link.txt");
    std::os::unix::fs::symlink(&a, &link).unwrap();
    f.open(&[&a, &b, &link], cx);
    assert_eq!(f.tabs(cx), [">a.txt", "b.txt"]);
}

#[gpui_kit::test]
fn saving_over_a_file_open_in_another_tab_is_refused(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    let (a, b) = (f.file("a.txt", "a"), f.file("b.txt", "b"));
    f.open(&[&a, &b], cx);
    press(cx, "secondary-shift-s");
    cx.run_until_parked();
    cx.simulate_new_path_selection({
        let a = a.clone();
        move |_| Some(a)
    });
    answer(cx, strings().accept);
    assert_eq!(f.tabs(cx), ["a.txt", ">b.txt"]);
    assert_eq!(fs::read(&a).unwrap(), b"a");
}

#[gpui_kit::test]
fn files_that_cannot_be_opened(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    let s = strings();
    let latin = f.file("latin.txt", b"a\xF1o");
    f.open(&[&latin], cx);
    answer(cx, s.accept);
    f.open(&[f.folder.path()], cx);
    answer(cx, s.accept);
    let freezing = f.file("freezing.txt", "日".repeat(1_000_000));
    f.open(&[&freezing], cx);
    answer(cx, s.accept);
    let slow = f.file("slow.txt", "a".repeat(30_000));
    f.open(&[&slow], cx);
    answer(cx, s.cancel);
    assert_eq!(f.tabs(cx), [untitled(">", "")]);
    f.open(&[&slow], cx);
    answer(cx, s.open_anyway);
    assert_eq!(f.tabs(cx), [">slow.txt"]);
}

#[gpui_kit::test]
fn a_missing_file_becomes_a_new_one(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    let path = f.folder.path().join("pendiente.txt");
    f.open(&[&path], cx);
    assert_eq!(f.tabs(cx), [">pendiente.txt"]);
    assert!(!path.exists());
    cx.simulate_input("x");
    press(cx, "secondary-s");
    cx.run_until_parked();
    assert_eq!(fs::read(&path).unwrap(), b"x");
}

#[gpui_kit::test]
fn tabs_zoom_and_wrap(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    let (a, b) = (f.file("a.txt", "a"), f.file("b.txt", "b"));
    f.open(&[&a, &b], cx);
    press(cx, "secondary-t");
    assert_eq!(f.tabs(cx), ["a.txt", "b.txt", &untitled(">", "")]);
    cx.simulate_keystrokes("ctrl-tab");
    assert_eq!(f.tabs(cx)[0], ">a.txt");
    cx.simulate_keystrokes("ctrl-shift-tab ctrl-shift-tab");
    assert_eq!(f.tabs(cx)[1], ">b.txt");
    f.workspace.update(cx, |w, cx| w.reorder(1, 0, cx));
    assert_eq!(f.tabs(cx)[..2], [">b.txt", "a.txt"]);

    let state = |f: &Fixture, cx: &mut VisualTestContext| {
        f.workspace
            .read_with(cx, |w, _| (w.active().zoom, w.active().wrap))
    };
    press(cx, "secondary-= secondary-= alt-z");
    assert_eq!(state(&f, cx), (120, true));
    press(cx, "secondary-0 secondary-- alt-z");
    assert_eq!(state(&f, cx), (90, false));
}

#[gpui_kit::test]
fn enter_keeps_the_indentation(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    cx.simulate_keystrokes("tab");
    cx.simulate_input("a");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("(b");
    let text = f
        .workspace
        .read_with(cx, |w, cx| w.active().editor.read(cx).text().to_string());
    assert_eq!(text, "\ta\n\t(b");
}
