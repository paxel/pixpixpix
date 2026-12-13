//! Pasting collected files into a folder: a copy or a move per file, never
//! over a file that is there unless told how. A move to another drive
//! copies, checks the copy and only then removes the source.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::core::Fate;
use crate::{folder, trash, unpack};

/// What to do when the name of a file is taken in the target folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clash {
    /// Nothing: the clash is told.
    Ask,
    /// Land the file under the first free name `name (2).ext`,
    /// `name (3).ext`…
    Rename,
    /// Send the file that is there to the trash first.
    Replace,
}

/// A file that arrived in the target folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Landed {
    /// Where it was collected.
    pub source: PathBuf,
    /// Where it is now.
    pub target: PathBuf,
    /// It was moved; the source is gone.
    pub moved: bool,
    /// A file of that name was sent to the trash for it.
    pub replaced: bool,
}

/// What became of one file of a paste.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Landed(Landed),
    /// The name is taken in the target folder; nothing was done.
    Clash,
    /// The file is in the target folder already and was to be moved there.
    Same,
    /// The file is no longer where it was collected.
    Gone,
    /// Why it could not be copied or moved; meant for the user.
    Failed(String),
}

/// Copies or moves `source` into the folder `dir` as `fate` says, handling
/// a taken name as `clash` says. A file inside an archive is copied out of
/// it.
pub fn paste(source: &Path, fate: Fate, dir: &Path, clash: Clash) -> Outcome {
    let name = folder::file_name(source);
    let verb = match fate {
        Fate::Copy => "copy",
        Fate::Move => "move",
    };
    let failed = |reason: String| Outcome::Failed(format!("Cannot {verb} {name}: {reason}"));
    if fate == Fate::Move && source.parent() == Some(dir) {
        return Outcome::Same;
    }
    let real = match unpack::real(source) {
        Ok(real) if real.is_file() => real,
        Ok(_) => return Outcome::Gone,
        Err(_) if unpack::on_disk(source).is_none() => return Outcome::Gone,
        Err(reason) => return failed(reason),
    };
    let mut target = dir.join(&name);
    let mut replaced = false;
    if target.symlink_metadata().is_ok() {
        match clash {
            Clash::Ask => return Outcome::Clash,
            Clash::Rename => target = free_name(dir, &name),
            Clash::Replace => {
                if same_file(&real, &target) {
                    return failed("it would replace itself".to_owned());
                }
                if !target.is_file() {
                    return failed("what is there is not a file".to_owned());
                }
                if let Err(reason) = trash::move_to_trash(&target) {
                    return failed(reason);
                }
                replaced = true;
            }
        }
    }
    let done = match fate {
        Fate::Copy => copy_new(&real, &target),
        Fate::Move => move_new(&real, &target),
    };
    match done {
        Ok(()) => Outcome::Landed(Landed {
            source: source.to_path_buf(),
            target,
            moved: fate == Fate::Move,
            replaced,
        }),
        Err(error) => {
            if replaced {
                // Best effort: the file that made room comes back.
                let _ = trash::restore(std::slice::from_ref(&target));
            }
            failed(error.to_string())
        }
    }
}

/// Takes one pasted file back: a moved file returns to where it was, a
/// copy goes to the trash, and a file that was replaced comes back from the
/// trash. The error is meant for the user.
pub fn undo(landed: &Landed) -> Result<(), String> {
    let name = folder::file_name(&landed.target);
    let cannot = |reason: String| format!("Cannot take {name} back: {reason}");
    if landed.moved && landed.source.symlink_metadata().is_ok() {
        return Err(cannot("its old place is taken".to_owned()));
    }
    let mut pasted = landed.target.clone();
    if landed.replaced {
        // The trash puts back the file trashed last from a place, so the
        // pasted file leaves the place before it could be trashed from it.
        let dir = landed.target.parent().unwrap_or(Path::new(""));
        pasted = free_name(dir, &name);
        fs::rename(&landed.target, &pasted).map_err(|e| cannot(e.to_string()))?;
        if let Err(reason) = trash::restore(std::slice::from_ref(&landed.target)) {
            // Best effort: the pasted file gets its name back.
            let _ = fs::rename(&pasted, &landed.target);
            return Err(reason);
        }
    }
    if landed.moved {
        move_new(&pasted, &landed.source).map_err(|e| cannot(e.to_string()))
    } else {
        trash::move_to_trash(&pasted)
    }
}

/// Whether both paths name the same file on disk.
fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// The first of `name (2).ext`, `name (3).ext`… that is free in `dir`.
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name, String::new()),
    };
    let mut number = 2_u32;
    loop {
        let candidate = dir.join(format!("{stem} ({number}){extension}"));
        if candidate.symlink_metadata().is_err() || number == u32::MAX {
            return candidate;
        }
        number = number.saturating_add(1);
    }
}

/// Copies `from` to `to`, which must not exist, with its permissions and
/// modification time. A copy that fails halfway is removed.
fn copy_new(from: &Path, to: &Path) -> io::Result<()> {
    let mut source = File::open(from)?;
    let mut target = OpenOptions::new().write(true).create_new(true).open(to)?;
    let copied = io::copy(&mut source, &mut target).and_then(|_| {
        let metadata = source.metadata()?;
        target.set_permissions(metadata.permissions())?;
        target.set_modified(metadata.modified()?)?;
        target.sync_all()
    });
    drop(target);
    if copied.is_err() {
        // Best effort: half a copy helps nobody.
        let _ = fs::remove_file(to);
    }
    copied
}

/// Moves `from` to `to`, which must not exist. On the same drive that is a
/// rename; to another drive the file is copied, the copy is compared with
/// the source, and only then the source is removed.
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    if to.symlink_metadata().is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "a file of that name is there",
        ));
    }
    match fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => move_across(from, to),
        Err(error) => Err(error),
    }
}

/// The move to another drive: copy, compare, remove the source. The copy
/// goes again when it differs or the source cannot be removed, so the file
/// is never in both places for good.
pub fn move_across(from: &Path, to: &Path) -> io::Result<()> {
    copy_new(from, to)?;
    let moved = match same_content(from, to) {
        Ok(true) => fs::remove_file(from),
        Ok(false) => Err(io::Error::other("the copy differs from the file")),
        Err(error) => Err(error),
    };
    if moved.is_err() {
        // Best effort: the source is still whole.
        let _ = fs::remove_file(to);
    }
    moved
}

/// Whether the files at `a` and `b` hold the same bytes.
fn same_content(a: &Path, b: &Path) -> io::Result<bool> {
    let (mut a, mut b) = (File::open(a)?, File::open(b)?);
    if a.metadata()?.len() != b.metadata()?.len() {
        return Ok(false);
    }
    let mut left = vec![0_u8; 1 << 16];
    let mut right = vec![0_u8; 1 << 16];
    loop {
        let read = a.read(&mut left)?;
        if read == 0 {
            return Ok(true);
        }
        let (Some(left), Some(right)) = (left.get(..read), right.get_mut(..read)) else {
            return Ok(false);
        };
        b.read_exact(right)?;
        if left != right {
            return Ok(false);
        }
    }
}
