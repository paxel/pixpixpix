//! The eframe glue: runs the core's commands, feeds results and input back as
//! events, and keeps the window state. The first decode starts before the
//! window exists, so decoding and GL context creation overlap.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime};

use crate::associations::{self, Opener};
use crate::awake::Awake;
use crate::clipboard::{self, Clipboard};
use crate::core::{Command, Core, Event, Export, Region, Screen, Shape};
use crate::decode::DecodedImage;
use crate::geometry::{self, Geometry};
use crate::helper;
use crate::rotate::Rotation;
use crate::video::{self, Playback, Report};
use crate::{
    annotate, decode, external, folder, launcher, metadata, motion, paste, rotate, settings,
    startup, thumbnails, trash, ui, unpack, watch,
};

pub const APP_ID: &str = "io.github.paxel.pixpixpix";

/// Set to print the time from launch to the first frame showing an image.
const TIMING_ENV: &str = "PIXPIXPIX_TIMING";

/// Starts the viewer for the first command-line argument.
pub fn run() -> ExitCode {
    if let Some(code) = helper::serve() {
        return code;
    }
    let launched = Instant::now();
    // What was unpacked from archives more than a day ago goes; the start
    // does not wait for it.
    std::thread::spawn(|| {
        unpack::clear_old(&unpack::temp_dir(), SystemTime::now(), unpack::KEPT);
    });
    let arg = std::env::args_os().nth(1).map(PathBuf::from);
    let cwd = std::env::current_dir().unwrap_or_default();
    let start = startup::resolve(arg.as_deref(), &cwd);

    let ctx = egui::Context::default();
    let (events, inbox) = channel();
    #[cfg(target_os = "macos")]
    crate::macos::open_files(events.clone(), ctx.clone());
    let (mut core, mut commands) = Core::start(start);
    // The random choices differ from start to start.
    let seed = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    commands.extend(core.handle(Event::Seed(u64::try_from(seed).unwrap_or(0))));
    let mut worker = Worker {
        ctx: ctx.clone(),
        events,
        decodes: HashMap::new(),
        watcher: None,
        frames: None,
        inner: None,
        settings_path: settings::default_path(),
        copier: None,
        playback: None,
        scan: None,
        thumbnails: HashMap::new(),
        thumbnailer: None,
        awake: Awake::default(),
    };
    for command in &commands {
        worker.spawn(command);
    }

    let geometry_path = geometry::default_path();
    let saved = geometry_path.as_deref().and_then(geometry::load);
    let mut viewport = egui::ViewportBuilder::default()
        .with_app_id(APP_ID)
        .with_title(title(core.view()))
        .with_inner_size(saved.map_or([1200.0, 800.0], |g| [g.width, g.height]));
    if let Some(Geometry {
        x: Some(x),
        y: Some(y),
        ..
    }) = saved
    {
        viewport = viewport.with_position([x, y]);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let app = App {
        core,
        worker,
        inbox,
        textures: ui::Textures::default(),
        launched,
        first_frame_drawn: false,
        geometry: saved,
        geometry_path,
    };
    let result = eframe::run_native_ext(
        "pixpixpix",
        options,
        Some(ctx),
        Box::new(|_cc| Ok(Box::new(app))),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("pixpixpix: {e}");
            ExitCode::FAILURE
        }
    }
}

fn title(view: &crate::core::View) -> String {
    let path = match &view.screen {
        Screen::Loading { path } | Screen::Image { path, .. } => Some(path),
        Screen::Listing { dir } => Some(dir),
        Screen::Error { path, .. } => path.as_ref(),
    };
    match path {
        Some(p) => format!("{} — pixpixpix", folder::file_name(p)),
        None => "pixpixpix".to_owned(),
    }
}

