//! Seam 3 and seam 1: archives as folders. A ZIP fixture is listed and read
//! through libarchive when this system has it, and says what is missing
//! otherwise; the core steps through an archive like through a folder.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use pixpixpix::core::{Command, Core, Event, Key, KeyPress, Notice, Points, SaveChoice, Screen};
use pixpixpix::decode::{self, DecodedImage};
use pixpixpix::metadata::{Metadata, Strip};
use pixpixpix::rotate::Rotation;
use pixpixpix::{archive, folder, motion, startup, thumbnails, unpack};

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

/// Showing `/p/c.cbz/1.jpg` of the archive `/p/c.cbz` with `2.jpg` beside
/// it, both decoded, the viewport the size of the picture.
fn in_archive() -> Core {
    let (mut core, _) = Core::start(Ok(PathBuf::from("/p/c.cbz/1.jpg")));
    decoded(&mut core, "/p/c.cbz/1.jpg");
    core.handle(Event::FirstFrameShown);
    core.handle(Event::FolderListed {
        dir: PathBuf::from("/p/c.cbz"),
        result: Ok(vec![
            PathBuf::from("/p/c.cbz/1.jpg"),
            PathBuf::from("/p/c.cbz/2.jpg"),
        ]),
    });
    decoded(&mut core, "/p/c.cbz/2.jpg");
    core.handle(Event::Viewport(Points { x: 4.0, y: 2.0 }));
    core
}

fn key_names(core: &Core) -> Vec<&'static str> {
    core.view().key_line.keys.iter().map(|k| k.keys).collect()
}

fn refused(core: &Core) -> bool {
    core.view().key_line.notice == Some(Notice::ReadOnly)
}

#[test]
fn the_key_line_inside_an_archive_lists_no_key_that_changes_a_file() {
    let core = in_archive();
    let keys = key_names(&core);
    assert!(!keys.contains(&"D"), "{keys:?}");
    assert!(!keys.contains(&"Enter"), "{keys:?}");
    // Looking is as everywhere: turning on screen, copying, the tools.
    for key in ["L/R", "C", "P", "Left/Right"] {
        assert!(keys.contains(&key), "{key} in {keys:?}");
    }
}

#[test]
fn trashing_inside_an_archive_is_refused_with_a_notice() {
    let mut core = in_archive();
    assert!(press(&mut core, Key::D).is_empty());
    assert!(refused(&core));
    assert!(shows(&core, "/p/c.cbz/1.jpg"));
    assert_eq!(core.view().band.len(), 2);
    // The next key takes the notice away.
    press(&mut core, Key::Right);
    assert!(!refused(&core));
}

#[test]
fn a_turn_inside_an_archive_shows_on_screen_but_is_not_written() {
    let mut core = in_archive();
    press(&mut core, Key::R);
    assert_eq!(core.view().rotation, Rotation::Right);
    assert!(!refused(&core));
    assert!(press(&mut core, Key::Enter).is_empty());
    assert!(refused(&core));
}

#[test]
fn the_date_and_the_exif_of_a_file_inside_an_archive_stay_as_they_are() {
    let mut core = in_archive();
    press(&mut core, Key::I);
    core.handle(Event::MetadataRead {
        path: PathBuf::from("/p/c.cbz/1.jpg"),
        result: Ok(Metadata {
            file: Vec::new(),
            captured: Some("2019-06-07 08:09:10".to_owned()),
            exif: Vec::new(),
            has_exif: true,
            has_location: true,
        }),
    });
    let info = core.view().metadata.clone().unwrap();
    assert!(!info.can_remove_exif);
    assert!(!info.can_remove_location);
    core.handle(Event::DateEdited("2021-12-24 18:30:00".into()));
    assert!(core.handle(Event::DateEntered).is_empty());
    assert!(refused(&core));
    press(&mut core, Key::Left);
    assert!(!refused(&core));
    core.handle(Event::RemoveMetadata(Strip::AllExif));
    assert!(refused(&core));
    assert_eq!(core.view().save_dialog, None);
}

#[test]
fn c_copies_a_picture_inside_an_archive() {
    let mut core = in_archive();
    let commands = press(&mut core, Key::C);
    assert!(matches!(&commands[..], [Command::Copy { .. }]));
}

