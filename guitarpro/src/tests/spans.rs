//! Slurs, hairpins, octave shifts, dynamics and wavy lines: read from
//! GP6–7 and MusicXML, carried through the optimized model, written back.

use super::common::{TestResult, read_file, read_gp7, read_gpx, read_musicxml};
use crate::convert::legacy::loaded_score_to_legacy_song;
use crate::convert::musicxml::loaded_score_to_score_partwise;
use crate::convert::optimized::legacy::legacy_song_to_loaded_score;
use crate::convert::optimized::score_partwise_to_loaded_score;
use crate::io::gpif_export::SongGpifExportOps;
use crate::model::legacy::beat::{Hairpin, Legato};
use crate::model::legacy::enums::Octave;
use crate::model::legacy::song::Song;
use crate::model::optimized::beat::Dynamic;
use crate::model::optimized::effect::OctaveShiftKind;
use crate::model::optimized::note::Ornament;
use crate::model::optimized::spans::{BeatRef, BeatSpan, hairpin_spans, octave_spans, slur_spans};
use crate::model::optimized::{LoadedScore, track::Track};

/// (legato, hairpin, octave) of every beat of a song.
fn marks(song: &Song) -> Vec<(Legato, Option<Hairpin>, Octave)> {
    song.tracks
        .iter()
        .flat_map(|track| &track.measures)
        .flat_map(|measure| &measure.voices)
        .flat_map(|voice| &voice.beats)
        .map(|beat| (beat.legato, beat.hairpin, beat.octave.clone()))
        .collect()
}

fn place(at: BeatRef) -> (u16, u8, usize) {
    (at.measure.0, at.voice, at.beat)
}

type Place = (u16, u8, usize);

fn places<Kind: Copy>(spans: &[BeatSpan<Kind>]) -> Vec<(Kind, Place, Option<Place>)> {
    spans
        .iter()
        .map(|span| (span.kind, place(span.start), span.end.map(place)))
        .collect()
}

fn first_track(loaded: &LoadedScore) -> TestResult<&Track> {
    Ok(loaded.score.tracks.first().ok_or("no track")?)
}

const GP67_FILES: [&str; 12] = [
    "slur",
    "slur_hammer_slur",
    "slur_over_3_measures",
    "slur_slur_hammer",
    "slur_voices",
    "tuplet-with-slur",
    "crescendo-diminuendo",
    "ottava1",
    "ottava2",
    "ottava3",
    "ottava4",
    "ottava5",
];

/// Through the optimized model and through GPIF, each beat keeps its marks.
#[test]
fn gp6_and_gp7_marks_roundtrip() {
    for name in GP67_FILES {
        for song in [
            read_gp7(&format!("test/{name}.gp")),
            read_gpx(&format!("test/{name}.gpx")),
        ] {
            let read = marks(&song);
            let back = loaded_score_to_legacy_song(&legacy_song_to_loaded_score(&song));
            assert_eq!(marks(&back), read, "{name} through the model");
            let mut again = Song::default();
            let xml = back.write_gpif_xml_gp7();
            let gpif: crate::io::gpif::Gpif = match quick_xml::de::from_str(&xml) {
                Ok(gpif) => gpif,
                Err(error) => panic!("{name}: {error}"),
            };
            crate::io::gpif_import::SongGpifOps::read_gpif(&mut again, &gpif);
            assert_eq!(marks(&again), read, "{name} through GPIF");
        }
    }
}

#[test]
fn gp7_slur_over_three_measures_is_one_span() -> TestResult {
    let loaded = legacy_song_to_loaded_score(&read_gp7("test/slur_over_3_measures.gp"));
    let spans = places(&slur_spans(first_track(&loaded)?));
    // The last beat is still an origin: a slur that never ends.
    assert_eq!(spans.len(), 2, "{spans:?}");
    assert_eq!(spans[1].2, None);
    let (_, start, end) = spans[0];
    assert_eq!(start, (0, 0, 0));
    assert_eq!(end.map(|(measure, _, _)| measure), Some(2));
    Ok(())
}

