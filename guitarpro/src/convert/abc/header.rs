//! Values of the information fields: key, meter, default length and tempo.

use crate::model::optimized::{
    metadata::{KeySignature, Mode, TimeSignature},
    note::PitchStep,
    track::Clef,
};

/// What a `K:` field says.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Key {
    /// `None` when the field only changes the clef or the octave.
    pub(super) signature: Option<KeySignature>,
    /// Each step's alteration (from C) under the key.
    pub(super) alters: [i8; 7],
    pub(super) clef: Option<Clef>,
    /// `octave=`: added to the octave of every note.
    pub(super) octave: i32,
    /// What wasn't understood.
    pub(super) unknown: Vec<String>,
}

/// Each step's alteration under a signature of `fifths`.
fn signature_alters(fifths: i8) -> [i8; 7] {
    let mut alters = [0; 7];
    for step in PitchStep::ALL {
        // Sharps come in the order F C G D A E B (the line of fifths from
        // F), flats in the reverse one.
        let position = step.fifths() + 1;
        let fifths = i32::from(fifths);
        alters[step.index() as usize] = if position < fifths {
            1
        } else if position >= 7 + fifths {
            -1
        } else {
            0
        };
    }
    alters
}

/// A tonic and its mode's line-of-fifths position: `F#m`, `Bb`, `Ador`.
fn tonic(word: &str) -> Option<(i32, &str)> {
    let mut chars = word.chars();
    let step = match chars.next()? {
        'C' => PitchStep::C,
        'D' => PitchStep::D,
        'E' => PitchStep::E,
        'F' => PitchStep::F,
        'G' => PitchStep::G,
        'A' => PitchStep::A,
        'B' => PitchStep::B,
        _ => return None,
    };
    let rest = chars.as_str();
    Some(match rest.chars().next() {
        Some('#') => (step.fifths() + 7, &rest[1..]),
        Some('b') => (step.fifths() - 7, &rest[1..]),
        _ => (step.fifths(), rest),
    })
}

fn mode(word: &str) -> Option<Mode> {
    let word = word.to_ascii_lowercase();
    if word == "m" {
        return Some(Mode::Minor);
    }
    // Only the first three letters count.
    Some(match word.get(..3)? {
        "maj" | "ion" => Mode::Major,
        "min" | "aeo" => Mode::Minor,
        "dor" => Mode::Dorian,
        "phr" => Mode::Phrygian,
        "lyd" => Mode::Lydian,
        "mix" => Mode::Mixolydian,
        "loc" => Mode::Locrian,
        _ => return None,
    })
}

/// The key of a tonic at `position` on the line of fifths.
fn signature(position: i32, mode: Mode) -> KeySignature {
    // The major key of the same tonic, moved to the mode's signature.
    let offset = i32::from(KeySignature::from_fifths(0, mode).root.fifths() as i8);
    let fifths = (position - offset).clamp(-14, 14) as i8;
    KeySignature::from_fifths(fifths, mode)
}

fn clef(word: &str) -> Option<Clef> {
    Some(match word {
        "treble" => Clef::Treble,
        "treble-8" => Clef::Treble8vb,
        "treble+8" => Clef::Treble8va,
        "bass" => Clef::Bass,
        "bass-8" => Clef::Bass8vb,
        "bass+8" => Clef::Bass8va,
        "alto" => Clef::Alto,
        "tenor" => Clef::Tenor,
        "perc" => Clef::Percussion,
        _ => return None,
    })
}

/// An explicit accidental: `^f`, `=c`, `_b`.
fn explicit(word: &str) -> Option<(usize, i8)> {
    let (alter, letter) = match word.as_bytes() {
        [b'^', b'^', letter] => (2, letter),
        [b'_', b'_', letter] => (-2, letter),
        [b'^', letter] => (1, letter),
        [b'_', letter] => (-1, letter),
        [b'=', letter] => (0, letter),
        _ => return None,
    };
    let index = b"cdefgab"
        .iter()
        .position(|&step| step == letter.to_ascii_lowercase())?;
    Some((index, alter))
}

