# Older changes

Releases before the current one, newest first.

## [0.6.0] - 2026-12-09

### Added
- `A` takes the next audio track of a video and names it ([pix-152](https://github.com/paxel/pixpixpix/issues/152)).
- `J` goes through the subtitles of a video and off; subtitle files named like the video are among them ([pix-153](https://github.com/paxel/pixpixpix/issues/153)).
- The metadata view shows the length, picture size, frame rate, codec, audio tracks and subtitles of a video ([pix-154](https://github.com/paxel/pixpixpix/issues/154)).
- Movie mode: `Shift+F` plays a video alone on the whole screen; `Left`/`Right` seek, `Esc` leaves ([pix-155](https://github.com/paxel/pixpixpix/issues/155)).
- The screen stays awake while the film of movie mode plays or the slideshow runs ([pix-160](https://github.com/paxel/pixpixpix/issues/160)).
- `Shift+G` and the button "Jump to…" take a video to a typed time such as `2:23:10` ([pix-156](https://github.com/paxel/pixpixpix/issues/156)).
- Slideshow: `Shift+F` on a photo shows the photos of its folder one after the other, blending and repeating; how long a photo stays and how long the blend takes are settings ([pix-157](https://github.com/paxel/pixpixpix/issues/157)).
- `?` shows the keys of movie mode and the slideshow below the picture ([pix-158](https://github.com/paxel/pixpixpix/issues/158)).

### Internal
- notify 8.2.2 → 9.0.0, skrifa 0.49 → 0.50.0 ([pix-147](https://github.com/paxel/pixpixpix/issues/150)).
- toml 1.1.8 → 1.2.3, jiff 1.0.0 → 1.0.3, kamadak-exif 0.6.1 → 0.6.2 and the other indirect crates to their newest compatible releases; the fuzz crate's lockfile likewise ([pix-147](https://github.com/paxel/pixpixpix/issues/150)).
- Workflow actions: paxel/gates v1.1.2 → v1.4.1, ossf/scorecard-action v2.5.0 → v2.6.0, github/codeql-action v4.39.3 → v4.39.5 ([pix-147](https://github.com/paxel/pixpixpix/issues/150)).

## [0.5.0] - 2026-11-18

### Added

- `F1` opens the About page from every screen, and the key line lists it ([pix-142](https://github.com/paxel/pixpixpix/issues/142)).
- On macOS the menu bar has an app menu with About pixpixpix, Settings… (`Cmd+,`), Hide and Quit ([pix-143](https://github.com/paxel/pixpixpix/issues/143)).
- The About page links to Ko-fi, where the project can be supported ([pix-144](https://github.com/paxel/pixpixpix/issues/144)).
- `i` in the overview shows info about the selected file and follows the selection ([pix-139](https://github.com/paxel/pixpixpix/issues/139)).
- `Esc` in the image view with nothing left to close sends an angry cat flying for a second ([pix-140](https://github.com/paxel/pixpixpix/issues/140)).

### Changed

- `n` focuses the [dir column](https://paxel.github.io/pixpixpix/getting-around.html) when it is shown and hides it only from inside, as `b` does for the band; `i` and `p` show and hide info and the tools from the dir column and the band too, and the key line says for all four what a press does now ([pix-136](https://github.com/paxel/pixpixpix/issues/136)).
- `Esc` hides the focused pane, one layer per press: in the band it hides the band, and in the dir column of the overview it hides the column and the overview stays ([pix-137](https://github.com/paxel/pixpixpix/issues/137)).
- `Enter` in the dir column goes on to the folder's pictures, the image view or the overview's gallery, and the column stays; `Right` still goes into the first subfolder ([pix-141](https://github.com/paxel/pixpixpix/issues/141)).
- `n` shows, focuses and hides the dir column in the overview too ([pix-138](https://github.com/paxel/pixpixpix/issues/138)).
- On Linux, `brew install` names the packages of the optional libraries for Fedora, Debian or Ubuntu, and Arch ([pix-146](https://github.com/paxel/pixpixpix/issues/146)).

## [0.4.0] - 2026-11-17

### Added

- Every release file carries signed build provenance, which `gh attestation verify <file> --repo paxel/pixpixpix` checks, and every release a CycloneDX SBOM of its source ([pix-105](https://github.com/paxel/pixpixpix/issues/105), [pix-127](https://github.com/paxel/pixpixpix/issues/127)).

### Changed

- `x` in the [overview](https://paxel.github.io/pixpixpix/trash-and-undo.html#trashing) dims the tile and shows a bin on it at once and moves the selection on; the tile goes once the file is in the trash.

### Fixed

- `u` pressed while a file is still on its way to the trash, as on a slow drive such as pCloud, keeps its tile in the overview, marked as coming back, and puts the file back once it got there; before, the file came back but its tile stayed gone.

### Security

- rustix is updated to 1.1.6, whose extended-attribute functions no longer hand out uninitialized memory (RUSTSEC-2026-0486, [pix-98](https://github.com/paxel/pixpixpix/issues/98)).
- The Flatpak installer (`packaging/flatpak/install.sh`) follows redirects to HTTPS addresses only ([pix-126](https://github.com/paxel/pixpixpix/issues/126)).
- Dates are read and written with jiff; chrono, declared unmaintained (RUSTSEC-2026-0543), is no longer part of pixpixpix ([pix-132](https://github.com/paxel/pixpixpix/issues/132)).

## [0.3.1] - 2026-10-28

### Fixed

- On macOS, pixpixpix starts again instead of crashing at once; files opened from Finder or dropped on the Dock icon still open in it.

## [0.3.0] - 2026-10-27

### Added

- A [documentation site](https://paxel.github.io/pixpixpix/), opening with what the release brings, and What's new of every release; each release from 0.3.0 on keeps its own docs, chosen in a version menu.
- `Shift`+arrows [move a zoomed-in picture](https://paxel.github.io/pixpixpix/getting-around.html#the-image-view) a tenth of the window per press; the key line shows them while the picture is larger than the window.
- The [key line](https://paxel.github.io/pixpixpix/getting-around.html#the-key-line) ends with `?` hide hints, clickable like the other keys.

### Changed

- The [arrows to the previous and next file](https://paxel.github.io/pixpixpix/getting-around.html#the-image-view) show, dimmed, while the pointer is anywhere over the image, not only near its edges; the one under the pointer lights up.
- The key line lists `C` [copy picture and `Shift+C` copy file](https://paxel.github.io/pixpixpix/turning-and-editing.html#copy-and-open-elsewhere), and `.` and `Shift+.` (keep dot entries), as separate hints.
- A key in the [key line](https://paxel.github.io/pixpixpix/getting-around.html#the-key-line) lights up in amber under the pointer, with a hand pointer, and flashes when clicked; in a pair such as `Left/Right` only the key a click presses lights up.
- Without libturbojpeg, turning a JPEG names the [package to install](https://paxel.github.io/pixpixpix/formats.html#native-libraries).
- While the [trash view](https://paxel.github.io/pixpixpix/trash-and-undo.html#the-trash-view) reads the trash, it counts the seconds so far.

### Fixed

- A file put back with `u` in the overview shows once, in its own folder's section; when it went back first in a section, it also showed at the end of the section before.
- A hint at the end of a [key line](https://paxel.github.io/pixpixpix/getting-around.html#the-key-line) no longer breaks between its key and what it does.
- A click on the `?` that stands for [hidden hints](https://paxel.github.io/pixpixpix/getting-around.html#the-key-line) brings them back.

## [0.2.0] - 2026-10-27

### Added

- `l` and `r` in the overview turn the selected file and write the turn at once, losslessly for JPEG.
- `t` opens a view of every trash, the home wastebin and those of mounted drives, by the day the files were trashed; `Enter` shows a file large and `u` puts it back.
- `Shift`+`x` in the overview trashes every file of the selected file's folder, its subfolders left, after asking; one `u` brings them all back.
- `u` puts trashed files back, newest first, as long as pixpixpix runs, and shows each in its folder; it also finds files trashed on drives such as pCloud, which go into the drive's own trash folder. In the overview the file is back as a tile in its section, selected.
- `b` in the band hides it, and `b` brings it back; a hidden band stays hidden across starts, and `Tab` skips it.
- The settings can make pixpixpix the default app per file type, or for all images or videos, and give each type back to the app it replaced; `o` then opens files in that app. The Flatpak only shows the defaults.
- An About page, linked from the settings, shows the version, the license and links, and which optional libraries were found where, with install hints for missing ones and a Copy button.
- Every error has a Copy button that copies the message with the file, the version, the system and the install method, for a search or a bug report.
- The key line names the area that has the focus, and every area shows a diode in its bottom right corner that lights while it has it.
- A click on a key in the key line does what the key does; arrows near the image's edges step to the previous or next file; the toolbar has Save and Close buttons.
- `?` hides the key hints and brings them back, remembered across starts; a `?` marks where they were, and tags and errors still show.
- The dir column works with the mouse: a click goes to a folder, a double-click goes into its first subfolder, and a `..` row goes to the parent.

### Changed

- `Esc` always leads back to the image view: it closes the dir column and the overview (showing the selected file), and leaves the band keeping the file shown. `Left` and `Backspace` still go up a folder.
- A new icon: a pig face in front of three stacked pictures, also on the window.
- `c` copies only the picture, for chats and image apps; `Shift`+`c` copies the file, for file managers.
- The settings screen is laid out in sections with dividers, its labels and controls lined up.
- `g` opens the overview with the file shown selected, and `g` again shows the file selected there; the key line tags the overview while it is open.
- The dir column lists the current folder among its siblings, highlighted: `Up`/`Down` go to the folder above or below, `Right`/`Enter` into the first subfolder, `Left` to the parent. Opening it changes nothing on screen, and there are no folder previews; the overview's column works the same.
- The band keeps the current file in its middle, shows a placeholder for each file still loading, and is called "preloaded files" in the key line.
- Videos play and get their first frames in helper processes: a crash in libmpv marks only the file that caused it as not playable instead of closing pixpixpix, and libmpv's console output stays silent unless `PIXPIXPIX_DEBUG=1`.
- A video slow to show its first frame is no longer marked broken after 10 seconds.

### Removed

- `r` and `Shift`+`r` in the dir column no longer search the subfolders for images; the overview (`g`) shows them all.

### Fixed

- The key line wraps in narrow windows instead of cutting hints off.
- Frame steps forward and back are exact, so alternating them shows the same two frames.
- A jump past the end of a video stops paused on its last frame instead of ending it; a jump back past the start stops on the first frame.
- A video that cannot be decoded names its codec, also when only its sound plays.
- Without libmpv, the message names every library file tried and the package to install.
- Videos with a rotation flag, as iPhones record them, play and preview upright instead of crashing pixpixpix.

## [0.1.0] - 2026-10-26

### Added

- `pixpixpix <file>` (or the short `pix3`) shows the image as fast as possible; a folder or no argument shows the folder's first image. JPEG, PNG, GIF, WebP, BMP and TIFF, upright according to EXIF orientation; HEIC/HEIF and AVIF too through libheif, loaded on the first such file (a missing libheif or decoder shows as a broken file with the reason). `Enter` refuses to write a turn into HEIC/HEIF and AVIF.
- Animated GIF and WebP show their first frame at once, then play and loop once all frames are decoded (delays under 20 ms play as 100 ms, as in browsers; an animation over 512 MB of pixels stays still); their band thumbs carry an animated badge.
- Multi-page TIFF, MPO and multi-image HEIC/HEIF show which of their images is shown ("2 / 5") and their band thumbs carry the image count; Up/Down in the image view step through the images, starting at the first again on each visit. Reduced-resolution TIFF pages, MPO thumbnails and Ultra HDR gain maps do not count. `Enter` refuses to write a turn into such files, as the other images would be lost.
- Videos (mp4, mov, m4v, mkv, webm, avi, mts, m2ts, 3gp, wmv, flv, mpg) are part of navigation through libmpv, loaded on the first video: the main view and the band show the first frame with a play triangle; `Space` or a click plays and pauses, with sound at system volume, and `m` mutes. Left/Right still change the file and stop playback; at the end the first frame shows again. A video that cannot play shows mpv's error (or that libmpv is missing) with the `o` hint, over its first frame when there is one. Frames are drawn in software, at most 1920 pixels a side.
- Video seeking: `Shift+Left/Right` seeks 10 s, `Ctrl+Left/Right` (`Cmd` on macOS) 30 s and `Alt+Left/Right` steps one frame and pauses; a video not playing shows step buttons (-30s, -10s, -1 frame, +1 frame, +10s, +30s). Only one seek runs at a time, further steps move its target, so rapid or held stepping always ends on a drawn frame.
- Apple Live Photos (a HEIC/JPEG and a MOV of the same name) are one entry, the MOV hidden from navigation and the band, and `x` trashes both, naming each file that could not be trashed. Google and Samsung Motion Photos (JPEGs with the video inside) are detected once the first image is shown. Both carry a LIVE/MOTION badge in the band and a "Live Photo"/"Motion Photo" mark in the main view; `Space` plays their video over the photo, with pause, mute and seeking as for videos, and the photo shows again at the end. The video of a Motion Photo plays from a copy in the cache directory, removed when it stops.
- Left/Right arrows step to the previous/next image of the folder in natural name order, stopping at the ends with a "first image"/"last image" hint; the bottom key line lists the available keys.
- Up to 5 neighbours per side of the current image are preloaded after it is shown, so stepping to them is instant; a thin band above the key line shows them as thumbnails, marks the current one and jumps to a clicked one. Loading that is no longer needed is cancelled mid-read.
- A file that fails to decode shows the decoder's error and the hint that `o` opens it in another app; its band thumb carries an error marker and navigation still stops on it. A folder that cannot be read is reported in the key line.
- The folder is watched once the image is shown: files other programs add, remove or rename show up in navigation and the band on their own; when the shown file is removed, the next one is shown.
- Images fit the window by default; `+`/`-` and the mouse wheel zoom (the wheel toward the pointer), dragging pans, `0` fits and `1` shows 100 %. Zoom level and position carry over to the next image.
- `n` opens a column listing the subfolders of the current folder: Up/Down pick one, Right/Enter enter it, Left/Esc/Backspace go to the parent. A new folder opens like a start there, its first image first, and all loading for the old folder is cancelled. The key line lists the keys of the focused area.
- While the dir column has the focus, the main view and the band preview the first image of the highlighted subfolder; a subfolder without images shows "No images" with its subfolder count. The first images of the parent and the highlighted subfolder are preloaded, so going up or entering shows an image at once. A folder without images given at start gets a dir column too, and a folder that cannot be read shows why.
- In the dir column, `.` shows dot files and dot folders and `r` searches the subfolders breadth-first for the nearest folder with images, filling the band with them; picking one moves there. Both last until the column leaves the folder; with `Shift` they stay on in every folder entered. The key line tags what is on.
- `g` opens an overview of the current folder, or of the folder highlighted in the dir column, and all folders below it, in place of the image view and the band: a scrollable section per folder with images, headed by its path relative to the root (the root by its name), in natural depth-first order with a folder's own files first. Names and placeholders show at once while the scan runs in the background; thumbnails are decoded four at a time and only for the tiles on screen, videos by their first frame with a play triangle (a placeholder without libmpv), Live Photos with their badge. Thumbnails are read from and written to the freedesktop thumbnail cache (`~/.cache/thumbnails`, on macOS `~/Library/Caches/pixpixpix/thumbnails`), so a second visit decodes nothing; outdated ones are made again. Dot folders are skipped unless `.` is active, empty and symlinked folders are left out. `g` closes it again, back to the image view as it was.
- In the overview the arrows move a selection over the thumbnails, row by row across sections; `Enter` or a click shows the file in the image view in its folder, and `g` brings the overview back at the same spot without scanning again. `x`, `c` and `o` trash (a Live Photo with its MOV), copy and open the selected file elsewhere. `+`/`-` and `Ctrl`+wheel (`Cmd` on macOS) step the thumbnail size from 96 to 320 points, remembered in `settings.toml`. `Tab` moves between gallery and dir column: there Up/Down scroll to the highlighted folder's section, Right/Enter and going up make the column's folder the new root and abort the running scan.
- `b` focuses the band: Left/Right move its highlight, Enter shows the highlighted image (a found one too) and returns to the image view, Esc goes back. `Tab` cycles dir column, image view and band, skipping the closed column.
- `s` opens the settings screen (`s` or `Esc` closes it): the number of images preloaded per side (1 to 20, default 5) takes effect at once and is saved to `settings.toml` in the config directory, which may also be edited by hand; a file that cannot be read keeps the defaults and the screen shows why.
- `o` opens the current file, a broken one too, in the system default app (`xdg-open` on Linux, `open` on macOS) and pixpixpix stays open; the settings screen can name one app for images and one for videos instead (`image_app`/`video_app` in `settings.toml`). A failure to launch is shown in the key line with its message.
- `l`/`r` turn the shown image a quarter left/right on screen only; `Enter` writes the turn into the file, JPEG losslessly (needs libturbojpeg) and other formats re-encoded, with the EXIF orientation baked in. Moving to another image without `Enter` drops the turn and leaves the file untouched; a failed write is shown in the key line.
- `x` moves the current file, a broken one too, to the system trash and shows the next image at once, or the previous one after the last; a folder left without images says so and opens the dir column. A failure brings the file back and is shown in the key line.
- `c` puts the shown image, with a pending turn, and the file itself on the clipboard at once, so pasting into an image app gives the picture and pasting into a file manager copies the file; the key line says `copied` or why not. On Linux through X11 (on Wayland via XWayland), on macOS through the general pasteboard.
- `p` shows a toolbar above the image: drag on the image to draw arrows in one of six colours and three sizes (relative to the image), `Ctrl+Z`/`Ctrl+Shift+Z` (`Cmd` on macOS) or its buttons undo and redo, and a Settings button opens the settings screen. `Enter`, leaving the image or quitting with unsaved arrows opens the save dialog: Overwrite (not offered for HEIC/AVIF, multi-image files and Motion Photos), Save as new with an editable name (`<name>_edit.<ext>`, then `_edit2`…, PNG for HEIC/AVIF; never replacing a file), Copy to clipboard, or Undo edits; `Enter` saves as new, `Esc` goes back to editing, and the interrupted move or quit goes on afterwards. The saved file shows the arrows and a pending turn as on screen and, as JPEG, PNG or WebP, keeps the original's EXIF (upright, without its old thumbnail), XMP and colour profile.
- The toolbar also draws text (click, type, `Enter` or a click elsewhere ends it), rectangle and ellipse outlines, freehand pen lines, a see-through highlighter box and pixelated areas whose content the saved file really hides, and crops freely: the Crop tool frames the part kept with drag handles, any other tool shows only that part. Each mark or crop is one undo step and the saved or copied image matches the screen.
- The toolbar's Export tool writes an area of the edited image at exactly the pixel size entered (remembered in `settings.toml`): the area is drawn and adjusted with corner handles in the ratio of that size, or with "Lock ratio" off drawn freely and stretched to it. JPEG, PNG or WebP (lossless, without a size limit); for JPEG and PNG an optional maximum size in KB lowers the JPEG quality or raises the PNG compression until the file fits, else says why. Exports carry no metadata. The save dialog offers a new file named `<name>_<W>x<H>.<ext>` or the clipboard (the pixels only); it never overwrites the original.
- The tools and the export also work on a paused video frame (`p` pauses a playing video): the result is an image, the save dialog offers no Overwrite and names the new file `<video name>_<HH-MM-SS.mmm>.png` after the frame's position. Playing, seeking or leaving the video with unsaved edits asks first.
- `i` shows a metadata panel beside the image: file name, size, modification time and image size, and from the EXIF of JPEG, PNG, WebP, TIFF and HEIC the camera, lens, capture date and time zone, exposure, ISO, focal length, GPS position and orientation. The capture date is the one editable field: `Enter` checks it (`YYYY-MM-DD HH:MM:SS`) and writes it in place into the existing date tags of JPEG, PNG, WebP and TIFF without touching the pixels; a file without a capture date has none to edit.
- The metadata panel's "Remove location" and "Remove all EXIF" buttons go through the save dialog: Overwrite (not offered for HEIC/AVIF, multi-image files and Motion Photos), Save as new (`<name>_noloc.<ext>` / `<name>_noexif.<ext>`, same format), or Copy to clipboard (the pixels only). JPEG, PNG and WebP: removing the location clears the GPS tags where they stand and keeps all other metadata and the pixels; removing all EXIF drops the EXIF block, after turning a non-upright image upright (JPEG losslessly through libturbojpeg, refused without it; PNG and WebP re-encoded). XMP that names a place goes too. HEIC/AVIF, multi-image files, Motion Photos and other formats are refused with the reason.
- The window reopens at its last size and position; `f` toggles fullscreen; `Ctrl+Q` (`Cmd+Q` on macOS) quits.
- `PIXPIXPIX_TIMING=1` prints the time from launch to the first frame.
- On Linux, `brew install paxel/tap/pixpixpix` installs `pixpixpix` and `pix3`. After its first frame pixpixpix puts its icon and launcher entry into `~/.local/share` (only replacing an entry it wrote itself), so it shows in the application menu with its icon, also on Wayland, and in "Open with" for every supported image and video type, without ever becoming the default app.
- On macOS (Apple Silicon), `brew install --cask paxel/tap/pixpixpix` installs `pixpixpix.app` with libmpv inside, plus the `pixpixpix` and `pix3` commands; the app is unsigned (see the install caveats) and Finder lists it in "Open with" for every supported image and video type, never as the default app; a file opened from there, or dropped on the Dock icon, shows in the running pixpixpix.
- On Linux, a Flatpak bundle for x86_64 and aarch64 on each release, installed for the current user with `curl -fsSL https://raw.githubusercontent.com/paxel/pixpixpix/summer/packaging/flatpak/install.sh | sh`, which also fetches the runtime from Flathub and adds the `pixpixpix` and `pix3` commands to `~/.local/bin`. The Flatpak sees the home, `/media`, `/run/media` and `/mnt`.
