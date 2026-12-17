//! Chord symbols written on a track's beats (Roadmap-web 22.6): a chord
//! built from its name ("Dm/A", the names [`crate::analysis::chords`] and
//! the web viewer give) with an optional diagram, set on or taken off the
//! beat found by its bar, voice and start in the bar; every chord of a track
//! removed.
//!
//! A chord's diagram frets (`Chord::strings`) follow the track's string
//! order (`Track::strings`): from the highest string in GP3–5 imports, from
//! the lowest in GP6–7 ones. [`Shape`] always lists them from the highest,
//! as alphaTab draws them, and [`build_chord`] turns them.

use thiserror::Error;

use crate::model::legacy::beat::Beat;
use crate::model::legacy::chord::{Chord, PitchClass};
use crate::model::legacy::enums::{BeatStatus, ChordAlteration, ChordExtension, ChordType};
use crate::model::legacy::song::Song;
use crate::model::legacy::track::Track;

/// The chord kinds a name may have: what follows the root, and how Guitar
/// Pro keeps it (type, extension, "add", fifth).
const SUFFIXES: [(&str, ChordType, ChordExtension, bool, ChordAlteration); 25] = [
    (
        "",
        ChordType::Major,
        ChordExtension::None,
        false,
        ChordAlteration::Perfect,
    ),
    (
        "m",
        ChordType::Minor,
        ChordExtension::None,
        false,
        ChordAlteration::Perfect,
    ),
    (
        "5",
        ChordType::Power,
        ChordExtension::None,
        false,
        ChordAlteration::Perfect,
    ),
    (
        "7",
        ChordType::Seventh,
        ChordExtension::None,
        false,
        ChordAlteration::Perfect,
    ),
    (
        "maj7",
        ChordType::MajorSeventh,
        ChordExtension::None,
        false,
        ChordAlteration::Perfect,
    ),
    (
        "m7",
        ChordType::MinorSeventh,
        ChordExtension::None,
        false,
        ChordAlteration::Perfect,
    ),
    (
        "m(maj7)",
        ChordType::MinorMajor,
        ChordExtension::None,
        false,
        ChordAlteration::Perfect,
    ),
    (
        "6",
        ChordType::Sixth,
        ChordExtension::None,
        false,
        ChordAlteration::Perfect,
    ),
    (
        "m6",
        ChordType::MinorSixth,
        ChordExtension::None,
        false,
        ChordAlteration::Perfect,
    ),
    (
        "sus2",
        ChordType::SuspendedSecond,
        ChordExtension::None,
        false,
        ChordAlteration::Perfect,
    ),
    (
        "sus4",
        ChordType::SuspendedFourth,
        ChordExtension::None,
        false,
        ChordAlteration::Perfect,
    ),
    (
        "7sus2",
        ChordType::SeventhSuspendedSecond,
        ChordExtension::None,
        false,
        ChordAlteration::Perfect,
    ),
    (
        "7sus4",
        ChordType::SeventhSuspendedFourth,
        ChordExtension::None,
        false,
        ChordAlteration::Perfect,
    ),
    (
        "dim",
        ChordType::Diminished,
        ChordExtension::None,
        false,
        ChordAlteration::Perfect,
    ),
    (
        "dim7",
        ChordType::Diminished,
        ChordExtension::None,
        false,
        ChordAlteration::Diminished,
    ),
    (
        "m7b5",
        ChordType::MinorSeventh,
        ChordExtension::None,
        false,
        ChordAlteration::Diminished,
    ),
    (
        "aug",
        ChordType::Augmented,
        ChordExtension::None,
        false,
        ChordAlteration::Perfect,
    ),
    (
        "aug(maj7)",
        ChordType::MajorSeventh,
        ChordExtension::None,
        false,
        ChordAlteration::Augmented,
    ),
    (
        "add9",
        ChordType::Major,
        ChordExtension::Ninth,
        true,
        ChordAlteration::Perfect,
    ),
    (
        "madd9",
        ChordType::Minor,
        ChordExtension::Ninth,
        true,
        ChordAlteration::Perfect,
    ),
    (
        "9",
        ChordType::Seventh,
        ChordExtension::Ninth,
        false,
        ChordAlteration::Perfect,
    ),
    (
        "maj9",
        ChordType::MajorSeventh,
        ChordExtension::Ninth,
        false,
        ChordAlteration::Perfect,
    ),
    (
        "m9",
        ChordType::MinorSeventh,
        ChordExtension::Ninth,
        false,
        ChordAlteration::Perfect,
    ),
    (
        "11",
        ChordType::Seventh,
        ChordExtension::Eleventh,
        false,
        ChordAlteration::Perfect,
    ),
    (
        "13",
        ChordType::Seventh,
        ChordExtension::Thirteenth,
        false,
        ChordAlteration::Perfect,
    ),
];

