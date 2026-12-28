//! ABC writer: what it writes reads back as the same melody.

use guitarpro::convert::abc::{AbcOptions, abc_to_loaded_score, loaded_score_to_abc};
use guitarpro::io::any::read_score_bytes;
use guitarpro::model::optimized::{
    LoadedScore,
    global::{InstrumentKind, MeasureIndex},
    timeline::{JumpKind, ending_spans},
};

const FIXTURES: [&str; 5] = ["reel", "jig", "waltz", "mode", "voltas"];

fn fixture(name: &str) -> String {
    let path = format!(
        "{}/tests/fixtures/abc/{name}.abc",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(path).expect("fixture")
}

fn read(text: &str) -> LoadedScore {
    let mut tunes = abc_to_loaded_score(text).expect("tune");
    let tune = tunes.remove(0);
    assert_eq!(tune.warnings, [], "{text}");
    tune.score
}

/// A bar's notes: the sounding keys and the ticks of each beat.
type Bar = Vec<(Vec<i32>, u32)>;

/// Every pitched track's first voice, bar by bar, rests run together and
/// a bar of rest empty.
fn melody(score: &LoadedScore) -> Vec<Vec<Bar>> {
    let score = &score.score;
    score
        .tracks
        .iter()
        .filter_map(|track| {
            let instrument = &score.instruments[usize::from(track.instrument.0)];
            let capo = match &instrument.kind {
                InstrumentKind::Percussion => return None,
                InstrumentKind::Stringed { capo, .. } => i32::from(*capo),
                _ => 0,
            };
            let bars = score
                .timeline
                .iter()
                .enumerate()
                .map(|(position, measure)| {
                    let mut voices: Vec<_> = track
                        .measures
                        .get(&MeasureIndex(position as u16))
                        .map(|data| data.voices.values().collect())
                        .unwrap_or_default();
                    voices.sort_by_key(|voice| voice.voice_id);
                    let voice = voices
                        .iter()
                        .find(|voice| voice.beats.iter().any(|beat| !beat.notes.is_empty()));
                    let mut bar = Bar::new();
                    for beat in voice.into_iter().flat_map(|voice| &voice.beats) {
                        if beat.gp_empty || beat.is_grace_beat() {
                            continue;
                        }
                        let mut keys: Vec<i32> = beat
                            .notes
                            .iter()
                            .filter_map(|note| Some(note.pitch?.midi() + capo))
                            .collect();
                        keys.sort_unstable();
                        let ticks = beat.duration.ticks(measure.quarter());
                        match bar.last_mut() {
                            Some((last, total)) if last.is_empty() && keys.is_empty() => {
                                *total += ticks;
                            }
                            _ => bar.push((keys, ticks)),
                        }
                    }
                    if bar.iter().all(|(keys, _)| keys.is_empty()) {
                        bar.clear();
                    }
                    bar
                });
            Some(bars.collect())
        })
        .collect()
}

type Navigation = (Vec<(usize, JumpKind)>, Vec<(usize, usize, Vec<u8>)>);

fn navigation(score: &LoadedScore) -> Navigation {
    let timeline = &score.score.timeline;
    let jumps = timeline
        .iter()
        .enumerate()
        .flat_map(|(position, measure)| {
            let mut kinds: Vec<JumpKind> = measure.navigation.iter().map(|e| e.kind).collect();
            kinds.sort_by_key(|kind| format!("{kind:?}"));
            kinds.into_iter().map(move |kind| (position, kind))
        })
        .collect();
    let endings = ending_spans(timeline)
        .iter()
        .map(|span| (span.first, span.last, span.numbers.to_vec()))
        .collect();
    (jumps, endings)
}

fn words(score: &LoadedScore) -> Vec<(usize, String, bool, bool)> {
    let score = &score.score;
    let mut found = Vec::new();
    for track in &score.tracks {
        for measure in track.measures.values() {
            for beat in measure.voices.values().flat_map(|voice| &voice.beats) {
                for anchor in &beat.lyrics {
                    let line = usize::from(anchor.lyric_line_id.0);
                    let syllable =
                        &score.lyric_lines[line].syllables[usize::from(anchor.syllable_index)];
                    found.push((
                        line,
                        syllable.text.clone(),
                        syllable.hyphen,
                        syllable.extend,
                    ));
                }
            }
        }
    }
    found
}

fn assert_same(source: &LoadedScore, back: &LoadedScore, what: &str) {
    let (source_bars, back_bars) = (melody(source), melody(back));
    assert_eq!(source_bars.len(), back_bars.len(), "{what}: tracks");
    for (track, (before, after)) in source_bars.iter().zip(&back_bars).enumerate() {
        assert_eq!(before.len(), after.len(), "{what}: bars");
        for (bar, (before, after)) in before.iter().zip(after).enumerate() {
            assert_eq!(before, after, "{what}: track {track} bar {}", bar + 1);
        }
    }
    assert_eq!(navigation(source), navigation(back), "{what}: navigation");
}

#[test]
fn fixtures_read_back_the_same() {
    for name in FIXTURES {
        let source = read(&fixture(name));
        let (text, losses) = loaded_score_to_abc(&source, &AbcOptions::default());
        assert_eq!(losses.total(), 0, "{name}: {losses:?}");
        let back = read(&text);
        assert_same(&source, &back, name);
        let (before, after) = (&source.score, &back.score);
        assert_eq!(before.metadata.title, after.metadata.title);
        assert_eq!(before.metadata.composer, after.metadata.composer);
        assert_eq!(before.metadata.master_tempo, after.metadata.master_tempo);
        assert_eq!(before.metadata.key_signature, after.metadata.key_signature);
        let chords = |score: &LoadedScore| -> Vec<String> {
            score
                .score
                .metadata
                .chords
                .iter()
                .map(|c| c.name())
                .collect()
        };
        assert_eq!(chords(&source), chords(&back), "{name}: chords");
        assert_eq!(words(&source), words(&back), "{name}: lyrics");
        // Writing again changes nothing.
        let (again, _) = loaded_score_to_abc(&back, &AbcOptions::default());
        assert_eq!(text, again, "{name}");
    }
}

/// Reads a tune, writes it, reads it back.
fn roundtrip(tune: &str) -> String {
    let source = read(tune);
    let (text, _) = loaded_score_to_abc(&source, &AbcOptions::default());
    let back = read(&text);
    assert_same(&source, &back, &text);
    assert_eq!(words(&source), words(&back), "{text}");
    text
}

#[test]
fn notation_survives() {
    for tune in [
        // Accidentals through a bar and over a barline by a tie.
        "X:1\nM:none\nK:G\n^c c =c F =F F|^g2-|g g2|]\n",
        // Tuplets, chords, ties in chords, broken rhythm, double dots.
        "X:1\nM:none\nK:Dm\n(3abc (3A2B2c2 (5:4:5CDEFG|[C-E-G]2 [CEG] z a>>b|]\n",
        // Repeats, voltas of one and two bars, jumps.
        "X:1\nK:C\n|:C4|D4|1 E4|F4:|2 G4|A4||B4|!segno!c4!D.S.!||\n|:d4::e4:::|\n",
        // Voltas with a single bar, then a section.
        "X:1\nK:C\n|:C4|[1 D4:|[2 E4||F4|G4|]\n",
        // Changes of meter, key and tempo.
        "X:1\nM:4/4\nL:1/4\nK:C\nCDEF|[M:3/4][K:Eb][Q:1/4=80]BEA|[K:A mix]cGc|]\n",
        // Two voices, one with a program, a bass clef.
        "X:1\nV:1 name=\"Fiddle\"\n%%MIDI program 40\nV:2 clef=bass\nK:D\nV:1\nd4|e4|\nV:2\nD,4|A,,4|\n",
        // Two verses, held syllables, skips.
        "X:1\nM:none\nK:C\nCDEF|GABc|\nw: one_ two|thr-ee four~five six\\-ish\nw: * * la la\ncdef|\nw: la\n",
        // Grace notes and decorations.
        "X:1\nM:none\nK:C\n{/g}a {cd}e .f ~g !trill!a !fermata!z (bc') !mf!d !f!e|]\n",
        // A pickup and short bars at a repeat.
        "X:1\nM:4/4\nL:1/4\nK:C\nG|cccc|ccc:|\n",
    ] {
        roundtrip(tune);
    }
}

#[test]
fn written_text() {
    let text = roundtrip("X:3\nT:Tune\nT:Other\nC:Me\nM:6/8\nQ:3/8=100\nK:Edor\nB|EBB B2A:|\n");
    assert_eq!(
        text,
        "X:3\nT:Tune\nT:Other\nC:Me\nM:6/8\nL:1/8\nQ:1/4=150\nK:Edor\nB | EBB B2A :|\n"
    );
}

fn test_file(name: &str) -> LoadedScore {
    let path = format!("{}/../test/{name}", env!("CARGO_MANIFEST_DIR"));
    let data = std::fs::read(path).expect(name);
    read_score_bytes(&data).expect(name).0
}

#[test]
fn guitar_pro_melodies_read_back() {
    for name in [
        "Demo v5.gp5",
        "keysig.gp5",
        "Duration.gp3",
        "beams-stems-ledger-lines.gp5",
        "rest-centered.gp5",
        "001_Funky_Guy.gp5",
    ] {
        let source = test_file(name);
        let (text, _) = loaded_score_to_abc(&source, &AbcOptions::default());
        let mut tunes = abc_to_loaded_score(&text).expect(name);
        let back = tunes.remove(0).score;
        assert_eq!(melody(&source), melody(&back), "{name}:\n{text}");
    }
}

#[test]
fn what_is_left_out_is_reported() {
    let source = test_file("Demo v5.gp5");
    let (text, losses) = loaded_score_to_abc(&source, &AbcOptions::default());
    let names: Vec<&str> = losses.iter().map(|(name, _)| name).collect();
    for expected in ["tab", "percussion track", "bend", "slide"] {
        assert!(names.contains(&expected), "{expected}: {names:?}");
    }
    assert!(text.contains("\nV:2"));
    // One track only.
    let (one, _) = loaded_score_to_abc(
        &source,
        &AbcOptions {
            track: Some(0),
            ..AbcOptions::default()
        },
    );
    assert!(!one.contains("\nV:"));
    assert_eq!(melody(&read_lenient(&one)).len(), 1);
}

fn read_lenient(text: &str) -> LoadedScore {
    abc_to_loaded_score(text).expect("tune").remove(0).score
}

/// Every test file writes a tune this reader reads.
#[test]
fn every_test_file_writes() {
    let folder = format!("{}/../test", env!("CARGO_MANIFEST_DIR"));
    let mut differing = Vec::new();
    let mut checked = 0;
    for entry in std::fs::read_dir(folder).expect("test files") {
        let path = entry.expect("entry").path();
        let Ok(data) = std::fs::read(&path) else {
            continue;
        };
        let Ok((source, _)) = read_score_bytes(&data) else {
            continue;
        };
        let (text, _) = loaded_score_to_abc(&source, &AbcOptions::default());
        let back = read_lenient(&text);
        checked += 1;
        // Drums alone write a tune without notes.
        if !melody(&source).is_empty() && melody(&source) != melody(&back) {
            differing.push(path.file_name().map(|name| name.to_owned()));
        }
    }
    assert!(checked > 100, "{checked}");
    assert!(
        differing.is_empty(),
        "{}/{checked}: {differing:?}",
        differing.len()
    );
}

fn excerpt(score: &LoadedScore, first: usize, last: usize) -> String {
    let options = AbcOptions {
        bars: Some((first, last)),
        ..AbcOptions::default()
    };
    loaded_score_to_abc(score, &options).0
}

#[test]
fn an_excerpt_starts_with_what_is_in_force() {
    let source = read(
        "X:1\nM:4/4\nL:1/4\nQ:1/4=100\nK:C\nCDEF|[M:3/4][K:D clef=bass][Q:1/4=80]FGA|FFF|d3|]\n",
    );
    assert_eq!(
        excerpt(&source, 2, 2),
        "X:1\nT:Untitled\nM:3/4\nL:1/8\nQ:1/4=80\nK:D clef=bass\nF2 F2 F2 |]\n"
    );
    // Past the end: only what the score has.
    assert!(excerpt(&source, 3, 99).ends_with("d6 |]\n"));
    let none = excerpt(&source, 9, 12);
    assert!(none.ends_with("K:D clef=bass\n"), "{none}");
}

/// The bars of an excerpt read back as those bars.
#[test]
fn excerpts_of_guitar_pro_files_read_back() {
    for name in ["Demo v5.gp5", "keysig.gp5", "001_Funky_Guy.gp5"] {
        let source = test_file(name);
        let whole = melody(&source);
        let bars = source.score.timeline.len();
        let (first, last) = (2.min(bars - 1), 5.min(bars - 1));
        let back = melody(&read_lenient(&excerpt(&source, first, last)));
        for (track, (all, part)) in whole.iter().zip(&back).enumerate() {
            assert_eq!(&all[first..=last], &part[..], "{name}: track {track}");
        }
    }
}
