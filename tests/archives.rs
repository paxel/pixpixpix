//! Seam 3 and seam 1: archives as folders. A ZIP fixture is listed and read
//! through libarchive when this system has it, and says what is missing
//! otherwise; the core steps through an archive like through a folder.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use pixpixpix::core::{Command, Core, Event, Key, KeyPress, Screen};
use pixpixpix::decode::{self, DecodedImage};
use pixpixpix::{archive, folder, unpack};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// Whether this system has libarchive.
fn has_library() -> bool {
    archive::load(archive::LIBRARY_NAMES).is_ok()
}

fn names(paths: &[PathBuf]) -> Vec<String> {
    paths.iter().map(|p| folder::file_name(p)).collect()
}

/// A folder holding the comic fixture, a subfolder and a picture.
fn shelf() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(fixture("comic.cbz"), dir.path().join("Holiday 2.cbz")).unwrap();
    std::fs::create_dir(dir.path().join("Holiday 10")).unwrap();
    std::fs::create_dir(dir.path().join("folder.zip")).unwrap();
    std::fs::copy(fixture("sample.jpg"), dir.path().join("a.jpg")).unwrap();
    dir
}

#[test]
fn an_archive_is_listed_among_the_subfolders_in_natural_order() {
    let shelf = shelf();
    let dirs = folder::list_dirs(shelf.path(), false).unwrap();
    assert_eq!(names(&dirs), ["folder.zip", "Holiday 2.cbz", "Holiday 10"]);
    // The archive is no media file of the folder.
    let files = folder::list_media(shelf.path(), false).unwrap();
    assert_eq!(names(&files), ["a.jpg"]);
}

#[test]
fn the_names_tell_what_lies_inside_an_archive() {
    assert!(unpack::inside(Path::new("/p/a.cbz/1.jpg")));
    assert!(unpack::inside(Path::new("/p/a.cbz/sub/1.jpg")));
    assert!(!unpack::inside(Path::new("/p/a.cbz")));
    assert!(!unpack::inside(Path::new("/p/a.jpg")));
    assert!(unpack::is_archived(Path::new("/p/a.cbz")));
    assert!(unpack::is_archived(Path::new("/p/a.cbz/sub")));
    assert!(!unpack::is_archived(Path::new("/p")));
}

#[test]
fn a_folder_named_like_an_archive_stays_a_folder() {
    let shelf = shelf();
    let dir = shelf.path().join("folder.zip");
    std::fs::copy(fixture("sample.jpg"), dir.join("in.jpg")).unwrap();
    assert_eq!(unpack::on_disk(&dir.join("in.jpg")), None);
    assert_eq!(names(&folder::list_media(&dir, false).unwrap()), ["in.jpg"]);
}

#[test]
fn entering_an_archive_lists_its_pictures_or_says_libarchive_is_missing() {
    let shelf = shelf();
    let archive = shelf.path().join("Holiday 2.cbz");
    match folder::list_media(&archive, false) {
        Ok(files) => {
            assert!(has_library());
            assert_eq!(names(&files), ["1.jpg", "2.jpg", "10.png", "clip.mp4"]);
            assert!(files.iter().all(|f| f.starts_with(&archive)));
        }
        Err(error) => {
            assert!(!has_library());
            let error = error.to_string();
            assert!(
                error.starts_with("Archives need libarchive, which was not found"),
                "{error}"
            );
            assert!(error.ends_with(archive::INSTALL_HINT), "{error}");
        }
    }
}

#[test]
fn a_picture_in_an_archive_is_decoded_from_memory_without_unpacking_the_rest() {
    if !has_library() {
        return;
    }
    let shelf = shelf();
    let picture = shelf.path().join("Holiday 2.cbz").join("1.jpg");
    let image = decode::decode_file(&picture, &AtomicBool::new(false))
        .unwrap()
        .unwrap();
    let plain = decode::decode_file(&fixture("sample.jpg"), &AtomicBool::new(false))
        .unwrap()
        .unwrap();
    assert_eq!(image, plain);
    assert_eq!(
        unpack::locate(&picture),
        Ok(unpack::Place::Inside {
            archive: shelf.path().join("Holiday 2.cbz"),
            inner: "1.jpg".to_owned(),
        })
    );
    let missing = shelf.path().join("Holiday 2.cbz").join("nope.jpg");
    let error = decode::decode_file(&missing, &AtomicBool::new(false))
        .unwrap()
        .unwrap_err();
    assert_eq!(error, "nope.jpg is not in the archive");
}

