//! Killing the process at any moment of a save leaves a whole file.

use std::process::{Command, Stdio};
use std::time::Duration;
use std::{env, fs, thread};

use memocho_core::{Format, load, save};

const TARGET: &str = "MEMOCHO_TEST_SAVE_FOREVER";
const LINES: usize = 40_000;

fn contents(letter: char) -> String {
    format!("{letter}{letter}{letter}{letter} una línea cualquiera\n").repeat(LINES)
}

#[test]
fn a_killed_save_leaves_a_whole_file() {
    let (a, b) = (contents('a'), contents('b'));
    if let Some(target) = env::var_os(TARGET) {
        loop {
            save(target.as_ref(), &a, Format::default()).unwrap();
            save(target.as_ref(), &b, Format::default()).unwrap();
        }
    }
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("notas.txt");
    fs::write(&path, &a).unwrap();
    for round in 0..40 {
        let mut child = Command::new(env::current_exe().unwrap())
            .env(TARGET, &path)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        thread::sleep(Duration::from_millis(15 + round));
        child.kill().unwrap();
        child.wait().unwrap();
        let text = load(&path, None).unwrap().text;
        assert!(text == a || text == b, "damaged in round {round}");
    }
}
