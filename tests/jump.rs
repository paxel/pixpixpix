//! Seam 1: the app core jumping to a typed time in a video.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use pixpixpix::core::{Command, Core, Event, JumpView, Key, KeyPress, VideoStep};
use pixpixpix::decode::DecodedImage;
use pixpixpix::video;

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

fn shift(core: &mut Core, key: Key) -> Vec<Command> {
    core.handle(Event::Key(KeyPress {
        shift: true,
        ..KeyPress::plain(key)
    }))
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

fn field(core: &Core) -> Option<(&str, bool)> {
    core.view()
        .jump
        .as_ref()
        .map(|j| (j.text.as_str(), j.error))
}

fn typed(core: &mut Core, text: &str) -> Vec<Command> {
    core.handle(Event::JumpEdited(text.into()));
    core.handle(Event::JumpEntered)
}

#[test]
fn a_typed_time_is_read_from_the_right() {
    for (text, seconds) in [
        ("02:23:10", 8590),
        ("2:23:10", 8590),
        ("23:10", 1390),
        ("45", 45),
        ("90", 90),
        (" 1:05 ", 65),
        ("0", 0),
        ("100:00:00", 360_000),
    ] {
        assert_eq!(video::seconds(text), Some(seconds), "{text}");
    }
    for text in [
        "",
        ":",
        "1:",
        ":5",
        "1:60",
        "1:75:00",
        "1:2:3:4",
        "abc",
        "1.5",
        "-5",
        "+5",
        "1 :05",
        "99999999999",
        "4294967295:00",
    ] {
        assert_eq!(video::seconds(text), None, "{text}");
    }
}

#[test]
fn shift_g_on_a_video_asks_for_the_time_from_where_it_stands() {
    let mut core = browsing();
    assert_eq!(shift(&mut core, Key::G), []);
    assert_eq!(field(&core), Some(("0:00", false)));
    assert!(core.view().overview.is_none());
    core.handle(Event::JumpClosed);
    press(&mut core, Key::Space);
    core.handle(Event::VideoLength {
        path: p("a.mkv"),
        length: Duration::from_secs(7080),
    });
    core.handle(Event::VideoFrame {
        path: p("a.mkv"),
        image: gray(),
        position: Duration::from_secs(2530),
    });
    shift(&mut core, Key::G);
    assert_eq!(field(&core), Some(("0:42:10", false)));
}

#[test]
fn return_jumps_and_closes_the_field() {
    let mut core = browsing();
    press(&mut core, Key::Space);
    shift(&mut core, Key::G);
    assert_eq!(
        typed(&mut core, "02:23:10"),
        [Command::SeekVideo(VideoStep::To(8590))]
    );
    assert_eq!(field(&core), None);
    // The film plays on.
    assert!(core.view().video.as_ref().is_some_and(|v| v.playing));
}

#[test]
fn a_video_not_started_gets_a_paused_player_and_stays_paused() {
    let mut core = browsing();
    core.handle(Event::OpenJump);
    assert_eq!(
        typed(&mut core, "45"),
        [
            Command::PlayVideo {
                path: p("a.mkv"),
                muted: false,
                paused: true
            },
            Command::SeekVideo(VideoStep::To(45))
        ]
    );
    assert!(core.view().video.as_ref().is_some_and(|v| !v.playing));
}

#[test]
fn what_is_no_time_stays_in_the_field_marked() {
    let mut core = browsing();
    shift(&mut core, Key::G);
    assert_eq!(typed(&mut core, "1:75"), []);
    assert_eq!(field(&core), Some(("1:75", true)));
    core.handle(Event::JumpEdited("1:7".into()));
    assert_eq!(
        core.view().jump,
        Some(JumpView {
            text: "1:7".into(),
            error: false
        })
    );
}

#[test]
fn the_field_takes_every_key_and_escape_closes_it() {
    let mut core = browsing();
    shift(&mut core, Key::G);
    for key in [Key::X, Key::Space, Key::G, Key::Right, Key::F] {
        assert_eq!(press(&mut core, key), [], "{key:?}");
    }
    assert!(field(&core).is_some());
    assert_eq!(
        core.handle(Event::Key(KeyPress::command(Key::Q))),
        [Command::Quit]
    );
    core.handle(Event::JumpEdited("5".into()));
    assert_eq!(
        press(&mut core, Key::Enter).last(),
        Some(&Command::SeekVideo(VideoStep::To(5)))
    );
    shift(&mut core, Key::G);
    assert_eq!(press(&mut core, Key::Escape), []);
    assert_eq!(field(&core), None);
    // Nothing is open to take these.
    assert_eq!(core.handle(Event::JumpEntered), []);
    core.handle(Event::JumpEdited("5".into()));
    assert_eq!(field(&core), None);
}

#[test]
fn a_photo_or_the_overview_has_no_time_to_jump_to() {
    let mut core = browsing();
    press(&mut core, Key::Right);
    core.handle(Event::OpenJump);
    assert_eq!(field(&core), None);
    // On a photo `Shift`+`G` is `G`: the overview.
    shift(&mut core, Key::G);
    assert!(core.view().overview.is_some());
    assert_eq!(field(&core), None);
}

#[test]
fn the_field_goes_with_its_video() {
    let mut core = browsing();
    shift(&mut core, Key::G);
    core.handle(Event::Navigate { forward: true });
    assert_eq!(field(&core), None);
}

#[test]
fn movie_mode_jumps_too_and_says_where_it_landed() {
    let mut core = browsing();
    shift(&mut core, Key::F);
    shift(&mut core, Key::G);
    assert_eq!(field(&core), Some(("0:00", false)));
    assert_eq!(
        typed(&mut core, "1:00"),
        [Command::SeekVideo(VideoStep::To(60))]
    );
    assert!(core.view().show.is_some());
    core.handle(Event::VideoFrame {
        path: p("a.mkv"),
        image: gray(),
        position: Duration::from_secs(60),
    });
    core.handle(Event::VideoSeeked(p("a.mkv")));
    assert_eq!(
        core.view().note.as_ref().map(|n| n.text.as_str()),
        Some("1:00")
    );
}

#[test]
fn the_key_line_lists_the_jump_on_a_video() {
    let core = browsing();
    assert!(
        core.view()
            .key_line
            .keys
            .iter()
            .any(|k| k.keys == "Shift+G" && k.action == "jump to time")
    );
}
