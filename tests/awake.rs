//! The screen is kept awake while the film of movie mode plays or the
//! slideshow runs, and may sleep again when they pause or end.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use pixpixpix::awake::Awake;
use pixpixpix::core::{Command, Core, Event, Key, KeyPress};
use pixpixpix::decode::DecodedImage;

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

fn shift_f(core: &mut Core) -> Vec<Command> {
    core.handle(Event::Key(KeyPress {
        shift: true,
        ..KeyPress::plain(Key::F)
    }))
}

/// Showing `first` of `a.mkv`, `b.jpg`, `c.jpg`, all decoded.
fn browsing(first: &str) -> Core {
    let (mut core, _) = Core::start(Ok(p(first)));
    let decoded = |name: &str| Event::Decoded {
        path: p(name),
        result: Ok(gray()),
    };
    core.handle(decoded(first));
    core.handle(Event::FirstFrameShown);
    core.handle(Event::FolderListed {
        dir: PathBuf::from("/p"),
        result: Ok(vec![p("a.mkv"), p("b.jpg"), p("c.jpg")]),
    });
    for name in ["a.mkv", "b.jpg", "c.jpg"] {
        core.handle(decoded(name));
    }
    core
}

/// What the commands say about the screen, in their order.
fn awake(commands: &[Command]) -> Vec<bool> {
    commands
        .iter()
        .filter_map(|c| match c {
            Command::StayAwake(on) => Some(*on),
            _ => None,
        })
        .collect()
}

#[test]
fn a_film_in_movie_mode_keeps_the_screen_awake_while_it_plays() {
    let mut core = browsing("a.mkv");
    assert_eq!(awake(&shift_f(&mut core)), [true]);
    // Paused, the screen may sleep; playing again, it may not.
    assert_eq!(awake(&press(&mut core, Key::Space)), [false]);
    assert_eq!(awake(&press(&mut core, Key::Space)), [true]);
    // Nothing is asked twice.
    assert_eq!(awake(&press(&mut core, Key::M)), []);
}

#[test]
fn a_video_outside_movie_mode_leaves_the_screen_alone() {
    let mut core = browsing("a.mkv");
    assert_eq!(awake(&press(&mut core, Key::Space)), []);
    assert_eq!(awake(&press(&mut core, Key::F)), []);
}

#[test]
fn leaving_movie_mode_lets_the_screen_sleep() {
    let mut core = browsing("a.mkv");
    shift_f(&mut core);
    assert_eq!(awake(&press(&mut core, Key::Escape)), [false]);

    let mut core = browsing("a.mkv");
    shift_f(&mut core);
    assert_eq!(awake(&shift_f(&mut core)), [false]);
}

#[test]
fn a_film_that_ends_or_fails_lets_the_screen_sleep() {
    let mut core = browsing("a.mkv");
    shift_f(&mut core);
    assert_eq!(awake(&core.handle(Event::VideoEnded(p("a.mkv")))), [false]);

    let mut core = browsing("a.mkv");
    shift_f(&mut core);
    let failed = core.handle(Event::VideoFailed {
        path: p("a.mkv"),
        message: "broken".to_owned(),
    });
    assert_eq!(awake(&failed), [false]);
}

#[test]
fn a_film_paused_before_the_mode_keeps_the_screen_awake_once_it_plays() {
    let mut core = browsing("a.mkv");
    press(&mut core, Key::Space);
    press(&mut core, Key::Space);
    // Shift+F plays it at once.
    assert_eq!(awake(&shift_f(&mut core)), [true]);
}

#[test]
fn the_slideshow_keeps_the_screen_awake_while_it_runs() {
    let mut core = browsing("b.jpg");
    assert_eq!(awake(&shift_f(&mut core)), [true]);
    assert_eq!(awake(&press(&mut core, Key::Space)), [false]);
    // A step by hand leaves it paused.
    assert_eq!(awake(&press(&mut core, Key::Right)), []);
    assert_eq!(awake(&press(&mut core, Key::Space)), [true]);
    assert_eq!(awake(&press(&mut core, Key::Escape)), [false]);
}

/// Tells when it is made and when it is dropped.
struct Told(Sender<&'static str>);

impl Drop for Told {
    fn drop(&mut self) {
        let _ = self.0.send("dropped");
    }
}

#[test]
fn the_hold_lives_from_the_first_ask_until_the_screen_may_sleep() {
    let (tell, told) = channel();
    let awake = Awake::with(move || {
        tell.send("held").unwrap();
        Some(Told(tell.clone()))
    });
    let next = || told.recv_timeout(Duration::from_secs(5));
    awake.set(true);
    assert_eq!(next(), Ok("held"));
    // Asked again, the hold stays as it is.
    awake.set(true);
    awake.set(false);
    assert_eq!(next(), Ok("dropped"));
    // Letting a sleeping screen sleep does nothing.
    awake.set(false);
    awake.set(true);
    assert_eq!(next(), Ok("held"));
}

#[test]
fn a_hold_that_cannot_be_had_is_asked_for_again_the_next_time() {
    let (tell, told) = channel();
    let awake = Awake::with(move || {
        tell.send("asked").unwrap();
        None::<()>
    });
    awake.set(true);
    awake.set(true);
    let next = || told.recv_timeout(Duration::from_secs(5));
    assert_eq!(next(), Ok("asked"));
    assert_eq!(next(), Ok("asked"));
}

#[test]
fn where_the_desktop_does_not_answer_nothing_happens() {
    // No session bus and no caffeinate in a test run, or one that answers:
    // either way asking must not hang or fail.
    let awake = Awake::default();
    awake.set(true);
    awake.set(false);
}
