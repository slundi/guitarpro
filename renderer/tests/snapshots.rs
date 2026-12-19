//! SVG snapshots (insta) of small test files, one notation topic each.
//! Review changes with `cargo insta review`, or accept them all with
//! `INSTA_UPDATE=always cargo test -p renderer --test snapshots`.

mod common;

use common::{TestResult, musicxml, render, score};

#[test]
fn key_signatures_and_accidentals_gp5() -> TestResult {
    insta::assert_snapshot!(render(&score("keysig.gp5")?, 8)?);
    Ok(())
}

#[test]
fn durations_flags_and_dots_gp3() -> TestResult {
    insta::assert_snapshot!(render(&score("Duration.gp3")?, 6)?);
    Ok(())
}

#[test]
fn chords_seconds_and_ledger_lines_gp5() -> TestResult {
    insta::assert_snapshot!(render(&score("beams-stems-ledger-lines.gp5")?, 1)?);
    Ok(())
}

#[test]
fn whole_bar_rests_gp5() -> TestResult {
    insta::assert_snapshot!(render(&score("rest-centered.gp5")?, 3)?);
    Ok(())
}

#[test]
fn clefs_musicxml() -> TestResult {
    insta::assert_snapshot!(render(&musicxml("12a-Clefs.xml")?, 20)?);
    Ok(())
}

#[test]
fn pitches_musicxml() -> TestResult {
    insta::assert_snapshot!(render(&musicxml("01a-Pitches-Pitches.xml")?, 26)?);
    Ok(())
}

#[test]
fn rests_musicxml() -> TestResult {
    insta::assert_snapshot!(render(&musicxml("02a-Rests-Durations.xml")?, 8)?);
    Ok(())
}

#[test]
fn repeats_musicxml() -> TestResult {
    insta::assert_snapshot!(render(&musicxml("45a-SimpleRepeat.xml")?, 8)?);
    Ok(())
}

#[test]
fn ties_musicxml() -> TestResult {
    insta::assert_snapshot!(render(&musicxml("33i-Ties-NotEnded.xml")?, 5)?);
    Ok(())
}

#[test]
fn grace_notes_musicxml() -> TestResult {
    insta::assert_snapshot!(render(&musicxml("24a-GraceNotes.xml")?, 3)?);
    Ok(())
}

#[test]
fn tuplets_musicxml() -> TestResult {
    insta::assert_snapshot!(render(&musicxml("23a-Tuples.xml")?, 2)?);
    Ok(())
}

#[test]
fn voices_gp5() -> TestResult {
    insta::assert_snapshot!(render(&score("Voices.gp5")?, 3)?);
    Ok(())
}

#[test]
fn key_cancels_musicxml() -> TestResult {
    insta::assert_snapshot!(render(&musicxml("13e-KeySignatures-Cancel.xml")?, 5)?);
    Ok(())
}

#[test]
fn barlines_musicxml() -> TestResult {
    insta::assert_snapshot!(render(&musicxml("46a-Barlines.xml")?, 12)?);
    Ok(())
}

#[test]
fn clefs_gp7() -> TestResult {
    insta::assert_snapshot!(render(&score("clefs.gp")?, 7)?);
    Ok(())
}
