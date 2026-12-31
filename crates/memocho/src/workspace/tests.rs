use std::fs;
use std::path::{Path, PathBuf};

use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use memocho_core::encoding::{SHIFT_JIS, UTF_16LE, WINDOWS_1252};
use memocho_core::{LineEnding, SearchMode};
use std::time::Duration;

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
        preferences::install(None, None, cx);
        recent::install(None, cx);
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
    let image = f.file("image.png", b"\x89PNG\r\n\x1A\n\0\0\0\rIHDR");
    f.open(&[&image], cx);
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

impl Fixture {
    /// Another launch with the same session folder; `cx` moves to its window.
    fn relaunch<'a>(&mut self, cx: &'a mut VisualTestContext) -> &'a mut VisualTestContext {
        let mut workspace = None;
        let window = cx.cx.add_window(|window, cx| {
            let view = cx.new(|cx| Workspace::new(window, cx));
            workspace = Some(view.clone());
            gpui_kit::base::Root::new(view, window, cx)
        });
        self.workspace = workspace.unwrap();
        let cx = VisualTestContext::from_window(window.into(), &cx.cx).into_mut();
        self.restore(cx);
        cx
    }

    fn restore(&self, cx: &mut VisualTestContext) {
        let session = Session::new(self.session());
        self.workspace.update_in(cx, |workspace, window, cx| {
            workspace.restore(session, window, cx).detach();
        });
        cx.run_until_parked();
    }

    fn session(&self) -> PathBuf {
        self.folder.path().join("state/session")
    }

    fn text(&self, cx: &mut VisualTestContext) -> String {
        self.workspace
            .read_with(cx, |w, cx| w.active().editor.read(cx).text().to_string())
    }

    fn on_disk(&self, cx: &mut VisualTestContext) -> OnDisk {
        self.workspace
            .update_in(cx, |w, window, cx| w.check_disk(window, cx));
        pass(cx, 1);
        self.workspace.read_with(cx, |w, _| w.active().on_disk)
    }
}

