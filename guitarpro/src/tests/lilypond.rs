//! LilyPond export: what is written for the test files. The expected texts
//! were engraved with LilyPond 2.26 and compared with the score.

use crate::convert::lilypond::{
    LilyPond, LilyPondOptions, score_to_lilypond, score_to_lilypond_with,
};
use crate::convert::optimized::score_partwise_to_loaded_score;
use crate::io::any::read_score_bytes;
use crate::model::optimized::LoadedScore;
use crate::tests::common::{TestResult, read_file, read_musicxml};

fn load(name: &str) -> TestResult<LoadedScore> {
    Ok(read_score_bytes(&read_file(name.to_string()))?.0)
}

fn lilypond(name: &str) -> TestResult<LilyPond> {
    Ok(score_to_lilypond(&load(name)?.score, &[]))
}

/// The lines of a variable, without their bar checks.
fn variable<'text>(text: &'text str, name: &str) -> TestResult<Vec<&'text str>> {
    let start = text
        .find(&format!("\n{name} = "))
        .ok_or_else(|| format!("no {name}"))?;
    Ok(text[start + 1..]
        .lines()
        .skip(1)
        .take_while(|line| *line != "}")
        .map(|line| line.split(" | %").next().unwrap_or(line).trim())
        .collect())
}

#[test]
fn voices_strings_and_tuplets() -> TestResult {
    let text = lilypond("volta.gp5")?.text;
    let first = variable(&text, "trackAVoiceA")?;
    assert_eq!(
        first[0],
        "\\voiceOne \\tuplet 3/2 { e'8\\1\\f b8\\2 g8\\3 } \\tuplet 3/2 { g'8\\1 b8\\2 g8\\3 } \
         \\tuplet 3/2 { g'8\\1 b8\\2 g8\\3 }"
    );
    let second = variable(&text, "trackAVoiceB")?;
    assert!(second[0].starts_with("\\voiceTwo e,2.\\6"), "{second:?}");
    assert!(text.contains("\\stringTuning <e, a, d g b e'>"));
    assert_eq!(
        variable(&text, "trackAClefs")?[0],
        "\\clef \"treble_8\" s2."
    );
    // A tuplet of several lengths is one bracket.
    let text = lilypond("testIrrTuplet.gp")?.text;
    assert_eq!(
        variable(&text, "trackAVoiceA")?,
        ["r2 r4 \\tuplet 3/2 { r16 g'16\\2~\\f g'8\\2 dis''8\\2 }"]
    );
    Ok(())
}

#[test]
fn repeats_endings_and_jumps() -> TestResult {
    let text = lilypond("volta.gp5")?.text;
    assert_eq!(
        variable(&text, "structure")?,
        [
            "\\tempo 4 = 100 s2.",
            "s2.*5",
            "\\set Score.repeatCommands = #'((volta \"1.\")) s2.",
            "\\set Score.repeatCommands = #'((volta #f) end-repeat (volta \"2., 3., 6., 8.\")) s2.",
            "\\set Score.repeatCommands = #'((volta #f)) \\bar \"|.\"",
        ]
    );
    let text = lilypond("repeats.gp")?.text;
    let structure = variable(&text, "structure")?;
    assert_eq!(
        structure[1],
        "\\set Score.repeatCommands = #'(end-repeat start-repeat) \\jump \"4x\" s1"
    );
    // A section can't be LilyPond's section label next to a segno.
    let text = lilypond("Demo v5.gp5")?.text;
    assert!(text.contains("\\segnoMark \\default \\textMark \"Theme\""));
    assert!(text.contains("\\jump \"D.S. al Coda\""));
    assert!(text.contains("\\sectionLabel \"Intro\""));
    Ok(())
}

