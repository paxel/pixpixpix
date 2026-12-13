//! The collection: files marked one by one to be copied or moved together.
//! It lives as long as pixpixpix runs.

use std::path::{Path, PathBuf};

use super::{Command, Core, Focus};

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
}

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
                    path: path.clone(),
                    mark,
                });
                match mark {
                    Fate::Copy => "collected to copy",
                    Fate::Move => "collected to move",
                }
            }
        };
        let count = self.view.collection.len();
        self.tell(format!("{did} · {count} collected"), false);
        self.check_collection()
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
    }

    /// The file at `path` went to the trash: it is collected no more.
    pub(super) fn uncollect_trashed(&mut self, path: &Path) {
        self.view.collection.retain(|file| file.path != path);
    }
}
