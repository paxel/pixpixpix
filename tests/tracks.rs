//! The tracks of a video: reading mpv's list, the next one a key takes, and
//! how one is named.

use pixpixpix::tracks::{self, Choice, Kind, Track};

/// mpv's list of a film with a picture, two sounds and two subtitles.
const FILM: &str = r#"[{"id":1,"type":"video","src-id":0,"image":false,"selected":true,"codec":"h264","demux-w":1920,"demux-h":800,"demux-fps":23.976024,"metadata":{"a":[1,{"b":"}"}]}},{"id":1,"type":"audio","lang":"ger","title":"Kino \"DTS\"","default":true,"selected":true,"codec":"dts","demux-channel-count":6},{"id":2,"type":"audio","lang":"eng","selected":false,"codec":"ac3","demux-channel-count":2},{"id":1,"type":"sub","lang":"ger","forced":true,"selected":false,"codec":"subrip"},{"id":2,"type":"sub","title":"Signés","selected":false,"external":true,"codec":"ass"},{"id":9,"type":"data"}]"#;

fn of(tracks: &[Track], kind: Kind) -> Vec<&Track> {
    tracks.iter().filter(|t| t.kind == kind).collect()
}

#[test]
fn the_list_is_read_track_by_track() {
    let tracks = tracks::parse(FILM);
    assert_eq!(tracks.len(), 5);
    let video = of(&tracks, Kind::Video);
    assert_eq!(video.len(), 1);
    let picture = video.first().unwrap();
    assert_eq!(picture.codec.as_deref(), Some("h264"));
    assert_eq!(picture.size, Some((1920, 800)));
    assert!(picture.fps.is_some_and(|fps| (fps - 23.976).abs() < 0.001));
    assert!(picture.selected);
    let audio = of(&tracks, Kind::Audio);
    assert_eq!(audio.iter().map(|t| t.id).collect::<Vec<_>>(), [1, 2]);
    let german = audio.first().unwrap();
    assert_eq!(german.lang.as_deref(), Some("ger"));
    assert_eq!(german.title.as_deref(), Some("Kino \"DTS\""));
    assert_eq!(german.channels, Some(6));
    assert!(german.selected);
    let subtitles = of(&tracks, Kind::Subtitles);
    assert_eq!(subtitles.len(), 2);
    assert_eq!(subtitles.get(1).unwrap().title.as_deref(), Some("Signés"));
    assert!(subtitles.iter().all(|t| !t.selected));
}

#[test]
fn what_is_no_track_list_holds_no_track() {
    for text in [
        "",
        "[]",
        "nonsense",
        "{\"id\":1}",
        "[{\"type\":\"audio\"}]",
        "[{\"id\":1.5,\"type\":\"audio\"}]",
        "\"{\"",
    ] {
        assert_eq!(tracks::parse(text), [], "{text}");
    }
}

#[test]
fn a_list_cut_off_is_read_as_far_as_it_goes() {
    let tracks = tracks::parse("[{\"id\":1,\"type\":\"audio\",\"title\":\"open");
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks.first().unwrap().title.as_deref(), Some("open"));
}

#[test]
fn a_broken_escape_or_number_does_not_stop_the_reading() {
    let tracks = tracks::parse(
        r#"[{"id":3,"type":"audio","title":"a\tb\nc\u12","codec":"","demux-channel-count":-2,"demux-fps":"x"},{"id":4,"type":"audio","title":"\"#,
    );
    assert_eq!(tracks.iter().map(|t| t.id).collect::<Vec<_>>(), [3, 4]);
    let first = tracks.first().unwrap();
    assert_eq!(first.title.as_deref(), Some("a\tb\nc\u{fffd}"));
    assert_eq!(first.codec, None);
    assert_eq!(first.channels, None);
    assert_eq!(first.fps, None);
}

#[test]
fn the_audio_key_takes_the_next_track_and_the_first_after_the_last() {
    let mut tracks = tracks::parse(FILM);
    let choice = tracks::next(&tracks, Kind::Audio, false);
    assert_eq!(
        choice,
        Choice {
            id: Some(2),
            text: "Audio 2/2: English, ac3, stereo".into()
        }
    );
    tracks::select(&mut tracks, Kind::Audio, choice.id);
    assert_eq!(
        tracks::next(&tracks, Kind::Audio, false),
        Choice {
            id: Some(1),
            text: "Audio 1/2: German (Kino \"DTS\"), dts, 5.1".into()
        }
    );
    // The other kinds keep theirs.
    assert!(of(&tracks, Kind::Video).first().unwrap().selected);
}

#[test]
fn the_subtitle_key_goes_through_off() {
    let mut tracks = tracks::parse(FILM);
    let mut told = Vec::new();
    for _ in 0..4 {
        let choice = tracks::next(&tracks, Kind::Subtitles, true);
        tracks::select(&mut tracks, Kind::Subtitles, choice.id);
        told.push((choice.id, choice.text));
    }
    assert_eq!(
        told,
        [
            (Some(1), "Subtitles 1/2: German, subrip".to_owned()),
            (Some(2), "Subtitles 2/2: Signés, ass".to_owned()),
            (None, "Subtitles off".to_owned()),
            (Some(1), "Subtitles 1/2: German, subrip".to_owned()),
        ]
    );
}

#[test]
fn a_file_without_tracks_of_the_kind_says_so() {
    let silent = tracks::parse(r#"[{"id":1,"type":"video","codec":"h264"}]"#);
    let none = |text: &str| Choice {
        id: None,
        text: text.into(),
    };
    assert_eq!(
        tracks::next(&silent, Kind::Audio, false),
        none("No audio track")
    );
    assert_eq!(
        tracks::next(&silent, Kind::Subtitles, true),
        none("No subtitles")
    );
    assert_eq!(
        tracks::next(&[], Kind::Video, false),
        none("No video track")
    );
    assert_eq!(
        tracks::next(&silent, Kind::Video, false).text,
        "Video 1/1: h264"
    );
}

#[test]
fn channels_and_languages_are_named_as_people_say_them() {
    let named: Vec<String> = [1, 2, 6, 8, 3].into_iter().map(tracks::channels).collect();
    assert_eq!(named, ["mono", "stereo", "5.1", "7.1", "3 channels"]);
    let track = |lang: Option<&str>| Track {
        id: 1,
        kind: Kind::Audio,
        lang: lang.map(str::to_owned),
        title: None,
        codec: None,
        channels: None,
        size: None,
        fps: None,
        selected: false,
    };
    for (code, name) in [
        ("en", "English"),
        ("DEU", "German"),
        ("fre", "French"),
        ("spa", "Spanish"),
        ("ita", "Italian"),
        ("por", "Portuguese"),
        ("dut", "Dutch"),
        ("swe", "Swedish"),
        ("dan", "Danish"),
        ("nob", "Norwegian"),
        ("fin", "Finnish"),
        ("pol", "Polish"),
        ("rus", "Russian"),
        ("jpn", "Japanese"),
        ("chi", "Chinese"),
        ("kor", "Korean"),
        ("tur", "Turkish"),
        ("ara", "Arabic"),
        ("und", "unknown language"),
        ("tlh", "tlh"),
    ] {
        assert_eq!(tracks::label(&track(Some(code))), name);
    }
    assert_eq!(tracks::label(&track(None)), "unnamed");
}
