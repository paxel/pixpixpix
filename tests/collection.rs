//! Seam 1: the collection. `Shift+C` and `Shift+X` mark files to be copied
//! or moved together.

use std::path::PathBuf;
use std::sync::Arc;

use pixpixpix::core::{ClashChoice, PasteClash};
use pixpixpix::core::{Collected, Command, Core, Event, Fate, Key, KeyPress, Notice, Screen};
use pixpixpix::decode::DecodedImage;
use pixpixpix::paste::{Clash, Landed, Outcome};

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
        ["Left/Right", "Y", "Shift+Y", "Shift+V", "V/Esc", "?"]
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

/// The answer of the app to a paste into `/q`: every file landed there.
fn all_landed(items: &[(PathBuf, Fate)]) -> Vec<(PathBuf, Outcome)> {
    items
        .iter()
        .map(|(path, fate)| {
            let landed = Landed {
                source: path.clone(),
                target: PathBuf::from("/q").join(path.file_name().unwrap()),
                moved: *fate == Fate::Move,
                replaced: false,
            };
            (path.clone(), Outcome::Landed(landed))
        })
        .collect()
}

/// [`three_collected`] moved on to the folder `/q`, showing `/q/z.jpg`.
fn elsewhere() -> Core {
    let mut core = three_collected();
    core.handle(Event::Opened(PathBuf::from("/q/z.jpg")));
    core.handle(Event::FolderListed {
        dir: PathBuf::from("/q"),
        result: Ok(vec![PathBuf::from("/q/z.jpg")]),
    });
    core
}

fn pasted(core: &mut Core, outcomes: Vec<(PathBuf, Outcome)>) -> Vec<Command> {
    core.handle(Event::Pasted {
        dir: PathBuf::from("/q"),
        outcomes,
    })
}

fn three() -> Vec<(PathBuf, Fate)> {
    vec![
        (p("a.jpg"), Fate::Copy),
        (p("b.jpg"), Fate::Move),
        (p("c.mp4"), Fate::Copy),
    ]
}

#[test]
fn shift_v_pastes_the_collection_into_the_folder_shown_and_empties_it() {
    let mut core = elsewhere();
    assert!(key_names(&core).contains(&"Shift+V"));
    let commands = shift(&mut core, Key::V);
    assert_eq!(
        commands,
        [Command::Paste {
            items: three(),
            dir: PathBuf::from("/q"),
            clash: Clash::Ask,
        }]
    );
    // A second press while it runs asks for nothing.
    assert!(shift(&mut core, Key::V).is_empty());
    pasted(&mut core, all_landed(&three()));
    assert!(core.view().collection.is_empty());
    assert_eq!(note(&core), Some("copied 2, moved 1"));
    assert_eq!(core.view().paste_clash, None);
    assert_eq!(core.view().paste_error, None);
    // Nothing collected: nothing to paste.
    assert!(shift(&mut core, Key::V).is_empty());
    assert!(!key_names(&core).contains(&"Shift+V"));
}

#[test]
fn shift_v_pastes_from_the_pane_too() {
    let mut core = elsewhere();
    press(&mut core, Key::V);
    let commands = shift(&mut core, Key::V);
    assert!(matches!(commands.as_slice(), [Command::Paste { .. }]));
    pasted(&mut core, all_landed(&three()));
    assert_eq!(core.view().collection_selected, None);
}

#[test]
fn nothing_is_pasted_into_an_archive() {
    let mut core = three_collected();
    core.handle(Event::Opened(PathBuf::from("/q/c.cbz/1.jpg")));
    core.handle(Event::FolderListed {
        dir: PathBuf::from("/q/c.cbz"),
        result: Ok(vec![PathBuf::from("/q/c.cbz/1.jpg")]),
    });
    assert!(shift(&mut core, Key::V).is_empty());
    assert_eq!(core.view().key_line.notice, Some(Notice::ReadOnly));
    assert_eq!(core.view().collection.len(), 3);
}