fn pass(cx: &mut VisualTestContext, seconds: u64) {
    cx.executor().advance_clock(Duration::from_secs(seconds));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_crash_loses_only_the_last_seconds(cx: &mut TestAppContext) {
    let (mut f, cx) = start(cx);
    f.restore(cx);
    let (a, b) = (f.file("a.txt", "a\r\n"), f.file("b.txt", "b"));
    f.open(&[&a, &b], cx);
    cx.simulate_input("sin guardar ");
    press(cx, "secondary-= alt-z");
    press(cx, "secondary-t");
    cx.simulate_input("nota suelta 日本");
    press(cx, "secondary-2");
    pass(cx, 8);
    // Typed after the last session save: this is what a crash loses.
    cx.simulate_input("tarde");

    let cx = f.relaunch(cx);
    assert_eq!(f.tabs(cx), ["a.txt", ">b.txt*", untitled("", "*").as_str()]);
    assert_eq!(f.text(cx), "sin guardar b");
    let (cursor, zoom, wrap) = f.workspace.read_with(cx, |w, cx| {
        let document = w.active();
        let cursor = document.editor.read(cx).cursor();
        (cursor, document.zoom, document.wrap)
    });
    assert_eq!((cursor, zoom, wrap), (12, 110, true));
    assert_eq!(fs::read(&b).unwrap(), b"b");

    press(cx, "secondary-s");
    cx.run_until_parked();
    assert_eq!(fs::read(&b).unwrap(), b"sin guardar b");
    press(cx, "secondary-3");
    assert_eq!(f.text(cx), "nota suelta 日本");
}

#[gpui_kit::test]
fn closing_with_a_session_keeps_everything_without_asking(cx: &mut TestAppContext) {
    let (mut f, cx) = start(cx);
    f.restore(cx);
    cx.simulate_input("pendiente");
    assert!(cx.simulate_close());
    assert!(!cx.has_pending_prompt());
    let cx = f.relaunch(cx);
    assert_eq!(f.tabs(cx), [untitled(">", "*")]);
    assert_eq!(f.text(cx), "pendiente");

    // A tab closed on purpose does not come back.
    press(cx, "secondary-w");
    answer(cx, strings().dont_save);
    assert!(cx.simulate_close());
    let cx = f.relaunch(cx);
    assert_eq!(f.tabs(cx), [untitled(">", "")]);
    assert_eq!(f.text(cx), "");
}

#[gpui_kit::test]
fn closing_asks_when_the_session_cannot_be_saved(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    f.restore(cx);
    // A file where the folder should go.
    fs::remove_dir_all(f.folder.path().join("state")).unwrap();
    f.file("state", "");
    cx.simulate_input("x");
    assert!(!cx.simulate_close());
    answer(cx, strings().cancel);
    assert!(is_open(cx));
}

#[gpui_kit::test]
fn a_damaged_session_is_kept_aside(cx: &mut TestAppContext) {
    let (mut f, cx) = start(cx);
    f.restore(cx);
    cx.simulate_input("valioso");
    assert!(cx.simulate_close());
    fs::write(f.session().join("session.json"), "{").unwrap();
    let cx = f.relaunch(cx);
    answer(cx, strings().accept);
    assert_eq!(f.tabs(cx), [untitled(">", "")]);
    let aside = f.folder.path().join("state/session-damaged-1");
    let texts = fs::read_dir(aside).unwrap();
    let mut texts = texts.map(|entry| fs::read(entry.unwrap().path()).unwrap());
    assert!(texts.any(|text| text == b"valioso"));
}

#[gpui_kit::test]
fn files_that_change_or_vanish_between_launches(cx: &mut TestAppContext) {
    let (mut f, cx) = start(cx);
    f.restore(cx);
    let paths = ["a.txt", "b.txt", "c.txt"].map(|name| f.file(name, name));
    f.open(&paths.each_ref().map(PathBuf::as_path), cx);
    cx.simulate_input("mío ");
    assert!(cx.simulate_close());
    fs::remove_file(&paths[0]).unwrap();
    fs::write(&paths[1], "nuevo").unwrap();
    fs::write(&paths[2], "ajeno").unwrap();

    let cx = f.relaunch(cx);
    pass(cx, 1);
    assert_eq!(f.tabs(cx), ["b.txt", ">c.txt*"]);
    assert_eq!(f.text(cx), "mío c.txt");
    assert_eq!(f.on_disk(cx), OnDisk::Changed);
    press(cx, "secondary-s");
    answer(cx, strings().cancel);
    assert_eq!(fs::read(&paths[2]).unwrap(), b"ajeno");
    press(cx, "secondary-s");
    answer(cx, strings().overwrite);
    assert_eq!(fs::read(&paths[2]).unwrap(), "mío c.txt".as_bytes());
    assert_eq!(f.tabs(cx), ["b.txt", ">c.txt"]);
    press(cx, "secondary-1");
    assert_eq!(f.text(cx), "nuevo");
}

#[gpui_kit::test]
fn changes_by_other_programs(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    let s = strings();
    let path = f.file("a.txt", "uno");
    f.open(&[&path], cx);
    assert!(matches!(f.on_disk(cx), OnDisk::Same(_)));
    fs::write(&path, "dos").unwrap();
    assert_eq!(f.on_disk(cx), OnDisk::Changed);
    press(cx, "secondary-shift-r");
    cx.run_until_parked();
    assert_eq!(
        (f.text(cx), f.tabs(cx)),
        ("dos".into(), vec![">a.txt".into()])
    );
    assert!(matches!(f.on_disk(cx), OnDisk::Same(_)));

    // With changes of our own it asks, and undo brings them back.
    cx.simulate_input("mi ");
    press(cx, "secondary-shift-r");
    answer(cx, s.cancel);
    assert_eq!(f.text(cx), "mi dos");
    press(cx, "secondary-shift-r");
    answer(cx, s.discard_and_reload);
    assert_eq!(
        (f.text(cx), f.tabs(cx)),
        ("dos".into(), vec![">a.txt".into()])
    );
    press(cx, "secondary-z");
    assert_eq!(
        (f.text(cx), f.tabs(cx)),
        ("mi dos".into(), vec![">a.txt*".into()])
    );

    fs::remove_file(&path).unwrap();
    assert_eq!(f.on_disk(cx), OnDisk::Missing);
    press(cx, "secondary-s");
    cx.run_until_parked();
    assert_eq!(fs::read(&path).unwrap(), b"mi dos");
    assert!(matches!(f.on_disk(cx), OnDisk::Same(_)));

    // A new document whose name someone else took meanwhile.
    let later = f.folder.path().join("later.txt");
    f.open(&[&later], cx);
    cx.simulate_input("x");
    fs::write(&later, "ajeno").unwrap();
    press(cx, "secondary-s");
    answer(cx, s.cancel);
    assert_eq!(fs::read(&later).unwrap(), b"ajeno");
}

#[gpui_kit::test]
fn other_encodings(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    let s = strings();
    let path = f.file("latin.txt", b"a\xF1o");
    f.open(&[&path], cx);
    assert_eq!(f.text(cx), "año");
    cx.simulate_input("ü");
    press(cx, "secondary-s");
    cx.run_until_parked();
    assert_eq!(fs::read(&path).unwrap(), b"\xFCa\xF1o");

    cx.simulate_input("日");
    press(cx, "secondary-s");
    answer(cx, s.cancel);
    assert_eq!(f.tabs(cx), [">latin.txt*"]);
    assert_eq!(fs::read(&path).unwrap(), b"\xFCa\xF1o");
    press(cx, "secondary-s");
    answer(cx, s.save_as_utf8);
    assert_eq!(f.tabs(cx), [">latin.txt"]);
    assert_eq!(fs::read(&path).unwrap(), "ü日año".as_bytes());

    let save_with = |f: &Fixture, encoding, bom, cx: &mut VisualTestContext| {
        f.workspace.update_in(cx, |w, window, cx| {
            w.save_with(w.active().id(), encoding, bom, window, cx);
        });
        cx.run_until_parked();
    };
    save_with(&f, UTF_16LE, true, cx);
    assert!(fs::read(&path).unwrap().starts_with(b"\xFF\xFE\xFC\0"));

    // Read the wrong way and then the right one.
    let japanese = f.file("sjis.txt", SHIFT_JIS.encode("日本").0);
    f.open(&[&japanese], cx);
    for (encoding, text) in [(WINDOWS_1252, "“ú–{"), (SHIFT_JIS, "日本")] {
        f.workspace.update_in(cx, |w, window, cx| {
            let read_as = disk::ReadAs::Encoding(encoding);
            w.reload(w.active().id(), read_as, window, cx);
        });
        cx.run_until_parked();
        assert_eq!(f.text(cx), text);
        assert!(!f.tabs(cx)[1].ends_with('*'));
    }
}

#[gpui_kit::test]
fn line_endings_and_reverting(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    let path = f.file("a.txt", "a\nb\n");
    f.open(&[&path], cx);
    let set = |f: &Fixture, line_ending, cx: &mut VisualTestContext| {
        f.workspace.update_in(cx, |w, _, cx| {
            w.set_line_ending(w.active().id(), line_ending, cx);
        });
    };
    set(&f, LineEnding::CrLf, cx);
    assert_eq!(f.tabs(cx), [">a.txt*"]);
    set(&f, LineEnding::Lf, cx);
    assert_eq!(f.tabs(cx), [">a.txt"]);
    set(&f, LineEnding::CrLf, cx);
    press(cx, "secondary-s");
    cx.run_until_parked();
    assert_eq!(f.tabs(cx), [">a.txt"]);
    assert_eq!(fs::read(&path).unwrap(), b"a\r\nb\r\n");

    set(&f, LineEnding::Cr, cx);
    cx.simulate_input("x");
    f.workspace.update_in(cx, |w, window, cx| {
        w.revert(w.active().id(), window, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        (f.text(cx), f.tabs(cx)),
        ("a\nb\n".into(), vec![">a.txt".into()])
    );
}

#[gpui_kit::test]
fn the_status_bar_counts_characters(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    cx.simulate_input("uno\nñandú😀");
    let position = |cx: &mut VisualTestContext| f.workspace.read_with(cx, |w, cx| w.position(cx));
    let s = strings();
    let at = |line, column| fill_in(&fill_in(s.position, line), column);
    assert_eq!(position(cx), at(2, 7));
    press(cx, "shift-left shift-left");
    let selected = fill_in(s.selected, 2);
    assert_eq!(position(cx), format!("{} {selected}", at(2, 5)));
}

#[gpui_kit::test]
fn commands_on_lines_undo_in_one_step(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    cx.simulate_input("uno\ndos tres\nfin");
    let steps = [
        // From the end of the text, where the cursor is.
        ("up home secondary-d", "uno\ndos tres\ndos tres\nfin"),
        (
            "shift-up shift-up secondary-j",
            "uno dos tres dos tres\nfin",
        ),
        ("alt-down", "fin\nuno dos tres dos tres"),
        ("alt-up", "uno dos tres dos tres\nfin"),
    ];
    for (keys, expected) in steps {
        let before = f.text(cx);
        press(cx, keys);
        assert_eq!(f.text(cx), expected, "{keys}");
        press(cx, "secondary-z");
        assert_eq!(f.text(cx), before, "undoing {keys}");
        press(cx, "secondary-shift-z");
        assert_eq!(f.text(cx), expected, "redoing {keys}");
    }
}

#[gpui_kit::test]
#[cfg(target_os = "linux")]
fn moving_words(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    cx.simulate_input("uno dos\ntres");
    press(cx, "up home alt-right");
    assert_eq!(f.text(cx), "dos uno\ntres");
    press(cx, "alt-right");
    assert_eq!(f.text(cx), "dos uno\ntres");
    press(cx, "alt-left");
    assert_eq!(f.text(cx), "uno dos\ntres");
}

#[gpui_kit::test]
fn the_date_replaces_the_selection(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    cx.simulate_input("x");
    press(cx, "secondary-a f5");
    let text = f.text(cx);
    assert!(text.contains(':') && !text.contains('x'), "{text}");
}

#[gpui_kit::test]
fn going_to_a_line(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    cx.simulate_input(&"línea\n".repeat(200));
    let keys = if cfg!(target_os = "macos") {
        "cmd-l"
    } else {
        "ctrl-g"
    };
    let line = |cx: &mut VisualTestContext| {
        f.workspace.read_with(cx, |w, cx| {
            let open = w.go_to_line.is_some();
            (open, w.active().editor.read(cx).cursor_position().line + 1)
        })
    };
    press(cx, keys);
    cx.simulate_input("150");
    press(cx, "enter");
    assert_eq!(line(cx), (false, 150));
    press(cx, keys);
    cx.simulate_input("999");
    press(cx, "enter");
    assert_eq!(line(cx), (true, 150));
    press(cx, "escape");
    assert_eq!(line(cx), (false, 150));
    // The editor has the keyboard again.
    cx.simulate_input("x");
    assert!(f.text(cx).contains("xlínea"));
}

#[gpui_kit::test]
fn recent_files(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    let (a, b) = (f.file("a.txt", "a"), f.file("b.txt", "b"));
    let missing = f.folder.path().join("c.txt");
    let recent = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|_, cx| recent::paths(cx).to_vec())
    };
    f.open(&[&a, &b, &missing], cx);
    assert_eq!(recent(cx), [b.clone(), a.clone()]);
    // It counts once it exists.
    cx.simulate_input("c");
    press(cx, "secondary-s");
    assert_eq!(recent(cx), [missing.clone(), b.clone(), a.clone()]);

    let open = |path: &Path, cx: &mut VisualTestContext| {
        cx.dispatch_action(OpenRecent(path.to_owned()));
        cx.run_until_parked();
    };
    open(&a, cx);
    assert_eq!(f.tabs(cx), [">a.txt", "b.txt", "c.txt"]);
    assert_eq!(recent(cx), [a.clone(), missing.clone(), b.clone()]);
    press(cx, "secondary-w");
    fs::remove_file(&a).unwrap();
    open(&a, cx);
    assert_eq!(f.tabs(cx), [">b.txt", "c.txt"]);
    assert_eq!(recent(cx), [missing, b]);
    cx.dispatch_action(ClearRecent);
    assert!(recent(cx).is_empty());
}

#[gpui_kit::test]
fn finding_and_replacing(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    cx.simulate_input("Uno dos uno\nuno");
    press(cx, "secondary-f");
    cx.run_until_parked();
    cx.simulate_input("uno");
    cx.run_until_parked();
    let matches = |cx: &mut VisualTestContext| {
        f.workspace.read_with(cx, |w, cx| {
            let session = w.active().editor.read(cx).search_session();
            (session.is_active(), session.matcher.len())
        })
    };
    assert_eq!(matches(cx), (true, 3));
    // Keys for lines do nothing to the text from here.
    let before = f.text(cx);
    press(cx, "secondary-d secondary-j");
    assert_eq!(f.text(cx), before);
    press(cx, "escape");
    assert!(!matches(cx).0);

    let next = if cfg!(target_os = "macos") {
        "cmd-g"
    } else {
        "f3"
    };
    press(cx, next);
    let selected = f.workspace.read_with(cx, |w, cx| {
        w.active().editor.read(cx).selected_text().to_string()
    });
    assert_eq!(selected.to_lowercase(), "uno");

    let count = f.workspace.update_in(cx, |w, window, cx| {
        w.active().editor.clone().update(cx, |editor, cx| {
            editor.replace_all_search_matches("x", window, cx)
        })
    });
    assert_eq!((count, f.text(cx).as_str()), (3, "x dos x\nx"));
    press(cx, "secondary-z");
    assert_eq!(f.text(cx), before);
}

#[gpui_kit::test]
fn finding_line_breaks(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    let path = f.file("a.txt", "uno\r\ndos\r\n\r\ntres\\n");
    f.open(&[&path], cx);
    let extended = if cfg!(target_os = "macos") {
        "cmd-alt-x"
    } else {
        "alt-x"
    };
    let found = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        f.workspace.read_with(cx, |w, cx| {
            let session = w.active().editor.read(cx).search_session();
            (w.find.mode, session.matcher.len())
        })
    };
    press(cx, "secondary-f");
    cx.run_until_parked();
    cx.simulate_input("\\n");
    assert_eq!(found(cx), (SearchMode::Normal, 1));
    press(cx, extended);
    assert_eq!(found(cx), (SearchMode::Extended, 3));
    // As the file has them.
    cx.simulate_input("\\r\\n\\r\\n");
    assert_eq!(found(cx), (SearchMode::Extended, 0));
    press(cx, "secondary-a");
    cx.simulate_input("\\r\\n\\r\\n");
    assert_eq!(found(cx), (SearchMode::Extended, 1));

    let replace = |with: &'static str, cx: &mut VisualTestContext| {
        f.workspace.update_in(cx, |w, window, cx| {
            let field = w.find.replacement.clone();
            field.update(cx, |field, cx| field.set_value(with, window, cx));
            w.replace_matches(true, window, cx);
        });
        cx.run_until_parked();
    };
    replace("\\t\\r\\n", cx);
    assert_eq!(f.text(cx), "uno\ndos\t\ntres\\n");
    press(cx, "escape secondary-s");
    cx.run_until_parked();
    assert_eq!(fs::read(&path).unwrap(), b"uno\r\ndos\t\r\ntres\\n");

    // Selected line breaks turn the mode on.
    f.workspace.update(cx, |w, cx| {
        w.find.mode = SearchMode::Normal;
        let editor = w.active().editor.clone();
        editor.update(cx, |editor, cx| editor.set_selected_range(2..5, cx));
    });
    press(cx, "secondary-f");
    assert_eq!(found(cx), (SearchMode::Extended, 1));
    let typed = f
        .workspace
        .read_with(cx, |w, cx| w.find.query.read(cx).value());
    assert_eq!(typed, "o\\nd");
}