/// What follows the root in the names [`ChordSpec::parse`] takes ("" for
/// major).
pub fn chord_suffixes() -> impl Iterator<Item = &'static str> {
    SUFFIXES.iter().map(|(suffix, ..)| *suffix)
}

const SHARP_NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
const FLAT_NAMES: [&str; 12] = [
    "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
];

/// The highest fret a diagram may show.
const MAX_FRET: i8 = 30;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ChordEditError {
    #[error("“{0}” isn't a chord name this editor knows")]
    BadName(String),
    #[error("there is no track {0}")]
    NoTrack(usize),
    #[error("track {0} is a drum track")]
    Percussion(usize),
    #[error("track {track} has no beat starting at {onset} in voice {voice} of bar {bar}", bar = bar + 1, voice = voice + 1)]
    NoBeat {
        track: usize,
        bar: usize,
        voice: usize,
        onset: u32,
    },
    #[error("the diagram doesn't fit the track: {0}")]
    BadShape(String),
}

/// A chord name read: "Dm/A" is D, "m", bass A.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChordSpec {
    /// Pitch class, 0 = C.
    pub root: u8,
    /// One of [`chord_suffixes`].
    pub suffix: &'static str,
    /// The bass when it isn't the root (slash chords).
    pub bass: Option<u8>,
    /// Written with flats ("Bb", "Eb/Bb").
    pub flats: bool,
}

/// A note name ("C", "F#", "Bb"): its pitch class, and whether it's flat.
fn parse_note(text: &str) -> Option<(u8, bool)> {
    let mut chars = text.chars();
    let letter = chars.next()?.to_ascii_uppercase();
    let natural: u8 = match letter {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    match chars.as_str() {
        "" => Some((natural, false)),
        "#" => Some(((natural + 1) % 12, false)),
        "b" => Some(((natural + 11) % 12, true)),
        _ => None,
    }
}

/// The length of the root at the start of `text` ("C", "C#", "Db"…).
fn root_len(text: &str) -> usize {
    let mut chars = text.char_indices().skip(1);
    match chars.next() {
        Some((index, '#' | 'b')) => index + 1,
        _ => 1,
    }
}

impl ChordSpec {
    /// Reads "root suffix [/bass]": a root A–G with `#` or `b`, one of
    /// [`chord_suffixes`], a bass note after `/`. Spaces around are left
    /// out.
    pub fn parse(text: &str) -> Result<Self, ChordEditError> {
        let bad = || ChordEditError::BadName(text.trim().to_owned());
        let name = text.trim();
        if name.is_empty() || !name.is_ascii() {
            return Err(bad());
        }
        let (head, bass) = match name.split_once('/') {
            Some((head, bass)) => (head, Some(bass)),
            None => (name, None),
        };
        let (root_text, suffix_text) = head.split_at(root_len(head).min(head.len()));
        let (root, root_flat) = parse_note(root_text).ok_or_else(bad)?;
        let suffix = chord_suffixes()
            .find(|suffix| *suffix == suffix_text)
            .ok_or_else(bad)?;
        let bass = match bass {
            Some(bass) => Some(parse_note(bass).ok_or_else(bad)?),
            None => None,
        };
        Ok(Self {
            root,
            suffix,
            bass: bass.map(|(pitch, _)| pitch).filter(|&pitch| pitch != root),
            flats: root_flat || bass.is_some_and(|(_, flat)| flat),
        })
    }

    fn note_name(&self, pitch: u8) -> &'static str {
        let names = if self.flats {
            &FLAT_NAMES
        } else {
            &SHARP_NAMES
        };
        names[usize::from(pitch % 12)]
    }

    /// "Dm/A".
    pub fn name(&self) -> String {
        let bass = self
            .bass
            .map(|bass| format!("/{}", self.note_name(bass)))
            .unwrap_or_default();
        format!("{}{}{bass}", self.note_name(self.root), self.suffix)
    }
}

