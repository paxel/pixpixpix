//! The app core: every behaviour of the viewer as a state machine. It consumes
//! [`Event`]s, keeps the [`View`] the UI draws, and asks the outside world for
//! work through [`Command`]s. It does no I/O itself.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::decode::{DecodedImage, Frame};
use crate::metadata::{Metadata, Strip};
use crate::paste::{Clash, Landed, Outcome};
use crate::rotate::Rotation;
use crate::settings::Settings;
use crate::startup::NoFile;
use crate::tracks::Kind;
use crate::{associations, folder, unpack};

mod collection;
mod edits;
mod info;
mod overview;

pub use edits::{
    Block, Color, EditsView, Export, ExportFormat, ExportView, HANDLE_REACH, ImagePoint, Mark,
    Region, SaveChoice, SaveDialog, Shape, Size, Tool, Toolbar, ToolbarClick, cropped, degrees,
    turned, unturned,
};
use edits::{Dialog, Edits, Exporting};

pub use collection::{ClashChoice, Collected, Fate, PasteClash};
use info::Info;
pub use info::{DATE_FORMAT_ERROR, MetadataView};

use overview::Gallery;
pub use overview::{Overview, Reveal, Section, Tile, TrashMark};

#[derive(Debug, Clone, Copy)]
enum Step {
    Previous,
    Next,
}

/// A key as the core understands it. The platform's primary modifier (`Ctrl` on
/// Linux, `Cmd` on macOS) arrives already mapped to [`KeyPress::command`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    F,
    F1,
    Q,
    Escape,
    Left,
    Right,
    Plus,
    Minus,
    Num0,
    Num1,
    N,
    Tab,
    Up,
    Down,
    Enter,
    Backspace,
    Period,
    R,
    B,
    S,
    O,
    L,
    X,
    C,
    Space,
    M,
    G,
    P,
    Z,
    I,
    Question,
    U,
    T,
    A,
    J,
    D,
    E,
    V,
    Y,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyPress {
    pub key: Key,
    pub command: bool,
    pub shift: bool,
    pub alt: bool,
}

impl KeyPress {
    pub fn plain(key: Key) -> Self {
        Self {
            key,
            command: false,
            shift: false,
            alt: false,
        }
    }

    pub fn command(key: Key) -> Self {
        Self {
            command: true,
            ..Self::plain(key)
        }
    }
}

/// A size or an offset in screen points.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Points {
    pub x: f32,
    pub y: f32,
}

/// The angry cat `Esc` sends off when it has nothing left to close.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cat {
    /// How far it has flown from the centre of the image.
    pub offset: Points,
}

/// How long the angry cat is seen.
pub const CAT_TIME: Duration = Duration::from_secs(1);

/// The slowest and the fastest an angry cat flies, in points per second.
pub const CAT_SPEED: std::ops::RangeInclusive<f32> = 150.0..=800.0;

/// Where the random choices start without [`Event::Seed`].
const DEFAULT_SEED: u64 = 0x9E37_79B9_7F4A_7C15;

/// An angry cat on its way.
#[derive(Debug, Clone, Copy)]
struct CatFlight {
    /// Points per second.
    velocity: Points,
    /// The first tick after `Esc`; absent before it.
    start: Option<Instant>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Key(KeyPress),
    /// A decode asked for with [`Command::Decode`] finished.
    Decoded {
        path: PathBuf,
        result: Result<DecodedImage, String>,
    },
    /// The first frame showing an image (or its error) reached the screen.
    FirstFrameShown,
    /// A listing asked for with [`Command::ListFolder`] finished, or the folder
    /// watched with [`Command::WatchFolder`] changed; the files are in natural
    /// order.
    FolderListed {
        dir: PathBuf,
        result: Result<Vec<PathBuf>, String>,
    },
    /// A thumb of the band was clicked.
    Show(PathBuf),
    /// A folder of the dir column was clicked: it becomes the current one.
    FolderClicked(PathBuf),
    /// A folder of the dir column was double-clicked: it becomes the current
    /// one and is gone into, like `Right`.
    FolderDoubleClicked(PathBuf),
    /// The `..` row of the dir column was clicked: up to the parent.
    FolderUp,
    /// An arrow at the edge of the image was clicked: the next or previous
    /// file, like `Right` or `Left` in the image view.
    Navigate {
        forward: bool,
    },
    /// The system asked to open the file, as Finder's "Open With" does on
    /// macOS.
    Opened(PathBuf),
    /// The size of the area the image is shown in.
    Viewport(Points),
    /// The mouse wheel turned by `delta` points, positive away from the user,
    /// with the pointer at `pointer` from the viewport's centre.
    Wheel {
        delta: f32,
        pointer: Points,
    },
    /// The image was dragged by this many points.
    Pan(Points),
    /// A listing asked for with [`Command::ListDirs`] finished; the folders are
    /// in natural order.
    DirsListed {
        dir: PathBuf,
        result: Result<Vec<PathBuf>, String>,
    },
    /// The settings asked for with [`Command::LoadSettings`], or why the file
    /// cannot be used.
    SettingsLoaded(Result<Settings, String>),
    /// The settings screen changed a value.
    SettingsChanged(Settings),
    /// A [`Command::SaveSettings`] finished.
    SettingsSaved(Result<(), String>),
    /// A [`Command::OpenExternally`] failed to start the program, or the
    /// program reported failure; the message says which and why.
    OpenFailed(String),
    /// A [`Command::WriteRotation`] finished.
    RotationWritten {
        path: PathBuf,
        result: Result<(), String>,
    },
    /// A [`Command::Trash`] finished.
    Trashed {
        path: PathBuf,
        result: Result<(), String>,
    },
    /// The [`Command::ListBin`] found these, or why it could not.
    BinListed(Result<Vec<BinItem>, String>),
    /// A [`Command::RestoreFromBin`] of the file in the trash finished.
    BinRestored {
        file: PathBuf,
        result: Result<(), String>,
    },
    /// A [`Command::Restore`] finished.
    Restored {
        paths: Vec<PathBuf>,
        result: Result<(), String>,
    },
    /// A [`Command::Copy`] finished.
    Copied(Result<(), String>),
    /// The [`Command::ReadDefaults`] found these.
    DefaultsRead(Defaults),
    /// A default app was chosen on the settings screen: pixpixpix, or the
    /// app that was the default before it, for the types named.
    SetDefaults {
        names: Vec<String>,
        ours: bool,
    },
    /// A [`Command::SetDefaults`] finished.
    DefaultsSet(Result<(), String>),
    /// The question before trashing a folder's files was answered.
    TrashSection(bool),
    /// The About page's link on the settings screen was clicked.
    OpenAbout,
    /// The About page's back button was clicked.
    CloseAbout,
    /// The [`Command::ProbeLibraries`] found these.
    LibrariesProbed(Vec<LibraryStatus>),
    /// A copy button asked for this text on the clipboard.
    CopyText(String),
    /// The copy button of an error was clicked: the error about the file at
    /// `path`, if it is about one.
    CopyError {
        message: String,
        path: Option<PathBuf>,
    },
    /// The file of a successful [`Event::Decoded`], sent right after it, is
    /// an animation; that event showed its first frame.
    Animated(PathBuf),
    /// A [`Command::DecodeFrames`] finished.
    FramesDecoded {
        path: PathBuf,
        result: Result<Vec<Frame>, String>,
    },
    /// The time has come for the frame [`View::next_frame_in`] announced, or
    /// a frame is drawn while [`View::cat`] flies.
    Tick(Instant),
    /// What the random choices start from, sent once at the start; without
    /// it they start from a fixed number.
    Seed(u64),
    /// The file of a successful [`Event::Decoded`], sent right after it,
    /// holds `count` images, more than one; that event showed the first.
    Images {
        path: PathBuf,
        count: usize,
    },
    /// A [`Command::DecodeInner`] finished.
    InnerDecoded {
        path: PathBuf,
        index: usize,
        result: Result<DecodedImage, String>,
    },
    /// The shown image was clicked.
    Clicked,
    /// The video [`Command::PlayVideo`] plays drew a frame, at `position`
    /// from its start.
    VideoFrame {
        path: PathBuf,
        image: DecodedImage,
        position: Duration,
    },
    /// The video [`Command::PlayVideo`] plays reached its end.
    VideoEnded(PathBuf),
    /// The video [`Command::PlayVideo`] was asked to play cannot be played;
    /// the message is mpv's.
    VideoFailed {
        path: PathBuf,
        message: String,
    },
    /// A step button of the video was clicked.
    StepVideo(VideoStep),
    /// "Jump to…" of the video was clicked.
    OpenJump,
    /// The time to jump to was typed.
    JumpEdited(String),
    /// `Return` in the field of the time to jump to.
    JumpEntered,
    /// The field of the time to jump to was left without `Return`.
    JumpClosed,
    /// The [`Command::SeekVideo`] running on the video at the path drew its
    /// frame, or failed.
    VideoSeeked(PathBuf),
    /// A jump past the end paused the video at the path on its last frame.
    VideoPaused(PathBuf),
    /// The video at the path is this long.
    VideoLength {
        path: PathBuf,
        length: Duration,
    },
    /// The video at the path took another track; the text names it.
    VideoNote {
        path: PathBuf,
        text: String,
    },
    /// The file a [`Command::FindMotion`] looked at is a Motion Photo; other
    /// files are not reported.
    MotionPhoto(PathBuf),
    /// The [`Command::ScanOverview`] numbered `scan` found a folder with
    /// media files; `files` are in natural order.
    OverviewSection {
        scan: u64,
        dir: PathBuf,
        files: Vec<PathBuf>,
    },
    /// The [`Command::ScanOverview`] with this number found every folder.
    OverviewScanned(u64),
    /// A [`Command::Paste`] finished: what became of each file.
    Pasted {
        dir: PathBuf,
        outcomes: Vec<(PathBuf, Outcome)>,
    },
    /// A [`Command::UndoPaste`] finished: each file and whether it went
    /// back.
    PasteUndone(Vec<(Landed, Result<(), String>)>),
    /// The answer to the [`PasteClash`] asked.
    PasteClash(ClashChoice),
    /// A [`Command::DecodeCollected`] finished.
    CollectedDecoded {
        path: PathBuf,
        result: Result<DecodedImage, String>,
    },
    /// The file with this index in the collection's pane was clicked.
    CollectedClicked(usize),
    /// These files of a [`Command::CheckCollected`] are gone from disk.
    CollectedGone(Vec<PathBuf>),
    /// Which of the archives directly in `dir` are protected by a password,
    /// told before the [`Event::DirsListed`] of `dir`.
    ArchivesProtected {
        dir: PathBuf,
        archives: Vec<PathBuf>,
    },
    /// The overview shows the heading of this section, an archive inside an
    /// archive that is not read yet.
    SectionShown(PathBuf),
    /// A [`Command::ScanSection`] finished: the folders with media files in
    /// the archive `dir`, as [`Event::OverviewSection`] tells them.
    SectionFilled {
        scan: u64,
        dir: PathBuf,
        found: Vec<(PathBuf, Vec<PathBuf>)>,
    },
    /// The overview shows these tiles of [`Overview::tiles`].
    OverviewVisible(Range<usize>),
    /// A [`Command::DecodeThumbnail`] for this size finished.
    ThumbnailDecoded {
        path: PathBuf,
        size: u32,
        result: Result<DecodedImage, String>,
    },
    /// The overview lays out this many tiles per row.
    OverviewColumns(usize),
    /// The overview scrolled to [`Overview::reveal`].
    OverviewRevealed,
    /// The tile of the overview with this index was clicked.
    OpenTile(usize),
    /// The wheel turned with `Ctrl` (`Cmd` on macOS) held over the overview,
    /// away from the user for `larger`.
    ThumbnailWheel {
        larger: bool,
    },
    /// The window's close button was pressed; the window stays open only if
    /// the core answers [`Command::KeepOpen`].
    CloseRequested,
    /// A drag on the image started at this point from the viewport's top
    /// left corner.
    DrawStart(Points),
    /// The drag on the image moved on to this point.
    DrawMove(Points),
    /// The drag on the image ended.
    DrawEnd,
    /// A control of the toolbar was clicked.
    Toolbar(ToolbarClick),
    /// A choice of the save dialog was clicked.
    SaveChoice(SaveChoice),
    /// The name "Save as new" writes was edited.
    SaveName(String),
    /// The text being placed was edited.
    TextEdited(String),
    /// Typing the text being placed is done.
    TextDone,
    /// A [`Command::SaveEdits`], [`Command::Export`] or
    /// [`Command::RemoveMetadata`] finished.
    EditsSaved {
        target: PathBuf,
        result: Result<(), String>,
    },
    /// A [`Command::ReadMetadata`] finished.
    MetadataRead {
        path: PathBuf,
        result: Result<Metadata, String>,
    },
    /// The capture date field of the metadata view was edited.
    DateEdited(String),
    /// `Return` was pressed in the capture date field.
    DateEntered,
    /// A [`Command::WriteDate`] finished.
    DateWritten {
        path: PathBuf,
        result: Result<(), String>,
    },
    /// "Remove location" or "Remove all EXIF" of the metadata view was
    /// clicked.
    RemoveMetadata(Strip),
}

/// A step through a video.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoStep {
    /// Back or forward by whole seconds.
    Seconds(i32),
    /// Back or forward by frames; one at a time in [`Command::SeekVideo`].
    Frames(i32),
    /// To this many seconds from the start.
    To(u32),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Decode(PathBuf),
    /// The result of an earlier [`Command::Decode`] is no longer needed; it
    /// reports nothing once cancelled.
    CancelDecode(PathBuf),
    /// List the media files of a folder, answered by [`Event::FolderListed`].
    ListFolder(PathBuf),
    /// Watch a folder, replacing the folder watched so far, and answer every
    /// change in it with a fresh [`Event::FolderListed`].
    WatchFolder(PathBuf),
    /// List the subfolders of a folder, answered by [`Event::DirsListed`].
    ListDirs(PathBuf),
    /// Read the settings file, answered by [`Event::SettingsLoaded`].
    LoadSettings,
    /// Put the launcher entry and the icon where the desktop finds them, for
    /// the menu and "Open with"; nothing is answered.
    RegisterLauncher,
    /// Write the settings file, answered by [`Event::SettingsSaved`].
    SaveSettings(Settings),
    /// Open the file in another program, `app` or else the system default,
    /// without waiting for it; only a failure is answered, by
    /// [`Event::OpenFailed`].
    OpenExternally {
        path: PathBuf,
        app: Option<String>,
        /// Without `app`: the app that was the default for the file's type
        /// before pixpixpix became it, which opens the file while pixpixpix
        /// is the default.
        earlier: Option<String>,
    },
    /// Turn the image in the file by `rotation` from how it is shown,
    /// answered by [`Event::RotationWritten`].
    WriteRotation {
        path: PathBuf,
        rotation: Rotation,
    },
    /// Move the file to the system trash, answered by [`Event::Trashed`].
    Trash(PathBuf),
    /// List every trash for the bin view, answered by [`Event::BinListed`].
    ListBin,
    /// Put this file of the bin view back where it came from, answered by
    /// [`Event::BinRestored`].
    RestoreFromBin(BinItem),
    /// Put the files back from the trash where they were, answered by
    /// [`Event::Restored`].
    Restore(Vec<PathBuf>),
    /// Put the file itself on the clipboard, for file managers; answered by
    /// [`Event::Copied`].
    CopyFile(PathBuf),
    /// Put the pixels, with `shapes` drawn into them and turned by
    /// `rotation`, on the clipboard, answered by [`Event::Copied`].
    Copy {
        image: DecodedImage,
        rotation: Rotation,
        shapes: Vec<Shape>,
    },
    /// Write `image` of the file `source` with `shapes` drawn into it and
    /// turned by `rotation` to `target`, in the format its extension names:
    /// over `source` itself, or as a new file that must not exist yet;
    /// answered by [`Event::EditsSaved`].
    SaveEdits {
        source: PathBuf,
        image: DecodedImage,
        rotation: Rotation,
        shapes: Vec<Shape>,
        target: PathBuf,
    },
    /// Write the area `area` of `image` of the file `source`, with `shapes`
    /// but no crop drawn into it and turned by `rotation`, scaled to the size
    /// and in the format of `export`, without metadata, as the new file
    /// `target`; answered by [`Event::EditsSaved`].
    Export {
        source: PathBuf,
        image: DecodedImage,
        rotation: Rotation,
        shapes: Vec<Shape>,
        area: Region,
        export: Export,
        target: PathBuf,
    },
    /// Put the pixels such an export would have on the clipboard, without
    /// the file; answered by [`Event::Copied`].
    CopyExport {
        image: DecodedImage,
        rotation: Rotation,
        shapes: Vec<Shape>,
        area: Region,
        export: Export,
    },
    /// Keep the window open: the close button asked to close it while the
    /// edits were unsaved.
    KeepOpen,
    /// Decode all frames of an animation, replacing the one decoded so far;
    /// answered by [`Event::FramesDecoded`].
    DecodeFrames(PathBuf),
    /// The running [`Command::DecodeFrames`] is no longer needed; it reports
    /// nothing once cancelled.
    CancelFrames,
    /// Decode image `index` of a multi-image file, counted from 0 for the one
    /// [`Command::Decode`] gives, replacing any such decode running; answered
    /// by [`Event::InnerDecoded`].
    DecodeInner {
        path: PathBuf,
        index: usize,
    },
    /// The running [`Command::DecodeInner`] is no longer needed; it reports
    /// nothing once cancelled.
    CancelInner,
    /// Play the video from the start, with sound unless `muted`, replacing
    /// any video playing; answered by [`Event::VideoFrame`] for each frame,
    /// then [`Event::VideoEnded`] or [`Event::VideoFailed`].
    PlayVideo {
        path: PathBuf,
        muted: bool,
        /// Start paused on the first frame instead.
        paused: bool,
    },
    /// Seek the video of [`Command::PlayVideo`] by the step, a frame step
    /// pausing it; answered by [`Event::VideoSeeked`] once the frame there is
    /// drawn. Never sent while one runs.
    SeekVideo(VideoStep),
    /// Pause the playing video, keeping its frame.
    PauseVideo,
    /// Play the paused video on.
    ResumeVideo,
    /// Mute the playing video, or turn its sound back on.
    MuteVideo(bool),
    /// Play the next track of the kind, answered by [`Event::VideoNote`].
    NextTrack(Kind),
    /// The video player is no longer needed; it reports nothing more.
    StopVideo,
    /// Find out whether the JPEG is a Motion Photo, answered by
    /// [`Event::MotionPhoto`] if it is.
    FindMotion(PathBuf),
    /// Scan `root` and the folders below it depth-first in natural order, a
    /// folder's own media files before its subfolders, dot entries only with
    /// `dots`, symlinked folders not followed, replacing any scan so far;
    /// answered by an [`Event::OverviewSection`] for each folder with media
    /// files as it is found, then [`Event::OverviewScanned`].
    ScanOverview {
        scan: u64,
        root: PathBuf,
        dots: bool,
    },
    /// Copy or move each of `items` into the folder `dir`, off the UI
    /// thread, a taken name handled as `clash` says; answered by one
    /// [`Event::Pasted`].
    Paste {
        items: Vec<(PathBuf, Fate)>,
        dir: PathBuf,
        clash: Clash,
    },
    /// Take these pasted files back, off the UI thread: moved ones return,
    /// copies go to the trash, replaced files come back; answered by an
    /// [`Event::PasteUndone`].
    UndoPaste(Vec<Landed>),
    /// Make the thumbnail of a collected file for the pane; answered by an
    /// [`Event::CollectedDecoded`].
    DecodeCollected(PathBuf),
    /// Look which of these collected files are gone from disk; answered by
    /// an [`Event::CollectedGone`] if any is.
    CheckCollected(Vec<PathBuf>),
    /// Scan the archive inside an archive `dir` like [`Command::ScanOverview`]
    /// scans its root, for the scan numbered `scan`; answered by one
    /// [`Event::SectionFilled`].
    ScanSection {
        scan: u64,
        dir: PathBuf,
        dots: bool,
    },
    /// The running scan is no longer needed; it reports nothing more.
    CancelScan,
    /// Decode the file shrunk to a thumbnail of at most `size` pixels a
    /// side, answered by [`Event::ThumbnailDecoded`].
    DecodeThumbnail {
        path: PathBuf,
        size: u32,
    },
    /// The result of an earlier [`Command::DecodeThumbnail`] is no longer
    /// needed; it reports nothing once cancelled.
    CancelThumbnail(PathBuf),
    /// Read the metadata of the file, answered by [`Event::MetadataRead`].
    ReadMetadata(PathBuf),
    /// Set the capture date of the file to `date`, as EXIF stores it, in
    /// place; answered by [`Event::DateWritten`].
    WriteDate {
        path: PathBuf,
        date: String,
    },
    /// Write the file `source` without what `strip` removes to `target`:
    /// over `source` itself, or as a new file that must not exist yet;
    /// answered by [`Event::EditsSaved`].
    RemoveMetadata {
        source: PathBuf,
        strip: Strip,
        target: PathBuf,
    },
    /// Put only these pixels on the clipboard, without the file; answered
    /// by [`Event::Copied`].
    CopyPixels(DecodedImage),
    /// Read the default apps of the file types, the names of the apps
    /// `known` too; answered by [`Event::DefaultsRead`].
    ReadDefaults {
        known: Vec<String>,
    },
    /// Make `app` the default for the file types named; answered by
    /// [`Event::DefaultsSet`].
    SetDefaults {
        names: Vec<String>,
        app: String,
    },
    /// Look for the optional libraries without loading them into the app,
    /// answered by [`Event::LibrariesProbed`].
    ProbeLibraries,
    /// Put the text on the clipboard; answered by [`Event::Copied`].
    CopyText(String),
    /// Put a report of the error `message` about the file at `path` on the
    /// clipboard, as text; answered by [`Event::Copied`].
    CopyReport {
        message: String,
        path: Option<PathBuf>,
    },
    SetFullscreen(bool),
    /// Keep the screen awake from now on, or let it sleep again.
    StayAwake(bool),
    Quit,
}

