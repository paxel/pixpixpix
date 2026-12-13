//! Files inside archives. A path such as `/p/comic.cbz/chapter 2/1.jpg` names
//! a file inside the archive `/p/comic.cbz`: the archive is a folder, its
//! folders are subfolders, and an archive inside an archive is one more
//! folder. This module says where such a path lies, lists it and reads it,
//! so the rest of pixpixpix works with archives as with folders on disk.
//!
//! Pictures are read into memory, only when asked for. What needs a file on
//! disk (an archive inside an archive, a video, a file handed to another
//! app) is unpacked into the temporary folder in pixpixpix's cache folder;
//! [`clear_old`] empties it of what is older than a day.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, SystemTime};

use crate::archive::{self, Archive, Entry, Error};
use crate::folder;

/// The most bytes of one file read into memory.
const MEMORY_LIMIT: u64 = 1 << 30;
/// The most bytes of one file unpacked into the temporary folder.
const DISK_LIMIT: u64 = 1 << 36;
/// How many listings are remembered.
const LISTINGS: usize = 8;
/// How long an unpacked file stays in the temporary folder.
pub const KEPT: Duration = Duration::from_secs(24 * 60 * 60);

/// libarchive, loaded on the first archive read.
static LIBRARY: OnceLock<Result<Archive, String>> = OnceLock::new();

fn library() -> Result<&'static Archive, Error> {
    LIBRARY
        .get_or_init(|| archive::load(archive::LIBRARY_NAMES))
        .as_ref()
        .map_err(|message| Error::Other(message.clone()))
}

/// Where a path lies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// On disk, as it says.
    Disk,
    /// Inside the archive file `archive`, which is on disk: the outermost
    /// archive itself, or the unpacked copy of an archive inside it. `inner`
    /// is the path in it, its parts joined by `/`; empty for the archive
    /// as a folder.
    Inside { archive: PathBuf, inner: String },
}

/// True when `path` lies inside an archive, going by the names alone: one of
/// the folders above it is named like an archive.
pub fn inside(path: &Path) -> bool {
    path.ancestors().skip(1).any(archive::is_archive)
}

/// True when `dir` is an archive or lies inside one, going by the names
/// alone.
pub fn is_archived(dir: &Path) -> bool {
    archive::is_archive(dir) || inside(dir)
}

/// Where a new file made from `path` goes: next to `path`, or, when `path`
/// lies inside an archive, next to the outermost archive, which is never
/// written to. Going by the names alone.
pub fn beside(path: &Path, name: &str) -> PathBuf {
    let outermost = path
        .ancestors()
        .skip(1)
        .filter(|dir| archive::is_archive(dir))
        .last();
    outermost.unwrap_or(path).with_file_name(name)
}

/// The archive file on disk that `path` is or lies in, if any.
pub fn on_disk(path: &Path) -> Option<PathBuf> {
    let mut disk = PathBuf::new();
    for part in path.components() {
        disk.push(part);
        if archive::is_archive(&disk) && disk.is_file() {
            return Some(disk);
        }
    }
    None
}

