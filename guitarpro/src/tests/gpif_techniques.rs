//! Bends, whammy bar, tremolo picking, tapping, slapping, arpeggios and
//! fingerings of GP6–7 files: read, carried through the optimized model,
//! written back.

use super::common::{TestResult, read_file, read_gp7, read_gpx};
use crate::convert::legacy::loaded_score_to_legacy_song;
use crate::convert::optimized::legacy::legacy_song_to_loaded_score;
use crate::io::gpif::Gpif;
use crate::io::gpif_export::SongGpifExportOps;
use crate::io::gpif_import::SongGpifOps;
use crate::model::legacy::effects::BendEffect;
use crate::model::legacy::enums::{BeatStrokeDirection, BendType, Fingering, SlapEffect};
use crate::model::legacy::song::Song;

/// What a beat keeps of the techniques here.
fn techniques(song: &Song) -> Vec<String> {
    let curve = |bend: &Option<BendEffect>| {
        bend.as_ref().map(|bend| {
            let points: Vec<(u8, i8)> = bend
                .points
                .iter()
                .map(|point| (point.position, point.value))
                .collect();
            (bend.kind.clone(), bend.value, points)
        })
    };
    song.tracks
        .iter()
        .flat_map(|track| &track.measures)
        .flat_map(|measure| &measure.voices)
        .flat_map(|voice| &voice.beats)
        .map(|beat| {
            let notes: Vec<_> = beat
                .notes
                .iter()
                .map(|note| {
                    let effect = &note.effect;
                    (
                        curve(&effect.bend),
                        effect
                            .tremolo_picking
                            .as_ref()
                            .map(|picking| picking.duration.value),
                        effect.left_hand_finger.clone(),
                        effect.right_hand_finger.clone(),
                        effect.hammer,
                    )
                })
                .collect();
            let effect = &beat.effect;
            format!(
                "{:?} {:?} {:?} {} {notes:?}",
                curve(&effect.tremolo_bar),
                effect.slap_effect,
                effect.arpeggio,
                effect.vibrato,
            )
        })
        .collect()
}

fn read_xml(xml: &str) -> TestResult<Song> {
    let gpif: Gpif = quick_xml::de::from_str(xml)?;
    let mut song = Song::default();
    song.read_gpif(&gpif);
    Ok(song)
}

const FILES: [&str; 12] = [
    "bend",
    "basic-bend",
    "tremolos",
    "arpeggio",
    "fingering",
    "slur",
    "slur_hammer_slur",
    "vibrato",
    "rasg",
    "brush",
    "tremolo-bar",
    "tap-slap-pop",
];

#[test]
fn techniques_roundtrip_through_both_flavours() -> TestResult {
    for (index, name) in FILES.iter().enumerate() {
        let mut songs = vec![read_gp7(&format!("test/{name}.gp"))];
        // The last two have no GP6 version.
        if index < 10 {
            songs.push(read_gpx(&format!("test/{name}.gpx")));
        }
        for song in songs {
            let read = techniques(&song);
            let back = loaded_score_to_legacy_song(&legacy_song_to_loaded_score(&song));
            assert_eq!(techniques(&back), read, "{name} through the model");
            let gp7 = read_xml(&back.write_gpif_xml_gp7())?;
            assert_eq!(techniques(&gp7), read, "{name} through GP7");
            let gp6 = read_xml(&back.write_gpif_xml())?;
            assert_eq!(techniques(&gp6), read, "{name} through GP6");
        }
    }
    Ok(())
}

fn bends(song: &Song) -> Vec<(BendType, i8, i8)> {
    song.tracks
        .iter()
        .flat_map(|track| &track.measures)
        .flat_map(|measure| &measure.voices)
        .flat_map(|voice| &voice.beats)
        .flat_map(|beat| {
            let whammy = beat.effect.tremolo_bar.iter();
            whammy.chain(
                beat.notes
                    .iter()
                    .filter_map(|note| note.effect.bend.as_ref()),
            )
        })
        .map(|bend| {
            let value = |point: Option<&crate::model::legacy::effects::BendPoint>| {
                point.map_or(0, |point| point.value)
            };
            (
                bend.kind.clone(),
                value(bend.points.first()),
                value(bend.points.last()),
            )
        })
        .collect()
}

/// The same scores saved as GP5: the same bends (their `value`s can be 0
/// there).
#[test]
fn gp7_bends_are_those_of_gp5() -> TestResult {
    // GP6–7 write the first one, a bend released and bent again, as three
    // tied notes.
    for (name, first) in [("bend", 1), ("basic-bend", 0)] {
        let mut gp5 = Song::default();
        gp5.read_gp5(&read_file(format!("test/{name}.gp5")))?;
        let read = bends(&gp5).split_off(first);
        assert!(!read.is_empty(), "{name}");
        for song in [
            read_gp7(&format!("test/{name}.gp")),
            read_gpx(&format!("test/{name}.gpx")),
        ] {
            assert_eq!(bends(&song).split_off(first * 3), read, "{name}");
        }
    }
    Ok(())
}

#[test]
fn techniques_are_read() {
    let beats = |song: &Song| -> Vec<crate::model::legacy::beat::Beat> {
        song.tracks
            .iter()
            .flat_map(|track| &track.measures)
            .flat_map(|measure| &measure.voices)
            .flat_map(|voice| voice.beats.clone())
            .collect()
    };
    let slaps: Vec<SlapEffect> = beats(&read_gp7("test/tap-slap-pop.gp"))
        .into_iter()
        .map(|beat| beat.effect.slap_effect)
        .filter(|slap| *slap != SlapEffect::None)
        .collect();
    assert_eq!(
        slaps,
        [
            SlapEffect::Tapping,
            SlapEffect::Slapping,
            SlapEffect::Popping
        ]
    );

    let arpeggios: Vec<BeatStrokeDirection> = beats(&read_gp7("test/arpeggio.gp"))
        .into_iter()
        .map(|beat| beat.effect.arpeggio)
        .filter(|direction| *direction != BeatStrokeDirection::None)
        .collect();
    assert_eq!(
        arpeggios,
        [BeatStrokeDirection::Up, BeatStrokeDirection::Down]
    );

    let speeds: Vec<u16> = beats(&read_gp7("test/tremolos.gp"))
        .iter()
        .filter_map(|beat| beat.notes.first()?.effect.tremolo_picking.clone())
        .map(|picking| picking.duration.value)
        .collect();
    assert_eq!(speeds, [8, 16, 32]);

    let fingers: Vec<Fingering> = beats(&read_gp7("test/fingering.gp"))
        .iter()
        .flat_map(|beat| &beat.notes)
        .map(|note| note.effect.left_hand_finger.clone())
        .filter(|finger| *finger != Fingering::Open)
        .collect();
    assert!(!fingers.is_empty());

    let whammy = bends(&read_gp7("test/tremolo-bar.gp"));
    assert!(!whammy.is_empty());
}
