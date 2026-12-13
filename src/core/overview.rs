//! The overview of `g`: the media files of a folder and all folders below it,
//! in sections per folder, scanned in the background; thumbnails are decoded
//! only for the tiles on screen. A selection moves over the tiles; the file
//! it is on can be opened, trashed, copied or opened elsewhere.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

use super::{BinItem, BinPreview, Command, Core, Focus, Key, MotionKind, Notice, TrashSection};
use crate::decode::DecodedImage;
use crate::rotate::Rotation;
use crate::settings;
use crate::{archive, folder, unpack};

/// How many thumbnails are decoded at once.
const PARALLEL_THUMBNAILS: usize = 4;

/// The overview gallery shown instead of the image view and the band.
#[derive(Debug, Clone, PartialEq)]
pub struct Overview {
    /// The folder the overview is of.
    pub root: PathBuf,
    /// In the order scanned: depth-first, natural order, a folder's own files
    /// before its subfolders.
    pub sections: Vec<Section>,
    /// The tiles of all sections, one after the other.
    pub tiles: Vec<Tile>,
    /// More sections may come.
    pub scanning: bool,
    /// The tiles on screen, as the UI last reported them.
    pub visible: Range<usize>,
    /// The index of the selected tile; the first once there is one.
    pub selected: Option<usize>,
    /// Tiles per row, as the UI last reported them.
    pub columns: usize,
    /// What the UI is to scroll into view once, then report with
    /// [`super::Event::OverviewRevealed`].
    pub reveal: Option<Reveal>,
    /// The bin view: the files of every trash, by the day they were
    /// trashed, instead of a folder tree.
    pub bin: bool,
}

/// A place in the overview to scroll to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reveal {
    /// The tile with this index, as little as needed.
    Tile(usize),
}

/// One folder with media files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// The folder.
    pub dir: PathBuf,
    /// The folder relative to the root, the root's own name for the root.
    pub title: String,
    /// Its files in [`Overview::tiles`].
    pub tiles: Range<usize>,
    /// The folder is an archive or lies inside one.
    pub archive: bool,
    /// An archive inside an archive that is not read yet: it has no tiles
    /// until its heading is on screen.
    pub pending: bool,
    /// An archive protected by a password: it has no tiles.
    pub protected: bool,
}

/// A tile's file between its place and the trash, drawn with a bin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrashMark {
    /// On its way to the trash; the tile goes once the file is there.
    Going,
    /// `u` came while the file was on its way: it goes back once it is in
    /// the trash, and the tile stays meanwhile.
    ComingBack,
    /// `u` puts the file back from the trash: an empty frame holds its
    /// place until it is back.
    Restoring,
}

/// One file of the overview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tile {
    pub path: PathBuf,
    /// A video, shown by its first frame with a play mark.
    pub video: bool,
    /// A Live Photo; Motion Photos are not known here.
    pub motion: Option<MotionKind>,
    /// Absent until decoded, and again once off screen.
    pub thumbnail: Option<Result<DecodedImage, String>>,
    /// Between its place and the trash, if it is.
    pub trash: Option<TrashMark>,
}

/// What the core keeps of the overview besides its view.
#[derive(Debug, Default)]
pub(super) struct Gallery {
    /// The number of the last scan asked for.
    scan: u64,
    /// Thumbnail decodes running, by file, with the tile index.
    decoding: BTreeMap<PathBuf, usize>,
    /// The tiles holding a thumbnail.
    loaded: BTreeSet<usize>,
    /// The overview left by opening a file, its scan running on; `g` brings
    /// it back.
    kept: Option<Overview>,
    /// The MOVs of the Live Photos among the tiles, by photo.
    live: BTreeMap<PathBuf, PathBuf>,
    /// The file `c` waits for the decode of, to copy it.
    pub(super) copying: Option<PathBuf>,
    /// The focus before the overview opened, given back when `g` closes it.
    focus: Option<Focus>,
    /// The file shown when the overview opened, selected once its tile
    /// arrives unless the selection was moved before.
    select: Option<PathBuf>,
    /// The bin view's files, by their file in the trash.
    bin: BTreeMap<PathBuf, BinItem>,
    /// The archives inside archives being read for their sections.
    filling: BTreeSet<PathBuf>,
}

impl Core {
    /// `g`: brings back the overview left by opening a file while the
    /// current folder is inside its root, or opens the overview of the
    /// current folder, the tile of the file shown selected; or closes it,
    /// showing the selected tile's file. The gallery gets the focus; a
    /// playing video is paused.
    pub(super) fn toggle_overview(&mut self) -> Vec<Command> {
        if self.view.overview.is_some() {
            return self.leave_overview();
        }
        if !matches!(self.view.focus, Focus::Image | Focus::Dirs) {
            return Vec::new();
        }
        let mut commands = Vec::new();
        let kept = self.gallery.kept.take();
        // A kept overview left behind goes, its scan with it.
        let kept_scanning = kept.as_ref().is_some_and(|o| o.scanning);
        let inside = kept.as_ref().is_some_and(|o| {
            self.dir
                .as_ref()
                .is_some_and(|dir| dir.starts_with(&o.root))
        });
        self.gallery.select = self.current.clone();
        if let Some(mut kept) = kept.filter(|_| inside) {
            if let Some(index) = self
                .current
                .as_ref()
                .and_then(|c| kept.tiles.iter().position(|t| t.path == *c))
            {
                kept.selected = Some(index);
                self.gallery.select = None;
            }
            kept.reveal = kept.selected.map(Reveal::Tile);
            self.view.overview = Some(kept);
        } else {
            if kept_scanning {
                commands.push(Command::CancelScan);
            }
            let Some(root) = self.dir.clone() else {
                return Vec::new();
            };
            commands.extend(self.scan_overview(root));
        }
        self.gallery.focus = Some(self.view.focus);
        self.set_focus(Focus::Image);
        if self.video.as_ref().is_some_and(|v| v.playing) {
            commands.extend(self.toggle_play());
        }
        commands
    }

