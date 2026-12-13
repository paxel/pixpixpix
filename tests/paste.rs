//! Seam 3: pasting collected files into a folder, with real files in a
//! temporary folder.

use std::fs;
use std::path::Path;

use pixpixpix::core::Fate;
use pixpixpix::paste::{self, Clash, Landed, Outcome};

/// A folder with `from/a.jpg` holding "new" and an empty folder `to`.
fn folders() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("from")).unwrap();
    fs::create_dir(dir.path().join("to")).unwrap();
    fs::write(dir.path().join("from/a.jpg"), b"new").unwrap();
    dir
}

fn landed(outcome: Outcome) -> Landed {
    match outcome {
        Outcome::Landed(landed) => landed,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_copy_leaves_the_file_and_keeps_its_time() {
    let dir = folders();
    let (from, to) = (dir.path().join("from/a.jpg"), dir.path().join("to"));
    let done = landed(paste::paste(&from, Fate::Copy, &to, Clash::Ask));
    assert_eq!(done.target, to.join("a.jpg"));
    assert!(!done.moved && !done.replaced);
    assert_eq!(fs::read(&from).unwrap(), b"new");
    assert_eq!(fs::read(to.join("a.jpg")).unwrap(), b"new");
    let time = |path: &Path| fs::metadata(path).unwrap().modified().unwrap();
    assert_eq!(time(&from), time(&to.join("a.jpg")));
}

#[test]
fn a_move_takes_the_file_along() {
    let dir = folders();
    let (from, to) = (dir.path().join("from/a.jpg"), dir.path().join("to"));
    let done = landed(paste::paste(&from, Fate::Move, &to, Clash::Ask));
    assert!(done.moved);
    assert!(!from.exists());
    assert_eq!(fs::read(to.join("a.jpg")).unwrap(), b"new");
}

#[test]
fn a_taken_name_is_told_and_nothing_changes() {
    let dir = folders();
    let (from, to) = (dir.path().join("from/a.jpg"), dir.path().join("to"));
    fs::write(to.join("a.jpg"), b"old").unwrap();
    for fate in [Fate::Copy, Fate::Move] {
        assert_eq!(paste::paste(&from, fate, &to, Clash::Ask), Outcome::Clash);
    }
    assert_eq!(fs::read(&from).unwrap(), b"new");
    assert_eq!(fs::read(to.join("a.jpg")).unwrap(), b"old");
}

#[test]
fn rename_lands_the_file_under_the_first_free_name() {
    let dir = folders();
    let (from, to) = (dir.path().join("from/a.jpg"), dir.path().join("to"));
    fs::write(to.join("a.jpg"), b"old").unwrap();
    fs::write(to.join("a (2).jpg"), b"older").unwrap();
    let done = landed(paste::paste(&from, Fate::Copy, &to, Clash::Rename));
    assert_eq!(done.target, to.join("a (3).jpg"));
    assert_eq!(fs::read(to.join("a (3).jpg")).unwrap(), b"new");
    assert_eq!(fs::read(to.join("a.jpg")).unwrap(), b"old");
    // A name without an extension, and one that is all extension.
    assert_eq!(paste::free_name(&to, "notes"), to.join("notes (2)"));
    assert_eq!(paste::free_name(&to, ".hidden"), to.join(".hidden (2)"));
}

#[test]
fn a_move_into_its_own_folder_does_nothing_and_a_copy_there_clashes() {
    let dir = folders();
    let from = dir.path().join("from/a.jpg");
    let own = dir.path().join("from");
    assert_eq!(
        paste::paste(&from, Fate::Move, &own, Clash::Ask),
        Outcome::Same
    );
    assert_eq!(
        paste::paste(&from, Fate::Copy, &own, Clash::Ask),
        Outcome::Clash
    );
    // Replacing a file with itself would lose it.
    assert!(matches!(
        paste::paste(&from, Fate::Copy, &own, Clash::Replace),
        Outcome::Failed(_)
    ));
    assert_eq!(fs::read(&from).unwrap(), b"new");
    let done = landed(paste::paste(&from, Fate::Copy, &own, Clash::Rename));
    assert_eq!(done.target, own.join("a (2).jpg"));
}

#[test]
fn a_file_that_is_gone_is_told() {
    let dir = folders();
    let to = dir.path().join("to");
    let gone = dir.path().join("from/gone.jpg");
    assert_eq!(
        paste::paste(&gone, Fate::Copy, &to, Clash::Ask),
        Outcome::Gone
    );
    assert_eq!(
        paste::paste(&gone, Fate::Move, &to, Clash::Ask),
        Outcome::Gone
    );
}

#[test]
fn a_folder_that_is_gone_fails_and_keeps_the_file() {
    let dir = folders();
    let from = dir.path().join("from/a.jpg");
    let nowhere = dir.path().join("nowhere");
    for fate in [Fate::Copy, Fate::Move] {
        let Outcome::Failed(message) = paste::paste(&from, fate, &nowhere, Clash::Ask) else {
            panic!("pasted into a folder that is not there");
        };
        assert!(message.contains("a.jpg"), "{message}");
    }
    assert_eq!(fs::read(&from).unwrap(), b"new");
}

#[test]
fn a_move_to_another_drive_copies_checks_and_removes_the_source() {
    let dir = folders();
    let from = dir.path().join("from/a.jpg");
    let to = dir.path().join("to/a.jpg");
    paste::move_across(&from, &to).unwrap();
    assert!(!from.exists());
    assert_eq!(fs::read(&to).unwrap(), b"new");
    // A taken target is never written over, and the source stays.
    fs::write(&from, b"again").unwrap();
    assert!(paste::move_across(&from, &to).is_err());
    assert_eq!(fs::read(&from).unwrap(), b"again");
    assert_eq!(fs::read(&to).unwrap(), b"new");
}

#[test]
fn a_file_inside_an_archive_is_copied_out_of_it() {
    let dir = folders();
    let to = dir.path().join("to");
    let archive = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/comic.cbz");
    if pixpixpix::archive::load(pixpixpix::archive::LIBRARY_NAMES).is_err() {
        return;
    }
    let done = landed(paste::paste(
        &archive.join("1.jpg"),
        Fate::Copy,
        &to,
        Clash::Ask,
    ));
    assert_eq!(done.target, to.join("1.jpg"));
    assert!(fs::metadata(to.join("1.jpg")).unwrap().len() > 0);
    assert!(archive.is_file());
}

/// Replace sends the file that is there to the trash, which goes where
/// `XDG_DATA_HOME` points: the test runs this binary again with it set to a
/// temporary folder.
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn replace_sends_the_file_that_is_there_to_the_trash() {
    use std::process::Command;

    const CHILD_DIR: &str = "PIXPIXPIX_PASTE_TEST_DIR";

    if let Some(dir) = std::env::var_os(CHILD_DIR) {
        let dir = Path::new(&dir);
        let (from, to) = (dir.join("from/a.jpg"), dir.join("to"));
        fs::write(to.join("a.jpg"), b"old").unwrap();
        let done = landed(paste::paste(&from, Fate::Move, &to, Clash::Replace));
        assert!(done.replaced && done.moved);
        assert_eq!(fs::read(to.join("a.jpg")).unwrap(), b"new");
        assert!(!from.exists());
        assert_eq!(
            fs::read(dir.join("data/Trash/files/a.jpg")).unwrap(),
            b"old"
        );
        // Taking it back: the moved file returns, the replaced one too.
        paste::undo(&done).unwrap();
        assert_eq!(fs::read(&from).unwrap(), b"new");
        assert_eq!(fs::read(to.join("a.jpg")).unwrap(), b"old");
        // The same with a copy, which goes to the trash.
        let done = landed(paste::paste(&from, Fate::Copy, &to, Clash::Replace));
        assert_eq!(fs::read(to.join("a.jpg")).unwrap(), b"new");
        paste::undo(&done).unwrap();
        assert_eq!(fs::read(to.join("a.jpg")).unwrap(), b"old");
        assert_eq!(fs::read(&from).unwrap(), b"new");
        assert_eq!(fs::read_dir(&to).unwrap().count(), 1);
        // A plain copy goes to the trash, a plain move returns.
        fs::remove_file(to.join("a.jpg")).unwrap();
        let done = landed(paste::paste(&from, Fate::Copy, &to, Clash::Ask));
        paste::undo(&done).unwrap();
        assert!(!to.join("a.jpg").exists());
        let done = landed(paste::paste(&from, Fate::Move, &to, Clash::Ask));
        paste::undo(&done).unwrap();
        assert!(from.exists() && !to.join("a.jpg").exists());
        // A moved file whose old place is taken stays where it is.
        let done = landed(paste::paste(&from, Fate::Move, &to, Clash::Ask));
        fs::write(&from, b"other").unwrap();
        let error = paste::undo(&done).unwrap_err();
        assert!(error.contains("its old place is taken"), "{error}");
        assert_eq!(fs::read(to.join("a.jpg")).unwrap(), b"new");
        assert_eq!(fs::read(&from).unwrap(), b"other");
        // A folder of that name is never replaced.
        fs::create_dir(to.join("dir.jpg")).unwrap();
        fs::write(dir.join("from/dir.jpg"), b"file").unwrap();
        let outcome = paste::paste(&dir.join("from/dir.jpg"), Fate::Copy, &to, Clash::Replace);
        assert!(matches!(outcome, Outcome::Failed(_)), "{outcome:?}");
        assert!(to.join("dir.jpg").is_dir());
        // A replace that fails after the old file went brings it back.
        use std::os::unix::fs::PermissionsExt;
        let locked = dir.join("from/locked.jpg");
        fs::write(&locked, b"locked").unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        fs::write(to.join("locked.jpg"), b"kept").unwrap();
        if fs::File::open(&locked).is_err() {
            let outcome = paste::paste(&locked, Fate::Copy, &to, Clash::Replace);
            assert!(matches!(outcome, Outcome::Failed(_)), "{outcome:?}");
            assert_eq!(fs::read(to.join("locked.jpg")).unwrap(), b"kept");
        }
        return;
    }
    let dir = folders();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "replace_sends_the_file_that_is_there_to_the_trash",
            "--test-threads=1",
        ])
        .env(CHILD_DIR, dir.path())
        .env("XDG_DATA_HOME", dir.path().join("data"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
