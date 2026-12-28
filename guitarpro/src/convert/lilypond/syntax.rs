//! How LilyPond spells pitches, keys, clefs, drums and texts.

use crate::model::optimized::metadata::KeySignature;
use crate::model::optimized::note::Pitch;
use crate::model::optimized::timeline::BarlineStyle;
use crate::model::optimized::track::Clef;

/// A pitch in LilyPond's own (Dutch) names, with its octave: `cis'`.
pub(super) fn pitch(pitch: Pitch) -> String {
    let octave = i32::from(pitch.octave) - 3;
    let marks = usize::try_from(octave.abs()).unwrap_or(0);
    let mark = if octave < 0 { "," } else { "'" };
    format!("{}{}", pitch_name(pitch), mark.repeat(marks))
}

fn pitch_name(pitch: Pitch) -> String {
    let letter = ["c", "d", "e", "f", "g", "a", "b"]
        .get(usize::try_from(pitch.step.index()).unwrap_or(0))
        .copied()
        .unwrap_or("c");
    let sign = if pitch.alter < 0 { "es" } else { "is" };
    // LilyPond has no more than two.
    let count = usize::from(pitch.alter.unsigned_abs().min(2));
    format!("{letter}{}", sign.repeat(count))
}

pub(super) fn key(key: &KeySignature) -> String {
    format!("\\key {} \\{}", pitch_name(key.root), key.mode.name())
}

pub(super) fn clef(clef: Clef) -> &'static str {
    match clef {
        Clef::Treble | Clef::Tab => "treble",
        Clef::Bass => "bass",
        Clef::Alto => "alto",
        Clef::Tenor => "tenor",
        Clef::Percussion => "percussion",
        Clef::Treble8vb => "treble_8",
        Clef::Treble8va => "treble^8",
        Clef::Bass8vb => "bass_8",
        Clef::Bass8va => "bass^8",
        Clef::Treble15ma => "treble^15",
        Clef::Treble15mb => "treble_15",
        Clef::Bass15ma => "bass^15",
        Clef::Bass15mb => "bass_15",
    }
}

/// `None` for the ordinary line.
pub(super) fn barline(style: BarlineStyle) -> Option<&'static str> {
    Some(match style {
        BarlineStyle::Regular => return None,
        BarlineStyle::Dotted => ";",
        BarlineStyle::Dashed => "!",
        BarlineStyle::Heavy => ".",
        BarlineStyle::LightLight => "||",
        BarlineStyle::LightHeavy => "|.",
        BarlineStyle::HeavyLight => ".|",
        BarlineStyle::HeavyHeavy => "..",
        BarlineStyle::Tick => "'",
        BarlineStyle::Short => ",",
        BarlineStyle::None => "",
    })
}

/// A text in quotes, on one line and without control characters (old files
/// hold some).
pub(super) fn quoted(text: &str) -> String {
    let printed: String = text
        .chars()
        .filter(|letter| letter.is_whitespace() || !letter.is_control())
        .collect();
    let line = printed.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("\"{}\"", line.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The first General MIDI drum, and LilyPond's names from it on.
const FIRST_DRUM: i32 = 35;
const DRUMS: [&str; 47] = [
    "bda", "bd", "ss", "sna", "hc", "sne", "tomfl", "hhc", "tomfh", "hhp", "toml", "hho", "tomml",
    "tommh", "cymca", "tomh", "cymra", "cymch", "rb", "tamb", "cyms", "cb", "cymcb", "vibs",
    "cymrb", "boh", "bol", "cghm", "cgho", "cglo", "timh", "timl", "agh", "agl", "cab", "mar",
    "whs", "whl", "guis", "guil", "cl", "wbh", "wbl", "cuim", "cuio", "trim", "trio",
];

/// A General MIDI drum's name; `None` outside its range.
pub(super) fn drum(midi: i32) -> Option<&'static str> {
    let index = usize::try_from(midi - FIRST_DRUM).ok()?;
    DRUMS.get(index).copied()
}

/// A name made of letters, as LilyPond's variables are: A, B… Z, AA…
pub(super) fn letters(index: usize) -> String {
    let last = u8::try_from(index % 26).unwrap_or(0);
    let mut name = match index / 26 {
        0 => String::new(),
        rest => letters(rest - 1),
    };
    name.push(char::from(b'A' + last));
    name
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::optimized::metadata::Mode;
    use crate::model::optimized::note::PitchStep;

    fn made(step: PitchStep, alter: i8, octave: u8) -> Pitch {
        Pitch {
            step,
            alter,
            octave,
        }
    }

    #[test]
    fn pitches_have_dutch_names() {
        assert_eq!(pitch(made(PitchStep::C, 0, 4)), "c'");
        assert_eq!(pitch(made(PitchStep::F, 1, 3)), "fis");
        assert_eq!(pitch(made(PitchStep::E, -1, 1)), "ees,,");
        assert_eq!(pitch(made(PitchStep::B, -2, 6)), "beses'''");
    }

    #[test]
    fn keys_and_drums() {
        let minor = KeySignature {
            root: made(PitchStep::F, 1, 4),
            mode: Mode::Minor,
        };
        assert_eq!(key(&minor), "\\key fis \\minor");
        assert_eq!(drum(36), Some("bd"));
        assert_eq!(drum(42), Some("hhc"));
        assert_eq!(drum(81), Some("trio"));
        assert_eq!(drum(34), None);
        assert_eq!(drum(82), None);
    }

    #[test]
    fn texts_and_names() {
        assert_eq!(quoted("a \"b\"\n\\c\u{4}"), r#""a \"b\" \\c""#);
        assert_eq!(letters(0), "A");
        assert_eq!(letters(25), "Z");
        assert_eq!(letters(26), "AA");
        assert_eq!(letters(53), "BB");
    }
}
