//! MusicXML `<tuplet>` notations become `Beat::tuplet_marks`: nesting,
//! each tuplet's own ratio, and how it shows.

use crate::convert::optimized::score_partwise_to_loaded_score;
use crate::model::optimized::beat::{TupletMark, TupletMarkKind, TupletNumberShown};
use crate::model::optimized::global::MeasureIndex;
use crate::tests::common::{TestResult, read_musicxml};

/// Each beat's marks in a measure of the first track's voice 1.
fn marks(file: &str, measure: u16) -> TestResult<Vec<Vec<TupletMark>>> {
    let loaded = score_partwise_to_loaded_score(&read_musicxml(file)?);
    let track = loaded.score.tracks.first().ok_or("no track")?;
    let data = track
        .measures
        .get(&MeasureIndex(measure))
        .ok_or("no measure")?;
    let voice = data.voices.get(&1).ok_or("no voice 1")?;
    Ok(voice
        .beats
        .iter()
        .map(|beat| beat.tuplet_marks.clone())
        .collect())
}

fn start(level: u8, actual: u8, normal: u8) -> (u8, TupletMarkKind, u8, u8) {
    (level, TupletMarkKind::Start, actual, normal)
}

fn stop(level: u8, actual: u8, normal: u8) -> (u8, TupletMarkKind, u8, u8) {
    (level, TupletMarkKind::Stop, actual, normal)
}

fn summary(marks: &[Vec<TupletMark>]) -> Vec<(u8, TupletMarkKind, u8, u8)> {
    marks
        .iter()
        .flatten()
        .map(|mark| (mark.level, mark.kind, mark.actual, mark.normal))
        .collect()
}

#[test]
fn nested_tuplets_keep_their_own_ratios() -> TestResult {
    let first = marks("23d-Tuples-Nested.xml", 0)?;
    // A 3:2 holding a 5:4 as printed (its notes are 15:4).
    assert_eq!(
        summary(&first),
        vec![start(1, 3, 2), start(2, 5, 4), stop(2, 5, 4), stop(1, 3, 2)]
    );
    // Both start on one note, then a second inner one in the same outer.
    let second = summary(&marks("23d-Tuples-Nested.xml", 1)?);
    assert_eq!(
        second,
        vec![
            start(1, 3, 2),
            start(2, 5, 4),
            stop(2, 5, 4),
            start(2, 5, 4),
            stop(1, 3, 2),
            stop(2, 5, 4),
        ]
    );
    // Starts on the first beat, the inner one later.
    assert_eq!(first[0].len(), 1);
    Ok(())
}

#[test]
fn tuplet_display_is_kept() -> TestResult {
    let all: Vec<TupletMark> = (0..8)
        .filter_map(|measure| marks("23b-Tuples-Styles.xml", measure).ok())
        .flatten()
        .flatten()
        .collect();
    assert!(
        all.iter()
            .any(|mark| mark.number == TupletNumberShown::Both)
    );
    assert!(
        all.iter()
            .any(|mark| mark.number == TupletNumberShown::None)
    );
    assert!(all.iter().any(|mark| mark.bracket == Some(false)));
    assert!(all.iter().any(|mark| mark.bracket == Some(true)));
    // Every start has its stop.
    let starts = all
        .iter()
        .filter(|mark| mark.kind == TupletMarkKind::Start)
        .count();
    let stops = all
        .iter()
        .filter(|mark| mark.kind == TupletMarkKind::Stop)
        .count();
    assert_eq!(starts, stops);
    Ok(())
}

/// A note of a test measure: its pitch step, type, time modification and
/// notations.
fn note(kind: &str, actual: u8, normal: u8, notations: &str) -> String {
    format!(
        "<note><pitch><step>C</step><octave>5</octave></pitch><duration>1</duration>\
         <voice>1</voice><type>{kind}</type><time-modification><actual-notes>{actual}</actual-notes>\
         <normal-notes>{normal}</normal-notes></time-modification><notations>{notations}</notations></note>"
    )
}