#[test]
fn an_annotation_is_saved_as_a_new_file_next_to_the_archive() {
    let mut core = in_archive();
    press(&mut core, Key::P);
    core.handle(Event::DrawStart(Points { x: 0.5, y: 0.5 }));
    core.handle(Event::DrawMove(Points { x: 3.5, y: 1.5 }));
    core.handle(Event::DrawEnd);
    assert!(key_names(&core).contains(&"Enter"));
    press(&mut core, Key::Enter);
    let dialog = core.view().save_dialog.clone().unwrap();
    assert_eq!(dialog.name, "1_edit.jpg");
    assert_eq!(
        dialog.overwrite_refused.as_deref(),
        Some("nothing is written into an archive")
    );
    assert!(
        core.handle(Event::SaveChoice(SaveChoice::Overwrite))
            .is_empty()
    );
    let commands = core.handle(Event::SaveChoice(SaveChoice::SaveAsNew));
    assert!(
        matches!(
            &commands[..],
            [Command::SaveEdits { source, target, .. }]
                if source == Path::new("/p/c.cbz/1.jpg") && target == Path::new("/p/1_edit.jpg")
        ),
        "{commands:?}"
    );
}

#[test]
fn a_new_file_goes_next_to_the_outermost_archive() {
    assert_eq!(
        unpack::beside(Path::new("/p/a.zip/in/b.cbz/1.jpg"), "x.png"),
        Path::new("/p/x.png")
    );
    assert_eq!(
        unpack::beside(Path::new("/p/1.jpg"), "x.png"),
        Path::new("/p/x.png")
    );
}

#[test]
fn the_overview_refuses_trash_and_turns_on_a_tile_inside_an_archive() {
    let (mut core, _) = Core::start(Ok(PathBuf::from("/p/a.jpg")));
    decoded(&mut core, "/p/a.jpg");
    core.handle(Event::FirstFrameShown);
    core.handle(Event::FolderListed {
        dir: PathBuf::from("/p"),
        result: Ok(vec![PathBuf::from("/p/a.jpg")]),
    });
    let commands = press(&mut core, Key::G);
    let scan = commands
        .iter()
        .find_map(|c| match c {
            Command::ScanOverview { scan, .. } => Some(*scan),
            _ => None,
        })
        .unwrap();
    core.handle(Event::OverviewSection {
        scan,
        dir: PathBuf::from("/p"),
        files: vec![PathBuf::from("/p/a.jpg")],
    });
    core.handle(Event::OverviewSection {
        scan,
        dir: PathBuf::from("/p/c.cbz"),
        files: vec![PathBuf::from("/p/c.cbz/1.jpg")],
    });
    assert!(key_names(&core).contains(&"D"));
    press(&mut core, Key::Right);
    let keys = key_names(&core);
    assert!(!keys.contains(&"D") && !keys.contains(&"L/R"), "{keys:?}");
    assert!(!refused(&core));
    for key in [Key::D, Key::L, Key::R] {
        assert!(press(&mut core, key).is_empty(), "{key:?}");
        assert!(refused(&core), "{key:?}");
    }
    let shift_d = KeyPress {
        shift: true,
        ..KeyPress::plain(Key::D)
    };
    assert!(core.handle(Event::Key(shift_d)).is_empty());
    assert!(refused(&core));
    assert_eq!(core.view().trash_section, None);
    assert_eq!(core.view().overview.as_ref().unwrap().tiles.len(), 2);
}

#[test]
fn folders_inside_an_archive_are_subfolders_in_natural_order() {
    if !has_library() {
        return;
    }
    let shelf = shelf();
    let archive = shelf.path().join("Holiday 2.cbz");
    // The nested archive counts as a folder, as on disk.
    let dirs = folder::list_dirs(&archive, false).unwrap();
    assert_eq!(names(&dirs), ["chapter 2", "inner.zip"]);
    let chapter = archive.join("chapter 2");
    assert_eq!(
        names(&folder::list_media(&chapter, false).unwrap()),
        ["1.jpg"]
    );
    // A folder the archive has no entry of its own for.
    let dirs = folder::list_dirs(&chapter, false).unwrap();
    assert_eq!(dirs, [chapter.join("deep")]);
    let deep = chapter.join("deep");
    assert_eq!(names(&folder::list_media(&deep, false).unwrap()), ["2.png"]);
    assert!(folder::list_dirs(&deep, false).unwrap().is_empty());
    let image = decode::decode_file(&deep.join("2.png"), &AtomicBool::new(false))
        .unwrap()
        .unwrap();
    let plain = decode::decode_file(&fixture("sample.png"), &AtomicBool::new(false))
        .unwrap()
        .unwrap();
    assert_eq!(image, plain);
}

