//! Chord symbols written on beats (Roadmap-web 22.6): names read, chords
//! built with their diagrams in the track's string order, set and cleared,
//! and read back from every Guitar Pro format.

use super::common::{TestResult, read_file};
use crate::edit::chords::{
    BeatAt, ChordEditError, ChordSpec, Shape, build_chord, chord_at, chord_beats, chord_suffixes,
    clear_chords, prune_diagrams, set_chord,
};
use crate::model::legacy::enums::{ChordAlteration, ChordExtension, ChordType};
use crate::model::legacy::song::Song;

fn read(name: &str) -> TestResult<Song> {
    let data = read_file(name.to_owned());
    let mut song = Song::default();
    match name.rsplit('.').next() {
        Some("gp3") => song.read_gp3(&data)?,
        Some("gp4") => song.read_gp4(&data)?,
        Some("gp5") => song.read_gp5(&data)?,
        Some("gpx") => song.read_gpx(&data)?,
        _ => song.read_gp(&data)?,
    }
    Ok(song)
}

/// `song` written as `ext` and read back.
fn rewritten(song: &Song, ext: &str) -> TestResult<Song> {
    let bytes = match ext {
        "gpx" => song.write_gpx()?,
        "gp" => song.write_gp()?,
        _ => song.write(song.version.number, None)?,
    };
    let mut back = Song::default();
    match ext {
        "gp3" => back.read_gp3(&bytes)?,
        "gp4" => back.read_gp4(&bytes)?,
        "gp5" => back.read_gp5(&bytes)?,
        "gpx" => back.read_gpx(&bytes)?,
        _ => back.read_gp(&bytes)?,
    }
    Ok(back)
}

const FIRST: BeatAt = BeatAt {
    bar: 0,
    voice: 0,
    onset: 0,
};

#[test]
fn names_are_read_and_written_back() -> Result<(), ChordEditError> {
    for (text, name, root, suffix, bass) in [
        ("Dm/A", "Dm/A", 2, "m", Some(9)),
        (" Bb ", "Bb", 10, "", None),
        ("C#m7b5", "C#m7b5", 1, "m7b5", None),
        ("Eb/Bb", "Eb/Bb", 3, "", Some(10)),
        ("G/G", "G", 7, "", None),
        ("aaug(maj7)", "Aaug(maj7)", 9, "aug(maj7)", None),
        ("F5", "F5", 5, "5", None),
    ] {
        let spec = ChordSpec::parse(text)?;
        assert_eq!(
            (spec.root, spec.suffix, spec.bass),
            (root, suffix, bass),
            "{text}"
        );
        assert_eq!(spec.name(), name, "{text}");
    }
    for text in ["", "H", "Cmaj", "C/X", "Cm/", "C##", "Cé", "/A"] {
        assert_eq!(
            ChordSpec::parse(text),
            Err(ChordEditError::BadName(text.trim().to_owned())),
            "{text:?}"
        );
    }
    // Every kind round-trips.
    for suffix in chord_suffixes() {
        assert_eq!(ChordSpec::parse(&format!("A{suffix}"))?.suffix, suffix);
    }
    Ok(())
}

#[test]
fn chords_keep_their_kind() -> TestResult {
    let song = read("Chords.gp5")?;
    let track = &song.tracks[0];
    let chord = build_chord(&ChordSpec::parse("Bbadd9/D")?, track, None)?;
    assert_eq!(chord.name, "Bbadd9/D");
    assert_eq!(chord.kind, Some(ChordType::Major));
    assert_eq!(chord.extension, Some(ChordExtension::Ninth));
    assert_eq!(chord.add, Some(true));
    assert_eq!(chord.sharp, Some(false));
    assert_eq!(chord.root.as_ref().map(|root| root.value), Some(10));
    assert_eq!(chord.bass.as_ref().map(|bass| bass.value), Some(2));
    assert!(chord.strings.is_empty());
    assert_eq!(chord.show, Some(false));
    let chord = build_chord(&ChordSpec::parse("Cm7b5")?, track, None)?;
    assert_eq!(chord.fifth, Some(ChordAlteration::Diminished));
    assert_eq!(chord.bass.as_ref().map(|bass| bass.value), Some(0));
    Ok(())
}

#[test]
fn diagrams_follow_the_track_string_order() -> TestResult {
    // The same 7-string track, from the highest string in GP5, from the
    // lowest in GPX.
    let shape = Shape {
        frets: vec![0, 1, 0, 2, 3, -1, -1],
        first_fret: 1,
    };
    let spec = ChordSpec::parse("C")?;
    let gp5 = build_chord(&spec, &read("fret-diagram.gp5")?.tracks[0], Some(&shape))?;
    assert_eq!(gp5.strings, shape.frets);
    assert_eq!(
        (gp5.first_fret, gp5.show, gp5.length),
        (Some(1), Some(true), 7)
    );
    let gpx = build_chord(&spec, &read("fret-diagram.gpx")?.tracks[0], Some(&shape))?;
    assert_eq!(gpx.strings, vec![-1, -1, 3, 2, 0, 1, 0]);

    let track = &read("Chords.gp5")?.tracks[0];
    for (frets, first_fret) in [
        (vec![0; 7], 1),
        (vec![0, 0, 0, 0, 0, 31], 1),
        (vec![0; 6], 0),
    ] {
        let result = build_chord(&spec, track, Some(&Shape { frets, first_fret }));
        assert!(
            matches!(result, Err(ChordEditError::BadShape(_))),
            "{result:?}"
        );
    }
    Ok(())
}