#[test]
fn an_unprinted_inner_ratio_is_divided_out() -> TestResult {
    let notes = [
        note(
            "eighth",
            3,
            2,
            r#"<tuplet type="start" number="1" bracket="no"/>"#,
        ),
        note(
            "16th",
            9,
            4,
            r#"<tuplet type="start" number="2" show-number="both"/>"#,
        ),
        note("16th", 9, 4, ""),
        note("16th", 9, 4, r#"<tuplet type="stop" number="2"/>"#),
        note("eighth", 3, 2, r#"<tuplet type="stop" number="1"/>"#),
    ]
    .concat();
    let xml = format!(
        "<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>A</part-name>\
         </score-part></part-list><part id=\"P1\"><measure number=\"1\"><attributes>\
         <divisions>12</divisions><time><beats>2</beats><beat-type>4</beat-type></time></attributes>\
         {notes}</measure></part></score-partwise>"
    );
    let partwise: crate::model::musicxml::ScorePartwise = quick_xml::de::from_str(&xml)?;
    let loaded = score_partwise_to_loaded_score(&partwise);
    let voice = loaded
        .score
        .tracks
        .first()
        .and_then(|track| track.measures.get(&MeasureIndex(0)))
        .and_then(|data| data.voices.get(&1))
        .ok_or("no voice")?;
    let all: Vec<Vec<TupletMark>> = voice
        .beats
        .iter()
        .map(|beat| beat.tuplet_marks.clone())
        .collect();
    assert_eq!(
        summary(&all),
        vec![start(1, 3, 2), start(2, 3, 2), stop(2, 3, 2), stop(1, 3, 2)]
    );
    assert_eq!(all[0][0].bracket, Some(false));
    assert_eq!(all[1][0].number, TupletNumberShown::Both);
    assert_eq!(all[1][0].bracket, None);
    Ok(())
}

/// Written back to MusicXML and read again, nested marks keep their
/// levels, ratios and display.
#[test]
fn tuplet_marks_survive_a_musicxml_round_trip() -> TestResult {
    use crate::convert::musicxml::from_optimized::loaded_score_to_score_partwise;
    let first = score_partwise_to_loaded_score(&read_musicxml("23d-Tuples-Nested.xml")?);
    let written = loaded_score_to_score_partwise(&first);
    let again = score_partwise_to_loaded_score(&written);
    let beats = |loaded: &crate::model::optimized::LoadedScore| -> Vec<Vec<TupletMark>> {
        loaded
            .score
            .tracks
            .first()
            .and_then(|track| track.measures.get(&MeasureIndex(1)))
            .and_then(|data| data.voices.get(&1))
            .map(|voice| {
                voice
                    .beats
                    .iter()
                    .map(|beat| beat.tuplet_marks.clone())
                    .collect()
            })
            .unwrap_or_default()
    };
    assert!(!beats(&first).is_empty());
    assert_eq!(beats(&again), beats(&first));
    Ok(())
}

/// A format 4 save (no tuplet marks) still loads, as the current format.
#[test]
fn format_4_saves_load_without_marks() -> TestResult {
    use crate::model::optimized::global::{SCORE_FORMAT_VERSION, Score};
    let loaded = score_partwise_to_loaded_score(&read_musicxml("23a-Tuples.xml")?);
    let mut json = serde_json::to_value(&loaded.score)?;
    json["format_version"] = serde_json::json!(4);
    let mut removed = 0;
    for track in json["tracks"].as_array_mut().ok_or("tracks")? {
        for (_, measure) in track["measures"].as_object_mut().ok_or("measures")? {
            for (_, voice) in measure["voices"].as_object_mut().ok_or("voices")? {
                for beat in voice["beats"].as_array_mut().ok_or("beats")? {
                    let beat = beat.as_object_mut().ok_or("beat")?;
                    if beat.remove("tuplet_marks").is_some() {
                        removed += 1;
                    }
                }
            }
        }
    }
    assert!(removed > 0);
    let score: Score = serde_json::from_value(json)?;
    assert_eq!(score.format_version, SCORE_FORMAT_VERSION);
    assert!(
        score
            .tracks
            .iter()
            .flat_map(|track| track.measures.values())
            .flat_map(|measure| measure.voices.values())
            .flat_map(|voice| &voice.beats)
            .all(|beat| beat.tuplet_marks.is_empty())
    );
    Ok(())
}

/// A chord's tuplet start repeated on each of its notes opens one tuplet
/// (else the next tuplet's ratio would be divided by a leftover); marks on
/// a later chord note reach the beat.
#[test]
fn chord_notes_share_their_tuplet_marks() -> TestResult {
    let chord_note = |notations: &str| {
        format!(
            "<note><chord/><pitch><step>E</step><octave>5</octave></pitch><duration>1</duration>\
             <voice>1</voice><type>eighth</type><time-modification><actual-notes>3</actual-notes>\
             <normal-notes>2</normal-notes></time-modification><notations>{notations}</notations></note>"
        )
    };
    let begin = r#"<tuplet type="start" number="1"/>"#;
    let end = r#"<tuplet type="stop" number="1"/>"#;
    let notes = [
        note("eighth", 3, 2, begin),
        chord_note(begin),
        note("eighth", 3, 2, ""),
        note("eighth", 3, 2, ""),
        // The stop only on the chord's second note.
        chord_note(end),
        // A second triplet: its ratio untouched by the first.
        note("eighth", 3, 2, begin),
        note("eighth", 3, 2, ""),
        note("eighth", 3, 2, end),
    ]
    .concat();
    let xml = format!(
        "<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>A</part-name>\
         </score-part></part-list><part id=\"P1\"><measure number=\"1\"><attributes>\
         <divisions>3</divisions><time><beats>2</beats><beat-type>4</beat-type></time></attributes>\
         {notes}</measure></part></score-partwise>"
    );
    let partwise: crate::model::musicxml::ScorePartwise = quick_xml::de::from_str(&xml)?;
    let loaded = score_partwise_to_loaded_score(&partwise);
    let voice = loaded
        .score
        .tracks
        .first()
        .and_then(|track| track.measures.get(&MeasureIndex(0)))
        .and_then(|data| data.voices.get(&1))
        .ok_or("no voice")?;
    let all: Vec<Vec<TupletMark>> = voice
        .beats
        .iter()
        .map(|beat| beat.tuplet_marks.clone())
        .collect();
    assert_eq!(
        summary(&all),
        vec![start(1, 3, 2), stop(1, 3, 2), start(1, 3, 2), stop(1, 3, 2)]
    );
    assert_eq!(all[0].len(), 1);
    Ok(())
}
