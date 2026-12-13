//! libarchive, loaded the first time an archive is read: lists the entries of
//! a ZIP, CBZ, 7z, RAR or CBR file and reads one of them. The library is
//! never linked at build time; without it an archive still shows as a folder
//! and entering it says what to install.
//!
//! The C API used here is the one of libarchive 3.2 and newer, as declared in
//! `archive.h` and `archive_entry.h`. Entry names come from the archive and
//! are not trusted: [`normalise`] drops every name that would lead out of the
//! archive.
#![expect(
    unsafe_code,
    reason = "calls into libarchive, a C library loaded at runtime"
)]

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fmt;
use std::io::Write;
use std::path::Path;
use std::ptr;

use libloading::Library;

/// The file types read as archives, by extension.
pub const EXTENSIONS: &[&str] = &["zip", "cbz", "7z", "rar", "cbr"];

/// True when the extension of `path` is one of [`EXTENSIONS`].
pub fn is_archive(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_lowercase().as_str()))
}

/// Where the library is looked for, in this order.
pub const LIBRARY_NAMES: &[&str] = if cfg!(target_os = "macos") {
    &[
        "/usr/lib/libarchive.2.dylib",
        "/usr/lib/libarchive.dylib",
        "/opt/homebrew/opt/libarchive/lib/libarchive.13.dylib",
        "/usr/local/opt/libarchive/lib/libarchive.13.dylib",
    ]
} else {
    &["libarchive.so.13", "libarchive.so"]
};

/// How to get libarchive, after it was not found.
pub const INSTALL_HINT: &str = if cfg!(target_os = "macos") {
    "It is part of macOS; otherwise install libarchive with Homebrew."
} else {
    "Install libarchive13t64 on Debian or Ubuntu, or libarchive on Fedora and Arch."
};

/// `ARCHIVE_OK`.
const OK: c_int = 0;
/// `ARCHIVE_EOF`.
const EOF: c_int = 1;
/// `ARCHIVE_WARN`: the operation succeeded in part, the entry is usable.
const WARN: c_int = -20;
/// `AE_IFMT`.
const FILE_TYPE: Mode = 0o170_000;
/// `AE_IFDIR`.
const DIRECTORY: Mode = 0o040_000;
/// The block size libarchive reads the file with.
const BLOCK: usize = 64 * 1024;
/// How much of an entry is read between two looks at the cancellation.
const CHUNK: usize = 256 * 1024;

/// `mode_t`, which `archive_entry_filetype` returns.
#[cfg(target_os = "macos")]
type Mode = u16;
#[cfg(not(target_os = "macos"))]
type Mode = u32;

type Handle = *mut c_void;
type EntryHandle = *mut c_void;
type ReadNew = unsafe extern "C" fn() -> Handle;
type Support = unsafe extern "C" fn(Handle) -> c_int;
type OpenFilename = unsafe extern "C" fn(Handle, *const c_char, usize) -> c_int;
type NextHeader = unsafe extern "C" fn(Handle, *mut EntryHandle) -> c_int;
type ReadData = unsafe extern "C" fn(Handle, *mut c_void, usize) -> isize;
type ErrorString = unsafe extern "C" fn(Handle) -> *const c_char;
type HasEncrypted = unsafe extern "C" fn(Handle) -> c_int;
type Free = unsafe extern "C" fn(Handle) -> c_int;
type EntryPathname = unsafe extern "C" fn(EntryHandle) -> *const c_char;
type EntryFiletype = unsafe extern "C" fn(EntryHandle) -> Mode;
type EntrySize = unsafe extern "C" fn(EntryHandle) -> i64;
type EntryEncrypted = unsafe extern "C" fn(EntryHandle) -> c_int;

/// The loaded library with the functions used.
pub struct Archive {
    read_new: ReadNew,
    support_filters: Support,
    support_formats: Support,
    open_filename: OpenFilename,
    next_header: NextHeader,
    read_data: ReadData,
    error_string: ErrorString,
    has_encrypted: HasEncrypted,
    free: Free,
    pathname_utf8: EntryPathname,
    pathname: EntryPathname,
    filetype: EntryFiletype,
    size: EntrySize,
    encrypted: EntryEncrypted,
    /// Keeps the functions above loaded.
    _library: Library,
}

/// Why an archive could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The archive or the entry is protected by a password.
    Protected,
    /// Anything else, as a message for the user.
    Other(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Protected => f.write_str(PROTECTED),
            Self::Other(message) => f.write_str(message),
        }
    }
}

/// What entering a protected archive says.
pub const PROTECTED: &str = "protected by a password and cannot be opened";

/// One entry of an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The path inside the archive, its parts joined by `/`, as
    /// [`normalise`] gives it.
    pub path: String,
    /// A folder.
    pub dir: bool,
    /// The unpacked size in bytes; 0 when the archive does not say.
    pub size: u64,
    /// The entry's data or name is encrypted.
    pub encrypted: bool,
}