    /// The file to select once its tile arrives in the scan to come.
    pub(super) fn gallery_select(&mut self, path: Option<PathBuf>) {
        self.gallery.select = path;
    }

    /// Opens an empty overview of `root` and scans it.
    pub(super) fn scan_overview(&mut self, root: PathBuf) -> Vec<Command> {
        self.gallery.scan = self.gallery.scan.wrapping_add(1);
        self.gallery.live.clear();
        self.view.overview = Some(Overview {
            root: root.clone(),
            sections: Vec::new(),
            tiles: Vec::new(),
            scanning: true,
            visible: 0..0,
            selected: None,
            columns: 1,
            reveal: None,
            bin: false,
        });
        vec![Command::ScanOverview {
            scan: self.gallery.scan,
            root,
            dots: self.dots,
        }]
    }

    /// `g` in the overview: the selected tile's file shows, as `Enter` shows
    /// it, with the focus there was before the overview; without a tile the
    /// overview just closes.
    fn leave_overview(&mut self) -> Vec<Command> {
        if self.selected_path().is_none() || self.view.overview.as_ref().is_some_and(|o| o.bin) {
            return self.close_overview();
        }
        let focus = self.gallery.focus;
        let commands = self.open_selected();
        if focus == Some(Focus::Dirs) && self.view.dir_column.is_some() {
            self.set_focus(Focus::Dirs);
        }
        commands
    }

    /// `Esc` in the gallery: as `g`, but the image view gets the focus.
    fn escape_overview(&mut self) -> Vec<Command> {
        let commands = self.leave_overview();
        self.set_focus(Focus::Image);
        commands
    }

    /// Drops the overview, cancelling its scan and thumbnail decodes; the
    /// view behind it shows again as it was, with the focus it had.
    pub(super) fn close_overview(&mut self) -> Vec<Command> {
        let Some(overview) = self.view.overview.take() else {
            return Vec::new();
        };
        let mut commands = Vec::new();
        self.view.bin_preview = None;
        self.gallery.bin.clear();
        if overview.scanning && !overview.bin {
            commands.push(Command::CancelScan);
        }
        commands.extend(self.drop_thumbnails(None));
        self.gallery.live.clear();
        let focus = match self.gallery.focus.take() {
            Some(Focus::Dirs) if self.view.dir_column.is_some() => Focus::Dirs,
            _ => Focus::Image,
        };
        self.set_focus(focus);
        commands
    }

    /// Cancels the thumbnail decodes and drops the thumbnails of `overview`,
    /// or of the open one.
    fn drop_thumbnails(&mut self, overview: Option<&mut Overview>) -> Vec<Command> {
        let commands = std::mem::take(&mut self.gallery.decoding)
            .into_keys()
            .map(Command::CancelThumbnail)
            .collect();
        let loaded = std::mem::take(&mut self.gallery.loaded);
        if let Some(overview) = overview.or(self.view.overview.as_mut()) {
            for index in loaded {
                if let Some(tile) = overview.tiles.get_mut(index) {
                    tile.thumbnail = None;
                }
            }
        }
        commands
    }

    /// The overview open, or else the one kept while a file is open.
    fn overview_mut(&mut self) -> Option<&mut Overview> {
        self.view.overview.as_mut().or(self.gallery.kept.as_mut())
    }

    /// A folder of the running scan with its media files: a section of
    /// placeholders, the MOVs of Live Photos left out. The first tile is
    /// selected.
    pub(super) fn overview_section(
        &mut self,
        scan: u64,
        dir: &Path,
        files: Vec<PathBuf>,
    ) -> Vec<Command> {
        if scan != self.gallery.scan {
            return Vec::new();
        }
        let live = folder::live_photos(&files);
        let files = folder::without_live_videos(files);
        let want = self.gallery.select.clone();
        let Some(overview) = self.overview_mut() else {
            return Vec::new();
        };
        let start = overview.tiles.len();
        if files.is_empty() {
            // An archive inside an archive is read once its heading shows;
            // any other comes without files when a password protects it.
            if archive::is_archive(dir) {
                let pending = unpack::inside(dir);
                overview.sections.push(Section {
                    dir: dir.to_path_buf(),
                    title: title(&overview.root, dir),
                    tiles: start..start,
                    archive: true,
                    pending,
                    protected: !pending,
                });
            }
            return Vec::new();
        }
        overview.tiles.extend(files.into_iter().map(|path| Tile {
            video: folder::is_video(&path),
            motion: live.contains_key(&path).then_some(MotionKind::LivePhoto),
            path,
            thumbnail: None,
            trash: None,
        }));
        overview.sections.push(Section {
            dir: dir.to_path_buf(),
            title: title(&overview.root, dir),
            tiles: start..overview.tiles.len(),
            archive: unpack::is_archived(dir),
            pending: false,
            protected: false,
        });
        let wanted = want.as_ref().and_then(|want| {
            overview
                .tiles
                .get(start..)?
                .iter()
                .position(|t| t.path == *want)
        });
        if let Some(offset) = wanted {
            let index = start.saturating_add(offset);
            overview.selected = Some(index);
            overview.reveal = Some(Reveal::Tile(index));
        } else if overview.selected.is_none() {
            overview.selected = Some(start);
        }
        if wanted.is_some() {
            self.gallery.select = None;
        }
        self.gallery.live.extend(live);
        self.overview_refresh()
    }

    /// The heading of the unread archive `dir` is on screen: it is read,
    /// once.
    pub(super) fn section_shown(&mut self, dir: PathBuf) -> Vec<Command> {
        let pending = self
            .view
            .overview
            .as_ref()
            .is_some_and(|o| o.sections.iter().any(|s| s.pending && s.dir == dir));
        if !pending || !self.gallery.filling.insert(dir.clone()) {
            return Vec::new();
        }
        vec![Command::ScanSection {
            scan: self.gallery.scan,
            dir,
            dots: self.dots,
        }]
    }

