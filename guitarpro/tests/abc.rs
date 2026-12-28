//! ABC reader on the fixtures in `tests/fixtures/abc/`, and on malformed input.

use guitarpro::convert::abc::{AbcError, AbcTune, abc_to_loaded_score};
use guitarpro::model::optimized::{
    metadata::Mode,
    note::{Ornament, PitchStep},
    timeline::{JumpKind, MeasureDef, ending_spans},
};

fn read(name: &str) -> AbcTune {
    let path = format!(
        "{}/tests/fixtures/abc/{name}.abc",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(path).expect("fixture");
    abc_to_loaded_score(&text).expect("tune").remove(0)
}

fn note_count(tune: &AbcTune) -> usize {
    tune.score.score.tracks[0]
        .measures
        .values()
        .flat_map(|measure| measure.voices.values())
        .flat_map(|voice| &voice.beats)
        .map(|beat| beat.notes.len())
        .sum()
}

fn lengths(timeline: &[MeasureDef]) -> Vec<u32> {
    timeline
        .iter()
        .map(|measure| measure.duration_ticks)
        .collect()
}

fn repeats(timeline: &[MeasureDef], kind: JumpKind) -> Vec<usize> {
    (0..timeline.len())
        .filter(|&index| timeline[index].has_navigation(kind))
        .collect()
}

#[test]
fn fixtures_have_their_bars_and_notes_without_warnings() {
    for (name, bars, notes) in [
        ("reel", 18, 115),
        ("jig", 16, 79),
        ("waltz", 9, 17),
        ("mode", 4, 19),
        ("voltas", 4, 25),
    ] {
        let tune = read(name);
        assert_eq!(tune.warnings, [], "{name}");
        assert_eq!(tune.score.score.timeline.len(), bars, "{name} bars");
        assert_eq!(tune.score.score.tracks[0].measures.len(), bars, "{name}");
        assert_eq!(note_count(&tune), notes, "{name} notes");
    }
}

#[test]
fn reel_headers_pickups_and_repeats() {
    let score = read("reel").score.score;
    assert_eq!(score.metadata.title, "Cooley's");
    assert_eq!(score.metadata.credits[0].text, "Cooley's Reel");
    assert_eq!(score.metadata.master_tempo, 180.0);
    assert_eq!(score.metadata.key_signature.mode, Mode::Dorian);
    assert_eq!(score.metadata.key_signature.root.step, PitchStep::E);
    assert_eq!(score.metadata.key_signature.fifths(), 2);
    let ticks = lengths(&score.timeline);
    assert_eq!(ticks[..2], [960, 3840]);
    assert_eq!(ticks[8..10], [2880, 960]);
    assert_eq!(repeats(&score.timeline, JumpKind::RepeatOpen), [0, 9]);
    assert_eq!(repeats(&score.timeline, JumpKind::RepeatClose), [8, 17]);
}

#[test]
fn jig_rolls_are_turns() {
    let score = read("jig").score.score;
    let first = &score.tracks[0]
        .measures
        .values()
        .next()
        .expect("bar")
        .voices[&0];
    assert_eq!(first.beats[0].notes[0].ornaments, [Ornament::Turn]);
    assert!(lengths(&score.timeline).iter().all(|&ticks| ticks == 2880));
}

#[test]
fn waltz_pickup_chords_and_lyrics() {
    let score = read("waltz").score.score;
    assert_eq!(score.metadata.composer.as_deref(), Some("Trad."));
    assert_eq!(lengths(&score.timeline)[..2], [960, 2880]);
    assert_eq!(lengths(&score.timeline)[8], 1920);
    let chords: Vec<String> = score.metadata.chords.iter().map(|c| c.name()).collect();
    assert_eq!(chords, ["G", "C", "G", "D"]);
    let words: Vec<&str> = score.lyric_lines[0]
        .syllables
        .iter()
        .map(|syllable| syllable.text.as_str())
        .collect();
    assert_eq!(
        words.join(" "),
        "A maz ing grace, how sweet the sound, that saved a wretch like me."
    );
    let anchored: usize = score.tracks[0]
        .measures
        .values()
        .flat_map(|measure| &measure.voices[&0].beats)
        .map(|beat| beat.lyrics.len())
        .sum();
    assert_eq!(anchored, words.len());
}

#[test]
fn mode_key() {
    let key = read("mode").score.score.metadata.key_signature;
    assert_eq!((key.mode, key.fifths()), (Mode::Mixolydian, 2));
}

#[test]
fn voltas_become_endings() {
    let score = read("voltas").score.score;
    let spans: Vec<(usize, usize, Vec<u8>, bool)> = ending_spans(&score.timeline)
        .iter()
        .map(|span| (span.first, span.last, span.numbers.to_vec(), span.closed))
        .collect();
    assert_eq!(spans, [(2, 2, vec![1], true), (3, 3, vec![2], false)]);
    assert_eq!(repeats(&score.timeline, JumpKind::RepeatClose), [2]);
}

#[test]
fn malformed_input_warns_or_errors_without_panicking() {
    assert!(matches!(abc_to_loaded_score(""), Err(AbcError::NoTune)));
    assert!(matches!(
        abc_to_loaded_score("X:1\nT:Cut off\n"),
        Err(AbcError::MissingKey { line: 2 })
    ));
    for body in [
        "K:G\nabc [CE",
        "K:G\nabc {de",
        "K:G\nabc \"Am",
        "K:G\nabc !trill",
        "K:G\n[K:",
        "K:G\n(0abc|",
        "K:G\n(3|",
        "K:G\nc999999999999|",
        "K:G\nc/0|",
        "K:G\nc////////////////////////////////////////|",
        "K:G\n>a|a>",
        "K:G\na> > > > > > > > > > > > > > > > > > > > > > > > > > > > > > > > b|",
        "K:G\na< < < < < < < < < < < < < < < < < < < < b|",
        "K:G\n)a-|",
        "K:G\nZ999999999|",
        "K:Gmjaor\nabc|",
        "K:Q\nabc|",
        "M:4/0\nK:C\nabc|",
        "L:0/0\nK:C\nabc|",
        "Y~:?\nK:C\n#é$ abc|",
    ] {
        let tunes = abc_to_loaded_score(&format!("X:1\n{body}")).expect(body);
        assert!(!tunes[0].warnings.is_empty(), "no warning for {body:?}");
    }
    // Every truncation of a fixture reads or fails cleanly.
    let text = include_str!("fixtures/abc/waltz.abc");
    for (end, _) in text.char_indices() {
        let _ = abc_to_loaded_score(&text[..end]);
    }
}

#[test]
fn tunes_are_told_apart_and_read_alone() {
    let book = "%%file header\n\nX:4\nT:First\nT:Other name\nK:D\nD2|\n\nX:9\nK:G\nG2|\n";
    let heads = guitarpro::convert::abc::abc_tunes(book.as_bytes());
    let told: Vec<(&str, &str)> = heads
        .iter()
        .map(|head| (head.number.as_str(), head.title.as_str()))
        .collect();
    assert_eq!(told, [("4", "First"), ("9", "")]);
    assert_eq!(heads[1].text, "X:9\nK:G\nG2|\n");
    assert!(guitarpro::convert::abc::abc_tunes(b"not abc").is_empty());
}