/// Loads the first of `names` that exists. The error is meant for the user.
pub fn load(names: &[&str]) -> Result<Archive, String> {
    let mut reason = String::new();
    for name in names {
        // SAFETY: libarchive runs no initialisation code with preconditions
        // when loaded.
        match unsafe { Library::new(*name) } {
            Ok(library) => return functions(library),
            Err(e) => reason = e.to_string(),
        }
    }
    Err(missing(names, &reason))
}

/// The message when none of `names` could be loaded, the last for `reason`.
pub fn missing(names: &[&str], reason: &str) -> String {
    format!(
        "Archives need libarchive, which was not found (tried {}: {reason}). {INSTALL_HINT}",
        names.join(", ")
    )
}

fn functions(library: Library) -> Result<Archive, String> {
    let missing = |e: libloading::Error| format!("Archives need libarchive 3.2 or newer: {e}");
    // SAFETY: the types match the declarations in `archive.h` and
    // `archive_entry.h`, and the library is kept loaded as long as the
    // pointers live.
    unsafe {
        Ok(Archive {
            read_new: *library
                .get::<ReadNew>(b"archive_read_new\0")
                .map_err(missing)?,
            support_filters: *library
                .get::<Support>(b"archive_read_support_filter_all\0")
                .map_err(missing)?,
            support_formats: *library
                .get::<Support>(b"archive_read_support_format_all\0")
                .map_err(missing)?,
            open_filename: *library
                .get::<OpenFilename>(b"archive_read_open_filename\0")
                .map_err(missing)?,
            next_header: *library
                .get::<NextHeader>(b"archive_read_next_header\0")
                .map_err(missing)?,
            read_data: *library
                .get::<ReadData>(b"archive_read_data\0")
                .map_err(missing)?,
            error_string: *library
                .get::<ErrorString>(b"archive_error_string\0")
                .map_err(missing)?,
            has_encrypted: *library
                .get::<HasEncrypted>(b"archive_read_has_encrypted_entries\0")
                .map_err(missing)?,
            free: *library
                .get::<Free>(b"archive_read_free\0")
                .map_err(missing)?,
            pathname_utf8: *library
                .get::<EntryPathname>(b"archive_entry_pathname_utf8\0")
                .map_err(missing)?,
            pathname: *library
                .get::<EntryPathname>(b"archive_entry_pathname\0")
                .map_err(missing)?,
            filetype: *library
                .get::<EntryFiletype>(b"archive_entry_filetype\0")
                .map_err(missing)?,
            size: *library
                .get::<EntrySize>(b"archive_entry_size\0")
                .map_err(missing)?,
            encrypted: *library
                .get::<EntryEncrypted>(b"archive_entry_is_encrypted\0")
                .map_err(missing)?,
            _library: library,
        })
    }
}

/// An entry name as a path inside the archive: its parts joined by `/`,
/// without empty parts and `.`. None for a name with a `..` part or without
/// any part, which would lead out of the archive or name nothing.
pub fn normalise(name: &str) -> Option<String> {
    let parts: Vec<&str> = name
        .split(['/', '\\'])
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    if parts.is_empty() || parts.contains(&"..") {
        return None;
    }
    Some(parts.join("/"))
}

/// An archive file being read, entry by entry.
struct Reader<'a> {
    archive: &'a Archive,
    handle: Handle,
}

impl Drop for Reader<'_> {
    fn drop(&mut self) {
        // SAFETY: the handle came from `archive_read_new` and is freed once.
        unsafe { (self.archive.free)(self.handle) };
    }
}

impl<'a> Reader<'a> {
    /// Opens `file` for reading, every format and filter the library knows.
    fn open(archive: &'a Archive, file: &Path) -> Result<Self, Error> {
        let name = CString::new(file.as_os_str().as_encoded_bytes())
            .map_err(|_| Error::Other("the file name holds a NUL byte".to_owned()))?;
        // SAFETY: `archive_read_new` has no preconditions.
        let handle = unsafe { (archive.read_new)() };
        if handle.is_null() {
            return Err(Error::Other("libarchive is out of memory".to_owned()));
        }
        let reader = Self { archive, handle };
        // SAFETY: the handle is live, and the name is a NUL-terminated
        // string that lives through the call.
        let code = unsafe {
            (archive.support_filters)(handle);
            (archive.support_formats)(handle);
            (archive.open_filename)(handle, name.as_ptr(), BLOCK)
        };
        if code != OK && code != WARN {
            return Err(reader.error());
        }
        Ok(reader)
    }

    /// What the library says about its last failure.
    fn error(&self) -> Error {
        // SAFETY: the handle is live; the string, when there is one, is
        // NUL-terminated and lives until the next call on the handle.
        let message = unsafe {
            let text = (self.archive.error_string)(self.handle);
            if text.is_null() {
                String::new()
            } else {
                CStr::from_ptr(text).to_string_lossy().into_owned()
            }
        };
        let lower = message.to_lowercase();
        if lower.contains("ncrypt") || lower.contains("passphrase") {
            Error::Protected
        } else if message.is_empty() {
            Error::Other("the archive cannot be read".to_owned())
        } else {
            Error::Other(message)
        }
    }

