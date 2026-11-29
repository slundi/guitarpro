//! GPIF (GP6 `.gpx` / GP7 `.gp`) capo: `<Property name="CapoFret">` is read
//! into the legacy `Track.offset` and written back.

use super::common::{read_gp7, read_gpx};
use crate::io::gpif::Gpif;
use crate::io::gpif_export::SongGpifExportOps;
use crate::io::gpif_import::SongGpifOps;
use crate::model::legacy::song::Song;

/// Parse a GPIF XML document into a legacy `Song`.
fn song_from_gpif_xml(xml: &str) -> Song {
    let gpif: Gpif = quick_xml::de::from_str(xml).expect("GPIF XML should parse");
    let mut song = Song::default();
    song.read_gpif(&gpif);
    song
}

/// `xml` with the first track's GP6-style track-level `<Properties>` moved
/// into a GP7-style `<Staves><Staff><Properties>` block.
fn as_gp7_staff_properties(xml: &str) -> String {
    let start = xml.find("<Properties>").expect("track properties");
    let end = xml[start..]
        .find("</Properties>")
        .expect("end of properties")
        + start
        + "</Properties>".len();
    let props = &xml[start..end];
    format!(
        "{}<Staves><Staff>{props}</Staff></Staves>{}",
        &xml[..start],
        &xml[end..]
    )
}

fn with_capo(fixture: &str, capo: i32) -> Song {
    let mut song = read_gp7(fixture);
    song.tracks[0].offset = capo;
    song
}

#[test]
fn capo_export_writes_capo_fret_property() {
    let xml = with_capo("test/let-ring.gp", 3).write_gpif_xml();
    assert!(
        xml.contains("<Property name=\"CapoFret\"><Fret>3</Fret></Property>"),
        "exported GPIF should carry the capo"
    );
}

#[test]
fn capo_export_omits_property_without_capo() {
    let xml = with_capo("test/let-ring.gp", 0).write_gpif_xml();
    assert!(!xml.contains("CapoFret"), "no capo → no CapoFret property");
}

#[test]
fn capo_roundtrips_through_track_level_properties() {
    let xml = with_capo("test/let-ring.gp", 4).write_gpif_xml();
    let song = song_from_gpif_xml(&xml);
    assert_eq!(song.tracks[0].offset, 4);
}

#[test]
fn capo_is_read_from_gp7_staff_properties() {
    let xml = as_gp7_staff_properties(&with_capo("test/let-ring.gp", 5).write_gpif_xml());
    assert!(xml.contains("<Staves><Staff><Properties>"));
    let song = song_from_gpif_xml(&xml);
    assert_eq!(song.tracks[0].offset, 5);
    // The staff block also carries the tuning, read the same way.
    let midi: Vec<i8> = song.tracks[0]
        .strings
        .iter()
        .map(|(_, pitch)| *pitch)
        .collect();
    assert_eq!(midi, vec![40, 45, 50, 55, 59, 64]);
}

#[test]
fn negative_capo_fret_is_clamped_to_zero() {
    let xml = with_capo("test/let-ring.gp", 2)
        .write_gpif_xml()
        .replace("<Fret>2</Fret>", "<Fret>-1</Fret>");
    let song = song_from_gpif_xml(&xml);
    assert_eq!(song.tracks[0].offset, 0);
}

#[test]
fn real_fixtures_without_capo_read_zero() {
    // Both containers write `<Property name="CapoFret"><Fret>0</Fret>`.
    assert_eq!(read_gp7("test/let-ring.gp").tracks[0].offset, 0);
    assert_eq!(read_gpx("test/let-ring.gpx").tracks[0].offset, 0);
}

#[test]
fn capo_reaches_the_optimized_model() {
    use crate::convert::optimized::legacy::legacy_song_to_loaded_score;
    use crate::model::optimized::global::InstrumentKind;
    let loaded = legacy_song_to_loaded_score(&with_capo("test/let-ring.gp", 2));
    let instrument = &loaded.score.instruments[loaded.score.tracks[0].instrument.0 as usize];
    match &instrument.kind {
        InstrumentKind::Stringed { capo, .. } => assert_eq!(*capo, 2),
        other => panic!("expected a stringed instrument, got {other:?}"),
    }
}

#[test]
fn capo_survives_gp7_container_roundtrip() {
    let bytes = with_capo("test/let-ring.gp", 7)
        .write_gp()
        .expect("write .gp");
    let mut song = Song::default();
    song.read_gp(&bytes).expect("read .gp");
    assert_eq!(song.tracks[0].offset, 7);
}
