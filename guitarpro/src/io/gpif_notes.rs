//! GP6 notes without a string and a fret: a keyboard's, written as a tone
//! and an octave, and a drum's, as an element of the kit and a variation.

use std::collections::HashMap;

use super::gpif::Note as GpifNote;
use crate::model::legacy::beat::Beat;
use crate::model::legacy::enums::{BeatStatus, NoteType};
use crate::model::legacy::note::Note;
use crate::model::legacy::track::Track;

/// `Note::string` of a note whose `value` is a MIDI pitch still to be put
/// on a string, by [`place_pitches`].
const UNPLACED: i8 = -1;

/// The string GP7 writes drum notes on.
const DRUM_STRING: i8 = 6;

/// Standard guitar tuning, lowest string first as in GPIF: what GP7 gives
/// a keyboard track.
const STANDARD_TUNING: [i8; 6] = [40, 45, 50, 55, 59, 64];
/// More strings, a fourth apart, for notes under it. Higher ones go further up
/// the top string, past the last fret of a guitar, as in GP7.
const LOWER_STRINGS: [i8; 6] = [35, 30, 25, 20, 15, 10];

/// The General MIDI note of each GP6 kit element, by variation.
const DRUM_ELEMENTS: [[i16; 3]; 17] = [
    [35, 35, 35], // kick
    [38, 38, 37], // snare: hit, rim shot, side stick
    [56, 56, 56], // cowbells
    [56, 56, 56],
    [56, 56, 56],
    [43, 43, 43], // toms, lowest first
    [45, 45, 45],
    [47, 47, 47],
    [48, 48, 48],
    [50, 50, 50],
    [42, 46, 46], // hi-hat: closed, half open, open
    [44, 44, 44], // pedal hi-hat
    [57, 57, 57], // crashes
    [49, 49, 49],
    [55, 55, 55], // splash
    [51, 51, 53], // ride: middle, edge, bell
    [52, 52, 52], // china
];

/// Sets the pitch of a note written without a string and a fret.
/// `drums_before` is how many drum notes its beat already has: a GP beat
/// holds one note per string.
pub(crate) fn read_pitch(gpif_note: &GpifNote, note: &mut Note, drums_before: usize) {
    let properties = &gpif_note.properties.properties;
    let number = |name: &str| {
        properties
            .iter()
            .find(|property| property.name == name)
            .and_then(|property| property.number.or(property.step).or(property.element))
    };
    if properties.iter().any(|property| property.fret.is_some()) {
        return;
    }
    if let Some(element) = number("Element") {
        let variation = properties.iter().find_map(|property| property.variation);
        // Sounds out of the kit are element 0 with their MIDI note.
        note.value = number("Midi")
            .and_then(|midi| i16::try_from(midi).ok())
            .unwrap_or_else(|| drum_note(element, variation.unwrap_or(0)));
        let below = i8::try_from(drums_before).unwrap_or(i8::MAX);
        note.string = DRUM_STRING.saturating_sub(below).max(1);
    } else if let Some(octave) = number("Octave") {
        let pitch = octave
            .saturating_mul(12)
            .saturating_add(number("Tone").unwrap_or(0));
        note.value = pitch.clamp(0, 127) as i16;
        note.string = UNPLACED;
    }
}

fn drum_note(element: i32, variation: i32) -> i16 {
    let variations = usize::try_from(element)
        .ok()
        .and_then(|element| DRUM_ELEMENTS.get(element))
        .unwrap_or(&DRUM_ELEMENTS[1]);
    usize::try_from(variation)
        .ok()
        .and_then(|variation| variations.get(variation))
        .copied()
        .unwrap_or(variations[0])
}

/// The GP6 properties naming the drum sound `midi`, as [`read_pitch`]
/// reads them.
pub(crate) fn drum_properties(midi: i16) -> String {
    let known = DRUM_ELEMENTS
        .iter()
        .enumerate()
        .find_map(|(element, variations)| {
            // The plain sound, else the last: an open hi-hat, not a half open.
            let plain = (variations[0] == midi).then_some(0);
            let variation = plain.or_else(|| variations.iter().rposition(|&note| note == midi))?;
            Some((element, variation))
        });
    let (element, variation) = known.unwrap_or((0, 0));
    let mut xml = format!(
        "<Property name=\"Element\"><Element>{element}</Element></Property>\
         <Property name=\"Variation\"><Variation>{variation}</Variation></Property>"
    );
    if known.is_none() {
        xml.push_str(&format!(
            "<Property name=\"Midi\"><Number>{midi}</Number></Property>"
        ));
    }
    xml
}

