//! The egui layer: draws the core's [`View`] and turns input into core
//! [`Event`]s. It holds no behaviour of its own.

use std::collections::HashMap;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{Color32, ColorImage, RichText, TextureHandle, TextureOptions};

use crate::core::{
    About, BinPreview, Cat, ClashChoice, Collected, DefaultRow, Defaults, DirColumn, EditsView,
    Event, ExportView, Fate, Focus, InnerImages, JUMP_FORMAT_ERROR, JumpView, Key, KeyHint,
    KeyPress, MetadataView, MotionKind, Note, Notice, PasteClash, Points, Region, Screen, Thumb,
    Toggle, TrashMark, TrashSection, Video, VideoStep, View, Zoom, unturned,
};
use crate::decode::DecodedImage;
use crate::metadata::Strip;
use crate::rotate::Rotation;
use crate::settings::{self, Settings};
use crate::{archive, folder};

mod overview;
mod tools;

const BACKGROUND: Color32 = Color32::from_rgb(0x12, 0x12, 0x14);
const TEXT: Color32 = Color32::from_rgb(0xe8, 0xe8, 0xea);
const ERROR_TEXT: Color32 = Color32::from_rgb(0xff, 0xb4, 0xa8);
const DIM_TEXT: Color32 = Color32::from_rgb(0x9a, 0x9a, 0xa0);
const NOTICE_TEXT: Color32 = Color32::from_rgb(0xff, 0xd5, 0x80);
/// An archive among the folders.
const ARCHIVE_TEXT: Color32 = Color32::from_rgb(0x9a, 0xd8, 0xb0);
/// An archive protected by a password.
const PROTECTED_TEXT: Color32 = Color32::from_rgb(0xc8, 0xa8, 0xf0);
const CURRENT_MARK: Color32 = Color32::from_rgb(0xff, 0xd5, 0x80);
/// The highlighted thumb while the band has the focus, around the current mark.
const BAND_HIGHLIGHT: Color32 = Color32::from_rgb(0x7c, 0xc4, 0xff);
const BROKEN_TILE: Color32 = Color32::from_rgb(0x3a, 0x1e, 0x1c);
const CAT_FUR: Color32 = Color32::from_rgb(0xe0, 0x8a, 0x3c);
const CAT_FACE: Color32 = Color32::from_rgb(0x1c, 0x12, 0x0a);
/// A band thumb still loading.
const PLACEHOLDER_TILE: Color32 = Color32::from_rgb(0x24, 0x24, 0x28);
/// The badge of an animated or multi-image thumb and its marks.
const ANIMATED_BADGE: Color32 = Color32::from_rgba_premultiplied(0x12, 0x12, 0x14, 0xc0);
const ANIMATED_MARK: Color32 = Color32::from_rgb(0xe8, 0xe8, 0xea);
/// Over the picture of a file on its way to the trash.
const BIN_DIM: Color32 = Color32::from_rgba_premultiplied(0x12, 0x12, 0x14, 0x90);
/// The highlighted folder of the focused dir column, and its text.
const HIGHLIGHT: Color32 = Color32::from_rgb(0xff, 0xd5, 0x80);
const HIGHLIGHT_TEXT: Color32 = Color32::from_rgb(0x12, 0x12, 0x14);
/// A key hint's pill for a moment after a click on it.
const KEY_FLASH: Color32 = Color32::from_rgb(0xff, 0xf0, 0xc8);
/// How long that moment is.
const FLASH_SECONDS: f64 = 0.2;
/// The highlighted folder while the image view has the focus.
const HIGHLIGHT_UNFOCUSED: Color32 = Color32::from_rgb(0x3a, 0x3a, 0x40);
/// Width of the dir column.
const DIR_COLUMN_WIDTH: f32 = 220.0;
/// Width of the metadata view.
const METADATA_WIDTH: f32 = 300.0;
/// The label of the capture date field.
const CAPTURED_LABEL: &str = "Captured";
/// Height of the band's thumbnails.
const THUMB_HEIGHT: f32 = 64.0;
/// Below the error of a file that failed to decode.
const OPEN_HINT: &str = "Press O to open it in another app";
/// The label of the cache size in the settings screen.
const CACHE_LABEL: &str = "Cached images per side";
/// The labels of the slideshow's times in the settings screen.
const SLIDE_LABEL: &str = "Seconds per photo";
const BLEND_LABEL: &str = "Seconds of blend";
/// The labels of the external apps in the settings screen.
const IMAGE_APP_LABEL: &str = "App for images";
const VIDEO_APP_LABEL: &str = "App for videos";
/// How the external apps are given, below their fields.
const APP_HINT: &str = if cfg!(target_os = "macos") {
    "An application name such as Preview or VLC, opened with open -a. Empty: the system default."
} else {
    "A command such as gwenview or vlc, the file is added last. Empty: the system default."
};

/// GPU textures of decoded images, uploaded once per path and decode, and
/// once per frame of an animation; a file decoded again, after a rotation was
/// written, is uploaded again.
#[derive(Default)]
pub struct Textures {
    loaded: HashMap<PathBuf, Vec<Uploaded>>,
}

/// A texture and the pixels it was made from.
type Uploaded = (Arc<[u8]>, TextureHandle);

impl Textures {
    fn get(&mut self, ctx: &egui::Context, path: &Path, image: &DecodedImage) -> TextureHandle {
        let loaded = self.loaded.entry(path.to_path_buf()).or_default();
        if let Some((_, t)) = loaded
            .iter()
            .find(|(pixels, _)| Arc::ptr_eq(pixels, &image.rgba))
        {
            return t.clone();
        }
        let size = [image.width as usize, image.height as usize];
        let color = ColorImage::from_rgba_unmultiplied(size, &image.rgba);
        let handle = ctx.load_texture(folder::file_name(path), color, TextureOptions::LINEAR);
        loaded.push((Arc::clone(&image.rgba), handle.clone()));
        handle
    }

    /// Drops every texture whose path `keep` rejects, and those of pixels
    /// nobody but the textures holds any more: an earlier decode or the
    /// frames of an animation left.
    pub fn retain(&mut self, keep: impl Fn(&Path) -> bool) {
        self.loaded.retain(|p, loaded| {
            loaded.retain(|(pixels, _)| Arc::strong_count(pixels) > 1);
            keep(p) && !loaded.is_empty()
        });
    }
}

/// The key presses of this frame and a press of the window's close button,
/// as core events. Keys typed into a text field stay with the field.
pub fn input_events(ctx: &egui::Context) -> Vec<Event> {
    let mut events = Vec::new();
    if ctx.input(|i| i.viewport().close_requested()) {
        events.push(Event::CloseRequested);
    }
    if ctx.text_edit_focused() {
        return events;
    }
    events.extend(ctx.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                // `Shift`+`.` types `>` or `:`, depending on the layout; the
                // key's place still names it.
                egui::Event::Key {
                    key,
                    physical_key,
                    pressed: true,
                    modifiers,
                    ..
                } => map_key(*key)
                    .or_else(|| (*physical_key == Some(egui::Key::Period)).then_some(Key::Period))
                    .map(|k| {
                        Event::Key(KeyPress {
                            key: k,
                            command: modifiers.command,
                            shift: modifiers.shift,
                            alt: modifiers.alt,
                        })
                    }),
                _ => None,
            })
            .collect::<Vec<_>>()
    }));
    events
}

fn map_key(key: egui::Key) -> Option<Key> {
    Some(match key {
        egui::Key::F => Key::F,
        egui::Key::F1 => Key::F1,
        egui::Key::Q => Key::Q,
        egui::Key::Escape => Key::Escape,
        egui::Key::ArrowLeft => Key::Left,
        egui::Key::ArrowRight => Key::Right,
        // `+` is `Shift`+`=` on many layouts.
        egui::Key::Plus | egui::Key::Equals => Key::Plus,
        egui::Key::Minus => Key::Minus,
        egui::Key::Num0 => Key::Num0,
        egui::Key::Num1 => Key::Num1,
        egui::Key::N => Key::N,
        egui::Key::Tab => Key::Tab,
        egui::Key::ArrowUp => Key::Up,
        egui::Key::ArrowDown => Key::Down,
        egui::Key::Enter => Key::Enter,
        egui::Key::Backspace => Key::Backspace,
        egui::Key::Period => Key::Period,
        egui::Key::R => Key::R,
        egui::Key::B => Key::B,
        egui::Key::S => Key::S,
        egui::Key::O => Key::O,
        egui::Key::L => Key::L,
        egui::Key::X => Key::X,
        egui::Key::C => Key::C,
        egui::Key::Space => Key::Space,
        egui::Key::M => Key::M,
        egui::Key::G => Key::G,
        egui::Key::P => Key::P,
        egui::Key::Z => Key::Z,
        egui::Key::I => Key::I,
        egui::Key::Questionmark => Key::Question,
        egui::Key::U => Key::U,
        egui::Key::T => Key::T,
        egui::Key::A => Key::A,
        egui::Key::J => Key::J,
        egui::Key::D => Key::D,
        egui::Key::E => Key::E,
        egui::Key::V => Key::V,
        egui::Key::Y => Key::Y,
        _ => return None,
    })
}