    /// The archive inside an archive `dir` was read: its unread section
    /// makes way for the sections of its folders, the tiles after them
    /// moving on. One that holds nothing to show goes.
    pub(super) fn section_filled(
        &mut self,
        scan: u64,
        dir: &Path,
        found: Vec<(PathBuf, Vec<PathBuf>)>,
    ) -> Vec<Command> {
        if scan != self.gallery.scan {
            return Vec::new();
        }
        self.gallery.filling.remove(dir);
        let Self { view, gallery, .. } = self;
        let Some(overview) = view.overview.as_mut().or(gallery.kept.as_mut()) else {
            return Vec::new();
        };
        let Some(at) = overview
            .sections
            .iter()
            .position(|s| s.pending && s.dir == dir)
        else {
            return Vec::new();
        };
        let start = overview
            .sections
            .get(at)
            .map_or(overview.tiles.len(), |s| s.tiles.start);
        let mut tiles = Vec::new();
        let mut sections = Vec::new();
        for (found, files) in found {
            // Without files: the archive itself when a password protects
            // it, else an archive further in.
            let protected = files.is_empty() && found == dir;
            let pending = files.is_empty() && !protected;
            let dir = found;
            let live = folder::live_photos(&files);
            let first = start.saturating_add(tiles.len());
            tiles.extend(
                folder::without_live_videos(files)
                    .into_iter()
                    .map(|path| Tile {
                        video: folder::is_video(&path),
                        motion: live.contains_key(&path).then_some(MotionKind::LivePhoto),
                        path,
                        thumbnail: None,
                        trash: None,
                    }),
            );
            gallery.live.extend(live);
            sections.push(Section {
                title: title(&overview.root, &dir),
                dir,
                tiles: first..start.saturating_add(tiles.len()),
                archive: true,
                pending,
                protected,
            });
        }
        let added = tiles.len();
        let later = |i: usize| {
            if i >= start {
                i.saturating_add(added)
            } else {
                i
            }
        };
        for section in overview.sections.iter_mut().skip(at.saturating_add(1)) {
            section.tiles = later(section.tiles.start)..later(section.tiles.end);
        }
        overview.sections.splice(at..=at, sections);
        overview.tiles.splice(start..start, tiles);
        overview.selected = match overview.selected {
            Some(selected) => Some(later(selected)),
            None if added > 0 => Some(start),
            None => None,
        };
        // Until the UI tells anew: what was on screen stays so, the thumbnails
        // after the new tiles are kept.
        let end = overview.visible.end;
        overview.visible = later(overview.visible.start)..if end > start {
            end.saturating_add(added)
        } else {
            end
        };
        gallery.loaded = gallery.loaded.iter().map(|i| later(*i)).collect();
        for index in gallery.decoding.values_mut() {
            *index = later(*index);
        }
        self.overview_refresh()
    }

    /// The running scan found every folder.
    pub(super) fn overview_scanned(&mut self, scan: u64) {
        if scan != self.gallery.scan {
            return;
        }
        if let Some(overview) = self.overview_mut() {
            overview.scanning = false;
        }
    }

    /// The UI shows the tiles in `visible`.
    pub(super) fn overview_visible(&mut self, visible: Range<usize>) -> Vec<Command> {
        let Some(overview) = self.view.overview.as_mut() else {
            return Vec::new();
        };
        overview.visible = visible;
        self.overview_refresh()
    }

    /// The UI lays out `columns` tiles per row.
    pub(super) fn overview_columns(&mut self, columns: usize) {
        if let Some(overview) = self.view.overview.as_mut() {
            overview.columns = columns.max(1);
        }
    }

    /// The UI scrolled to what was to be revealed.
    pub(super) fn overview_revealed(&mut self) {
        if let Some(overview) = self.view.overview.as_mut() {
            overview.reveal = None;
        }
    }

    /// A thumbnail asked for arrived; one of another size than the tiles'
    /// is late, the one in their size still to come.
    pub(super) fn thumbnail_decoded(
        &mut self,
        path: &Path,
        size: u32,
        result: Result<DecodedImage, String>,
    ) -> Vec<Command> {
        if size != self.view.settings.thumbnail_size {
            return Vec::new();
        }
        let Some(index) = self.gallery.decoding.remove(path) else {
            return Vec::new();
        };
        if let Some(tile) = self
            .view
            .overview
            .as_mut()
            .and_then(|o| o.tiles.get_mut(index))
        {
            tile.thumbnail = Some(result);
            self.gallery.loaded.insert(index);
        }
        self.overview_refresh()
    }

    /// Fits the thumbnails to the tiles on screen: those off screen are
    /// dropped or their decode cancelled, missing ones are asked for in order,
    /// a few at a time, in the size of the tiles.
    fn overview_refresh(&mut self) -> Vec<Command> {
        let Self { view, gallery, .. } = self;
        let size = view.settings.thumbnail_size;
        let Some(overview) = view.overview.as_mut() else {
            return Vec::new();
        };
        let end = overview.visible.end.min(overview.tiles.len());
        let visible = overview.visible.start.min(end)..end;
        let gone: Vec<usize> = gallery
            .loaded
            .iter()
            .filter(|i| !visible.contains(i))
            .copied()
            .collect();
        for index in gone {
            gallery.loaded.remove(&index);
            if let Some(tile) = overview.tiles.get_mut(index) {
                tile.thumbnail = None;
            }
        }
        let (keep, cancel): (BTreeMap<_, _>, BTreeMap<_, _>) =
            std::mem::take(&mut gallery.decoding)
                .into_iter()
                .partition(|(_, i)| visible.contains(i));
        gallery.decoding = keep;
        let mut commands: Vec<Command> = cancel.into_keys().map(Command::CancelThumbnail).collect();
        for index in visible {
            if gallery.decoding.len() >= PARALLEL_THUMBNAILS {
                break;
            }
            let Some(tile) = overview.tiles.get(index) else {
                break;
            };
            // An empty frame's file is still in the trash.
            if tile.thumbnail.is_some()
                || gallery.decoding.contains_key(&tile.path)
                || tile.trash == Some(TrashMark::Restoring)
            {
                continue;
            }
            gallery.decoding.insert(tile.path.clone(), index);
            commands.push(Command::DecodeThumbnail {
                path: tile.path.clone(),
                size,
            });
        }
        commands
    }