/// Puts the notes [`read_pitch`] left unplaced on the track's strings.
/// `tuned`: the file gives the track's tuning. Else it gets the standard
/// one, with lower strings if its notes go under it or a chord needs them.
pub(crate) fn place_pitches(track: &mut Track, tuned: bool) {
    let has_pitches = beats(track).any(|beat| beat.notes.iter().any(is_unplaced));
    if !has_pitches {
        return;
    }
    if !tuned {
        track.strings = strings_for(track);
    }
    let strings = track.strings.clone();
    let mut held: Vec<HashMap<i32, i8>> = Vec::new();
    for measure in &mut track.measures {
        for (index, voice) in measure.voices.iter_mut().enumerate() {
            if held.len() <= index {
                held.resize_with(index + 1, HashMap::new);
            }
            for beat in &mut voice.beats {
                place_beat(beat, &strings, &mut held[index]);
            }
        }
    }
}

fn is_unplaced(note: &Note) -> bool {
    note.string == UNPLACED
}

fn beats(track: &Track) -> impl Iterator<Item = &Beat> {
    track
        .measures
        .iter()
        .flat_map(|measure| &measure.voices)
        .flat_map(|voice| &voice.beats)
}

/// The tuning with the fewest strings added that leaves out the fewest of
/// the track's notes.
fn strings_for(track: &Track) -> Vec<(i8, i8)> {
    let chords: Vec<Vec<i32>> = beats(track)
        .map(|beat| {
            let unplaced = beat.notes.iter().filter(|note| is_unplaced(note));
            unplaced.map(|note| i32::from(note.value)).collect()
        })
        .collect();
    let mut best = tuning(0);
    let mut best_left_out = left_out(&chords, &best);
    for added in 1..=LOWER_STRINGS.len() {
        if best_left_out == 0 {
            break;
        }
        let strings = tuning(added);
        let count = left_out(&chords, &strings);
        if count < best_left_out {
            (best, best_left_out) = (strings, count);
        }
    }
    best
}

fn tuning(added: usize) -> Vec<(i8, i8)> {
    let lower = LOWER_STRINGS[..added].iter().rev();
    lower
        .chain(&STANDARD_TUNING)
        .zip(1..)
        .map(|(&pitch, number)| (number, pitch))
        .collect()
}

/// The free string to play `midi` on with the fewest frets up, and its fret.
fn free_place(midi: i32, strings: &[(i8, i8)], taken: &[i8]) -> Option<(i8, i16)> {
    strings
        .iter()
        .filter(|(string, _)| !taken.contains(string))
        .filter_map(|&(string, open)| {
            let fret = i16::try_from(midi - i32::from(open)).ok()?;
            (fret >= 0).then_some((string, fret))
        })
        .min_by_key(|&(_, fret)| fret)
}

fn left_out(chords: &[Vec<i32>], strings: &[(i8, i8)]) -> usize {
    let mut count = 0;
    let mut taken = Vec::new();
    for chord in chords {
        taken.clear();
        for &midi in chord {
            match free_place(midi, strings, &taken) {
                Some((string, _)) => taken.push(string),
                None => count += 1,
            }
        }
    }
    count
}

/// `held`: the string each pitch was last played on in the voice, where a note
/// tied from it goes on.
fn place_beat(beat: &mut Beat, strings: &[(i8, i8)], held: &mut HashMap<i32, i8>) {
    let mut taken: Vec<i8> = Vec::new();
    // Notes ending a tie first: they stay on its string.
    let claimed: Vec<Option<(i8, i16)>> = beat
        .notes
        .iter()
        .map(|note| {
            if !is_unplaced(note) || note.kind != NoteType::Tie {
                return None;
            }
            let midi = i32::from(note.value);
            let string = *held.get(&midi)?;
            let on = strings.iter().copied().find(|on| on.0 == string)?;
            let place = free_place(midi, &[on], &taken)?;
            taken.push(string);
            Some(place)
        })
        .collect();
    let had_notes = !beat.notes.is_empty();
    let notes = std::mem::take(&mut beat.notes);
    for (mut note, claimed) in notes.into_iter().zip(claimed) {
        if is_unplaced(&note) {
            let midi = i32::from(note.value);
            let place = claimed.or_else(|| free_place(midi, strings, &taken));
            let Some((string, fret)) = place else {
                continue;
            };
            if claimed.is_none() {
                taken.push(string);
            }
            held.insert(midi, string);
            (note.string, note.value) = (string, fret);
            if let Some(grace) = &mut note.effect.grace {
                grace.fret = fret as i8;
            }
        }
        beat.notes.push(note);
    }
    if had_notes && beat.notes.is_empty() {
        beat.status = BeatStatus::Rest;
    }
}