/// Where `path` lies. An archive inside an archive on the way is unpacked
/// into the temporary folder.
pub fn locate(path: &Path) -> Result<Place, Error> {
    let Some(disk) = on_disk(path) else {
        return Ok(Place::Disk);
    };
    let rest: Vec<String> = path
        .strip_prefix(&disk)
        .map(|rest| {
            rest.components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    descend(disk, &rest)
}

/// The place of the parts `rest` below the archive file `file`.
fn descend(file: PathBuf, rest: &[String]) -> Result<Place, Error> {
    let mut inner = String::new();
    let mut parts = rest.iter();
    while let Some(part) = parts.next() {
        if !inner.is_empty() {
            inner.push('/');
        }
        inner.push_str(part);
        if !archive::is_archive(Path::new(part)) {
            continue;
        }
        let nested = listing(&file)?
            .iter()
            .any(|entry| !entry.dir && entry.path == inner);
        if nested {
            let unpacked = unpack(&file, &inner)?;
            return descend(unpacked, parts.as_slice());
        }
    }
    Ok(Place::Inside {
        archive: file,
        inner,
    })
}

/// A listing with what it was read from.
type Listed = (PathBuf, Option<SystemTime>, Arc<Vec<Entry>>);

/// The entries of the archive `file`, remembered until the file changes.
fn listing(file: &Path) -> Result<Arc<Vec<Entry>>, Error> {
    static LISTED: Mutex<Vec<Listed>> = Mutex::new(Vec::new());
    let changed = std::fs::metadata(file).and_then(|m| m.modified()).ok();
    let known = LISTED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .find(|(path, at, _)| path == file && *at == changed)
        .map(|(_, _, entries)| Arc::clone(entries));
    if let Some(entries) = known {
        return Ok(entries);
    }
    let entries = Arc::new(library()?.entries(file)?);
    // No password is asked for: an archive with one is not opened at all.
    if entries.iter().any(|entry| entry.encrypted) {
        return Err(Error::Protected);
    }
    let mut listed = LISTED.lock().unwrap_or_else(PoisonError::into_inner);
    listed.retain(|(path, _, _)| path != file);
    if listed.len() >= LISTINGS {
        listed.remove(0);
    }
    listed.push((file.to_path_buf(), changed, Arc::clone(&entries)));
    Ok(entries)
}

/// The name of `entry` directly in the folder `inner` of its archive, or the
/// name of the folder directly in `inner` that it lies in; whether it is
/// that folder.
fn child<'a>(entry: &'a Entry, inner: &str) -> Option<(&'a str, bool)> {
    let below = if inner.is_empty() {
        entry.path.as_str()
    } else {
        entry.path.strip_prefix(inner)?.strip_prefix('/')?
    };
    match below.split_once('/') {
        Some((folder, _)) => Some((folder, true)),
        None => Some((below, entry.dir)),
    }
}

fn io_error(error: &Error) -> io::Error {
    io::Error::other(error.to_string())
}

/// The media files directly in the folder `dir` when it is an archive or
/// lies in one, in natural order; None for a folder on disk.
pub fn list_media(dir: &Path, dots: bool) -> Option<io::Result<Vec<PathBuf>>> {
    let (file, inner) = match locate(dir) {
        Ok(Place::Disk) => return None,
        Ok(Place::Inside { archive, inner }) => (archive, inner),
        Err(error) => return Some(Err(io_error(&error))),
    };
    let entries = match listing(&file) {
        Ok(entries) => entries,
        Err(error) => return Some(Err(io_error(&error))),
    };
    let mut files: Vec<PathBuf> = entries
        .iter()
        .filter_map(|entry| child(entry, &inner))
        .filter(|(_, folder)| !folder)
        .map(|(name, _)| dir.join(name))
        .filter(|path| (dots || !folder::is_dot(path)) && folder::is_media(path))
        .collect();
    folder::sort_natural(&mut files);
    files.dedup();
    Some(Ok(files))
}

/// The folders directly in the folder `dir` when it is an archive or lies in
/// one, the archives in it among them, in natural order; None for a folder
/// on disk.
pub fn list_dirs(dir: &Path, dots: bool) -> Option<io::Result<Vec<PathBuf>>> {
    let (file, inner) = match locate(dir) {
        Ok(Place::Disk) => return None,
        Ok(Place::Inside { archive, inner }) => (archive, inner),
        Err(error) => return Some(Err(io_error(&error))),
    };
    let entries = match listing(&file) {
        Ok(entries) => entries,
        Err(error) => return Some(Err(io_error(&error))),
    };
    let names: BTreeSet<&str> = entries
        .iter()
        .filter_map(|entry| child(entry, &inner))
        .filter(|(name, folder)| *folder || archive::is_archive(Path::new(name)))
        .map(|(name, _)| name)
        .collect();
    let mut dirs: Vec<PathBuf> = names
        .into_iter()
        .map(|name| dir.join(name))
        .filter(|path| dots || !folder::is_dot(path))
        .collect();
    folder::sort_natural(&mut dirs);
    Some(Ok(dirs))
}

/// The whole file at `path` when it lies inside an archive, or `Ok(None)`
/// when cancelled while reading; None for a file on disk.
pub fn read(path: &Path, cancelled: &impl Fn() -> bool) -> Option<io::Result<Option<Vec<u8>>>> {
    let (file, inner) = match locate(path) {
        Ok(Place::Disk) => return None,
        Ok(Place::Inside { archive, inner }) => (archive, inner),
        Err(error) => return Some(Err(io_error(&error))),
    };
    let mut bytes = Vec::new();
    let read = library()
        .and_then(|library| library.read(&file, &inner, &mut bytes, MEMORY_LIMIT, cancelled));
    Some(match read {
        Ok(true) => Ok(Some(bytes)),
        Ok(false) => Ok(None),
        Err(error) => Err(io_error(&error)),
    })
}

/// A file on disk with the content of `path`: the path itself when it is on
/// disk, else its copy in the temporary folder, unpacked now if it is not
/// there yet. The error is meant for the user.
pub fn real(path: &Path) -> Result<PathBuf, String> {
    match locate(path).map_err(|e| e.to_string())? {
        Place::Disk => Ok(path.to_path_buf()),
        Place::Inside { archive, inner } => unpack(&archive, &inner).map_err(|e| e.to_string()),
    }
}

/// Whether `path` is an archive protected by a password. Without libarchive
/// nothing is known to be. An archive inside an archive is unpacked to
/// tell.
pub fn is_protected(path: &Path) -> bool {
    if !archive::is_archive(path) {
        return false;
    }
    match locate(path) {
        Ok(Place::Inside { archive, inner }) if inner.is_empty() => {
            matches!(listing(&archive), Err(Error::Protected))
        }
        Err(Error::Protected) => true,
        _ => false,
    }
}

/// The temporary folder: `tmp` in pixpixpix's cache folder, or in the
/// system's temporary folder without one.
pub fn temp_dir() -> PathBuf {
    directories::ProjectDirs::from("io.github", "paxel", "pixpixpix")
        .map_or_else(
            || std::env::temp_dir().join("pixpixpix"),
            |dirs| dirs.cache_dir().to_path_buf(),
        )
        .join("tmp")
}

/// Where the entry `inner` of the archive `file` is unpacked to in `root`: a
/// folder named after the archive, when it changed and the entry, holding
/// the file under its own name, so another app shows the right name. Only
/// the last part of the entry's name is used, never a path from the archive.
pub fn unpacked_path(root: &Path, file: &Path, inner: &str) -> PathBuf {
    let changed = std::fs::metadata(file)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos());
    let key = format!("{}\0{changed}\0{inner}", file.display());
    let name = inner.rsplit('/').next().unwrap_or(inner);
    root.join(format!("{:x}", md5::compute(key)))
        .join(if name.is_empty() { "file" } else { name })
}

