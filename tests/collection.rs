//! Seam 1: the collection. `Shift+C` and `Shift+X` mark files to be copied
//! or moved together.

use std::path::PathBuf;
use std::sync::Arc;

use pixpixpix::core::{Collected, Command, Core, Event, Fate, Key, KeyPress, Notice, Screen};
use pixpixpix::decode::DecodedImage;

fn image() -> DecodedImage {
    DecodedImage {
        width: 4,
        height: 2,
        rgba: Arc::from(vec![0; 32]),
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

/// Showing `/p/a.jpg` of `a.jpg`, `b.jpg` and `c.mp4`, all decoded.
fn browsing() -> Core {
    let (mut core, _) = Core::start(Ok(p("a.jpg")));
    core.handle(Event::FirstFrameShown);
    core.handle(Event::FolderListed {
        dir: PathBuf::from("/p"),
        result: Ok(vec![p("a.jpg"), p("b.jpg"), p("c.mp4")]),
    });
    for name in ["a.jpg", "b.jpg", "c.mp4"] {
        core.handle(Event::Decoded {
            path: p(name),
            result: Ok(image()),
        });
    }
    core
}

/// Path and mark of every collected file, in order.
fn collected(core: &Core) -> Vec<(PathBuf, Fate)> {
    core.view()
        .collection
        .iter()
        .map(|file| (file.path.clone(), file.mark))
        .collect()
}

fn note(core: &Core) -> Option<&str> {
    core.view().note.as_ref().map(|note| note.text.as_str())
}

#[test]
fn shift_c_and_shift_x_add_the_file_shown_with_their_mark() {
    let mut core = browsing();
    assert!(core.view().collection.is_empty());
    let commands = shift(&mut core, Key::C);
    assert!(commands.contains(&Command::CheckCollected(vec![p("a.jpg")])));
    assert_eq!(collected(&core), [(p("a.jpg"), Fate::Copy)]);
    assert_eq!(note(&core), Some("collected to copy · 1 collected"));
    press(&mut core, Key::Right);
    assert_eq!(note(&core), None);
    shift(&mut core, Key::X);
    assert_eq!(
        collected(&core),
        [(p("a.jpg"), Fate::Copy), (p("b.jpg"), Fate::Move)]
    );
    assert_eq!(note(&core), Some("collected to move · 2 collected"));
}

#[test]
fn the_other_key_switches_the_mark_and_the_same_key_takes_the_file_out() {
    let mut core = browsing();
    shift(&mut core, Key::C);
    // Was copy, now x: move.
    shift(&mut core, Key::X);
    assert_eq!(collected(&core), [(p("a.jpg"), Fate::Move)]);
    assert_eq!(note(&core), Some("now collected to move · 1 collected"));
    // Was move, now x: out.
    shift(&mut core, Key::X);
    assert!(core.view().collection.is_empty());
    assert_eq!(
        note(&core),
        Some("taken out of the collection · 0 collected")
    );
    // And the other way round.
    shift(&mut core, Key::X);
    shift(&mut core, Key::C);
    assert_eq!(collected(&core), [(p("a.jpg"), Fate::Copy)]);
    assert_eq!(note(&core), Some("now collected to copy · 1 collected"));
    shift(&mut core, Key::C);
    assert!(core.view().collection.is_empty());
}

#[test]
fn x_alone_collects_nothing() {
    let mut core = browsing();
    assert!(press(&mut core, Key::X).is_empty());
    assert!(core.view().collection.is_empty());
}

#[test]
fn the_collection_stays_while_browsing_on_and_through_other_folders() {
    let mut core = browsing();
    shift(&mut core, Key::C);
    press(&mut core, Key::Right);
    press(&mut core, Key::Right);
    shift(&mut core, Key::X);
    core.handle(Event::FolderListed {
        dir: PathBuf::from("/q"),
        result: Ok(vec![PathBuf::from("/q/z.jpg")]),
    });
    assert_eq!(
        collected(&core),
        [(p("a.jpg"), Fate::Copy), (p("c.mp4"), Fate::Move)]
    );
}

#[test]
fn both_keys_collect_the_selected_tile_of_the_overview() {
    let mut core = browsing();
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
        files: vec![p("a.jpg"), p("b.jpg")],
    });
    press(&mut core, Key::Right);
    shift(&mut core, Key::X);
    press(&mut core, Key::Left);
    shift(&mut core, Key::C);
    assert_eq!(
        collected(&core),
        [(p("b.jpg"), Fate::Move), (p("a.jpg"), Fate::Copy)]
    );
}