/// Draws the whole window and returns clicks, wheel, drags and viewport size
/// as core events.
pub fn show(ui: &mut egui::Ui, view: &View, textures: &mut Textures) -> Vec<Event> {
    textures.retain(|p| shown(view, p));
    if let Some(wait) = view.next_frame_in {
        ui.ctx().request_repaint_after(wait);
    }
    let mut events = Vec::new();
    if view.show.is_some() {
        show_alone(ui, view, textures, &mut events);
        return events;
    }
    egui::Panel::bottom("key_line")
        .resizable(false)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(BACKGROUND).inner_margin(6.0))
        .show(ui, |ui| {
            show_key_line(ui, view, &mut events);
        });
    if !view.band.is_empty() && view.overview.is_none() && !view.settings.band_hidden {
        egui::Panel::bottom("band")
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(BACKGROUND).inner_margin(6.0))
            .show(ui, |ui| {
                show_band(ui, &view.band, view.band_highlight, textures, &mut events);
                show_diode(ui, Focus::Band, view);
            });
    }
    if let Some(toolbar) = view.toolbar
        && view.overview.is_none()
    {
        egui::Panel::top("toolbar")
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(BACKGROUND).inner_margin(6.0))
            .show(ui, |ui| {
                tools::show_toolbar(
                    ui,
                    toolbar,
                    view.edits.as_ref(),
                    view.export.as_ref(),
                    &mut events,
                );
            });
    }
    if let Some(column) = &view.dir_column {
        egui::Panel::left("dir_column")
            .resizable(false)
            .exact_size(DIR_COLUMN_WIDTH)
            .frame(egui::Frame::NONE.fill(BACKGROUND).inner_margin(6.0))
            .show(ui, |ui| {
                show_dir_column(
                    ui,
                    column,
                    &view.protected,
                    view.focus == Focus::Dirs,
                    &mut events,
                );
                show_diode(ui, Focus::Dirs, view);
            });
    }
    if let Some(metadata) = &view.metadata {
        egui::Panel::right("metadata")
            .resizable(false)
            .exact_size(METADATA_WIDTH)
            .frame(egui::Frame::NONE.fill(BACKGROUND).inner_margin(6.0))
            .show(ui, |ui| show_metadata(ui, metadata, &mut events));
    }
    // What is left for the picture; the collection's pane sits in its corner.
    let central = ui.available_rect_before_wrap();
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(BACKGROUND))
        .show(ui, |ui| {
            if let Some(preview) = view
                .bin_preview
                .as_ref()
                .filter(|_| view.overview.is_some())
            {
                show_bin_preview(ui, preview, textures);
                show_diode(ui, Focus::Image, view);
                return;
            }
            if let Some(gallery) = &view.overview {
                let side = view.settings.thumbnail_size;
                overview::show_overview(ui, gallery, side, textures, &mut events);
                show_diode(ui, Focus::Image, view);
                return;
            }
            let size = ui.max_rect().size();
            let viewport = Points {
                x: size.x,
                y: size.y,
            };
            if viewport != view.viewport {
                events.push(Event::Viewport(viewport));
            }
            match &view.screen {
                Screen::Loading { .. } | Screen::Listing { .. } => {}
                Screen::Image { path, image } => {
                    let shown = Shown {
                        path,
                        image,
                        rotation: view.rotation,
                        // A click with the toolbar shown draws instead.
                        clickable: view.video.is_some() && view.toolbar.is_none(),
                        drawing: view.toolbar.is_some(),
                        edits: view.edits.as_ref(),
                        crop: view.crop,
                        export: view.export.as_ref(),
                    };
                    show_image(ui, &shown, view.zoom, textures, &mut events);
                    if let Some(video) = &view.video {
                        show_video(ui, video, path, view.toolbar.is_none(), &mut events);
                    }
                    if let Some(jump) = &view.jump {
                        show_jump(ui, jump, &mut events);
                    }
                }
                Screen::Error { path, message } => {
                    show_error(ui, path.as_deref(), message, &mut events);
                }
            }
            if view.toolbar.is_none() && view.save_dialog.is_none() {
                show_edge_arrows(ui, &mut events);
            }
            if let Some(cat) = view.cat {
                show_cat(ui, cat);
            }
            if let Some(inner) = view.inner {
                show_inner(ui, inner);
            }
            if let Some(kind) = view.motion {
                show_motion(ui, kind);
            }
            show_diode(ui, Focus::Image, view);
        });
    if !view.collection.is_empty() {
        show_collection(ui.ctx(), central, view, textures, &mut events);
    }
    if let (Some(dialog), Screen::Image { path, .. }) = (&view.save_dialog, &view.screen) {
        tools::show_save_dialog(ui.ctx(), &folder::file_name(path), dialog, &mut events);
    }
    if let Some(asked) = &view.trash_section {
        show_trash_section(ui.ctx(), asked, &mut events);
    }
    if let Some(clash) = &view.paste_clash {
        show_paste_clash(ui.ctx(), clash, &mut events);
    }
    if view.finishing_trash {
        show_finishing_trash(ui.ctx());
    }
    if let Some(about) = &view.about {
        show_about(ui.ctx(), about, &mut events);
    } else if view.settings_open {
        show_settings(
            ui.ctx(),
            &view.settings,
            view.settings_error.as_deref(),
            view.defaults.as_ref(),
            &mut events,
        );
    }
    events
}

/// How long a note over the picture is fully seen, and how long it fades
/// after that, in seconds.
const NOTE_SEEN: f64 = 1.5;
const NOTE_FADE: f64 = 0.5;

/// Movie mode: the picture alone on black, as large as the screen allows,
/// and the note of the last key over it for a moment.
fn show_alone(ui: &mut egui::Ui, view: &View, textures: &mut Textures, events: &mut Vec<Event>) {
    if view.show.is_some_and(|show| show.keys) {
        egui::Panel::bottom("show_keys")
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(BACKGROUND).inner_margin(6.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (index, hint) in view.key_line.keys.iter().enumerate() {
                        show_hint(ui, index, hint, events);
                        ui.add_space(12.0);
                    }
                });
            });
    }
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(Color32::BLACK))
        .show(ui, |ui| {
            let area = ui.max_rect();
            if let Screen::Image { path, image } = &view.screen {
                let texture = textures.get(ui.ctx(), path, image);
                let rect = filling(area, image.width as f32, image.height as f32);
                let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                ui.painter().image(texture.id(), rect, uv, Color32::WHITE);
                let name = folder::file_name(path);
                ui.allocate_rect(rect, egui::Sense::hover())
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &name));
            }
            // The photo the slideshow leaves, over the one it goes to.
            if let Some(blend) = &view.blend {
                let texture = textures.get(ui.ctx(), &blend.path, &blend.image);
                let size = (blend.image.width as f32, blend.image.height as f32);
                let rect = filling(area, size.0, size.1);
                let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                let tint = Color32::WHITE.gamma_multiply(blend.opacity.clamp(0.0, 1.0));
                ui.painter().image(texture.id(), rect, uv, tint);
            }
            if let Some(note) = &view.note {
                show_note(ui, note, area);
            }
            if let Some(jump) = &view.jump {
                show_jump(ui, jump, events);
            }
        });
}

/// The field of the time to jump to, in the middle of the picture. It has
/// the keyboard while it shows: `Return` jumps, `Esc` or a click elsewhere
/// closes it.
fn show_jump(ui: &mut egui::Ui, jump: &JumpView, events: &mut Vec<Event>) {
    let area = ui.max_rect();
    let rect = egui::Rect::from_center_size(area.center(), egui::vec2(320.0, 84.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        egui::Frame::NONE
            .fill(ANIMATED_BADGE)
            .corner_radius(6.0)
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let label = ui.label(RichText::new(JUMP_LABEL).color(TEXT));
                    // Read before the field takes them.
                    let (enter, escape) = ui.input(|i| {
                        (
                            i.key_pressed(egui::Key::Enter),
                            i.key_pressed(egui::Key::Escape),
                        )
                    });
                    let mut typed = jump.text.clone();
                    let field = ui
                        .add(egui::TextEdit::singleline(&mut typed).desired_width(100.0))
                        .labelled_by(label.id);
                    if typed != jump.text {
                        events.push(Event::JumpEdited(typed));
                    }
                    if enter {
                        events.push(Event::JumpEntered);
                    } else if escape || field.clicked_elsewhere() {
                        events.push(Event::JumpClosed);
                    }
                    // `Return` takes the keyboard from the field; what is no
                    // time is typed on.
                    if !field.has_focus() {
                        field.request_focus();
                    }
                });
                if jump.error {
                    ui.label(RichText::new(JUMP_FORMAT_ERROR).color(ERROR_TEXT));
                }
            });
    });
}

/// The label of the field of the time to jump to.
const JUMP_LABEL: &str = "Jump to";

/// The largest rectangle of the proportions `width` to `height` inside
/// `area`, centred; `area` itself for a picture without a size.
fn filling(area: egui::Rect, width: f32, height: f32) -> egui::Rect {
    if width <= 0.0 || height <= 0.0 {
        return area;
    }
    let scale = (area.width() / width).min(area.height() / height);
    egui::Rect::from_center_size(area.center(), egui::vec2(width * scale, height * scale))
}

/// A note over the lower part of the picture: seen for a moment, then it
/// fades, unless it stays.
fn show_note(ui: &mut egui::Ui, note: &Note, area: egui::Rect) {
    let now = ui.input(|i| i.time);
    let id = egui::Id::unique("note over the picture since");
    // When this note was first drawn.
    let since = match ui.data(|d| d.get_temp::<(u64, f64)>(id)) {
        Some((serial, since)) if serial == note.serial => since,
        _ => {
            ui.data_mut(|d| d.insert_temp(id, (note.serial, now)));
            now
        }
    };
    let opacity = if note.stays {
        1.0
    } else {
        let left = 1.0 - (now - since - NOTE_SEEN) / NOTE_FADE;
        if left <= 0.0 {
            return;
        }
        ui.ctx().request_repaint();
        left.min(1.0) as f32
    };
    let at = egui::pos2(area.center().x, area.max.y - area.height() / 8.0);
    let rect = egui::Rect::from_center_size(at, egui::vec2(area.width(), 40.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.set_opacity(opacity);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(&note.text)
                    .color(TEXT)
                    .background_color(ANIMATED_BADGE)
                    .size(22.0),
            );
        });
    });
}

