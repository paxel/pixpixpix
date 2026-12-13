# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [1.0.0]

### Added
- A collection of files to copy or move together: `Shift+C` adds the file shown or selected marked to copy, `Shift+X` marked to move; the other key switches the mark, the same key takes the file out ([pix-166](https://github.com/paxel/pixpixpix/issues/166)). A pane at the bottom right shows the collected files; `v` focuses it, there the arrows pick a file and `y` takes it out, and `Shift+Y` empties the collection from anywhere ([pix-167](https://github.com/paxel/pixpixpix/issues/167)). `Shift+V` copies and moves the collected files into the current folder; a file whose name is taken there is asked about: rename, replace or skip ([pix-168](https://github.com/paxel/pixpixpix/issues/168)). `u` takes a whole paste back: moved files return, copies go to the trash, replaced files come back ([pix-169](https://github.com/paxel/pixpixpix/issues/169)). The collected files are on the system clipboard too, so a file manager can paste them: as files to move when all are marked to move, else to copy ([pix-170](https://github.com/paxel/pixpixpix/issues/170)).
- ZIP, CBZ, 7z, RAR and CBR archives show as folders in the dir column, in a colour of their own; entering one steps through its pictures like a folder's, and the folders inside it are its subfolders ([pix-82](https://github.com/paxel/pixpixpix/issues/82)). An archive inside an archive opens the same way; it is unpacked into the cache folder when entered and removed a day later ([pix-83](https://github.com/paxel/pixpixpix/issues/83)). Videos, Live Photos and Motion Photos in an archive play from such a copy, and `o` and `Shift+C` hand it over ([pix-84](https://github.com/paxel/pixpixpix/issues/84)). The overview shows archives and the folders inside them as sections in the archive colour; an archive inside an archive is read when its section scrolls into view ([pix-85](https://github.com/paxel/pixpixpix/issues/85)). Thumbnails of archive pictures are kept, so a second visit unpacks nothing ([pix-86](https://github.com/paxel/pixpixpix/issues/86)). `pixpixpix comic.cbz` opens an archive on its first picture, and pixpixpix is offered in "Open with" for the five archive types, never as their default ([pix-87](https://github.com/paxel/pixpixpix/issues/87)). An archive protected by a password shows in another colour and says so when entered; there is no password dialog ([pix-88](https://github.com/paxel/pixpixpix/issues/88)). Nothing changes files inside an archive: trash, written turns, the date correction and EXIF removal answer "read-only inside an archive", and an annotation is saved as a new file next to the archive ([pix-81](https://github.com/paxel/pixpixpix/issues/81)). They are read through libarchive, which the About page lists ([pix-80](https://github.com/paxel/pixpixpix/issues/80), [pix-79](https://github.com/paxel/pixpixpix/issues/79)).
- `u` in the overview shows an empty frame with a bin at once where the file comes back; the picture replaces it once the file is back ([pix-91](https://github.com/paxel/pixpixpix/issues/91)).
- In the image view the band keeps a trashed file with a bin until it is in the trash, and `u` shows an empty frame with a bin there until the file is back ([pix-93](https://github.com/paxel/pixpixpix/issues/93)).
- Quitting while files are on their way to or from the trash shows "Finishing the trash…" and closes once they have arrived; a second `Ctrl+Q` quits at once ([pix-94](https://github.com/paxel/pixpixpix/issues/94)).
- `M` says "muted" or "sound on" for a moment, like `A` and `J` name their track ([pix-164](https://github.com/paxel/pixpixpix/issues/164)).
- Series mode: `E` in movie mode turns the next episode on and off; while it is on, the next video of the folder starts when a film ends ([pix-165](https://github.com/paxel/pixpixpix/issues/165)).

### Changed
- `d` moves a file to the trash and `Shift+D` trashes a folder's files in the overview; `x` and `Shift+X` no longer do ([pix-163](https://github.com/paxel/pixpixpix/issues/163)).

### Internal
- Workflow actions: paxel/gates v1.4.1 → v1.6.2; CodeQL runs on pull requests and weekly, Scorecard weekly; Rust 1.100.0 → 1.100.1 ([pix-162](https://github.com/paxel/pixpixpix/issues/162)).

---

Historical changes have been moved to [OLDER_CHANGES.md](OLDER_CHANGES.md).
