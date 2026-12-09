//! The tracks of a video as mpv lists them: which one a key takes next, and
//! how one is named. mpv gives its track list as JSON text; only what is
//! shown or chosen is read from it.

/// What a track carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Video,
    Audio,
    Subtitles,
}

/// One track of mpv's track list.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    /// mpv's number of the track among those of its kind, from 1.
    pub id: i64,
    pub kind: Kind,
    /// The language as the file states it, such as `eng`.
    pub lang: Option<String>,
    pub title: Option<String>,
    /// The codec, as `h264` or `ac3`.
    pub codec: Option<String>,
    /// How many channels an audio track has.
    pub channels: Option<u32>,
    /// The size of the picture of a video track.
    pub size: Option<(u32, u32)>,
    /// Frames per second of a video track.
    pub fps: Option<f64>,
    /// It is the one playing among those of its kind.
    pub selected: bool,
}

/// A JSON value as far as a track needs it.
enum Value {
    Text(String),
    Number(f64),
    Flag(bool),
    Other,
}

/// The tracks in mpv's `track-list` as a string property gives it:
/// `[{"id":1,"type":"video","codec":"h264",…},…]`. Entries that are no track
/// of a known kind, and anything that is no such list, are left out.
pub fn parse(track_list: &str) -> Vec<Track> {
    let mut chars = track_list.chars().peekable();
    let mut tracks = Vec::new();
    while let Some(c) = chars.next() {
        match c {
            '{' => tracks.extend(track(&object(&mut chars))),
            '"' => {
                text(&mut chars);
            }
            _ => {}
        }
    }
    tracks
}

type Chars<'a> = std::iter::Peekable<std::str::Chars<'a>>;

/// The fields of the object whose `{` was just read, up to its `}`.
fn object(chars: &mut Chars) -> Vec<(String, Value)> {
    let mut fields = Vec::new();
    while let Some(c) = chars.next() {
        match c {
            '}' => break,
            '"' => {
                let name = text(chars);
                // Up to the colon.
                for c in chars.by_ref() {
                    if c == ':' {
                        break;
                    }
                }
                fields.push((name, value(chars)));
            }
            _ => {}
        }
    }
    fields
}

/// The value after a colon.
fn value(chars: &mut Chars) -> Value {
    while chars.next_if(|c| c.is_whitespace()).is_some() {}
    match chars.peek().copied() {
        Some('"') => {
            chars.next();
            Value::Text(text(chars))
        }
        Some(open @ ('{' | '[')) => {
            chars.next();
            skip(chars, open);
            Value::Other
        }
        _ => {
            let mut word = String::new();
            while let Some(c) = chars.next_if(|c| !matches!(c, ',' | '}' | ']')) {
                word.push(c);
            }
            match word.trim() {
                "true" => Value::Flag(true),
                "false" => Value::Flag(false),
                word => word.parse().map_or(Value::Other, Value::Number),
            }
        }
    }
}

/// Skips the object or list whose `open` was just read, whatever it nests.
fn skip(chars: &mut Chars, open: char) {
    let close = if open == '{' { '}' } else { ']' };
    let mut depth: u32 = 1;
    while let Some(c) = chars.next() {
        if c == '"' {
            text(chars);
        } else if c == open {
            depth = depth.saturating_add(1);
        } else if c == close {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return;
            }
        }
    }
}

/// The text whose opening quote was just read, up to its closing one.
fn text(chars: &mut Chars) -> String {
    let mut text = String::new();
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            '\\' => match chars.next() {
                Some('n') => text.push('\n'),
                Some('t') => text.push('\t'),
                Some('u') => {
                    let code: String = chars.by_ref().take(4).collect();
                    let letter = u32::from_str_radix(&code, 16).ok().and_then(char::from_u32);
                    text.push(letter.unwrap_or(char::REPLACEMENT_CHARACTER));
                }
                Some(other) => text.push(other),
                None => break,
            },
            c => text.push(c),
        }
    }
    text
}