#[test]
fn set_and_clear_on_beats() -> TestResult {
    let mut song = read("Chords.gp5")?;
    let before = chord_beats(&song.tracks[0]);
    assert!(!before.is_empty());
    let at = before[0];
    let chord = build_chord(&ChordSpec::parse("Am")?, &song.tracks[0], None)?;
    let previous = set_chord(&mut song, 0, at, Some(chord))?;
    assert!(previous.is_some());
    assert_eq!(
        chord_at(&song.tracks[0], at).map(|chord| chord.name.as_str()),
        Some("Am")
    );
    assert_eq!(
        set_chord(&mut song, 0, at, None)?.map(|chord| chord.name),
        Some("Am".to_owned())
    );
    assert_eq!(chord_beats(&song.tracks[0]).len(), before.len() - 1);
    assert_eq!(clear_chords(&mut song, 0)?, before.len() - 1);
    assert!(chord_beats(&song.tracks[0]).is_empty());

    let nowhere = BeatAt { onset: 7, ..FIRST };
    assert_eq!(
        set_chord(&mut song, 0, nowhere, None),
        Err(ChordEditError::NoBeat {
            track: 0,
            bar: 0,
            voice: 0,
            onset: 7
        })
    );
    assert_eq!(
        set_chord(&mut song, 9, FIRST, None),
        Err(ChordEditError::NoTrack(9))
    );
    assert_eq!(clear_chords(&mut song, 9), Err(ChordEditError::NoTrack(9)));
    song.tracks[0].percussion_track = true;
    assert_eq!(
        clear_chords(&mut song, 0),
        Err(ChordEditError::Percussion(0))
    );
    Ok(())
}

#[test]
fn each_format_reads_the_chord_back() -> TestResult {
    let shape = Shape {
        frets: vec![-1, 0, 2, 2, 1, 0, -1],
        first_fret: 1,
    };
    for name in [
        "fret-diagram.gp4",
        "fret-diagram.gp5",
        "fret-diagram.gpx",
        "fret-diagram.gp",
    ] {
        let mut song = read(name)?;
        let ext = name.rsplit('.').next().unwrap_or_default();
        clear_chords(&mut song, 0)?;
        let chord = build_chord(&ChordSpec::parse("Am/E")?, &song.tracks[0], Some(&shape))?;
        let expected = chord.strings.clone();
        set_chord(&mut song, 0, FIRST, Some(chord))?;
        let named = build_chord(&ChordSpec::parse("Bb")?, &song.tracks[0], None)?;
        let second = chord_beats_after(&song, FIRST);
        set_chord(&mut song, 0, second, Some(named))?;
        prune_diagrams(&mut song.tracks[0]);

        let back = rewritten(&song, ext)?;
        let track = &back.tracks[0];
        assert_eq!(chord_beats(track), vec![FIRST, second], "{name}");
        let chord = chord_at(track, FIRST).ok_or("no chord")?;
        assert_eq!(chord.name, "Am/E", "{name}");
        assert_eq!(chord.strings[..expected.len()], expected[..], "{name}");
        assert_eq!(chord.first_fret, Some(1), "{name}");
        assert_eq!(
            chord_at(track, second).map(|chord| chord.name.as_str()),
            Some("Bb"),
            "{name}"
        );
        if matches!(ext, "gpx" | "gp") {
            assert_eq!(
                track.gpif_diagrams.len(),
                2,
                "{name}: only the chords shown"
            );
        }
    }
    Ok(())
}

/// The first beat after `at` in its voice (any bar).
fn chord_beats_after(song: &Song, at: BeatAt) -> BeatAt {
    let track = &song.tracks[0];
    for (bar, measure) in track.measures.iter().enumerate().skip(at.bar) {
        let mut onset = 0u32;
        for beat in &measure.voices[at.voice].beats {
            if (bar, onset) > (at.bar, at.onset) {
                return BeatAt {
                    bar,
                    voice: at.voice,
                    onset,
                };
            }
            onset += beat.duration.time().unwrap_or(0);
        }
    }
    at
}

#[test]
fn gp3_chords_read_back() -> TestResult {
    let mut song = read("Chords.gp3")?;
    clear_chords(&mut song, 0)?;
    let chord = build_chord(
        &ChordSpec::parse("G")?,
        &song.tracks[0],
        Some(&Shape {
            frets: vec![3, 0, 0, 0, 2, 3],
            first_fret: 1,
        }),
    )?;
    set_chord(&mut song, 0, FIRST, Some(chord))?;
    let back = rewritten(&song, "gp3")?;
    let chord = chord_at(&back.tracks[0], FIRST).ok_or("no chord")?;
    assert_eq!(chord.name, "G");
    assert_eq!(chord.strings[..6], [3, 0, 0, 0, 2, 3]);
    assert_eq!(chord_beats(&back.tracks[0]), vec![FIRST]);
    Ok(())
}

#[test]
fn cleared_gpif_tracks_list_no_diagram() -> TestResult {
    let mut song = read("fret-diagram.gpx")?;
    assert!(!song.tracks[0].gpif_diagrams.is_empty());
    clear_chords(&mut song, 0)?;
    prune_diagrams(&mut song.tracks[0]);
    let back = rewritten(&song, "gpx")?;
    assert!(chord_beats(&back.tracks[0]).is_empty());
    assert!(back.tracks[0].gpif_diagrams.is_empty());
    Ok(())
}