fn lists_folder(commands: &[Command], dir: &str) -> bool {
    commands.contains(&Command::ListFolder(PathBuf::from(dir)))
}

#[test]
fn inner_folders_are_entered_and_left_like_folders_on_disk() {
    let mut core = in_archive();
    press(&mut core, Key::N);
    core.handle(Event::DirsListed {
        dir: PathBuf::from("/p"),
        result: Ok(vec![PathBuf::from("/p/b"), PathBuf::from("/p/c.cbz")]),
    });
    core.handle(Event::DirsListed {
        dir: PathBuf::from("/p/c.cbz"),
        result: Ok(vec![
            PathBuf::from("/p/c.cbz/chapter 2"),
            PathBuf::from("/p/c.cbz/chapter 10"),
        ]),
    });
    let column = core.view().dir_column.clone().unwrap();
    assert_eq!(column.dir, Path::new("/p"));
    assert_eq!(column.highlight, Some(1));
    // Into the first inner folder.
    let commands = press(&mut core, Key::Right);
    assert!(
        lists_folder(&commands, "/p/c.cbz/chapter 2"),
        "{commands:?}"
    );
    let column = core.view().dir_column.clone().unwrap();
    assert_eq!(column.dir, Path::new("/p/c.cbz"));
    assert_eq!(
        column.dirs,
        [
            PathBuf::from("/p/c.cbz/chapter 2"),
            PathBuf::from("/p/c.cbz/chapter 10")
        ]
    );
    // Back out to the archive, then to the folder it lies in.
    let commands = press(&mut core, Key::Left);
    assert!(lists_folder(&commands, "/p/c.cbz"), "{commands:?}");
    let commands = press(&mut core, Key::Left);
    assert!(lists_folder(&commands, "/p"), "{commands:?}");
}

#[test]
fn an_archive_inside_an_archive_is_unpacked_only_when_entered() {
    if !has_library() {
        return;
    }
    let shelf = shelf();
    let archive = shelf.path().join("Holiday 2.cbz");
    let unpacked = unpack::unpacked_path(&unpack::temp_dir(), &archive, "inner.zip");
    assert_eq!(unpacked.file_name().unwrap(), "inner.zip");
    // Listing and reading the outer archive unpacks nothing.
    assert_eq!(
        names(&folder::list_dirs(&archive, false).unwrap()),
        ["chapter 2", "inner.zip"]
    );
    decode::decode_file(&archive.join("1.jpg"), &AtomicBool::new(false))
        .unwrap()
        .unwrap();
    assert!(!unpacked.exists());
    // Entering it does, and its pictures show.
    let inner = archive.join("inner.zip");
    assert_eq!(
        names(&folder::list_media(&inner, false).unwrap()),
        ["x.jpg"]
    );
    assert!(unpacked.is_file());
    assert_eq!(
        unpack::locate(&inner.join("x.jpg")),
        Ok(unpack::Place::Inside {
            archive: unpacked.clone(),
            inner: "x.jpg".to_owned(),
        })
    );
    let image = decode::decode_file(&inner.join("x.jpg"), &AtomicBool::new(false))
        .unwrap()
        .unwrap();
    let plain = decode::decode_file(&fixture("sample.jpg"), &AtomicBool::new(false))
        .unwrap()
        .unwrap();
    assert_eq!(image, plain);
    std::fs::remove_dir_all(unpacked.parent().unwrap()).unwrap();
}

#[test]
fn the_unpacked_copy_keeps_only_the_last_part_of_the_entry_name() {
    let root = Path::new("/cache/tmp");
    let path = unpack::unpacked_path(root, Path::new("/p/a.zip"), "deep/in/b.cbz");
    assert_eq!(path.file_name().unwrap(), "b.cbz");
    assert_eq!(path.parent().unwrap().parent(), Some(root));
    // Another entry, another folder.
    let other = unpack::unpacked_path(root, Path::new("/p/a.zip"), "other/b.cbz");
    assert_ne!(path, other);
}

