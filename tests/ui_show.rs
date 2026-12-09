//! Seam 2: the egui layer drawing movie mode: the picture alone.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use pixpixpix::core::{Command, Core, Event, Key, KeyPress};
use pixpixpix::decode::DecodedImage;
use pixpixpix::ui;

struct State {
    core: Core,
    textures: ui::Textures,
    commands: Vec<Command>,
}

fn harness(core: Core) -> Harness<'static, State> {
    let state = State {
        core,
        textures: ui::Textures::default(),
        commands: Vec::new(),
    };
    Harness::builder()
        .with_size(egui::vec2(800.0, 600.0))
        .build_ui_state(
            |ui, state: &mut State| {
                for event in ui::input_events(ui.ctx()) {
                    let commands = state.core.handle(event);
                    state.commands.extend(commands);
                }
                for event in ui::show(ui, state.core.view(), &mut state.textures) {
                    let commands = state.core.handle(event);
                    state.commands.extend(commands);
                }
            },
            state,
        )
}

fn p(name: &str) -> PathBuf {
    PathBuf::from(format!("/p/{name}"))
}

fn image() -> DecodedImage {
    DecodedImage {
        width: 2,
        height: 1,
        rgba: Arc::from(vec![255; 8]),
    }
}

/// Showing the first frame of `a.mkv` of `a.mkv`, `b.jpg`, both decoded.
fn browsing() -> Core {
    let (mut core, _) = Core::start(Ok(p("a.mkv")));
    let decoded = |name: &str| Event::Decoded {
        path: p(name),
        result: Ok(image()),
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

fn shift_f(h: &mut Harness<'static, State>) {
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F);
    h.run();
}

#[test]
fn movie_mode_draws_the_picture_and_nothing_else() {
    let mut h = harness(browsing());
    h.run();
    h.get_by_label("play");
    h.get_by_label("Alt+Left/Right");
    shift_f(&mut h);
    assert!(h.state().core.view().show.is_some());
    assert_eq!(
        h.state().commands.last(),
        Some(&Command::SetFullscreen(true))
    );
    h.get_by_role_and_label(Role::Image, "a.mkv");
    for gone in ["pause", "Alt+Left/Right", "fullscreen", "b.jpg", "Next"] {
        assert!(h.query_by_label(gone).is_none(), "{gone}");
    }
    // The picture of 2 × 1 pixels is as wide as there is room.
    let picture = h.get_by_role_and_label(Role::Image, "a.mkv").rect();
    assert!(picture.width() > 700.0, "{picture:?}");
    assert!(
        (picture.width() - picture.height() * 2.0).abs() < 1.0,
        "{picture:?}"
    );
    shift_f(&mut h);
    assert!(h.state().core.view().show.is_none());
    h.get_by_label("Alt+Left/Right");
}

#[test]
fn a_paused_film_shows_where_it_stands_over_the_picture() {
    let mut h = harness(browsing());
    h.run();
    shift_f(&mut h);
    h.state_mut().core.handle(Event::VideoFrame {
        path: p("a.mkv"),
        image: image(),
        position: Duration::from_secs(65),
    });
    h.key_press(egui::Key::Space);
    h.run();
    h.get_by_label("1:05 paused");
    h.key_press(egui::Key::Space);
    h.run();
    assert!(h.query_by_label("1:05 paused").is_none());
}

#[test]
fn the_note_of_a_seek_is_seen_for_a_moment_and_then_fades() {
    let mut h = harness(browsing());
    h.run();
    shift_f(&mut h);
    let core = &mut h.state_mut().core;
    core.handle(Event::Key(KeyPress::plain(Key::Right)));
    core.handle(Event::VideoFrame {
        path: p("a.mkv"),
        image: image(),
        position: Duration::from_secs(10),
    });
    core.handle(Event::VideoSeeked(p("a.mkv")));
    h.step();
    h.get_by_label("0:10");
    // Later than it is seen and fades.
    for _ in 0..200 {
        h.step();
    }
    assert!(h.query_by_label("0:10").is_none());
    // The same text told again is seen again.
    let core = &mut h.state_mut().core;
    core.handle(Event::Key(KeyPress::plain(Key::Left)));
    core.handle(Event::VideoSeeked(p("a.mkv")));
    h.step();
    h.get_by_label("0:10");
}

#[test]
fn movie_mode_without_a_picture_draws_nothing() {
    let mut h = harness(browsing());
    h.run();
    shift_f(&mut h);
    // The film is still there while its folder is read anew.
    h.state_mut().core.handle(Event::VideoFrame {
        path: p("other.mkv"),
        image: image(),
        position: Duration::ZERO,
    });
    h.run();
    h.get_by_role_and_label(Role::Image, "a.mkv");
}

#[test]
fn shift_g_opens_the_field_and_return_jumps() {
    let mut h = harness(browsing());
    h.run();
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::G);
    h.run();
    let field = h.get_by_role_and_label(Role::TextInput, "Jump to");
    assert_eq!(field.value().as_deref(), Some("0:00"));
    assert!(field.is_focused());
    h.state_mut()
        .core
        .handle(Event::JumpEdited("nonsense".into()));
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    h.get_by_label(pixpixpix::core::JUMP_FORMAT_ERROR);
    // The field has the keyboard again.
    assert!(
        h.get_by_role_and_label(Role::TextInput, "Jump to")
            .is_focused()
    );
    h.state_mut().core.handle(Event::JumpEdited("1:05".into()));
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    assert_eq!(
        h.state().commands.last(),
        Some(&Command::SeekVideo(pixpixpix::core::VideoStep::To(65)))
    );
    assert!(h.query_by_label("Jump to").is_none());
}

