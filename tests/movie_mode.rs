//! Seam 1: the app core in movie mode: a film alone on the screen.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use pixpixpix::core::{Command, Core, Event, Key, KeyPress, ShowKind, VideoStep};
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

/// The commands without what they say about the screen staying awake;
/// `tests/awake.rs` has that.
fn rest(mut commands: Vec<Command>) -> Vec<Command> {
    commands.retain(|c| !matches!(c, Command::StayAwake(_)));
    commands
}

fn press(core: &mut Core, key: Key) -> Vec<Command> {
    rest(core.handle(Event::Key(KeyPress::plain(key))))
}

fn shift(key: Key) -> KeyPress {
    KeyPress {
        shift: true,
        ..KeyPress::plain(key)
    }
}

fn shift_f(core: &mut Core) -> Vec<Command> {
    rest(core.handle(Event::Key(shift(Key::F))))
}

fn play_a() -> Command {
    Command::PlayVideo {
        path: p("a.mkv"),
        muted: false,
        paused: false,
    }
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

/// [`browsing`] in movie mode.
fn watching() -> Core {
    let mut core = browsing();
    shift_f(&mut core);
    core
}

fn film(core: &Core) -> bool {
    core.view().show.is_some_and(|s| s.kind == ShowKind::Film)
}

fn note(core: &Core) -> Option<(&str, bool)> {
    core.view()
        .note
        .as_ref()
        .map(|n| (n.text.as_str(), n.stays))
}

/// A frame of `a.mkv` at `seconds`.
fn frame(core: &mut Core, seconds: u64) {
    core.handle(Event::VideoFrame {
        path: p("a.mkv"),
        image: gray(),
        position: Duration::from_secs(seconds),
    });
}

fn length(core: &mut Core, seconds: u64) {
    core.handle(Event::VideoLength {
        path: p("a.mkv"),
        length: Duration::from_secs(seconds),
    });
}

/// [`watching`] `a.mkv` in a folder of `a.mkv`, `b.jpg`, `c.mkv`; `c.mkv` is
/// not decoded yet.
fn watching_a_series() -> Core {
    let mut core = browsing();
    core.handle(Event::FolderListed {
        dir: PathBuf::from("/p"),
        result: Ok(vec![p("a.mkv"), p("b.jpg"), p("c.mkv")]),
    });
    shift_f(&mut core);
    core
}

#[test]
fn e_turns_the_next_episode_on_and_off_and_says_so() {
    let mut core = watching();
    press(&mut core, Key::E);
    assert_eq!(note(&core), Some(("next episode on", false)));
    press(&mut core, Key::E);
    assert_eq!(note(&core), Some(("next episode off", false)));
    assert!(film(&core));
}

#[test]
fn with_the_next_episode_on_the_next_video_of_the_folder_starts_when_a_film_ends() {
    let mut core = watching_a_series();
    press(&mut core, Key::E);
    core.handle(Event::VideoEnded(p("a.mkv")));
    // The photo between them is skipped; movie mode waits for the episode.
    assert!(film(&core));
    let commands = rest(core.handle(Event::Decoded {
        path: p("c.mkv"),
        result: Ok(gray()),
    }));
    assert!(commands.contains(&Command::PlayVideo {
        path: p("c.mkv"),
        muted: false,
        paused: false,
    }));
    assert!(film(&core));
    // After the last video the film stops as without it.
    core.handle(Event::VideoEnded(p("c.mkv")));
    assert!(!film(&core));
}

#[test]
fn without_the_next_episode_a_film_that_ends_leaves_movie_mode() {
    let mut core = watching_a_series();
    core.handle(Event::VideoEnded(p("a.mkv")));
    assert!(!film(&core));
    assert!(core.view().video.as_ref().is_some_and(|v| !v.playing));
}

#[test]
fn an_episode_that_cannot_be_shown_ends_movie_mode() {
    let mut core = watching_a_series();
    press(&mut core, Key::E);
    core.handle(Event::VideoEnded(p("a.mkv")));
    core.handle(Event::Decoded {
        path: p("c.mkv"),
        result: Err("broken".to_owned()),
    });
    assert!(!film(&core));
}

#[test]
fn shift_f_on_a_video_plays_it_alone_on_the_whole_screen() {
    let mut core = browsing();
    assert_eq!(shift_f(&mut core), [play_a(), Command::SetFullscreen(true)]);
    assert!(film(&core));
    assert!(core.view().video.as_ref().is_some_and(|v| v.playing));
    // `f` keeps its own state.
    assert!(!core.view().fullscreen);
}

#[test]
fn a_playing_or_paused_film_goes_on_from_where_it_stands() {
    let mut core = browsing();
    press(&mut core, Key::Space);
    assert_eq!(shift_f(&mut core), [Command::SetFullscreen(true)]);
    shift_f(&mut core);
    press(&mut core, Key::Space);
    assert_eq!(
        shift_f(&mut core),
        [Command::ResumeVideo, Command::SetFullscreen(true)]
    );
}

#[test]
fn a_window_already_fullscreen_stays_so_in_and_out() {
    let mut core = browsing();
    press(&mut core, Key::F);
    assert_eq!(shift_f(&mut core), [play_a()]);
    assert_eq!(shift_f(&mut core), []);
    assert!(!film(&core));
    assert!(core.view().fullscreen);
}

#[test]
fn escape_and_shift_f_leave_and_the_film_keeps_its_state() {
    for leave in [KeyPress::plain(Key::Escape), shift(Key::F)] {
        let mut core = watching();
        assert_eq!(
            rest(core.handle(Event::Key(leave))),
            [Command::SetFullscreen(false)]
        );
        assert!(!film(&core));
        assert!(core.view().video.as_ref().is_some_and(|v| v.playing));
        assert_eq!(core.view().note, None);
        // Back in the image view: `Esc` has nothing left to close.
        assert_eq!(press(&mut core, Key::Space), [Command::PauseVideo]);
    }
}

#[test]
fn bare_arrows_seek_and_no_other_file_is_stepped_to() {
    let mut core = watching();
    frame(&mut core, 0);
    assert_eq!(
        press(&mut core, Key::Right),
        [Command::SeekVideo(VideoStep::Seconds(10))]
    );
    core.handle(Event::VideoSeeked(p("a.mkv")));
    assert_eq!(
        press(&mut core, Key::Left),
        [Command::SeekVideo(VideoStep::Seconds(-10))]
    );
    core.handle(Event::VideoSeeked(p("a.mkv")));
    let mut thirty = KeyPress::command(Key::Right);
    assert_eq!(
        core.handle(Event::Key(thirty)),
        [Command::SeekVideo(VideoStep::Seconds(30))]
    );
    core.handle(Event::VideoSeeked(p("a.mkv")));
    thirty.alt = true;
    thirty.key = Key::Left;
    assert_eq!(
        rest(core.handle(Event::Key(thirty))),
        [Command::SeekVideo(VideoStep::Frames(-1))]
    );
    assert!(film(&core));
    assert!(
        matches!(&core.view().screen, pixpixpix::core::Screen::Image { path, .. } if *path == p("a.mkv"))
    );
}

#[test]
fn the_keys_of_the_image_view_do_nothing_in_movie_mode() {
    let mut core = watching();
    for key in [
        Key::D,
        Key::G,
        Key::T,
        Key::I,
        Key::P,
        Key::N,
        Key::B,
        Key::Tab,
        Key::L,
        Key::R,
        Key::O,
        Key::S,
        Key::F,
        Key::F1,
        Key::Enter,
        Key::C,
        Key::U,
        Key::Up,
        Key::Plus,
        Key::Num1,
    ] {
        assert_eq!(press(&mut core, key), [], "{key:?}");
    }
    assert!(film(&core));
    let view = core.view();
    assert!(view.overview.is_none() && view.metadata.is_none() && view.dir_column.is_none());
    assert!(!view.settings_open && view.about.is_none() && !view.fullscreen);
    assert_eq!(
        core.handle(Event::Key(KeyPress::command(Key::Q))),
        [Command::Quit]
    );
}

#[test]
fn sound_and_tracks_keep_their_keys() {
    let mut core = watching();
    assert_eq!(press(&mut core, Key::M), [Command::MuteVideo(true)]);
    assert_eq!(press(&mut core, Key::A), [Command::NextTrack(Kind::Audio)]);
    assert_eq!(
        press(&mut core, Key::J),
        [Command::NextTrack(Kind::Subtitles)]
    );
    core.handle(Event::VideoNote {
        path: p("a.mkv"),
        text: "Subtitles off".into(),
    });
    assert_eq!(note(&core), Some(("Subtitles off", false)));
}

#[test]
fn a_paused_film_says_where_it_stands_until_it_plays_on() {
    let mut core = watching();
    length(&mut core, 7080);
    frame(&mut core, 2530);
    assert_eq!(note(&core), None);
    assert_eq!(press(&mut core, Key::Space), [Command::PauseVideo]);
    assert_eq!(note(&core), Some(("0:42:10 / 1:58:00 paused", true)));
    // Another key leaves it standing; a track taken stays as well.
    press(&mut core, Key::D);
    assert_eq!(note(&core), Some(("0:42:10 / 1:58:00 paused", true)));
    press(&mut core, Key::A);
    core.handle(Event::VideoNote {
        path: p("a.mkv"),
        text: "Audio 1/1: German".into(),
    });
    assert_eq!(note(&core), Some(("Audio 1/1: German", true)));
    assert_eq!(press(&mut core, Key::Space), [Command::ResumeVideo]);
    assert_eq!(note(&core), None);
}

#[test]
fn a_seek_says_where_it_landed_for_a_moment() {
    let mut core = watching();
    frame(&mut core, 50);
    press(&mut core, Key::Right);
    assert_eq!(note(&core), None);
    frame(&mut core, 60);
    core.handle(Event::VideoSeeked(p("a.mkv")));
    // A short film of unknown length shows minutes and seconds only.
    assert_eq!(note(&core), Some(("1:00", false)));
    length(&mut core, 90);
    press(&mut core, Key::Right);
    press(&mut core, Key::Right);
    frame(&mut core, 70);
    core.handle(Event::VideoSeeked(p("a.mkv")));
    // The second step is still to take.
    assert_eq!(note(&core), None);
    frame(&mut core, 80);
    core.handle(Event::VideoSeeked(p("a.mkv")));
    assert_eq!(note(&core), Some(("1:20 / 1:30", false)));
}

#[test]
fn a_jump_past_the_end_says_that_the_film_is_paused_there() {
    let mut core = watching();
    length(&mut core, 90);
    press(&mut core, Key::Right);
    frame(&mut core, 89);
    core.handle(Event::VideoPaused(p("a.mkv")));
    assert_eq!(note(&core), Some(("1:29 / 1:30 paused", true)));
}

#[test]
fn a_film_played_to_its_end_leaves_movie_mode() {
    let mut core = watching();
    assert_eq!(
        rest(core.handle(Event::VideoEnded(p("a.mkv")))),
        [Command::StopVideo, Command::SetFullscreen(false)]
    );
    assert!(!film(&core));
    assert!(core.view().video.as_ref().is_some_and(|v| !v.playing));
}

#[test]
fn a_film_that_fails_or_goes_away_leaves_movie_mode() {
    let mut core = watching();
    let commands = rest(core.handle(Event::VideoFailed {
        path: p("a.mkv"),
        message: "broken".into(),
    }));
    assert_eq!(commands.last(), Some(&Command::SetFullscreen(false)));
    assert!(!film(&core));
    assert!(
        core.view()
            .video
            .as_ref()
            .is_some_and(|v| v.error.is_some())
    );

    let mut core = watching();
    let commands = core.handle(Event::FolderListed {
        dir: PathBuf::from("/p"),
        result: Ok(vec![p("b.jpg")]),
    });
    assert!(
        commands.contains(&Command::SetFullscreen(false)),
        "{commands:?}"
    );
    assert!(!film(&core));
}

#[test]
fn movie_mode_is_for_videos_in_the_image_view_only() {
    // The overview is open.
    let mut core = browsing();
    press(&mut core, Key::G);
    assert_eq!(shift_f(&mut core), []);
    assert!(core.view().show.is_none());
    // The tools are open.
    let mut core = browsing();
    press(&mut core, Key::P);
    assert_eq!(shift_f(&mut core), []);
    assert!(core.view().show.is_none());
    // The settings screen takes every key.
    let mut core = browsing();
    press(&mut core, Key::S);
    assert_eq!(shift_f(&mut core), []);
    assert!(core.view().show.is_none());
}

#[test]
fn a_late_length_of_another_video_is_ignored() {
    let mut core = watching();
    core.handle(Event::VideoLength {
        path: p("other.mkv"),
        length: Duration::from_secs(7080),
    });
    frame(&mut core, 5);
    press(&mut core, Key::Space);
    assert_eq!(note(&core), Some(("0:05 paused", true)));
}