#[test]
fn a_taken_name_is_asked_about_file_by_file() {
    let mut core = elsewhere();
    shift(&mut core, Key::V);
    let mut outcomes = all_landed(&three());
    outcomes[0].1 = Outcome::Clash;
    outcomes[1].1 = Outcome::Clash;
    pasted(&mut core, outcomes);
    // The file that landed is out; the two others wait for their answer.
    assert_eq!(
        collected(&core),
        [(p("a.jpg"), Fate::Copy), (p("b.jpg"), Fate::Move)]
    );
    assert_eq!(
        core.view().paste_clash,
        Some(PasteClash {
            name: "a.jpg".to_owned(),
            dir: PathBuf::from("/q"),
            mark: Fate::Copy,
            more: 1,
        })
    );
    assert_eq!(key_names(&core), ["Enter", "R", "S/Esc", "?"]);
    // Other keys wait.
    assert!(press(&mut core, Key::Right).is_empty());
    assert!(core.view().paste_clash.is_some());
    // Rename the first.
    let commands = press(&mut core, Key::Enter);
    assert_eq!(
        commands,
        [Command::Paste {
            items: vec![(p("a.jpg"), Fate::Copy)],
            dir: PathBuf::from("/q"),
            clash: Clash::Rename,
        }]
    );
    assert_eq!(core.view().paste_clash, None);
    // An answer while it runs is dropped.
    assert!(core.handle(Event::PasteClash(ClashChoice::Skip)).is_empty());
    pasted(&mut core, all_landed(&[(p("a.jpg"), Fate::Copy)]));
    // Then the second is asked: skip it.
    assert_eq!(
        core.view()
            .paste_clash
            .as_ref()
            .map(|c| (c.name.as_str(), c.more)),
        Some(("b.jpg", 0))
    );
    assert!(press(&mut core, Key::S).is_empty());
    assert_eq!(core.view().paste_clash, None);
    // The skipped file stays collected.
    assert_eq!(collected(&core), [(p("b.jpg"), Fate::Move)]);
    assert_eq!(note(&core), Some("copied 2, skipped 1"));
}

#[test]
fn replace_is_asked_for_with_r_or_a_click() {
    for click in [false, true] {
        let mut core = elsewhere();
        shift(&mut core, Key::V);
        let mut outcomes = all_landed(&three());
        outcomes[1].1 = Outcome::Clash;
        pasted(&mut core, outcomes);
        let commands = if click {
            core.handle(Event::PasteClash(ClashChoice::Replace))
        } else {
            press(&mut core, Key::R)
        };
        assert_eq!(
            commands,
            [Command::Paste {
                items: vec![(p("b.jpg"), Fate::Move)],
                dir: PathBuf::from("/q"),
                clash: Clash::Replace,
            }]
        );
        pasted(&mut core, all_landed(&[(p("b.jpg"), Fate::Move)]));
        assert!(core.view().collection.is_empty());
        assert_eq!(note(&core), Some("copied 2, moved 1"));
    }
}

#[test]
fn a_file_that_fails_stays_collected_and_says_why() {
    let mut core = elsewhere();
    shift(&mut core, Key::V);
    let mut outcomes = all_landed(&three());
    outcomes[0].1 = Outcome::Failed("Cannot copy a.jpg: no room".to_owned());
    outcomes[1].1 = Outcome::Failed("Cannot move b.jpg: no room".to_owned());
    outcomes[2].1 = Outcome::Gone;
    pasted(&mut core, outcomes);
    assert_eq!(
        collected(&core),
        [(p("a.jpg"), Fate::Copy), (p("b.jpg"), Fate::Move)]
    );
    assert_eq!(note(&core), Some("failed 2"));
    assert_eq!(
        core.view().paste_error.as_deref(),
        Some("Cannot copy a.jpg: no room (and 1 more)")
    );
    // The next paste clears the error.
    shift(&mut core, Key::V);
    assert_eq!(core.view().paste_error, None);
}

#[test]
fn a_file_moved_into_its_own_folder_just_leaves_the_collection() {
    let mut core = three_collected();
    let commands = shift(&mut core, Key::V);
    assert!(matches!(
        commands.as_slice(),
        [Command::Paste { dir, .. }] if dir == std::path::Path::new("/p")
    ));
    core.handle(Event::Pasted {
        dir: PathBuf::from("/p"),
        outcomes: vec![
            (p("a.jpg"), Outcome::Clash),
            (p("b.jpg"), Outcome::Same),
            (p("c.mp4"), Outcome::Clash),
        ],
    });
    assert_eq!(core.view().collection.len(), 2);
    press(&mut core, Key::Escape);
    press(&mut core, Key::Escape);
    assert_eq!(note(&core), Some("skipped 2"));
}