/// Whether `path` is drawn by `view`, so its texture is still needed. While
/// the overview is open every texture may be; the thumbnails the core drops
/// go with their pixels.
fn shown(view: &View, path: &Path) -> bool {
    let current = matches!(&view.screen, Screen::Image { path: p, .. } if p == path);
    let blending = view.blend.as_ref().is_some_and(|b| b.path == path);
    current
        || blending
        || view.overview.is_some()
        || view.band.iter().any(|t| t.path == path)
        || view.collection.iter().any(|c| c.path == path)
}

/// The side of a thumbnail in the collection's pane.
const COLLECTED_SIDE: f32 = 64.0;
/// The line below a thumbnail saying what becomes of the file.
const COLLECTED_MARK: f32 = 18.0;
/// How many thumbnails the collection's pane shows at most.
const COLLECTED_ACROSS: usize = 6;
/// The space between the thumbnails and around them.
const COLLECTED_GAP: f32 = 8.0;
/// The line of the pane's title.
const COLLECTED_TITLE: f32 = 22.0;

/// The pane of the collection in the bottom right corner of `central`: the
/// collected files as thumbnails, each saying whether it is to be copied or
/// moved, the picked one framed while the pane has the focus. With more
/// files than fit, the ones around the picked file show, or the newest
/// while the pane has no focus. A click picks a file.
fn show_collection(
    ctx: &egui::Context,
    central: egui::Rect,
    view: &View,
    textures: &mut Textures,
    events: &mut Vec<Event>,
) {
    let count = view.collection.len();
    let room = ((central.width() - 4.0 * COLLECTED_GAP) / (COLLECTED_SIDE + COLLECTED_GAP)).floor();
    let across = count.min(COLLECTED_ACROSS).min(room.max(1.0) as usize);
    let first = match view.collection_selected {
        Some(picked) => picked
            .saturating_sub(across / 2)
            .min(count.saturating_sub(across)),
        None => count.saturating_sub(across),
    };
    let title = match count {
        1 => "Collection · 1 file".to_owned(),
        count => format!("Collection · {count} files"),
    };
    let width = (across as f32 * (COLLECTED_SIDE + COLLECTED_GAP) + COLLECTED_GAP).max(170.0);
    let height = COLLECTED_TITLE + COLLECTED_SIDE + COLLECTED_MARK + 2.0 * COLLECTED_GAP;
    let pane = egui::Rect::from_min_size(
        egui::pos2(central.max.x - 12.0 - width, central.max.y - 12.0 - height),
        egui::vec2(width, height),
    );
    let focused = view.collection_selected.is_some();
    let stroke = if focused {
        HIGHLIGHT
    } else {
        HIGHLIGHT_UNFOCUSED
    };
    egui::Area::new(egui::Id::unique("collection"))
        .order(egui::Order::Foreground)
        .fixed_pos(pane.min)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(pane.size(), egui::Sense::hover());
            ui.painter().rect(
                rect,
                4.0,
                BACKGROUND,
                egui::Stroke::new(1.0, stroke),
                egui::StrokeKind::Inside,
            );
            let heading = egui::Rect::from_min_size(
                egui::pos2(rect.min.x + COLLECTED_GAP, rect.min.y + 4.0),
                egui::vec2(width - 2.0 * COLLECTED_GAP, COLLECTED_TITLE),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(heading), |ui| {
                ui.label(RichText::new(title).color(TEXT).strong());
            });
            let files = view.collection.iter().enumerate().skip(first).take(across);
            for (slot, (index, file)) in files.enumerate() {
                let min = egui::pos2(
                    rect.min.x + COLLECTED_GAP + slot as f32 * (COLLECTED_SIDE + COLLECTED_GAP),
                    rect.min.y + COLLECTED_TITLE + COLLECTED_GAP,
                );
                let picked = view.collection_selected == Some(index);
                if show_collected(ui, index, file, min, picked, textures) {
                    events.push(Event::CollectedClicked(index));
                }
            }
        });
}

/// One file of the collection's pane: its thumbnail, a placeholder while it
/// is made or when it cannot be, and below it whether the file is copied or
/// moved. Whether it was clicked.
fn show_collected(
    ui: &mut egui::Ui,
    index: usize,
    file: &Collected,
    min: egui::Pos2,
    picked: bool,
    textures: &mut Textures,
) -> bool {
    let name = folder::file_name(&file.path);
    let (mark, color) = match file.mark {
        Fate::Copy => ("copy", DIM_TEXT),
        Fate::Move => ("move", NOTICE_TEXT),
    };
    let size = egui::vec2(COLLECTED_SIDE, COLLECTED_SIDE + COLLECTED_MARK);
    let rect = egui::Rect::from_min_size(min, size);
    let response = ui.interact(
        rect,
        ui.scope_id().with(("collected", index)),
        egui::Sense::click(),
    );
    let area = egui::Rect::from_min_size(rect.min, egui::Vec2::splat(COLLECTED_SIDE));
    match &file.thumbnail {
        Some(Ok(image)) => {
            let texture = textures.get(ui.ctx(), &file.path, image);
            let pixels = egui::vec2(image.width as f32, image.height as f32);
            let fitted = egui::Rect::from_center_size(area.center(), fit(pixels, area.size()));
            egui::Image::new(&texture).paint_at(ui, fitted);
        }
        Some(Err(_)) if !file.video => {
            ui.painter().rect_filled(area, 2.0, BROKEN_TILE);
        }
        _ => {
            ui.painter().rect_filled(area, 2.0, PLACEHOLDER_TILE);
        }
    }
    if file.video {
        paint_play(ui.painter(), area.center(), COLLECTED_SIDE / 6.0);
    }
    ui.painter().text(
        egui::pos2(area.center().x, area.max.y + COLLECTED_MARK / 2.0),
        egui::Align2::CENTER_CENTER,
        mark,
        egui::FontId::proportional(12.0),
        color,
    );
    if picked {
        ui.painter().rect_stroke(
            area,
            2.0,
            egui::Stroke::new(3.0, BAND_HIGHLIGHT),
            egui::StrokeKind::Inside,
        );
    }
    let label = format!("{name}, to {mark}");
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, picked, label.clone())
    });
    response.clicked()
}

/// The files around the current one as small thumbs, the current one in the
/// middle: ones still loading as a plain placeholder, broken ones as a marked
/// tile, animated ones with a badge, the current one framed and the
/// highlighted one framed wider; a click on a thumb asks the core to show it.
fn show_band(
    ui: &mut egui::Ui,
    band: &[Thumb],
    highlight: Option<usize>,
    textures: &mut Textures,
    events: &mut Vec<Event>,
) {
    let (area, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), THUMB_HEIGHT),
        egui::Sense::hover(),
    );
    let sizes: Vec<egui::Vec2> = band
        .iter()
        .map(|thumb| match &thumb.image {
            Some(image) => fit(
                egui::vec2(image.width as f32, image.height as f32),
                egui::vec2(THUMB_HEIGHT * 2.0, THUMB_HEIGHT),
            ),
            None => egui::Vec2::splat(THUMB_HEIGHT),
        })
        .collect();
    let gap = ui.spacing().item_spacing.x;
    // The current thumb is centred; the others line up beside it, so the ends
    // of a folder leave their side empty.
    let current = band.iter().position(|t| t.current).unwrap_or(0);
    let before: f32 = sizes.iter().take(current).map(|s| s.x + gap).sum();
    let current_width = sizes.get(current).map_or(0.0, |s| s.x);
    let mut left = area.center().x - current_width / 2.0 - before;
    for (index, (thumb, size)) in band.iter().zip(sizes).enumerate() {
        let rect = egui::Rect::from_min_size(egui::pos2(left, area.min.y), size);
        left += size.x + gap;
        let response = ui.interact(
            rect,
            ui.scope_id().with(("thumb", &thumb.path)),
            egui::Sense::click(),
        );
        let name = folder::file_name(&thumb.path);
        let painter = ui.painter_at(area);
        let label = match &thumb.image {
            Some(image) => {
                let texture = textures.get(ui.ctx(), &thumb.path, image);
                egui::Image::new(&texture).paint_at(ui, rect);
                if thumb.video {
                    paint_play(&painter, rect.center(), THUMB_HEIGHT / 5.0);
                    format!("{name} (video)")
                } else if thumb.animated {
                    paint_animated_badge(&painter, rect);
                    format!("{name} (animated)")
                } else if let Some(kind) = thumb.motion {
                    paint_motion_badge(&painter, rect, kind);
                    let kind = motion_name(kind).to_lowercase();
                    format!("{name} ({kind})")
                } else if thumb.images > 1 {
                    paint_images_badge(&painter, rect, thumb.images);
                    format!("{name} ({} images)", thumb.images)
                } else {
                    name
                }
            }
            None if thumb.loading => {
                painter.rect_filled(rect, 2.0, PLACEHOLDER_TILE);
                format!("{name} (loading)")
            }
            // A file coming back from the trash: an empty frame until it is.
            None if thumb.trash.is_some() => {
                painter.rect_stroke(
                    rect,
                    2.0,
                    egui::Stroke::new(1.0, PLACEHOLDER_TILE),
                    egui::StrokeKind::Inside,
                );
                name
            }
            None => {
                painter.rect_filled(rect, 2.0, BROKEN_TILE);
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "!",
                    egui::FontId::proportional(32.0),
                    ERROR_TEXT,
                );
                format!("{name} (error)")
            }
        };
        let label = match thumb.trash {
            Some(TrashMark::Going) => format!("{label}, on its way to the trash"),
            Some(TrashMark::ComingBack) => format!("{label}, coming back from the trash"),
            Some(TrashMark::Restoring) => format!("{label}, an empty frame until it is back"),
            None => label,
        };
        if let Some(mark) = thumb.trash {
            paint_bin(
                &painter,
                rect,
                thumb.image.is_some(),
                mark == TrashMark::ComingBack,
            );
        }
        if thumb.current {
            painter.rect_stroke(
                rect.expand(2.0),
                2.0,
                egui::Stroke::new(2.0, CURRENT_MARK),
                egui::StrokeKind::Outside,
            );
        }
        let highlighted = highlight == Some(index);
        if highlighted {
            painter.rect_stroke(
                rect.expand(4.0),
                3.0,
                egui::Stroke::new(2.0, BAND_HIGHLIGHT),
                egui::StrokeKind::Outside,
            );
        }
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, true, thumb.current, label.clone())
        });
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_selected(highlighted));
        if response.clicked() && thumb.trash.is_none() {
            events.push(Event::Show(thumb.path.clone()));
        }
    }
}

