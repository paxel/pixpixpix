//! What the metadata view shows of a video: its length, picture and tracks,
//! read by a helper process.

#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use pixpixpix::helper;
use pixpixpix::metadata::Field;
use pixpixpix::tracks;
use pixpixpix::video;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn real_helper() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_pixpixpix"));
    command.args([helper::FLAG, helper::INFO]);
    command
}

fn fake_helper(script: &str) -> Command {
    let mut command = Command::new("sh");
    command.arg("-c").arg(script);
    command
}

fn pairs(fields: &[Field]) -> Vec<(&str, &str)> {
    fields.iter().map(|f| (f.label, f.value.as_str())).collect()
}

#[test]
fn a_film_shows_length_picture_and_a_line_per_track() {
    let tracks = tracks::parse(
        r#"[{"id":1,"type":"video","codec":"hevc","demux-w":3840,"demux-h":1600,"demux-fps":24.0},{"id":1,"type":"audio","lang":"deu","codec":"eac3","demux-channel-count":6},{"id":2,"type":"audio","lang":"eng","title":"Commentary","codec":"aac","demux-channel-count":2},{"id":1,"type":"sub","lang":"eng","codec":"subrip"}]"#,
    );
    let fields = video::info_fields(Some(Duration::from_secs(7080)), &tracks);
    assert_eq!(
        pairs(&fields),
        [
            ("Length", "1:58:00"),
            ("Picture", "3840 × 1600"),
            ("Frame rate", "24 fps"),
            ("Video", "hevc"),
            ("Audio", "German, eac3, 5.1"),
            ("Audio", "English (Commentary), aac, stereo"),
            ("Subtitles", "English, subrip"),
        ]
    );
}

#[test]
fn what_is_unknown_is_left_out() {
    assert_eq!(video::info_fields(None, &[]), []);
    let tracks = tracks::parse(r#"[{"id":1,"type":"video","demux-fps":29.97003}]"#);
    let fields = video::info_fields(Some(Duration::from_secs(75)), &tracks);
    assert_eq!(
        pairs(&fields),
        [("Length", "1:15"), ("Frame rate", "29.97 fps")]
    );
}

#[test]
fn a_time_is_told_with_or_without_hours() {
    let at = Duration::from_millis(8_590_900);
    assert_eq!(video::clock(at, true), "2:23:10");
    assert_eq!(video::clock(at, false), "143:10");
    assert_eq!(video::clock(Duration::from_secs(5), true), "0:00:05");
    assert_eq!(video::clock(Duration::ZERO, false), "0:00");
}

#[test]
fn the_helper_reads_the_clip() {
    let fields = video::info_with(real_helper(), &fixture("clip.mp4"));
    // Without libmpv there is nothing to add to the file fields.
    if fields.is_empty() {
        return;
    }
    let shown = pairs(&fields);
    assert!(shown.contains(&("Picture", "64 × 32")), "{shown:?}");
    assert!(
        shown.iter().any(|(label, _)| *label == "Length"),
        "{shown:?}"
    );
    assert!(
        shown.iter().any(|(label, _)| *label == "Video"),
        "{shown:?}"
    );
}

#[test]
fn a_file_that_is_no_video_or_a_helper_that_fails_adds_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let broken = dir.path().join("clip.mp4");
    std::fs::write(&broken, b"not a video").unwrap();
    assert_eq!(video::info_with(real_helper(), &broken), []);
    for script in [
        "kill -9 $$",
        "cat > /dev/null",
        "cat > /dev/null; printf 'xx'",
    ] {
        assert_eq!(
            video::info_with(fake_helper(script), &broken),
            [],
            "{script}"
        );
    }
    let missing = Command::new("/nonexistent/pixpixpix-helper");
    assert_eq!(video::info_with(missing, &broken), []);
}