    /// The thumbnail size changed: every thumbnail is made again in the new
    /// size.
    pub(super) fn overview_resized(&mut self) -> Vec<Command> {
        let mut commands = self.drop_thumbnails(None);
        commands.extend(self.overview_refresh());
        commands
    }

    /// Keys while the overview is open: `n` shows, focuses and hides the dir
    /// column as in the image view, `i` shows and hides info, `Tab` moves between dir column and
    /// gallery, the rest goes to the focused one.
    pub(super) fn overview_key(&mut self, key: Key) -> Vec<Command> {
        if self.view.overview.as_ref().is_some_and(|o| o.bin) {
            return self.bin_key(key);
        }
        match (key, self.view.focus) {
            (Key::N, _) => self.toggle_column(),
            // Info about the selected tile's file.
            (Key::I, _) => {
                self.toggle_info();
                Vec::new()
            }
            (Key::Tab, Focus::Dirs) => {
                self.set_focus(Focus::Image);
                Vec::new()
            }
            (Key::Tab, _) if self.view.dir_column.is_some() => {
                self.set_focus(Focus::Dirs);
                Vec::new()
            }
            (_, Focus::Dirs) => self.contents_key(key),
            (_, Focus::Image) => self.gallery_key(key),
            _ => Vec::new(),
        }
    }

    /// Keys of the gallery.
    fn gallery_key(&mut self, key: Key) -> Vec<Command> {
        match key {
            Key::Left | Key::Right | Key::Up | Key::Down => {
                self.move_selection(key);
                Vec::new()
            }
            Key::Enter => self.open_selected(),
            Key::Escape => self.escape_overview(),
            Key::Plus => self.resize_thumbnails(true),
            Key::Minus => self.resize_thumbnails(false),
            Key::D => self.trash_selected(),
            Key::C => self.copy_selected(),
            Key::U => self.undo_trash(),
            Key::L => self.turn_selected(Rotation::Left),
            Key::R => self.turn_selected(Rotation::Right),
            Key::O => {
                let path = self.selected_path();
                self.open_externally(path)
            }
            _ => Vec::new(),
        }
    }

    /// Keys of the dir column while the overview is open, as without it.
    /// `.` does nothing.
    fn contents_key(&mut self, key: Key) -> Vec<Command> {
        match key {
            Key::Up | Key::Down | Key::Left | Key::Right | Key::Enter | Key::Backspace => {
                self.column_action(|core| core.dir_key(key))
            }
            // Not that: the column goes, the overview stays.
            Key::Escape => self.toggle_column(),
            _ => Vec::new(),
        }
    }

    /// Runs `action` of the dir column; an open overview follows the folder
    /// it went to, scanned anew unless it is the root already.
    pub(super) fn column_action(
        &mut self,
        action: impl FnOnce(&mut Self) -> Vec<Command>,
    ) -> Vec<Command> {
        let before = self.dir.clone();
        let mut commands = action(self);
        let Some(root) = self.dir.clone().filter(|dir| Some(dir) != before.as_ref()) else {
            return commands;
        };
        if self.view.overview.as_ref().is_some_and(|o| o.root != root) {
            if self.view.overview.as_ref().is_some_and(|o| o.scanning) {
                commands.push(Command::CancelScan);
            }
            commands.extend(self.drop_thumbnails(None));
            commands.extend(self.scan_overview(root));
        }
        commands
    }

    /// The arrows move the selection: Left/Right through all tiles in order,
    /// Up/Down by rows, from section to section.
    fn move_selection(&mut self, key: Key) {
        // A moved selection stays where it was moved to.
        self.gallery.select = None;
        let Some(overview) = self.view.overview.as_mut() else {
            return;
        };
        let Some(selected) = overview.selected else {
            return;
        };
        let target = match key {
            Key::Left => selected.checked_sub(1),
            Key::Right => selected
                .checked_add(1)
                .filter(|i| *i < overview.tiles.len()),
            Key::Up => row_above(&overview.sections, overview.columns, selected),
            Key::Down => row_below(&overview.sections, overview.columns, selected),
            _ => None,
        };
        if let Some(index) = target {
            overview.selected = Some(index);
            overview.reveal = Some(Reveal::Tile(index));
        }
    }

    /// The file of the selected tile.
    pub(super) fn selected_path(&self) -> Option<PathBuf> {
        let overview = self.view.overview.as_ref()?;
        let tile = overview.tiles.get(overview.selected?)?;
        // An empty frame has no file yet.
        (tile.trash != Some(TrashMark::Restoring)).then(|| tile.path.clone())
    }

    /// A tile was clicked: it is selected and opened.
    pub(super) fn open_tile(&mut self, index: usize) -> Vec<Command> {
        let Some(overview) = self.view.overview.as_mut() else {
            return Vec::new();
        };
        if index >= overview.tiles.len() {
            return Vec::new();
        }
        overview.selected = Some(index);
        self.open_selected()
    }