#[gpui_kit::test]
fn the_search_goes_along_with_the_tabs(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    let (a, b) = (f.file("a.txt", "uno uno"), f.file("b.txt", "uno"));
    f.open(&[&a, &b], cx);
    let sessions = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        f.workspace.read_with(cx, |w, cx| {
            let sessions = w.documents.iter().map(|document| {
                let session = document.editor.read(cx).search_session();
                (session.is_active(), session.matcher.len())
            });
            sessions.collect::<Vec<_>>()
        })
    };
    press(cx, "secondary-f");
    cx.run_until_parked();
    cx.simulate_input("uno");
    assert_eq!(sessions(cx), [(false, 0), (true, 1)]);
    press(cx, "ctrl-tab");
    assert_eq!(sessions(cx), [(true, 2), (false, 1)]);
    // Closed, it can still go on in the other tab.
    f.workspace.update(cx, |w, cx| w.close_find(cx));
    press(cx, "ctrl-tab");
    f.workspace.update(cx, |w, cx| w.find(true, cx));
    assert_eq!(sessions(cx), [(false, 2), (false, 1)]);
    let selected = f.workspace.read_with(cx, |w, cx| {
        w.active().editor.read(cx).selected_text().to_string()
    });
    assert_eq!(selected, "uno");
}