/// What the main area shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Screen {
    /// Waiting for the decode of `path`.
    Loading {
        path: PathBuf,
    },
    /// Waiting for the listing of the folder just entered.
    Listing {
        dir: PathBuf,
    },
    Image {
        path: PathBuf,
        image: DecodedImage,
    },
    /// `path` is absent when there was nothing to open at all.
    Error {
        path: Option<PathBuf>,
        message: String,
    },
}

/// One entry of the key line: the keys and what they do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyHint {
    pub keys: &'static str,
    pub action: &'static str,
}

impl KeyHint {
    /// The keys of [`KeyHint::keys`] one by one, by where they stand in it,
    /// as the presses a click on them makes: `Shift+Left/Right` is
    /// `Shift`+`Left` and `Shift`+`Right`, `./Shift+.` is `.` and
    /// `Shift`+`.`. A name no key has, such as `Arrows`, presses nothing.
    pub fn presses(&self) -> Vec<(Range<usize>, Option<KeyPress>)> {
        let mut presses = Vec::new();
        let mut start: usize = 0;
        // Modifiers carry on to the following keys that name none.
        let mut held: Option<KeyPress> = None;
        // A `/` is never a key itself, only what stands between keys.
        for part in self.keys.split('/') {
            let end = start.saturating_add(part.len());
            let mut names: Vec<&str> = part.split('+').collect();
            // `+` itself splits into two empty names.
            if part.ends_with('+') {
                names.truncate(names.len().saturating_sub(2));
                names.push("+");
            }
            let key = names.last().and_then(|name| key_named(name));
            let mut press = key.map(KeyPress::plain);
            if let Some(press) = press.as_mut() {
                let modifiers = names
                    .get(..names.len().saturating_sub(1))
                    .unwrap_or_default();
                if modifiers.is_empty() {
                    if let Some(held) = held {
                        press.command = held.command;
                        press.shift = held.shift;
                        press.alt = held.alt;
                    }
                } else {
                    for modifier in modifiers {
                        match *modifier {
                            "Shift" => press.shift = true,
                            "Alt" => press.alt = true,
                            _ => press.command = true,
                        }
                    }
                    held = Some(*press);
                }
            }
            presses.push((start..end, press));
            start = end.saturating_add(1);
        }
        presses
    }
}

/// The key a hint names.
fn key_named(name: &str) -> Option<Key> {
    Some(match name {
        "F" => Key::F,
        "F1" => Key::F1,
        "Q" => Key::Q,
        "Esc" => Key::Escape,
        "Left" => Key::Left,
        "Right" => Key::Right,
        "+" => Key::Plus,
        "-" => Key::Minus,
        "0" => Key::Num0,
        "1" => Key::Num1,
        "N" => Key::N,
        "Tab" => Key::Tab,
        "Up" => Key::Up,
        "Down" => Key::Down,
        "Enter" => Key::Enter,
        "Backspace" => Key::Backspace,
        "." => Key::Period,
        "R" => Key::R,
        "B" => Key::B,
        "S" => Key::S,
        "O" => Key::O,
        "L" => Key::L,
        "X" => Key::X,
        "C" => Key::C,
        "Space" => Key::Space,
        "M" => Key::M,
        "G" => Key::G,
        "P" => Key::P,
        "Z" => Key::Z,
        "I" => Key::I,
        "?" => Key::Question,
        "U" => Key::U,
        "T" => Key::T,
        "A" => Key::A,
        "J" => Key::J,
        "D" => Key::D,
        "E" => Key::E,
        "V" => Key::V,
        "Y" => Key::Y,
        _ => return None,
    })
}

/// Something on that the key line tags: a one-shot action of the dir column,
/// or the overview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toggle {
    /// `.`: dot files and dot folders are shown.
    DotEntries,
    /// `g`: the overview is open.
    Overview,
    /// `t`: the bin view is open.
    Bin,
}

/// A toggle that is on, and whether it stays on when the folder is left:
/// turned on with `Shift`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tag {
    pub toggle: Toggle,
    pub kept: bool,
}

/// Why the last key did nothing, or what it did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    FirstImage,
    LastImage,
    /// The last `c` put the image on the clipboard.
    Copied,
    /// A file of the bin view is back where it came from.
    Restored,
    /// The last key would have changed a file inside an archive.
    ReadOnly,
}

/// The bottom line: the keys of the focused area and an optional notice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyLine {
    pub keys: Vec<KeyHint>,
    pub notice: Option<Notice>,
}

const QUIT_KEYS: &str = if cfg!(target_os = "macos") {
    "Cmd+Q"
} else {
    "Ctrl+Q"
};

const IMAGE_VIEW_KEYS: &[KeyHint] = &[
    KeyHint {
        keys: "Left/Right",
        action: "previous/next",
    },
    KeyHint {
        keys: "+/-",
        action: "zoom",
    },
    KeyHint {
        keys: "0",
        action: "fit",
    },
    KeyHint {
        keys: "1",
        action: "100 %",
    },
    KeyHint {
        keys: "L/R",
        action: "rotate",
    },
    KeyHint {
        keys: "Enter",
        action: "write rotation",
    },
    KeyHint {
        keys: "C",
        action: "copy picture",
    },
    KeyHint {
        keys: "Shift+C/X",
        action: "collect to copy/move",
    },
    KeyHint {
        keys: "O",
        action: "open in another app",
    },
    KeyHint {
        keys: "I",
        action: "info",
    },
    KeyHint {
        keys: "D",
        action: "trash",
    },
    KeyHint {
        keys: "P",
        action: "tools",
    },
    KeyHint {
        keys: "G",
        action: "overview",
    },
    KeyHint {
        keys: "N",
        action: "folders",
    },
    KeyHint {
        keys: "B",
        action: "preloaded files",
    },
    KeyHint {
        keys: "Tab",
        action: "preloaded files",
    },
];

/// Image view keys while the toolbar is shown, listed after its key.
const TOOLBAR_KEYS: [KeyHint; 2] = if cfg!(target_os = "macos") {
    [
        KeyHint {
            keys: "Cmd+Z",
            action: "undo",
        },
        KeyHint {
            keys: "Cmd+Shift+Z",
            action: "redo",
        },
    ]
} else {
    [
        KeyHint {
            keys: "Ctrl+Z",
            action: "undo",
        },
        KeyHint {
            keys: "Ctrl+Shift+Z",
            action: "redo",
        },
    ]
};

/// The keys of the bin view.
const BIN_KEYS: &[KeyHint] = &[
    KeyHint {
        keys: "Arrows",
        action: "select",
    },
    KeyHint {
        keys: "Enter",
        action: "show large",
    },
    KeyHint {
        keys: "U",
        action: "restore",
    },
    KeyHint {
        keys: "T/Esc",
        action: "close",
    },
];

/// The keys while the bin view shows a file large.
const BIN_PREVIEW_KEYS: &[KeyHint] = &[
    KeyHint {
        keys: "Enter/Esc",
        action: "back",
    },
    KeyHint {
        keys: "U",
        action: "restore",
    },
    KeyHint {
        keys: "T",
        action: "close",
    },
];

/// The keys while `Shift`+`d` asks.
const TRASH_SECTION_KEYS: &[KeyHint] = &[
    KeyHint {
        keys: "Enter",
        action: "trash them",
    },
    KeyHint {
        keys: "Esc",
        action: "keep them",
    },
];

impl Core {
    /// The key line's entry for `u`, while it has something to take back.
    fn undo_key(&self) -> Option<KeyHint> {
        if self.undoes_paste() {
            Some(collection::UNDO_PASTE_KEY)
        } else {
            (!self.trashed.is_empty()).then_some(UNDO_TRASH_KEY)
        }
    }
}

/// While something trashed can be put back.
const UNDO_TRASH_KEY: KeyHint = KeyHint {
    keys: "U",
    action: "undo trash",
};

/// While the picture is larger than the window.
const MOVE_KEY: KeyHint = KeyHint {
    keys: "Shift+Left/Right/Up/Down",
    action: "move",
};

/// Last in every key line whose keys `?` reaches.
const HIDE_HINTS_KEY: KeyHint = KeyHint {
    keys: "?",
    action: "hide hints",
};

/// What `Enter` does in the image view while edits are unsaved.
const SAVE_KEY: KeyHint = KeyHint {
    keys: "Enter",
    action: "save",
};

/// The keys while the save dialog is open.
const SAVE_DIALOG_KEYS: &[KeyHint] = &[
    KeyHint {
        keys: "Enter",
        action: "save as new",
    },
    KeyHint {
        keys: "Esc",
        action: "back to editing",
    },
];

/// Image view keys of a multi-image file, listed after the first.
const INNER_KEYS: KeyHint = KeyHint {
    keys: "Up/Down",
    action: "images in the file",
};

/// Image view keys of a Live Photo or Motion Photo whose video is not
/// started, listed after the first.
const MOTION_KEYS: KeyHint = KeyHint {
    keys: "Space",
    action: "play motion",
};

/// Image view keys of a video, listed after the first; they say what a press
/// does now.
fn video_keys(video: &Video) -> [KeyHint; 8] {
    [
        KeyHint {
            keys: "Space",
            action: if video.playing { "pause" } else { "play" },
        },
        KeyHint {
            keys: "M",
            action: if video.muted { "unmute" } else { "mute" },
        },
        KeyHint {
            keys: "Shift+Left/Right",
            action: "10 s",
        },
        KeyHint {
            keys: if cfg!(target_os = "macos") {
                "Cmd+Left/Right"
            } else {
                "Ctrl+Left/Right"
            },
            action: "30 s",
        },
        KeyHint {
            keys: "Alt+Left/Right",
            action: "frame",
        },
        KeyHint {
            keys: "Shift+G",
            action: "jump to time",
        },
        KeyHint {
            keys: "A",
            action: "audio track",
        },
        KeyHint {
            keys: "J",
            action: "subtitles",
        },
    ]
}

const DIR_COLUMN_KEYS: &[KeyHint] = &[
    KeyHint {
        keys: "Up/Down",
        action: "go to folder",
    },
    KeyHint {
        keys: "Left/Backspace",
        action: "parent",
    },
    KeyHint {
        keys: "Esc",
        action: "hide",
    },
    KeyHint {
        keys: "Right",
        action: "first subfolder",
    },
    KeyHint {
        keys: "Enter",
        action: "image view",
    },
    KeyHint {
        keys: ".",
        action: "dot entries",
    },
    KeyHint {
        keys: "Shift+.",
        action: "keep dot entries",
    },
    KeyHint {
        keys: "G",
        action: "overview",
    },
    KeyHint {
        keys: "I",
        action: "info",
    },
    KeyHint {
        keys: "P",
        action: "tools",
    },
    KeyHint {
        keys: "N",
        action: "hide folders",
    },
    KeyHint {
        keys: "B",
        action: "preloaded files",
    },
    KeyHint {
        keys: "Tab",
        action: "image view",
    },
];

const BAND_KEYS: &[KeyHint] = &[
    KeyHint {
        keys: "Left/Right",
        action: "select",
    },
    KeyHint {
        keys: "Enter",
        action: "show",
    },
    KeyHint {
        keys: "Esc",
        action: "hide",
    },
    KeyHint {
        keys: "I",
        action: "info",
    },
    KeyHint {
        keys: "P",
        action: "tools",
    },
    KeyHint {
        keys: "N",
        action: "folders",
    },
    KeyHint {
        keys: "B",
        action: "hide preloaded files",
    },
];

/// What `Esc` and `?` do in movie mode and the slideshow, listed last.
const SHOW_KEYS: [KeyHint; 2] = [
    KeyHint {
        keys: "?",
        action: "hide keys",
    },
    KeyHint {
        keys: "Esc",
        action: "leave",
    },
];

/// The keys of movie mode; they say what a press does now.
fn film_keys(playing: bool, muted: bool, series: bool) -> Vec<KeyHint> {
    let mut keys = vec![
        KeyHint {
            keys: "Space",
            action: if playing { "pause" } else { "play" },
        },
        KeyHint {
            keys: "M",
            action: if muted { "unmute" } else { "mute" },
        },
        KeyHint {
            keys: "Left/Right",
            action: "10 s",
        },
        KeyHint {
            keys: if cfg!(target_os = "macos") {
                "Cmd+Left/Right"
            } else {
                "Ctrl+Left/Right"
            },
            action: "30 s",
        },
        KeyHint {
            keys: "Alt+Left/Right",
            action: "frame",
        },
        KeyHint {
            keys: "Shift+G",
            action: "jump to time",
        },
        KeyHint {
            keys: "A",
            action: "audio track",
        },
        KeyHint {
            keys: "J",
            action: "subtitles",
        },
        KeyHint {
            keys: "E",
            action: if series {
                "stop after this film"
            } else {
                "next episode"
            },
        },
    ];
    keys.extend(SHOW_KEYS);
    keys
}

/// The keys of the slideshow; they say what a press does now.
fn slides_keys(paused: bool) -> Vec<KeyHint> {
    let mut keys = vec![
        KeyHint {
            keys: "Space",
            action: if paused { "go on" } else { "pause" },
        },
        KeyHint {
            keys: "Left/Right",
            action: "previous/next",
        },
    ];
    keys.extend(SHOW_KEYS);
    keys
}

/// Band keys while the dir column is open.
const BAND_TAB_TO_COLUMN: KeyHint = KeyHint {
    keys: "Tab",
    action: "folders",
};

/// Band keys while the dir column is closed.
const BAND_TAB_TO_IMAGE: KeyHint = KeyHint {
    keys: "Tab",
    action: "image view",
};

/// Keys of every focus area, listed last.
const GLOBAL_KEYS: &[KeyHint] = &[
    KeyHint {
        keys: "S",
        action: "settings",
    },
    KeyHint {
        keys: "F1",
        action: "about",
    },
    KeyHint {
        keys: "F",
        action: "fullscreen",
    },
    KeyHint {
        keys: QUIT_KEYS,
        action: "quit",
    },
];

/// The keys of the overview's gallery.
const GALLERY_KEYS: &[KeyHint] = &[
    KeyHint {
        keys: "Arrows",
        action: "select",
    },
    KeyHint {
        keys: "Enter",
        action: "show",
    },
    KeyHint {
        keys: "+/-",
        action: "thumbnail size",
    },
    KeyHint {
        keys: "C",
        action: "copy picture",
    },
    KeyHint {
        keys: "Shift+C/X",
        action: "collect to copy/move",
    },
    KeyHint {
        keys: "L/R",
        action: "turn",
    },
    KeyHint {
        keys: "O",
        action: "open in another app",
    },
    KeyHint {
        keys: "D",
        action: "trash",
    },
    KeyHint {
        keys: "I",
        action: "info",
    },
    KeyHint {
        keys: "N",
        action: "folders",
    },
    KeyHint {
        keys: "G",
        action: "close overview",
    },
    KeyHint {
        keys: "Esc",
        action: "image view",
    },
];

/// The keys of the dir column while the overview is open.
const CONTENTS_KEYS: &[KeyHint] = &[
    KeyHint {
        keys: "Up/Down",
        action: "go to folder",
    },
    KeyHint {
        keys: "Left/Backspace",
        action: "parent",
    },
    KeyHint {
        keys: "Esc",
        action: "hide",
    },
    KeyHint {
        keys: "Right",
        action: "first subfolder",
    },
    KeyHint {
        keys: "Enter",
        action: "gallery",
    },
    KeyHint {
        keys: "I",
        action: "info",
    },
    KeyHint {
        keys: "N",
        action: "hide folders",
    },
    KeyHint {
        keys: "G",
        action: "close overview",
    },
    KeyHint {
        keys: "Tab",
        action: "gallery",
    },
];

/// Gallery keys while the dir column is open.
const GALLERY_TAB: KeyHint = KeyHint {
    keys: "Tab",
    action: "folders",
};

/// The keys the key line lists while the overview is open.
fn overview_keys(focus: Focus, column_open: bool) -> Vec<KeyHint> {
    let mut keys = match focus {
        Focus::Dirs => CONTENTS_KEYS.to_vec(),
        Focus::Image | Focus::Band => GALLERY_KEYS.to_vec(),
    };
    if focus != Focus::Dirs && column_open {
        keys.push(GALLERY_TAB);
    }
    keys.extend_from_slice(GLOBAL_KEYS);
    keys
}

/// The keys while the settings screen is open.
const SETTINGS_KEYS: &[KeyHint] = &[
    KeyHint {
        keys: "S/Esc",
        action: "close",
    },
    KeyHint {
        keys: "F1",
        action: "about",
    },
    KeyHint {
        keys: QUIT_KEYS,
        action: "quit",
    },
];

/// The keys of the About page opened by `F1` from outside the settings.
const ABOUT_ALONE_KEYS: &[KeyHint] = &[
    KeyHint {
        keys: "Esc/F1",
        action: "close",
    },
    KeyHint {
        keys: QUIT_KEYS,
        action: "quit",
    },
];

/// The keys of the About page over the settings screen.
const ABOUT_KEYS: &[KeyHint] = &[
    KeyHint {
        keys: "Esc",
        action: "back",
    },
    KeyHint {
        keys: "S",
        action: "close",
    },
    KeyHint {
        keys: QUIT_KEYS,
        action: "quit",
    },
];