/// The badge of an animated thumb in its bottom left corner: a row of film
/// frames.
fn paint_animated_badge(painter: &egui::Painter, rect: egui::Rect) {
    let badge = egui::Rect::from_min_size(
        egui::pos2(rect.min.x + 3.0, rect.max.y - 13.0),
        egui::vec2(22.0, 10.0),
    );
    painter.rect_filled(badge, 2.0, ANIMATED_BADGE);
    for offset in [2.0, 8.5, 15.0] {
        let left = badge.min.x + offset;
        let frame =
            egui::Rect::from_min_size(egui::pos2(left, badge.min.y + 2.0), egui::vec2(5.0, 6.0));
        painter.rect_filled(frame, 1.0, ANIMATED_MARK);
    }
}

/// A play triangle in a dark disc of `radius` around `center`.
fn paint_play(painter: &egui::Painter, center: egui::Pos2, radius: f32) {
    painter.circle_filled(center, radius, ANIMATED_BADGE);
    let side = radius * 0.5;
    let points = vec![
        egui::pos2(center.x - side * 0.6, center.y - side),
        egui::pos2(center.x + side, center.y),
        egui::pos2(center.x - side * 0.6, center.y + side),
    ];
    painter.add(egui::Shape::convex_polygon(
        points,
        ANIMATED_MARK,
        egui::Stroke::NONE,
    ));
}

/// A file between its place and the trash: the picture `rect` dimmed if
/// `dim`, a bin in its top right corner; coming `back`, the bin with an
/// arrow up beside it.
fn paint_bin(painter: &egui::Painter, rect: egui::Rect, dim: bool, back: bool) {
    if dim {
        painter.rect_filled(rect, 0.0, BIN_DIM);
    }
    let center = egui::pos2(rect.max.x - 16.0, rect.min.y + 16.0);
    painter.circle_filled(center, 13.0, ANIMATED_BADGE);
    let shift = if back { 3.0 } else { 0.0 };
    let (x, y) = (center.x - shift, center.y);
    if back {
        let (ax, stroke) = (center.x + 7.0, egui::Stroke::new(2.0, TEXT));
        painter.line_segment([egui::pos2(ax, y + 7.0), egui::pos2(ax, y - 5.0)], stroke);
        let head = vec![
            egui::pos2(ax, y - 8.0),
            egui::pos2(ax + 3.5, y - 3.5),
            egui::pos2(ax - 3.5, y - 3.5),
        ];
        painter.add(egui::Shape::convex_polygon(head, TEXT, egui::Stroke::NONE));
    }
    let lid = egui::Stroke::new(2.0, HIGHLIGHT);
    painter.line_segment(
        [egui::pos2(x - 7.0, y - 5.0), egui::pos2(x + 7.0, y - 5.0)],
        lid,
    );
    painter.line_segment(
        [egui::pos2(x - 2.0, y - 7.5), egui::pos2(x + 2.0, y - 7.5)],
        lid,
    );
    let body = vec![
        egui::pos2(x - 5.5, y - 3.0),
        egui::pos2(x + 5.5, y - 3.0),
        egui::pos2(x + 4.0, y + 8.0),
        egui::pos2(x - 4.0, y + 8.0),
    ];
    painter.add(egui::Shape::convex_polygon(
        body,
        HIGHLIGHT,
        egui::Stroke::NONE,
    ));
}

/// The badge of a multi-image thumb in its bottom left corner: how many
/// images the file holds.
fn paint_images_badge(painter: &egui::Painter, rect: egui::Rect, images: usize) {
    let badge = egui::Rect::from_min_size(
        egui::pos2(rect.min.x + 3.0, rect.max.y - 15.0),
        egui::vec2(22.0, 12.0),
    );
    painter.rect_filled(badge, 2.0, ANIMATED_BADGE);
    painter.text(
        badge.center(),
        egui::Align2::CENTER_CENTER,
        images.to_string(),
        egui::FontId::proportional(10.0),
        ANIMATED_MARK,
    );
}

/// The badge of a Live Photo or Motion Photo thumb in its bottom left corner.
fn paint_motion_badge(painter: &egui::Painter, rect: egui::Rect, kind: MotionKind) {
    let text = match kind {
        MotionKind::LivePhoto => "LIVE",
        MotionKind::MotionPhoto => "MOTION",
    };
    let badge = egui::Rect::from_min_size(
        egui::pos2(rect.min.x + 3.0, rect.max.y - 15.0),
        egui::vec2(40.0, 12.0),
    );
    painter.rect_filled(badge, 2.0, ANIMATED_BADGE);
    painter.text(
        badge.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(9.0),
        ANIMATED_MARK,
    );
}

/// What a photo with a video of the moment is called.
fn motion_name(kind: MotionKind) -> &'static str {
    match kind {
        MotionKind::LivePhoto => "Live Photo",
        MotionKind::MotionPhoto => "Motion Photo",
    }
}

/// The current folder's name over its subfolders, the highlighted one painted
/// The name of a folder in the dir column; the root's is its path.
fn folder_name(dir: &Path) -> String {
    match folder::file_name(dir) {
        name if name.is_empty() => dir.display().to_string(),
        name => name,
    }
}

/// brighter while the column has the focus.
fn show_dir_column(
    ui: &mut egui::Ui,
    column: &DirColumn,
    protected: &BTreeSet<PathBuf>,
    focused: bool,
    events: &mut Vec<Event>,
) {
    ui.label(
        RichText::new(folder_name(&column.dir))
            .color(TEXT)
            .strong()
            .size(15.0),
    );
    ui.add_space(4.0);
    if let Some(error) = &column.error {
        ui.label(RichText::new(error).color(ERROR_TEXT));
        copy_button(ui, error, Some(&column.dir), events);
    }
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            let font = egui::FontId::proportional(14.0);
            let row_height = ui.ctx().fonts_mut(|f| f.row_height(&font)) + 6.0;
            // Up, unless the current folder is the root, which stands alone.
            let current = column.highlight.and_then(|i| column.dirs.get(i));
            if current.is_some_and(|dir| *dir != column.dir) {
                let size = egui::vec2(ui.available_width(), row_height);
                let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
                if response.hovered() {
                    ui.painter().rect_filled(rect, 3.0, HIGHLIGHT_UNFOCUSED);
                }
                ui.painter().text(
                    egui::pos2(rect.min.x + 6.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    "..",
                    font.clone(),
                    DIM_TEXT,
                );
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, ".."));
                if response.clicked() {
                    events.push(Event::FolderUp);
                }
            }
            for (index, dir) in column.dirs.iter().enumerate() {
                let name = folder_name(dir);
                // An archive shows in a colour of its own, one protected by
                // a password in another.
                let protected = protected.contains(dir);
                let text = if protected {
                    PROTECTED_TEXT
                } else if archive::is_archive(dir) {
                    ARCHIVE_TEXT
                } else {
                    TEXT
                };
                let highlighted = column.highlight == Some(index);
                let size = egui::vec2(ui.available_width(), row_height);
                let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
                let fg = match (highlighted, focused) {
                    (true, true) => {
                        ui.painter().rect_filled(rect, 3.0, HIGHLIGHT);
                        HIGHLIGHT_TEXT
                    }
                    (true, false) => {
                        ui.painter().rect_filled(rect, 3.0, HIGHLIGHT_UNFOCUSED);
                        text
                    }
                    (false, _) => {
                        if response.hovered() {
                            ui.painter().rect_filled(rect, 3.0, HIGHLIGHT_UNFOCUSED);
                        }
                        text
                    }
                };
                ui.painter().text(
                    egui::pos2(rect.min.x + 6.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    &name,
                    font.clone(),
                    fg,
                );
                let label = if protected {
                    format!("{name} (archive, protected by a password)")
                } else if archive::is_archive(dir) {
                    format!("{name} (archive)")
                } else {
                    name.clone()
                };
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, true, highlighted, label.clone())
                });
                if response.double_clicked() {
                    events.push(Event::FolderDoubleClicked(dir.clone()));
                } else if response.clicked() {
                    events.push(Event::FolderClicked(dir.clone()));
                }
                // Only when needed: scrolling every frame never settles.
                if highlighted && !ui.clip_rect().contains_rect(rect) {
                    ui.scroll_to_rect(rect, None);
                }
            }
        });
}