#[test]
fn the_start_deletes_what_was_unpacked_more_than_a_day_ago() {
    let root = tempfile::tempdir().unwrap();
    let old = root.path().join("old");
    let new = root.path().join("new");
    for dir in [&old, &new] {
        std::fs::create_dir(dir).unwrap();
        std::fs::write(dir.join("clip.mp4"), b"x").unwrap();
    }
    let now = std::time::SystemTime::now();
    let day = std::time::Duration::from_secs(24 * 60 * 60);
    std::fs::File::open(&old)
        .unwrap()
        .set_modified(now - day - std::time::Duration::from_secs(60))
        .unwrap();
    std::fs::File::open(&new)
        .unwrap()
        .set_modified(now - day + std::time::Duration::from_secs(60))
        .unwrap();
    unpack::clear_old(root.path(), now, unpack::KEPT);
    assert!(!old.exists());
    assert!(new.join("clip.mp4").is_file());
    // A folder that is not there is nothing to clear.
    unpack::clear_old(&root.path().join("missing"), now, unpack::KEPT);
}

#[test]
fn a_file_in_an_archive_is_handed_over_as_its_copy_in_the_temporary_folder() {
    // A file on disk is handed over as it is.
    assert_eq!(
        unpack::real(&fixture("sample.jpg")),
        Ok(fixture("sample.jpg"))
    );
    if !has_library() {
        return;
    }
    let shelf = shelf();
    let archive = shelf.path().join("Holiday 2.cbz");
    let copy = unpack::real(&archive.join("clip.mp4")).unwrap();
    assert_eq!(
        copy,
        unpack::unpacked_path(&unpack::temp_dir(), &archive, "clip.mp4")
    );
    // Under its own name, so the other app shows it.
    assert_eq!(copy.file_name().unwrap(), "clip.mp4");
    assert_eq!(
        std::fs::read(&copy).unwrap(),
        std::fs::read(fixture("clip.mp4")).unwrap()
    );
    // A second hand-over unpacks nothing new.
    let written = std::fs::metadata(&copy).unwrap().modified().unwrap();
    assert_eq!(unpack::real(&archive.join("clip.mp4")), Ok(copy.clone()));
    assert_eq!(
        std::fs::metadata(&copy).unwrap().modified().unwrap(),
        written
    );
    // From a folder inside the archive, and what is not in it.
    let inner = unpack::real(&archive.join("chapter 2").join("1.jpg")).unwrap();
    assert_eq!(inner.file_name().unwrap(), "1.jpg");
    assert_eq!(
        unpack::real(&archive.join("nope.mp4")),
        Err("nope.mp4 is not in the archive".to_owned())
    );
    for file in [copy, inner] {
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }
}

#[test]
fn a_motion_photo_in_an_archive_is_found_in_memory_and_its_video_copied_from_the_copy() {
    if !has_library() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("motion.zip");
    std::fs::copy(fixture("motion.zip"), &archive).unwrap();
    let photo = archive.join("MVIMG_1.jpg");
    let range = motion::find(&photo).unwrap().unwrap();
    assert_eq!(range.end - range.start, 216);
    assert_eq!(motion::find(&archive.join("plain.jpg")).unwrap(), None);
    // Finding it unpacked nothing; playing it does.
    let copy = unpack::unpacked_path(&unpack::temp_dir(), &archive, "MVIMG_1.jpg");
    assert!(!copy.exists());
    assert_eq!(unpack::real(&photo), Ok(copy.clone()));
    let clip = motion::extract(&copy, dir.path()).unwrap();
    let video = std::fs::read(clip.path()).unwrap();
    assert_eq!(video.len(), 216);
    assert_eq!(&video[4..8], b"ftyp");
    std::fs::remove_dir_all(copy.parent().unwrap()).unwrap();
}

