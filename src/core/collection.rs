//! The collection: files marked one by one to be copied or moved together.
//! It lives as long as pixpixpix runs.

use std::path::{Path, PathBuf};

use super::{Command, Core, Focus, Key, KeyHint, KeyPress};
use crate::decode::DecodedImage;
use crate::folder;

/// What becomes of a collected file when the collection is pasted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fate {
    Copy,
    Move,
}

/// One file of the collection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collected {
    pub path: PathBuf,
    pub mark: Fate,
    pub video: bool,
    /// Its thumbnail for the pane; absent while it is made.
    pub thumbnail: Option<Result<DecodedImage, String>>,
}

/// The keys of the collection's pane while it has the focus.
pub(super) const PANE_KEYS: &[KeyHint] = &[
    KeyHint {
        keys: "Left/Right",
        action: "select",
    },
    KeyHint {
        keys: "Y",
        action: "take out",
    },
    KeyHint {
        keys: "Shift+Y",
        action: "empty the collection",
    },
    KeyHint {
        keys: "V/Esc",
        action: "back",
    },
];

/// Listed while files are collected and the pane has no focus.
pub(super) const PANE_KEY: KeyHint = KeyHint {
    keys: "V",
    action: "collection",
};

impl Core {
    /// `Shift`+`c` or `Shift`+`x`: the file shown, or selected in the
    /// overview, joins the collection with `mark`. On a collected file the
    /// other key switches its mark and the same key takes it out. A file
    /// inside an archive cannot be moved.
    pub(super) fn collect(&mut self, mark: Fate) -> Vec<Command> {
        let path = match &self.view.overview {
            Some(overview) if overview.bin || self.view.focus != Focus::Image => None,
            Some(_) => self.selected_path(),
            None => self.current.clone(),
        };
        let Some(path) = path else {
            return Vec::new();
        };
        if mark == Fate::Move && self.read_only(Some(path.clone())) {
            return Vec::new();
        }
        self.view.key_line.notice = None;
        let files = &mut self.view.collection;
        let at = files.iter().position(|file| file.path == path);
        let mut commands = Vec::new();
        let did = match at.and_then(|at| files.get_mut(at)) {
            Some(file) if file.mark == mark => {
                files.retain(|file| file.path != path);
                "taken out of the collection"
            }
            Some(file) => {
                file.mark = mark;
                match mark {
                    Fate::Copy => "now collected to copy",
                    Fate::Move => "now collected to move",
                }
            }
            None => {
                files.push(Collected {
                    video: folder::is_video(&path),
                    path: path.clone(),
                    mark,
                    thumbnail: None,
                });
                commands.push(Command::DecodeCollected(path));
                match mark {
                    Fate::Copy => "collected to copy",
                    Fate::Move => "collected to move",
                }
            }
        };
        let count = self.view.collection.len();
        self.tell(format!("{did} · {count} collected"), false);
        commands.extend(self.check_collection());
        commands
    }

    /// The thumbnail of a collected file arrived.
    pub(super) fn collected_decoded(&mut self, path: &Path, result: Result<DecodedImage, String>) {
        if let Some(file) = self.view.collection.iter_mut().find(|f| f.path == path) {
            file.thumbnail = Some(result);
        }
    }

    /// `v`: the pane of the collection gets the focus, on the file picked
    /// there last. Nothing without collected files.
    pub(super) fn focus_collection(&mut self) -> Vec<Command> {
        let Some(last) = self.view.collection.len().checked_sub(1) else {
            return Vec::new();
        };
        self.view.collection_selected = Some(self.collection_picked.min(last));
        self.check_collection()
    }

    /// A key while the pane has the focus: the arrows pick a file, `y`
    /// takes it out, `v` and `Esc` go back. Every other key waits.
    pub(super) fn collection_key(&mut self, key: KeyPress) -> Vec<Command> {
        let Some(selected) = self.view.collection_selected else {
            return Vec::new();
        };
        let last = self.view.collection.len().saturating_sub(1);
        match key.key {
            Key::Left | Key::Up => self.pick_collected(selected.saturating_sub(1)),
            Key::Right | Key::Down => self.pick_collected(selected.saturating_add(1).min(last)),
            Key::Y => {
                if selected < self.view.collection.len() {
                    self.view.collection.remove(selected);
                }
                let count = self.view.collection.len();
                self.tell(
                    format!("taken out of the collection · {count} collected"),
                    false,
                );
                self.pick_collected(selected.min(count.saturating_sub(1)));
            }
            Key::V | Key::Escape => self.view.collection_selected = None,
            _ => {}
        }
        Vec::new()
    }

    /// Picks the file `index` of the pane, which keeps the focus only while
    /// it holds a file.
    fn pick_collected(&mut self, index: usize) {
        self.collection_picked = index;
        self.view.collection_selected = (!self.view.collection.is_empty()).then_some(index);
    }

    /// A click on the file `index` of the pane: it gets the focus there.
    pub(super) fn collected_clicked(&mut self, index: usize) {
        if index < self.view.collection.len() && self.view.show.is_none() {
            self.pick_collected(index);
        }
    }

    /// `Shift`+`y`: nothing is collected any more.
    pub(super) fn empty_collection(&mut self) {
        if self.view.collection.is_empty() {
            return;
        }
        self.view.collection.clear();
        self.view.collection_selected = None;
        self.collection_picked = 0;
        self.tell("collection emptied".to_owned(), false);
    }

    /// The pane loses the focus when its last file goes, and its pick never
    /// points past the files.
    fn fit_collection(&mut self) {
        let count = self.view.collection.len();
        if let Some(selected) = self.view.collection_selected {
            self.view.collection_selected =
                (count > 0).then_some(selected.min(count.saturating_sub(1)));
        }
    }

    /// Asks which of the collected files are gone from disk.
    pub(super) fn check_collection(&self) -> Vec<Command> {
        if self.view.collection.is_empty() {
            return Vec::new();
        }
        let paths = self.view.collection.iter().map(|f| f.path.clone());
        vec![Command::CheckCollected(paths.collect())]
    }

    /// These files are gone from disk: they drop out of the collection.
    pub(super) fn uncollect(&mut self, gone: &[PathBuf]) {
        self.view
            .collection
            .retain(|file| !gone.contains(&file.path));
        self.fit_collection();
    }

    /// The file at `path` went to the trash: it is collected no more.
    pub(super) fn uncollect_trashed(&mut self, path: &Path) {
        self.view.collection.retain(|file| file.path != path);
        self.fit_collection();
    }
}
