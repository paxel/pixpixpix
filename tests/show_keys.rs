//! Seam 1: `?` in movie mode and the slideshow shows their keys.

use std::path::PathBuf;
use std::sync::Arc;

use pixpixpix::core::{Core, Event, Focus, Key, KeyPress};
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

fn press(core: &mut Core, key: Key) {
    core.handle(Event::Key(KeyPress::plain(key)));
}

fn shift_f(core: &mut Core) {
    core.handle(Event::Key(KeyPress {
        shift: true,
        ..KeyPress::plain(Key::F)
    }));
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

fn shown(core: &Core) -> bool {
    core.view().show.is_some_and(|s| s.keys)
}

fn keys(core: &Core) -> Vec<(&'static str, &'static str)> {
    let keys = &core.view().key_line.keys;
    keys.iter().map(|k| (k.keys, k.action)).collect()
}

#[test]
fn the_keys_start_hidden_and_the_question_mark_shows_and_hides_them() {
    let mut core = browsing("a.mkv");
    shift_f(&mut core);
    assert!(!shown(&core));
    press(&mut core, Key::Question);
    assert!(shown(&core));
    press(&mut core, Key::Question);
    assert!(!shown(&core));
}

#[test]
fn every_start_hides_them_again_and_the_image_view_keeps_its_own() {
    let mut core = browsing("a.mkv");
    shift_f(&mut core);
    press(&mut core, Key::Question);
    shift_f(&mut core);
    assert!(!core.view().settings.hints_hidden);
    shift_f(&mut core);
    assert!(!shown(&core));
    // Hidden in the image view, they still show in the mode when asked for.
    shift_f(&mut core);
    press(&mut core, Key::Question);
    assert!(core.view().settings.hints_hidden);
    shift_f(&mut core);
    press(&mut core, Key::Question);
    assert!(shown(&core));
    assert!(core.view().settings.hints_hidden);
}

#[test]
fn movie_mode_lists_its_keys_as_they_act_now() {
    let mut core = browsing("a.mkv");
    shift_f(&mut core);
    let thirty = if cfg!(target_os = "macos") {
        "Cmd+Left/Right"
    } else {
        "Ctrl+Left/Right"
    };
    assert_eq!(
        keys(&core),
        [
            ("Space", "pause"),
            ("M", "mute"),
            ("Left/Right", "10 s"),
            (thirty, "30 s"),
            ("Alt+Left/Right", "frame"),
            ("Shift+G", "jump to time"),
            ("A", "audio track"),
            ("J", "subtitles"),
            ("E", "next episode"),
            ("?", "hide keys"),
            ("Esc", "leave"),
        ]
    );
    press(&mut core, Key::Space);
    press(&mut core, Key::M);
    assert_eq!(
        keys(&core).get(..2),
        Some(&[("Space", "play"), ("M", "unmute")][..])
    );
}

#[test]
fn the_slideshow_lists_its_keys_as_they_act_now() {
    let mut core = browsing("b.jpg");
    shift_f(&mut core);
    assert_eq!(
        keys(&core),
        [
            ("Space", "pause"),
            ("Left/Right", "previous/next"),
            ("?", "hide keys"),
            ("Esc", "leave"),
        ]
    );
    press(&mut core, Key::Space);
    assert_eq!(keys(&core).first(), Some(&("Space", "go on")));
    press(&mut core, Key::Question);
    assert!(shown(&core));
}

#[test]
fn leaving_gives_the_image_view_its_keys_back_whatever_had_the_focus() {
    let mut core = browsing("b.jpg");
    press(&mut core, Key::Tab);
    assert_eq!(core.view().focus, Focus::Band);
    shift_f(&mut core);
    assert_eq!(core.view().focus, Focus::Image);
    press(&mut core, Key::Escape);
    assert!(core.view().show.is_none());
    assert_eq!(keys(&core).first(), Some(&("Left/Right", "previous/next")));
    assert!(keys(&core).contains(&("F", "fullscreen")));
}