#[test]
fn a_video_in_an_archive_shows_its_first_frame_or_says_why_not() {
    if !has_library() {
        return;
    }
    let shelf = shelf();
    let archive = shelf.path().join("Holiday 2.cbz");
    let video = archive.join("clip.mp4");
    let copy = unpack::unpacked_path(&unpack::temp_dir(), &archive, "clip.mp4");
    let frame = decode::decode_file(&video, &AtomicBool::new(false)).unwrap();
    let plain = decode::decode_file(&fixture("clip.mp4"), &AtomicBool::new(false)).unwrap();
    // With libmpv the frame of the copy, without it the same reason.
    assert_eq!(frame, plain);
    assert!(copy.is_file());
    std::fs::remove_dir_all(copy.parent().unwrap()).unwrap();
}

#[test]
fn the_scan_walks_archives_like_folders_and_leaves_nested_ones_unread() {
    if !has_library() {
        return;
    }
    let shelf = shelf();
    let archive = shelf.path().join("Holiday 2.cbz");
    let unpacked = unpack::unpacked_path(&unpack::temp_dir(), &archive, "inner.zip");
    let mut found = Vec::new();
    let finished = folder::scan(
        shelf.path(),
        false,
        &AtomicBool::new(false),
        |dir, files| {
            let dir = dir.strip_prefix(shelf.path()).unwrap().to_path_buf();
            found.push((dir.display().to_string(), names(&files)));
        },
    );
    assert!(finished);
    let strings = |list: &[&str]| list.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        found,
        [
            (String::new(), strings(&["a.jpg"])),
            (
                "Holiday 2.cbz".to_owned(),
                strings(&["1.jpg", "2.jpg", "10.png", "clip.mp4"])
            ),
            ("Holiday 2.cbz/chapter 2".to_owned(), strings(&["1.jpg"])),
            (
                "Holiday 2.cbz/chapter 2/deep".to_owned(),
                strings(&["2.png"])
            ),
            // Unread: no files, and nothing unpacked.
            ("Holiday 2.cbz/inner.zip".to_owned(), Vec::new()),
        ]
    );
    assert!(!unpacked.exists());
    // Scanned as a root of its own, it is read.
    let mut inner = Vec::new();
    folder::scan(
        &archive.join("inner.zip"),
        false,
        &AtomicBool::new(false),
        |dir, files| inner.push((dir, names(&files))),
    );
    assert_eq!(inner, [(archive.join("inner.zip"), strings(&["x.jpg"]))]);
    std::fs::remove_dir_all(unpacked.parent().unwrap()).unwrap();
}

/// The overview of `/p`: `a.jpg`, the archive `c.cbz` with `1.jpg`, the
/// unread archive `c.cbz/in.zip` inside it, then the folder `/p/z` with
/// `9.jpg`. The number of the scan.
fn overview_with_nested() -> (Core, u64) {
    let (mut core, _) = Core::start(Ok(PathBuf::from("/p/a.jpg")));
    decoded(&mut core, "/p/a.jpg");
    core.handle(Event::FirstFrameShown);
    core.handle(Event::FolderListed {
        dir: PathBuf::from("/p"),
        result: Ok(vec![PathBuf::from("/p/a.jpg")]),
    });
    let commands = press(&mut core, Key::G);
    let scan = commands
        .iter()
        .find_map(|c| match c {
            Command::ScanOverview { scan, .. } => Some(*scan),
            _ => None,
        })
        .unwrap();
    for (dir, files) in [
        ("/p", vec!["/p/a.jpg"]),
        ("/p/c.cbz", vec!["/p/c.cbz/1.jpg"]),
        ("/p/c.cbz/in.zip", vec![]),
        ("/p/z", vec!["/p/z/9.jpg"]),
    ] {
        core.handle(Event::OverviewSection {
            scan,
            dir: PathBuf::from(dir),
            files: files.into_iter().map(PathBuf::from).collect(),
        });
    }
    (core, scan)
}

/// Title, tiles, archive colour and unread of every section.
fn sections(core: &Core) -> Vec<(String, std::ops::Range<usize>, bool, bool)> {
    core.view()
        .overview
        .as_ref()
        .unwrap()
        .sections
        .iter()
        .map(|s| (s.title.clone(), s.tiles.clone(), s.archive, s.pending))
        .collect()
}