/// The track the fields of one entry describe.
fn track(fields: &[(String, Value)]) -> Option<Track> {
    let find = |name: &str| fields.iter().find(|(n, _)| n == name).map(|(_, v)| v);
    let string = |name: &str| match find(name) {
        Some(Value::Text(text)) if !text.is_empty() => Some(text.clone()),
        _ => None,
    };
    let number = |name: &str| match find(name) {
        Some(Value::Number(number)) => Some(*number),
        _ => None,
    };
    // A count or a side: whole, positive and small enough to be exact.
    let whole = |name: &str| {
        number(name)
            .filter(|n| *n >= 1.0 && *n <= f64::from(u32::MAX) && n.fract() == 0.0)
            .and_then(|n| format!("{n:.0}").parse::<u32>().ok())
    };
    let kind = match string("type")?.as_str() {
        "video" => Kind::Video,
        "audio" => Kind::Audio,
        "sub" => Kind::Subtitles,
        _ => return None,
    };
    let id = number("id")
        .filter(|n| n.fract() == 0.0)
        .and_then(|n| format!("{n:.0}").parse::<i64>().ok())?;
    Some(Track {
        id,
        kind,
        lang: string("lang"),
        title: string("title"),
        codec: string("codec"),
        channels: whole("demux-channel-count"),
        size: whole("demux-w").zip(whole("demux-h")),
        fps: number("demux-fps").filter(|fps| *fps > 0.0),
        selected: matches!(find("selected"), Some(Value::Flag(true))),
    })
}

/// What a press of a track key takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// The id to play, or `None` for none of the kind.
    pub id: Option<i64>,
    /// What to tell: `Audio 2/3: English`.
    pub text: String,
}

/// The track of `kind` after the one playing, the first after the last. With
/// `off`, none of them comes after the last one, and the first after none.
/// A file without a track of the kind has nothing to take.
pub fn next(tracks: &[Track], kind: Kind, off: bool) -> Choice {
    let name = match kind {
        Kind::Video => "Video",
        Kind::Audio => "Audio",
        Kind::Subtitles => "Subtitles",
    };
    let of_kind: Vec<&Track> = tracks.iter().filter(|t| t.kind == kind).collect();
    let playing = of_kind.iter().position(|t| t.selected);
    let at = match playing {
        Some(at) => at.checked_add(1).filter(|next| *next < of_kind.len()),
        None => Some(0),
    };
    // After the last one: off, or the first again.
    let at = at.or((!off || playing.is_none()).then_some(0));
    match at.and_then(|at| of_kind.get(at).map(|t| (at, *t))) {
        Some((at, track)) => Choice {
            id: Some(track.id),
            text: format!(
                "{name} {}/{}: {}",
                at.saturating_add(1),
                of_kind.len(),
                label(track)
            ),
        },
        None if of_kind.is_empty() => Choice {
            id: None,
            text: match kind {
                Kind::Video => "No video track",
                Kind::Audio => "No audio track",
                Kind::Subtitles => "No subtitles",
            }
            .to_owned(),
        },
        None => Choice {
            id: None,
            text: format!("{name} off"),
        },
    }
}

/// Marks `id` as the one playing of its `kind`, as mpv will report it.
pub fn select(tracks: &mut [Track], kind: Kind, id: Option<i64>) {
    for track in tracks.iter_mut().filter(|t| t.kind == kind) {
        track.selected = Some(track.id) == id;
    }
}

/// How a track is named: its language and title, then codec and channels.
pub fn label(track: &Track) -> String {
    let mut parts = Vec::new();
    match (&track.lang, &track.title) {
        (Some(lang), Some(title)) => parts.push(format!("{} ({title})", language(lang))),
        (Some(lang), None) => parts.push(language(lang)),
        (None, Some(title)) => parts.push(title.clone()),
        (None, None) => {}
    }
    parts.extend(track.codec.clone());
    parts.extend(track.channels.map(channels));
    if parts.is_empty() {
        return "unnamed".to_owned();
    }
    parts.join(", ")
}

/// A channel count as people say it.
pub fn channels(count: u32) -> String {
    match count {
        1 => "mono".to_owned(),
        2 => "stereo".to_owned(),
        6 => "5.1".to_owned(),
        8 => "7.1".to_owned(),
        count => format!("{count} channels"),
    }
}

/// The name of the languages films mostly come in, by the code a file
/// states; any other code stands for itself.
fn language(code: &str) -> String {
    let name = match code.to_ascii_lowercase().as_str() {
        "en" | "eng" => "English",
        "de" | "deu" | "ger" => "German",
        "fr" | "fra" | "fre" => "French",
        "es" | "spa" => "Spanish",
        "it" | "ita" => "Italian",
        "pt" | "por" => "Portuguese",
        "nl" | "nld" | "dut" => "Dutch",
        "sv" | "swe" => "Swedish",
        "da" | "dan" => "Danish",
        "no" | "nor" | "nob" => "Norwegian",
        "fi" | "fin" => "Finnish",
        "pl" | "pol" => "Polish",
        "ru" | "rus" => "Russian",
        "ja" | "jpn" => "Japanese",
        "zh" | "zho" | "chi" => "Chinese",
        "ko" | "kor" => "Korean",
        "tr" | "tur" => "Turkish",
        "ar" | "ara" => "Arabic",
        "und" => "unknown language",
        _ => return code.to_owned(),
    };
    name.to_owned()
}