/// The metadata of the current file, read-only but for the capture date,
/// whose field reports every change and `Return`, with the buttons that
/// remove the location or all EXIF.
fn show_metadata(ui: &mut egui::Ui, metadata: &MetadataView, events: &mut Vec<Event>) {
    ui.label(RichText::new("Metadata").color(TEXT).strong().size(15.0));
    ui.add_space(4.0);
    if metadata.reading {
        ui.label(RichText::new("Reading…").color(DIM_TEXT));
    }
    let row = |ui: &mut egui::Ui, label: &str, value: &str| {
        ui.label(RichText::new(label).color(DIM_TEXT));
        ui.label(RichText::new(value).color(TEXT));
        ui.end_row();
    };
    egui::Grid::new("metadata_fields")
        .num_columns(2)
        .spacing(egui::vec2(12.0, 4.0))
        .show(ui, |ui| {
            for field in &metadata.file {
                row(ui, field.label, &field.value);
            }
            if metadata.reading {
                return;
            }
            let label = ui.label(RichText::new(CAPTURED_LABEL).color(DIM_TEXT));
            match &metadata.date {
                Some(date) => {
                    let mut typed = date.clone();
                    let field = ui
                        .add_enabled(
                            !metadata.writing,
                            egui::TextEdit::singleline(&mut typed).desired_width(150.0),
                        )
                        .labelled_by(label.id);
                    if typed != *date {
                        events.push(Event::DateEdited(typed));
                    }
                    if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        events.push(Event::DateEntered);
                    }
                }
                None => {
                    ui.label(RichText::new("no capture date").color(TEXT));
                }
            }
            ui.end_row();
            for field in &metadata.exif {
                row(ui, field.label, &field.value);
            }
        });
    if !metadata.reading {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            for (label, enabled, strip) in [
                (
                    "Remove location",
                    metadata.can_remove_location,
                    Strip::Location,
                ),
                ("Remove all EXIF", metadata.can_remove_exif, Strip::AllExif),
            ] {
                let color = if enabled { TEXT } else { DIM_TEXT };
                let button = egui::Button::new(RichText::new(label).color(color));
                if ui.add_enabled(enabled, button).clicked() {
                    events.push(Event::RemoveMetadata(strip));
                }
            }
        });
    }
    if let Some(error) = &metadata.error {
        ui.add_space(4.0);
        ui.label(RichText::new(error).color(ERROR_TEXT));
        copy_button(ui, error, None, events);
    }
}

/// The settings screen over the dimmed window; a changed value is reported
/// with all settings. Closing it is the core's business.
fn show_settings(
    ctx: &egui::Context,
    values: &Settings,
    error: Option<&str>,
    defaults: Option<&Defaults>,
    events: &mut Vec<Event>,
) {
    egui::Modal::new(egui::Id::unique("settings"))
        .frame(
            egui::Frame::NONE
                .fill(BACKGROUND)
                .inner_margin(24.0)
                .corner_radius(8.0),
        )
        .show(ctx, |ui| {
            ui.set_width(SETTINGS_WIDTH);
            // Taller than a small window: the whole screen scrolls.
            let height = ui.ctx().content_rect().height() - 64.0;
            egui::ScrollArea::vertical()
                .max_height(height.max(120.0))
                .min_scrolled_height(height.max(120.0))
                .show(ui, |ui| settings_body(ui, values, error, defaults, events));
        });
}

/// The content of the settings screen.
fn settings_body(
    ui: &mut egui::Ui,
    values: &Settings,
    error: Option<&str>,
    defaults: Option<&Defaults>,
    events: &mut Vec<Event>,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Settings").color(TEXT).strong().size(20.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let link = egui::Button::new(RichText::new("About pixpixpix").color(TEXT));
            if ui.add(link).clicked() {
                events.push(Event::OpenAbout);
            }
        });
    });
    ui.add_space(8.0);
    let mut changed = values.clone();
    settings_section(ui, "Browsing", |ui| {
        settings_grid(ui, "browsing", |ui| {
            let label = ui.label(RichText::new(CACHE_LABEL).color(TEXT));
            ui.add(egui::Slider::new(
                &mut changed.cache_per_side,
                settings::CACHE_PER_SIDE,
            ))
            .labelled_by(label.id);
            ui.end_row();
        });
    });
    settings_section(ui, "Slideshow", |ui| {
        settings_grid(ui, "slideshow", |ui| {
            let label = ui.label(RichText::new(SLIDE_LABEL).color(TEXT));
            ui.add(egui::Slider::new(
                &mut changed.slide_seconds,
                settings::SLIDE_SECONDS,
            ))
            .labelled_by(label.id);
            ui.end_row();
            let label = ui.label(RichText::new(BLEND_LABEL).color(TEXT));
            ui.add(egui::Slider::new(
                &mut changed.blend_seconds,
                settings::BLEND_SECONDS,
            ))
            .labelled_by(label.id);
            ui.end_row();
        });
    });
    settings_section(ui, "Other apps", |ui| {
        settings_grid(ui, "apps", |ui| {
            app_field(ui, IMAGE_APP_LABEL, &mut changed.image_app);
            app_field(ui, VIDEO_APP_LABEL, &mut changed.video_app);
        });
        ui.add_space(6.0);
        ui.label(RichText::new(APP_HINT).color(DIM_TEXT));
    });
    if changed != *values {
        events.push(Event::SettingsChanged(changed));
    }
    if let Some(error) = error {
        ui.add_space(12.0);
        ui.label(RichText::new(error).color(ERROR_TEXT));
        copy_button(ui, error, None, events);
    }
    settings_section(ui, "Default apps", |ui| {
        show_defaults(ui, defaults, &values.earlier_defaults, events);
    });
}

/// The default app of every file type: switches for all images and all
/// videos, then a row per type offering pixpixpix or the app it replaced.
fn show_defaults(
    ui: &mut egui::Ui,
    defaults: Option<&Defaults>,
    earlier: &BTreeMap<String, String>,
    events: &mut Vec<Event>,
) {
    let Some(defaults) = defaults else {
        ui.label(RichText::new("Looking\u{2026}").color(DIM_TEXT));
        return;
    };
    if defaults.read_only {
        ui.label(
            RichText::new("The Flatpak cannot change default apps; the system settings can.")
                .color(DIM_TEXT),
        );
    }
    let enabled = !defaults.read_only;
    ui.horizontal(|ui| {
        for (video, label) in [
            (false, "pixpixpix for all images"),
            (true, "pixpixpix for all videos"),
        ] {
            let rows: Vec<&DefaultRow> =
                defaults.rows.iter().filter(|r| r.video == video).collect();
            let mut all = rows.iter().all(|r| r.ours);
            let response = ui.add_enabled(
                enabled,
                egui::Checkbox::new(&mut all, RichText::new(label).color(TEXT)),
            );
            if response.changed() {
                events.push(Event::SetDefaults {
                    names: rows.iter().map(|r| r.name.clone()).collect(),
                    ours: all,
                });
            }
        }
    });
    ui.add_space(6.0);
    let name = |app: &String| {
        defaults
            .names
            .get(app)
            .cloned()
            .unwrap_or_else(|| app.clone())
    };
    egui::ScrollArea::vertical()
        .max_height(150.0)
        .show(ui, |ui| {
            settings_grid(ui, "defaults", |ui| {
                for row in &defaults.rows {
                    let label = ui.label(RichText::new(&row.name).color(TEXT));
                    let shown = match (&row.current, row.ours) {
                        (_, true) => "pixpixpix".to_owned(),
                        (Some(app), false) => name(app),
                        (None, false) => "none".to_owned(),
                    };
                    let other = earlier.get(&row.name).filter(|_| row.ours).map(name);
                    ui.add_enabled_ui(enabled, |ui| {
                        egui::ComboBox::from_id_salt(("default", &row.name))
                            .selected_text(RichText::new(&shown).color(TEXT))
                            .width(220.0)
                            .show_ui(ui, |ui| {
                                if ui.selectable_label(row.ours, "pixpixpix").clicked() && !row.ours
                                {
                                    events.push(Event::SetDefaults {
                                        names: vec![row.name.clone()],
                                        ours: true,
                                    });
                                }
                                if let Some(other) = &other
                                    && ui.selectable_label(false, other).clicked()
                                {
                                    events.push(Event::SetDefaults {
                                        names: vec![row.name.clone()],
                                        ours: false,
                                    });
                                }
                            })
                            .response
                            .labelled_by(label.id);
                    });
                    ui.end_row();
                }
            });
        });
    if let Some(error) = &defaults.error {
        ui.label(RichText::new(error).color(ERROR_TEXT));
        copy_button(ui, error, None, events);
    }
}

/// A file of the bin view shown large, fitted to the main area.
fn show_bin_preview(ui: &mut egui::Ui, preview: &BinPreview, textures: &mut Textures) {
    let name = folder::file_name(&preview.path);
    match &preview.image {
        None => show_status(ui, "Loading\u{2026}"),
        Some(Err(message)) => {
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new(format!("{name}: {message}")).color(ERROR_TEXT));
            });
        }
        Some(Ok(image)) => {
            let area = ui.max_rect();
            let texture = textures.get(ui.ctx(), &preview.path, image);
            let size = fit(
                egui::vec2(image.width as f32, image.height as f32),
                area.size(),
            );
            let rect = egui::Rect::from_center_size(area.center(), size);
            let response = ui.allocate_rect(rect, egui::Sense::hover());
            egui::Image::new(&texture).paint_at(ui, rect);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &name));
        }
    }
}

/// Quitting waits for the trash: says so in the middle of the window, which
/// stays usable.
fn show_finishing_trash(ctx: &egui::Context) {
    egui::Area::new(egui::Id::unique("finishing the trash"))
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .order(egui::Order::Foreground)
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.label(RichText::new("Finishing the trash…").color(TEXT).size(18.0));
            });
        });
}

/// The question before `Shift`+`d` trashes every file of a folder.
fn show_trash_section(ctx: &egui::Context, asked: &TrashSection, events: &mut Vec<Event>) {
    egui::Modal::new(egui::Id::unique("trash section"))
        .frame(
            egui::Frame::NONE
                .fill(BACKGROUND)
                .inner_margin(24.0)
                .corner_radius(8.0),
        )
        .show(ctx, |ui| {
            let files = if asked.count == 1 {
                "the 1 file".to_owned()
            } else {
                format!("all {} files", asked.count)
            };
            ui.label(
                RichText::new(format!(
                    "Trash {files} in \u{201c}{}\u{201d}?",
                    folder_name(&asked.dir)
                ))
                .color(TEXT)
                .strong()
                .size(18.0),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new("Its subfolders stay. u brings the files back.").color(DIM_TEXT),
            );
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Trash").color(TEXT)).clicked() {
                    events.push(Event::TrashSection(true));
                }
                if ui.button(RichText::new("Keep").color(TEXT)).clicked() {
                    events.push(Event::TrashSection(false));
                }
            });
        });
}

