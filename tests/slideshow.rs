//! Seam 1: the app core running the slideshow: the photos of the folder
//! alone on the screen, one after the other, blending.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use pixpixpix::core::{Command, Core, Event, Key, KeyPress, Screen, ShowKind};
use pixpixpix::decode::DecodedImage;
use pixpixpix::settings::Settings;

fn gray(value: u8) -> DecodedImage {
    DecodedImage {
        width: 1,
        height: 1,
        rgba: Arc::from(vec![value, value, value, 255]),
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

fn shift_f(core: &mut Core) -> Vec<Command> {
    rest(core.handle(Event::Key(KeyPress {
        shift: true,
        ..KeyPress::plain(Key::F)
    })))
}

fn decoded(core: &mut Core, name: &str, value: u8) -> Vec<Command> {
    core.handle(Event::Decoded {
        path: p(name),
        result: Ok(gray(value)),
    })
}

/// Showing `a.jpg` of `a.jpg`, `b.mkv`, `c.jpg`, `d.jpg`, all decoded, each
/// its own gray: 1, 2, 3, 4.
fn browsing() -> Core {
    let (mut core, _) = Core::start(Ok(p("a.jpg")));
    decoded(&mut core, "a.jpg", 1);
    core.handle(Event::FirstFrameShown);
    core.handle(Event::FolderListed {
        dir: PathBuf::from("/p"),
        result: Ok(vec![p("a.jpg"), p("b.mkv"), p("c.jpg"), p("d.jpg")]),
    });
    decoded(&mut core, "b.mkv", 2);
    decoded(&mut core, "c.jpg", 3);
    decoded(&mut core, "d.jpg", 4);
    core
}

/// [`browsing`] with the slideshow started.
fn running() -> Core {
    let mut core = browsing();
    shift_f(&mut core);
    core
}

fn shown(core: &Core) -> Option<String> {
    match &core.view().screen {
        Screen::Image { path, .. } => path.file_name().map(|n| n.to_string_lossy().into_owned()),
        _ => None,
    }
}

fn slides(core: &Core) -> bool {
    core.view().show.is_some_and(|s| s.kind == ShowKind::Slides)
}

/// What blends out, and how much of it is left.
fn blend(core: &Core) -> Option<(String, f32)> {
    core.view().blend.as_ref().map(|b| {
        let name = b.path.file_name().unwrap().to_string_lossy().into_owned();
        (name, b.opacity)
    })
}

/// A tick `millis` after `start`.
fn tick(core: &mut Core, start: Instant, millis: u64) -> Vec<Command> {
    core.handle(Event::Tick(start + Duration::from_millis(millis)))
}

#[test]
fn shift_f_on_a_photo_starts_the_slideshow_on_the_whole_screen() {
    let mut core = browsing();
    assert_eq!(shift_f(&mut core), [Command::SetFullscreen(true)]);
    assert!(slides(&core));
    assert_eq!(shown(&core).as_deref(), Some("a.jpg"));
    // A tick is asked for at once.
    assert_eq!(core.view().next_frame_in, Some(Duration::ZERO));
    assert!(!core.view().fullscreen);
}

#[test]
fn a_photo_stays_its_time_then_the_next_one_comes_and_videos_are_skipped() {
    let mut core = running();
    let start = Instant::now();
    tick(&mut core, start, 0);
    // 5 s to stay and 1 s the blend takes, by default.
    assert_eq!(core.view().next_frame_in, Some(Duration::from_secs(6)));
    tick(&mut core, start, 5_900);
    assert_eq!(shown(&core).as_deref(), Some("a.jpg"));
    assert_eq!(core.view().next_frame_in, Some(Duration::from_millis(100)));
    tick(&mut core, start, 6_000);
    assert_eq!(shown(&core).as_deref(), Some("c.jpg"));
    tick(&mut core, start, 6_010);
    tick(&mut core, start, 12_010);
    assert_eq!(shown(&core).as_deref(), Some("d.jpg"));
}

#[test]
fn after_the_last_photo_the_first_one_comes_again() {
    let mut core = browsing();
    press(&mut core, Key::Right);
    press(&mut core, Key::Right);
    press(&mut core, Key::Right);
    assert_eq!(shown(&core).as_deref(), Some("d.jpg"));
    shift_f(&mut core);
    let start = Instant::now();
    tick(&mut core, start, 0);
    tick(&mut core, start, 6_000);
    assert_eq!(shown(&core).as_deref(), Some("a.jpg"));
}

#[test]
fn the_photo_left_blends_out_over_the_one_that_comes() {
    let mut core = running();
    let start = Instant::now();
    tick(&mut core, start, 0);
    assert_eq!(blend(&core), None);
    tick(&mut core, start, 6_000);
    // All of it is left until the photo that comes is on screen.
    assert_eq!(blend(&core), Some(("a.jpg".into(), 1.0)));
    assert_eq!(core.view().next_frame_in, Some(Duration::ZERO));
    tick(&mut core, start, 6_100);
    assert_eq!(blend(&core), Some(("a.jpg".into(), 1.0)));
    tick(&mut core, start, 6_350);
    let (name, left) = blend(&core).unwrap();
    assert_eq!(name, "a.jpg");
    assert!((left - 0.75).abs() < 0.01, "{left}");
    assert_eq!(core.view().next_frame_in, Some(Duration::ZERO));
    tick(&mut core, start, 7_100);
    assert_eq!(blend(&core), None);
    assert_eq!(core.view().next_frame_in, Some(Duration::from_secs(5)));
}

#[test]
fn the_times_are_the_settings_and_no_blend_cuts() {
    let mut core = browsing();
    core.handle(Event::SettingsLoaded(Ok(Settings {
        slide_seconds: 2,
        blend_seconds: 0,
        ..Settings::default()
    })));
    shift_f(&mut core);
    let start = Instant::now();
    tick(&mut core, start, 0);
    assert_eq!(core.view().next_frame_in, Some(Duration::from_secs(2)));
    tick(&mut core, start, 2_000);
    assert_eq!(shown(&core).as_deref(), Some("c.jpg"));
    assert_eq!(blend(&core), None);
}

#[test]
fn a_photo_not_decoded_yet_is_waited_for() {
    let (mut core, _) = Core::start(Ok(p("a.jpg")));
    decoded(&mut core, "a.jpg", 1);
    core.handle(Event::FirstFrameShown);
    core.handle(Event::FolderListed {
        dir: PathBuf::from("/p"),
        result: Ok(vec![p("a.jpg"), p("c.jpg")]),
    });
    shift_f(&mut core);
    let start = Instant::now();
    tick(&mut core, start, 0);
    tick(&mut core, start, 6_000);
    assert!(matches!(core.view().screen, Screen::Loading { .. }));
    // Its time has not begun: the photo before is all there is to see.
    tick(&mut core, start, 60_000);
    assert_eq!(blend(&core), Some(("a.jpg".into(), 1.0)));
    decoded(&mut core, "c.jpg", 3);
    assert_eq!(shown(&core).as_deref(), Some("c.jpg"));
    tick(&mut core, start, 60_500);
    tick(&mut core, start, 61_000);
    let (_, left) = blend(&core).unwrap();
    assert!((left - 0.5).abs() < 0.01, "{left}");
}

#[test]
fn a_file_that_cannot_be_shown_is_skipped() {
    let (mut core, _) = Core::start(Ok(p("a.jpg")));
    decoded(&mut core, "a.jpg", 1);
    core.handle(Event::FirstFrameShown);
    core.handle(Event::FolderListed {
        dir: PathBuf::from("/p"),
        result: Ok(vec![p("a.jpg"), p("bad.jpg"), p("c.jpg")]),
    });
    decoded(&mut core, "c.jpg", 3);
    shift_f(&mut core);
    let start = Instant::now();
    tick(&mut core, start, 0);
    tick(&mut core, start, 6_000);
    // Not known to be broken yet: it is gone to, and left once it is.
    assert!(matches!(core.view().screen, Screen::Loading { .. }));
    core.handle(Event::Decoded {
        path: p("bad.jpg"),
        result: Err("broken".into()),
    });
    tick(&mut core, start, 6_010);
    assert_eq!(shown(&core).as_deref(), Some("c.jpg"));
    // The next round leaves it out.
    tick(&mut core, start, 6_020);
    tick(&mut core, start, 12_020);
    assert_eq!(shown(&core).as_deref(), Some("a.jpg"));
    tick(&mut core, start, 12_030);
    tick(&mut core, start, 18_030);
    assert_eq!(shown(&core).as_deref(), Some("c.jpg"));
}

#[test]
fn the_only_photo_of_a_folder_stays() {
    let (mut core, _) = Core::start(Ok(p("a.jpg")));
    decoded(&mut core, "a.jpg", 1);
    core.handle(Event::FirstFrameShown);
    core.handle(Event::FolderListed {
        dir: PathBuf::from("/p"),
        result: Ok(vec![p("a.jpg"), p("b.mkv")]),
    });
    shift_f(&mut core);
    let start = Instant::now();
    tick(&mut core, start, 0);
    assert_eq!(tick(&mut core, start, 6_000), []);
    assert_eq!(shown(&core).as_deref(), Some("a.jpg"));
    assert_eq!(blend(&core), None);
    assert_eq!(core.view().next_frame_in, Some(Duration::from_secs(5)));
    assert!(slides(&core));
}

#[test]
fn space_holds_the_photo_and_the_time_starts_anew_after() {
    let mut core = running();
    let start = Instant::now();
    tick(&mut core, start, 0);
    tick(&mut core, start, 5_000);
    assert_eq!(press(&mut core, Key::Space), []);
    assert_eq!(core.view().next_frame_in, None);
    let note = core.view().note.as_ref().unwrap();
    assert_eq!((note.text.as_str(), note.stays), ("paused", true));
    assert_eq!(tick(&mut core, start, 60_000), []);
    assert_eq!(shown(&core).as_deref(), Some("a.jpg"));
    // A key that does nothing leaves it said.
    press(&mut core, Key::X);
    assert!(core.view().note.is_some());
    press(&mut core, Key::Space);
    assert_eq!(core.view().note, None);
    assert_eq!(core.view().next_frame_in, Some(Duration::ZERO));
    tick(&mut core, start, 61_000);
    tick(&mut core, start, 66_000);
    assert_eq!(shown(&core).as_deref(), Some("a.jpg"));
    tick(&mut core, start, 67_000);
    assert_eq!(shown(&core).as_deref(), Some("c.jpg"));
}

#[test]
fn the_arrows_step_at_once_without_a_blend_and_the_time_starts_anew() {
    let mut core = running();
    let start = Instant::now();
    tick(&mut core, start, 0);
    tick(&mut core, start, 5_000);
    press(&mut core, Key::Right);
    assert_eq!(shown(&core).as_deref(), Some("c.jpg"));
    assert_eq!(blend(&core), None);
    tick(&mut core, start, 5_100);
    tick(&mut core, start, 11_000);
    assert_eq!(shown(&core).as_deref(), Some("c.jpg"));
    // Back over the video, and around the start.
    press(&mut core, Key::Left);
    assert_eq!(shown(&core).as_deref(), Some("a.jpg"));
    press(&mut core, Key::Left);
    assert_eq!(shown(&core).as_deref(), Some("d.jpg"));
    // A step during a blend ends the blend.
    tick(&mut core, start, 20_000);
    tick(&mut core, start, 26_000);
    assert!(blend(&core).is_some());
    press(&mut core, Key::Right);
    assert_eq!(blend(&core), None);
}

#[test]
fn escape_and_shift_f_leave_on_the_photo_shown() {
    for shift in [false, true] {
        let mut core = running();
        let start = Instant::now();
        tick(&mut core, start, 0);
        tick(&mut core, start, 6_000);
        let leave = KeyPress {
            shift,
            ..KeyPress::plain(if shift { Key::F } else { Key::Escape })
        };
        assert_eq!(
            rest(core.handle(Event::Key(leave))),
            [Command::SetFullscreen(false)]
        );
        assert!(core.view().show.is_none());
        assert_eq!(shown(&core).as_deref(), Some("c.jpg"));
        assert_eq!(blend(&core), None);
        assert_eq!(core.view().next_frame_in, None);
        assert_eq!(tick(&mut core, start, 60_000), []);
        assert_eq!(shown(&core).as_deref(), Some("c.jpg"));
    }
}

#[test]
fn the_keys_of_the_image_view_do_nothing_in_the_slideshow() {
    let mut core = running();
    for key in [
        Key::X,
        Key::G,
        Key::T,
        Key::I,
        Key::P,
        Key::N,
        Key::B,
        Key::Tab,
        Key::L,
        Key::R,
        Key::S,
        Key::F,
        Key::Enter,
        Key::M,
        Key::A,
        Key::J,
        Key::Up,
        Key::Plus,
    ] {
        assert_eq!(press(&mut core, key), [], "{key:?}");
    }
    assert!(slides(&core));
    assert_eq!(shown(&core).as_deref(), Some("a.jpg"));
    assert_eq!(
        core.handle(Event::Key(KeyPress::command(Key::Q))),
        [Command::Quit]
    );
}

#[test]
fn the_slideshow_ends_when_the_folder_has_nothing_left() {
    let mut core = running();
    let commands = core.handle(Event::FolderListed {
        dir: PathBuf::from("/p"),
        result: Ok(Vec::new()),
    });
    assert!(
        commands.contains(&Command::SetFullscreen(false)),
        "{commands:?}"
    );
    assert!(core.view().show.is_none());
}

#[test]
fn nothing_to_show_alone_while_a_file_is_broken_or_the_overview_is_open() {
    let (mut core, _) = Core::start(Ok(p("bad.jpg")));
    core.handle(Event::Decoded {
        path: p("bad.jpg"),
        result: Err("broken".into()),
    });
    assert_eq!(shift_f(&mut core), []);
    assert!(core.view().show.is_none());
    let mut core = browsing();
    press(&mut core, Key::R);
    assert_eq!(shift_f(&mut core), []);
    assert!(core.view().show.is_none());
}