#[gpui_kit::test]
fn an_invalid_expression_finds_nothing(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    cx.simulate_input("a(b");
    let search = |query: &'static str, cx: &mut VisualTestContext| {
        f.workspace.update_in(cx, |w, _, cx| {
            w.active().editor.clone().update(cx, |editor, cx| {
                editor.set_search_regex(true, cx);
                editor.set_search_query(query, true, cx);
                let matcher = &editor.search_session().matcher;
                (matcher.is_invalid(), matcher.len())
            })
        })
    };
    assert_eq!(search("a(", cx), (true, 0));
    assert_eq!(search("a.b", cx), (false, 1));
}

#[gpui_kit::test]
fn comparing_with_the_saved_text(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    let path = f.file("a.txt", "uno\ndos\n");
    f.open(&[&path], cx);
    let comparing = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        f.workspace.read_with(cx, |w, _| w.compare.is_some())
    };
    press(cx, "alt-d");
    assert!(!comparing(cx), "there are no changes");
    cx.simulate_input("cero\n");
    press(cx, "alt-d");
    assert!(comparing(cx));
    // Read only.
    cx.simulate_input("nada");
    assert_eq!(f.text(cx), "cero\nuno\ndos\n");
    press(cx, "escape");
    assert!(!comparing(cx));
    cx.simulate_input("x");
    assert_eq!(f.text(cx), "cero\nxuno\ndos\n");

    press(cx, "alt-d");
    assert!(comparing(cx));
    press(cx, "secondary-s");
    assert!(!comparing(cx), "saving leaves nothing to compare");
    assert_eq!(fs::read(&path).unwrap(), b"cero\nxuno\ndos\n");
}