/// The question about a pasted file whose name is taken in the folder:
/// rename, replace or skip.
fn show_paste_clash(ctx: &egui::Context, clash: &PasteClash, events: &mut Vec<Event>) {
    egui::Modal::new(egui::Id::unique("paste clash"))
        .frame(
            egui::Frame::NONE
                .fill(BACKGROUND)
                .inner_margin(24.0)
                .corner_radius(8.0),
        )
        .show(ctx, |ui| {
            ui.label(
                RichText::new(format!(
                    "\u{201c}{}\u{201d} is already in \u{201c}{}\u{201d}",
                    clash.name,
                    folder_name(&clash.dir)
                ))
                .color(TEXT)
                .strong()
                .size(18.0),
            );
            ui.add_space(6.0);
            let verb = match clash.mark {
                Fate::Copy => "copied",
                Fate::Move => "moved",
            };
            let more = match clash.more {
                0 => String::new(),
                1 => " One more file waits with the same question.".to_owned(),
                more => format!(" {more} more files wait with the same question."),
            };
            ui.label(
                RichText::new(format!(
                    "Rename lands the {verb} file under a free name. Replace sends the file \
                     that is there to the trash. Skip leaves the file in the collection.{more}"
                ))
                .color(DIM_TEXT),
            );
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                let choices = [
                    ("Rename", ClashChoice::Rename),
                    ("Replace", ClashChoice::Replace),
                    ("Skip", ClashChoice::Skip),
                ];
                for (label, choice) in choices {
                    if ui.button(RichText::new(label).color(TEXT)).clicked() {
                        events.push(Event::PasteClash(choice));
                    }
                }
            });
        });
}

/// Where pixpixpix lives.
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// Where the project can be supported.
const KOFI: &str = "https://ko-fi.com/paxel7";
/// The band the name nods to.
const BAND_WIKIPEDIA: &str = "https://en.wikipedia.org/wiki/Pigs_Pigs_Pigs_Pigs_Pigs_Pigs_Pigs";
const BAND_SPOTIFY: &str = "https://open.spotify.com/artist/1F7QDWyZTLGzkyGLgFjEhU";

/// The About page: the icon, name, version, license and links, and the
/// optional libraries, with buttons to copy it all and to go back.
fn show_about(ctx: &egui::Context, about: &About, events: &mut Vec<Event>) {
    egui::Modal::new(egui::Id::unique("about"))
        .frame(
            egui::Frame::NONE
                .fill(BACKGROUND)
                .inner_margin(24.0)
                .corner_radius(8.0),
        )
        .show(ctx, |ui| {
            ui.set_width(SETTINGS_WIDTH);
            ui.horizontal(|ui| {
                if let Some(icon) = icon_texture(ui.ctx()) {
                    ui.add(egui::Image::new(&icon).fit_to_exact_size(egui::Vec2::splat(72.0)));
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new("pixpixpix").color(TEXT).strong().size(22.0));
                    ui.label(
                        RichText::new(format!(
                            "Version {} \u{b7} MIT license",
                            env!("CARGO_PKG_VERSION")
                        ))
                        .color(DIM_TEXT),
                    );
                    ui.horizontal(|ui| {
                        ui.hyperlink_to("GitHub", REPOSITORY);
                        ui.hyperlink_to("Support on Ko-fi", KOFI);
                    });
                });
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("The name nods to the band Pigs Pigs Pigs Pigs Pigs Pigs Pigs:")
                        .color(TEXT),
                );
                ui.hyperlink_to("Wikipedia", BAND_WIKIPEDIA);
                ui.hyperlink_to("Spotify", BAND_SPOTIFY);
            });
            settings_section(ui, "Libraries", |ui| match &about.libraries {
                None => {
                    ui.label(RichText::new("Looking\u{2026}").color(DIM_TEXT));
                }
                Some(libraries) => {
                    settings_grid(ui, "libraries", |ui| {
                        for library in libraries {
                            ui.label(RichText::new(&library.name).color(TEXT).strong());
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&library.needed_for).color(DIM_TEXT));
                                match &library.found {
                                    Some(path) => {
                                        ui.label(RichText::new(path).color(TEXT));
                                    }
                                    None => {
                                        ui.label(RichText::new("missing").color(ERROR_TEXT));
                                        ui.label(RichText::new(&library.hint).color(DIM_TEXT));
                                    }
                                }
                            });
                            ui.end_row();
                        }
                    });
                }
            });
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Copy").color(TEXT)).clicked() {
                    events.push(Event::CopyText(about_text(about)));
                }
                if ui.button(RichText::new("Back").color(TEXT)).clicked() {
                    events.push(Event::CloseAbout);
                }
            });
        });
}

/// What the About page's copy button puts on the clipboard.
pub fn about_text(about: &About) -> String {
    let mut text = format!(
        "{}\nMIT license\n{REPOSITORY}\nSupport: {KOFI}\n\nLibraries:\n",
        crate::report::system()
    );
    for library in about.libraries.iter().flatten() {
        let found = match &library.found {
            Some(path) => path.clone(),
            None => format!("missing ({})", library.hint),
        };
        text.push_str(&format!(
            "{} ({}): {found}\n",
            library.name, library.needed_for
        ));
    }
    text
}

/// The app's icon as a texture, made once.
fn icon_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique("app icon");
    if let Some(icon) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(icon);
    }
    let png = include_bytes!("../assets/icon/icon_256.png");
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .ok()?
        .to_rgba8();
    let size = [
        usize::try_from(image.width()).ok()?,
        usize::try_from(image.height()).ok()?,
    ];
    let pixels = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    let texture = ctx.load_texture("app icon", pixels, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    Some(texture)
}

/// The width of the settings screen's content.
const SETTINGS_WIDTH: f32 = 520.0;

/// The width of the labels' column of the settings screen.
const SETTINGS_LABELS: f32 = 170.0;

/// A section of the settings screen: a divider, its title and `add`.
fn settings_section(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);
    ui.label(RichText::new(title).color(TEXT).strong().size(15.0));
    ui.add_space(8.0);
    add(ui);
}

/// The rows of a settings section, labels on the left, controls lined up on
/// the right.
fn settings_grid(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing([16.0, 10.0])
        .min_col_width(SETTINGS_LABELS)
        .show(ui, add);
}

/// A labelled one-line text field for an external app, as a row of a
/// settings grid.
fn app_field(ui: &mut egui::Ui, label: &str, value: &mut String) {
    let label = ui.label(RichText::new(label).color(TEXT));
    ui.add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY))
        .labelled_by(label.id);
    ui.end_row();
}

/// The button under or beside an error that copies it, with what a search
/// or a bug report needs besides, to the clipboard.
fn copy_button(ui: &mut egui::Ui, message: &str, path: Option<&Path>, events: &mut Vec<Event>) {
    let button = egui::Button::new(RichText::new("Copy").color(TEXT).size(12.0)).small();
    let response = ui.add(button).on_hover_text(
        "Copy the error with the version and the system, for a search or a bug report",
    );
    if response.clicked() {
        events.push(Event::CopyError {
            message: message.to_owned(),
            path: path.map(Path::to_path_buf),
        });
    }
}

/// The name of the area `focus` stands for, as the key line and the
/// diodes call it.
fn area_name(focus: Focus, view: &View) -> &'static str {
    match focus {
        Focus::Dirs => "folders",
        Focus::Image if view.overview.is_some() => "gallery",
        Focus::Image => "image view",
        Focus::Band => "preloaded files",
    }
}

/// The diode in the bottom right corner of the area `focus` stands for, lit
/// while it has the focus.
fn show_diode(ui: &mut egui::Ui, focus: Focus, view: &View) {
    let area = ui.max_rect();
    let center = egui::pos2(area.max.x - 8.0, area.max.y - 8.0);
    let rect = egui::Rect::from_center_size(center, egui::Vec2::splat(10.0));
    let lit = view.focus == focus;
    let name = area_name(focus, view);
    let response = ui.interact(
        rect,
        ui.scope_id().with(("diode", name)),
        egui::Sense::hover(),
    );
    let fill = if lit {
        CURRENT_MARK
    } else {
        HIGHLIGHT_UNFOCUSED
    };
    ui.painter().circle_filled(center, 4.0, fill);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Label, true, lit, format!("{name} focus"))
    });
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_selected(lit));
}

/// The keys of a hint, laid out on one line; the characters `marked` stand
/// on a highlight pill and take its text colour.
fn key_galley(
    ui: &egui::Ui,
    keys: &str,
    marked: Option<std::ops::Range<usize>>,
) -> Arc<egui::Galley> {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let mut job = egui::text::LayoutJob::default();
    let format = |color| egui::TextFormat::simple(font.clone(), color);
    match marked.and_then(|m| {
        Some((
            keys.get(..m.start)?,
            keys.get(m.clone())?,
            keys.get(m.end..)?,
        ))
    }) {
        Some((before, at, after)) => {
            job.append(before, 0.0, format(TEXT));
            job.append(at, 0.0, format(HIGHLIGHT_TEXT));
            job.append(after, 0.0, format(TEXT));
        }
        None => job.append(keys, 0.0, format(TEXT)),
    }
    ui.fonts_mut(|f| f.layout_job(job))
}

/// The width `text` takes on one line.
fn text_width(ui: &egui::Ui, text: &RichText) -> f32 {
    let galley = egui::WidgetText::from(text.clone()).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Body,
    );
    galley.size().x
}

