//! GP6–7 bar clefs (`<Clef>` + `<Ottavia>`): read, carried through the
//! optimized model, written back.

use super::common::{read_file, read_gp7, read_gpx};
use crate::convert::legacy::loaded_score_to_legacy_song;
use crate::convert::optimized::legacy::legacy_song_to_loaded_score;
use crate::error::GpResult;
use crate::model::legacy::enums::{BarClef, MeasureClef};
use crate::model::legacy::song::Song;
use crate::model::optimized::global::MeasureIndex;
use crate::model::optimized::track::Clef;

/// `test/clefs.gp(x)`: one piano track, a clef per bar.
fn expected() -> Vec<BarClef> {
    let clef = |sign, octaves| BarClef { sign, octaves };
    vec![
        clef(MeasureClef::Treble, 0),
        clef(MeasureClef::Treble, -1),
        clef(MeasureClef::Treble, 1),
        clef(MeasureClef::Treble, 2),
        clef(MeasureClef::Bass, 0),
        clef(MeasureClef::Alto, 0),
        clef(MeasureClef::Tenor, 0),
    ]
}

fn bar_clefs(song: &Song) -> Vec<Option<BarClef>> {
    song.tracks[0]
        .measures
        .iter()
        .map(|measure| measure.clef)
        .collect()
}

#[test]
fn gp7_and_gpx_bars_read_their_clefs() {
    let expected: Vec<Option<BarClef>> = expected().into_iter().map(Some).collect();
    assert_eq!(bar_clefs(&read_gp7("test/clefs.gp")), expected);
    assert_eq!(bar_clefs(&read_gpx("test/clefs.gpx")), expected);
}

#[test]
fn gp5_bars_have_no_clef() -> GpResult<()> {
    let mut song = Song::default();
    song.read_gp5(&read_file("test/keysig.gp5".to_owned()))?;
    assert!(bar_clefs(&song).iter().all(Option::is_none));
    // Nor once through the optimized model.
    let back = loaded_score_to_legacy_song(&legacy_song_to_loaded_score(&song));
    assert!(bar_clefs(&back).iter().all(Option::is_none));
    Ok(())
}

#[test]
fn optimized_model_keeps_the_first_clef_and_each_change() {
    let loaded = legacy_song_to_loaded_score(&read_gp7("test/clefs.gp"));
    let score = &loaded.score;
    let track = &score.tracks[0];
    let staff = &score.staves[usize::from(track.staves[0].0)];
    assert_eq!(staff.clef, Clef::Treble);
    let clefs: Vec<Option<Clef>> = (0..7)
        .map(|index| {
            track
                .measures
                .get(&MeasureIndex(index))
                .and_then(|data| data.clef)
        })
        .collect();
    assert_eq!(
        clefs,
        vec![
            Some(Clef::Treble),
            Some(Clef::Treble8vb),
            Some(Clef::Treble8va),
            Some(Clef::Treble15ma),
            Some(Clef::Bass),
            Some(Clef::Alto),
            Some(Clef::Tenor),
        ]
    );
}

#[test]
fn unchanged_clefs_are_not_repeated() {
    let mut song = read_gp7("test/clefs.gp");
    for measure in &mut song.tracks[0].measures {
        measure.clef = Some(BarClef {
            sign: MeasureClef::Bass,
            octaves: -1,
        });
    }
    let loaded = legacy_song_to_loaded_score(&song);
    let track = &loaded.score.tracks[0];
    assert_eq!(
        loaded.score.staves[usize::from(track.staves[0].0)].clef,
        Clef::Bass8vb
    );
    let set: Vec<u16> = track
        .measures
        .iter()
        .filter(|(_, data)| data.clef.is_some())
        .map(|(index, _)| index.0)
        .collect();
    assert_eq!(set, vec![0]);
    // Back to GP: every bar gets the clef again.
    let back = loaded_score_to_legacy_song(&loaded);
    assert!(bar_clefs(&back).iter().all(|clef| *clef
        == Some(BarClef {
            sign: MeasureClef::Bass,
            octaves: -1,
        })));
}

#[test]
fn gp7_and_gpx_writers_keep_the_clefs() -> GpResult<()> {
    let expected: Vec<Option<BarClef>> = expected().into_iter().map(Some).collect();
    let song =
        loaded_score_to_legacy_song(&legacy_song_to_loaded_score(&read_gp7("test/clefs.gp")));
    let mut reread = Song::default();
    reread.read_gp(&song.write_gp()?)?;
    assert_eq!(bar_clefs(&reread), expected);
    let mut reread = Song::default();
    reread.read_gpx(&song.write_gpx()?)?;
    assert_eq!(bar_clefs(&reread), expected);
    Ok(())
}

#[test]
fn gpif_names() {
    for sign in [
        MeasureClef::Treble,
        MeasureClef::Bass,
        MeasureClef::Tenor,
        MeasureClef::Alto,
        MeasureClef::Neutral,
    ] {
        assert_eq!(MeasureClef::from_gpif(sign.gpif_name()), Some(sign));
    }
    assert_eq!(MeasureClef::from_gpif("G1"), None);
    for octaves in [-2, -1, 1, 2] {
        let clef = BarClef {
            sign: MeasureClef::Treble,
            octaves,
        };
        assert_eq!(
            clef.ottavia_gpif().and_then(BarClef::octaves_from_gpif),
            Some(octaves)
        );
    }
    assert_eq!(BarClef::octaves_from_gpif("22ma"), None);
    let plain = BarClef {
        sign: MeasureClef::Treble,
        octaves: 0,
    };
    assert_eq!(plain.ottavia_gpif(), None);
}
