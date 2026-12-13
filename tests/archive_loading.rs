//! Seam 3: libarchive is looked for in a fixed order and only when an archive
//! is read; missing, the message names the package to install.

use std::path::Path;

use pixpixpix::archive;

#[test]
fn the_library_is_looked_for_by_its_versioned_name_first() {
    let names = archive::LIBRARY_NAMES;
    if cfg!(target_os = "macos") {
        // The system's own comes before Homebrew's.
        assert_eq!(names.first(), Some(&"/usr/lib/libarchive.2.dylib"));
        assert!(names.iter().any(|n| n.starts_with("/opt/homebrew/")));
    } else {
        assert_eq!(names, ["libarchive.so.13", "libarchive.so"]);
    }
}

#[test]
fn a_missing_library_names_what_was_tried_and_the_package_to_install() {
    let Err(error) = archive::load(&["libarchive-that-is-not-there.so"]) else {
        panic!("a library that does not exist was loaded");
    };
    assert!(
        error.starts_with(
            "Archives need libarchive, which was not found (tried libarchive-that-is-not-there.so: "
        ),
        "{error}"
    );
    assert!(error.ends_with(archive::INSTALL_HINT), "{error}");
    if cfg!(target_os = "linux") {
        assert!(error.contains("libarchive13t64 on Debian or Ubuntu"));
        assert!(error.contains("libarchive on Fedora and Arch"));
    }
}

#[test]
fn the_five_archive_types_are_told_by_their_extension() {
    for name in ["a.zip", "a.CBZ", "a.7z", "a.rar", "a.cbr"] {
        assert!(archive::is_archive(Path::new(name)), "{name}");
    }
    for name in ["a.jpg", "zip", "a.tar", "a.zip.txt"] {
        assert!(!archive::is_archive(Path::new(name)), "{name}");
    }
}

#[test]
fn entry_names_that_lead_out_of_the_archive_are_dropped() {
    assert_eq!(archive::normalise("a/b.jpg").as_deref(), Some("a/b.jpg"));
    assert_eq!(
        archive::normalise("./a\\b//c.jpg").as_deref(),
        Some("a/b/c.jpg")
    );
    assert_eq!(
        archive::normalise("/etc/passwd").as_deref(),
        Some("etc/passwd")
    );
    assert_eq!(archive::normalise("../x.jpg"), None);
    assert_eq!(archive::normalise("a/../../x.jpg"), None);
    assert_eq!(archive::normalise(""), None);
    assert_eq!(archive::normalise("./"), None);
}

fn fixture(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// The library, or None with the reason checked when this system has none.
fn library() -> Option<archive::Archive> {
    match archive::load(archive::LIBRARY_NAMES) {
        Ok(library) => Some(library),
        Err(error) => {
            assert!(
                error.starts_with("Archives need libarchive, which was not found"),
                "{error}"
            );
            None
        }
    }
}

#[test]
fn the_entries_of_a_zip_are_listed_without_the_ones_leading_out_of_it() {
    let Some(library) = library() else { return };
    let entries = library.entries(&fixture("comic.cbz")).unwrap();
    let names: Vec<(&str, bool)> = entries.iter().map(|e| (e.path.as_str(), e.dir)).collect();
    assert_eq!(
        names,
        [
            ("2.jpg", false),
            ("10.png", false),
            ("1.jpg", false),
            ("chapter 2", true),
            ("chapter 2/1.jpg", false),
            ("chapter 2/deep/2.png", false),
            ("notes.txt", false),
            ("inner.zip", false),
            ("clip.mp4", false),
        ]
    );
    assert!(entries.iter().all(|e| !e.encrypted));
}

#[test]
fn one_entry_is_read_whole_and_a_missing_one_says_so() {
    let Some(library) = library() else { return };
    let mut bytes = Vec::new();
    let done = library
        .read(
            &fixture("comic.cbz"),
            "chapter 2/1.jpg",
            &mut bytes,
            u64::MAX,
            &|| false,
        )
        .unwrap();
    assert!(done);
    assert_eq!(bytes, std::fs::read(fixture("sample.jpg")).unwrap());
    let missing = library.read(
        &fixture("comic.cbz"),
        "nothing.jpg",
        &mut Vec::new(),
        u64::MAX,
        &|| false,
    );
    assert_eq!(
        missing,
        Err(archive::Error::Other(
            "nothing.jpg is not in the archive".to_owned()
        ))
    );
}

#[test]
fn reading_stops_when_cancelled_and_at_the_limit() {
    let Some(library) = library() else { return };
    let cancelled = library.read(
        &fixture("comic.cbz"),
        "1.jpg",
        &mut Vec::new(),
        u64::MAX,
        &|| true,
    );
    assert_eq!(cancelled, Ok(false));
    let too_large = library.read(&fixture("comic.cbz"), "1.jpg", &mut Vec::new(), 10, &|| {
        false
    });
    assert_eq!(
        too_large,
        Err(archive::Error::Other(
            "the file inside the archive is too large".to_owned()
        ))
    );
}

#[test]
fn a_password_protected_archive_is_told_and_its_file_is_not_read() {
    let Some(library) = library() else { return };
    assert!(library.protected(&fixture("protected.zip")));
    assert!(!library.protected(&fixture("comic.cbz")));
    let read = library.read(
        &fixture("protected.zip"),
        "secret.jpg",
        &mut Vec::new(),
        u64::MAX,
        &|| false,
    );
    assert_eq!(read, Err(archive::Error::Protected));
    assert_eq!(
        archive::Error::Protected.to_string(),
        "protected by a password and cannot be opened"
    );
}

#[test]
fn a_file_that_is_no_archive_is_an_error_not_a_crash() {
    let Some(library) = library() else { return };
    assert!(library.entries(&fixture("sample.jpg")).is_err());
    assert!(library.entries(&fixture("not-there.zip")).is_err());
    assert!(!library.protected(&fixture("sample.jpg")));
}