/// Runs background work for commands and reports back as events.
struct Worker {
    ctx: egui::Context,
    events: Sender<Event>,
    /// Cancellation tokens of the decodes still running.
    decodes: HashMap<PathBuf, Arc<AtomicBool>>,
    /// Watches the current folder while it is kept.
    watcher: Option<notify::RecommendedWatcher>,
    /// Cancellation token of the running frames decode.
    frames: Option<Arc<AtomicBool>>,
    /// Cancellation token of the running decode of an inner image.
    inner: Option<Arc<AtomicBool>>,
    /// Where the settings file lives; absent without a config directory.
    settings_path: Option<PathBuf>,
    /// Hands copies to the clipboard thread, started on the first copy.
    copier: Option<Sender<CopyJob>>,
    /// The video playing or paused; dropping it stops it.
    playback: Option<Playback>,
    /// Keeps the screen awake while asked to.
    awake: Awake,
    /// Cancellation token of the running overview scan.
    scan: Option<Arc<AtomicBool>>,
    /// Sizes and cancellation tokens of the thumbnail decodes still running.
    thumbnails: HashMap<PathBuf, (u32, Arc<AtomicBool>)>,
    /// Hands thumbnail decodes to their threads, started on the first one.
    thumbnailer: Option<Sender<ThumbnailJob>>,
}

/// One thumbnail to decode, its size and its cancellation token.
type ThumbnailJob = (PathBuf, u32, Arc<AtomicBool>);

/// How many threads decode thumbnails.
const THUMBNAIL_THREADS: usize = 4;

/// One copy to the clipboard.
enum CopyJob {
    /// One `c`: the pixels as shown.
    Shown(DecodedImage, Rotation, Vec<Shape>),
    /// The collected files, to be moved by the paste or copied.
    Files(Vec<PathBuf>, bool),
    /// The pixels of an export, without a file.
    Export(DecodedImage, Rotation, Vec<Shape>, Region, Export),
    /// Only these pixels, without a file.
    Pixels(DecodedImage),
    /// Text, an error report.
    Text(String),
}

/// The metadata of the file at `path`, of a video with what mpv tells. A
/// file inside an archive is read from its copy in the temporary folder,
/// whose date is not the file's and is left out.
fn read_metadata(path: &Path) -> Result<metadata::Metadata, String> {
    let real = unpack::real(path)?;
    let mut read = metadata::read(&real)?;
    if real != path {
        read.file.retain(|field| field.label != "Modified");
    }
    if folder::is_video(path) {
        read.file.extend(video::info(&real));
    }
    Ok(read)
}

/// The longest side of the thumbnails in the collection's pane.
const COLLECTED_SIZE: u32 = 128;

/// Why there is no settings file to read or write.
const NO_CONFIG_DIR: &str = "No configuration directory found";