/// A chord diagram: absolute frets from the highest string to the lowest
/// (`-1` not played, `0` open), and the fret at its top (1: the nut).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shape {
    pub frets: Vec<i8>,
    pub first_fret: u8,
}

/// Whether `track` lists its strings from the highest (GP3–5 imports), as
/// [`InstrumentKind::string_order`](crate::model::optimized::global::InstrumentKind::string_order)
/// tells: the first string's tuning is above the last's.
fn strings_from_highest(track: &Track) -> bool {
    match (track.strings.first(), track.strings.last()) {
        (Some(first), Some(last)) => first.1 > last.1,
        _ => false,
    }
}

/// The Guitar Pro chord `spec` names, on `track`, with `shape` as its
/// diagram (name only without).
pub fn build_chord(
    spec: &ChordSpec,
    track: &Track,
    shape: Option<&Shape>,
) -> Result<Chord, ChordEditError> {
    let (_, kind, extension, add, fifth) = SUFFIXES
        .iter()
        .find(|(suffix, ..)| *suffix == spec.suffix)
        .cloned()
        .ok_or_else(|| ChordEditError::BadName(spec.name()))?;
    let sharp = !spec.flats;
    let pitch =
        |value: u8| PitchClass::from(i8::try_from(value % 12).unwrap_or(0), None, Some(sharp));
    let mut chord = Chord {
        sharp: Some(sharp),
        root: Some(pitch(spec.root)),
        kind: Some(kind),
        extension: Some(extension),
        bass: Some(pitch(spec.bass.unwrap_or(spec.root))),
        tonality: Some(ChordAlteration::Perfect),
        add: Some(add),
        name: spec.name(),
        fifth: Some(fifth),
        ninth: Some(ChordAlteration::Perfect),
        eleventh: Some(ChordAlteration::Perfect),
        new_format: Some(true),
        show: Some(false),
        ..Chord::default()
    };
    if let Some(shape) = shape {
        let count = track.strings.len();
        if shape.frets.len() != count {
            return Err(ChordEditError::BadShape(format!(
                "{} frets for {count} strings",
                shape.frets.len()
            )));
        }
        if let Some(fret) = shape
            .frets
            .iter()
            .find(|&&fret| !(-1..=MAX_FRET).contains(&fret))
        {
            return Err(ChordEditError::BadShape(format!("fret {fret}")));
        }
        if !(1..=MAX_FRET.unsigned_abs()).contains(&shape.first_fret) {
            return Err(ChordEditError::BadShape(format!(
                "first fret {}",
                shape.first_fret
            )));
        }
        let mut frets = shape.frets.clone();
        if !strings_from_highest(track) {
            frets.reverse();
        }
        chord.length = u8::try_from(count).unwrap_or(u8::MAX);
        chord.first_fret = Some(shape.first_fret);
        chord.strings = frets;
        chord.show = Some(true);
    }
    Ok(chord)
}

/// A beat of a track: its bar and voice (0-based), and where it starts in
/// the bar (MIDI ticks, 960 a quarter; alphaTab's `playbackStart`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BeatAt {
    pub bar: usize,
    pub voice: usize,
    pub onset: u32,
}