/// The default apps of the file types pixpixpix opens.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Defaults {
    pub rows: Vec<DefaultRow>,
    /// What to call the apps, by id.
    pub names: BTreeMap<String, String>,
    /// pixpixpix's own id.
    pub ours: String,
    /// The defaults can be read but not changed, as in the Flatpak.
    pub read_only: bool,
    /// Why the last change failed.
    pub error: Option<String>,
}

/// The default app of one file type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultRow {
    /// The type, as the settings call it.
    pub name: String,
    pub video: bool,
    /// The id of the default app, if there is one.
    pub current: Option<String>,
    /// pixpixpix is the default.
    pub ours: bool,
}

/// A file of the bin view shown large.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinPreview {
    pub path: PathBuf,
    /// Absent until decoded.
    pub image: Option<Result<DecodedImage, String>>,
}

/// A file in a trash, as the bin view lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinItem {
    /// What the trash knows it by.
    pub id: std::ffi::OsString,
    /// The file in the trash.
    pub file: PathBuf,
    /// Where it came from, when the trash says.
    pub original: Option<PathBuf>,
    /// When it was trashed, in seconds since the Unix epoch.
    pub deleted: i64,
}

/// The question before `Shift`+`d` trashes every file of a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashSection {
    pub dir: PathBuf,
    /// How many files go, Live Photo videos not counted.
    pub count: usize,
}

/// The About page.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct About {
    /// The optional libraries; absent while they are looked for.
    pub libraries: Option<Vec<LibraryStatus>>,
}

/// Whether an optional library is there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryStatus {
    pub name: String,
    /// What it is needed for.
    pub needed_for: String,
    /// Where it was found; absent when it is missing.
    pub found: Option<String>,
    /// How to install it.
    pub hint: String,
}

/// The area keys go to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Dirs,
    Image,
    Band,
}

/// The keys the key line lists for `focus`.
fn focus_keys(focus: Focus, column_open: bool) -> Vec<KeyHint> {
    let mut keys = match focus {
        Focus::Dirs => DIR_COLUMN_KEYS.to_vec(),
        Focus::Image => IMAGE_VIEW_KEYS.to_vec(),
        Focus::Band => BAND_KEYS.to_vec(),
    };
    if focus == Focus::Band {
        keys.push(if column_open {
            BAND_TAB_TO_COLUMN
        } else {
            BAND_TAB_TO_IMAGE
        });
    }
    keys.extend_from_slice(GLOBAL_KEYS);
    keys
}

/// The column on the left listing the subfolders of the current folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirColumn {
    /// The folder whose subfolders are listed: the parent of the current
    /// folder, or the current folder itself at the root.
    pub dir: PathBuf,
    /// The current folder and its siblings in natural order; empty until
    /// listed.
    pub dirs: Vec<PathBuf>,
    /// The index of the current folder, highlighted.
    pub highlight: Option<usize>,
    /// Why the folders could not be listed.
    pub error: Option<String>,
}

/// One file of the band.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thumb {
    pub path: PathBuf,
    /// Absent when the file failed to decode or is still loading.
    pub image: Option<DecodedImage>,
    /// The file is not decoded yet; a placeholder stands in for it.
    pub loading: bool,
    pub current: bool,
    /// The file is an animation.
    pub animated: bool,
    /// How many images the file holds; more than one for a multi-image file.
    pub images: usize,
    /// The file is a video, shown by its first frame.
    pub video: bool,
    /// The file is a photo with a video of the moment.
    pub motion: Option<MotionKind>,
    /// Between its place and the trash, if it is: shown with a bin, and no
    /// file to go to.
    pub trash: Option<TrashMark>,
}

/// The kind of a photo with a video of the moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionKind {
    /// An Apple Live Photo: the photo and a MOV of the same name.
    LivePhoto,
    /// A Google or Samsung Motion Photo: a JPEG with the video inside.
    MotionPhoto,
}

/// The video shown in the main area.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Video {
    pub playing: bool,
    pub muted: bool,
    /// Why it cannot be played, as mpv says.
    pub error: Option<String>,
}

/// What a key did to the video, told in words: the track it took, or where
/// the film stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub text: String,
    /// Counts the notes, so one that says the same again is told anew.
    pub serial: u64,
    /// Over the picture it does not fade: the film is paused.
    pub stays: bool,
}

/// The field of the time to jump to in a video.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpView {
    /// What is typed; the position of the video at first.
    pub text: String,
    /// `Return` found no time in it.
    pub error: bool,
}

/// What the field of the time to jump to says of a text that is no time.
pub const JUMP_FORMAT_ERROR: &str = "Enter the time as 1:23:45, 23:45 or 45";

/// What shows alone on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShowKind {
    /// Movie mode: the video plays.
    Film,
    /// The slideshow: the photos of the folder, one after the other.
    Slides,
}

/// The photo the slideshow leaves, drawn over the one it goes to while the
/// two blend.
#[derive(Debug, Clone, PartialEq)]
pub struct Blend {
    pub path: PathBuf,
    pub image: DecodedImage,
    /// From 1, all of it, down to 0.
    pub opacity: f32,
}

/// The slideshow while it runs.
#[derive(Debug, Default)]
struct Slides {
    /// `Space` holds the photo shown.
    paused: bool,
    /// The first tick with the photo shown on screen; absent before it.
    since: Option<Instant>,
    /// The photo left, while it blends out.
    before: Option<Blend>,
    /// When the photo shown gives way, from the last tick.
    next_in: Duration,
}

/// The picture alone on the screen, fullscreen: nothing else is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShowView {
    pub kind: ShowKind,
    /// `?` shows the key line with the keys of the mode.
    pub keys: bool,
}

/// Which of the images of a multi-image file is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InnerImages {
    /// Counted from 0.
    pub index: usize,
    pub count: usize,
}

/// Zoom factor of one `+`/`-` press.
const KEY_ZOOM_STEP: f32 = 1.25;
/// Zoom per point of mouse wheel, as egui zooms with `Ctrl`+wheel.
const WHEEL_ZOOM_SPEED: f32 = 1.0 / 200.0;
const MIN_SCALE: f32 = 1.0 / 32.0;
const MAX_SCALE: f32 = 32.0;

/// How large the image is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Scale {
    /// As large as the viewport allows, but never above 100 %.
    Fit,
    /// Screen points per image pixel.
    Exact(f32),
}

/// Zoom level and position, kept when the image changes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zoom {
    pub scale: Scale,
    /// The image point shown in the middle of the viewport, as fractions of
    /// the image's width and height. An axis the viewport fully shows is
    /// centred instead.
    pub center_x: f32,
    pub center_y: f32,
}

/// Where an image is drawn, in points from the viewport's top left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl Zoom {
    const FIT: Self = Self {
        scale: Scale::Fit,
        center_x: 0.5,
        center_y: 0.5,
    };

    /// Screen points per image pixel for an image of `size` in `viewport`.
    fn factor(&self, size: Points, viewport: Points) -> f32 {
        match self.scale {
            Scale::Fit => fit_scale(size, viewport),
            Scale::Exact(scale) => scale,
        }
    }

    /// Where `image` is drawn turned by `rotation`.
    pub fn placement(
        &self,
        image: &DecodedImage,
        rotation: Rotation,
        viewport: Points,
    ) -> Placement {
        self.region_placement(Region::whole(image.width, image.height), rotation, viewport)
    }

    /// Where the part `region` of an image is drawn turned by `rotation`
    /// when only that part is shown.
    pub fn region_placement(
        &self,
        region: Region,
        rotation: Rotation,
        viewport: Points,
    ) -> Placement {
        let size = shown_size(region, rotation);
        let scale = self.factor(size, viewport);
        let width = size.x * scale;
        let height = size.y * scale;
        Placement {
            left: offset(width, viewport.x, self.center_x),
            top: offset(height, viewport.y, self.center_y),
            width,
            height,
        }
    }

    /// The centre actually shown: axes the viewport fully shows are centred.
    fn shown_center(&self, size: Points, viewport: Points) -> (f32, f32) {
        let scale = self.factor(size, viewport);
        let shown = |size: f32, view: f32, center: f32| {
            if size * scale <= view { 0.5 } else { center }
        };
        (
            shown(size.x, viewport.x, self.center_x),
            shown(size.y, viewport.y, self.center_y),
        )
    }
}

/// The size of `region` in pixels as shown turned by `rotation`.
fn shown_size(region: Region, rotation: Rotation) -> Points {
    let (width, height) = (region.width(), region.height());
    if rotation.sideways() {
        Points {
            x: height,
            y: width,
        }
    } else {
        Points {
            x: width,
            y: height,
        }
    }
}

/// The largest scale that fits an image of `size` into `viewport`, at most
/// 100 %.
fn fit_scale(size: Points, viewport: Points) -> f32 {
    if size.x <= 0.0 || size.y <= 0.0 {
        return 0.0;
    }
    (viewport.x / size.x).min(viewport.y / size.y).min(1.0)
}

/// Where an image side of `size` starts in a viewport side of `view`, with the
/// fraction `center` of it in the middle; centred when it fits.
fn offset(size: f32, view: f32, center: f32) -> f32 {
    if size <= view {
        (view - size) / 2.0
    } else {
        view / 2.0 - center * size
    }
}

/// Everything the UI needs to draw a frame.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub screen: Screen,
    /// The cached files in folder order, broken ones included.
    pub band: Vec<Thumb>,
    pub fullscreen: bool,
    pub key_line: KeyLine,
    /// The toggles that are on.
    pub tags: Vec<Tag>,
    pub zoom: Zoom,
    /// The size of the area the image is shown in; zero until the UI reports
    /// it.
    pub viewport: Points,
    /// The archives known to be protected by a password; the dir column
    /// shows them in a colour of their own.
    pub protected: BTreeSet<PathBuf>,
    /// Why the folder could not be read the last time it was listed.
    pub folder_error: Option<String>,
    pub focus: Focus,
    /// The index of the highlighted thumb while the band has the focus.
    pub band_highlight: Option<usize>,
    /// Absent while the column is closed.
    pub dir_column: Option<DirColumn>,
    /// The settings in effect.
    pub settings: Settings,
    /// Whether the settings screen is open; it gets every key then.
    pub settings_open: bool,
    /// The About page, opened from the settings screen.
    pub about: Option<About>,
    /// `Shift`+`d` in the overview asks before trashing a folder's files.
    pub trash_section: Option<TrashSection>,
    /// A file of the bin view shown large by `Enter`.
    pub bin_preview: Option<BinPreview>,
    /// The default apps of the file types, once read for the settings
    /// screen.
    pub defaults: Option<Defaults>,
    /// Why the settings file could not be read or written; the defaults are
    /// in effect after a failed read.
    pub settings_error: Option<String>,
    /// Why the last `o` could not open the current file elsewhere.
    pub open_error: Option<String>,
    /// The pending turn of the image shown, not yet written to its file.
    pub rotation: Rotation,
    /// Why the last rotation could not be written.
    pub rotation_error: Option<String>,
    /// Why the last file could not be moved to the trash.
    pub trash_error: Option<String>,
    /// Quitting waits for the files on their way to or from the trash.
    pub finishing_trash: bool,
    /// Why the last `c` could not put the image on the clipboard.
    pub copy_error: Option<String>,
    /// While the main area plays an animation: when its next frame is due,
    /// to be announced with [`Event::Tick`]. Zero before the first tick.
    pub next_frame_in: Option<Duration>,
    /// While the angry cat flies; every frame drawn meanwhile is announced
    /// with [`Event::Tick`].
    pub cat: Option<Cat>,
    /// While the main area shows a multi-image file: which of its images.
    pub inner: Option<InnerImages>,
    /// While the main area shows a video, or plays the video of a Live Photo
    /// or Motion Photo.
    pub video: Option<Video>,
    /// While the main area shows a Live Photo or Motion Photo.
    pub motion: Option<MotionKind>,
    /// While the overview is open; it replaces the main area and the band.
    pub overview: Option<Overview>,
    /// While the toolbar is shown: its choices.
    pub toolbar: Option<Toolbar>,
    /// The edits of the image shown, drawn over it.
    pub edits: Option<EditsView>,
    /// While the save dialog asks what becomes of the edits; it gets every
    /// key then.
    pub save_dialog: Option<SaveDialog>,
    /// The part of the image shown after a crop; zoom and position are of
    /// this part.
    pub crop: Option<Region>,
    /// While the export tool is chosen: how and what it exports.
    pub export: Option<ExportView>,
    /// While the metadata view is open: the metadata of the current file.
    pub metadata: Option<MetadataView>,
    /// What the last key did to the video or the collection, until the
    /// next key.
    pub note: Option<Note>,
    /// The files collected to be copied or moved together, in the order
    /// they were collected; a pane shows them while there are any.
    pub collection: Vec<Collected>,
    /// The file picked in the collection's pane while it has the focus.
    pub collection_selected: Option<usize>,
    /// The question about a pasted file whose name is taken.
    pub paste_clash: Option<PasteClash>,
    /// Why files of the last paste could not be copied or moved.
    pub paste_error: Option<String>,
    /// While movie mode shows the picture alone.
    pub show: Option<ShowView>,
    /// While the time to jump to in the video is asked for.
    pub jump: Option<JumpView>,
    /// While two photos of the slideshow blend: the one that goes.
    pub blend: Option<Blend>,
}

pub struct Core {
    view: View,
    /// What the main area shows for the current folder; the view shows a
    /// preview instead while there is one.
    screen: Screen,
    /// The band for the current folder; see [`Core::screen`].
    band: Vec<Thumb>,
    first_frame_shown: bool,
    /// The file the main area is about, if any.
    current: Option<PathBuf>,
    /// The folder listed and watched, once the first frame is shown.
    dir: Option<PathBuf>,
    /// The media files of the current file's folder, in natural order; empty
    /// until listed. Dot files only while [`Core::dots`] is set.
    files: Vec<PathBuf>,
    /// The last listing of the folder, dot files included; absent until listed.
    all_files: Option<Vec<PathBuf>>,
    /// The last listing of the dir column's folder, dot folders included;
    /// absent until listed.
    column_dirs: Option<Vec<PathBuf>>,
    /// The subfolders of the current folder, dot folders included, while the
    /// dir column is open; absent until listed.
    subdirs: Option<Vec<PathBuf>>,
    /// A double-click went into the current folder before its subfolders
    /// were listed: the first one is gone into once they are.
    go_in: bool,
    /// Whether dot files and dot folders are shown: the one-shot `.` action.
    dots: bool,
    /// `Shift`+`.`: dot entries stay shown when the folder is left.
    dots_kept: bool,
    /// Decode results of the files in the window around the current one.
    /// Failures are kept too, so a broken file is not decoded again and again.
    cache: BTreeMap<PathBuf, Result<DecodedImage, String>>,
    /// Decodes asked for and neither answered nor cancelled yet.
    decoding: BTreeSet<PathBuf>,
    /// The folder given on the command line when it had no file to show.
    start_dir: Option<PathBuf>,
    /// The highlighted file of the band while it has the focus; the current
    /// one when unset or no longer in the band.
    band_highlight: Option<PathBuf>,
    /// The pending turn of the current file; dropped when it changes.
    rotation: Rotation,
    /// The file whose rotation is being written, until it is decoded again.
    writing: Option<PathBuf>,
    /// Files sent to the trash and not reported back yet; listings leave them
    /// out, so a listing taken before the trash cannot bring them back.
    trashing: BTreeSet<PathBuf>,
    /// What `u` puts back, the last trashed last: the files of one trashing
    /// each, a Live Photo's MOV with its photo.
    trashed: Vec<Vec<PathBuf>>,
    /// The trashing `u` asked to put back while some of its files were not
    /// in the trash yet; it goes back once they all are.
    undo_waiting: Option<Vec<PathBuf>>,
    /// The file last picked in the collection's pane, picked again when the
    /// pane gets the focus back.
    collection_picked: usize,
    /// The paste of the collection under way.
    pasting: Option<collection::Pasting>,
    /// The pastes `u` can take back, the last one last; they live until
    /// pixpixpix quits.
    pastes: Vec<collection::Paste>,
    /// A paste is being taken back right now.
    unpasting: bool,
    /// Files `u` asked the trash to put back and that are not reported back
    /// yet.
    restoring: BTreeSet<PathBuf>,
    /// Files whose last decode found an animation.
    animated: BTreeSet<PathBuf>,
    /// The animation of the current file, once the first frame is shown.
    animation: Option<Animation>,
    /// The angry cat on its way.
    cat: Option<CatFlight>,
    /// The state of the random choices.
    seed: u64,
    /// How many images the files whose last decode found more than one hold.
    images: BTreeMap<PathBuf, usize>,
    /// The image shown of the current file while it holds more than one.
    inner: Option<Inner>,
    /// The current file while it is a video shown by a frame.
    video: Option<CurrentVideo>,
    /// Whether videos play without sound; kept from video to video.
    muted: bool,
    /// The Live Photos of the folder from its last listing, photo to MOV; the
    /// MOVs are left out of [`Core::files`].
    live: BTreeMap<PathBuf, PathBuf>,
    /// Cached JPEGs asked about being a Motion Photo.
    probed: BTreeSet<PathBuf>,
    /// The cached files found to be Motion Photos.
    motion_photos: BTreeSet<PathBuf>,
    /// The scan and thumbnails of the overview.
    gallery: Gallery,
    /// Whether the toolbar is shown.
    toolbar_open: bool,
    /// The toolbar's choices, kept while it is hidden.
    toolbar: Toolbar,
    /// The edits of the current file.
    edits: Option<Edits>,
    /// The export tool's choices and the area drawn with it.
    exporting: Exporting,
    /// The save dialog, while it is open.
    dialog: Option<Dialog>,
    /// The event the save dialog interrupted, handled once the edits are
    /// dealt with.
    parked: Option<Event>,
    /// The metadata view, while it is open.
    info: Option<Info>,
    /// How many notes were told.
    notes: u64,
    /// What shows alone on the screen, if anything.
    show: Option<ShowKind>,
    /// The slideshow, while it is what shows alone.
    slides: Slides,
    /// `?` showed the keys of what shows alone; hidden again on every start.
    show_keys: bool,
    /// `e` in movie mode: the next video of the folder starts when a film
    /// ends. Off at every start.
    series: bool,
    /// The next episode, from the end of the film before it until it plays.
    episode: Option<PathBuf>,
    /// The screen was asked to stay awake.
    awake: bool,
}

/// The video of the main area.
#[derive(Debug)]
struct CurrentVideo {
    /// The file shown.
    path: PathBuf,
    /// What plays: the file itself, or the MOV of a Live Photo.
    source: PathBuf,
    /// The file is a Live Photo or Motion Photo, a still until played.
    motion: bool,
    /// A player was asked for and has not ended or failed.
    started: bool,
    playing: bool,
    /// Why it could not be played.
    error: Option<String>,
    /// A [`Command::SeekVideo`] runs.
    seeking: bool,
    /// The step still to take once the running seek is done.
    pending: Option<VideoStep>,
    /// Where the frame shown is, from the start.
    position: Duration,
    /// How long the video is, once its player told.
    length: Option<Duration>,
}

impl CurrentVideo {
    /// The seek to run now: none while one runs; frames one at a time.
    fn next_seek(&mut self) -> Option<Command> {
        if self.seeking {
            return None;
        }
        let (now, left) = match self.pending.take()? {
            VideoStep::Seconds(0) | VideoStep::Frames(0) => return None,
            VideoStep::Seconds(s) => (VideoStep::Seconds(s), None),
            VideoStep::To(s) => (VideoStep::To(s), None),
            VideoStep::Frames(f) => {
                let one = f.signum();
                let rest = f.saturating_sub(one);
                (
                    VideoStep::Frames(one),
                    (rest != 0).then_some(VideoStep::Frames(rest)),
                )
            }
        };
        self.pending = left;
        self.seeking = true;
        Some(Command::SeekVideo(now))
    }
}