#[gpui_kit::test]
fn the_preview_follows_the_text(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    let (note, readme) = (f.file("a.txt", "a"), f.file("LÉEME.MD", "# Hola"));
    f.open(&[&note], cx);
    let preview = |cx: &mut VisualTestContext| {
        f.workspace.read_with(cx, |w, _| {
            let preview = w.active().preview.as_ref();
            preview.map(|preview| preview.text.to_string())
        })
    };
    press(cx, "alt-p");
    assert_eq!(preview(cx), None);
    f.open(&[&readme], cx);
    press(cx, "alt-p");
    assert_eq!(preview(cx).as_deref(), Some("# Hola"));
    cx.simulate_input("x");
    pass(cx, 1);
    assert_eq!(preview(cx).as_deref(), Some("x# Hola"));
    press(cx, "alt-p");
    assert_eq!(preview(cx), None);

    let large = f.file("large.md", "línea\n".repeat(preview::MAX_BYTES / 6));
    f.open(&[&large], cx);
    press(cx, "alt-p");
    assert_eq!(preview(cx), None);
}

/// How long things take with large files. Run with `--ignored --nocapture`.
/// Background work counts here too, as tests have a single thread.
fn measure(
    what: &str,
    size: usize,
    cx: &mut VisualTestContext,
    run: impl FnOnce(&mut VisualTestContext),
) {
    let start = std::time::Instant::now();
    run(cx);
    cx.run_until_parked();
    eprintln!("{size} KB, {what}: {:.0?}", start.elapsed());
}

fn markdown(kilobytes: usize) -> String {
    let block = "## Título con *énfasis*\n\nPárrafo con `código` y [enlace](https://a.mx).\n\n- uno\n- dos\n\n";
    block.repeat(kilobytes * 1024 / block.len())
}

#[gpui_kit::test]
#[ignore = "a measurement"]
fn large_previews(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    for size in [64, 128, 256, 500] {
        let path = f.file(&format!("{size}.md"), markdown(size));
        f.open(&[&path], cx);
        measure("vista previa", size, cx, |cx| press(cx, "alt-p"));
        measure("un cuadro", size, cx, |cx| {
            cx.update(|window, _| window.refresh());
        });
        measure("escribir", size, cx, |cx| cx.simulate_input("x"));
        measure("actualizar", size, cx, |cx| pass(cx, 1));
    }
}

#[gpui_kit::test]
#[ignore = "a measurement"]
fn large_texts(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    for size in [5 * 1024, 10 * 1024] {
        let path = f.file(&format!("{size}.txt"), markdown(size));
        measure("abrir", size, cx, |cx| f.open(&[&path], cx));
        measure("escribir", size, cx, |cx| cx.simulate_input("x"));
        measure("comparar", size, cx, |cx| press(cx, "alt-d"));
        measure("cerrar", size, cx, |cx| press(cx, "alt-d"));
        let editor = f.workspace.read_with(cx, |w, _| w.active().editor.clone());
        measure("buscar", size, cx, |cx| {
            editor.update(cx, |e, cx| e.set_search_query("uno", true, cx));
        });
        measure("escribir buscando", size, cx, |cx| cx.simulate_input("x"));
        measure("reemplazar todo", size, cx, |cx| {
            editor.update_in(cx, |e, window, cx| {
                e.replace_all_search_matches("é", window, cx);
            });
        });
    }
}