impl Worker {
    /// Starts the background part of `command`; commands for the window itself
    /// are handled by the app.
    fn spawn(&mut self, command: &Command) {
        match command {
            Command::Decode(path) => {
                let cancel = Arc::new(AtomicBool::new(false));
                self.decodes.insert(path.clone(), Arc::clone(&cancel));
                let path = path.clone();
                self.run_all(move || {
                    let result = decode::decode_first_frame(&path, &cancel)?;
                    let animated = matches!(&result, Ok(first) if first.animated);
                    let images = result.as_ref().map_or(1, |first| first.images);
                    let result = result.map(|first| first.image);
                    let mut events = vec![Event::Decoded {
                        path: path.clone(),
                        result,
                    }];
                    if animated {
                        events.push(Event::Animated(path.clone()));
                    }
                    if images > 1 {
                        events.push(Event::Images {
                            path,
                            count: images,
                        });
                    }
                    Some(events)
                });
            }
            Command::DecodeFrames(path) => {
                let cancel = Arc::new(AtomicBool::new(false));
                if let Some(old) = self.frames.replace(Arc::clone(&cancel)) {
                    old.store(true, Ordering::Relaxed);
                }
                let path = path.clone();
                self.run(move || {
                    let result = decode::decode_frames(&path, &cancel)?;
                    Some(Event::FramesDecoded { path, result })
                });
            }
            Command::CancelFrames => {
                if let Some(cancel) = self.frames.take() {
                    cancel.store(true, Ordering::Relaxed);
                }
            }
            Command::DecodeInner { path, index } => {
                let cancel = Arc::new(AtomicBool::new(false));
                if let Some(old) = self.inner.replace(Arc::clone(&cancel)) {
                    old.store(true, Ordering::Relaxed);
                }
                let (path, index) = (path.clone(), *index);
                self.run(move || {
                    let result = decode::decode_inner(&path, index, &cancel)?;
                    Some(Event::InnerDecoded {
                        path,
                        index,
                        result,
                    })
                });
            }
            Command::CancelInner => {
                if let Some(cancel) = self.inner.take() {
                    cancel.store(true, Ordering::Relaxed);
                }
            }
            Command::CancelDecode(path) => {
                if let Some(cancel) = self.decodes.remove(path) {
                    cancel.store(true, Ordering::Relaxed);
                }
            }
            Command::ListFolder(dir) => {
                let dir = dir.clone();
                self.run(move || {
                    let result = folder::list_media(&dir, true).map_err(|e| e.to_string());
                    Some(Event::FolderListed { dir, result })
                });
            }
            Command::ListDirs(dir) => {
                let dir = dir.clone();
                self.run_all(move || {
                    let result = folder::list_dirs(&dir, true).map_err(|e| e.to_string());
                    // An archive inside an archive would be unpacked to
                    // tell; it says so when entered.
                    let archives = result
                        .iter()
                        .flatten()
                        .filter(|path| !unpack::inside(path) && unpack::is_protected(path))
                        .cloned()
                        .collect();
                    Some(vec![
                        Event::ArchivesProtected {
                            dir: dir.clone(),
                            archives,
                        },
                        Event::DirsListed { dir, result },
                    ])
                });
            }
            Command::WatchFolder(dir) => {
                // Dropping the old watcher stops it.
                self.watcher = None;
                let events = self.events.clone();
                let ctx = self.ctx.clone();
                let watched = dir.clone();
                let watcher = watch::watch(dir, move |result| {
                    let dir = watched.clone();
                    // The app may already be gone; nothing to report to then.
                    let _ = events.send(Event::FolderListed { dir, result });
                    ctx.request_repaint();
                });
                match watcher {
                    Ok(watcher) => self.watcher = Some(watcher),
                    // Browsing works without it, only changes go unnoticed.
                    Err(e) => eprintln!("pixpixpix: cannot watch {}: {e}", dir.display()),
                }
            }
            Command::LoadSettings => {
                let path = self.settings_path.clone();
                self.run(move || {
                    let result = match path {
                        Some(path) => settings::load(&path),
                        None => Err(NO_CONFIG_DIR.to_owned()),
                    };
                    Some(Event::SettingsLoaded(result))
                });
            }
            // Linux only: elsewhere the desktop finds apps without an entry.
            Command::RegisterLauncher => {
                if cfg!(target_os = "linux") {
                    std::thread::spawn(launcher::register);
                }
            }
            // Written right away, so writes cannot overtake each other; the
            // file is a few bytes.
            Command::SaveSettings(values) => {
                let result = match &self.settings_path {
                    Some(path) => settings::save(path, values),
                    None => Err(NO_CONFIG_DIR.to_owned()),
                };
                // The app may already be gone; nothing to report to then.
                let _ = self.events.send(Event::SettingsSaved(result));
                self.ctx.request_repaint();
            }
            Command::OpenExternally { path, app, earlier } => {
                let events = self.events.clone();
                let ctx = self.ctx.clone();
                let (path, app, earlier) = (path.clone(), app.clone(), earlier.clone());
                // Asking the system for the default app takes a moment.
                self.run(move || {
                    // A file inside an archive is handed over as its copy
                    // in the temporary folder.
                    let path = match unpack::real(&path) {
                        Ok(path) => path,
                        Err(error) => return Some(Event::OpenFailed(error)),
                    };
                    let exited = move |result: Result<(), String>| {
                        if let Err(message) = result {
                            // The app may already be gone; nothing to report to then.
                            let _ = events.send(Event::OpenFailed(message));
                            ctx.request_repaint();
                        }
                    };
                    let command = match app {
                        Some(app) => Ok(external::command(&path, Some(&app))),
                        None => default_opener(&path, earlier.as_deref()),
                    };
                    let started = command.and_then(|command| external::launch(command, exited));
                    started.err().map(Event::OpenFailed)
                });
            }
            Command::ReadDefaults { known } => {
                let known = known.clone();
                self.run(move || {
                    let backend = associations::system();
                    Some(Event::DefaultsRead(associations::read(&*backend, &known)))
                });
            }
            Command::SetDefaults { names, app } => {
                let (names, app) = (names.clone(), app.clone());
                self.run(move || {
                    let backend = associations::system();
                    Some(Event::DefaultsSet(associations::set(
                        &*backend, &names, &app,
                    )))
                });
            }
            Command::WriteRotation { path, rotation } => {
                let (path, rotation) = (path.clone(), *rotation);
                self.run(move || {
                    let result = rotate::write(&path, rotation);
                    Some(Event::RotationWritten { path, result })
                });
            }
            Command::SaveEdits {
                source,
                image,
                rotation,
                shapes,
                target,
            } => {
                let (source, image, rotation) = (source.clone(), image.clone(), *rotation);
                let (shapes, target) = (shapes.clone(), target.clone());
                self.run(move || {
                    let result = annotate::save(&source, &image, rotation, &shapes, &target);
                    Some(Event::EditsSaved { target, result })
                });
            }
            Command::ListBin => {
                self.run(|| Some(Event::BinListed(trash::list())));
            }
            Command::RestoreFromBin(item) => {
                let item = item.clone();
                self.run(move || {
                    let result = trash::restore_item(&item);
                    Some(Event::BinRestored {
                        file: item.file,
                        result,
                    })
                });
            }
            Command::Restore(paths) => {
                let paths = paths.clone();
                self.run(move || {
                    let result = trash::restore(&paths);
                    Some(Event::Restored { paths, result })
                });
            }
            Command::Trash(path) => {
                let path = path.clone();
                self.run(move || {
                    let result = trash::move_to_trash(&path);
                    Some(Event::Trashed { path, result })
                });
            }
            Command::Copy {
                image,
                rotation,
                shapes,
            } => {
                let job = CopyJob::Shown(image.clone(), *rotation, shapes.clone());
                if self.copier().send(job).is_err() {
                    // The app may already be gone; nothing to report to then.
                    let _ = self.events.send(Event::Copied(Err(
                        "Cannot copy: the clipboard stopped".to_owned(),
                    )));
                }
            }
            Command::CopyFiles { paths, cut } => {
                let job = CopyJob::Files(paths.clone(), *cut);
                if self.copier().send(job).is_err() {
                    // The app may already be gone; nothing to report to then.
                    let _ = self.events.send(Event::Copied(Err(
                        "Cannot copy: the clipboard stopped".to_owned(),
                    )));
                }
            }
            Command::Export {
                source,
                image,
                rotation,
                shapes,
                area,
                export,
                target,
            } => {
                let (source, image, rotation) = (source.clone(), image.clone(), *rotation);
                let (shapes, area, export, target) =
                    (shapes.clone(), *area, *export, target.clone());
                self.run(move || {
                    let result = annotate::save_export(
                        &source, &image, rotation, &shapes, area, &export, &target,
                    );
                    Some(Event::EditsSaved { target, result })
                });
            }
            Command::CopyExport {
                image,
                rotation,
                shapes,
                area,
                export,
            } => {
                let job = CopyJob::Export(image.clone(), *rotation, shapes.clone(), *area, *export);
                if self.copier().send(job).is_err() {
                    // The app may already be gone; nothing to report to then.
                    let _ = self.events.send(Event::Copied(Err(
                        "Cannot copy: the clipboard stopped".to_owned(),
                    )));
                }
            }
            Command::PlayVideo {
                path,
                muted,
                paused,
            } => {
                let events = self.events.clone();
                let ctx = self.ctx.clone();
                let played = path.clone();
                // The old player stops before the new one starts.
                self.playback = None;
                let report = move |report| {
                    let path = played.clone();
                    let event = match report {
                        Report::Frame(image, position) => Event::VideoFrame {
                            path,
                            image,
                            position,
                        },
                        Report::Ended => Event::VideoEnded(path),
                        Report::Seeked => Event::VideoSeeked(path),
                        Report::Paused => Event::VideoPaused(path),
                        Report::Failed(message) => Event::VideoFailed { path, message },
                        Report::Note(text) => Event::VideoNote { path, text },
                        Report::Length(length) => Event::VideoLength { path, length },
                    };
                    // The app may already be gone; nothing to report to then.
                    let _ = events.send(event);
                    ctx.request_repaint();
                };
                // A file inside an archive plays from its copy in the
                // temporary folder, unpacked when its first frame was read.
                match unpack::real(path) {
                    Ok(real) => {
                        self.playback = Some(Playback::start(real, *muted, *paused, report));
                    }
                    Err(error) => report(Report::Failed(error)),
                }
            }
            Command::PauseVideo => {
                if let Some(playback) = &self.playback {
                    playback.pause();
                }
            }
            Command::ResumeVideo => {
                if let Some(playback) = &self.playback {
                    playback.resume();
                }
            }
            Command::MuteVideo(muted) => {
                if let Some(playback) = &self.playback {
                    playback.mute(*muted);
                }
            }
            Command::NextTrack(kind) => {
                if let Some(playback) = &self.playback {
                    playback.next_track(*kind);
                }
            }
            Command::SeekVideo(step) => {
                if let Some(playback) = &self.playback {
                    playback.seek(*step);
                }
            }
            Command::StopVideo => self.playback = None,
            Command::FindMotion(path) => {
                let path = path.clone();
                self.run(move || {
                    // A file that cannot be read is no Motion Photo to show.
                    let found = motion::find(&path).ok().flatten();
                    found.map(|_| Event::MotionPhoto(path))
                });
            }
            Command::ScanOverview { scan, root, dots } => {
                let cancel = Arc::new(AtomicBool::new(false));
                if let Some(old) = self.scan.replace(Arc::clone(&cancel)) {
                    old.store(true, Ordering::Relaxed);
                }
                let (scan, root, dots) = (*scan, root.clone(), *dots);
                let events = self.events.clone();
                let ctx = self.ctx.clone();
                // Each folder is reported as soon as it is found.
                std::thread::spawn(move || {
                    let send = |event| {
                        // The app may already be gone; nothing to report to then.
                        let _ = events.send(event);
                        ctx.request_repaint();
                    };
                    let finished = folder::scan(&root, dots, &cancel, |dir, files| {
                        send(Event::OverviewSection { scan, dir, files });
                    });
                    if finished {
                        send(Event::OverviewScanned(scan));
                    }
                });
            }
            Command::Paste { items, dir, clash } => {
                let (items, dir, clash) = (items.clone(), dir.clone(), *clash);
                // Copying takes its time.
                self.run(move || {
                    let outcomes = items
                        .into_iter()
                        .map(|(path, fate)| {
                            let outcome = paste::paste(&path, fate, &dir, clash);
                            (path, outcome)
                        })
                        .collect();
                    Some(Event::Pasted { dir, outcomes })
                });
            }
            Command::UndoPaste(landed) => {
                let landed = landed.clone();
                self.run(move || {
                    let results = landed
                        .into_iter()
                        .map(|landed| {
                            let result = paste::undo(&landed);
                            (landed, result)
                        })
                        .collect();
                    Some(Event::PasteUndone(results))
                });
            }
            Command::DecodeCollected(path) => {
                let path = path.clone();
                self.run(move || {
                    let shared = thumbnails::default_root();
                    let own = thumbnails::archive_root();
                    let result = thumbnails::thumbnail_of(
                        shared.as_deref(),
                        own.as_deref(),
                        &path,
                        COLLECTED_SIZE,
                        &AtomicBool::new(false),
                    )?;
                    Some(Event::CollectedDecoded { path, result })
                });
            }
            Command::CheckCollected(paths) => {
                let paths = paths.clone();
                self.run(move || {
                    // Of a file inside an archive, the archive tells.
                    let there = |path: &PathBuf| unpack::on_disk(path).is_some() || path.exists();
                    let gone: Vec<PathBuf> = paths.into_iter().filter(|p| !there(p)).collect();
                    (!gone.is_empty()).then_some(Event::CollectedGone(gone))
                });
            }
            Command::ScanSection { scan, dir, dots } => {
                let (scan, dir, dots) = (*scan, dir.clone(), *dots);
                // Unpacking the archive takes its time.
                self.run(move || {
                    let mut found = Vec::new();
                    folder::scan(&dir, dots, &AtomicBool::new(false), |dir, files| {
                        found.push((dir, files));
                    });
                    Some(Event::SectionFilled { scan, dir, found })
                });
            }
            Command::CancelScan => {
                if let Some(cancel) = self.scan.take() {
                    cancel.store(true, Ordering::Relaxed);
                }
            }
            Command::DecodeThumbnail { path, size } => {
                let cancel = Arc::new(AtomicBool::new(false));
                self.thumbnails
                    .insert(path.clone(), (*size, Arc::clone(&cancel)));
                // The threads are gone only with the app.
                let _ = self.thumbnailer().send((path.clone(), *size, cancel));
            }
            Command::CancelThumbnail(path) => {
                if let Some((_, cancel)) = self.thumbnails.remove(path) {
                    cancel.store(true, Ordering::Relaxed);
                }
            }
            Command::ReadMetadata(path) => {
                let path = path.clone();
                self.run(move || {
                    let result = read_metadata(&path);
                    Some(Event::MetadataRead { path, result })
                });
            }
            Command::WriteDate { path, date } => {
                let (path, date) = (path.clone(), date.clone());
                self.run(move || {
                    let result = metadata::write_date(&path, &date);
                    Some(Event::DateWritten { path, result })
                });
            }
            Command::RemoveMetadata {
                source,
                strip,
                target,
            } => {
                let (source, strip, target) = (source.clone(), *strip, target.clone());
                self.run(move || {
                    let result = metadata::strip(&source, strip, &target);
                    Some(Event::EditsSaved { target, result })
                });
            }
            Command::CopyPixels(image) => {
                if self.copier().send(CopyJob::Pixels(image.clone())).is_err() {
                    // The app may already be gone; nothing to report to then.
                    let _ = self.events.send(Event::Copied(Err(
                        "Cannot copy: the clipboard stopped".to_owned(),
                    )));
                }
            }
            Command::ProbeLibraries => {
                self.run(|| Some(Event::LibrariesProbed(crate::libraries::probe())));
            }
            Command::CopyText(text) => {
                if self.copier().send(CopyJob::Text(text.clone())).is_err() {
                    // The app may already be gone; nothing to report to then.
                    let _ = self.events.send(Event::Copied(Err(
                        "Cannot copy: the clipboard stopped".to_owned(),
                    )));
                }
            }
            Command::CopyReport { message, path } => {
                let text = crate::report::report(message, path.as_deref());
                if self.copier().send(CopyJob::Text(text)).is_err() {
                    // The app may already be gone; nothing to report to then.
                    let _ = self.events.send(Event::Copied(Err(
                        "Cannot copy: the clipboard stopped".to_owned(),
                    )));
                }
            }
            Command::StayAwake(on) => self.awake.set(*on),
            Command::SetFullscreen(_) | Command::Quit | Command::KeepOpen => {}
        }
    }