impl VideoStep {
    /// The same step the other way.
    fn back(self) -> Self {
        match self {
            Self::Seconds(s) => Self::Seconds(s.saturating_neg()),
            Self::Frames(f) => Self::Frames(f.saturating_neg()),
            Self::To(s) => Self::To(s),
        }
    }
}

/// The image shown of a multi-image file.
#[derive(Debug)]
struct Inner {
    path: PathBuf,
    count: usize,
    index: usize,
    /// Its decode is running; the image shown before stays meanwhile.
    decoding: bool,
}

/// Shorter frame delays than this are taken as [`SLOW_DELAY`], as browsers do.
const MIN_DELAY: Duration = Duration::from_millis(20);
const SLOW_DELAY: Duration = Duration::from_millis(100);

/// The animation of the current file.
#[derive(Debug)]
enum Animation {
    /// Waiting for its frames; the first one is shown meanwhile.
    Decoding(PathBuf),
    /// Looping since the first tick after the frames arrived.
    Playing {
        path: PathBuf,
        frames: Vec<Frame>,
        start: Option<Instant>,
        /// When the frame shown gives way, from the last tick.
        next_in: Duration,
    },
    /// Its frames could not be decoded; the first one stays.
    Still(PathBuf),
}

impl Animation {
    fn path(&self) -> &Path {
        match self {
            Self::Decoding(path) | Self::Playing { path, .. } | Self::Still(path) => path,
        }
    }
}

impl Core {
    /// Starts on `start`, the file chosen from the command line, or the folder
    /// without one and the reason. Returns the commands to run right away.
    pub fn start(start: Result<PathBuf, NoFile>) -> (Self, Vec<Command>) {
        let current = start.as_ref().ok().cloned();
        let decoding = current.iter().cloned().collect();
        let (screen, commands, start_dir) = match start {
            Ok(path) => (
                Screen::Loading { path: path.clone() },
                vec![Command::Decode(path)],
                None,
            ),
            Err(NoFile { dir, message }) => (
                Screen::Error {
                    path: None,
                    message,
                },
                Vec::new(),
                Some(dir),
            ),
        };
        let core = Self {
            view: View {
                screen: screen.clone(),
                band: Vec::new(),
                fullscreen: false,
                key_line: KeyLine {
                    keys: focus_keys(Focus::Image, false),
                    notice: None,
                },
                tags: Vec::new(),
                zoom: Zoom::FIT,
                viewport: Points::default(),
                folder_error: None,
                focus: Focus::Image,
                band_highlight: None,
                dir_column: None,
                protected: BTreeSet::new(),
                settings: Settings::default(),
                settings_open: false,
                about: None,
                trash_section: None,
                bin_preview: None,
                defaults: None,
                settings_error: None,
                open_error: None,
                rotation: Rotation::None,
                rotation_error: None,
                trash_error: None,
                finishing_trash: false,
                copy_error: None,
                next_frame_in: None,
                cat: None,
                inner: None,
                video: None,
                motion: None,
                overview: None,
                toolbar: None,
                edits: None,
                save_dialog: None,
                crop: None,
                export: None,
                metadata: None,
                note: None,
                collection: Vec::new(),
                collection_selected: None,
                paste_clash: None,
                paste_error: None,
                show: None,
                jump: None,
                blend: None,
            },
            screen,
            band: Vec::new(),
            first_frame_shown: false,
            current,
            dir: None,
            files: Vec::new(),
            all_files: None,
            column_dirs: None,
            subdirs: None,
            go_in: false,
            dots: false,
            dots_kept: false,
            cache: BTreeMap::new(),
            decoding,
            start_dir,
            band_highlight: None,
            rotation: Rotation::None,
            writing: None,
            trashing: BTreeSet::new(),
            trashed: Vec::new(),
            undo_waiting: None,
            collection_picked: 0,
            pasting: None,
            pastes: Vec::new(),
            unpasting: false,
            restoring: BTreeSet::new(),
            animated: BTreeSet::new(),
            animation: None,
            cat: None,
            seed: DEFAULT_SEED,
            images: BTreeMap::new(),
            inner: None,
            video: None,
            muted: false,
            live: BTreeMap::new(),
            probed: BTreeSet::new(),
            motion_photos: BTreeSet::new(),
            gallery: Gallery::default(),
            toolbar_open: false,
            toolbar: Toolbar::DEFAULT,
            edits: None,
            exporting: Exporting::new(),
            dialog: None,
            parked: None,
            info: None,
            notes: 0,
            show: None,
            slides: Slides::default(),
            show_keys: false,
            series: false,
            episode: None,
            awake: false,
        };
        (core, commands)
    }

    pub fn view(&self) -> &View {
        &self.view
    }

    pub fn first_frame_shown(&self) -> bool {
        self.first_frame_shown
    }

    pub fn handle(&mut self, event: Event) -> Vec<Command> {
        let before = self.current.clone();
        let mut commands = match self.guard(&event) {
            Some(commands) => commands,
            None => self.dispatch(event),
        };
        // Leaving a file drops its pending rotation; nothing is written.
        if self.current != before {
            self.rotation = Rotation::None;
            self.view.rotation_error = None;
        }
        self.sync_edits();
        commands.extend(self.sync_animation());
        commands.extend(self.sync_inner());
        commands.extend(self.sync_motion());
        commands.extend(self.sync_video());
        commands.extend(self.sync_episode());
        commands.extend(self.sync_show());
        commands.extend(self.sync_awake());
        commands.extend(self.sync_info());
        // The quit that waited for the trash: the last move is reported.
        if self.view.finishing_trash && !self.moving() {
            self.view.finishing_trash = false;
            commands.push(Command::Quit);
        }
        self.publish();
        commands
    }

    /// Whether files are on their way to or from the trash.
    fn moving(&self) -> bool {
        !self.trashing.is_empty()
            || self.undo_waiting.is_some()
            || !self.restoring.is_empty()
            || self.pasting()
    }

    /// `Ctrl`+`q` or the window's close button: quits, after the files on
    /// their way to or from the trash have arrived; asked again meanwhile,
    /// at once.
    fn quit(&mut self) -> Vec<Command> {
        if self.view.finishing_trash || !self.moving() {
            return vec![Command::Quit];
        }
        self.view.finishing_trash = true;
        // A click on the close button would close the window now.
        vec![Command::KeepOpen]
    }

    fn dispatch(&mut self, event: Event) -> Vec<Command> {
        match event {
            Event::Key(key) => self.key(key),
            Event::Decoded { path, result } => self.decoded(path, result),
            Event::FirstFrameShown => self.first_frame(),
            Event::FolderListed { dir, result } => self.folder_listed(&dir, result),
            Event::Show(path) => self.show(path),
            Event::FolderClicked(dir) => self.folder_clicked(dir, false),
            Event::FolderDoubleClicked(dir) => self.folder_clicked(dir, true),
            Event::FolderUp => self.column_action(|core| core.dir_key(Key::Left)),
            Event::Navigate { forward } if self.view.overview.is_none() => {
                self.step(if forward { Step::Next } else { Step::Previous })
            }
            Event::Navigate { .. } => Vec::new(),
            Event::Opened(path) => self.opened(path),
            Event::Viewport(size) => {
                self.view.viewport = size;
                Vec::new()
            }
            Event::Wheel { delta, pointer } => {
                self.zoom_by((delta * WHEEL_ZOOM_SPEED).exp(), pointer);
                Vec::new()
            }
            Event::Pan(delta) => {
                self.pan(delta);
                Vec::new()
            }
            Event::DirsListed { dir, result } => self.dirs_listed(&dir, result),
            Event::SettingsLoaded(Ok(settings)) => {
                let commands = self.apply_settings(settings);
                self.export_settings_loaded();
                commands
            }
            Event::SettingsLoaded(Err(message)) => {
                self.view.settings_error = Some(message);
                Vec::new()
            }
            Event::SettingsChanged(settings) => self.change_settings(settings),
            Event::SettingsSaved(result) => {
                self.view.settings_error = result.err();
                Vec::new()
            }
            Event::OpenFailed(message) => {
                self.view.open_error = Some(message);
                Vec::new()
            }
            Event::RotationWritten { path, result } => self.rotation_written(path, result),
            Event::Trashed { path, result } => {
                if result.is_ok() {
                    self.uncollect_trashed(&path);
                }
                self.trashed(&path, result)
            }
            Event::Pasted { dir, outcomes } => self.pasted(&dir, outcomes),
            Event::PasteClash(choice) => self.answer_clash(choice),
            Event::PasteUndone(results) => self.paste_undone(&results),
            Event::CollectedDecoded { path, result } => {
                self.collected_decoded(&path, result);
                Vec::new()
            }
            Event::CollectedClicked(index) => {
                self.collected_clicked(index);
                Vec::new()
            }
            Event::CollectedGone(gone) => {
                self.uncollect(&gone);
                Vec::new()
            }
            Event::Restored { paths, result } => self.restored(paths, result),
            Event::BinListed(result) => self.bin_listed(result),
            Event::BinRestored { file, result } => self.bin_restored(&file, result),
            Event::CopyError { message, path } => vec![Command::CopyReport { message, path }],
            Event::CopyText(text) => vec![Command::CopyText(text)],
            Event::OpenAbout => self.open_about(),
            Event::TrashSection(yes) => self.answer_trash_section(yes),
            Event::DefaultsRead(defaults) => {
                self.view.defaults = Some(defaults);
                Vec::new()
            }
            Event::SetDefaults { names, ours } => self.set_defaults(names, ours),
            Event::DefaultsSet(result) => {
                if let (Err(message), Some(defaults)) = (&result, self.view.defaults.as_mut()) {
                    defaults.error = Some(message.clone());
                }
                vec![self.read_defaults()]
            }
            Event::CloseAbout => {
                self.close_about();
                Vec::new()
            }
            Event::LibrariesProbed(libraries) => {
                if let Some(about) = self.view.about.as_mut() {
                    about.libraries = Some(libraries);
                }
                Vec::new()
            }
            Event::Copied(result) => {
                let commands = self.edits_copied(&result);
                match result {
                    Ok(()) => self.view.key_line.notice = Some(Notice::Copied),
                    Err(message) => self.view.copy_error = Some(message),
                }
                // The dialog shows a failure itself.
                if self.dialog.is_some() {
                    self.view.copy_error = None;
                }
                commands
            }
            Event::Animated(path) => {
                self.animated.insert(path);
                Vec::new()
            }
            Event::FramesDecoded { path, result } => {
                self.frames_decoded(path, result);
                Vec::new()
            }
            Event::Tick(now) => {
                self.tick(now);
                self.fly_cat(now);
                self.slide_tick(now)
            }
            Event::Seed(seed) => {
                // Zero would stay zero.
                self.seed = seed.max(1);
                Vec::new()
            }
            Event::Images { path, count } => {
                self.images.insert(path, count);
                Vec::new()
            }
            Event::InnerDecoded {
                path,
                index,
                result,
            } => {
                self.inner_decoded(&path, index, result);
                Vec::new()
            }
            Event::Clicked if self.view.video.is_some() => self.toggle_play(),
            Event::Clicked => Vec::new(),
            Event::VideoFrame {
                path,
                image,
                position,
            } => {
                self.video_frame(path, image, position);
                Vec::new()
            }
            Event::VideoEnded(path) => {
                let mut commands = self.video_stopped(&path, None);
                commands.extend(self.next_episode());
                commands
            }
            Event::VideoFailed { path, message } => self.video_stopped(&path, Some(message)),
            Event::StepVideo(step) => self.step_video(step),
            Event::OpenJump => {
                self.open_jump();
                Vec::new()
            }
            Event::JumpEdited(text) => {
                if let Some(jump) = self.view.jump.as_mut() {
                    *jump = JumpView { text, error: false };
                }
                Vec::new()
            }
            Event::JumpEntered => self.jump(),
            Event::JumpClosed => {
                self.view.jump = None;
                Vec::new()
            }
            Event::VideoSeeked(path) => self.video_seeked(&path),
            Event::VideoLength { path, length } => {
                if let Some(video) = self
                    .video
                    .as_mut()
                    .filter(|v| v.started && v.source == path)
                {
                    video.length = Some(length);
                }
                Vec::new()
            }
            Event::VideoNote { path, text } => {
                if let Some(video) = self
                    .video
                    .as_ref()
                    .filter(|v| v.started && v.source == path)
                {
                    // Over a paused film it stays, as where it stands did.
                    let stays = self.show.is_some() && !video.playing;
                    self.tell(text, stays);
                }
                Vec::new()
            }
            Event::VideoPaused(path) => {
                if let Some(video) = self
                    .video
                    .as_mut()
                    .filter(|v| v.started && v.source == path)
                {
                    video.playing = false;
                    self.film_note();
                }
                Vec::new()
            }
            Event::MotionPhoto(path) => {
                if self.probed.contains(&path) {
                    self.motion_photos.insert(path);
                }
                Vec::new()
            }
            Event::OverviewSection { scan, dir, files } => self.overview_section(scan, &dir, files),
            Event::ArchivesProtected { dir, archives } => {
                self.view
                    .protected
                    .retain(|known| known.parent() != Some(&dir));
                self.view.protected.extend(archives);
                Vec::new()
            }
            Event::SectionShown(dir) => self.section_shown(dir),
            Event::SectionFilled { scan, dir, found } => self.section_filled(scan, &dir, found),
            Event::OverviewScanned(scan) => {
                self.overview_scanned(scan);
                Vec::new()
            }
            Event::OverviewVisible(visible) => self.overview_visible(visible),
            Event::ThumbnailDecoded { path, size, result } => {
                self.thumbnail_decoded(&path, size, result)
            }
            Event::OverviewColumns(columns) => {
                self.overview_columns(columns);
                Vec::new()
            }
            Event::OverviewRevealed => {
                self.overview_revealed();
                Vec::new()
            }
            Event::OpenTile(index) => self.open_tile(index),
            Event::ThumbnailWheel { larger } => self.wheel_thumbnails(larger),
            // Without unsaved edits the window just closes, once the trash
            // is done.
            Event::CloseRequested => self.quit(),
            Event::DrawStart(at) => {
                self.draw_start(at);
                Vec::new()
            }
            Event::DrawMove(at) => {
                self.draw_move(at);
                Vec::new()
            }
            Event::DrawEnd => {
                self.draw_end();
                Vec::new()
            }
            Event::Toolbar(click) => self.toolbar_click(click),
            // Only while the dialog is open, which answers it.
            Event::SaveChoice(_) => Vec::new(),
            Event::SaveName(name) => {
                self.rename(name);
                Vec::new()
            }
            Event::TextEdited(text) => {
                self.text_edited(text);
                Vec::new()
            }
            Event::TextDone => {
                self.commit_text();
                Vec::new()
            }
            Event::EditsSaved { target, result } => self.edits_saved(target, result),
            Event::MetadataRead { path, result } => {
                self.metadata_read(path, result);
                Vec::new()
            }
            Event::DateEdited(typed) => {
                self.date_edited(typed);
                Vec::new()
            }
            Event::DateEntered => self.date_entered(),
            Event::DateWritten { path, result } => self.date_written(path, result),
            Event::RemoveMetadata(strip) => {
                self.remove_metadata(strip);
                Vec::new()
            }
        }
    }

    /// Puts `settings` in effect: a changed cache size re-plans the window
    /// around the current file, a changed thumbnail size remakes the
    /// overview's thumbnails.
    fn apply_settings(&mut self, settings: Settings) -> Vec<Command> {
        let resized = settings.thumbnail_size != self.view.settings.thumbnail_size;
        self.view.settings = settings.clamped();
        let mut commands = self.refresh();
        if resized {
            commands.extend(self.overview_resized());
        }
        commands
    }

    /// Puts changed `settings` in effect and saves them.
    fn change_settings(&mut self, settings: Settings) -> Vec<Command> {
        let settings = settings.clamped();
        if settings == self.view.settings {
            return Vec::new();
        }
        let mut commands = self.apply_settings(settings.clone());
        commands.push(Command::SaveSettings(settings));
        commands
    }