#[test]
fn archives_are_sections_in_scan_order_and_a_nested_one_starts_unread() {
    let (core, _) = overview_with_nested();
    assert_eq!(
        sections(&core),
        [
            ("p".to_owned(), 0..1, false, false),
            ("c.cbz".to_owned(), 1..2, true, false),
            ("c.cbz/in.zip".to_owned(), 2..2, true, true),
            ("z".to_owned(), 2..3, false, false),
        ]
    );
}

#[test]
fn a_nested_archive_is_read_once_its_heading_shows_and_then_fills() {
    let (mut core, scan) = overview_with_nested();
    // The last tile is selected and its thumbnail there.
    press(&mut core, Key::Down);
    press(&mut core, Key::Down);
    let overview = core.view().overview.clone().unwrap();
    assert_eq!(overview.selected, Some(2), "the unread section is passed");
    core.handle(Event::OverviewVisible(0..3));
    core.handle(Event::ThumbnailDecoded {
        path: PathBuf::from("/p/z/9.jpg"),
        size: core.view().settings.thumbnail_size,
        result: Ok(image()),
    });
    let dir = PathBuf::from("/p/c.cbz/in.zip");
    let commands = core.handle(Event::SectionShown(dir.clone()));
    assert_eq!(
        commands,
        [Command::ScanSection {
            scan,
            dir: dir.clone(),
            dots: false
        }]
    );
    // Shown again while it is read: asked for once.
    assert!(core.handle(Event::SectionShown(dir.clone())).is_empty());
    core.handle(Event::SectionFilled {
        scan,
        dir: dir.clone(),
        found: vec![
            (dir.clone(), vec![dir.join("x.jpg"), dir.join("y.jpg")]),
            (dir.join("sub"), vec![dir.join("sub/z.jpg")]),
            (dir.join("deeper.cbz"), Vec::new()),
        ],
    });
    assert_eq!(
        sections(&core),
        [
            ("p".to_owned(), 0..1, false, false),
            ("c.cbz".to_owned(), 1..2, true, false),
            ("c.cbz/in.zip".to_owned(), 2..4, true, false),
            ("c.cbz/in.zip/sub".to_owned(), 4..5, true, false),
            ("c.cbz/in.zip/deeper.cbz".to_owned(), 5..5, true, true),
            ("z".to_owned(), 5..6, false, false),
        ]
    );
    // The selection and the thumbnail stay with their file.
    let overview = core.view().overview.clone().unwrap();
    assert_eq!(overview.selected, Some(5));
    let tile = &overview.tiles[5];
    assert_eq!(tile.path, Path::new("/p/z/9.jpg"));
    assert!(tile.thumbnail.is_some());
    assert_eq!(overview.tiles[2].path, dir.join("x.jpg"));
    // Its tiles are read-only like the archive's.
    press(&mut core, Key::Up);
    assert!(press(&mut core, Key::D).is_empty());
    assert!(refused(&core));
}

#[test]
fn a_nested_archive_with_nothing_to_show_goes_and_a_late_answer_is_ignored() {
    let (mut core, scan) = overview_with_nested();
    let dir = PathBuf::from("/p/c.cbz/in.zip");
    core.handle(Event::SectionShown(dir.clone()));
    core.handle(Event::SectionFilled {
        scan: scan + 1,
        dir: dir.clone(),
        found: vec![(dir.clone(), vec![dir.join("x.jpg")])],
    });
    assert_eq!(sections(&core).len(), 4);
    core.handle(Event::SectionFilled {
        scan,
        dir,
        found: Vec::new(),
    });
    assert_eq!(
        sections(&core),
        [
            ("p".to_owned(), 0..1, false, false),
            ("c.cbz".to_owned(), 1..2, true, false),
            ("z".to_owned(), 2..3, false, false),
        ]
    );
}

/// Sets the modification time of `file` to `seconds` after 1970.
fn set_modified(file: &Path, seconds: u64) {
    std::fs::File::options()
        .write(true)
        .open(file)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds))
        .unwrap();
}