#[test]
fn in_the_overview_the_paste_goes_beside_the_selected_file_and_scans_again() {
    let mut core = three_collected();
    press(&mut core, Key::G);
    core.handle(Event::OverviewSection {
        scan: 1,
        dir: PathBuf::from("/p/sub"),
        files: vec![PathBuf::from("/p/sub/s.jpg")],
    });
    let overview = core.view().overview.as_ref().unwrap();
    let at = overview
        .tiles
        .iter()
        .position(|t| t.path == std::path::Path::new("/p/sub/s.jpg"))
        .unwrap();
    core.handle(Event::OpenTile(at));
    press(&mut core, Key::G);
    assert!(core.view().overview.is_some());
    let commands = shift(&mut core, Key::V);
    assert!(matches!(
        commands.as_slice(),
        [Command::Paste { dir, .. }] if dir == std::path::Path::new("/p/sub")
    ));
    let commands = core.handle(Event::Pasted {
        dir: PathBuf::from("/p/sub"),
        outcomes: vec![(
            p("a.jpg"),
            Outcome::Landed(Landed {
                source: p("a.jpg"),
                target: PathBuf::from("/p/sub/a.jpg"),
                moved: false,
                replaced: false,
            }),
        )],
    });
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, Command::ScanOverview { .. })),
        "{commands:?}"
    );
}

#[test]
fn quitting_waits_for_a_paste_under_way() {
    let mut core = elsewhere();
    shift(&mut core, Key::V);
    let quit = core.handle(Event::Key(KeyPress {
        command: true,
        ..KeyPress::plain(Key::Q)
    }));
    assert_eq!(quit, [Command::KeepOpen]);
    let commands = pasted(&mut core, all_landed(&three()));
    assert!(commands.contains(&Command::Quit));
}

fn landed(name: &str, moved: bool) -> Landed {
    Landed {
        source: p(name),
        target: PathBuf::from("/q").join(name),
        moved,
        replaced: false,
    }
}

#[test]
fn u_takes_the_whole_paste_back() {
    let mut core = elsewhere();
    assert!(!key_names(&core).contains(&"U"));
    shift(&mut core, Key::V);
    pasted(&mut core, all_landed(&three()));
    let hint = core.view().key_line.keys.iter().find(|k| k.keys == "U");
    assert_eq!(hint.map(|k| k.action), Some("undo paste"));
    let commands = press(&mut core, Key::U);
    let all = vec![
        landed("a.jpg", false),
        landed("b.jpg", true),
        landed("c.mp4", false),
    ];
    assert_eq!(commands, [Command::UndoPaste(all.clone())]);
    // Once is enough: a second press while it runs, and one after, do nothing.
    assert!(press(&mut core, Key::U).is_empty());
    core.handle(Event::PasteUndone(
        all.into_iter().map(|landed| (landed, Ok(()))).collect(),
    ));
    assert_eq!(
        note(&core),
        Some("paste undone: 1 moved back, 2 sent to the trash")
    );
    assert!(press(&mut core, Key::U).is_empty());
    assert!(!key_names(&core).contains(&"U"));
    // The files are not collected again.
    assert!(core.view().collection.is_empty());
}

#[test]
fn a_file_that_cannot_go_back_says_why() {
    let mut core = elsewhere();
    shift(&mut core, Key::V);
    pasted(&mut core, all_landed(&three()));
    press(&mut core, Key::U);
    core.handle(Event::PasteUndone(vec![
        (landed("a.jpg", false), Ok(())),
        (
            landed("b.jpg", true),
            Err("Cannot take b.jpg back: its old place is taken".to_owned()),
        ),
    ]));
    assert_eq!(
        note(&core),
        Some("paste undone: 1 sent to the trash, 1 failed")
    );
    assert_eq!(
        core.view().paste_error.as_deref(),
        Some("Cannot take b.jpg back: its old place is taken")
    );
}

#[test]
fn u_takes_back_what_was_done_last_a_trashing_or_a_paste() {
    let mut core = elsewhere();
    shift(&mut core, Key::V);
    pasted(&mut core, all_landed(&three()));
    // A trashing after the paste goes back first.
    core.handle(Event::FolderListed {
        dir: PathBuf::from("/q"),
        result: Ok(vec![PathBuf::from("/q/y.jpg"), PathBuf::from("/q/z.jpg")]),
    });
    press(&mut core, Key::D);
    let hint = core.view().key_line.keys.iter().find(|k| k.keys == "U");
    assert_eq!(hint.map(|k| k.action), Some("undo trash"));
    let commands = press(&mut core, Key::U);
    assert!(
        !commands.iter().any(|c| matches!(c, Command::UndoPaste(_))),
        "{commands:?}"
    );
    core.handle(Event::Trashed {
        path: PathBuf::from("/q/z.jpg"),
        result: Ok(()),
    });
    core.handle(Event::Restored {
        paths: vec![PathBuf::from("/q/z.jpg")],
        result: Ok(()),
    });
    let commands = press(&mut core, Key::U);
    assert!(matches!(commands.as_slice(), [Command::UndoPaste(_)]));
}