#[test]
fn graces_leave_room_in_every_staff() -> TestResult {
    let text = lilypond("grace.gp5")?.text;
    let voice = variable(&text, "trackAVoiceA")?;
    assert_eq!(
        voice[0],
        "\\slashedGrace { cis'8\\2 } d'4\\2\\f f'4\\1 \\grace { gis'8\\1\\=9( } a'4\\1\\=9) f'4\\1"
    );
    assert!(voice[1].starts_with("\\slashedGrace { cis'8\\2\\glissando } d'4\\2"));
    assert_eq!(variable(&text, "structure")?[1], "\\grace s8 s1");
    Ok(())
}

#[test]
fn techniques_from_beat_to_beat() -> TestResult {
    let voice = |name: &str| -> TestResult<Vec<String>> {
        let text = lilypond(name)?.text;
        let lines = variable(&text, "trackAVoiceA")?;
        Ok(lines.into_iter().map(str::to_string).collect())
    };
    assert_eq!(
        voice("legato-slide.gp")?,
        ["\\voiceOne r4 a4\\4\\glissando(\\mf b4\\4)\\mp r4"]
    );
    // A hairpin ends with its last note.
    assert_eq!(
        voice("crescendo-diminuendo.gp")?,
        [
            "c'4\\3\\mf e2\\4\\< c'4\\5",
            "c'4\\3\\! e2\\4\\> c'4\\5",
            "<>\\!"
        ]
    );
    assert_eq!(
        voice("ottava1.gp")?[1..4],
        [
            "fis1\\4",
            "\\ottava #0 \\ottava #-1 g1\\4",
            "\\ottava #0 \\ottava #2 a1\\4"
        ]
    );
    assert_eq!(
        voice("fermata.gp")?[2],
        "d'4\\4\\fermata r4\\fermata cis4\\5\\fermata r4"
    );
    // A slur over the whole passage is one, hammer-ons in it or not.
    assert_eq!(
        voice("slur_hammer_slur.gp")?[0],
        "c'4\\2(\\mf d'4\\2 e'4\\2 f'4\\2)"
    );
    Ok(())
}

#[test]
fn effects_in_signs_and_words() -> TestResult {
    let written = lilypond("Effects.gp5")?;
    for mark in [
        "\\deadNote ",
        "\\parenthesize ",
        "\\harmonic",
        "\"A.H.\"",
        "\"bend full\"",
        "\"w/bar\"",
        "\"vib.\"",
        "\"P.M.\"",
        "\"let ring\"",
        "\\trill",
        "\\bendAfter #-3 ",
        "\\bendAfter #3 ",
        "\\upbow",
        "\\downbow",
        "\\once \\arpeggioArrow",
        "\\rightHandFinger #1 ",
        "\"fade in\"",
        ":16",
        "->",
        "-.",
    ] {
        assert!(written.text.contains(mark), "{mark}");
    }
    let losses: Vec<&str> = written.losses.iter().map(|(name, _)| name).collect();
    assert!(losses.contains(&"Bend curve (text kept)"), "{losses:?}");
    assert!(
        written
            .text
            .contains("\n% Left out: Bend curve (text kept) (")
    );
    Ok(())
}

#[test]
fn drums_capos_and_words() -> TestResult {
    let text = lilypond("all-percussion.gp5")?.text;
    let hits = variable(&text, "trackAVoiceA")?;
    assert_eq!(hits[3..5], ["bda2 bd2", "ss2 sna2"]);
    assert!(text.contains("\\new DrumStaff"));
    assert!(!text.contains("TabStaff"));

    let text = lilypond("capo-fret.gp5")?.text;
    assert!(text.contains("\\small \"capo 1\""));

    let text = lilypond("Demo v5.gp5")?.text;
    let words = variable(&text, "trackCVerseA")?;
    assert_eq!(words[0], "\\skip 1*2");
    assert!(
        words[1].starts_with("\"hi\"") && words[1].contains(" -- "),
        "{words:?}"
    );
    assert!(text.contains("\\new Lyrics \\with { associatedVoice = \"trackCVoiceA\" }"));
    Ok(())
}

