//! The collection: files marked one by one to be copied or moved together.
//! It lives as long as pixpixpix runs.

use std::path::{Path, PathBuf};

use super::{Command, Core, Focus, Key, KeyHint, KeyPress, Notice};
use crate::decode::DecodedImage;
use crate::paste::{Clash, Landed, Outcome};
use crate::{folder, unpack};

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

/// The question about a collected file whose name is taken in the folder
/// it is pasted into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasteClash {
    /// The file's name.
    pub name: String,
    /// The folder it is pasted into.
    pub dir: PathBuf,
    pub mark: Fate,
    /// How many more files wait with the same question.
    pub more: usize,
}

/// An answer to a [`PasteClash`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClashChoice {
    /// The file stays where it is, and in the collection.
    Skip,
    /// The file lands under the first free name `name (2).ext`.
    Rename,
    /// The file in the folder goes to the trash first.
    Replace,
}

/// A paste under way.
#[derive(Debug)]
pub(super) struct Pasting {
    /// The folder the files go into.
    dir: PathBuf,
    /// The files whose name is taken; the first one is asked about.
    clashes: Vec<(PathBuf, Fate)>,
    /// The files that arrived.
    landed: Vec<Landed>,
    skipped: usize,
    /// Why files could not be copied or moved.
    failed: Vec<String>,
    /// Files are being copied or moved right now.
    busy: bool,
}

/// A paste that `u` can take back.
#[derive(Debug)]
pub(super) struct Paste {
    /// The files that arrived.
    landed: Vec<Landed>,
    /// How many trashings `u` could take back when the paste ended: the
    /// ones after it go back first.
    after: usize,
}

/// While a paste is what `u` takes back next.
pub(super) const UNDO_PASTE_KEY: KeyHint = KeyHint {
    keys: "U",
    action: "undo paste",
};

/// The keys while a [`PasteClash`] is asked.
pub(super) const CLASH_KEYS: &[KeyHint] = &[
    KeyHint {
        keys: "Enter",
        action: "rename",
    },
    KeyHint {
        keys: "R",
        action: "replace",
    },
    KeyHint {
        keys: "S/Esc",
        action: "skip",
    },
];