#[test]
fn a_file_inside_an_archive_is_collected_to_copy_but_not_to_move() {
    let (mut core, _) = Core::start(Ok(PathBuf::from("/p/c.cbz/1.jpg")));
    core.handle(Event::Decoded {
        path: PathBuf::from("/p/c.cbz/1.jpg"),
        result: Ok(image()),
    });
    core.handle(Event::FirstFrameShown);
    core.handle(Event::FolderListed {
        dir: PathBuf::from("/p/c.cbz"),
        result: Ok(vec![PathBuf::from("/p/c.cbz/1.jpg")]),
    });
    assert!(shift(&mut core, Key::X).is_empty());
    assert_eq!(core.view().key_line.notice, Some(Notice::ReadOnly));
    assert!(core.view().collection.is_empty());
    shift(&mut core, Key::C);
    assert_eq!(
        core.view().collection,
        [Collected {
            path: PathBuf::from("/p/c.cbz/1.jpg"),
            mark: Fate::Copy,
            video: false,
            thumbnail: None,
        }]
    );
    assert_eq!(core.view().key_line.notice, None);
}

#[test]
fn a_collected_file_that_is_gone_or_trashed_drops_out() {
    let mut core = browsing();
    shift(&mut core, Key::C);
    press(&mut core, Key::Right);
    shift(&mut core, Key::X);
    core.handle(Event::CollectedGone(vec![p("a.jpg")]));
    assert_eq!(collected(&core), [(p("b.jpg"), Fate::Move)]);
    // Trashed for good: gone from the collection; refused: still in it.
    press(&mut core, Key::D);
    core.handle(Event::Trashed {
        path: p("b.jpg"),
        result: Err("Cannot trash b.jpg: no".to_owned()),
    });
    assert_eq!(collected(&core), [(p("b.jpg"), Fate::Move)]);
    core.handle(Event::Trashed {
        path: p("b.jpg"),
        result: Ok(()),
    });
    assert!(core.view().collection.is_empty());
}

#[test]
fn the_key_line_lists_both_keys_in_the_image_view_and_the_overview() {
    let mut core = browsing();
    let hint = |core: &Core| {
        core.view()
            .key_line
            .keys
            .iter()
            .find(|k| k.keys == "Shift+C/X")
            .map(|k| k.action)
    };
    assert_eq!(hint(&core), Some("collect to copy/move"));
    press(&mut core, Key::G);
    assert_eq!(hint(&core), Some("collect to copy/move"));
}

/// [`browsing`] with `a.jpg` collected to copy, `b.jpg` to move and the
/// video `c.mp4` to copy, back on `a.jpg`.
fn three_collected() -> Core {
    let mut core = browsing();
    shift(&mut core, Key::C);
    press(&mut core, Key::Right);
    shift(&mut core, Key::X);
    press(&mut core, Key::Right);
    shift(&mut core, Key::C);
    press(&mut core, Key::Left);
    press(&mut core, Key::Left);
    core
}

fn key_names(core: &Core) -> Vec<&'static str> {
    core.view().key_line.keys.iter().map(|k| k.keys).collect()
}

fn shows(core: &Core, name: &str) -> bool {
    matches!(&core.view().screen, Screen::Image { path, .. } if *path == p(name))
}

#[test]
fn a_collected_file_asks_for_its_thumbnail_once_and_shows_it() {
    let mut core = browsing();
    let commands = shift(&mut core, Key::C);
    assert!(commands.contains(&Command::DecodeCollected(p("a.jpg"))));
    assert_eq!(core.view().collection[0].thumbnail, None);
    core.handle(Event::CollectedDecoded {
        path: p("a.jpg"),
        result: Ok(image()),
    });
    assert_eq!(core.view().collection[0].thumbnail, Some(Ok(image())));
    // Switching the mark keeps the thumbnail and asks for nothing.
    let commands = shift(&mut core, Key::X);
    assert!(
        !commands
            .iter()
            .any(|c| matches!(c, Command::DecodeCollected(_)))
    );
    assert_eq!(core.view().collection[0].thumbnail, Some(Ok(image())));
    press(&mut core, Key::Right);
    press(&mut core, Key::Right);
    shift(&mut core, Key::C);
    assert!(core.view().collection[1].video);
    // A late answer for a file that is out again is dropped.
    core.handle(Event::CollectedDecoded {
        path: p("b.jpg"),
        result: Ok(image()),
    });
    assert_eq!(core.view().collection.len(), 2);
}