    /// Shows the current file and the band around it.
    fn publish(&mut self) {
        let dots = self.dots.then_some(Tag {
            toggle: Toggle::DotEntries,
            kept: self.dots_kept,
        });
        let overview = self.view.overview.as_ref().map(|o| Tag {
            toggle: if o.bin { Toggle::Bin } else { Toggle::Overview },
            kept: false,
        });
        self.view.tags = overview.into_iter().chain(dots).collect();
        self.view.rotation = self.rotation;
        self.view.inner = self.inner.as_ref().map(|inner| InnerImages {
            index: inner.index,
            count: inner.count,
        });
        let frame_in = match &self.animation {
            Some(Animation::Playing { next_in, .. }) => Some(*next_in),
            _ => None,
        };
        let running = self.show == Some(ShowKind::Slides) && !self.slides.paused;
        let slide_in = running.then_some(self.slides.next_in);
        self.view.next_frame_in = match (frame_in, slide_in) {
            (Some(frame), Some(slide)) => Some(frame.min(slide)),
            (frame, slide) => frame.or(slide),
        };
        self.view.blend = self.slides.before.clone();
        // A still of a Live Photo or Motion Photo shows no player.
        self.view.video = match &self.video {
            Some(video) if !video.motion || video.started || video.error.is_some() => Some(Video {
                playing: video.playing,
                muted: self.muted,
                error: video.error.clone(),
            }),
            _ => None,
        };
        let shown = match &self.screen {
            Screen::Image { path, .. } => Some(path),
            _ => None,
        };
        self.view.motion = shown.and_then(|path| self.motion_kind(path));
        self.view.show = self.show.map(|kind| ShowView {
            kind,
            keys: self.show_keys,
        });
        // The field goes with its video.
        if !self.jumpable() {
            self.view.jump = None;
        }
        (self.view.screen, self.view.band) = (self.screen.clone(), self.band.clone());
        for thumb in &mut self.view.band {
            thumb.animated = thumb.image.is_some() && self.animated.contains(&thumb.path);
            thumb.images = match (&thumb.image, self.images.get(&thumb.path)) {
                (Some(_), Some(count)) => *count,
                _ => 1,
            };
            thumb.video = thumb.image.is_some() && folder::is_video(&thumb.path);
        }
        let kinds: Vec<Option<MotionKind>> = self
            .view
            .band
            .iter()
            .map(|t| t.image.as_ref().and_then(|_| self.motion_kind(&t.path)))
            .collect();
        for (thumb, kind) in self.view.band.iter_mut().zip(kinds) {
            thumb.motion = kind;
        }
        if self.view.overview.is_some() && !self.covered() {
            let mut keys = overview_keys(self.view.focus, self.view.dir_column.is_some());
            if let Some(undo) = self.undo_key() {
                let at = keys
                    .iter()
                    .position(|k| k.keys == "D")
                    .or_else(|| keys.iter().position(|k| k.keys == "Shift+C/X"));
                if let Some(at) = at {
                    keys.insert(at.saturating_add(1), undo);
                }
            }
            if self.info.is_some() {
                for key in keys.iter_mut().filter(|k| k.keys == "I") {
                    key.action = "hide info";
                }
            }
            // Nothing changes files inside an archive.
            if self.selected_path().is_some_and(|p| unpack::inside(&p)) {
                keys.retain(|k| k.keys != "D" && k.keys != "L/R");
            }
            self.view.key_line.keys = keys;
        } else if self.view.focus == Focus::Image && !self.covered() {
            let mut keys = focus_keys(Focus::Image, self.view.dir_column.is_some());
            if self.view.inner.is_some() {
                keys.insert(1, INNER_KEYS);
            }
            if let Some(video) = &self.view.video {
                keys.splice(1..1, video_keys(video));
            } else if self.view.motion.is_some() {
                keys.insert(1, MOTION_KEYS);
            }
            // Edits of a video frame are still saved with `Enter`.
            if self.plays_video() {
                let unsaved = self.has_unsaved();
                keys.retain(|k| k.keys != "L/R" && (unsaved || k.keys != "Enter"));
            }
            // Nothing changes files inside an archive; turning the picture
            // on screen does not.
            if self.current.as_deref().is_some_and(unpack::inside) {
                let unsaved = self.has_unsaved();
                keys.retain(|k| k.keys != "D" && (unsaved || k.keys != "Enter"));
            }
            if self.has_unsaved() {
                for key in keys.iter_mut().filter(|k| k.keys == "Enter") {
                    *key = SAVE_KEY;
                }
            }
            if let Some(undo) = self.undo_key() {
                let at = keys
                    .iter()
                    .position(|k| k.keys == "D")
                    .or_else(|| keys.iter().position(|k| k.keys == "Shift+C/X"));
                if let Some(at) = at {
                    keys.insert(at.saturating_add(1), undo);
                }
            }
            if self.movable()
                && let Some(at) = keys.iter().position(|k| k.keys == "+/-")
            {
                keys.insert(at.saturating_add(1), MOVE_KEY);
            }
            if self.toolbar_open
                && let Some(at) = keys.iter().position(|k| k.keys == "P")
            {
                keys.splice(at.saturating_add(1)..at.saturating_add(1), TOOLBAR_KEYS);
            }
            self.view.key_line.keys = keys;
        }
        if !self.covered() && self.view.overview.is_none() {
            self.publish_pane_keys();
        }
        // While files are collected their pane and the paste are a key
        // away: after the keys that collect, or before the keys of every
        // screen.
        if !self.view.collection.is_empty() && !self.covered() {
            let keys = &mut self.view.key_line.keys;
            let at = keys
                .iter()
                .position(|k| k.keys == "Shift+C/X")
                .map(|at| at.saturating_add(1))
                .or_else(|| keys.iter().position(|k| k.keys == "S"))
                .unwrap_or(keys.len());
            keys.splice(at..at, [collection::PANE_KEY, collection::PASTE_KEY]);
        }
        if self.view.collection_selected.is_some() && !self.covered() {
            self.view.key_line.keys = collection::PANE_KEYS.to_vec();
        }
        if self.dialog.is_some() {
            self.view.key_line.keys = SAVE_DIALOG_KEYS.to_vec();
        }
        if self.view.paste_clash.is_some() {
            self.view.key_line.keys = collection::CLASH_KEYS.to_vec();
        }
        if self.view.trash_section.is_some() {
            self.view.key_line.keys = TRASH_SECTION_KEYS.to_vec();
        }
        if self.view.overview.as_ref().is_some_and(|o| o.bin) && !self.covered() {
            self.view.key_line.keys = if self.view.bin_preview.is_some() {
                BIN_PREVIEW_KEYS.to_vec()
            } else {
                BIN_KEYS.to_vec()
            };
            self.view.key_line.keys.extend_from_slice(GLOBAL_KEYS);
        }
        let hideable =
            !self.covered() && self.dialog.is_none() && self.view.trash_section.is_none();
        let keys = &mut self.view.key_line.keys;
        keys.retain(|k| *k != HIDE_HINTS_KEY);
        if hideable {
            keys.push(HIDE_HINTS_KEY);
        }
        // What shows alone has its own keys, whatever the image view lists.
        match self.show {
            Some(ShowKind::Film) => {
                let (playing, muted) = (self.video.as_ref().is_some_and(|v| v.playing), self.muted);
                self.view.key_line.keys = film_keys(playing, muted, self.series);
            }
            Some(ShowKind::Slides) => {
                self.view.key_line.keys = slides_keys(self.slides.paused);
            }
            None => {}
        }
        self.publish_edits();
        self.publish_info();
        self.publish_band_highlight();
    }

    /// What kind of photo with a video of the moment `path` is, if any.
    fn motion_kind(&self, path: &Path) -> Option<MotionKind> {
        if self.live.contains_key(path) {
            Some(MotionKind::LivePhoto)
        } else if self.motion_photos.contains(path) {
            Some(MotionKind::MotionPhoto)
        } else {
            None
        }
    }

    /// Whether the main area shows a video or plays the video of a photo, so
    /// there is nothing to turn.
    fn plays_video(&self) -> bool {
        self.video.as_ref().is_some_and(|v| !v.motion || v.started)
    }

    /// Once the first image is on screen, asks of every cached JPEG whether
    /// it is a Motion Photo, once while it stays cached; a Live Photo is not
    /// asked.
    fn sync_motion(&mut self) -> Vec<Command> {
        let cache = &self.cache;
        self.probed.retain(|p| cache.contains_key(p));
        self.motion_photos.retain(|p| cache.contains_key(p));
        if !self.first_frame_shown {
            return Vec::new();
        }
        let wanted: Vec<PathBuf> = cache
            .iter()
            .filter(|(path, result)| {
                result.is_ok()
                    && folder::is_jpeg(path)
                    && !self.live.contains_key(*path)
                    && !self.probed.contains(*path)
            })
            .map(|(path, _)| path.clone())
            .collect();
        self.probed.extend(wanted.iter().cloned());
        wanted.into_iter().map(Command::FindMotion).collect()
    }

    /// Fits the inner images to the current file: one holding several starts
    /// at its first; the decode of an image of a file left is cancelled.
    fn sync_inner(&mut self) -> Vec<Command> {
        let wanted = self
            .current
            .as_ref()
            .and_then(|path| Some((path, *self.images.get(path)?)));
        let kept = self.inner.as_ref().map(|i| (&i.path, i.count));
        if kept == wanted {
            return Vec::new();
        }
        let wanted = wanted.map(|(path, count)| Inner {
            path: path.clone(),
            count,
            index: 0,
            decoding: false,
        });
        self.leave_inner(wanted)
    }

    /// Replaces the inner images, cancelling a decode for the old ones.
    fn leave_inner(&mut self, new: Option<Inner>) -> Vec<Command> {
        match std::mem::replace(&mut self.inner, new) {
            Some(Inner { decoding: true, .. }) => vec![Command::CancelInner],
            _ => Vec::new(),
        }
    }

    /// Steps through the images of a multi-image file, stopping at the ends:
    /// the first shows from the cache at once, any other once decoded.
    fn step_inner(&mut self, step: Step) -> Vec<Command> {
        let Some(inner) = self.inner.as_mut() else {
            return Vec::new();
        };
        let target = match step {
            Step::Previous => inner.index.checked_sub(1),
            Step::Next => inner.index.checked_add(1).filter(|i| *i < inner.count),
        };
        let Some(index) = target else {
            return Vec::new();
        };
        inner.index = index;
        let path = inner.path.clone();
        if let Some(result) = self.cache.get(&path).filter(|_| index == 0) {
            self.screen = screen(&path, result.clone());
            let cancel = std::mem::replace(&mut inner.decoding, false);
            return if cancel {
                vec![Command::CancelInner]
            } else {
                Vec::new()
            };
        }
        inner.decoding = true;
        vec![Command::DecodeInner { path, index }]
    }

    /// An image of a multi-image file arrived: it shows if it is still the
    /// one wanted.
    fn inner_decoded(&mut self, path: &Path, index: usize, result: Result<DecodedImage, String>) {
        let Some(inner) = self
            .inner
            .as_mut()
            .filter(|i| i.decoding && i.path == path && i.index == index)
        else {
            return;
        };
        inner.decoding = false;
        self.screen = screen(path, result);
    }

    /// Fits the video to the current file: a video shown by its first frame
    /// may be played; the player of a file left is stopped.
    fn sync_video(&mut self) -> Vec<Command> {
        let wanted = self
            .current
            .as_ref()
            .filter(
                |current| matches!(&self.screen, Screen::Image { path, .. } if path == *current),
            )
            .and_then(|path| {
                let source = if folder::is_video(path) || self.motion_photos.contains(path) {
                    path
                } else {
                    self.live.get(path)?
                };
                Some((path, source))
            });
        if self.video.as_ref().map(|v| (&v.path, &v.source)) == wanted {
            return Vec::new();
        }
        let new = wanted.map(|(path, source)| CurrentVideo {
            path: path.clone(),
            source: source.clone(),
            motion: !folder::is_video(path),
            started: false,
            playing: false,
            error: None,
            seeking: false,
            pending: None,
            position: Duration::ZERO,
            length: None,
        });
        match std::mem::replace(&mut self.video, new) {
            Some(CurrentVideo { started: true, .. }) => vec![Command::StopVideo],
            _ => Vec::new(),
        }
    }

    /// Plays or pauses the video shown; the first play starts a player.
    fn toggle_play(&mut self) -> Vec<Command> {
        let Some(video) = self.video.as_mut() else {
            return Vec::new();
        };
        video.error = None;
        video.playing = !video.playing;
        // A frame step would pause again right after resuming.
        if video.playing && matches!(video.pending, Some(VideoStep::Frames(_))) {
            video.pending = None;
        }
        match (video.playing, video.started) {
            (false, _) => vec![Command::PauseVideo],
            (true, true) => vec![Command::ResumeVideo],
            (true, false) => {
                video.started = true;
                vec![Command::PlayVideo {
                    path: video.source.clone(),
                    muted: self.muted,
                    paused: false,
                }]
            }
        }
    }

    /// Steps through the video shown: at once when no seek runs, else once the
    /// running one is done. A video never started gets a paused player first;
    /// a frame step pauses.
    fn step_video(&mut self, step: VideoStep) -> Vec<Command> {
        let muted = self.muted;
        let Some(video) = self.video.as_mut() else {
            return Vec::new();
        };
        if matches!(step, VideoStep::Frames(_)) {
            video.playing = false;
        }
        let mut commands = Vec::new();
        if !video.started {
            video.started = true;
            video.error = None;
            commands.push(Command::PlayVideo {
                path: video.source.clone(),
                muted,
                paused: true,
            });
        }
        video.pending = Some(match (video.pending, step) {
            (Some(VideoStep::Seconds(a)), VideoStep::Seconds(b)) => {
                VideoStep::Seconds(a.saturating_add(b))
            }
            (Some(VideoStep::Frames(a)), VideoStep::Frames(b)) => {
                VideoStep::Frames(a.saturating_add(b))
            }
            _ => step,
        });
        commands.extend(video.next_seek());
        commands
    }

    /// Plays the next track of `kind` of the video shown. A video never
    /// started gets a paused player first.
    fn next_track(&mut self, kind: Kind) -> Vec<Command> {
        let muted = self.muted;
        let Some(video) = self.video.as_mut().filter(|v| !v.motion) else {
            return Vec::new();
        };
        let mut commands = Vec::new();
        if !video.started {
            video.started = true;
            video.error = None;
            commands.push(Command::PlayVideo {
                path: video.source.clone(),
                muted,
                paused: true,
            });
        }
        commands.push(Command::NextTrack(kind));
        commands
    }

    /// Tells `text` until the next key.
    fn tell(&mut self, text: String, stays: bool) {
        self.notes = self.notes.wrapping_add(1);
        self.view.note = Some(Note {
            text,
            serial: self.notes,
            stays,
        });
    }

    /// `Shift`+`F`: the picture alone on the screen. On a video that is
    /// movie mode, the film playing; on a photo the slideshow of its folder.
    /// Not while the tools are open, edits are unsaved or anything but the
    /// image view shows.
    fn enter_show(&mut self) -> Vec<Command> {
        if self.view.overview.is_some()
            || self.toolbar_open
            || self.has_unsaved()
            || self.rotation != Rotation::None
        {
            return Vec::new();
        }
        let mut commands = match self
            .video
            .as_ref()
            .map(|v| (v.motion, v.started, v.playing))
        {
            Some((false, _, true)) => Vec::new(),
            Some((false, _, false)) => self.toggle_play(),
            // The video of a Live Photo or Motion Photo plays.
            Some((true, true, _)) => return Vec::new(),
            Some((true, false, _)) | None => {
                let photo = matches!(&self.screen, Screen::Image { path, .. } if Some(path) == self.current.as_ref());
                if !photo {
                    return Vec::new();
                }
                self.show = Some(ShowKind::Slides);
                self.slides = Slides::default();
                Vec::new()
            }
        };
        if self.show.is_none() {
            self.show = Some(ShowKind::Film);
        }
        self.show_keys = false;
        // The keys go to the picture, and are the image view's again after.
        self.set_focus(Focus::Image);
        if !self.view.fullscreen {
            commands.push(Command::SetFullscreen(true));
        }
        commands
    }

    /// Leaves movie mode or the slideshow; the window goes back to what `f`
    /// made it.
    fn leave_show(&mut self) -> Vec<Command> {
        self.slides = Slides::default();
        if self.show.take().is_none() || self.view.fullscreen {
            return Vec::new();
        }
        vec![Command::SetFullscreen(false)]
    }

    /// `e` in movie mode: turns the next episode on or off and says so.
    fn toggle_series(&mut self) -> Vec<Command> {
        self.series = !self.series;
        let text = if self.series {
            "next episode on"
        } else {
            "next episode off"
        };
        self.tell(text.to_owned(), false);
        Vec::new()
    }

    /// The film of movie mode played to its end: with the next episode on,
    /// the next video of the folder is gone to; it plays once it shows.
    fn next_episode(&mut self) -> Vec<Command> {
        if !self.series || self.show != Some(ShowKind::Film) {
            return Vec::new();
        }
        let after = self
            .current
            .as_ref()
            .and_then(|c| self.files.iter().position(|f| f == c))
            .map_or(self.files.len(), |i| i.saturating_add(1));
        let Some(next) = self
            .files
            .iter()
            .skip(after)
            .find(|f| folder::is_video(f))
            .cloned()
        else {
            return Vec::new();
        };
        self.episode = Some(next.clone());
        self.go_to(next)
    }

    /// Plays the next episode once its first frame shows; it is given up
    /// when movie mode was left, another file shows or it cannot be shown.
    fn sync_episode(&mut self) -> Vec<Command> {
        let Some(next) = self.episode.clone() else {
            return Vec::new();
        };
        if self.show != Some(ShowKind::Film)
            || self.current.as_ref() != Some(&next)
            || matches!(self.screen, Screen::Error { .. })
        {
            self.episode = None;
            return Vec::new();
        }
        if self
            .video
            .as_ref()
            .is_some_and(|v| v.path == next && !v.started)
        {
            self.episode = None;
            return self.toggle_play();
        }
        Vec::new()
    }

    /// Movie mode ends with its film: played to the end, failed or gone. The
    /// slideshow ends when no file is left to show.
    fn sync_show(&mut self) -> Vec<Command> {
        let over = match self.show {
            Some(ShowKind::Film) => {
                self.episode.is_none() && !self.video.as_ref().is_some_and(|v| v.started)
            }
            Some(ShowKind::Slides) => self.current.is_none(),
            None => false,
        };
        if over {
            return self.leave_show();
        }
        Vec::new()
    }

    /// The screen stays awake while the film of movie mode plays or the
    /// slideshow runs; paused, it may sleep.
    fn sync_awake(&mut self) -> Vec<Command> {
        let wanted = match self.show {
            Some(ShowKind::Film) => self.video.as_ref().is_some_and(|v| v.started && v.playing),
            Some(ShowKind::Slides) => !self.slides.paused,
            None => false,
        };
        if wanted == self.awake {
            return Vec::new();
        }
        self.awake = wanted;
        vec![Command::StayAwake(wanted)]
    }

    /// The keys of the slideshow; every other key does nothing there.
    fn slides_key(&mut self, key: KeyPress) -> Vec<Command> {
        let commands = match (key.key, key.command) {
            (Key::Q, true) => self.quit(),
            (Key::Escape, false) => self.leave_show(),
            (Key::F, false) if key.shift => self.leave_show(),
            (Key::Space, false) => {
                self.slides.paused = !self.slides.paused;
                // The time starts anew once it runs again.
                self.slides.since = None;
                self.slides.next_in = Duration::ZERO;
                if self.slides.paused {
                    self.slides.before = None;
                }
                Vec::new()
            }
            (Key::Question, false) => {
                self.show_keys = !self.show_keys;
                Vec::new()
            }
            (Key::Left | Key::Right, false) => {
                // At once: no blend, and the time starts anew.
                self.slides.before = None;
                self.slides.since = None;
                self.slides.next_in = Duration::ZERO;
                match self.slide(key.key == Key::Right) {
                    Some(path) => self.go_to(path),
                    None => Vec::new(),
                }
            }
            _ => Vec::new(),
        };
        // A slideshow held says so.
        if self.show.is_some() && self.slides.paused {
            self.tell("paused".to_owned(), true);
        }
        commands
    }

    /// The photo the slideshow shows after the current one, or before it:
    /// the next file of the folder that is no video and not known to be
    /// broken, the first after the last. None when there is no other.
    fn slide(&self, forward: bool) -> Option<PathBuf> {
        let at = self
            .current
            .as_ref()
            .and_then(|c| self.files.iter().position(|f| f == c))?;
        let shows = |file: &&PathBuf| {
            !folder::is_video(file) && !matches!(self.cache.get(*file), Some(Err(_)))
        };
        let (after, before) = (
            self.files.get(at.saturating_add(1)..)?,
            self.files.get(..at)?,
        );
        if forward {
            after.iter().chain(before).find(shows).cloned()
        } else {
            before
                .iter()
                .rev()
                .chain(after.iter().rev())
                .find(shows)
                .cloned()
        }
    }

    /// The slideshow on a tick: the photo shown blends in, stays, and gives
    /// way to the next. A file that cannot be shown gives way at once.
    fn slide_tick(&mut self, now: Instant) -> Vec<Command> {
        if self.show != Some(ShowKind::Slides) || self.slides.paused {
            return Vec::new();
        }
        let shown = match (&self.screen, &self.current) {
            (Screen::Image { path, image }, Some(current)) if path == current => {
                Some((path.clone(), image.clone()))
            }
            (Screen::Error { .. }, _) => None,
            // Still decoding; the photo before stays meanwhile.
            _ => return Vec::new(),
        };
        let blend = Duration::from_secs(u64::from(self.view.settings.blend_seconds));
        let stay = Duration::from_secs(u64::from(self.view.settings.slide_seconds));
        let age = now.saturating_duration_since(*self.slides.since.get_or_insert(now));
        if let Some(before) = self.slides.before.as_mut() {
            if age >= blend || blend.is_zero() {
                self.slides.before = None;
            } else {
                before.opacity = 1.0 - age.as_secs_f32() / blend.as_secs_f32();
            }
        }
        let whole = blend.saturating_add(stay);
        if shown.is_some() && age < whole {
            self.slides.next_in = if self.slides.before.is_some() {
                Duration::ZERO
            } else {
                whole.saturating_sub(age)
            };
            return Vec::new();
        }
        let Some(next) = self.slide(true) else {
            // The only photo stays.
            self.slides.next_in = stay;
            self.slides.since = Some(now);
            return Vec::new();
        };
        if let Some((path, image)) = shown.filter(|_| !blend.is_zero()) {
            self.slides.before = Some(Blend {
                path,
                image,
                opacity: 1.0,
            });
        }
        self.slides.since = None;
        self.slides.next_in = Duration::ZERO;
        self.go_to(next)
    }

