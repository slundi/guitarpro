//! GPIF (GP6 `.gpx` / GP7 `.gp`) chord diagrams: the `DiagramCollection`
//! items and the beats pointing at them are read, carried through the
//! optimized model and written back; GP3–5 chords get synthesized items.

use super::common::{read_file, read_gp7, read_gpx};
use crate::convert::{
    legacy::loaded_score_to_legacy_song, optimized::legacy::legacy_song_to_loaded_score,
};
use crate::io::gpif_export::SongGpifExportOps;
use crate::model::gpif_chord::{GpifChordItem, GpifFret, MUTED_FRET};
use crate::model::legacy::chord::Chord;
use crate::model::legacy::song::Song;

/// Every chord shown on a beat of `track`, in order.
fn beat_chords(song: &Song, track: usize) -> Vec<&Chord> {
    song.tracks[track]
        .measures
        .iter()
        .flat_map(|measure| &measure.voices)
        .flat_map(|voice| &voice.beats)
        .filter_map(|beat| beat.effect.chord.as_ref())
        .collect()
}

fn read_gp5(filename: &str) -> Song {
    let mut song = Song::default();
    song.read_gp5(&read_file(String::from(filename)))
        .expect("read GP5");
    song
}

fn reread_gp(song: &Song) -> Song {
    let mut back = Song::default();
    back.read_gp(&song.write_gp().expect("write .gp"))
        .expect("read back .gp");
    back
}

fn reread_gpx(song: &Song) -> Song {
    let mut back = Song::default();
    back.read_gpx(&song.write_gpx().expect("write .gpx"))
        .expect("read back .gpx");
    back
}

#[test]
fn gp7_diagram_item_is_kept_verbatim() {
    let song = read_gp7("test/fret-diagram.gp");
    let items = &song.tracks[0].gpif_diagrams;
    assert_eq!(items.len(), 1);
    let item = &items[0];
    assert_eq!((item.id, item.name.as_str()), (0, "Asus4/E"));
    let diagram = item.diagram.as_ref().expect("diagram");
    assert_eq!(
        (diagram.string_count, diagram.fret_count, diagram.base_fret),
        (7, 5, 0)
    );
    assert_eq!(diagram.bars_states, "1 1 1 1 1");
    assert_eq!(diagram.frets.len(), 6);
    assert_eq!(diagram.frets[0], GpifFret { string: 1, fret: 2 });
    let fingering = diagram.fingering.as_ref().expect("fingering");
    assert_eq!(fingering.len(), 7);
    assert_eq!(fingering[3].finger, "Index");
    assert_eq!(fingering[6].fret, MUTED_FRET);
    assert_eq!(diagram.property("ShowFingering"), Some("false"));
    let spelling = item.chord.as_ref().expect("spelling");
    assert_eq!(
        spelling.key_note.as_ref().map(|note| note.step.as_str()),
        Some("C")
    );
    assert!(spelling.degrees.is_empty());
}

#[test]
fn gp7_beat_chord_matches_the_gp5_copy() {
    let gp7 = read_gp7("test/fret-diagram.gp");
    let gp5 = read_gp5("test/fret-diagram.gp5");
    let gp7_chords = beat_chords(&gp7, 0);
    let gp5_chords = beat_chords(&gp5, 0);
    assert_eq!(gp7_chords.len(), gp5_chords.len());
    let (from_gp7, from_gp5) = (gp7_chords[0], gp5_chords[0]);
    assert_eq!(from_gp7.name, from_gp5.name);
    assert_eq!(from_gp7.first_fret, from_gp5.first_fret);
    assert_eq!(from_gp7.gpif_id, Some(0));
    // GP5 lists strings from the highest, GPIF from the lowest.
    let mut reversed = from_gp5.strings.clone();
    reversed.reverse();
    assert_eq!(from_gp7.strings, reversed);
}