    /// The next entry, or None at the end of the archive. An entry whose
    /// name leads out of the archive is passed over.
    fn next(&mut self) -> Result<Option<Entry>, Error> {
        loop {
            let mut entry: EntryHandle = ptr::null_mut();
            // SAFETY: the handle is live and `entry` is a place for the
            // pointer the call sets.
            let code = unsafe { (self.archive.next_header)(self.handle, &raw mut entry) };
            if code == EOF {
                return Ok(None);
            }
            if (code != OK && code != WARN) || entry.is_null() {
                return Err(self.error());
            }
            // SAFETY: `entry` is the live entry of this header; its strings
            // are NUL-terminated and live until the next header is read.
            let (name, mode, size, encrypted) = unsafe {
                let mut name = (self.archive.pathname_utf8)(entry);
                if name.is_null() {
                    name = (self.archive.pathname)(entry);
                }
                let name = if name.is_null() {
                    String::new()
                } else {
                    CStr::from_ptr(name).to_string_lossy().into_owned()
                };
                (
                    name,
                    (self.archive.filetype)(entry),
                    (self.archive.size)(entry),
                    (self.archive.encrypted)(entry) > 0,
                )
            };
            let Some(path) = normalise(&name) else {
                continue;
            };
            return Ok(Some(Entry {
                path,
                dir: mode & FILE_TYPE == DIRECTORY,
                size: u64::try_from(size).unwrap_or(0),
                encrypted,
            }));
        }
    }

    /// Whether the archive says it holds encrypted entries, as far as read.
    fn has_encrypted(&self) -> bool {
        // SAFETY: the handle is live.
        unsafe { (self.archive.has_encrypted)(self.handle) > 0 }
    }

    /// Writes the data of the entry just returned by [`Reader::next`] to
    /// `out`, at most `limit` bytes of it. False once `cancelled` says so.
    fn data(
        &mut self,
        out: &mut impl Write,
        limit: u64,
        cancelled: &impl Fn() -> bool,
    ) -> Result<bool, Error> {
        let mut buffer = vec![0_u8; CHUNK];
        let mut total = 0_u64;
        loop {
            if cancelled() {
                return Ok(false);
            }
            // SAFETY: the handle is live and the buffer is writable for its
            // whole length.
            let read = unsafe {
                (self.archive.read_data)(self.handle, buffer.as_mut_ptr().cast(), buffer.len())
            };
            let Ok(read) = usize::try_from(read) else {
                return Err(self.error());
            };
            if read == 0 {
                return Ok(true);
            }
            total = total.saturating_add(u64::try_from(read).unwrap_or(u64::MAX));
            if total > limit {
                return Err(Error::Other(
                    "the file inside the archive is too large".to_owned(),
                ));
            }
            let chunk = buffer
                .get(..read)
                .ok_or_else(|| Error::Other("the archive cannot be read".to_owned()))?;
            out.write_all(chunk)
                .map_err(|e| Error::Other(e.to_string()))?;
        }
    }
}

impl Archive {
    /// Every entry of the archive `file`, in its order; reads the headers
    /// only.
    pub fn entries(&self, file: &Path) -> Result<Vec<Entry>, Error> {
        let mut reader = Reader::open(self, file)?;
        let mut entries = Vec::new();
        while let Some(entry) = reader.next()? {
            entries.push(entry);
        }
        Ok(entries)
    }

    /// Whether the archive `file` is protected by a password: its headers
    /// cannot be read without one, or the first files in it are encrypted.
    /// Any other failure is not: entering the archive tells it.
    pub fn protected(&self, file: &Path) -> bool {
        /// How many entries are looked at for a file.
        const LOOKED_AT: usize = 16;
        let Ok(mut reader) = Reader::open(self, file) else {
            return false;
        };
        for _ in 0..LOOKED_AT {
            match reader.next() {
                Err(Error::Protected) => return true,
                Err(Error::Other(_)) | Ok(None) => break,
                Ok(Some(entry)) if entry.encrypted => return true,
                Ok(Some(entry)) if !entry.dir => break,
                Ok(Some(_)) => {}
            }
        }
        reader.has_encrypted()
    }

    /// Writes the entry `inner` of the archive `file` to `out`, at most
    /// `limit` bytes. False once `cancelled` says so.
    pub fn read(
        &self,
        file: &Path,
        inner: &str,
        out: &mut impl Write,
        limit: u64,
        cancelled: &impl Fn() -> bool,
    ) -> Result<bool, Error> {
        let mut reader = Reader::open(self, file)?;
        while let Some(entry) = reader.next()? {
            if cancelled() {
                return Ok(false);
            }
            if entry.path == inner && !entry.dir {
                if entry.encrypted {
                    return Err(Error::Protected);
                }
                return reader.data(out, limit, cancelled);
            }
        }
        Err(Error::Other(format!("{inner} is not in the archive")))
    }
}