#[test]
fn v_focuses_the_pane_and_v_or_esc_goes_back() {
    let mut core = browsing();
    // Nothing collected: no pane to focus, no key for it.
    press(&mut core, Key::V);
    assert_eq!(core.view().collection_selected, None);
    assert!(!key_names(&core).contains(&"V"));
    let mut core = three_collected();
    assert!(key_names(&core).contains(&"V"));
    press(&mut core, Key::V);
    assert_eq!(core.view().collection_selected, Some(0));
    assert_eq!(
        key_names(&core),
        ["Left/Right", "Y", "Shift+Y", "V/Esc", "?"]
    );
    press(&mut core, Key::V);
    assert_eq!(core.view().collection_selected, None);
    assert!(key_names(&core).contains(&"Left/Right"));
    assert!(key_names(&core).contains(&"Shift+C/X"));
    press(&mut core, Key::V);
    press(&mut core, Key::Escape);
    assert_eq!(core.view().collection_selected, None);
}

#[test]
fn the_pane_is_not_in_the_tab_round() {
    let mut core = three_collected();
    for _ in 0..6 {
        press(&mut core, Key::Tab);
        assert_eq!(core.view().collection_selected, None);
    }
}

#[test]
fn in_the_pane_the_arrows_pick_and_the_picture_stays() {
    let mut core = three_collected();
    press(&mut core, Key::V);
    press(&mut core, Key::Right);
    assert_eq!(core.view().collection_selected, Some(1));
    assert!(shows(&core, "a.jpg"));
    press(&mut core, Key::Right);
    press(&mut core, Key::Right);
    assert_eq!(core.view().collection_selected, Some(2));
    press(&mut core, Key::Left);
    assert_eq!(core.view().collection_selected, Some(1));
    // Other keys wait for the pane to be left.
    assert!(press(&mut core, Key::D).is_empty());
    assert!(press(&mut core, Key::G).is_empty());
    assert!(shows(&core, "a.jpg"));
    assert!(core.view().overview.is_none());
    // The pick is kept for the next visit.
    press(&mut core, Key::V);
    press(&mut core, Key::V);
    assert_eq!(core.view().collection_selected, Some(1));
}

#[test]
fn y_takes_the_picked_file_out_and_the_last_one_closes_the_pane() {
    let mut core = three_collected();
    press(&mut core, Key::V);
    press(&mut core, Key::Right);
    press(&mut core, Key::Y);
    assert_eq!(
        collected(&core),
        [(p("a.jpg"), Fate::Copy), (p("c.mp4"), Fate::Copy)]
    );
    assert_eq!(core.view().collection_selected, Some(1));
    assert_eq!(
        note(&core),
        Some("taken out of the collection · 2 collected")
    );
    press(&mut core, Key::Y);
    assert_eq!(core.view().collection_selected, Some(0));
    press(&mut core, Key::Y);
    assert!(core.view().collection.is_empty());
    assert_eq!(core.view().collection_selected, None);
    // The image view has its keys back.
    press(&mut core, Key::Right);
    assert!(shows(&core, "b.jpg"));
}

#[test]
fn shift_y_empties_the_collection_from_every_screen() {
    // From the image view.
    let mut core = three_collected();
    shift(&mut core, Key::Y);
    assert!(core.view().collection.is_empty());
    assert_eq!(note(&core), Some("collection emptied"));
    // From the pane.
    let mut core = three_collected();
    press(&mut core, Key::V);
    shift(&mut core, Key::Y);
    assert!(core.view().collection.is_empty());
    assert_eq!(core.view().collection_selected, None);
    // From the overview, the settings and movie mode.
    let mut core = three_collected();
    press(&mut core, Key::G);
    shift(&mut core, Key::Y);
    assert!(core.view().collection.is_empty());
    let mut core = three_collected();
    press(&mut core, Key::S);
    shift(&mut core, Key::Y);
    assert!(core.view().collection.is_empty());
    let mut core = three_collected();
    press(&mut core, Key::Right);
    press(&mut core, Key::Right);
    shift(&mut core, Key::F);
    assert!(core.view().show.is_some());
    shift(&mut core, Key::Y);
    assert!(core.view().collection.is_empty());
    // With nothing collected it says nothing.
    shift(&mut core, Key::Y);
    assert_eq!(note(&core), None);
}

#[test]
fn a_click_in_the_pane_picks_the_file_and_focuses_it() {
    let mut core = three_collected();
    core.handle(Event::CollectedClicked(2));
    assert_eq!(core.view().collection_selected, Some(2));
    core.handle(Event::CollectedClicked(7));
    assert_eq!(core.view().collection_selected, Some(2));
}

#[test]
fn a_file_that_goes_while_the_pane_has_the_focus_keeps_the_pick_inside() {
    let mut core = three_collected();
    press(&mut core, Key::V);
    press(&mut core, Key::Right);
    press(&mut core, Key::Right);
    core.handle(Event::CollectedGone(vec![p("c.mp4")]));
    assert_eq!(core.view().collection_selected, Some(1));
    core.handle(Event::CollectedGone(vec![p("a.jpg"), p("b.jpg")]));
    assert_eq!(core.view().collection_selected, None);
}