/// GP6 keeps the collection in the track's properties; its copy of the
/// file numbers the item 5 and writes fewer display flags and no spelling,
/// but the same grid.
#[test]
fn gp6_track_level_collection_reads_like_gp7() {
    let gp7 = read_gp7("test/fret-diagram.gp");
    let gpx = read_gpx("test/fret-diagram.gpx");
    let (gp6_item, gp7_item) = (
        &gpx.tracks[0].gpif_diagrams[0],
        &gp7.tracks[0].gpif_diagrams[0],
    );
    assert_eq!(gp6_item.id, 5);
    assert_eq!(gp6_item.name, gp7_item.name);
    let (gp6_grid, gp7_grid) = (
        gp6_item.diagram.as_ref().expect("GP6 diagram"),
        gp7_item.diagram.as_ref().expect("GP7 diagram"),
    );
    assert_eq!(gp6_grid.frets, gp7_grid.frets);
    assert_eq!(gp6_grid.fingering, gp7_grid.fingering);
    assert_eq!(gp6_item.chord, None);

    let (gp6_chord, gp7_chord) = (beat_chords(&gpx, 0)[0], beat_chords(&gp7, 0)[0]);
    assert_eq!(gp6_chord.gpif_id, Some(5), "the beat points at item 5");
    assert_eq!(gp6_chord.strings, gp7_chord.strings);
    assert_eq!(gp6_chord.first_fret, gp7_chord.first_fret);
}

#[test]
fn every_track_keeps_its_own_collection() {
    let song = read_gp7("test/fret-diagram_2instruments.gp");
    for track in 0..2 {
        let names: Vec<&str> = song.tracks[track]
            .gpif_diagrams
            .iter()
            .map(|item| item.name.as_str())
            .collect();
        assert_eq!(names, ["Em", "Am"], "track {track}");
        let chords = beat_chords(&song, track);
        assert!(!chords.is_empty(), "track {track} shows chords");
        assert!(chords.iter().all(|chord| chord.gpif_id.is_some()));
    }
    let em = beat_chords(&song, 0)[0];
    assert_eq!(em.name, "Em");
    assert_eq!(em.root.as_ref().map(|root| root.value), Some(4));
    assert_eq!(em.kind, Some(crate::model::legacy::enums::ChordType::Minor));
}

#[test]
fn cdata_chord_reference_is_read() {
    // `<Chord><![CDATA[0]]></Chord>` on the beat.
    let song = read_gp7("test/chordnames_keyboard.gp");
    let chords: Vec<&Chord> = (0..song.tracks.len())
        .flat_map(|track| beat_chords(&song, track))
        .collect();
    assert!(chords.iter().any(|chord| chord.name == "G"));
}

#[test]
fn files_without_diagrams_read_none() {
    let song = read_gp7("test/let-ring.gp");
    assert!(song.tracks[0].gpif_diagrams.is_empty());
    assert!(beat_chords(&song, 0).is_empty());
}

#[test]
fn gp7_chords_survive_export() {
    for fixture in ["test/fret-diagram.gp", "test/fret-diagram_2instruments.gp"] {
        let song = read_gp7(fixture);
        let back = reread_gp(&song);
        for track in 0..song.tracks.len() {
            assert_eq!(
                back.tracks[track].gpif_diagrams, song.tracks[track].gpif_diagrams,
                "{fixture} track {track}: diagram items"
            );
            assert_eq!(
                beat_chords(&back, track),
                beat_chords(&song, track),
                "{fixture} track {track}: beat chords"
            );
        }
    }
}

#[test]
fn unused_items_are_kept() {
    let mut song = read_gp7("test/fret-diagram.gp");
    song.tracks[0].gpif_diagrams.push(GpifChordItem {
        id: 7,
        name: "Palette only".to_string(),
        ..Default::default()
    });
    let back = reread_gp(&song);
    assert_eq!(back.tracks[0].gpif_diagrams, song.tracks[0].gpif_diagrams);
}