#[test]
fn gp7_hairpins_are_runs_of_beats() -> TestResult {
    let loaded = legacy_song_to_loaded_score(&read_gp7("test/crescendo-diminuendo.gp"));
    let shapes: Vec<bool> = hairpin_spans(first_track(&loaded)?)
        .iter()
        .map(|span| {
            assert!(span.end.is_some_and(|end| end > span.start), "{span:?}");
            span.kind.crescendo
        })
        .collect();
    assert_eq!(shapes, vec![true, false]);
    Ok(())
}

#[test]
fn gp7_octave_marks_are_runs_of_beats() -> TestResult {
    let loaded = legacy_song_to_loaded_score(&read_gp7("test/ottava1.gp"));
    let kinds: Vec<OctaveShiftKind> = octave_spans(first_track(&loaded)?)
        .iter()
        .map(|span| span.kind)
        .collect();
    assert_eq!(
        kinds[..5],
        [
            OctaveShiftKind::Up8Start,
            OctaveShiftKind::Down8Start,
            OctaveShiftKind::Up15Start,
            OctaveShiftKind::Down15Start,
            OctaveShiftKind::Up8Start,
        ]
    );
    Ok(())
}

/// What MusicXML spans a document gives, by track.
fn all_spans(loaded: &LoadedScore) -> Vec<String> {
    loaded
        .score
        .tracks
        .iter()
        .map(|track| {
            let dynamics: Vec<(u16, u8, usize, Dynamic)> = track
                .measures
                .iter()
                .flat_map(|(measure, data)| {
                    data.beats_in_time_order()
                        .into_iter()
                        .filter_map(|(voice, beat, content)| {
                            Some((measure.0, voice, beat, content.dynamic.clone()?))
                        })
                        .collect::<Vec<_>>()
                })
                .collect();
            let closed = |spans: Vec<(String, Place, Option<Place>)>| -> Vec<_> {
                spans.into_iter().filter(|span| span.2.is_some()).collect()
            };
            let named = |spans: Vec<(String, Place, Option<Place>)>| {
                let mut spans = closed(spans);
                spans.sort();
                spans
            };
            let slurs = places(&slur_spans(track));
            let hairpins = places(&hairpin_spans(track));
            let octaves = places(&octave_spans(track));
            format!(
                "{:?} {:?} {:?} {dynamics:?}",
                named(
                    slurs
                        .into_iter()
                        .map(|(_, start, end)| (String::new(), start, end))
                        .collect()
                ),
                named(
                    hairpins
                        .into_iter()
                        .map(|(kind, start, end)| (format!("{kind:?}"), start, end))
                        .collect()
                ),
                named(
                    octaves
                        .into_iter()
                        .map(|(kind, start, end)| (format!("{kind:?}"), start, end))
                        .collect()
                ),
            )
        })
        .collect()
}

/// `musicxml → optimized → musicxml → optimized` keeps every span whose
/// file numbers its voices from 1 (the writer renumbers them).
#[test]
fn musicxml_spans_survive_a_rewrite() -> TestResult {
    for name in [
        "33a-Spanners.xml",
        "33c-Spanners-Slurs.xml",
        "33da-Spanners-OctaveShifts-before.xml",
        "33db-Spanners-OctaveShifts-after.xml",
        "33g-Slur-ChordedNotes.xml",
        "24g-GraceNote-Dynamics.xml",
    ] {
        let first = score_partwise_to_loaded_score(&read_musicxml(name)?);
        // As text, so what serde writes is read too.
        let xml = quick_xml::se::to_string(&loaded_score_to_score_partwise(&first))?;
        let second = score_partwise_to_loaded_score(&quick_xml::de::from_str(&xml)?);
        assert_eq!(all_spans(&second), all_spans(&first), "{name}");
    }
    Ok(())
}

