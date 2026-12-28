//! Measure repeats (`%`) read from MuseScore and MusicXML.

use crate::convert::mscz::mscx_to_loaded_score;
use crate::convert::optimized::score_partwise_to_loaded_score;
use crate::error::GpResult;
use crate::io::mscz::parse_mscx;
use crate::model::musicxml::ScorePartwise;
use crate::model::optimized::LoadedScore;
use crate::model::optimized::track::MeasureRepeatKind::{self, Double, Fourth, Single};

fn kinds(loaded: &LoadedScore) -> Vec<Option<MeasureRepeatKind>> {
    loaded.score.tracks[0]
        .measures
        .values()
        .map(|data| data.repeat.as_ref().map(|repeat| repeat.kind))
        .collect()
}

/// A one-staff score of `measures`.
fn mscx(measures: &str) -> GpResult<LoadedScore> {
    let raw = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<museScore version="4.40"><Score><Division>480</Division>
<Part id="1"><Staff id="1"><StaffType group="pitched"/></Staff><trackName>Piano</trackName></Part>
<Staff id="1">{measures}</Staff></Score></museScore>"#
    );
    Ok(mscx_to_loaded_score(&parse_mscx(&raw)?).score)
}

#[test]
fn reads_musescore_measure_repeats() -> GpResult<()> {
    let note = "<Measure><voice><Chord><durationType>whole</durationType>\
        <Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></voice></Measure>";
    let sign = |count: u8, span: u8| {
        format!(
            "<Measure><measureRepeatCount>{count}</measureRepeatCount><voice><MeasureRepeat>\
            <subtype>{span}</subtype><durationType>measure</durationType>\
            <duration>4/4</duration></MeasureRepeat></voice></Measure>"
        )
    };
    let counted = |count: u8| {
        format!(
            "<Measure><measureRepeatCount>{count}</measureRepeatCount><voice><Rest>\
            <durationType>measure</durationType><duration>4/4</duration></Rest></voice></Measure>"
        )
    };
    // One bar, then two with the sign in the second, then four with it in
    // the first.
    let measures = [
        note.to_owned(),
        sign(1, 1),
        counted(1),
        sign(2, 2),
        sign(1, 4),
        counted(2),
        counted(3),
        counted(4),
    ]
    .concat();
    assert_eq!(
        kinds(&mscx(&measures)?),
        [
            None,
            Some(Single),
            Some(Double),
            Some(Double),
            Some(Fourth),
            Some(Fourth),
            Some(Fourth),
            Some(Fourth),
        ]
    );
    Ok(())
}

#[test]
fn reads_musicxml_measure_repeats() -> Result<(), quick_xml::DeError> {
    let bar = |number: u8, style: &str| {
        format!(
            r#"<measure number="{number}"><attributes><divisions>1</divisions>{style}</attributes>
<note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><voice>1</voice></note></measure>"#
        )
    };
    let start = |span: &str| {
        format!(
            r#"<measure-style><measure-repeat type="start" slashes="1">{span}</measure-repeat></measure-style>"#
        )
    };
    let stop = r#"<measure-style><measure-repeat type="stop"/></measure-style>"#;
    let raw = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
<part id="P1">{}{}{}{}{}{}</part></score-partwise>"#,
        bar(1, ""),
        bar(2, &start("1")),
        bar(3, ""),
        bar(4, stop),
        bar(5, &start("2")),
        bar(6, ""),
    );
    let partwise: ScorePartwise = quick_xml::de::from_str(&raw)?;
    let loaded = score_partwise_to_loaded_score(&partwise);
    assert_eq!(
        kinds(&loaded),
        [
            None,
            Some(Single),
            Some(Single),
            None,
            Some(Double),
            Some(Double)
        ]
    );
    // The repeated bars keep their notes.
    let written = loaded.score.tracks[0]
        .measures
        .values()
        .all(|data| data.voices.values().any(|voice| !voice.beats.is_empty()));
    assert!(written);
    Ok(())
}