/// Each written beat of a voice with its start in the bar (an empty voice's
/// filler beat has none).
fn timed_beats(beats: &[Beat]) -> impl Iterator<Item = (u32, usize)> + '_ {
    let mut start = 0u32;
    beats.iter().enumerate().filter_map(move |(index, beat)| {
        if beat.status == BeatStatus::Empty {
            return None;
        }
        let at = start;
        start = start.saturating_add(beat.duration.time().unwrap_or(0));
        Some((at, index))
    })
}

fn beat_index(track: &Track, at: BeatAt) -> Option<usize> {
    let voice = track.measures.get(at.bar)?.voices.get(at.voice)?;
    timed_beats(&voice.beats).find_map(|(start, index)| (start == at.onset).then_some(index))
}

fn beat_mut(track: &mut Track, at: BeatAt) -> Option<&mut Beat> {
    let index = beat_index(track, at)?;
    track
        .measures
        .get_mut(at.bar)?
        .voices
        .get_mut(at.voice)?
        .beats
        .get_mut(index)
}

/// The chord on the beat at `at`, if the track has that beat and it has
/// one.
pub fn chord_at(track: &Track, at: BeatAt) -> Option<&Chord> {
    let index = beat_index(track, at)?;
    track
        .measures
        .get(at.bar)?
        .voices
        .get(at.voice)?
        .beats
        .get(index)?
        .effect
        .chord
        .as_ref()
}

/// Where a track's chords are, in order.
pub fn chord_beats(track: &Track) -> Vec<BeatAt> {
    let mut found = Vec::new();
    for (bar, measure) in track.measures.iter().enumerate() {
        for (voice, beats) in measure.voices.iter().enumerate() {
            for (onset, index) in timed_beats(&beats.beats) {
                if beats.beats[index].effect.chord.is_some() {
                    found.push(BeatAt { bar, voice, onset });
                }
            }
        }
    }
    found
}

/// The track `index` of `song`, if chords may go on it.
fn chord_track(song: &mut Song, index: usize) -> Result<&mut Track, ChordEditError> {
    let track = song
        .tracks
        .get_mut(index)
        .ok_or(ChordEditError::NoTrack(index))?;
    if track.percussion_track {
        return Err(ChordEditError::Percussion(index));
    }
    Ok(track)
}

/// Puts `chord` on track `track`'s beat at `at` (`None` takes its chord
/// off). Returns the chord it had.
pub fn set_chord(
    song: &mut Song,
    track: usize,
    at: BeatAt,
    chord: Option<Chord>,
) -> Result<Option<Chord>, ChordEditError> {
    let beat = beat_mut(chord_track(song, track)?, at).ok_or(ChordEditError::NoBeat {
        track,
        bar: at.bar,
        voice: at.voice,
        onset: at.onset,
    })?;
    Ok(std::mem::replace(&mut beat.effect.chord, chord))
}

/// Takes every chord off track `track`'s beats. Returns how many there
/// were.
pub fn clear_chords(song: &mut Song, track: usize) -> Result<usize, ChordEditError> {
    let track = chord_track(song, track)?;
    let mut count = 0;
    for beat in track
        .measures
        .iter_mut()
        .flat_map(|measure| &mut measure.voices)
        .flat_map(|voice| &mut voice.beats)
    {
        count += usize::from(beat.effect.chord.take().is_some());
    }
    Ok(count)
}

/// Drops the GPIF diagram items no beat of the track names any more, so a
/// GPX / GP export lists only the chords it shows.
pub fn prune_diagrams(track: &mut Track) {
    let used: Vec<i32> = track
        .measures
        .iter()
        .flat_map(|measure| &measure.voices)
        .flat_map(|voice| &voice.beats)
        .filter_map(|beat| beat.effect.chord.as_ref()?.gpif_id)
        .collect();
    track.gpif_diagrams.retain(|item| used.contains(&item.id));
}