#[test]
fn gp5_chords_get_synthesized_items_on_gpif_export() {
    let gp5 = read_gp5("test/fret-diagram.gp5");
    let back = reread_gpx(&gp5);
    let items = &back.tracks[0].gpif_diagrams;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "Asus4/E");
    let original = beat_chords(&gp5, 0);
    let exported = beat_chords(&back, 0);
    assert_eq!(exported.len(), original.len());
    assert_eq!(exported[0].name, original[0].name);
    assert_eq!(exported[0].strings, original[0].strings);
    assert_eq!(exported[0].first_fret, original[0].first_fret);
    assert_eq!(exported[0].gpif_id, Some(items[0].id));
}

#[test]
fn identical_gp5_chords_share_one_item() {
    let mut song = read_gp5("test/fret-diagram.gp5");
    let chord = beat_chords(&song, 0)[0].clone();
    let beats: Vec<&mut crate::model::legacy::beat::Beat> = song.tracks[0]
        .measures
        .iter_mut()
        .flat_map(|measure| &mut measure.voices)
        .flat_map(|voice| &mut voice.beats)
        .collect();
    let beat_count = beats.len();
    for beat in beats {
        beat.effect.chord = Some(chord.clone());
    }
    let xml = song.write_gpif_xml();
    assert_eq!(xml.matches("<Item ").count(), 1);
    assert_eq!(xml.matches("<Chord>0</Chord>").count(), beat_count);
}

#[test]
fn synthesized_ids_follow_the_kept_ones() {
    let mut song = read_gp7("test/fret-diagram.gp");
    // A GP5-style chord (no GPIF original) next to the kept item 0.
    let beat = song.tracks[0]
        .measures
        .iter_mut()
        .flat_map(|measure| &mut measure.voices)
        .flat_map(|voice| &mut voice.beats)
        .find(|beat| beat.effect.chord.is_none())
        .expect("a beat without a chord");
    beat.effect.chord = Some(Chord {
        name: "D".to_string(),
        first_fret: Some(1),
        strings: vec![-1, -1, 0, 2, 3, 2, -1],
        ..Default::default()
    });
    let back = reread_gp(&song);
    let ids: Vec<(i32, &str)> = back.tracks[0]
        .gpif_diagrams
        .iter()
        .map(|item| (item.id, item.name.as_str()))
        .collect();
    assert_eq!(ids, [(0, "Asus4/E"), (1, "D")]);
}

#[test]
fn chords_are_carried_through_the_optimized_model() {
    let song = read_gp7("test/fret-diagram_2instruments.gp");
    let loaded = legacy_song_to_loaded_score(&song);
    let track = &loaded.score.tracks[0];
    assert_eq!(track.gp_diagrams, song.tracks[0].gpif_diagrams);
    let gp_chords: Vec<Option<i32>> = track
        .measures
        .values()
        .flat_map(|measure| measure.voices.values())
        .flat_map(|voice| &voice.beats)
        .filter_map(|beat| beat.gp_chord.as_ref())
        .map(|chord| chord.gpif_id)
        .collect();
    assert!(!gp_chords.is_empty());
    assert!(gp_chords.iter().all(Option::is_some));

    let back = loaded_score_to_legacy_song(&loaded);
    assert_eq!(back.tracks[0].gpif_diagrams, song.tracks[0].gpif_diagrams);
    assert_eq!(
        beat_chords(&back, 0)
            .iter()
            .map(|chord| chord.gpif_id)
            .collect::<Vec<_>>(),
        beat_chords(&song, 0)
            .iter()
            .map(|chord| chord.gpif_id)
            .collect::<Vec<_>>()
    );
}

#[test]
fn diagrams_survive_a_json_save() {
    let loaded = legacy_song_to_loaded_score(&read_gp7("test/fret-diagram.gp"));
    let json = serde_json::to_string(&loaded.score).expect("save");
    let score: crate::model::optimized::global::Score = serde_json::from_str(&json).expect("load");
    assert_eq!(
        score.tracks[0].gp_diagrams,
        loaded.score.tracks[0].gp_diagrams
    );
}