#[test]
fn a_paste_where_nothing_arrived_leaves_nothing_to_undo() {
    let mut core = elsewhere();
    shift(&mut core, Key::V);
    let mut outcomes = all_landed(&three());
    for outcome in &mut outcomes {
        outcome.1 = Outcome::Failed("no".to_owned());
    }
    pasted(&mut core, outcomes);
    assert!(press(&mut core, Key::U).is_empty());
}

#[test]
fn quitting_waits_for_a_paste_being_taken_back() {
    let mut core = elsewhere();
    shift(&mut core, Key::V);
    pasted(&mut core, all_landed(&three()));
    press(&mut core, Key::U);
    let quit = core.handle(Event::Key(KeyPress {
        command: true,
        ..KeyPress::plain(Key::Q)
    }));
    assert_eq!(quit, [Command::KeepOpen]);
    let commands = core.handle(Event::PasteUndone(vec![(landed("a.jpg", false), Ok(()))]));
    assert!(commands.contains(&Command::Quit));
}

/// The files a command offers on the system clipboard, and whether cut.
fn offered(commands: &[Command]) -> Option<(Vec<PathBuf>, bool)> {
    commands.iter().find_map(|command| match command {
        Command::CopyFiles { paths, cut } => Some((paths.clone(), *cut)),
        _ => None,
    })
}

#[test]
fn the_system_clipboard_holds_the_collection_cut_only_when_all_move() {
    let mut core = browsing();
    let commands = shift(&mut core, Key::X);
    assert_eq!(offered(&commands), Some((vec![p("a.jpg")], true)));
    press(&mut core, Key::Right);
    let commands = shift(&mut core, Key::C);
    assert_eq!(
        offered(&commands),
        Some((vec![p("a.jpg"), p("b.jpg")], false))
    );
    // Switching the mark: all move again.
    let commands = shift(&mut core, Key::X);
    assert_eq!(
        offered(&commands),
        Some((vec![p("a.jpg"), p("b.jpg")], true))
    );
    // Taking a file out in the pane offers the rest.
    press(&mut core, Key::V);
    let commands = press(&mut core, Key::Y);
    assert_eq!(offered(&commands), Some((vec![p("b.jpg")], true)));
    // The last one out: the clipboard is left as it is.
    let commands = press(&mut core, Key::Y);
    assert_eq!(offered(&commands), None);
}

#[test]
fn emptying_the_collection_leaves_the_system_clipboard() {
    let mut core = three_collected();
    assert_eq!(offered(&shift(&mut core, Key::Y)), None);
    // So does taking the only file out with its own key.
    let mut core = browsing();
    shift(&mut core, Key::C);
    assert_eq!(offered(&shift(&mut core, Key::C)), None);
}

#[test]
fn a_file_that_leaves_the_collection_leaves_the_system_clipboard_too() {
    let mut core = three_collected();
    let commands = core.handle(Event::CollectedGone(vec![p("a.jpg"), p("c.mp4")]));
    assert_eq!(offered(&commands), Some((vec![p("b.jpg")], true)));
    // After a paste the files that did not arrive are offered.
    let mut core = elsewhere();
    shift(&mut core, Key::V);
    let mut outcomes = all_landed(&three());
    outcomes[0].1 = Outcome::Failed("no".to_owned());
    let commands = pasted(&mut core, outcomes);
    assert_eq!(offered(&commands), Some((vec![p("a.jpg")], false)));
    // A paste of everything leaves the clipboard.
    let mut core = elsewhere();
    shift(&mut core, Key::V);
    assert_eq!(offered(&pasted(&mut core, all_landed(&three()))), None);
}

#[test]
fn a_failed_copy_to_the_clipboard_shows_and_the_next_one_clears_it() {
    let mut core = browsing();
    shift(&mut core, Key::C);
    core.handle(Event::Copied(Err(
        "Cannot copy the collected files: no display".to_owned(),
    )));
    assert!(core.view().copy_error.is_some());
    press(&mut core, Key::Right);
    shift(&mut core, Key::C);
    assert_eq!(core.view().copy_error, None);
}