#[test]
fn escape_closes_the_field_of_movie_mode_and_the_film_stays() {
    let mut h = harness(browsing());
    h.run();
    shift_f(&mut h);
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::G);
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Jump to");
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.query_by_label("Jump to").is_none());
    assert!(h.state().core.view().show.is_some());
}

#[test]
fn a_video_not_playing_has_a_jump_button() {
    let mut h = harness(browsing());
    h.run();
    h.get_by_role_and_label(Role::Button, "Jump to…").click();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Jump to");
}

/// Showing `a.jpg` of `a.jpg`, `c.jpg`, both decoded.
fn photos() -> Core {
    let (mut core, _) = Core::start(Ok(p("a.jpg")));
    let decoded = |name: &str| Event::Decoded {
        path: p(name),
        result: Ok(image()),
    };
    core.handle(decoded("a.jpg"));
    core.handle(Event::FirstFrameShown);
    core.handle(Event::FolderListed {
        dir: PathBuf::from("/p"),
        result: Ok(vec![p("a.jpg"), p("c.jpg")]),
    });
    core.handle(decoded("c.jpg"));
    core
}

#[test]
fn the_slideshow_draws_the_photo_alone_and_the_one_it_left_over_it() {
    let mut h = harness(photos());
    h.run();
    h.get_by_label("previous/next");
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F);
    h.step();
    assert!(h.state().core.view().show.is_some());
    h.get_by_role_and_label(Role::Image, "a.jpg");
    assert!(h.query_by_label("previous/next").is_none());
    let start = std::time::Instant::now();
    let core = &mut h.state_mut().core;
    core.handle(Event::Tick(start));
    core.handle(Event::Tick(start + Duration::from_secs(6)));
    core.handle(Event::Tick(start + Duration::from_millis(6_100)));
    core.handle(Event::Tick(start + Duration::from_millis(6_600)));
    assert!(core.view().blend.is_some());
    h.step();
    h.get_by_role_and_label(Role::Image, "c.jpg");
    h.key_press(egui::Key::Space);
    h.run();
    h.get_by_label("paused");
}

#[test]
fn the_times_of_the_slideshow_are_set_on_the_settings_screen() {
    let mut h = harness(photos());
    h.run();
    h.key_press(egui::Key::S);
    h.run();
    h.get_by_label("Slideshow");
    let stay = h.get_by_role_and_label(Role::Slider, "Seconds per photo");
    assert_eq!(stay.accesskit_node().numeric_value(), Some(5.0));
    let blend = h.get_by_role_and_label(Role::Slider, "Seconds of blend");
    assert_eq!(blend.accesskit_node().numeric_value(), Some(1.0));
}

#[test]
fn the_question_mark_shows_the_keys_of_the_mode_below_the_picture() {
    let mut h = harness(browsing());
    h.run();
    shift_f(&mut h);
    assert!(h.query_by_label("leave").is_none());
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Questionmark);
    h.run();
    for shown in [
        "pause",
        "10 s",
        "jump to time",
        "subtitles",
        "hide keys",
        "leave",
    ] {
        h.get_by_label(shown);
    }
    h.get_by_role_and_label(Role::Image, "a.mkv");
    // A hint is a key: clicking it presses it.
    h.get_by_label("Esc").click();
    h.run();
    assert!(h.state().core.view().show.is_none());
}