    /// The keys of movie mode; every other key does nothing there.
    fn film_key(&mut self, key: KeyPress) -> Vec<Command> {
        let commands = match (key.key, key.command) {
            (Key::Q, true) => self.quit(),
            (Key::Escape, false) => self.leave_show(),
            (Key::F, false) if key.shift => self.leave_show(),
            (Key::Space, false) => self.toggle_play(),
            (Key::M, false) => self.toggle_mute(),
            (Key::A, false) => self.next_track(Kind::Audio),
            (Key::J, false) => self.next_track(Kind::Subtitles),
            (Key::E, false) => self.toggle_series(),
            (Key::G, false) if key.shift => {
                self.open_jump();
                Vec::new()
            }
            (Key::Question, false) => {
                self.show_keys = !self.show_keys;
                Vec::new()
            }
            (Key::Left | Key::Right, _) => {
                let step = match (key.alt, key.command) {
                    (true, _) => VideoStep::Frames(1),
                    (false, true) => VideoStep::Seconds(30),
                    (false, false) => VideoStep::Seconds(10),
                };
                self.step_video(if key.key == Key::Right {
                    step
                } else {
                    step.back()
                })
            }
            _ => Vec::new(),
        };
        // A paused film says where it stands, unless `m` just said what it did.
        if !matches!(key.key, Key::M | Key::E) && self.video.as_ref().is_some_and(|v| !v.playing) {
            self.film_note();
        }
        commands
    }

    /// Whether the main area shows a video a time can be jumped to in.
    fn jumpable(&self) -> bool {
        self.view.overview.is_none()
            && !self.covered()
            && self.video.as_ref().is_some_and(|v| !v.motion)
    }

    /// Asks for the time to jump to, starting from where the video stands.
    fn open_jump(&mut self) {
        let Some(video) = self.video.as_ref().filter(|_| self.jumpable()) else {
            return;
        };
        let hour = Duration::from_secs(3600);
        let hours = video.position >= hour || video.length.is_some_and(|l| l >= hour);
        self.view.jump = Some(JumpView {
            text: crate::video::clock(video.position, hours),
            error: false,
        });
    }

    /// `Return` in the field: the video goes to the time typed and the field
    /// closes; what is no time stays, marked.
    fn jump(&mut self) -> Vec<Command> {
        let Some(jump) = self.view.jump.as_mut() else {
            return Vec::new();
        };
        match crate::video::seconds(&jump.text) {
            Some(seconds) => {
                self.view.jump = None;
                self.step_video(VideoStep::To(seconds))
            }
            None => {
                jump.error = true;
                Vec::new()
            }
        }
    }

    /// In movie mode: tells where the film stands, of how long, and that it
    /// is paused; that stays, the rest fades.
    fn film_note(&mut self) {
        let Some(video) = self.video.as_ref().filter(|_| self.show.is_some()) else {
            return;
        };
        let hour = Duration::from_secs(3600);
        let hours = video.position >= hour || video.length.is_some_and(|l| l >= hour);
        let mut text = crate::video::clock(video.position, hours);
        if let Some(length) = video.length {
            text = format!("{text} / {}", crate::video::clock(length, hours));
        }
        let paused = !video.playing;
        if paused {
            text.push_str(" paused");
        }
        self.tell(text, paused);
    }

    /// The running seek is done; the step waiting, if any, is taken.
    fn video_seeked(&mut self, path: &Path) -> Vec<Command> {
        let Some(video) = self
            .video
            .as_mut()
            .filter(|v| v.started && v.seeking && v.source == path)
        else {
            return Vec::new();
        };
        video.seeking = false;
        let next: Vec<Command> = video.next_seek().into_iter().collect();
        if next.is_empty() {
            self.film_note();
        }
        next
    }

    /// Turns the sound of videos off or on while a video is shown.
    fn toggle_mute(&mut self) -> Vec<Command> {
        // A still Live or Motion Photo has no sound to mute.
        let Some(video) = self.video.as_ref().filter(|v| !v.motion || v.started) else {
            return Vec::new();
        };
        let started = video.started;
        self.muted = !self.muted;
        let text = if self.muted { "muted" } else { "sound on" };
        self.tell(text.to_owned(), false);
        if started {
            vec![Command::MuteVideo(self.muted)]
        } else {
            Vec::new()
        }
    }

    /// A frame of the video playing replaces the one shown.
    fn video_frame(&mut self, path: PathBuf, image: DecodedImage, position: Duration) {
        let Some(video) = self
            .video
            .as_mut()
            .filter(|v| v.started && v.source == path)
        else {
            return;
        };
        video.position = position;
        if let Screen::Image {
            path: p,
            image: shown,
        } = &mut self.screen
            && *p == video.path
        {
            *shown = image;
        }
    }

    /// The video played to its end, or failed with `error`: it shows its
    /// first frame, or the still of its photo, again, ready to play anew.
    fn video_stopped(&mut self, source: &Path, error: Option<String>) -> Vec<Command> {
        let Some(video) = self
            .video
            .as_mut()
            .filter(|v| v.started && v.source == source)
        else {
            return Vec::new();
        };
        let path = video.path.as_path();
        video.started = false;
        video.playing = false;
        video.error = error;
        video.seeking = false;
        video.pending = None;
        video.position = Duration::ZERO;
        if let Some(Ok(image)) = self.cache.get(path) {
            self.screen = Screen::Image {
                path: path.to_path_buf(),
                image: image.clone(),
            };
        }
        vec![Command::StopVideo]
    }

    /// Fits the animation to the current file: an animated one shown as an
    /// image gets its frames decoded once the first frame is on screen; the
    /// frames of a file left are dropped, their decode cancelled.
    fn sync_animation(&mut self) -> Vec<Command> {
        let wanted = self.current.clone().filter(|current| {
            self.first_frame_shown
                && self.animated.contains(current)
                && matches!(&self.screen, Screen::Image { path, .. } if path == current)
        });
        if self.animation.as_ref().map(Animation::path) == wanted.as_deref() {
            return Vec::new();
        }
        let mut commands = Vec::new();
        if let Some(Animation::Decoding(_)) = self.animation.take() {
            commands.push(Command::CancelFrames);
        }
        if let Some(path) = wanted {
            commands.push(Command::DecodeFrames(path.clone()));
            self.animation = Some(Animation::Decoding(path));
        }
        commands
    }

    /// The frames of the current file arrived: they play from the next tick,
    /// the first being the image already shown. Without a second frame the
    /// first one stays.
    fn frames_decoded(&mut self, path: PathBuf, result: Result<Vec<Frame>, String>) {
        if !matches!(&self.animation, Some(Animation::Decoding(p)) if *p == path) {
            return;
        }
        self.animation = Some(match result {
            Ok(mut frames) if frames.len() > 1 => {
                for frame in &mut frames {
                    if frame.delay < MIN_DELAY {
                        frame.delay = SLOW_DELAY;
                    }
                }
                // The first frame is not held twice.
                if let (Some(first), Some(Ok(shown))) = (frames.first_mut(), self.cache.get(&path))
                {
                    first.image = shown.clone();
                }
                Animation::Playing {
                    path,
                    frames,
                    start: None,
                    next_in: Duration::ZERO,
                }
            }
            _ => Animation::Still(path),
        });
    }

    /// The next random number, by xorshift.
    fn random(&mut self) -> u64 {
        let mut x = self.seed;
        x ^= x.wrapping_shl(13);
        x ^= x.wrapping_shr(7);
        x ^= x.wrapping_shl(17);
        self.seed = x;
        x
    }

    /// A random fraction from 0 up to, not including, 1.
    fn random_fraction(&mut self) -> f32 {
        // 16 bits: every value is an exact `f32`.
        let bits = u16::try_from(self.random().wrapping_shr(48)).unwrap_or(0);
        f32::from(bits) / 65_536.0
    }

    /// Sends an angry cat off from the centre of the image, in a random
    /// direction at a random speed; one on its way gives way to it.
    fn send_cat(&mut self) {
        let angle = self.random_fraction() * std::f32::consts::TAU;
        let span = CAT_SPEED.end() - CAT_SPEED.start();
        let speed = CAT_SPEED.start() + self.random_fraction() * span;
        self.cat = Some(CatFlight {
            velocity: Points {
                x: speed * angle.cos(),
                y: speed * angle.sin(),
            },
            start: None,
        });
        self.view.cat = Some(Cat {
            offset: Points::default(),
        });
    }

    /// Moves the angry cat to where it is at `now`; after [`CAT_TIME`] it is
    /// gone. The first tick starts its flight.
    fn fly_cat(&mut self, now: Instant) {
        let Some(cat) = &mut self.cat else {
            return;
        };
        let start = *cat.start.get_or_insert(now);
        let age = now.saturating_duration_since(start);
        if age >= CAT_TIME {
            self.cat = None;
            self.view.cat = None;
            return;
        }
        let seconds = age.as_secs_f32();
        self.view.cat = Some(Cat {
            offset: Points {
                x: cat.velocity.x * seconds,
                y: cat.velocity.y * seconds,
            },
        });
    }

    /// Shows the frame due at `now`: the frames loop, the first tick starts
    /// them.
    fn tick(&mut self, now: Instant) {
        let Some(Animation::Playing {
            path,
            frames,
            start,
            next_in,
        }) = &mut self.animation
        else {
            return;
        };
        let start = *start.get_or_insert(now);
        let total = frames
            .iter()
            .fold(Duration::ZERO, |sum, f| sum.saturating_add(f.delay));
        let elapsed = now.saturating_duration_since(start).as_nanos();
        let mut into = elapsed.checked_rem(total.as_nanos()).unwrap_or(0);
        let mut shown = frames.first();
        *next_in = Duration::ZERO;
        for frame in frames.iter() {
            let delay = frame.delay.as_nanos();
            if into < delay {
                shown = Some(frame);
                let left = delay.saturating_sub(into);
                *next_in = Duration::from_nanos(u64::try_from(left).unwrap_or(u64::MAX));
                break;
            }
            into = into.saturating_sub(delay);
        }
        if let (Some(frame), Screen::Image { path: p, image }) = (shown, &mut self.screen)
            && p == path
        {
            *image = frame.image.clone();
        }
    }

    /// Keeps the band highlight on a thumb while the band has the focus: on
    /// the one highlighted so far, otherwise the current one, otherwise the
    /// first.
    fn publish_band_highlight(&mut self) {
        let band = &self.view.band;
        let index = (self.view.focus == Focus::Band)
            .then(|| {
                self.band_highlight
                    .as_ref()
                    .and_then(|h| band.iter().position(|t| t.path == *h && t.trash.is_none()))
                    .or_else(|| band.iter().position(|t| t.current))
                    .or_else(|| band.iter().position(|t| t.trash.is_none()))
            })
            .flatten();
        self.band_highlight = index.and_then(|i| band.get(i)).map(|t| t.path.clone());
        self.view.band_highlight = index;
    }