fn image() -> DecodedImage {
    DecodedImage {
        width: 4,
        height: 2,
        rgba: Arc::from(vec![0; 32]),
    }
}

fn press(core: &mut Core, key: Key) -> Vec<Command> {
    core.handle(Event::Key(KeyPress::plain(key)))
}

fn decoded(core: &mut Core, path: &str) {
    core.handle(Event::Decoded {
        path: PathBuf::from(path),
        result: Ok(image()),
    });
}

fn shows(core: &Core, path: &str) -> bool {
    matches!(&core.view().screen, Screen::Image { path: p, .. } if p == Path::new(path))
}

/// Showing `/p/a.jpg`, the dir column open on `/p` with the archive
/// `/p/c.cbz` among its subfolders.
fn beside_an_archive() -> Core {
    let (mut core, _) = Core::start(Ok(PathBuf::from("/p/a.jpg")));
    decoded(&mut core, "/p/a.jpg");
    core.handle(Event::FirstFrameShown);
    core.handle(Event::FolderListed {
        dir: PathBuf::from("/p"),
        result: Ok(vec![PathBuf::from("/p/a.jpg")]),
    });
    press(&mut core, Key::N);
    core.handle(Event::DirsListed {
        dir: PathBuf::from("/"),
        result: Ok(vec![PathBuf::from("/p")]),
    });
    core.handle(Event::DirsListed {
        dir: PathBuf::from("/p"),
        result: Ok(vec![PathBuf::from("/p/b"), PathBuf::from("/p/c.cbz")]),
    });
    core
}

#[test]
fn the_core_enters_an_archive_and_steps_through_it_like_a_folder() {
    let mut core = beside_an_archive();
    // Into the first subfolder, then down to the archive.
    press(&mut core, Key::Right);
    let commands = press(&mut core, Key::Down);
    assert!(commands.contains(&Command::ListFolder(PathBuf::from("/p/c.cbz"))));
    core.handle(Event::FolderListed {
        dir: PathBuf::from("/p/c.cbz"),
        result: Ok(vec![
            PathBuf::from("/p/c.cbz/1.jpg"),
            PathBuf::from("/p/c.cbz/2.jpg"),
        ]),
    });
    decoded(&mut core, "/p/c.cbz/1.jpg");
    decoded(&mut core, "/p/c.cbz/2.jpg");
    assert!(shows(&core, "/p/c.cbz/1.jpg"));
    let band: Vec<String> = core
        .view()
        .band
        .iter()
        .map(|t| folder::file_name(&t.path))
        .collect();
    assert_eq!(band, ["1.jpg", "2.jpg"]);
    press(&mut core, Key::Tab);
    press(&mut core, Key::Right);
    assert!(shows(&core, "/p/c.cbz/2.jpg"));
    press(&mut core, Key::Left);
    assert!(shows(&core, "/p/c.cbz/1.jpg"));
}

#[test]
fn an_archive_that_cannot_be_read_says_why_in_place_of_a_picture() {
    let mut core = beside_an_archive();
    press(&mut core, Key::Right);
    press(&mut core, Key::Down);
    core.handle(Event::FolderListed {
        dir: PathBuf::from("/p/c.cbz"),
        result: Err("Archives need libarchive, which was not found".to_owned()),
    });
    let Screen::Error { message, .. } = &core.view().screen else {
        panic!("{:?}", core.view().screen);
    };
    assert!(
        message.contains("Archives need libarchive, which was not found"),
        "{message}"
    );
}