    /// `Enter`: the selected file shows in the image view, in its folder as
    /// if entered there. The overview is kept as it is, its scan running on,
    /// for `g` to bring back; its thumbnails are dropped meanwhile.
    fn open_selected(&mut self) -> Vec<Command> {
        let Some(path) = self.selected_path() else {
            return Vec::new();
        };
        let Some(dir) = path.parent().map(Path::to_path_buf) else {
            return Vec::new();
        };
        let mut kept = self.view.overview.take();
        let mut commands = self.drop_thumbnails(kept.as_mut());
        if let Some(kept) = kept.as_mut() {
            kept.visible = 0..0;
            kept.reveal = None;
        }
        self.gallery.kept = kept;
        self.gallery.focus = None;
        if self.dir.as_deref() != Some(dir.as_path()) {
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

    /// `+`/`-`: the next larger or smaller thumbnail size, saved.
    fn resize_thumbnails(&mut self, larger: bool) -> Vec<Command> {
        let mut settings = self.view.settings.clone();
        settings.thumbnail_size = settings::step_thumbnail_size(settings.thumbnail_size, larger);
        self.change_settings(settings)
    }

    /// `Ctrl`+wheel over the overview.
    pub(super) fn wheel_thumbnails(&mut self, larger: bool) -> Vec<Command> {
        if self.view.overview.is_none() || self.covered() {
            return Vec::new();
        }
        self.resize_thumbnails(larger)
    }

    /// `d`: sends the selected file to the trash, with the MOV of a Live
    /// Photo; its tile shows a bin at once and goes once the file is there,
    /// the selection moving on right away.
    fn trash_selected(&mut self) -> Vec<Command> {
        let Some(path) = self.selected_path() else {
            return Vec::new();
        };
        if self.trashing.contains(&path) || self.read_only(Some(path.clone())) {
            return Vec::new();
        }
        self.view.trash_error = None;
        let mov = self.gallery.live.get(&path).cloned();
        self.bin_tiles(std::slice::from_ref(&path));
        let files = [vec![path], mov.into_iter().collect()].concat();
        self.trashing.extend(files.iter().cloned());
        self.trashed.push(files.clone());
        files.into_iter().map(Command::Trash).collect()
    }

    /// Puts a bin on the tiles of `paths` and moves the selection off them:
    /// to the next tile without a bin, else the one before.
    fn bin_tiles(&mut self, paths: &[PathBuf]) {
        let Some(overview) = self.view.overview.as_mut() else {
            return;
        };
        for tile in overview
            .tiles
            .iter_mut()
            .filter(|t| paths.contains(&t.path))
        {
            tile.trash = Some(TrashMark::Going);
        }
        let Some(selected) = overview.selected else {
            return;
        };
        let free = |i: &usize| overview.tiles.get(*i).is_some_and(|t| t.trash.is_none());
        let next = (selected..overview.tiles.len())
            .find(free)
            .or_else(|| (0..selected).rev().find(free));
        if let Some(next) = next.filter(|n| *n != selected) {
            overview.selected = Some(next);
            overview.reveal = Some(Reveal::Tile(next));
        }
    }

    /// The trash refused `path`: its tile loses the bin.
    pub(super) fn overview_trash_refused(&mut self, path: &Path) {
        self.mark_tile(path, None);
    }

    /// Marks the tile of `path`, if there is one; whether there was.
    fn mark_tile(&mut self, path: &Path, mark: Option<TrashMark>) -> bool {
        let Self { view, gallery, .. } = self;
        let Some(overview) = view.overview.as_mut().or(gallery.kept.as_mut()) else {
            return false;
        };
        let tile = overview.tiles.iter_mut().find(|t| t.path == path);
        tile.map(|tile| tile.trash = mark).is_some()
    }

    /// `u` came while `files` were on their way to the trash: their tiles
    /// stay, marked as coming back, and the first is selected.
    pub(super) fn overview_coming_back(&mut self, files: &[PathBuf]) {
        let Some(overview) = self.view.overview.as_mut() else {
            return;
        };
        let mut first = None;
        for (index, tile) in overview.tiles.iter_mut().enumerate() {
            if tile.trash == Some(TrashMark::Going) && files.contains(&tile.path) {
                tile.trash = Some(TrashMark::ComingBack);
                first = first.or(Some(index));
            }
        }
        if let Some(index) = first {
            overview.selected = Some(index);
            overview.reveal = Some(Reveal::Tile(index));
        }
    }

    /// `u` puts `files` back from the trash: each gets an empty frame with
    /// a bin at once where it comes back, a Live Photo one for photo and
    /// MOV, and the first is selected.
    pub(super) fn overview_restoring(&mut self, files: &[PathBuf]) {
        let live = folder::live_photos(files);
        let photos: Vec<&PathBuf> = files
            .iter()
            .filter(|p| !live.values().any(|mov| mov == *p))
            .collect();
        for photo in &photos {
            if self.tile_of(photo).is_none() {
                self.restore_tile(photo, live.get(*photo).cloned());
                self.mark_tile(photo, Some(TrashMark::Restoring));
            }
        }
        let first = photos.first().and_then(|first| self.tile_of(first));
        if let (Some(index), Some(overview)) = (first, self.view.overview.as_mut()) {
            overview.selected = Some(index);
            overview.reveal = Some(Reveal::Tile(index));
        }
    }

    /// Where the tile of `path` is in the open overview.
    fn tile_of(&self, path: &Path) -> Option<usize> {
        let overview = self.view.overview.as_ref()?;
        overview.tiles.iter().position(|t| t.path == path)
    }

    /// Whether the tile of `path` waits to come back from the trash.
    pub(super) fn coming_back(&self, path: &Path) -> bool {
        let overview = self.view.overview.as_ref().or(self.gallery.kept.as_ref());
        overview.is_some_and(|o| {
            o.tiles.iter().any(|t| {
                t.path == path
                    && matches!(t.trash, Some(TrashMark::ComingBack | TrashMark::Restoring))
            })
        })
    }

    /// A restore of tiles coming back failed: the files stay in the trash,
    /// their tiles go.
    pub(super) fn overview_not_back(&mut self, paths: &[PathBuf]) -> Vec<Command> {
        let mut commands = Vec::new();
        for path in paths {
            if self.coming_back(path) {
                self.mark_tile(path, None);
                commands.extend(self.overview_trashed(path));
            }
        }
        commands
    }

    /// `t`: opens the bin view, the gallery giving way to it, or closes it.
    /// The trash is read; a playing video is paused.
    pub(super) fn toggle_bin(&mut self) -> Vec<Command> {
        let open = self.view.overview.as_ref().map(|o| o.bin);
        if open == Some(true) {
            return self.close_overview();
        }
        let mut commands = Vec::new();
        if open == Some(false) {
            commands.extend(self.close_overview());
        }
        if !matches!(self.view.focus, Focus::Image | Focus::Dirs) {
            return commands;
        }
        self.gallery.focus = Some(self.view.focus);
        self.set_focus(Focus::Image);
        self.view.overview = Some(Overview {
            root: PathBuf::from("Trash"),
            sections: Vec::new(),
            tiles: Vec::new(),
            scanning: true,
            visible: 0..0,
            selected: None,
            columns: 1,
            reveal: None,
            bin: true,
        });
        if self.video.as_ref().is_some_and(|v| v.playing) {
            commands.extend(self.toggle_play());
        }
        commands.push(Command::ListBin);
        commands
    }

    /// The trash is read: its files become tiles, a section per day they
    /// were trashed, newest first.
    pub(super) fn bin_listed(&mut self, result: Result<Vec<BinItem>, String>) -> Vec<Command> {
        let Some(overview) = self.view.overview.as_mut().filter(|o| o.bin) else {
            return Vec::new();
        };
        overview.scanning = false;
        let mut items = match result {
            Ok(items) => items,
            Err(message) => {
                self.view.trash_error = Some(message);
                return Vec::new();
            }
        };
        items.sort_by_key(|item| std::cmp::Reverse(item.deleted));
        for item in items {
            let day = jiff::Timestamp::from_second(item.deleted).map_or_else(
                |_| "unknown day".to_owned(),
                |t| {
                    t.to_zoned_datetime(jiff::tz::TimeZone::system())
                        .strftime("%Y-%m-%d")
                        .to_string()
                },
            );
            let index = overview.tiles.len();
            match overview.sections.last_mut() {
                Some(section) if section.title == day => {
                    section.tiles.end = index.saturating_add(1);
                }
                _ => overview.sections.push(Section {
                    dir: PathBuf::from(&day),
                    title: day,
                    tiles: index..index.saturating_add(1),
                    archive: false,
                    pending: false,
                    protected: false,
                }),
            }
            overview.tiles.push(Tile {
                video: folder::is_video(&item.file),
                motion: None,
                path: item.file.clone(),
                thumbnail: None,
                trash: None,
            });
            self.gallery.bin.insert(item.file.clone(), item);
        }
        overview.selected = (!overview.tiles.is_empty()).then_some(0);
        self.overview_refresh()
    }

    /// Keys of the bin view: the arrows select, `Enter` shows the selected
    /// file large and back, `u` restores it, `Esc` closes.
    fn bin_key(&mut self, key: Key) -> Vec<Command> {
        if self.view.bin_preview.is_some() {
            return match key {
                Key::Enter | Key::Escape => {
                    self.view.bin_preview = None;
                    Vec::new()
                }
                Key::U => self.restore_from_bin(),
                _ => Vec::new(),
            };
        }
        match key {
            Key::Left | Key::Right | Key::Up | Key::Down => {
                self.move_selection(key);
                Vec::new()
            }
            Key::Enter => {
                let Some(path) = self.selected_path() else {
                    return Vec::new();
                };
                self.view.bin_preview = Some(BinPreview {
                    path: path.clone(),
                    image: None,
                });
                vec![Command::Decode(path)]
            }
            Key::U => self.restore_from_bin(),
            Key::Escape => {
                let commands = self.close_overview();
                self.set_focus(Focus::Image);
                commands
            }
            _ => Vec::new(),
        }
    }

    /// `u` in the bin view: the selected file goes back where it came from.
    fn restore_from_bin(&mut self) -> Vec<Command> {
        let item = self
            .selected_path()
            .and_then(|path| self.gallery.bin.get(&path).cloned());
        self.view.trash_error = None;
        item.map(Command::RestoreFromBin).into_iter().collect()
    }

    /// A file of the bin view is back where it came from: its tile goes, the
    /// large view with it; the folder shown is read again when it is the one.
    pub(super) fn bin_restored(&mut self, file: &Path, result: Result<(), String>) -> Vec<Command> {
        if let Err(message) = result {
            self.view.trash_error = Some(message);
            return Vec::new();
        }
        let original = self.gallery.bin.remove(file).and_then(|item| item.original);
        if self
            .view
            .bin_preview
            .as_ref()
            .is_some_and(|p| p.path == file)
        {
            self.view.bin_preview = None;
        }
        self.view.key_line.notice = Some(Notice::Restored);
        let mut commands = self.overview_trashed(file);
        if let Some(dir) = original
            .as_deref()
            .and_then(Path::parent)
            .filter(|dir| Some(*dir) == self.dir.as_deref())
        {
            commands.push(Command::ListFolder(dir.to_path_buf()));
        }
        commands
    }

    /// `l`/`r` in the gallery: the selected file is turned a quarter and
    /// written at once; a video cannot be.
    fn turn_selected(&mut self, rotation: Rotation) -> Vec<Command> {
        let Some(path) = self.selected_path() else {
            return Vec::new();
        };
        if self.read_only(Some(path.clone())) {
            return Vec::new();
        }
        self.view.rotation_error = None;
        if folder::is_video(&path) {
            self.view.rotation_error = Some(format!(
                "Cannot rotate {}: a video cannot be turned",
                folder::file_name(&path)
            ));
            return Vec::new();
        }
        vec![Command::WriteRotation { path, rotation }]
    }

    /// A rotation was written: the file's tile is drawn anew from it.
    pub(super) fn overview_rotated(&mut self, path: &Path) -> Vec<Command> {
        let Some(overview) = self.view.overview.as_mut() else {
            return Vec::new();
        };
        let Some(index) = overview.tiles.iter().position(|t| t.path == path) else {
            return Vec::new();
        };
        if let Some(tile) = overview.tiles.get_mut(index) {
            tile.thumbnail = None;
        }
        self.gallery.loaded.remove(&index);
        // A thumbnail on its way is of the file before the turn.
        let mut commands = Vec::new();
        if self.gallery.decoding.remove(path).is_some() {
            commands.push(Command::CancelThumbnail(path.to_path_buf()));
        }
        commands.extend(self.overview_refresh());
        commands
    }

    /// `Shift`+`d`: asks whether every file of the selected tile's folder
    /// should go to the trash.
    pub(super) fn ask_trash_section(&mut self) {
        let Some(overview) = self.view.overview.as_ref() else {
            return;
        };
        let Some(section) = overview
            .selected
            .and_then(|i| overview.sections.iter().find(|s| s.tiles.contains(&i)))
        else {
            return;
        };
        let (dir, count) = (section.dir.clone(), section.tiles.len());
        if unpack::is_archived(&dir) {
            self.view.key_line.notice = Some(Notice::ReadOnly);
            return;
        }
        self.view.trash_section = Some(TrashSection { dir, count });
    }

    /// The answer to [`Core::ask_trash_section`]: yes trashes the folder's
    /// files, with their Live Photo videos, as one trashing `u` undoes.
    pub(super) fn answer_trash_section(&mut self, yes: bool) -> Vec<Command> {
        let Some(asked) = self.view.trash_section.take() else {
            return Vec::new();
        };
        let Some(overview) = self.view.overview.as_ref().filter(|_| yes) else {
            return Vec::new();
        };
        let Some(section) = overview.sections.iter().find(|s| s.dir == asked.dir) else {
            return Vec::new();
        };
        let photos: Vec<PathBuf> = overview
            .tiles
            .get(section.tiles.clone())
            .unwrap_or_default()
            .iter()
            .map(|t| t.path.clone())
            .filter(|p| !self.trashing.contains(p))
            .collect();
        let files: Vec<PathBuf> = photos
            .into_iter()
            .flat_map(|photo| {
                let mov = self.gallery.live.get(&photo).cloned();
                std::iter::once(photo).chain(mov)
            })
            .collect();
        if files.is_empty() {
            return Vec::new();
        }
        self.bin_tiles(&files);
        self.view.trash_error = None;
        self.trashing.extend(files.iter().cloned());
        self.trashed.push(files.clone());
        files.into_iter().map(Command::Trash).collect()
    }

    /// Files are back from the trash while the overview is open: each is a
    /// tile in its section again, a Live Photo with its MOV, in a section of
    /// its own where its folder had none left; the first is selected. Files
    /// outside the root change nothing here.
    pub(super) fn overview_restored(&mut self, paths: &[PathBuf]) -> Vec<Command> {
        let live = folder::live_photos(paths);
        let photos: Vec<&PathBuf> = paths
            .iter()
            .filter(|p| !live.values().any(|mov| mov == *p))
            .collect();
        for photo in &photos {
            self.restore_tile(photo, live.get(*photo).cloned());
        }
        let Some(overview) = self.view.overview.as_mut() else {
            return Vec::new();
        };
        let first = photos
            .first()
            .and_then(|first| overview.tiles.iter().position(|t| t.path == **first));
        if let Some(index) = first {
            overview.selected = Some(index);
            overview.reveal = Some(Reveal::Tile(index));
        }
        self.overview_refresh()
    }

    /// Puts `first` back as a tile in its section, in name order.
    fn restore_tile(&mut self, first: &Path, mov: Option<PathBuf>) {
        let first = first.to_path_buf();
        let Some(dir) = first.parent().map(Path::to_path_buf) else {
            return;
        };
        let Some(overview) = self.view.overview.as_mut() else {
            return;
        };
        if !dir.starts_with(&overview.root) {
            return;
        }
        // A tile that stayed while its file came back only loses its bin.
        if let Some(tile) = overview.tiles.iter_mut().find(|t| t.path == first) {
            tile.trash = None;
            return;
        }
        let name = folder::file_name(&first);
        let index = match overview.sections.iter().position(|s| s.dir == dir) {
            Some(section) => {
                let tiles = overview
                    .sections
                    .get(section)
                    .map_or(0..0, |s| s.tiles.clone());
                let after = overview.tiles.get(tiles.clone()).and_then(|tiles| {
                    tiles.iter().position(|t| {
                        folder::natural_cmp(&folder::file_name(&t.path), &name).is_gt()
                    })
                });
                let index = tiles.start.saturating_add(after.unwrap_or(tiles.len()));
                if let Some(section) = overview.sections.get_mut(section) {
                    section.tiles.end = section.tiles.end.saturating_add(1);
                }
                index
            }
            None => {
                let at = overview
                    .sections
                    .iter()
                    .position(|s| scan_order(&s.dir, &dir).is_gt())
                    .unwrap_or(overview.sections.len());
                let index = overview
                    .sections
                    .get(at)
                    .map_or(overview.tiles.len(), |s| s.tiles.start);
                overview.sections.insert(
                    at,
                    Section {
                        title: title(&overview.root, &dir),
                        dir: dir.clone(),
                        tiles: index..index,
                        archive: false,
                        pending: false,
                        protected: false,
                    },
                );
                if let Some(section) = overview.sections.get_mut(at) {
                    section.tiles.end = index.saturating_add(1);
                }
                index
            }
        };
        let later = |i: usize| if i >= index { i.saturating_add(1) } else { i };
        // A section ending right where the tile goes keeps its end: the tile
        // is not one of its.
        let later_end = |i: usize| if i > index { i.saturating_add(1) } else { i };
        for section in overview.sections.iter_mut().filter(|s| s.dir != dir) {
            // An archive without tiles moves on as a whole.
            section.tiles = if section.pending || section.protected {
                later(section.tiles.start)..later(section.tiles.end)
            } else {
                later(section.tiles.start)..later_end(section.tiles.end)
            };
        }
        overview.tiles.insert(
            index,
            Tile {
                video: folder::is_video(&first),
                motion: mov.as_ref().map(|_| MotionKind::LivePhoto),
                path: first.clone(),
                thumbnail: None,
                trash: None,
            },
        );
        overview.selected = overview.selected.map(later);
        self.gallery.loaded = self.gallery.loaded.iter().map(|i| later(*i)).collect();
        for i in self.gallery.decoding.values_mut() {
            *i = later(*i);
        }
        if let Some(mov) = mov {
            self.gallery.live.insert(first, mov);
        }
    }

    /// A file is in the trash: its tile goes, the selection moves on to the
    /// tile after it, or the one before after the last.
    pub(super) fn overview_trashed(&mut self, path: &Path) -> Vec<Command> {
        if self.coming_back(path) {
            return Vec::new();
        }
        self.gallery.live.remove(path);
        let open = self.view.overview.is_some();
        let Self { view, gallery, .. } = self;
        let Some(overview) = view.overview.as_mut().or(gallery.kept.as_mut()) else {
            return Vec::new();
        };
        let Some(index) = overview.tiles.iter().position(|t| t.path == path) else {
            return Vec::new();
        };
        overview.tiles.remove(index);
        let earlier = |i: usize| if i > index { i.saturating_sub(1) } else { i };
        for section in &mut overview.sections {
            section.tiles = earlier(section.tiles.start)..earlier(section.tiles.end);
        }
        overview
            .sections
            .retain(|s| s.pending || s.protected || !s.tiles.is_empty());
        let last = overview.tiles.len().checked_sub(1);
        overview.selected = overview
            .selected
            .map(earlier)
            .and_then(|s| last.map(|l| s.min(l)));
        if !open {
            return Vec::new();
        }
        let mut commands = Vec::new();
        if gallery.decoding.remove(path).is_some() {
            commands.push(Command::CancelThumbnail(path.to_path_buf()));
        }
        gallery.loaded = gallery
            .loaded
            .iter()
            .filter(|i| **i != index)
            .map(|i| earlier(*i))
            .collect();
        for i in gallery.decoding.values_mut() {
            *i = earlier(*i);
        }
        commands.extend(self.overview_refresh());
        commands
    }

    /// `c`: puts the selected file and its pixels on the clipboard, once
    /// decoded.
    fn copy_selected(&mut self) -> Vec<Command> {
        let Some(path) = self.selected_path() else {
            return Vec::new();
        };
        self.view.key_line.notice = None;
        self.view.copy_error = None;
        let mut commands = Vec::new();
        if let Some(old) = self.gallery.copying.take()
            && !self.decoding_elsewhere(&old)
        {
            commands.push(Command::CancelDecode(old));
        }
        if let Some(Ok(image)) = self.cache.get(&path) {
            commands.push(Command::Copy {
                image: image.clone(),
                rotation: Rotation::None,
                shapes: Vec::new(),
            });
            return commands;
        }
        if !self.decoding_elsewhere(&path) {
            commands.push(Command::Decode(path.clone()));
        }
        self.gallery.copying = Some(path);
        commands
    }

    /// Cancels the decode of `path` the image view no longer needs, unless
    /// `c` waits for it.
    pub(super) fn cancel_decode(&self, path: PathBuf) -> Option<Command> {
        (self.gallery.copying.as_ref() != Some(&path)).then_some(Command::CancelDecode(path))
    }

    /// The decode `c` waits for arrived: the image goes to the clipboard, or
    /// why it cannot is shown.
    pub(super) fn copy_decoded(
        &mut self,
        path: &Path,
        result: &Result<DecodedImage, String>,
    ) -> Vec<Command> {
        if self.gallery.copying.as_deref() != Some(path) {
            return Vec::new();
        }
        self.gallery.copying = None;
        match result {
            Ok(image) => vec![Command::Copy {
                image: image.clone(),
                rotation: Rotation::None,
                shapes: Vec::new(),
            }],
            Err(message) => {
                self.view.copy_error = Some(message.clone());
                Vec::new()
            }
        }
    }
}

/// The section holding tile `index` and the tile's offset in it.
fn place(sections: &[Section], index: usize) -> Option<(usize, usize)> {
    let section = sections.iter().position(|s| s.tiles.contains(&index))?;
    let start = sections.get(section)?.tiles.start;
    Some((section, index.checked_sub(start)?))
}

/// The tile below `index` in rows of `columns`: in the same column of the
/// next row, the last tile of a shorter next row, or the next section's
/// first row.
fn row_below(sections: &[Section], columns: usize, index: usize) -> Option<usize> {
    let (section, offset) = place(sections, index)?;
    let tiles = &sections.get(section)?.tiles;
    let len = tiles.len();
    let column = offset.checked_rem(columns)?;
    let row_start = offset.checked_sub(column)?;
    if row_start.checked_add(columns)? < len {
        let below = offset.checked_add(columns)?.min(len.checked_sub(1)?);
        return tiles.start.checked_add(below);
    }
    // An unread archive has no tiles to go to.
    let next = &sections
        .get(section.checked_add(1)?..)?
        .iter()
        .find(|s| !s.tiles.is_empty())?
        .tiles;
    next.start
        .checked_add(column.min(next.len().checked_sub(1)?))
}

/// The tile above `index` in rows of `columns`: in the same column of the
/// row before, or of the previous section's last row, its last tile when
/// that row is shorter.
fn row_above(sections: &[Section], columns: usize, index: usize) -> Option<usize> {
    let (section, offset) = place(sections, index)?;
    let column = offset.checked_rem(columns)?;
    if offset >= columns {
        return index.checked_sub(columns);
    }
    let previous = &sections
        .get(..section)?
        .iter()
        .rev()
        .find(|s| !s.tiles.is_empty())?
        .tiles;
    let last = previous.len().checked_sub(1)?;
    let last_row = last.checked_sub(last.checked_rem(columns)?)?;
    previous
        .start
        .checked_add(last_row.checked_add(column)?.min(last))
}

/// The heading of the section of `dir`: its path relative to `root`, with
/// `/` between folders; the root's own name for the root.
/// How the scan orders the folders `a` and `b`: a folder before the folders
/// below it, folders of a level in natural order.
fn scan_order(a: &Path, b: &Path) -> std::cmp::Ordering {
    let mut a = a.components();
    let mut b = b.components();
    loop {
        match (a.next(), b.next()) {
            (Some(x), Some(y)) if x == y => {}
            (Some(x), Some(y)) => {
                return folder::natural_cmp(
                    &x.as_os_str().to_string_lossy(),
                    &y.as_os_str().to_string_lossy(),
                );
            }
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (None, None) => return std::cmp::Ordering::Equal,
        }
    }
}

fn title(root: &Path, dir: &Path) -> String {
    match dir.strip_prefix(root) {
        Ok(relative) if !relative.as_os_str().is_empty() => relative
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
        _ => match folder::file_name(root) {
            name if name.is_empty() => root.display().to_string(),
            name => name,
        },
    }
}
