//! `V:` fields and the `%%MIDI program` directive.

use super::header;
use crate::model::optimized::track::Clef;

/// Voices a tune may have: far past any real one.
pub(super) const MAX_VOICES: usize = 32;

/// What is said about a voice.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Voice {
    pub(super) id: String,
    pub(super) name: Option<String>,
    pub(super) clef: Option<Clef>,
    pub(super) octave: Option<i32>,
    pub(super) program: Option<u8>,
}

impl Voice {
    pub(super) fn named(id: &str) -> Self {
        Voice {
            id: id.to_string(),
            ..Voice::default()
        }
    }

    /// Adds what a later `V:` of the same voice says.
    pub(super) fn update(&mut self, later: Voice) {
        self.name = later.name.or_else(|| self.name.take());
        self.clef = later.clef.or(self.clef);
        self.octave = later.octave.or(self.octave);
        self.program = later.program.or(self.program);
    }
}

/// The words of a value, a quoted one kept whole and without its quotes.
fn words(value: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    for next in value.chars() {
        match next {
            '"' => quoted = !quoted,
            next if next.is_whitespace() && !quoted => {
                if !word.is_empty() {
                    found.push(std::mem::take(&mut word));
                }
            }
            next => word.push(next),
        }
    }
    if !word.is_empty() {
        found.push(word);
    }
    found
}

/// `V:`'s value: an id, then properties (`clef=bass name="Bass"`). Those
/// about engraving only are left out.
pub(super) fn voice(value: &str) -> Voice {
    let mut words = words(value).into_iter();
    let mut found = Voice::named(&words.next().unwrap_or_default());
    for word in words {
        match word.split_once('=') {
            Some(("name" | "nm", name)) => found.name = Some(name.to_string()),
            Some(("octave", octave)) => {
                found.octave = octave.parse::<i8>().ok().map(|o| i32::from(o.clamp(-4, 4)));
            }
            _ => found.clef = header::key(&word).clef.or(found.clef),
        }
    }
    found
}

/// The program of `MIDI program [channel] n`, after its `%%` or `I:`.
pub(super) fn midi_program(directive: &str) -> Option<u8> {
    let mut words = directive
        .split('%')
        .next()?
        .split([' ', '\t', '='])
        .filter(|word| !word.is_empty());
    if words.next() != Some("MIDI") || words.next() != Some("program") {
        return None;
    }
    let numbers: Vec<u8> = words.map_while(|word| word.parse().ok()).collect();
    numbers.last().copied().filter(|&program| program < 128)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_properties() {
        let found = voice("B clef=bass name=\"Bass line\" octave=-1 stem=down");
        assert_eq!(found.id, "B");
        assert_eq!(found.name.as_deref(), Some("Bass line"));
        assert_eq!(found.clef, Some(Clef::Bass));
        assert_eq!(found.octave, Some(-1));
        assert_eq!(voice("2 treble-8").clef, Some(Clef::Treble8vb));
        assert_eq!(voice("T1 nm=\"A\" merge").name.as_deref(), Some("A"));
    }

    #[test]
    fn midi_programs() {
        assert_eq!(midi_program("MIDI program 73"), Some(73));
        assert_eq!(midi_program("MIDI program 2 42 % cello"), Some(42));
        assert_eq!(midi_program("MIDI=program 5"), Some(5));
        assert_eq!(midi_program("MIDI program 200"), None);
        assert_eq!(midi_program("MIDI channel 10"), None);
        assert_eq!(midi_program("score (1 2)"), None);
    }
}
