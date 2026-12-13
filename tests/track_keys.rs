//! Seam 1: the app core choosing the audio track and the subtitles of a
//! video.

use std::path::PathBuf;
use std::sync::Arc;

use pixpixpix::core::{Command, Core, Event, Key, KeyPress};
use pixpixpix::decode::DecodedImage;
use pixpixpix::tracks::Kind;

fn gray() -> DecodedImage {
    DecodedImage {
        width: 1,
        height: 1,
        rgba: Arc::from(vec![0, 0, 0, 255]),
    }
}

fn p(name: &str) -> PathBuf {
    PathBuf::from(format!("/p/{name}"))
}

fn press(core: &mut Core, key: Key) -> Vec<Command> {
    core.handle(Event::Key(KeyPress::plain(key)))
}

/// Showing the first frame of `a.mkv` of `a.mkv`, `b.jpg`, both decoded.
fn browsing() -> Core {
    let (mut core, _) = Core::start(Ok(p("a.mkv")));
    let decoded = |name: &str| Event::Decoded {
        path: p(name),
        result: Ok(gray()),
    };
    core.handle(decoded("a.mkv"));
    core.handle(Event::FirstFrameShown);
    core.handle(Event::FolderListed {
        dir: PathBuf::from("/p"),
        result: Ok(vec![p("a.mkv"), p("b.jpg")]),
    });
    core.handle(decoded("b.jpg"));
    core
}

fn note(core: &Core) -> Option<&str> {
    core.view().note.as_ref().map(|n| n.text.as_str())
}

fn told(core: &mut Core, name: &str, text: &str) {
    core.handle(Event::VideoNote {
        path: p(name),
        text: text.into(),
    });
}

#[test]
fn the_audio_key_asks_the_playing_video_for_its_next_track() {
    let mut core = browsing();
    press(&mut core, Key::Space);
    assert_eq!(press(&mut core, Key::A), [Command::NextTrack(Kind::Audio)]);
}

#[test]
fn a_video_not_started_gets_a_paused_player_first() {
    let mut core = browsing();
    assert_eq!(
        press(&mut core, Key::A),
        [
            Command::PlayVideo {
                path: p("a.mkv"),
                muted: false,
                paused: true
            },
            Command::NextTrack(Kind::Audio)
        ]
    );
    assert_eq!(press(&mut core, Key::A), [Command::NextTrack(Kind::Audio)]);
    assert!(core.view().video.as_ref().is_some_and(|v| !v.playing));
}

#[test]
fn a_photo_has_no_track_to_take() {
    let mut core = browsing();
    press(&mut core, Key::Right);
    assert_eq!(press(&mut core, Key::A), []);
}

#[test]
fn the_track_taken_is_told_until_the_next_key() {
    let mut core = browsing();
    press(&mut core, Key::A);
    told(&mut core, "a.mkv", "Audio 2/2: English");
    assert_eq!(note(&core), Some("Audio 2/2: English"));
    let first = core.view().note.as_ref().map(|n| n.serial);
    press(&mut core, Key::A);
    assert_eq!(note(&core), None);
    told(&mut core, "a.mkv", "Audio 2/2: English");
    assert_ne!(core.view().note.as_ref().map(|n| n.serial), first);
    press(&mut core, Key::Question);
    assert_eq!(note(&core), None);
}

#[test]
fn m_tells_what_it_did_until_the_next_key() {
    let mut core = browsing();
    press(&mut core, Key::M);
    assert_eq!(note(&core), Some("muted"));
    assert!(core.view().note.as_ref().is_some_and(|n| !n.stays));
    press(&mut core, Key::M);
    assert_eq!(note(&core), Some("sound on"));
    press(&mut core, Key::Question);
    assert_eq!(note(&core), None);
    // A photo has no sound: nothing to tell.
    press(&mut core, Key::Right);
    press(&mut core, Key::M);
    assert_eq!(note(&core), None);
}

#[test]
fn a_note_of_another_or_a_stopped_video_is_not_told() {
    let mut core = browsing();
    told(&mut core, "a.mkv", "late");
    assert_eq!(note(&core), None);
    press(&mut core, Key::A);
    told(&mut core, "other.mkv", "late");
    assert_eq!(note(&core), None);
}

#[test]
fn the_key_line_lists_the_audio_key_on_a_video() {
    let mut core = browsing();
    let has = |core: &Core| {
        core.view()
            .key_line
            .keys
            .iter()
            .any(|k| k.keys == "A" && k.action == "audio track")
    };
    assert!(has(&core));
    press(&mut core, Key::Right);
    assert!(!has(&core));
}

#[test]
fn the_subtitle_key_asks_for_the_next_subtitles() {
    let mut core = browsing();
    assert_eq!(
        press(&mut core, Key::J).last(),
        Some(&Command::NextTrack(Kind::Subtitles))
    );
    assert_eq!(
        press(&mut core, Key::J),
        [Command::NextTrack(Kind::Subtitles)]
    );
    told(&mut core, "a.mkv", "Subtitles off");
    assert_eq!(note(&core), Some("Subtitles off"));
    assert!(
        core.view()
            .key_line
            .keys
            .iter()
            .any(|k| k.keys == "J" && k.action == "subtitles")
    );
}