fn change_settings(cx: &mut VisualTestContext, edit: impl FnOnce(&mut Settings)) {
    cx.update(|_, cx| preferences::change(cx, edit));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn settings_reach_the_open_documents(cx: &mut TestAppContext) {
    use memocho_core::{Indent, NewEncoding};
    let (f, cx) = start(cx);
    let old = f.file("a.txt", "hola");
    f.open(&[&old], cx);
    press(cx, "secondary-n");
    change_settings(cx, |s| {
        s.word_wrap = true;
        s.line_ending = LineEnding::CrLf;
        s.encoding = NewEncoding::Utf16Le;
        s.indent = Indent::Spaces(2);
        s.line_numbers = true;
        s.highlight_line = true;
    });
    f.workspace.read_with(cx, |w, _| {
        assert!(w.documents.iter().all(|d| d.wrap && !d.dirty));
        // The file keeps its own format.
        assert_eq!(w.documents[0].format, Format::default());
        let format = w.documents[1].format;
        assert_eq!((format.encoding, format.bom), (UTF_16LE, true));
        assert_eq!(format.line_ending, LineEnding::CrLf);
    });
    press(cx, "tab");
    assert_eq!(f.text(cx), "  ");
    press(cx, "secondary-n");
    f.workspace.read_with(cx, |w, _| {
        assert!(w.active().wrap);
        assert_eq!(w.active().format.encoding, UTF_16LE);
    });
}

#[gpui_kit::test]
fn the_look_follows_the_settings(cx: &mut TestAppContext) {
    use memocho_core::{Accent, Theme};
    let (_f, cx) = start(cx);
    let look = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let theme = cx.theme();
            (
                theme.is_dark(),
                theme.primary,
                theme.mono_font_family.clone(),
            )
        })
    };
    let font = look(cx).2;
    let red: gpui_kit::Hsla = gpui_kit::rgb(0xFF0000).into();
    change_settings(cx, |s| {
        s.theme = Theme::Dark;
        s.accent = Accent::Color(0xFF0000);
        s.font = Some("No such font".into());
    });
    assert_eq!(look(cx), (true, red, font));
    change_settings(cx, |s| s.theme = Theme::Light);
    assert!(!look(cx).0);
}

#[gpui_kit::test]
fn the_settings_take_the_place_of_the_text(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    let open = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        f.workspace.read_with(cx, |w, _| w.settings.is_some())
    };
    press(cx, "secondary-,");
    assert!(open(cx));
    cx.simulate_input("nada");
    press(cx, "f5");
    assert_eq!(f.text(cx), "");
    // Every page can be drawn, also with the address of another search engine.
    change_settings(cx, |s| s.search_engine = memocho_core::SearchEngine::Custom);
    for page_ix in 0..4 {
        f.workspace.update(cx, |w, cx| {
            let state = w.settings.as_ref().unwrap().state();
            state.update(cx, |state, cx| {
                let index = gpui_kit::component::setting::SelectIndex {
                    page_ix,
                    group_ix: None,
                };
                state.set_selected_index(index, cx);
            });
        });
        cx.run_until_parked();
    }
    press(cx, "escape");
    assert!(!open(cx));
    cx.simulate_input("hola");
    assert_eq!(f.text(cx), "hola");
}

#[gpui_kit::test]
fn without_recovery_nothing_is_kept_and_closing_asks(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    f.restore(cx);
    cx.simulate_input("hola");
    pass(cx, 8);
    let stored = || Session::new(f.session()).restore().unwrap();
    assert_eq!(stored().session.unwrap().tabs.len(), 1);
    change_settings(cx, |s| s.recovery = false);
    pass(cx, 8);
    assert!(
        stored()
            .session
            .is_none_or(|session| session.tabs.is_empty())
    );
    assert_eq!(f.text(cx), "hola");
    cx.simulate_close();
    answer(cx, strings().cancel);
    assert!(is_open(cx));

    change_settings(cx, |s| s.recovery = true);
    pass(cx, 8);
    assert_eq!(stored().session.unwrap().tabs.len(), 1);
}

#[gpui_kit::test]
fn searching_the_web_for_the_selection(cx: &mut TestAppContext) {
    let (_f, cx) = start(cx);
    cx.simulate_input("¿qué & cómo?");
    let keys = if cfg!(target_os = "macos") {
        "cmd-shift-e"
    } else {
        "ctrl-e"
    };
    press(cx, keys);
    assert_eq!(cx.opened_url(), None);
    press(cx, "secondary-a");
    press(cx, keys);
    let address = "https://duckduckgo.com/?q=%C2%BFqu%C3%A9+%26+c%C3%B3mo%3F";
    assert_eq!(cx.opened_url().as_deref(), Some(address));
}

// On macOS the menu belongs to the system.
#[cfg(target_os = "linux")]
#[gpui_kit::test]
fn searching_the_web_with_a_right_click(cx: &mut TestAppContext) {
    let (_f, cx) = start(cx);
    cx.simulate_input("hola hola hola");
    let last_item = |cx: &mut VisualTestContext| {
        let position = gpui_kit::point(px(60.), px(50.));
        let button = gpui_kit::MouseButton::Right;
        cx.simulate_mouse_down(position, button, gpui_kit::Modifiers::default());
        cx.simulate_mouse_up(position, button, gpui_kit::Modifiers::default());
        cx.run_until_parked();
        press(cx, "up");
        press(cx, "enter");
        cx.run_until_parked();
    };
    // Without a selection the last one is another: it selects everything.
    last_item(cx);
    assert_eq!(cx.opened_url(), None);
    last_item(cx);
    let address = "https://duckduckgo.com/?q=hola+hola+hola";
    assert_eq!(cx.opened_url().as_deref(), Some(address));
}