pub(super) fn key(value: &str) -> Key {
    let mut found = Key {
        signature: None,
        alters: [0; 7],
        clef: None,
        octave: 0,
        unknown: Vec::new(),
    };
    let mut words = value.split_whitespace().peekable();
    let mut base: Option<(i32, Mode)> = None;
    if let Some(&first) = words.peek() {
        if first == "HP" || first == "Hp" {
            // Highland pipes: F and C sharp, G natural.
            base = Some((3, Mode::Mixolydian));
            words.next();
        } else if first == "none" {
            base = Some((0, Mode::Major));
            words.next();
        } else if let Some((position, rest)) = tonic(first) {
            words.next();
            let named = if rest.is_empty() {
                // `K:A mix`, `K:D exp`
                let named = words.peek().and_then(|word| mode(word));
                if named.is_some() {
                    words.next();
                }
                Some(named.unwrap_or(Mode::Major))
            } else {
                mode(rest)
            };
            if named.is_none() {
                found.unknown.push(first.to_string());
            }
            base = Some((position, named.unwrap_or(Mode::Major)));
        }
    }
    if let Some((position, mode)) = base {
        let signature = signature(position, mode);
        found.alters = signature_alters(signature.fifths());
        found.signature = Some(signature);
    }
    for word in words {
        let named = word.strip_prefix("clef=").unwrap_or(word);
        if let Some(named) = clef(named) {
            found.clef = Some(named);
        } else if let Some(octave) = word.strip_prefix("octave=")
            && let Ok(octave) = octave.parse::<i8>()
        {
            found.octave = i32::from(octave.clamp(-4, 4));
        } else if word == "exp" {
            // Only the accidentals listed: the model has no such signature.
            found.alters = [0; 7];
            found.signature = Some(KeySignature::from_fifths(0, Mode::Major));
            found.unknown.push(word.to_string());
        } else if let Some((index, alter)) = explicit(word) {
            found.alters[index] = alter;
        } else {
            found.unknown.push(word.to_string());
        }
    }
    found
}

/// `M:`: `6/8`, `C`, `C|`, `2+3/8`; `Some(None)` for `none`.
pub(super) fn meter(value: &str) -> Option<Option<TimeSignature>> {
    let time = |numerator, denominator| TimeSignature {
        numerator,
        denominator,
    };
    match value.trim() {
        "C" => return Some(Some(time(4, 4))),
        "C|" => return Some(Some(time(2, 2))),
        "none" | "" => return Some(None),
        _ => {}
    }
    let (top, bottom) = value.split_once('/')?;
    let numerator = top
        .trim_matches(|c: char| c == '(' || c == ')' || c.is_whitespace())
        .split('+')
        .try_fold(0u8, |sum, part| sum.checked_add(part.trim().parse().ok()?))?;
    let denominator: u8 = bottom.trim().parse().ok()?;
    (numerator > 0 && denominator.is_power_of_two()).then(|| Some(time(numerator, denominator)))
}

/// A fraction `num/den` of a whole note.
fn fraction(value: &str) -> Option<(u32, u32)> {
    let (num, den) = value.trim().split_once('/').unwrap_or((value.trim(), "1"));
    let num: u32 = num.trim().parse().ok()?;
    let den: u32 = den.trim().parse().ok()?;
    (num > 0 && den > 0 && num <= 64 && den <= 128).then_some((num, den))
}

/// `L:`, as ticks at `whole` ticks a whole note.
pub(super) fn unit_length(value: &str, whole: u32) -> Option<u32> {
    let (num, den) = fraction(value)?;
    Some(num * whole / den).filter(|&ticks| ticks > 0)
}

/// The default note length without an `L:`: a sixteenth for meters under
/// 0.75, an eighth otherwise.
pub(super) fn default_unit(time: Option<TimeSignature>, whole: u32) -> u32 {
    let short =
        time.is_some_and(|time| u32::from(time.numerator) * 4 < u32::from(time.denominator) * 3);
    if short { whole / 16 } else { whole / 8 }
}