    /// The clipboard thread, started on the first copy. One thread copies in
    /// the order of the keys and keeps the clipboard served while the app
    /// runs.
    fn copier(&mut self) -> &Sender<CopyJob> {
        self.copier.get_or_insert_with(|| {
            let (jobs, inbox) = channel::<CopyJob>();
            let events = self.events.clone();
            let ctx = self.ctx.clone();
            std::thread::spawn(move || {
                let mut clipboard = Clipboard::default();
                for job in inbox {
                    let result = match job {
                        CopyJob::Shown(image, rotation, shapes) => {
                            annotate::render(&image, &shapes)
                                .and_then(|image| clipboard::turned(&image, rotation))
                                .and_then(|image| clipboard.copy_pixels(&image))
                        }
                        // Of a file inside an archive, the copy in the
                        // temporary folder.
                        CopyJob::Files(paths, cut) => paths
                            .iter()
                            .map(|path| unpack::real(path))
                            .collect::<Result<Vec<PathBuf>, String>>()
                            .and_then(|paths| clipboard.copy_files(&paths, cut)),
                        CopyJob::Export(image, rotation, shapes, area, export) => {
                            annotate::exported(&image, rotation, &shapes, area, &export)
                                .and_then(|image| clipboard.copy_pixels(&image))
                        }
                        CopyJob::Pixels(image) => clipboard.copy_pixels(&image),
                        CopyJob::Text(text) => clipboard.copy_text(&text),
                    };
                    // The app may already be gone; nothing to report to then.
                    let _ = events.send(Event::Copied(result));
                    ctx.request_repaint();
                }
            });
            jobs
        })
    }