    /// The first image is on screen: now the settings and the folder may be
    /// read and the folder watched. The watch starts before the listing, so no
    /// change between the two is missed.
    fn first_frame(&mut self) -> Vec<Command> {
        if self.first_frame_shown {
            return Vec::new();
        }
        self.first_frame_shown = true;
        self.dir = self
            .current
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| self.start_dir.take());
        let mut commands = vec![Command::LoadSettings];
        if let Some(dir) = &self.dir {
            commands.extend([
                Command::WatchFolder(dir.clone()),
                Command::ListFolder(dir.clone()),
            ]);
        }
        commands.push(Command::RegisterLauncher);
        commands
    }

    /// A folder that cannot be read is reported and leaves the files as they
    /// were; the current image stays, a folder just entered shows the error.
    /// Dot files are dropped unless shown, files on their way to the trash
    /// always, the MOV of a Live Photo too. A current file that vanished from
    /// the folder gives way to the file after it, or the last one, a MOV to
    /// its photo; with no files left the folder's emptiness is shown until a
    /// file appears.
    fn folder_listed(&mut self, dir: &Path, result: Result<Vec<PathBuf>, String>) -> Vec<Command> {
        if self.dir.as_deref() != Some(dir) {
            return Vec::new();
        }
        let files = match result {
            Ok(files) => files,
            Err(message) => {
                if matches!(self.screen, Screen::Listing { .. }) {
                    self.screen = Screen::Error {
                        path: None,
                        message: cannot_read(dir, &message),
                    };
                }
                self.view.folder_error = Some(message);
                return Vec::new();
            }
        };
        self.view.folder_error = None;
        self.all_files = Some(files.clone());
        let mut files: Vec<PathBuf> = files
            .into_iter()
            .filter(|f| (self.dots || !folder::is_dot(f)) && !self.trashing.contains(f))
            .collect();
        self.live = folder::live_photos(&files);
        files.retain(|f| !self.live.values().any(|mov| mov == f));
        let photo = self.current.as_ref().and_then(|c| {
            let mut pairs = self.live.iter();
            pairs
                .find(|(_, mov)| *mov == c)
                .map(|(photo, _)| photo.clone())
        });
        let vanished = self
            .current
            .as_ref()
            .filter(|c| self.files.contains(c) && !files.contains(c))
            .cloned();
        let empty_before = self.current.is_none();
        self.files = files;
        let replacement = match (photo, vanished) {
            (Some(photo), _) => Some(photo),
            (None, Some(gone)) => {
                let after = |f: &&PathBuf| {
                    folder::natural_cmp(&folder::file_name(f), &folder::file_name(&gone)).is_gt()
                };
                self.files.iter().find(after).or(self.files.last()).cloned()
            }
            (None, None) if empty_before => self.files.first().cloned(),
            (None, None) => return self.refresh(),
        };
        self.view.key_line.notice = None;
        match replacement {
            Some(path) => self.go_to(path),
            None => {
                self.current = None;
                self.screen = Screen::Error {
                    path: None,
                    message: format!("No images in {}", dir.display()),
                };
                self.refresh()
            }
        }
    }

    /// Keys of every focus area first, then those of the focused one. The
    /// open settings screen takes every key but quit.
    fn key(&mut self, key: KeyPress) -> Vec<Command> {
        self.view.note = None;
        // The field of the time to jump to takes every key but quit.
        if self.view.jump.is_some() {
            return match (key.key, key.command) {
                (Key::Q, true) => self.quit(),
                (Key::Enter, false) => self.jump(),
                (Key::Escape, false) => {
                    self.view.jump = None;
                    Vec::new()
                }
                _ => Vec::new(),
            };
        }
        // The question about a taken name takes every key but quit.
        if self.view.paste_clash.is_some() {
            return match (key.key, key.command) {
                (Key::Q, true) => self.quit(),
                (Key::Enter, false) => self.answer_clash(ClashChoice::Rename),
                (Key::R, false) => self.answer_clash(ClashChoice::Replace),
                (Key::S | Key::Escape, false) => self.answer_clash(ClashChoice::Skip),
                _ => Vec::new(),
            };
        }
        // The whole collection goes from every screen.
        if key.key == Key::Y && key.shift && !key.command {
            self.empty_collection();
            return Vec::new();
        }
        match self.show {
            Some(ShowKind::Film) => return self.film_key(key),
            Some(ShowKind::Slides) => return self.slides_key(key),
            None => {}
        }
        if self.view.trash_section.is_some() {
            return match (key.key, key.command) {
                (Key::Q, true) => self.quit(),
                (Key::Enter, false) => self.answer_trash_section(true),
                (Key::Escape, false) => self.answer_trash_section(false),
                _ => Vec::new(),
            };
        }
        if self.view.about.is_some() && !self.view.settings_open {
            return match (key.key, key.command) {
                (Key::Q, true) => self.quit(),
                (Key::Escape | Key::F1, false) => {
                    self.close_about();
                    Vec::new()
                }
                _ => Vec::new(),
            };
        }
        if self.view.settings_open {
            match (key.key, key.command) {
                (Key::Q, true) => return self.quit(),
                (Key::Escape | Key::F1, false) if self.view.about.is_some() => self.close_about(),
                (Key::F1, false) => return self.open_about(),
                (Key::S | Key::Escape, false) => {
                    self.view.about = None;
                    self.view.settings_open = false;
                    self.view.key_line.keys =
                        focus_keys(self.view.focus, self.view.dir_column.is_some());
                }
                _ => {}
            }
            return Vec::new();
        }
        // The collection's pane takes every key but quit and the one for the
        // key line while it has the focus.
        if self.view.collection_selected.is_some() && key.key != Key::Question {
            return match (key.key, key.command) {
                (Key::Q, true) => self.quit(),
                (_, true) => Vec::new(),
                _ => self.collection_key(key),
            };
        }
        match (key.key, key.command) {
            (Key::Q, true) => self.quit(),
            (Key::V, false) if key.shift => self.paste_here(),
            (Key::V, false) => self.focus_collection(),
            (Key::S, false) => self.open_settings(),
            (Key::F1, false) => self.open_about(),
            (Key::F, false) if key.shift => self.enter_show(),
            (Key::F, false) => {
                self.view.fullscreen = !self.view.fullscreen;
                vec![Command::SetFullscreen(self.view.fullscreen)]
            }
            (Key::Question, false) => {
                let mut settings = self.view.settings.clone();
                settings.hints_hidden = !settings.hints_hidden;
                self.change_settings(settings)
            }
            (Key::G, false) if key.shift && self.jumpable() => {
                self.open_jump();
                Vec::new()
            }
            (Key::G, false) if self.view.overview.as_ref().is_some_and(|o| o.bin) => Vec::new(),
            (Key::G, false) => self.toggle_overview(),
            (Key::T, false) => self.toggle_bin(),
            (Key::D, false)
                if key.shift && self.view.overview.is_some() && self.view.focus == Focus::Image =>
            {
                self.ask_trash_section();
                Vec::new()
            }
            (Key::C, false) if key.shift && self.view.overview.is_some() => {
                if self.view.focus == Focus::Image {
                    let mut commands = self.collect(Fate::Copy);
                    commands.extend(self.copy_file());
                    commands
                } else {
                    Vec::new()
                }
            }
            (Key::X, false) if key.shift && self.view.overview.is_some() => {
                self.collect(Fate::Move)
            }
            _ if self.view.overview.is_some() && key.command => Vec::new(),
            _ if self.view.overview.is_some() => self.overview_key(key.key),
            (Key::N, false) => self.toggle_column(),
            (Key::B, false) => self.toggle_band(),
            (Key::I, false) => {
                self.toggle_info();
                Vec::new()
            }
            (Key::P, false) => {
                self.toggle_toolbar();
                // The tools draw on a still frame.
                if self.toolbar_open && self.video.as_ref().is_some_and(|v| v.playing) {
                    return self.toggle_play();
                }
                Vec::new()
            }
            (Key::Tab, false) => {
                match self.view.focus {
                    Focus::Dirs => self.set_focus(Focus::Image),
                    // A hidden band is skipped.
                    Focus::Image if self.view.settings.band_hidden => {
                        if self.view.dir_column.is_some() {
                            self.set_focus(Focus::Dirs);
                        }
                    }
                    Focus::Image => self.focus_band(),
                    Focus::Band if self.view.dir_column.is_some() => self.set_focus(Focus::Dirs),
                    Focus::Band => self.set_focus(Focus::Image),
                }
                Vec::new()
            }
            (Key::Z, true) if self.view.focus == Focus::Image => {
                if key.shift {
                    self.redo();
                } else {
                    self.undo();
                }
                Vec::new()
            }
            (Key::Left | Key::Right | Key::Up | Key::Down, false)
                if self.view.focus == Focus::Image && key.shift && !key.alt && self.movable() =>
            {
                self.move_picture(key.key);
                Vec::new()
            }
            (Key::Up | Key::Down, false) if self.view.focus == Focus::Image && key.shift => {
                Vec::new()
            }
            (Key::Left | Key::Right, _)
                if self.view.focus == Focus::Image && (key.command || key.shift || key.alt) =>
            {
                let forward = key.key == Key::Right;
                let step = match (key.alt, key.command) {
                    (true, _) => VideoStep::Frames(1),
                    (false, true) => VideoStep::Seconds(30),
                    (false, false) => VideoStep::Seconds(10),
                };
                self.step_video(if forward { step } else { step.back() })
            }
            (_, true) => Vec::new(),
            (Key::Period, false) if key.shift && self.view.focus == Focus::Dirs => self.keep_dots(),
            (Key::C, false) if key.shift && self.view.focus == Focus::Image => {
                let mut commands = self.collect(Fate::Copy);
                commands.extend(self.copy_file());
                commands
            }
            (Key::X, false) if key.shift && self.view.focus == Focus::Image => {
                self.collect(Fate::Move)
            }
            _ => match self.view.focus {
                Focus::Dirs => self.dir_key(key.key),
                Focus::Image => self.image_key(key.key),
                Focus::Band => self.band_key(key.key),
            },
        }
    }

    /// The settings screen or the About page is over everything else and
    /// takes the keys.
    fn covered(&self) -> bool {
        self.view.settings_open || self.view.about.is_some()
    }

    /// The About page, over the settings screen or, by `F1`, over whatever
    /// shows; its libraries are looked for. It takes every key but quit.
    fn open_about(&mut self) -> Vec<Command> {
        self.view.about = Some(About::default());
        self.view.key_line.keys = if self.view.settings_open {
            ABOUT_KEYS.to_vec()
        } else {
            ABOUT_ALONE_KEYS.to_vec()
        };
        vec![Command::ProbeLibraries]
    }

    /// Back from the About page to the settings screen, or to what `F1`
    /// covered, with the focus it had.
    fn close_about(&mut self) {
        self.view.about = None;
        self.view.key_line.keys = if self.view.settings_open {
            SETTINGS_KEYS.to_vec()
        } else {
            focus_keys(self.view.focus, self.view.dir_column.is_some())
        };
    }

    /// Opens the settings screen, which takes every key but quit.
    fn open_settings(&mut self) -> Vec<Command> {
        self.view.settings_open = true;
        self.view.key_line.keys = SETTINGS_KEYS.to_vec();
        vec![self.read_defaults()]
    }

    /// Reads the default apps, the names of the earlier ones too.
    fn read_defaults(&self) -> Command {
        Command::ReadDefaults {
            known: self
                .view
                .settings
                .earlier_defaults
                .values()
                .cloned()
                .collect(),
        }
    }

    /// Makes pixpixpix the default for the types `names`, remembering the
    /// app it replaces, or the remembered app again. Types without one stay.
    fn set_defaults(&mut self, names: Vec<String>, ours: bool) -> Vec<Command> {
        let Some(defaults) = self.view.defaults.as_ref().filter(|d| !d.read_only) else {
            return Vec::new();
        };
        let mut settings = self.view.settings.clone();
        let mut commands = Vec::new();
        if ours {
            for row in defaults.rows.iter().filter(|r| names.contains(&r.name)) {
                if let Some(current) = row.current.as_ref().filter(|_| !row.ours) {
                    settings
                        .earlier_defaults
                        .insert(row.name.clone(), current.clone());
                }
            }
            commands.push(Command::SetDefaults {
                names,
                app: defaults.ours.clone(),
            });
        } else {
            let mut by_app: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for name in names {
                if let Some(app) = settings.earlier_defaults.get(&name) {
                    by_app.entry(app.clone()).or_default().push(name);
                }
            }
            commands.extend(
                by_app
                    .into_iter()
                    .map(|(app, names)| Command::SetDefaults { names, app }),
            );
        }
        let mut all = self.change_settings(settings);
        all.extend(commands);
        all
    }

    fn set_focus(&mut self, focus: Focus) {
        self.view.focus = focus;
        self.band_highlight = None;
        self.view.key_line.keys = focus_keys(focus, self.view.dir_column.is_some());
    }

    /// `b`: focuses the band, hides it from inside, or shows and focuses it
    /// when hidden; hidden or shown is saved.
    fn toggle_band(&mut self) -> Vec<Command> {
        let mut settings = self.view.settings.clone();
        if settings.band_hidden {
            settings.band_hidden = false;
            let commands = self.change_settings(settings);
            self.focus_band();
            commands
        } else if self.view.focus == Focus::Band {
            settings.band_hidden = true;
            let commands = self.change_settings(settings);
            self.set_focus(Focus::Image);
            commands
        } else {
            self.focus_band();
            Vec::new()
        }
    }

    /// Fits the key hints of the pane keys to what a press does now, showing
    /// or focusing a pane or hiding it, and that of `Tab` to the band being
    /// hidden.
    fn publish_pane_keys(&mut self) {
        let hidden = self.view.settings.band_hidden;
        let focus = self.view.focus;
        let column = self.view.dir_column.is_some();
        let (info, tools) = (self.info.is_some(), self.toolbar_open);
        let keys = &mut self.view.key_line.keys;
        for key in keys.iter_mut() {
            match key.keys {
                "N" if focus == Focus::Dirs => key.action = "hide folders",
                "N" => key.action = "folders",
                "B" if focus == Focus::Band && !hidden => key.action = "hide preloaded files",
                "B" => key.action = "preloaded files",
                "I" if info => key.action = "hide info",
                "I" => key.action = "info",
                "P" if tools => key.action = "hide tools",
                "P" => key.action = "tools",
                "Tab" if hidden && focus == Focus::Image && column => key.action = "folders",
                _ => {}
            }
        }
        if hidden && focus == Focus::Image && !column {
            keys.retain(|k| k.keys != "Tab");
        }
    }

    /// Gives the band the focus, its highlight on the current file.
    fn focus_band(&mut self) {
        if self.view.focus != Focus::Band {
            self.set_focus(Focus::Band);
        }
    }

    /// Keys of the band: the arrows move the highlight, `Enter` shows the
    /// highlighted file like a click and returns to the image view, `Esc`
    /// hides the band as `b` does there, the shown file kept.
    fn band_key(&mut self, key: Key) -> Vec<Command> {
        let index = self.view.band_highlight;
        // A thumb between its place and the trash has no file to go to.
        let free = |i: &usize| self.view.band.get(*i).is_some_and(|t| t.trash.is_none());
        let target = match key {
            Key::Left => index.and_then(|i| (0..i).rev().find(free)),
            Key::Right => {
                index.and_then(|i| (i.saturating_add(1)..self.view.band.len()).find(free))
            }
            Key::Enter => {
                let path = index
                    .and_then(|i| self.view.band.get(i))
                    .filter(|t| t.trash.is_none())
                    .map(|t| t.path.clone());
                let commands = path.map(|p| self.show(p)).unwrap_or_default();
                self.set_focus(Focus::Image);
                return commands;
            }
            // Not that: the band goes, the shown file stays.
            Key::Escape => return self.toggle_band(),
            _ => None,
        };
        if let Some(thumb) = target.and_then(|i| self.view.band.get(i)) {
            self.band_highlight = Some(thumb.path.clone());
        }
        Vec::new()
    }

    /// `n`: opens the column on the current folder, focused, focuses the
    /// open one, or closes it from inside, ending the one-shot actions, and
    /// returns focus to the image view. Nothing to list before the folder is
    /// known.
    fn toggle_column(&mut self) -> Vec<Command> {
        if self.view.dir_column.is_some() && self.view.focus != Focus::Dirs {
            self.set_focus(Focus::Dirs);
            return Vec::new();
        }
        if self.view.dir_column.is_some() {
            let commands = self.reset_one_shot();
            self.view.dir_column = None;
            self.set_focus(Focus::Image);
            return commands;
        }
        if self.dir.is_none() {
            return Vec::new();
        }
        self.column_dirs = None;
        self.subdirs = None;
        self.view.dir_column = Some(DirColumn {
            dir: PathBuf::new(),
            dirs: Vec::new(),
            highlight: None,
            error: None,
        });
        self.set_focus(Focus::Dirs);
        self.sync_column()
    }

    /// Fits the open dir column to the current folder: it lists the folder's
    /// level, the current folder highlighted, listed anew only when the level
    /// changed; and the current folder's subfolders are listed for `Right`.
    fn sync_column(&mut self) -> Vec<Command> {
        let (Some(dir), Some(column)) = (self.dir.clone(), self.view.dir_column.as_mut()) else {
            return Vec::new();
        };
        let mut commands = Vec::new();
        match dir.parent() {
            // The root has no level above; it stands alone.
            None => {
                *column = DirColumn {
                    dir: dir.clone(),
                    dirs: vec![dir.clone()],
                    highlight: Some(0),
                    error: None,
                };
                self.column_dirs = None;
            }
            Some(level) if column.dir != level => {
                *column = DirColumn {
                    dir: level.to_path_buf(),
                    dirs: Vec::new(),
                    highlight: None,
                    error: None,
                };
                self.column_dirs = None;
                commands.push(Command::ListDirs(level.to_path_buf()));
            }
            Some(_) => self.show_column_dirs(),
        }
        if self.subdirs.is_none() {
            commands.push(Command::ListDirs(dir));
        }
        commands
    }

    /// Puts the last listing of the column's level into the column: dot
    /// folders only while shown, the current folder always, and highlighted.
    fn show_column_dirs(&mut self) {
        let (Some(column), Some(listed)) = (self.view.dir_column.as_mut(), &self.column_dirs)
        else {
            return;
        };
        let current = self.dir.as_ref();
        let dirs: Vec<PathBuf> = listed
            .iter()
            .filter(|d| self.dots || !folder::is_dot(d) || Some(*d) == current)
            .cloned()
            .collect();
        column.highlight = dirs.iter().position(|d| Some(d) == current);
        column.dirs = dirs;
        column.error = None;
    }

    /// Takes in a listing of subfolders: of the column's level, or of the
    /// current folder, which `Right` goes into.
    fn dirs_listed(&mut self, dir: &Path, result: Result<Vec<PathBuf>, String>) -> Vec<Command> {
        if self.dir.as_deref() == Some(dir) {
            self.subdirs = result.as_ref().ok().cloned();
            if std::mem::take(&mut self.go_in) {
                return self.column_action(|core| core.dir_key(Key::Right));
            }
        }
        let Some(column) = self
            .view
            .dir_column
            .as_mut()
            .filter(|c| c.dir == dir && self.dir.as_deref() != Some(dir))
        else {
            return Vec::new();
        };
        match result {
            Ok(dirs) => {
                self.column_dirs = Some(dirs);
                self.show_column_dirs();
            }
            Err(message) => {
                column.dirs = Vec::new();
                column.highlight = None;
                column.error = Some(message);
            }
        }
        Vec::new()
    }

    /// Keys of the dir column; leaving the level ends the one-shot actions,
    /// once the folder to go to is chosen with them.
    fn dir_key(&mut self, key: Key) -> Vec<Command> {
        if key == Key::Period {
            self.dots_kept = false;
            let dots = !self.dots;
            return self.set_dots(dots);
        }
        // Back to the main screen, the column closed.
        if key == Key::Escape {
            return self.toggle_column();
        }
        // This folder: on to its pictures, the column kept.
        if key == Key::Enter {
            self.set_focus(Focus::Image);
            return Vec::new();
        }
        let mut commands = self.move_in_column(key);
        if matches!(key, Key::Left | Key::Right | Key::Backspace) {
            commands.extend(self.reset_one_shot());
        }
        commands
    }

    /// Ends the one-shot actions that are not kept: dot entries are hidden
    /// again.
    fn reset_one_shot(&mut self) -> Vec<Command> {
        if self.dots && !self.dots_kept {
            return self.set_dots(false);
        }
        Vec::new()
    }

    /// `Shift`+`.`: dot entries are shown and stay shown in every folder, or
    /// are hidden again.
    fn keep_dots(&mut self) -> Vec<Command> {
        self.dots_kept = !self.dots_kept;
        let dots = self.dots_kept;
        self.set_dots(dots)
    }

    /// Shows or hides dot entries in the column and the current folder.
    fn set_dots(&mut self, dots: bool) -> Vec<Command> {
        self.dots = dots;
        self.show_column_dirs();
        match (self.dir.clone(), self.all_files.clone()) {
            (Some(dir), Some(files)) => self.folder_listed(&dir, Ok(files)),
            _ => Vec::new(),
        }
    }

    /// Up/Down go to the folder above or below the current one, Left to the
    /// parent, Right into the first subfolder.
    fn move_in_column(&mut self, key: Key) -> Vec<Command> {
        let Some(column) = self.view.dir_column.as_ref() else {
            return Vec::new();
        };
        let target = match key {
            Key::Up | Key::Down => {
                let sibling = column.highlight.and_then(|i| {
                    if key == Key::Up {
                        i.checked_sub(1)
                    } else {
                        i.checked_add(1)
                    }
                });
                let Some(sibling) = sibling.and_then(|i| column.dirs.get(i)).cloned() else {
                    return Vec::new();
                };
                return self.go_to_sibling(sibling);
            }
            Key::Left | Key::Backspace => self
                .dir
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_path_buf),
            Key::Right => self.subdirs.as_ref().and_then(|dirs| {
                dirs.iter()
                    .find(|d| self.dots || !folder::is_dot(d))
                    .cloned()
            }),
            _ => None,
        };
        target.map(|dir| self.enter(dir)).unwrap_or_default()
    }

    /// A click on `dir` in the dir column: the column gets the focus and `dir`
    /// becomes the current folder; with `into`, its first subfolder.
    fn folder_clicked(&mut self, dir: PathBuf, into: bool) -> Vec<Command> {
        if self.view.dir_column.is_none() {
            return Vec::new();
        }
        self.set_focus(Focus::Dirs);
        self.column_action(|core| {
            let mut commands = if core.dir.as_ref() == Some(&dir) {
                Vec::new()
            } else {
                core.go_to_sibling(dir)
            };
            if into && core.subdirs.is_none() {
                core.go_in = true;
            } else if into {
                commands.extend(core.dir_key(Key::Right));
            }
            commands
        })
    }

    /// Makes the sibling `dir` the current folder; the level stays, so do its
    /// dot entries.
    fn go_to_sibling(&mut self, dir: PathBuf) -> Vec<Command> {
        let dots = self.dots;
        let commands = self.enter(dir);
        self.dots = dots;
        self.show_column_dirs();
        commands
    }

    /// Makes `dir` the current folder, the dir column following it. Listings
    /// known carry over: the subfolders of the folder left are the level of a
    /// subfolder entered, the level left holds the subfolders of the parent
    /// entered.
    fn enter(&mut self, dir: PathBuf) -> Vec<Command> {
        let left = self.dir.clone();
        let level = self.view.dir_column.as_ref().map(|c| c.dir.clone());
        let (siblings, children) = (self.column_dirs.take(), self.subdirs.take());
        let mut commands = self.switch_folder(dir.clone());
        if left.is_some() && dir.parent() == left.as_deref() {
            if let (Some(column), Some(left)) = (self.view.dir_column.as_mut(), left) {
                column.dir = left;
            }
            self.column_dirs = children;
        } else if Some(&dir) == level.as_ref() {
            self.subdirs = siblings;
        } else if dir.parent() == level.as_deref() {
            self.column_dirs = siblings;
        }
        commands.extend(self.sync_column());
        commands
    }

    /// Makes `dir` the current folder, like a start there: all work of the old
    /// folder is cancelled and dropped, and once it is listed its first file
    /// is shown before any neighbour is decoded.
    fn switch_folder(&mut self, dir: PathBuf) -> Vec<Command> {
        let mut commands: Vec<Command> = std::mem::take(&mut self.decoding)
            .into_iter()
            .filter_map(|path| self.cancel_decode(path))
            .collect();
        self.cache.clear();
        self.files.clear();
        self.live.clear();
        self.all_files = None;
        self.subdirs = None;
        self.go_in = false;
        self.dots &= self.dots_kept;
        self.dir = Some(dir.clone());
        (self.current, self.screen) = (None, Screen::Listing { dir: dir.clone() });
        self.view.key_line.notice = None;
        self.view.folder_error = None;
        commands.extend(self.refresh());
        commands.extend([Command::WatchFolder(dir.clone()), Command::ListFolder(dir)]);
        commands
    }

    fn image_key(&mut self, key: Key) -> Vec<Command> {
        match key {
            // Nothing left to close: the end of the escalation.
            Key::Escape => {
                self.send_cat();
                Vec::new()
            }
            Key::Left => self.step(Step::Previous),
            Key::Right => self.step(Step::Next),
            Key::Up => self.step_inner(Step::Previous),
            Key::Down => self.step_inner(Step::Next),
            Key::Plus => {
                self.zoom_by(KEY_ZOOM_STEP, Points::default());
                Vec::new()
            }
            Key::Minus => {
                self.zoom_by(KEY_ZOOM_STEP.recip(), Points::default());
                Vec::new()
            }
            Key::Num0 => {
                self.view.zoom = Zoom::FIT;
                Vec::new()
            }
            Key::Num1 => {
                self.view.zoom.scale = Scale::Exact(1.0);
                Vec::new()
            }
            Key::O => {
                let path = self.current.clone();
                self.open_externally(path)
            }
            Key::L => {
                self.rotate(Rotation::left);
                Vec::new()
            }
            Key::R => {
                self.rotate(Rotation::right);
                Vec::new()
            }
            Key::Enter => self.write_rotation(),
            Key::D => self.trash(),
            Key::U => self.undo_last(),
            Key::C => self.copy(),
            Key::Space => self.toggle_play(),
            Key::M => self.toggle_mute(),
            Key::A => self.next_track(Kind::Audio),
            Key::J => self.next_track(Kind::Subtitles),
            _ => Vec::new(),
        }
    }

    /// Sends the current file, broken or not, to the trash, with the MOV of
    /// a Live Photo, and shows the next one, or the previous one after the
    /// last, at once. A folder left without
    /// files shows so and opens the dir column, focused. Nothing to trash
    /// before the folder is listed.
    fn trash(&mut self) -> Vec<Command> {
        if self.read_only(self.current.clone()) {
            return Vec::new();
        }
        let (Some(path), Some(dir), Some(listing)) = (
            self.current.clone(),
            self.dir.clone(),
            self.all_files.clone(),
        ) else {
            return Vec::new();
        };
        if !self.files.contains(&path) {
            return Vec::new();
        }
        self.view.trash_error = None;
        let files: Vec<PathBuf> = self.live.get(&path).cloned().into_iter().collect();
        let files = [vec![path], files].concat();
        self.trashing.extend(files.iter().cloned());
        self.trashed.push(files.clone());
        let mut commands: Vec<Command> = files.into_iter().map(Command::Trash).collect();
        // The listing without the file steps on as if the watcher reported it.
        commands.extend(self.folder_listed(&dir, Ok(listing)));
        if self.current.is_none() {
            if self.view.dir_column.is_some() {
                self.set_focus(Focus::Dirs);
            } else {
                commands.extend(self.toggle_column());
            }
        }
        commands
    }

    /// Puts the current image on the clipboard as shown, its pending rotation
    /// and edits included. A file that does not show as an image has nothing
    /// to copy.
    fn copy(&mut self) -> Vec<Command> {
        let Screen::Image { image, .. } = &self.screen else {
            return Vec::new();
        };
        let shapes = self
            .view
            .edits
            .as_ref()
            .map(|e| e.shapes.clone())
            .unwrap_or_default();
        let command = Command::Copy {
            image: image.clone(),
            rotation: self.rotation,
            shapes,
        };
        self.view.key_line.notice = None;
        self.view.copy_error = None;
        vec![command]
    }

    /// `Shift`+`c`: the file shown, or selected in the overview, goes on the
    /// clipboard as a file, unedited.
    pub(super) fn copy_file(&mut self) -> Vec<Command> {
        let path = if self.view.overview.is_some() {
            self.selected_path()
        } else {
            self.current.clone()
        };
        let Some(path) = path else {
            return Vec::new();
        };
        self.view.key_line.notice = None;
        self.view.copy_error = None;
        vec![Command::CopyFile(path)]
    }

    /// A trashed file is gone from the folder and the overview for good. A
    /// file that could not be trashed is back in navigation, and the failure
    /// is shown, after any
    /// other of the same `d`.
    fn trashed(&mut self, path: &Path, result: Result<(), String>) -> Vec<Command> {
        self.trashing.remove(path);
        if let Err(message) = result {
            self.overview_trash_refused(path);
            // Not in the trash, so nothing to put back.
            for files in self.trashed.iter_mut().chain(self.undo_waiting.as_mut()) {
                files.retain(|f| f != path);
            }
            self.trashed.retain(|files| !files.is_empty());
            let before = self.view.trash_error.take();
            let commands = match (self.dir.clone(), self.all_files.clone()) {
                (Some(dir), Some(files)) => self.folder_listed(&dir, Ok(files)),
                _ => Vec::new(),
            };
            self.view.trash_error = Some(match before {
                Some(before) => format!("{before}\n{message}"),
                None => message,
            });
            return [commands, self.undo_arrived(), self.refresh()].concat();
        }
        if let Some(files) = &mut self.all_files {
            files.retain(|f| f != path);
        }
        let mut commands = self.overview_trashed(path);
        // Trashed from the overview: the image view steps on as well.
        if self.files.iter().any(|f| f == path)
            && let (Some(dir), Some(files)) = (self.dir.clone(), self.all_files.clone())
        {
            commands.extend(self.folder_listed(&dir, Ok(files)));
        }
        commands.extend(self.undo_arrived());
        // The band loses the thumb that waited there with its bin.
        commands.extend(self.refresh());
        commands
    }

    /// `u`: the files of the last trashing go back where they were, once
    /// they are all in the trash; on a slow drive that can take a while.
    pub(super) fn undo_trash(&mut self) -> Vec<Command> {
        if self.undo_waiting.is_some() {
            return Vec::new();
        }
        let Some(files) = self.trashed.pop() else {
            return Vec::new();
        };
        self.view.trash_error = None;
        let on_the_way: Vec<PathBuf> = files
            .iter()
            .filter(|f| self.trashing.contains(*f))
            .cloned()
            .collect();
        let arrived: Vec<PathBuf> = files
            .iter()
            .filter(|f| !self.trashing.contains(*f))
            .cloned()
            .collect();
        self.overview_restoring(&arrived);
        self.overview_coming_back(&on_the_way);
        self.undo_waiting = Some(files);
        let mut commands = self.undo_arrived();
        // The band shows what is coming back.
        commands.extend(self.refresh());
        commands
    }

    /// Puts back the trashing `u` waits for once none of its files is on its
    /// way to the trash any more; the ones the trash refused are left out.
    fn undo_arrived(&mut self) -> Vec<Command> {
        let arrived = self
            .undo_waiting
            .as_ref()
            .is_some_and(|files| files.iter().all(|f| !self.trashing.contains(f)));
        match self.undo_waiting.take_if(|_| arrived) {
            Some(files) if !files.is_empty() => {
                self.restoring.extend(files.iter().cloned());
                vec![Command::Restore(files)]
            }
            _ => Vec::new(),
        }
    }

    /// Files are back from the trash: the first shows in its folder, which is
    /// read anew so it is back in navigation. A failure is shown.
    fn restored(&mut self, paths: Vec<PathBuf>, result: Result<(), String>) -> Vec<Command> {
        for path in &paths {
            self.restoring.remove(path);
        }
        if let Err(message) = result {
            self.view.trash_error = Some(message);
            let mut commands = self.overview_not_back(&paths);
            // The empty frame leaves the band.
            commands.extend(self.refresh());
            return commands;
        }
        let Some(first) = paths.first().cloned() else {
            return Vec::new();
        };
        let same_folder = first.parent() == self.dir.as_deref();
        if self.view.overview.is_some() {
            let mut commands = self.overview_restored(&paths);
            if same_folder && let Some(dir) = self.dir.clone() {
                commands.push(Command::ListFolder(dir));
            }
            return commands;
        }
        let mut commands = self.opened(first.clone());
        if same_folder && let Some(dir) = self.dir.clone() {
            commands.push(Command::ListFolder(dir));
        }
        commands
    }

    /// The current file while it shows as an image and no rotation of it is
    /// being written. A video cannot be turned, nor a photo while its video
    /// plays.
    fn rotatable(&self) -> Option<&PathBuf> {
        let Screen::Image { path, .. } = &self.screen else {
            return None;
        };
        (self.writing.as_ref() != Some(path) && !self.plays_video()).then_some(path)
    }

    /// True when `path` lies inside an archive, where nothing changes files;
    /// the key line then says so.
    pub(super) fn read_only(&mut self, path: Option<PathBuf>) -> bool {
        let inside = path.is_some_and(|path| unpack::inside(&path));
        if inside {
            self.view.key_line.notice = Some(Notice::ReadOnly);
        }
        inside
    }

    /// Turns the image on screen only, keeping the image point in the middle
    /// of the viewport there.
    fn rotate(&mut self, turn: fn(Rotation) -> Rotation) {
        if self.rotatable().is_none() {
            return;
        }
        let new = turn(self.rotation);
        let zoom = &mut self.view.zoom;
        let (x, y) = (zoom.center_x, zoom.center_y);
        (zoom.center_x, zoom.center_y) = if new == self.rotation.right() {
            (1.0 - y, x)
        } else {
            (y, 1.0 - x)
        };
        self.rotation = new;
        self.view.rotation_error = None;
    }

    /// Writes the pending rotation into the current file.
    fn write_rotation(&mut self) -> Vec<Command> {
        if self.rotation == Rotation::None {
            return Vec::new();
        }
        let Some(path) = self.rotatable().cloned() else {
            return Vec::new();
        };
        if self.read_only(Some(path.clone())) {
            return Vec::new();
        }
        self.writing = Some(path.clone());
        self.view.rotation_error = None;
        vec![Command::WriteRotation {
            path,
            rotation: self.rotation,
        }]
    }

    /// A written file is decoded again; its pending rotation goes once the
    /// turned pixels arrive, so the image does not flash unturned. A failed
    /// write keeps the rotation pending and says why.
    fn rotation_written(&mut self, path: PathBuf, result: Result<(), String>) -> Vec<Command> {
        let mut commands = Vec::new();
        if result.is_ok() {
            commands.extend(self.overview_rotated(&path));
        }
        match result {
            Ok(()) if self.cache.contains_key(&path) && self.decoding.insert(path.clone()) => {
                commands.push(Command::Decode(path.clone()));
            }
            Ok(()) => {}
            // The message names the file, which may no longer be the current
            // one.
            Err(message) => self.view.rotation_error = Some(message),
        }
        // Without a decode to wait for, the write is over.
        if commands.is_empty() && self.writing.as_ref() == Some(&path) {
            self.writing = None;
        }
        commands
    }

    /// Hands the file, broken or not, to the app the settings name for its
    /// kind, or the system default when that is blank.
    fn open_externally(&mut self, path: Option<PathBuf>) -> Vec<Command> {
        self.view.open_error = None;
        let Some(path) = path else {
            return Vec::new();
        };
        let settings = &self.view.settings;
        let app = if folder::is_video(&path) {
            &settings.video_app
        } else {
            &settings.image_app
        };
        let app = (!app.trim().is_empty()).then(|| app.clone());
        let earlier = associations::type_of(&path)
            .and_then(|t| settings.earlier_defaults.get(t.name))
            .cloned();
        vec![Command::OpenExternally { path, app, earlier }]
    }

    /// The size of the image on screen as shown, if it and the viewport have
    /// a size, so zoom math cannot divide by zero.
    fn zoomable(&self) -> Option<Points> {
        let Screen::Image { image, .. } = &self.view.screen else {
            return None;
        };
        let viewport = self.view.viewport;
        let region = self
            .view
            .crop
            .unwrap_or(Region::whole(image.width, image.height));
        let sized =
            region.width() > 0.0 && region.height() > 0.0 && viewport.x > 0.0 && viewport.y > 0.0;
        sized.then(|| shown_size(region, self.view.rotation))
    }

    /// Multiplies the scale by `factor`, keeping the image point under
    /// `pointer` (from the viewport's centre) where it is.
    fn zoom_by(&mut self, factor: f32, pointer: Points) {
        let Some(size) = self.zoomable() else {
            return;
        };
        let viewport = self.view.viewport;
        let zoom = self.view.zoom;
        let old = zoom.factor(size, viewport);
        let new = (old * factor).clamp(MIN_SCALE, MAX_SCALE);
        let (x, y) = zoom.shown_center(size, viewport);
        // The image pixel under the pointer, as a fraction, moves by the
        // pointer offset seen at the old minus the new scale.
        let shift = |size: f32, offset: f32| offset * (old.recip() - new.recip()) / size;
        self.view.zoom = Zoom {
            scale: Scale::Exact(new),
            center_x: (x + shift(size.x, pointer.x)).clamp(0.0, 1.0),
            center_y: (y + shift(size.y, pointer.y)).clamp(0.0, 1.0),
        };
    }

    /// Whether the picture shown, not a video, is larger than the window, so
    /// that it can be moved.
    fn movable(&self) -> bool {
        let Some(size) = self.zoomable() else {
            return false;
        };
        let viewport = self.view.viewport;
        let scale = self.view.zoom.factor(size, viewport);
        self.view.video.is_none()
            && matches!(self.view.zoom.scale, Scale::Exact(_))
            && (size.x * scale > viewport.x || size.y * scale > viewport.y)
    }

    /// `Shift`+`key`: shows the part of the picture a tenth of the window
    /// further in the arrow's direction.
    fn move_picture(&mut self, key: Key) {
        let viewport = self.view.viewport;
        let (x, y) = (viewport.x / 10.0, viewport.y / 10.0);
        let delta = match key {
            Key::Left => Points { x, y: 0.0 },
            Key::Right => Points { x: -x, y: 0.0 },
            Key::Up => Points { x: 0.0, y },
            _ => Points { x: 0.0, y: -y },
        };
        self.pan(delta);
    }

    /// Moves the image with the pointer; a fitted image does not move.
    fn pan(&mut self, delta: Points) {
        let Some(size) = self.zoomable() else {
            return;
        };
        let zoom = self.view.zoom;
        let Scale::Exact(scale) = zoom.scale else {
            return;
        };
        let (x, y) = zoom.shown_center(size, self.view.viewport);
        let shift = |size: f32, offset: f32| offset / (scale * size);
        let center_x = (x - shift(size.x, delta.x)).clamp(0.0, 1.0);
        let center_y = (y - shift(size.y, delta.y)).clamp(0.0, 1.0);
        self.view.zoom.center_x = center_x;
        self.view.zoom.center_y = center_y;
    }

    /// Moves to the neighbour file in the folder; at the ends it stays and says
    /// so in the key line.
    fn step(&mut self, step: Step) -> Vec<Command> {
        let Some(index) = self
            .current
            .as_ref()
            .and_then(|c| self.files.iter().position(|f| f == c))
        else {
            return Vec::new();
        };
        let (target, notice) = match step {
            Step::Previous => (index.checked_sub(1), Notice::FirstImage),
            Step::Next => (index.checked_add(1), Notice::LastImage),
        };
        let Some(path) = target.and_then(|i| self.files.get(i)).cloned() else {
            self.view.key_line.notice = Some(notice);
            return Vec::new();
        };
        self.view.key_line.notice = None;
        self.go_to(path)
    }

    /// Jumps to a cached file picked in the band, broken or not.
    fn show(&mut self, path: PathBuf) -> Vec<Command> {
        if !self.cache.contains_key(&path) {
            return Vec::new();
        }
        self.view.key_line.notice = None;
        self.go_to(path)
    }

    /// The system asked to open `path`: it shows as if pixpixpix had started
    /// on it, in place of the overview.
    fn opened(&mut self, path: PathBuf) -> Vec<Command> {
        let mut commands = self.close_overview();
        // Before the first frame the folder is not read yet; the file's
        // becomes the one read.
        if let Some(dir) = path.parent().map(Path::to_path_buf)
            && self.first_frame_shown
            && self.dir.as_ref() != Some(&dir)
        {
            commands.extend(if self.view.dir_column.is_some() {
                self.enter(dir)
            } else {
                self.switch_folder(dir)
            });
        }
        self.view.key_line.notice = None;
        commands.extend(self.go_to(path));
        self.set_focus(Focus::Image);
        commands
    }

    /// Makes `path` the current file: a cached one shows at once, otherwise it
    /// shows nothing until its decode arrives.
    fn go_to(&mut self, path: PathBuf) -> Vec<Command> {
        self.current = Some(path.clone());
        self.view.open_error = None;
        self.view.trash_error = None;
        self.view.copy_error = None;
        // The screen shows the file's first image again.
        let mut commands = self.leave_inner(None);
        self.screen = match self.cache.get(&path) {
            Some(result) => screen(&path, result.clone()),
            None => {
                if self.decoding.insert(path.clone()) {
                    commands.push(Command::Decode(path.clone()));
                }
                Screen::Loading { path }
            }
        };
        commands.extend(self.refresh());
        commands
    }

    fn decoded(&mut self, path: PathBuf, result: Result<DecodedImage, String>) -> Vec<Command> {
        if let Some(preview) = self.view.bin_preview.as_mut().filter(|p| p.path == path) {
            preview.image = Some(result);
            return Vec::new();
        }
        // An animation or a multi-image file says so right after this.
        self.animated.remove(&path);
        self.images.remove(&path);
        let mut commands = self.copy_decoded(&path, &result);
        if !self.decoding.remove(&path) {
            return commands;
        }
        let rewritten = self.writing.as_ref() == Some(&path);
        if rewritten {
            self.writing = None;
            if self.current.as_ref() == Some(&path) {
                self.rotation = Rotation::None;
            }
        }
        let waiting = match &self.screen {
            Screen::Loading { path: p } => *p == path,
            Screen::Image { path: p, .. } => rewritten && *p == path,
            _ => false,
        };
        if waiting {
            self.screen = screen(&path, result.clone());
        }
        self.cache.insert(path, result);
        commands.extend(self.refresh());
        commands
    }

    /// Whether the current folder waits for the decode of `path`.
    fn decoding_elsewhere(&self, path: &Path) -> bool {
        self.decoding.contains(path)
    }

    /// The current file and up to `cache_per_side` neighbours on each side, in
    /// folder order; only the current file while the folder is not listed.
    fn window(&self) -> Vec<PathBuf> {
        let Some(current) = &self.current else {
            return Vec::new();
        };
        let Some(index) = self.files.iter().position(|f| f == current) else {
            return vec![current.clone()];
        };
        let first = index.saturating_sub(self.view.settings.cache_per_side);
        let last = index.saturating_add(self.view.settings.cache_per_side);
        let len = last.saturating_sub(first).saturating_add(1);
        self.files.iter().skip(first).take(len).cloned().collect()
    }

    /// The neighbours of the current file, nearest first, next before
    /// previous.
    fn neighbours(&self) -> Vec<PathBuf> {
        let Some(index) = self
            .current
            .as_ref()
            .and_then(|c| self.files.iter().position(|f| f == c))
        else {
            return Vec::new();
        };
        let mut neighbours = Vec::new();
        for distance in 1..=self.view.settings.cache_per_side {
            let next = index.checked_add(distance).and_then(|i| self.files.get(i));
            let previous = index.checked_sub(distance).and_then(|i| self.files.get(i));
            neighbours.extend(next.into_iter().chain(previous).cloned());
        }
        neighbours
    }

    /// Fits cache and decodes to the window around the current file: whatever
    /// left it is dropped or cancelled, and once the current file is on screen
    /// its missing neighbours are asked for.
    fn refresh(&mut self) -> Vec<Command> {
        let window = self.window();
        // A file on its way to the trash keeps its picture for the band.
        self.cache
            .retain(|p, _| window.contains(p) || self.trashing.contains(p));
        let (keep, cancel): (BTreeSet<PathBuf>, BTreeSet<PathBuf>) =
            std::mem::take(&mut self.decoding)
                .into_iter()
                .partition(|p| window.contains(p));
        self.decoding = keep;
        let mut commands: Vec<Command> = cancel
            .into_iter()
            .filter_map(|path| self.cancel_decode(path))
            .collect();
        if !matches!(self.screen, Screen::Loading { .. }) {
            for path in self.neighbours() {
                if !self.cache.contains_key(&path) && self.decoding.insert(path.clone()) {
                    commands.push(Command::Decode(path));
                }
            }
        }
        let thumb = |path: PathBuf, trash: Option<TrashMark>| {
            let cached = self.cache.get(&path);
            Thumb {
                image: cached.and_then(|r| r.as_ref().ok()).cloned(),
                loading: cached.is_none() && trash.is_none(),
                current: self.current.as_ref() == Some(&path),
                path,
                animated: false,
                images: 1,
                video: false,
                motion: None,
                trash,
            }
        };
        let mut band: Vec<Thumb> = window.into_iter().map(|p| thumb(p, None)).collect();
        for (path, mark) in self.between(&band) {
            let name = folder::file_name(&path);
            let at = band
                .iter()
                .position(|t| folder::natural_cmp(&folder::file_name(&t.path), &name).is_gt())
                .unwrap_or(band.len());
            band.insert(at, thumb(path, Some(mark)));
        }
        self.band = band;
        commands
    }

    /// The files of the current folder between their place and the trash
    /// that belong among the thumbs of `band`, each with its mark: on its
    /// way, coming back once it has arrived, or an empty frame while the
    /// trash puts it back. A Live Photo's MOV has no thumb of its own.
    fn between(&self, band: &[Thumb]) -> Vec<(PathBuf, TrashMark)> {
        let (Some(first), Some(last)) = (band.first(), band.last()) else {
            return Vec::new();
        };
        let waiting = self.undo_waiting.as_deref().unwrap_or_default();
        let going = self.trashing.iter().map(|path| {
            let mark = if waiting.contains(path) {
                TrashMark::ComingBack
            } else {
                TrashMark::Going
            };
            (path.clone(), mark)
        });
        let back = self
            .restoring
            .iter()
            .map(|path| (path.clone(), TrashMark::Restoring));
        let marked: Vec<(PathBuf, TrashMark)> = going.chain(back).collect();
        let paths: Vec<PathBuf> = marked.iter().map(|(path, _)| path.clone()).collect();
        let movs = folder::live_photos(&paths);
        // The window reaches the folder's first or last file: nothing is cut
        // off on that side.
        let from_start = self.files.first() == Some(&first.path);
        let to_end = self.files.last() == Some(&last.path);
        let name = |path: &Path| folder::file_name(path);
        marked
            .into_iter()
            .filter(|(path, _)| {
                path.parent() == self.dir.as_deref()
                    && !movs.values().any(|mov| mov == path)
                    && !band.iter().any(|t| t.path == *path)
                    && (from_start || folder::natural_cmp(&name(path), &name(&first.path)).is_gt())
                    && (to_end || folder::natural_cmp(&name(path), &name(&last.path)).is_lt())
            })
            .collect()
    }
}

/// The message for a folder that cannot be read.
fn cannot_read(dir: &Path, message: &str) -> String {
    format!("Cannot read {}: {message}", dir.display())
}

fn screen(path: &Path, result: Result<DecodedImage, String>) -> Screen {
    match result {
        Ok(image) => Screen::Image {
            path: path.to_path_buf(),
            image,
        },
        Err(message) => Screen::Error {
            path: Some(path.to_path_buf()),
            message,
        },
    }
}