/// `Q:` as quarter notes a minute: `1/4=120`, `120` (counting default
/// lengths, `unit` ticks of a `whole` each), `"Allegro" 3/8=80`. `Some(None)`
/// for a tempo only named.
pub(super) fn tempo(value: &str, unit: u32, whole: u32) -> Option<Option<f32>> {
    // Drop the quoted names.
    let bare: String = value.split('"').step_by(2).collect();
    let bare = bare.trim();
    if bare.is_empty() {
        return Some(None);
    }
    let (beat, count) = match bare.split_once('=') {
        Some((beats, count)) => {
            let mut beat = 0.0;
            for part in beats.split_whitespace() {
                let (num, den) = fraction(part)?;
                beat += num as f32 / den as f32;
            }
            (beat, count)
        }
        None => (unit as f32 / whole as f32, bare),
    };
    let count: f32 = count.trim().parse().ok()?;
    let bpm = count * beat * 4.0;
    (bpm.is_finite() && bpm > 0.0 && bpm <= 1000.0).then_some(Some(bpm))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(value: &str) -> (i8, Mode, PitchStep, i8) {
        let found = key(value);
        assert_eq!(found.unknown, [""; 0], "{value}");
        let signature = found.signature.expect(value);
        (
            signature.fifths(),
            signature.mode,
            signature.root.step,
            signature.root.alter,
        )
    }

    #[test]
    fn keys_and_modes() {
        assert_eq!(read("D"), (2, Mode::Major, PitchStep::D, 0));
        assert_eq!(read("Am"), (0, Mode::Minor, PitchStep::A, 0));
        assert_eq!(read("Bb"), (-2, Mode::Major, PitchStep::B, -1));
        assert_eq!(read("F#min"), (3, Mode::Minor, PitchStep::F, 1));
        assert_eq!(read("Ador"), (1, Mode::Dorian, PitchStep::A, 0));
        assert_eq!(read("A Mixolydian"), (2, Mode::Mixolydian, PitchStep::A, 0));
        assert_eq!(read("Ephr"), (0, Mode::Phrygian, PitchStep::E, 0));
        assert_eq!(read("F lyd"), (0, Mode::Lydian, PitchStep::F, 0));
        assert_eq!(read("Bloc"), (0, Mode::Locrian, PitchStep::B, 0));
        assert_eq!(read("Hp"), (2, Mode::Mixolydian, PitchStep::A, 0));
        assert_eq!(read("none").0, 0);
    }

    #[test]
    fn key_alterations_clef_and_octave() {
        assert_eq!(key("D").alters, [1, 0, 0, 1, 0, 0, 0]);
        assert_eq!(key("Eb").alters, [0, 0, -1, 0, 0, -1, -1]);
        assert_eq!(key("C#").alters, [1; 7]);
        assert_eq!(key("Cb").alters, [-1; 7]);
        assert_eq!(key("D =c ^g").alters, [0, 0, 0, 1, 1, 0, 0]);
        assert_eq!(key("D exp ^f").alters, [0, 0, 0, 1, 0, 0, 0]);
        assert_eq!(key("G clef=treble-8").clef, Some(Clef::Treble8vb));
        assert_eq!(key("bass octave=-1").clef, Some(Clef::Bass));
        assert_eq!(key("bass octave=-1").octave, -1);
        assert_eq!(key("bass").signature, None);
        assert_eq!(key("Gxyz").unknown, ["Gxyz"]);
    }

    #[test]
    fn meters_lengths_and_tempos() {
        let time = |value| meter(value).flatten().map(|t| (t.numerator, t.denominator));
        assert_eq!(time("6/8"), Some((6, 8)));
        assert_eq!(time("C"), Some((4, 4)));
        assert_eq!(time("C|"), Some((2, 2)));
        assert_eq!(time("(2+3+2)/8"), Some((7, 8)));
        assert_eq!(meter("none"), Some(None));
        for bad in ["4/0", "0/4", "4/3", "x", "300/4"] {
            assert_eq!(meter(bad), None, "{bad}");
        }
        assert_eq!(unit_length("1/8", 3840), Some(480));
        assert_eq!(unit_length("1", 3840), Some(3840));
        assert_eq!(unit_length("0/0", 3840), None);
        assert_eq!(default_unit(meter("2/4").flatten(), 3840), 240);
        assert_eq!(default_unit(meter("3/4").flatten(), 3840), 480);
        assert_eq!(default_unit(None, 3840), 480);
        assert_eq!(tempo("1/4=120", 480, 3840), Some(Some(120.0)));
        assert_eq!(tempo("\"Lively\" 3/8=80", 480, 3840), Some(Some(120.0)));
        assert_eq!(tempo("200", 480, 3840), Some(Some(100.0)));
        assert_eq!(tempo("\"Slow\"", 480, 3840), Some(None));
        assert_eq!(tempo("1/4=fast", 480, 3840), None);
    }
}