    /// The thumbnail threads, started on the first thumbnail. However fast
    /// the overview scrolls, no more than these decode at once; a job
    /// cancelled while waiting is skipped. Thumbnails come from and go to
    /// the thumbnail cache.
    fn thumbnailer(&mut self) -> &Sender<ThumbnailJob> {
        self.thumbnailer.get_or_insert_with(|| {
            let (jobs, inbox) = channel::<ThumbnailJob>();
            let inbox = Arc::new(Mutex::new(inbox));
            let cache = thumbnails::default_root();
            let own = thumbnails::archive_root();
            for _ in 0..THUMBNAIL_THREADS {
                let inbox = Arc::clone(&inbox);
                let cache = cache.clone();
                let own = own.clone();
                let events = self.events.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    loop {
                        // The lock is held only while waiting for a job.
                        let job = match inbox.lock() {
                            Ok(inbox) => inbox.recv(),
                            Err(_) => return,
                        };
                        let Ok((path, size, cancel)) = job else {
                            return;
                        };
                        let Some(result) = thumbnails::thumbnail_of(
                            cache.as_deref(),
                            own.as_deref(),
                            &path,
                            size,
                            &cancel,
                        ) else {
                            continue;
                        };
                        // The app may already be gone; nothing to report to then.
                        let _ = events.send(Event::ThumbnailDecoded { path, size, result });
                        ctx.request_repaint();
                    }
                });
            }
            jobs
        })
    }

    /// Forgets the token of a decode or thumbnail that reported back.
    fn finished(&mut self, event: &Event) {
        match event {
            Event::Decoded { path, .. } => {
                self.decodes.remove(path);
            }
            // A late thumbnail of an earlier size leaves the newer job's token.
            Event::ThumbnailDecoded { path, size, .. }
                if self.thumbnails.get(path).is_some_and(|(s, _)| s == size) =>
            {
                self.thumbnails.remove(path);
            }
            _ => {}
        }
    }

    /// Runs `job` on its own thread and sends its event back, if it has one.
    fn run(&self, job: impl FnOnce() -> Option<Event> + Send + 'static) {
        self.run_all(move || job().map(|event| vec![event]));
    }

    /// Runs `job` on its own thread and sends its events back in order, if
    /// it has any.
    fn run_all(&self, job: impl FnOnce() -> Option<Vec<Event>> + Send + 'static) {
        let events = self.events.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let Some(sent) = job() else {
                return;
            };
            for event in sent {
                // The app may already be gone; nothing to report to then.
                let _ = events.send(event);
            }
            ctx.request_repaint();
        });
    }
}