#[gpui_kit::test]
fn renaming_the_file(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    let (a, b) = (f.file("a.md", "a"), f.file("b.txt", "b"));
    f.open(&[&b, &a], cx);
    cx.simulate_input("x");
    press(cx, "alt-p");
    let bar = |cx: &mut VisualTestContext| f.workspace.read_with(cx, |w, _| w.rename.is_some());
    press(cx, "f2");
    cx.run_until_parked();
    // Only the name was selected, not the extension.
    cx.simulate_input("b");
    press(cx, "backspace");
    cx.simulate_input("ñ");
    press(cx, "enter");
    assert!(!bar(cx));
    assert_eq!(f.tabs(cx), ["b.txt", ">ñ.md*"]);
    assert!(!a.exists());
    press(cx, "secondary-s");
    cx.run_until_parked();
    assert_eq!(fs::read(f.folder.path().join("ñ.md")).unwrap(), b"xa");
    assert!(!a.exists());

    let rename = |name: &'static str, cx: &mut VisualTestContext| {
        f.workspace.update_in(cx, |w, window, cx| {
            let id = w.active().id();
            w.try_rename(id, name, window, cx)
        })
    };
    let s = strings();
    f.file("otro.txt", "otro");
    assert_eq!(rename("b.txt", cx), Err(s.already_open_elsewhere.into()));
    assert_eq!(rename("otro.txt", cx), Err(s.name_taken.into()));
    assert_eq!(rename("a/b", cx), Err(s.invalid_name.into()));
    assert_eq!(rename("..", cx), Err(s.invalid_name.into()));
    assert_eq!(rename("ñ.txt", cx), Ok(()));
    assert!(
        f.workspace
            .read_with(cx, |w, _| w.active().preview.is_none())
    );
    assert_eq!(
        f.on_disk(cx),
        OnDisk::Same(f.workspace.read_with(cx, |w, _| w.active().stamp))
    );
    press(cx, "f2");
    assert!(bar(cx));
    press(cx, "escape");
    assert!(!bar(cx));
}

#[gpui_kit::test]
fn closing_several_tabs(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    let paths = ["a", "b", "c", "d"].map(|name| f.file(name, name));
    f.open(&paths.each_ref().map(PathBuf::as_path), cx);
    press(cx, "secondary-3");
    cx.simulate_input("x");
    press(cx, "secondary-2");
    assert_eq!(f.tabs(cx), ["a", ">b", "c*", "d"]);
    let close = |names: &[&str], cx: &mut VisualTestContext| {
        f.workspace.update_in(cx, |w, window, cx| {
            let ids = w.documents.iter().filter(|d| names.contains(&&*d.name()));
            let ids = ids.map(Document::id).collect();
            w.close_tabs(ids, window, cx);
        });
        cx.run_until_parked();
    };
    close(&["c", "d"], cx);
    answer(cx, strings().cancel);
    assert_eq!(f.tabs(cx), ["a", "b", ">c*", "d"]);
    close(&["a", "b", "d"], cx);
    assert_eq!(f.tabs(cx), [">c*"]);
    f.open(&[&paths[0]], cx);
    close(&["a", "c"], cx);
    answer(cx, strings().save);
    assert_eq!(f.tabs(cx), [untitled(">", "")]);
    assert_eq!(fs::read(&paths[2]).unwrap(), b"xc");
}

/// Launches as `main` does.
fn launch(cx: &mut TestAppContext, session: &Path, paths: &[&Path]) {
    cx.update(|cx| {
        windows::install(Some(session.to_owned()), cx);
        windows::open_previous(cx).detach();
    });
    cx.run_until_parked();
    receive(cx, paths, true);
}

fn receive(cx: &mut TestAppContext, paths: &[&Path], launching: bool) {
    let paths = paths.iter().map(|path| path.to_path_buf()).collect();
    cx.update(|cx| windows::receive(paths, launching, cx));
    cx.run_until_parked();
}

/// The texts of the active tab of each window.
fn shown(cx: &mut TestAppContext) -> Vec<String> {
    let mut texts: Vec<_> = windows_of(cx)
        .into_iter()
        .map(|(_, workspace)| {
            workspace.read_with(cx, |w, cx| w.active().editor.read(cx).text().to_string())
        })
        .collect();
    texts.sort();
    texts
}

fn windows_of(cx: &mut TestAppContext) -> Vec<(gpui_kit::AnyWindowHandle, Entity<Workspace>)> {
    cx.update(windows::all)
}

fn setup(cx: &mut TestAppContext) -> tempfile::TempDir {
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        preferences::install(None, None, cx);
        recent::install(None, cx);
        actions::bind_keys(cx);
    });
    tempfile::tempdir().unwrap()
}