/// Unpacks the entry `inner` of the archive `file` into the temporary
/// folder, unless it is there already, and returns where.
fn unpack(file: &Path, inner: &str) -> Result<PathBuf, Error> {
    let target = unpacked_path(&temp_dir(), file, inner);
    if target.is_file() {
        return Ok(target);
    }
    let other = |e: io::Error| Error::Other(format!("Cannot unpack {inner}: {e}"));
    let dir = target
        .parent()
        .ok_or_else(|| Error::Other(format!("Cannot unpack {inner}")))?;
    std::fs::create_dir_all(dir).map_err(other)?;
    // Written under another name first: a half-written file is never taken
    // for the unpacked one.
    let part = dir.join(format!(".part-{:?}", std::thread::current().id()));
    let mut out = std::fs::File::create(&part).map_err(other)?;
    let done = library()?.read(file, inner, &mut out, DISK_LIMIT, &|| false);
    drop(out);
    match done {
        Ok(_) => {
            std::fs::rename(&part, &target).map_err(other)?;
            Ok(target)
        }
        Err(error) => {
            // Best effort: the next start clears what is left.
            let _ = std::fs::remove_file(&part);
            Err(error)
        }
    }
}

/// Deletes what in the temporary folder `root` was unpacked more than `kept`
/// before `now`; newer files stay. A folder that is missing or cannot be
/// read is left alone.
pub fn clear_old(root: &Path, now: SystemTime, kept: Duration) {
    let Ok(folders) = std::fs::read_dir(root) else {
        return;
    };
    for folder in folders.filter_map(Result::ok) {
        let path = folder.path();
        let old = folder
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|at| now.duration_since(at).ok())
            .is_some_and(|age| age > kept);
        if !old {
            continue;
        }
        // Best effort: what cannot be deleted now is tried at the next start.
        let _ = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
    }
}