struct App {
    core: Core,
    worker: Worker,
    inbox: Receiver<Event>,
    textures: ui::Textures,
    launched: Instant,
    first_frame_drawn: bool,
    geometry: Option<Geometry>,
    geometry_path: Option<PathBuf>,
}

impl App {
    fn dispatch(&mut self, ctx: &egui::Context, event: Event) {
        let title_before = title(self.core.view());
        self.worker.finished(&event);
        for command in self.core.handle(event) {
            match command {
                Command::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Command::KeepOpen => ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose),
                Command::SetFullscreen(on) => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
                }
                Command::Decode(_)
                | Command::CancelDecode(_)
                | Command::ListFolder(_)
                | Command::WatchFolder(_)
                | Command::ListDirs(_)
                | Command::LoadSettings
                | Command::RegisterLauncher
                | Command::SaveSettings(_)
                | Command::OpenExternally { .. }
                | Command::WriteRotation { .. }
                | Command::Trash(_)
                | Command::Restore(_)
                | Command::ListBin
                | Command::RestoreFromBin(_)
                | Command::Copy { .. }
                | Command::SaveEdits { .. }
                | Command::Export { .. }
                | Command::CopyExport { .. }
                | Command::CopyReport { .. }
                | Command::CopyFiles { .. }
                | Command::CopyText(_)
                | Command::ProbeLibraries
                | Command::ReadDefaults { .. }
                | Command::SetDefaults { .. }
                | Command::DecodeFrames(_)
                | Command::CancelFrames
                | Command::DecodeInner { .. }
                | Command::CancelInner
                | Command::PlayVideo { .. }
                | Command::PauseVideo
                | Command::ResumeVideo
                | Command::MuteVideo(_)
                | Command::NextTrack(_)
                | Command::StayAwake(_)
                | Command::SeekVideo(_)
                | Command::StopVideo
                | Command::FindMotion(_)
                | Command::ScanOverview { .. }
                | Command::ScanSection { .. }
                | Command::CheckCollected(_)
                | Command::DecodeCollected(_)
                | Command::Paste { .. }
                | Command::UndoPaste(_)
                | Command::CancelScan
                | Command::DecodeThumbnail { .. }
                | Command::CancelThumbnail(_)
                | Command::ReadMetadata(_)
                | Command::WriteDate { .. }
                | Command::RemoveMetadata { .. }
                | Command::CopyPixels(_) => {
                    self.worker.spawn(&command);
                }
            }
        }
        let title_after = title(self.core.view());
        if title_after != title_before {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title_after));
        }
    }

    fn remember_geometry(&mut self, ctx: &egui::Context) {
        // Movie mode fills the screen too, whatever `f` made the window.
        if self.core.view().fullscreen || self.core.view().show.is_some() {
            return;
        }
        let (inner, outer) = ctx.input(|i| (i.viewport().inner_rect, i.viewport().outer_rect));
        let size = inner.map_or_else(|| ctx.content_rect().size(), |r| r.size());
        let position = outer.map(|r| r.min);
        self.geometry = Some(Geometry {
            width: size.x,
            height: size.y,
            x: position.map(|p| p.x),
            y: position.map(|p| p.y),
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.first_frame_drawn && !self.core.first_frame_shown() {
            if std::env::var_os(TIMING_ENV).is_some() {
                eprintln!(
                    "pixpixpix: first frame after {} ms",
                    self.launched.elapsed().as_millis()
                );
            }
            self.dispatch(&ctx, Event::FirstFrameShown);
            set_window_icon(ctx.clone());
            // After the launch: the window toolkit sets up its own menu then.
            #[cfg(target_os = "macos")]
            crate::macos::install_menu(self.worker.events.clone(), ctx.clone());
        }
        while let Ok(event) = self.inbox.try_recv() {
            self.dispatch(&ctx, event);
        }
        // Not from `ui::show`: its events ask for another frame at once.
        if self.core.view().next_frame_in.is_some() || self.core.view().cat.is_some() {
            self.dispatch(&ctx, Event::Tick(Instant::now()));
        }
        for event in ui::input_events(&ctx) {
            self.dispatch(&ctx, event);
        }
        let clicks = ui::show(ui, self.core.view(), &mut self.textures);
        if !clicks.is_empty() {
            ctx.request_repaint();
        }
        for event in clicks {
            self.dispatch(&ctx, event);
        }
        if !self.first_frame_drawn && !matches!(self.core.view().screen, Screen::Loading { .. }) {
            self.first_frame_drawn = true;
            ctx.request_repaint();
        }
        self.remember_geometry(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let (Some(path), Some(geometry)) = (&self.geometry_path, &self.geometry) {
            // Losing the window size is not worth an error at exit.
            let _ = geometry::save(path, geometry);
        }
    }
}

/// The command that opens `path` without an app named in the settings: the
/// system default, or `earlier` while pixpixpix is the default.
fn default_opener(path: &Path, earlier: Option<&str>) -> Result<std::process::Command, String> {
    let backend = associations::system();
    let Some(file_type) = associations::type_of(path) else {
        return Ok(external::command(path, None));
    };
    let default = file_type
        .ids()
        .first()
        .and_then(|id| backend.default_for(id));
    match associations::opener(default.as_deref(), &backend.ours(), earlier) {
        Opener::System => Ok(external::command(path, None)),
        Opener::Earlier(app) => backend.open_with(&app, path),
        Opener::None => Err(format!(
            "pixpixpix is the default app for {}, and no other app is known: name one in the settings",
            file_type.name
        )),
    }
}

/// Gives the window the app's icon, decoded on a thread of its own: only
/// after the first frame, which it must not delay. Wayland desktops take the
/// icon from the launcher entry instead.
fn set_window_icon(ctx: egui::Context) {
    std::thread::spawn(move || {
        let png = include_bytes!("../assets/icon/icon_256.png");
        let Ok(icon) = image::load_from_memory_with_format(png, image::ImageFormat::Png) else {
            return;
        };
        let icon = icon.to_rgba8();
        let data = egui::IconData {
            width: icon.width(),
            height: icon.height(),
            rgba: icon.into_raw(),
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(std::sync::Arc::new(data))));
    });
}