/// Listed with [`PANE_KEY`].
pub(super) const PASTE_KEY: KeyHint = KeyHint {
    keys: "Shift+V",
    action: "paste here",
};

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
    PASTE_KEY,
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
        commands.extend(self.offer_collection());
        commands
    }

    /// The collected files go on the system clipboard, for a file manager
    /// to paste: as files to move when every one is marked so, else to
    /// copy. An empty collection leaves the clipboard as it is.
    pub(super) fn offer_collection(&mut self) -> Vec<Command> {
        let files = &self.view.collection;
        if files.is_empty() {
            return Vec::new();
        }
        let command = Command::CopyFiles {
            paths: files.iter().map(|file| file.path.clone()).collect(),
            cut: files.iter().all(|file| file.mark == Fate::Move),
        };
        self.view.copy_error = None;
        vec![command]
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
                return self.offer_collection();
            }
            Key::V if key.shift => return self.paste_here(),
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

    /// Whether files are being copied or moved right now.
    pub(super) fn pasting(&self) -> bool {
        self.unpasting || self.pasting.as_ref().is_some_and(|pasting| pasting.busy)
    }

    /// The folder `Shift`+`v` pastes into: the one highlighted in the dir
    /// column while it has the focus, else the folder of the file selected
    /// in the overview, else the folder of the file shown.
    fn paste_dir(&self) -> Option<PathBuf> {
        let highlighted = self
            .view
            .dir_column
            .as_ref()
            .filter(|_| self.view.focus == Focus::Dirs)
            .and_then(|column| column.dirs.get(column.highlight?).cloned());
        if highlighted.is_some() {
            return highlighted;
        }
        match &self.view.overview {
            Some(overview) if overview.bin => None,
            Some(overview) => self
                .selected_path()
                .and_then(|path| path.parent().map(Path::to_path_buf))
                .or_else(|| Some(overview.root.clone())),
            None => self.dir.clone(),
        }
    }

    /// `Shift`+`v`: the collected files are copied and moved into the
    /// current folder, off the UI thread. Nothing changes inside an
    /// archive.
    pub(super) fn paste_here(&mut self) -> Vec<Command> {
        if self.pasting.is_some() || self.view.collection.is_empty() {
            return Vec::new();
        }
        let Some(dir) = self.paste_dir() else {
            return Vec::new();
        };
        if unpack::is_archived(&dir) {
            self.view.key_line.notice = Some(Notice::ReadOnly);
            return Vec::new();
        }
        self.view.key_line.notice = None;
        self.view.paste_error = None;
        let items = self
            .view
            .collection
            .iter()
            .map(|file| (file.path.clone(), file.mark))
            .collect();
        self.pasting = Some(Pasting {
            dir: dir.clone(),
            clashes: Vec::new(),
            landed: Vec::new(),
            skipped: 0,
            failed: Vec::new(),
            busy: true,
        });
        vec![Command::Paste {
            items,
            dir,
            clash: Clash::Ask,
        }]
    }

    /// A [`Command::Paste`] finished: the files that arrived, and those
    /// that are gone or were there already, leave the collection; the ones
    /// whose name is taken are asked about, one by one.
    pub(super) fn pasted(&mut self, dir: &Path, outcomes: Vec<(PathBuf, Outcome)>) -> Vec<Command> {
        let marks: Vec<(PathBuf, Fate)> = self
            .view
            .collection
            .iter()
            .map(|file| (file.path.clone(), file.mark))
            .collect();
        let Some(pasting) = self.pasting.as_mut().filter(|p| p.dir == dir) else {
            return Vec::new();
        };
        pasting.busy = false;
        let mut out = Vec::new();
        for (path, outcome) in outcomes {
            match outcome {
                Outcome::Landed(landed) => {
                    pasting.landed.push(landed);
                    out.push(path);
                }
                Outcome::Same | Outcome::Gone => out.push(path),
                Outcome::Clash => {
                    let mark = marks.iter().find(|(known, _)| *known == path);
                    if let Some((_, mark)) = mark {
                        pasting.clashes.push((path, *mark));
                    }
                }
                Outcome::Failed(message) => pasting.failed.push(message),
            }
        }
        self.uncollect(&out);
        let mut commands = self.next_clash();
        if !out.is_empty() {
            commands.extend(self.offer_collection());
        }
        commands
    }

    /// Asks about the next file whose name is taken, or ends the paste.
    fn next_clash(&mut self) -> Vec<Command> {
        let Some(pasting) = &self.pasting else {
            return Vec::new();
        };
        let Some((path, mark)) = pasting.clashes.first() else {
            return self.finish_paste();
        };
        self.view.paste_clash = Some(PasteClash {
            name: folder::file_name(path),
            dir: pasting.dir.clone(),
            mark: *mark,
            more: pasting.clashes.len().saturating_sub(1),
        });
        Vec::new()
    }

    /// The answer about the file whose name is taken.
    pub(super) fn answer_clash(&mut self, choice: ClashChoice) -> Vec<Command> {
        let Some(pasting) = self.pasting.as_mut().filter(|p| !p.busy) else {
            return Vec::new();
        };
        if pasting.clashes.is_empty() {
            return Vec::new();
        }
        let (path, mark) = pasting.clashes.remove(0);
        self.view.paste_clash = None;
        let clash = match choice {
            ClashChoice::Skip => {
                pasting.skipped = pasting.skipped.saturating_add(1);
                return self.next_clash();
            }
            ClashChoice::Rename => Clash::Rename,
            ClashChoice::Replace => Clash::Replace,
        };
        pasting.busy = true;
        vec![Command::Paste {
            items: vec![(path, mark)],
            dir: pasting.dir.clone(),
            clash,
        }]
    }

    /// The paste is over: a note says how many files were copied, moved
    /// and skipped, and the first failure shows. An open overview is
    /// scanned again, since its folders changed.
    fn finish_paste(&mut self) -> Vec<Command> {
        let Some(pasting) = self.pasting.take() else {
            return Vec::new();
        };
        self.view.paste_clash = None;
        let moved = pasting.landed.iter().filter(|l| l.moved).count();
        let copied = pasting.landed.len().saturating_sub(moved);
        let parts: Vec<String> = [
            (copied, "copied"),
            (moved, "moved"),
            (pasting.skipped, "skipped"),
            (pasting.failed.len(), "failed"),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, what)| format!("{what} {count}"))
        .collect();
        let text = if parts.is_empty() {
            "nothing to paste here".to_owned()
        } else {
            parts.join(", ")
        };
        self.tell(text, false);
        self.view.paste_error =
            pasting
                .failed
                .first()
                .map(|first| match pasting.failed.len().saturating_sub(1) {
                    0 => first.clone(),
                    more => format!("{first} (and {more} more)"),
                });
        if pasting.landed.is_empty() {
            return Vec::new();
        }
        self.pastes.push(Paste {
            landed: pasting.landed,
            after: self.trashed.len(),
        });
        self.rescan_overview()
    }

    /// Scans an open overview again, its selection kept: files came or
    /// went in its folders.
    fn rescan_overview(&mut self) -> Vec<Command> {
        let mut commands = Vec::new();
        let rescan = self
            .view
            .overview
            .as_ref()
            .filter(|overview| !overview.bin)
            .map(|overview| (overview.root.clone(), overview.scanning));
        if let Some((root, scanning)) = rescan {
            self.gallery_select(self.selected_path());
            if scanning {
                commands.push(Command::CancelScan);
            }
            commands.extend(self.scan_overview(root));
        }
        commands
    }

    /// Whether `u` takes back a paste next: there is one, and nothing was
    /// trashed since.
    pub(super) fn undoes_paste(&self) -> bool {
        self.pastes
            .last()
            .is_some_and(|paste| paste.after >= self.trashed.len())
    }

    /// `u`: the last thing done goes back, a paste or a trashing.
    pub(super) fn undo_last(&mut self) -> Vec<Command> {
        if !self.undoes_paste() {
            return self.undo_trash();
        }
        if self.unpasting || self.pasting.is_some() {
            return Vec::new();
        }
        let Some(paste) = self.pastes.pop() else {
            return Vec::new();
        };
        self.view.paste_error = None;
        self.unpasting = true;
        vec![Command::UndoPaste(paste.landed)]
    }

    /// A [`Command::UndoPaste`] finished: a note says what went back, and
    /// the first file that could not shows why.
    pub(super) fn paste_undone(
        &mut self,
        results: &[(Landed, Result<(), String>)],
    ) -> Vec<Command> {
        self.unpasting = false;
        let done = |moved: bool| {
            results
                .iter()
                .filter(|(landed, result)| landed.moved == moved && result.is_ok())
                .count()
        };
        let failed: Vec<&String> = results
            .iter()
            .filter_map(|(_, result)| result.as_ref().err())
            .collect();
        let parts: Vec<String> = [
            (done(true), "moved back"),
            (done(false), "sent to the trash"),
            (failed.len(), "failed"),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, what)| format!("{count} {what}"))
        .collect();
        self.tell(format!("paste undone: {}", parts.join(", ")), false);
        self.view.paste_error = failed
            .first()
            .map(|first| match failed.len().saturating_sub(1) {
                0 => (*first).clone(),
                more => format!("{first} (and {more} more)"),
            });
        self.rescan_overview()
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