#[test]
fn an_archive_thumbnail_is_keyed_by_the_archive_and_the_path_inside() {
    let root = Path::new("/cache");
    let archive = Path::new("/p/a.cbz");
    let one = thumbnails::archive_cache_path(root, archive, Path::new("/p/a.cbz/in/1.jpg"), 256);
    let other = thumbnails::archive_cache_path(root, archive, Path::new("/p/a.cbz/2.jpg"), 256);
    let elsewhere = thumbnails::archive_cache_path(
        root,
        Path::new("/q/a.cbz"),
        Path::new("/q/a.cbz/in/1.jpg"),
        256,
    );
    let one = one.unwrap();
    assert!(one.starts_with("/cache/large"), "{one:?}");
    assert_ne!(Some(&one), other.as_ref());
    assert_ne!(Some(&one), elsewhere.as_ref());
    // A file that is not in the archive has no place in its cache.
    assert_eq!(
        thumbnails::archive_cache_path(root, archive, Path::new("/p/b.jpg"), 256),
        None
    );
}

#[test]
fn a_second_visit_shows_archive_thumbnails_without_unpacking_until_the_archive_changes() {
    if !has_library() {
        return;
    }
    let shelf = shelf();
    let shared = tempfile::tempdir().unwrap();
    let own = tempfile::tempdir().unwrap();
    let archive = shelf.path().join("Holiday 2.cbz");
    set_modified(&archive, 1_000);
    let picture = archive.join("chapter 2").join("1.jpg");
    let thumbnail = || {
        thumbnails::thumbnail_of(
            Some(shared.path()),
            Some(own.path()),
            &picture,
            128,
            &AtomicBool::new(false),
        )
        .unwrap()
    };
    let first = thumbnail().unwrap();
    let cached = thumbnails::archive_cache_path(own.path(), &archive, &picture, 128).unwrap();
    assert!(cached.is_file());
    // Nothing went into the cache shared with other programs.
    assert_eq!(std::fs::read_dir(shared.path()).unwrap().count(), 0);
    // The archive can no longer be unpacked, yet looks unchanged: a hit.
    let size = std::fs::metadata(&archive).unwrap().len() as usize;
    std::fs::write(&archive, vec![0; size]).unwrap();
    set_modified(&archive, 1_000);
    assert_eq!(thumbnail(), Ok(first));
    // Changed: the cached thumbnail is not used.
    set_modified(&archive, 2_000);
    assert!(thumbnail().is_err());
    // A picture on disk still goes to the shared cache.
    let plain = thumbnails::thumbnail_of(
        Some(shared.path()),
        Some(own.path()),
        &shelf.path().join("a.jpg"),
        128,
        &AtomicBool::new(false),
    );
    assert!(plain.unwrap().is_ok());
    assert!(
        thumbnails::cache_path(shared.path(), &shelf.path().join("a.jpg"), 128)
            .unwrap()
            .is_file()
    );
}

#[test]
fn starting_on_an_archive_opens_its_first_picture() {
    let shelf = shelf();
    let archive = shelf.path().join("Holiday 2.cbz");
    let start = startup::resolve(Some(Path::new("Holiday 2.cbz")), shelf.path());
    if has_library() {
        assert_eq!(start, Ok(archive.join("1.jpg")));
    } else {
        let none = start.unwrap_err();
        assert_eq!(none.dir, archive);
        assert!(
            none.message
                .contains("Archives need libarchive, which was not found"),
            "{}",
            none.message
        );
    }
    // A folder named like an archive is a folder, a picture a picture.
    std::fs::copy(
        fixture("sample.jpg"),
        shelf.path().join("folder.zip/in.jpg"),
    )
    .unwrap();
    assert_eq!(
        startup::resolve(Some(&shelf.path().join("folder.zip")), Path::new("/")),
        Ok(shelf.path().join("folder.zip/in.jpg"))
    );
    assert_eq!(
        startup::resolve(Some(&shelf.path().join("a.jpg")), Path::new("/")),
        Ok(shelf.path().join("a.jpg"))
    );
}

