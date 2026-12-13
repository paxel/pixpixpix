//! The metadata view of the current file and its capture date edit.

use std::path::PathBuf;

use super::{Command, Core, Screen};
use crate::metadata::{self, Field, Metadata, Strip};
use crate::{folder, unpack};

/// What the metadata view shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetadataView {
    /// Being read; nothing to show yet.
    pub reading: bool,
    /// Name, size and modification time of the file, and the size of the
    /// image shown.
    pub file: Vec<Field>,
    /// The text of the capture date field; absent without a capture date.
    pub date: Option<String>,
    /// Camera, exposure, place and the like.
    pub exif: Vec<Field>,
    /// Why the metadata cannot be read, the typed date is no date, or it
    /// could not be written.
    pub error: Option<String>,
    /// The date is being written.
    pub writing: bool,
    /// "Remove location" can be clicked: the image shown has GPS tags.
    pub can_remove_location: bool,
    /// "Remove all EXIF" can be clicked: the image shown has EXIF.
    pub can_remove_exif: bool,
}

/// What the typed date must look like.
pub const DATE_FORMAT_ERROR: &str = "Enter the date as YYYY-MM-DD HH:MM:SS";

/// The open metadata view.
#[derive(Debug, Default)]
pub(super) struct Info {
    /// The file it is about.
    path: Option<PathBuf>,
    /// Absent while it is read.
    read: Option<Result<Metadata, String>>,
    /// The date typed and not yet written and read back.
    draft: Option<String>,
    error: Option<String>,
    writing: bool,
}

impl Core {
    /// Opens or closes the metadata view.
    pub(super) fn toggle_info(&mut self) {
        self.info = match self.info {
            Some(_) => None,
            None => Some(Info::default()),
        };
    }

    /// The file the metadata view is about: the selected tile's in the
    /// overview, the current file otherwise; the bin view, which hides the
    /// view, leaves it on the current file.
    fn info_file(&self) -> Option<PathBuf> {
        match &self.view.overview {
            Some(overview) if !overview.bin => self.selected_path(),
            _ => self.current.clone(),
        }
    }

    /// Fits the open metadata view to the file it is about: a new file is
    /// read.
    pub(super) fn sync_info(&mut self) -> Vec<Command> {
        let current = self.info_file();
        let Some(info) = self.info.as_mut().filter(|i| i.path != current) else {
            return Vec::new();
        };
        *info = Info {
            path: current.clone(),
            ..Info::default()
        };
        current.map(Command::ReadMetadata).into_iter().collect()
    }

    /// The metadata of `path` arrived; a date typed before it was written
    /// gives way to the one read.
    pub(super) fn metadata_read(&mut self, path: PathBuf, result: Result<Metadata, String>) {
        if let Some(info) = self.info.as_mut().filter(|i| i.path == Some(path)) {
            info.read = Some(result);
            if !info.writing {
                info.draft = None;
            }
        }
    }

    /// The capture date field changed.
    pub(super) fn date_edited(&mut self, typed: String) {
        if let Some(info) = self.info.as_mut().filter(|i| !i.writing) {
            info.draft = Some(typed);
            info.error = None;
        }
    }

    /// `Return` in the capture date field: a changed, valid date is written.
    pub(super) fn date_entered(&mut self) -> Vec<Command> {
        let about = self.info.as_ref().and_then(|i| i.path.clone());
        if self.read_only(about) {
            return Vec::new();
        }
        let Some(info) = self.info.as_mut().filter(|i| !i.writing) else {
            return Vec::new();
        };
        let (Some(path), Some(draft)) = (info.path.clone(), info.draft.clone()) else {
            return Vec::new();
        };
        let captured = match &info.read {
            Some(Ok(read)) => read.captured.as_ref(),
            _ => None,
        };
        if captured.is_none() || captured == Some(&draft) {
            return Vec::new();
        }
        let Some(date) = metadata::stored_date(&draft) else {
            info.error = Some(DATE_FORMAT_ERROR.to_owned());
            return Vec::new();
        };
        info.writing = true;
        info.error = None;
        vec![Command::WriteDate { path, date }]
    }