/// One hint of the key line: its keys, each clickable key lit under the
/// pointer and flashing when clicked, then what they do.
fn show_hint(ui: &mut egui::Ui, index: usize, hint: &KeyHint, events: &mut Vec<Event>) {
    let action = RichText::new(hint.action).color(DIM_TEXT);
    let plain = key_galley(ui, hint.keys, None);
    // A hint never breaks between its key and its action: it
    // starts a new line when it does not fit whole.
    let width = plain.size().x + text_width(ui, &action);
    let needed = width + ui.spacing().item_spacing.x;
    // What is left of the line; `available_width` is the whole line.
    if ui.available_size_before_wrap().x < needed && ui.cursor().min.x > ui.max_rect().min.x {
        ui.end_row();
    }
    let presses = hint.presses();
    let one = match presses.as_slice() {
        [(_, Some(press))] => Some(*press),
        _ => None,
    };
    let (rect, key) = ui.allocate_exact_size(plain.size(), egui::Sense::CLICK);
    key.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, hint.keys));
    let sense = if one.is_some() {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let action = ui.add(
        egui::Label::new(action)
            .wrap_mode(egui::TextWrapMode::Extend)
            .sense(sense),
    );
    // The key under the pointer, or a one-key hint's key while
    // its action is under it: the one a click presses.
    let at = key.hover_pos().map(|pos| {
        let at = plain
            .cursor_from_pos(egui::vec2(pos.x - rect.min.x, pos.y - rect.min.y))
            .index
            .0;
        presses
            .iter()
            .position(|(chars, _)| chars.contains(&at))
            .unwrap_or(presses.len().saturating_sub(1))
    });
    let lit = at
        .or_else(|| (action.hovered() && one.is_some()).then_some(0))
        .filter(|&at| matches!(presses.get(at), Some((_, Some(_)))));
    let pressed = match (key.clicked(), action.clicked()) {
        (true, _) => lit,
        (false, true) => one.map(|_| 0),
        (false, false) => None,
    };
    let flash_id = ui.scope_id().with(("key flash", index));
    let now = ui.input(|i| i.time);
    if let Some(at) = pressed {
        ui.data_mut(|d| d.insert_temp(flash_id, (at, now)));
        events.extend(
            presses
                .get(at)
                .and_then(|(_, press)| *press)
                .map(Event::Key),
        );
    }
    let flash = ui
        .data(|d| d.get_temp::<(usize, f64)>(flash_id))
        .filter(|(_, since)| now - since < FLASH_SECONDS);
    if flash.is_some() {
        ui.ctx().request_repaint();
    }
    if lit.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let marked = flash
        .map(|(at, _)| (at, KEY_FLASH))
        .or(lit.map(|at| (at, HIGHLIGHT)));
    if let Some((at, fill)) = marked
        && let Some((chars, _)) = presses.get(at)
    {
        let left = plain
            .pos_from_cursor(egui::text::CCursor::new(chars.start))
            .min
            .x;
        let right = plain
            .pos_from_cursor(egui::text::CCursor::new(chars.end))
            .min
            .x;
        let pill = egui::Rect::from_x_y_ranges(
            rect.min.x + left - 3.0..=rect.min.x + right + 3.0,
            rect.y_range(),
        );
        ui.painter().rect_filled(pill, 4.0, fill);
    }
    let galley = key_galley(
        ui,
        hint.keys,
        marked
            .and_then(|(at, _)| presses.get(at))
            .map(|(chars, _)| chars.clone()),
    );
    ui.painter().galley(rect.min, galley, TEXT);
}

fn show_key_line(ui: &mut egui::Ui, view: &View, events: &mut Vec<Event>) {
    let key_line = &view.key_line;
    ui.horizontal_wrapped(|ui| {
        // Where the keys go.
        ui.label(
            RichText::new(area_name(view.focus, view))
                .color(CURRENT_MARK)
                .strong(),
        );
        ui.add_space(12.0);
        if view.settings.hints_hidden {
            // Where the hints were: `?` brings them back, by click too.
            show_hint(
                ui,
                0,
                &KeyHint {
                    keys: "?",
                    action: "",
                },
                events,
            );
            ui.add_space(12.0);
        } else {
            for (index, hint) in key_line.keys.iter().enumerate() {
                show_hint(ui, index, hint, events);
                ui.add_space(12.0);
            }
        }
        for tag in &view.tags {
            let text = match (tag.toggle, tag.kept) {
                (Toggle::DotEntries, false) => "dot entries shown",
                (Toggle::DotEntries, true) => "dot entries shown, kept",
                (Toggle::Overview, _) => "overview",
                (Toggle::Bin, _) => "trash",
            };
            ui.label(
                RichText::new(text)
                    .color(HIGHLIGHT_TEXT)
                    .background_color(HIGHLIGHT),
            );
        }
        if let Some(notice) = key_line.notice {
            let text = match notice {
                Notice::FirstImage => "first image",
                Notice::LastImage => "last image",
                Notice::Copied => "copied",
                Notice::Restored => "restored",
                Notice::ReadOnly => "read-only inside an archive",
            };
            ui.label(RichText::new(text).color(NOTICE_TEXT));
        }
        if let Some(note) = &view.note {
            ui.label(RichText::new(&note.text).color(NOTICE_TEXT));
        }
        let shown = match &view.screen {
            Screen::Image { path, .. } | Screen::Loading { path } => Some(path.as_path()),
            Screen::Error { path, .. } => path.as_deref(),
            Screen::Listing { .. } => None,
        };
        if let Some(error) = &view.folder_error {
            let text = format!("Cannot read the folder: {error}");
            ui.label(RichText::new(&text).color(ERROR_TEXT));
            copy_button(ui, &text, None, events);
        }
        let errors = [
            &view.open_error,
            &view.rotation_error,
            &view.trash_error,
            &view.copy_error,
            &view.paste_error,
        ];
        for error in errors.into_iter().flatten() {
            ui.label(RichText::new(error).color(ERROR_TEXT));
            copy_button(ui, error, shown, events);
        }
    });
}

/// The image of the main area and how it is turned.
struct Shown<'a> {
    path: &'a Path,
    image: &'a DecodedImage,
    rotation: Rotation,
    /// A click on it is reported, as for a video.
    clickable: bool,
    /// A drag draws, for the toolbar is shown, instead of panning.
    drawing: bool,
    /// The edits drawn over it.
    edits: Option<&'a EditsView>,
    /// The part of it shown after a crop.
    crop: Option<Region>,
    /// The export tool, its area framed over it.
    export: Option<&'a ExportView>,
}

/// Draws the visible part of the image, turned, as the core places it, and
/// its edits over it; the wheel over it zooms, dragging pans or draws and a
/// click is reported if wanted.
fn show_image(
    ui: &mut egui::Ui,
    shown: &Shown<'_>,
    zoom: Zoom,
    textures: &mut Textures,
    events: &mut Vec<Event>,
) {
    let area = ui.max_rect();
    // A click draws too, to place text.
    let sense = if shown.drawing {
        egui::Sense::click_and_drag()
    } else {
        egui::Sense::drag()
    };
    let response = ui.interact(area, ui.scope_id().with("image"), sense);
    let from_area = |pos: egui::Pos2| Points {
        x: pos.x - area.min.x,
        y: pos.y - area.min.y,
    };
    if shown.drawing {
        // The drag starts where the button went down, a little before egui
        // calls it a drag.
        let origin = ui.input(|i| i.pointer.press_origin());
        if response.drag_started()
            && let Some(origin) = origin
        {
            events.push(Event::DrawStart(from_area(origin)));
        }
        if response.dragged()
            && let Some(pos) = response.interact_pointer_pos()
        {
            events.push(Event::DrawMove(from_area(pos)));
        }
        if response.drag_stopped() {
            events.push(Event::DrawEnd);
        }
        if response.clicked()
            && let Some(pos) = response.interact_pointer_pos()
        {
            events.push(Event::DrawStart(from_area(pos)));
            events.push(Event::DrawEnd);
        }
    } else {
        let drag = response.drag_delta();
        if drag != egui::Vec2::ZERO {
            events.push(Event::Pan(Points {
                x: drag.x,
                y: drag.y,
            }));
        }
    }
    if let Some(pointer) = ui.ctx().pointer_hover_pos()
        && ui.rect_contains_pointer(area)
    {
        let delta = ui.input(|i| i.smooth_scroll_delta.y);
        if delta != 0.0 {
            let center = area.center();
            events.push(Event::Wheel {
                delta,
                pointer: Points {
                    x: pointer.x - center.x,
                    y: pointer.y - center.y,
                },
            });
        }
    }

    let viewport = Points {
        x: area.width(),
        y: area.height(),
    };
    let (width, height) = (shown.image.width, shown.image.height);
    let region = shown.crop.unwrap_or(Region::whole(width, height));
    let placed = zoom.region_placement(region, shown.rotation, viewport);
    let full = egui::Rect::from_min_size(
        egui::pos2(area.min.x + placed.left, area.min.y + placed.top),
        egui::vec2(placed.width, placed.height),
    );
    let visible = full.intersect(area);
    if !visible.is_positive() {
        return;
    }
    // The corners of the visible part, each with its spot in the texture.
    let texture = textures.get(ui.ctx(), shown.path, shown.image);
    let mut mesh = egui::Mesh::with_texture(texture.id());
    for corner in [
        visible.left_top(),
        visible.right_top(),
        visible.right_bottom(),
        visible.left_bottom(),
    ] {
        let u = (corner.x - full.min.x) / full.width();
        let v = (corner.y - full.min.y) / full.height();
        mesh.vertices.push(egui::epaint::Vertex {
            pos: corner,
            uv: texture_point(shown.rotation, u, v, region, (width, height)),
            color: Color32::WHITE,
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(mesh);
    let placed = tools::Placed {
        image: shown.image,
        region,
        rotation: shown.rotation,
        rect: full,
    };
    if let Some(edits) = shown.edits {
        tools::paint_edits(&ui.painter_at(visible), edits, &placed);
        tools::show_text_field(ui.ctx(), edits, &placed, events);
    }
    if let Some(export) = shown.export
        && let Some(area) = export.area
    {
        let rect = placed.box_of(area);
        tools::paint_crop(&ui.painter_at(visible), rect, !export.export.locked);
    }
    let name = folder::file_name(shown.path);
    let sense = if shown.clickable {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let response = ui.allocate_rect(visible, sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &name));
    if response.clicked() {
        events.push(Event::Clicked);
    }
}

/// The step buttons of a video not playing, in order.
const VIDEO_STEPS: [(&str, VideoStep); 6] = [
    ("-30s", VideoStep::Seconds(-30)),
    ("-10s", VideoStep::Seconds(-10)),
    ("-1 frame", VideoStep::Frames(-1)),
    ("+1 frame", VideoStep::Frames(1)),
    ("+10s", VideoStep::Seconds(10)),
    ("+30s", VideoStep::Seconds(30)),
];

/// How far from the left or right edge of the main area the arrows to the
/// previous and next file stand, to their centres, in points.
const ARROW_INSET: f32 = 48.0;

/// The arrows to the previous and next file, both dimmed while the pointer
/// is over the main area, the one under it lit; a click on one steps there.
fn show_edge_arrows(ui: &mut egui::Ui, events: &mut Vec<Event>) {
    let area = ui.max_rect();
    if !ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|pointer| area.contains(pointer))
    {
        return;
    }
    for (forward, label) in [(false, "Previous"), (true, "Next")] {
        let x = if forward {
            area.max.x - ARROW_INSET
        } else {
            area.min.x + ARROW_INSET
        };
        let rect =
            egui::Rect::from_center_size(egui::pos2(x, area.center().y), egui::Vec2::splat(44.0));
        let response = ui.interact(rect, ui.scope_id().with(label), egui::Sense::click());
        let (fill, color) = if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            (ANIMATED_BADGE, TEXT)
        } else {
            (ANIMATED_BADGE.gamma_multiply(0.5), DIM_TEXT)
        };
        let painter = ui.painter();
        painter.circle_filled(rect.center(), 22.0, fill);
        let (tip, back) = if forward { (8.0, -6.0) } else { (-8.0, 6.0) };
        let center = rect.center();
        let at = |dx: f32, dy: f32| egui::pos2(center.x + dx, center.y + dy);
        let stroke = egui::Stroke::new(3.0, color);
        painter.line_segment([at(back, -10.0), at(tip, 0.0)], stroke);
        painter.line_segment([at(back, 10.0), at(tip, 0.0)], stroke);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, true, response.hovered(), label)
        });
        if response.clicked() {
            events.push(Event::Navigate { forward });
        }
    }
}