#[test]
fn a_protected_archive_is_told_and_entering_it_says_so() {
    if !has_library() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let protected = dir.path().join("secret.zip");
    std::fs::copy(fixture("protected.zip"), &protected).unwrap();
    std::fs::copy(fixture("comic.cbz"), dir.path().join("open.cbz")).unwrap();
    assert!(unpack::is_protected(&protected));
    assert!(!unpack::is_protected(&dir.path().join("open.cbz")));
    assert!(!unpack::is_protected(dir.path()));
    // It still shows among the folders.
    assert_eq!(
        names(&folder::list_dirs(dir.path(), false).unwrap()),
        ["open.cbz", "secret.zip"]
    );
    for listed in [
        folder::list_media(&protected, false),
        folder::list_dirs(&protected, false),
    ] {
        assert_eq!(
            listed.unwrap_err().to_string(),
            "protected by a password and cannot be opened"
        );
    }
    let picture = decode::decode_file(&protected.join("secret.jpg"), &AtomicBool::new(false));
    assert_eq!(
        picture.unwrap().unwrap_err(),
        "protected by a password and cannot be opened"
    );
    // Started on it, the message shows in place of a picture.
    let none = startup::resolve(Some(&protected), Path::new("/")).unwrap_err();
    assert_eq!(none.dir, protected);
    assert_eq!(
        none.message,
        format!(
            "Cannot read {}: protected by a password and cannot be opened",
            protected.display()
        )
    );
    // The scan tells it without files and goes on.
    let mut found = Vec::new();
    folder::scan(dir.path(), false, &AtomicBool::new(false), |dir, files| {
        found.push((folder::file_name(&dir), files.len()));
    });
    assert_eq!(
        found,
        [
            ("open.cbz".to_owned(), 4),
            ("chapter 2".to_owned(), 1),
            ("deep".to_owned(), 1),
            ("inner.zip".to_owned(), 0),
            ("secret.zip".to_owned(), 0),
        ]
    );
}

#[test]
fn the_core_keeps_which_archives_of_a_folder_are_protected() {
    let mut core = beside_an_archive();
    assert!(core.view().protected.is_empty());
    core.handle(Event::ArchivesProtected {
        dir: PathBuf::from("/p"),
        archives: vec![PathBuf::from("/p/c.cbz")],
    });
    core.handle(Event::ArchivesProtected {
        dir: PathBuf::from("/q"),
        archives: vec![PathBuf::from("/q/x.zip")],
    });
    assert!(core.view().protected.contains(Path::new("/p/c.cbz")));
    // Entering it shows the message in place of a picture.
    press(&mut core, Key::Right);
    press(&mut core, Key::Down);
    core.handle(Event::FolderListed {
        dir: PathBuf::from("/p/c.cbz"),
        result: Err("protected by a password and cannot be opened".to_owned()),
    });
    let Screen::Error { message, .. } = &core.view().screen else {
        panic!("{:?}", core.view().screen);
    };
    assert!(
        message.contains("protected by a password and cannot be opened"),
        "{message}"
    );
    // Leaving works as from any folder.
    let commands = press(&mut core, Key::Up);
    assert!(lists_folder(&commands, "/p/b"), "{commands:?}");
    // Listed again without it: no longer protected; other folders stay.
    core.handle(Event::ArchivesProtected {
        dir: PathBuf::from("/p"),
        archives: Vec::new(),
    });
    assert!(!core.view().protected.contains(Path::new("/p/c.cbz")));
    assert!(core.view().protected.contains(Path::new("/q/x.zip")));
}

#[test]
fn a_protected_archive_is_a_section_of_its_own_kind_without_tiles() {
    let (mut core, scan) = overview_with_nested();
    core.handle(Event::OverviewSection {
        scan,
        dir: PathBuf::from("/p/zz.rar"),
        files: Vec::new(),
    });
    let overview = core.view().overview.clone().unwrap();
    let last = overview.sections.last().unwrap();
    assert_eq!(last.title, "zz.rar");
    assert!(last.protected && last.archive && !last.pending);
    assert!(last.tiles.is_empty());
    // A nested one turns out protected when it is read.
    let dir = PathBuf::from("/p/c.cbz/in.zip");
    core.handle(Event::SectionShown(dir.clone()));
    core.handle(Event::SectionFilled {
        scan,
        dir: dir.clone(),
        found: vec![(dir.clone(), Vec::new())],
    });
    let overview = core.view().overview.clone().unwrap();
    let nested = overview.sections.iter().find(|s| s.dir == dir).unwrap();
    assert!(nested.protected && !nested.pending);
    // It is not asked for again, and the keys pass it.
    assert!(core.handle(Event::SectionShown(dir)).is_empty());
    press(&mut core, Key::Down);
    press(&mut core, Key::Down);
    assert_eq!(core.view().overview.as_ref().unwrap().selected, Some(2));
}