    /// The date was written and is read back; the pixels did not change, so
    /// the image is not decoded again. A failure keeps the typed date.
    pub(super) fn date_written(
        &mut self,
        path: PathBuf,
        result: Result<(), String>,
    ) -> Vec<Command> {
        let Some(info) = self
            .info
            .as_mut()
            .filter(|i| i.writing && i.path.as_ref() == Some(&path))
        else {
            return Vec::new();
        };
        info.writing = false;
        match result {
            Ok(()) => vec![Command::ReadMetadata(path)],
            Err(message) => {
                info.error = Some(message);
                Vec::new()
            }
        }
    }

    /// The file `strip` can be removed from now: the image shown, read, with
    /// what `strip` removes, and neither it nor its date being written nor a
    /// dialog open.
    fn strippable(&self, strip: Strip) -> Option<PathBuf> {
        let info = self.info.as_ref().filter(|i| !i.writing)?;
        let Some(Ok(read)) = &info.read else {
            return None;
        };
        let Screen::Image { path, .. } = &self.screen else {
            return None;
        };
        let has = match strip {
            Strip::Location => read.has_location,
            Strip::AllExif => read.has_exif,
        };
        let free = self.dialog.is_none()
            && self.view.overview.is_none()
            && self.writing.as_ref() != Some(path);
        (has && free
            && !unpack::inside(path)
            && info.path.as_ref() == Some(path)
            && self.current.as_ref() == Some(path)
            && !folder::is_video(path))
        .then(|| path.clone())
    }

    /// "Remove location" or "Remove all EXIF": the save dialog asks where
    /// the file goes.
    pub(super) fn remove_metadata(&mut self, strip: Strip) {
        if self.view.overview.is_none() && self.read_only(self.current.clone()) {
            return;
        }
        if let Some(path) = self.strippable(strip) {
            self.open_strip(path, strip);
        }
    }

    /// Reads the metadata of `path` again if the view shows it.
    pub(super) fn reread_info(&self, path: PathBuf) -> Vec<Command> {
        let shown = self
            .info
            .as_ref()
            .is_some_and(|i| i.path == Some(path.clone()));
        if shown {
            vec![Command::ReadMetadata(path)]
        } else {
            Vec::new()
        }
    }

    /// Puts the metadata view into the view; the bin view hides it. In the
    /// overview it is about the selected tile, and says so without one.
    pub(super) fn publish_info(&mut self) {
        let bin = self.view.overview.as_ref().is_some_and(|o| o.bin);
        let info = self.info.as_ref().filter(|_| !bin);
        self.view.metadata = info.map(|info| {
            let read = info.read.as_ref().and_then(|r| r.as_ref().ok());
            let mut file = read.map(|r| r.file.clone()).unwrap_or_default();
            if info.path.is_none() && self.view.overview.is_some() {
                file.push(Field {
                    label: "File",
                    value: "none selected".to_owned(),
                });
            }
            if let (Some(_), Screen::Image { path, image }) = (read, &self.screen)
                && info.path.as_ref() == Some(path)
            {
                file.push(Field {
                    label: "Image size",
                    value: format!("{} × {}", image.width, image.height),
                });
            }
            let failed = info.read.as_ref().and_then(|r| r.as_ref().err());
            let can_remove_location = self.strippable(Strip::Location).is_some();
            let can_remove_exif = self.strippable(Strip::AllExif).is_some();
            MetadataView {
                reading: info.path.is_some() && info.read.is_none(),
                file,
                date: info
                    .draft
                    .clone()
                    .or_else(|| read.and_then(|r| r.captured.clone())),
                exif: read.map(|r| r.exif.clone()).unwrap_or_default(),
                error: info.error.clone().or_else(|| failed.cloned()),
                writing: info.writing,
                can_remove_location,
                can_remove_exif,
            }
        });
    }
}