#[gpui_kit::test]
fn each_window_keeps_its_session(cx: &mut TestAppContext) {
    let folder = setup(cx);
    let session = folder.path().join("session");
    let [a, b] = ["a.txt", "b.txt"].map(|name| {
        let path = folder.path().join(name);
        fs::write(&path, name).unwrap();
        path
    });
    launch(cx, &session, &[&a]);
    assert_eq!(shown(cx), ["a.txt"]);
    cx.update(|cx| windows::open(vec![b.clone()], cx).detach());
    cx.run_until_parked();
    assert_eq!(shown(cx), ["a.txt", "b.txt"]);

    // A file that is open in the other window stays there.
    receive(cx, &[&a], false);
    let (window, workspace) = windows_of(cx).remove(1);
    window
        .update(cx, |_, window, cx| {
            workspace.update(cx, |w, cx| {
                w.open_paths(vec![a.clone(), b.clone()], window, cx)
            })
        })
        .unwrap()
        .detach();
    cx.run_until_parked();
    let tabs = windows_of(cx)
        .into_iter()
        .map(|(_, workspace)| workspace.read_with(cx, |w, _| w.documents.len()));
    assert_eq!(tabs.collect::<Vec<_>>(), [1, 1]);

    // Quitting keeps both.
    cx.update(windows::quit);
    cx.run_until_parked();
    assert!(cx.windows().is_empty());
    assert!(folder.path().join("session-2").exists());
    launch(cx, &session, &[]);
    assert_eq!(shown(cx), ["a.txt", "b.txt"]);

    // Closing just one is for good.
    let (window, workspace) = windows_of(cx).remove(0);
    let gone = workspace.read_with(cx, |w, cx| w.active().editor.read(cx).text().to_string());
    window
        .update(cx, |_, window, cx| {
            workspace.update(cx, |w, cx| w.close_window(window, cx));
        })
        .unwrap();
    cx.run_until_parked();
    let left = shown(cx);
    assert_eq!(left.len(), 1);
    assert_ne!(left[0], gone);
    cx.update(windows::quit);
    cx.run_until_parked();
    launch(cx, &session, &[]);
    assert_eq!(shown(cx), left);
}

#[gpui_kit::test]
fn closing_one_window_of_several_asks(cx: &mut TestAppContext) {
    let folder = setup(cx);
    let session = folder.path().join("session");
    launch(cx, &session, &[]);
    cx.update(|cx| windows::open(Vec::new(), cx).detach());
    cx.run_until_parked();
    let close = |index: usize, cx: &mut TestAppContext| {
        let (window, workspace) = windows_of(cx).remove(index);
        window
            .update(cx, |_, window, cx| {
                workspace.update(cx, |w, cx| {
                    let editor = w.active().editor.clone();
                    editor.update(cx, |editor, cx| editor.replace("x", window, cx));
                });
            })
            .unwrap();
        cx.run_until_parked();
        window
            .update(cx, |_, window, cx| {
                workspace.update(cx, |w, cx| w.close_window(window, cx));
            })
            .unwrap();
        cx.run_until_parked();
    };
    close(1, cx);
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer(strings().cancel);
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 2);
    close(1, cx);
    cx.simulate_prompt_answer(strings().dont_save);
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1);
    // The last one keeps everything.
    close(0, cx);
    assert!(!cx.has_pending_prompt());
    launch(cx, &session, &[]);
    assert_eq!(shown(cx), ["x"]);
}

#[gpui_kit::test]
fn files_from_outside_in_a_new_window(cx: &mut TestAppContext) {
    let folder = setup(cx);
    let [a, b, c] = ["a.txt", "b.txt", "c.txt"].map(|name| {
        let path = folder.path().join(name);
        fs::write(&path, name).unwrap();
        path
    });
    launch(cx, &folder.path().join("session"), &[&a]);
    receive(cx, &[&b], false);
    assert_eq!(shown(cx), ["b.txt"], "a tab of the only window");
    cx.update(|cx| preferences::change(cx, |s| s.new_window = true));
    receive(cx, &[&c], false);
    assert_eq!(shown(cx), ["b.txt", "c.txt"]);
    receive(cx, &[&a], false);
    assert_eq!(shown(cx), ["a.txt", "c.txt"], "it was already open");
}

#[gpui_kit::test]
fn typing_in_several_places(cx: &mut TestAppContext) {
    let (f, cx) = start(cx);
    let file = f.file("a.txt", "uno\ndos\ntres\n");
    f.open(&[&file], cx);
    let click = |row: usize, modifiers, cx: &mut VisualTestContext| {
        let position = f.workspace.read_with(cx, |w, cx| {
            let start = [0, 4, 8][row];
            let bounds = w.active().editor.read(cx).range_to_bounds(&(start..start));
            bounds.unwrap().center()
        });
        cx.simulate_click(position, modifiers);
    };
    let alt = gpui_kit::Modifiers::alt();
    click(0, gpui_kit::Modifiers::default(), cx);
    click(1, alt, cx);
    click(2, alt, cx);
    cx.simulate_input("- ");
    assert_eq!(f.text(cx), "- uno\n- dos\n- tres\n");
    // A single step to undo.
    press(cx, "secondary-z");
    assert_eq!(f.text(cx), "uno\ndos\ntres\n");
    cx.simulate_input("+");
    press(cx, "escape");
    cx.simulate_input("!");
    assert_eq!(f.text(cx).matches('!').count(), 1);
}