#[test]
fn asked_tracks_in_their_order() -> TestResult {
    let loaded = load("Demo v5.gp5")?;
    let text = score_to_lilypond(&loaded.score, &[3, 0, 99]).text;
    let titles: Vec<&str> = text
        .lines()
        .filter(|line| line.starts_with("% Track"))
        .collect();
    assert_eq!(titles, ["% Track 4: Bass", "% Track 1: Rhythm Guitar"]);
    // Only the first staff has the tempos and repeats.
    assert_eq!(text.matches("\\meter \\structure").count(), 1);
    assert!(!text.contains("trackC"));
    Ok(())
}

/// A bar longer or shorter than its time signature.
#[test]
fn odd_bars_keep_the_staves_together() -> TestResult {
    let text = lilypond("slur-notes-effect-mask.gp5")?.text;
    assert!(variable(&text, "meter")?[0].contains("\\time 4/4 \\barLength #17/16"));
    assert!(text.contains("barLength = #(define-music-function"));
    let xml = |name: &str| -> TestResult<String> {
        let loaded = score_partwise_to_loaded_score(&read_musicxml(name)?);
        Ok(score_to_lilypond(&loaded.score, &[]).text)
    };
    let pickup = xml("MozartTrio.xml")?;
    assert!(variable(&pickup, "meter")?[0].contains("\\partial 4 "));
    assert_eq!(variable(&pickup, "trackBVoiceA")?[0], "r4");
    // A silent first bar isn't a pickup.
    let silent = xml("45a-SimpleRepeat.xml")?;
    assert!(!silent.contains("\\partial"));
    Ok(())
}

/// Braces, chords and quotes closed, and every variable used is made.
fn check(text: &str) -> Result<(), String> {
    let mut depth = 0_i32;
    let mut quoted = false;
    let mut escaped = false;
    for letter in text.chars() {
        match letter {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            '{' if !quoted => depth += 1,
            '}' if !quoted => depth -= 1,
            '\n' if quoted => return Err("a quote over two lines".to_string()),
            _ => {}
        }
        if depth < 0 {
            return Err("a brace too many".to_string());
        }
    }
    if depth != 0 || quoted {
        return Err("left open".to_string());
    }
    for used in text.split("\\track").skip(1) {
        let name = used
            .split(|letter: char| !letter.is_ascii_alphabetic())
            .next()
            .unwrap_or_default();
        if !text.contains(&format!("\ntrack{name} = ")) {
            return Err(format!("track{name} isn't there"));
        }
    }
    Ok(())
}

#[test]
fn every_test_file_is_written() -> TestResult {
    let mut written = 0;
    for entry in std::fs::read_dir("../test")? {
        let path = entry?.path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let extension = name.rsplit('.').next().unwrap_or_default();
        let loaded = match extension {
            "gp3" | "gp4" | "gp5" | "gpx" | "gp" | "mscz" => load(name).ok(),
            "xml" => read_musicxml(name)
                .ok()
                .map(|document| score_partwise_to_loaded_score(&document)),
            _ => continue,
        };
        // Files the readers refuse are their own tests' business.
        let Some(loaded) = loaded else { continue };
        let text = score_to_lilypond(&loaded.score, &[]).text;
        check(&text).map_err(|error| format!("{name}: {error}"))?;
        written += 1;
    }
    assert!(written > 300, "only {written} files written");
    Ok(())
}

#[test]
fn detected_chords_replace_the_files() -> TestResult<()> {
    let loaded = load("Demo v5.gp5")?;
    let written = score_to_lilypond(&loaded.score, &[0]).text;
    let options = LilyPondOptions {
        detect_chords: true,
        ..LilyPondOptions::default()
    };
    let detected = score_to_lilypond_with(&loaded.score, &[0], &options).text;
    assert!(detected.contains("F7sus4/C"));
    assert!(!written.contains("F7sus4/C"));
    Ok(())
}