#[test]
fn musicxml_octave_shifts_cover_their_notes() -> TestResult {
    let mut found = Vec::new();
    for name in [
        "33da-Spanners-OctaveShifts-before.xml",
        "33db-Spanners-OctaveShifts-after.xml",
    ] {
        let loaded = score_partwise_to_loaded_score(&read_musicxml(name)?);
        let spans = octave_spans(first_track(&loaded)?);
        assert!(spans.iter().all(|span| span.end.is_some()), "{name}");
        found.push(spans.iter().map(|span| span.kind).collect::<Vec<_>>());
    }
    assert!(!found[0].is_empty());
    assert_eq!(found[0], found[1]);
    Ok(())
}

#[test]
fn musicxml_hairpins_and_dynamics_are_read() -> TestResult {
    let loaded = score_partwise_to_loaded_score(&read_musicxml("33a-Spanners.xml")?);
    let shapes: Vec<bool> = hairpin_spans(first_track(&loaded)?)
        .iter()
        .map(|span| span.kind.crescendo)
        .collect();
    assert_eq!(shapes, vec![true, false]);

    let loaded = score_partwise_to_loaded_score(&read_musicxml("Echigo.xml")?);
    let dynamics: Vec<Dynamic> = first_track(&loaded)?
        .measures
        .values()
        .flat_map(|data| data.beats_in_time_order())
        .filter_map(|(_, _, beat)| beat.dynamic.clone())
        .collect();
    assert!(!dynamics.is_empty());
    Ok(())
}

/// A wavy line marks every note from its start to its stop, one that never
/// stops only its own.
#[test]
fn musicxml_wavy_lines_cover_their_notes() -> TestResult {
    let note = |wavy: &str| {
        format!(
            "<note><pitch><step>G</step><octave>4</octave></pitch><duration>1</duration>\
             <voice>1</voice><type>quarter</type><notations><ornaments>{wavy}</ornaments>\
             </notations></note>"
        )
    };
    let line = |kind: &str| format!("<wavy-line type=\"{kind}\"/>");
    let document = |notes: &[String]| {
        format!(
            "<score-partwise><part-list><score-part id=\"P1\"><part-name>x</part-name>\
             </score-part></part-list><part id=\"P1\"><measure number=\"1\"><attributes>\
             <divisions>1</divisions></attributes>{}</measure></part></score-partwise>",
            notes.concat()
        )
    };
    let wavy = |xml: &str| -> TestResult<Vec<bool>> {
        let loaded = score_partwise_to_loaded_score(&quick_xml::de::from_str(xml)?);
        Ok(first_track(&loaded)?
            .measures
            .values()
            .flat_map(|data| data.beats_in_time_order())
            .map(|(_, _, beat)| {
                beat.notes
                    .iter()
                    .any(|note| note.ornaments.contains(&Ornament::WavyLine))
            })
            .collect())
    };
    let closed = document(&[
        note(&line("start")),
        note(""),
        note(&line("stop")),
        note(""),
    ]);
    assert_eq!(wavy(&closed)?, vec![true, true, true, false]);
    let open = document(&[note(&line("start")), note(""), note(""), note("")]);
    assert_eq!(wavy(&open)?, vec![true, false, false, false]);
    let alone = document(&[
        note(&format!("{}{}", line("start"), line("stop"))),
        note(""),
        note(""),
        note(""),
    ]);
    assert_eq!(wavy(&alone)?, vec![true, false, false, false]);

    // Written back as one line.
    let loaded = score_partwise_to_loaded_score(&quick_xml::de::from_str(&closed)?);
    let written = quick_xml::se::to_string(&loaded_score_to_score_partwise(&loaded))?;
    assert_eq!(written.matches("<wavy-line").count(), 2, "{written}");
    assert_eq!(wavy(&written)?, vec![true, true, true, false]);
    Ok(())
}

/// GP5 keeps its octave marks as beat flags, which make spans too.
#[test]
fn gp5_has_no_slurs_or_hairpins() -> TestResult {
    let mut song = Song::default();
    song.read_gp5(&read_file("test/Effects.gp5".to_owned()))?;
    assert!(
        marks(&song)
            .iter()
            .all(|(legato, hairpin, _)| *legato == Legato::default() && hairpin.is_none())
    );
    Ok(())
}