/// Over a video's frame: a big play triangle, unless the tools draw there,
/// and step buttons while it is not playing, which a click plays, and why it
/// cannot be played.
fn show_video(
    ui: &mut egui::Ui,
    video: &Video,
    path: &Path,
    triangle: bool,
    events: &mut Vec<Event>,
) {
    let area = ui.max_rect();
    if !video.playing {
        // A row in the middle, above the place of the error.
        let rect = egui::Rect::from_center_size(
            egui::pos2(area.center().x, area.max.y - 78.0),
            egui::vec2(VIDEO_STEPS.len() as f32 * 72.0 + 96.0, 32.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            ui.horizontal(|ui| {
                for (label, step) in VIDEO_STEPS {
                    let button = egui::Button::new(RichText::new(label).color(TEXT))
                        .fill(ANIMATED_BADGE)
                        .min_size(egui::vec2(64.0, 28.0));
                    if ui.add(button).clicked() {
                        events.push(Event::StepVideo(step));
                    }
                }
                let button = egui::Button::new(RichText::new("Jump to…").color(TEXT))
                    .fill(ANIMATED_BADGE)
                    .min_size(egui::vec2(88.0, 28.0));
                if ui.add(button).clicked() {
                    events.push(Event::OpenJump);
                }
            });
        });
    }
    if !video.playing && triangle {
        let radius = (area.width().min(area.height()) / 8.0).clamp(24.0, 64.0);
        let rect = egui::Rect::from_center_size(area.center(), egui::Vec2::splat(radius * 2.0));
        paint_play(ui.painter(), area.center(), radius);
        let response = ui.interact(rect, ui.scope_id().with("play"), egui::Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Play"));
        if response.clicked() {
            events.push(Event::Clicked);
        }
    }
    if let Some(error) = &video.error {
        let rect = egui::Rect::from_min_max(egui::pos2(area.min.x, area.max.y - 84.0), area.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(error)
                        .color(ERROR_TEXT)
                        .background_color(ANIMATED_BADGE)
                        .size(15.0),
                );
                copy_button(ui, error, Some(path), events);
                ui.label(
                    RichText::new(OPEN_HINT)
                        .color(DIM_TEXT)
                        .background_color(ANIMATED_BADGE),
                );
            });
        });
    }
}

/// Which image of a multi-image file is shown, in the top right corner.
fn show_inner(ui: &mut egui::Ui, inner: InnerImages) {
    let text = format!("{} / {}", inner.index.saturating_add(1), inner.count);
    let area = ui.max_rect();
    let rect = egui::Rect::from_min_size(
        egui::pos2(area.max.x - 80.0, area.min.y + 6.0),
        egui::vec2(74.0, 20.0),
    );
    ui.put(
        rect,
        egui::Label::new(
            RichText::new(text)
                .color(TEXT)
                .background_color(ANIMATED_BADGE),
        )
        .selectable(false),
    );
}

/// That the image shown is a Live Photo or Motion Photo, in the top left
/// corner.
/// The angry cat, drawn from shapes where it has flown to from the centre
/// of the main area; every frame asks for the next while it flies.
fn show_cat(ui: &mut egui::Ui, cat: Cat) {
    const RADIUS: f32 = 40.0;
    let middle = ui.max_rect().center();
    let centre = egui::pos2(middle.x + cat.offset.x, middle.y + cat.offset.y);
    let at = |x: f32, y: f32| egui::pos2(centre.x + x * RADIUS, centre.y + y * RADIUS);
    let rect = egui::Rect::from_center_size(centre, egui::Vec2::splat(RADIUS * 2.6));
    let response = ui.interact(rect, egui::Id::unique("angry cat"), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Angry cat"));
    let painter = ui.painter();
    let line = egui::Stroke::new(2.5, CAT_FACE);
    // Ears first, the head over their roots.
    for side in [-1.0, 1.0] {
        painter.add(egui::Shape::convex_polygon(
            vec![
                at(side * 0.95, -0.3),
                at(side * 0.9, -1.25),
                at(side * 0.25, -0.8),
            ],
            CAT_FUR,
            egui::Stroke::NONE,
        ));
    }
    painter.circle_filled(centre, RADIUS, CAT_FUR);
    for side in [-1.0, 1.0] {
        // Eyes under brows that slant down to the nose.
        painter.circle_filled(at(side * 0.4, -0.1), RADIUS * 0.12, CAT_FACE);
        painter.line_segment([at(side * 0.7, -0.5), at(side * 0.15, -0.2)], line);
        // Whiskers.
        for tilt in [-0.1, 0.1] {
            painter.line_segment(
                [at(side * 0.35, 0.3), at(side * 1.2, 0.3 + tilt)],
                egui::Stroke::new(1.0, CAT_FACE),
            );
        }
    }
    // The frown: corners lower than the middle.
    painter.add(egui::Shape::line(
        vec![at(-0.35, 0.65), at(0.0, 0.45), at(0.35, 0.65)],
        line,
    ));
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(16));
}

fn show_motion(ui: &mut egui::Ui, kind: MotionKind) {
    let area = ui.max_rect();
    let rect = egui::Rect::from_min_size(
        egui::pos2(area.min.x + 6.0, area.min.y + 6.0),
        egui::vec2(100.0, 20.0),
    );
    ui.put(
        rect,
        egui::Label::new(
            RichText::new(motion_name(kind))
                .color(TEXT)
                .background_color(ANIMATED_BADGE),
        )
        .selectable(false),
    );
}

/// The texture point shown at `(u, v)` of the part `region` of an image of
/// `width` × `height` pixels turned by `rotation`; `(u, v)` and the point are
/// fractions of width and height.
fn texture_point(
    rotation: Rotation,
    u: f32,
    v: f32,
    region: Region,
    (width, height): (u32, u32),
) -> egui::Pos2 {
    let (x, y) = unturned(rotation, u, v);
    egui::pos2(
        (region.left + x * region.width()) / width as f32,
        (region.top + y * region.height()) / height as f32,
    )
}

/// The largest size with the image's aspect ratio that fits `area`, never
/// larger than the image itself.
fn fit(image: egui::Vec2, area: egui::Vec2) -> egui::Vec2 {
    if image.x <= 0.0 || image.y <= 0.0 {
        return egui::Vec2::ZERO;
    }
    let scale = (area.x / image.x).min(area.y / image.y).min(1.0);
    egui::vec2(image.x * scale, image.y * scale)
}

fn show_error(ui: &mut egui::Ui, path: Option<&Path>, message: &str, events: &mut Vec<Event>) {
    ui.centered_and_justified(|ui| {
        ui.vertical_centered(|ui| {
            if let Some(path) = path {
                ui.label(
                    RichText::new(folder::file_name(path))
                        .color(TEXT)
                        .size(18.0),
                );
            }
            ui.label(RichText::new(message).color(ERROR_TEXT).size(15.0));
            copy_button(ui, message, path, events);
            if path.is_some() {
                ui.label(RichText::new(OPEN_HINT).color(DIM_TEXT));
            }
        });
    });
}

/// A dim line in the middle of the main area.
fn show_status(ui: &mut egui::Ui, text: &str) {
    ui.centered_and_justified(|ui| {
        ui.label(RichText::new(text).color(DIM_TEXT).size(15.0));
    });
}
