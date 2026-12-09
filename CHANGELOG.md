# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.6.0]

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

---

Historical changes have been moved to [OLDER_CHANGES.md](OLDER_CHANGES.md).
