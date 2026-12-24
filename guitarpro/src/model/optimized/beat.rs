//! Voice, Beat, Duration, and related rhythm/articulation types.

use serde::{Deserialize, Serialize};

use crate::model::optimized::{
    effect::{BeatEvent, OctaveShiftKind},
    global::LyricLineId,
    metadata::ChordSymbol,
    note::{Note, NoteValue},
};

#[derive(Serialize, Deserialize, Debug)]
pub struct Voice {
    pub voice_id: u8,
    pub beats: Vec<Beat>,
}

impl Voice {
    /// Where each beat starts, in ticks from the bar start (at `divisions`
    /// per quarter): its `tick_offset`, or the end of the beat before when
    /// that's later. Some imports (GP6–7) leave every `tick_offset` at 0, so
    /// the durations tell. Rests and empty beats take their time too; a
    /// grace beat ([`Beat::is_grace_beat`]) takes none, starting where the
    /// main beat does. That's where alphaTab places beats
    /// (`Beat.displayStart`).
    pub fn beat_starts(&self, divisions: u32) -> Vec<u32> {
        let mut cursor: u32 = 0;
        self.beats
            .iter()
            .map(|beat| {
                if beat.is_grace_beat() {
                    return cursor;
                }
                let start = beat.tick_offset.max(cursor);
                cursor = start.saturating_add(beat.duration.ticks(divisions));
                start
            })
            .collect()
    }
}

/// A grace note preceding a beat.
///
/// Grace notes are rendered before the beat's `tick_offset` and typically
/// steal time from the following note (appoggiatura) or the preceding one
/// (acciaccatura with `slash = true`).
#[derive(Serialize, Deserialize, Debug)]
pub struct GraceNote {
    pub note: Note,
    /// Acciaccatura (slashed grace note) when `true`; appoggiatura when `false`.
    pub slash: bool,
    /// Fraction of the beat duration to steal for this grace note (0.0–1.0).
    /// `None` = renderer decides based on context and style.
    pub steal_time: Option<f32>,
    /// Its written note value. `None` = an eighth.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<Duration>,
    /// Sounds together with the grace note before it (a grace chord).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub with_previous: bool,
    /// Follows the beat instead of preceding it (a grace note after).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub after: bool,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct Beat {
    pub tick_offset: u32,
    pub duration: Duration,
    pub notes: Vec<Note>,
    pub events: Vec<BeatEvent>,
    pub dynamic: Option<Dynamic>,
    pub slur: Option<Slur>,
    /// The syllables sung on this beat, one per lyric line (verse) at most.
    /// Format 3 and older kept a single anchor as `lyric`, which still loads.
    #[serde(default, alias = "lyric", deserialize_with = "one_or_many_anchors")]
    pub lyrics: Vec<LyricAnchor>,
    pub beam_group: Option<u8>,
    pub tuplet: Option<Tuplet>,
    /// Explicit beam begin/continue/end markings per beam level.
    /// Level 1 = eighth-note beam, level 2 = sixteenth, etc.
    /// When empty the renderer infers beaming from duration and context.
    pub beams: Vec<Beam>,
    /// Grace notes that sound immediately before this beat.
    pub grace_notes: Vec<GraceNote>,
    /// When `true`, this beat is a cue (shown smaller, not counted in the part's dynamics).
    pub cue: bool,
    /// Chord symbol that begins on this beat. Rendered above the staff.
    pub chord: Option<ChordSymbol>,
    /// A fermata over a rest. Notes carry theirs as
    /// [`Articulation::Fermata`](crate::model::optimized::note::Articulation::Fermata).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fermata: bool,
    /// GP-format hint: when `true` this beat is a filler (BeatStatus::Empty, takes 0 time).
    /// Used only in the legacy↔optimized roundtrip; ignored by renderers.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gp_empty: bool,
    /// GP-format hint: when `true` this beat is a rest (BeatStatus::Rest).
    /// Needed to distinguish rest beats from Normal beats that happen to have no notes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gp_rest: bool,
    /// GP beat-level vibrato (flags1 & 0x02 in the beat-effects section).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gp_vibrato: bool,
    /// GP fade-in articulation (flags1 & 0x10 in the beat-effects section).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gp_fade_in: bool,
    /// GP arpeggiated stroke: (duration_value, is_up_direction).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gp_stroke: Option<(u16, bool)>,
    /// GP pick stroke direction: `true` = up, `false` = down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gp_pick_stroke: Option<bool>,
    /// GP5 beat display flags2 (octave, beam direction, tuplet bracket, break_secondary, etc.).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gp_beat_flags2: Option<i16>,
    /// GP5 break_secondary value (written after flags2 when flags2 & 0x0800 is set).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gp_break_secondary: Option<u8>,
    /// GP4/5 slap effect: 1=Tapping, 2=Slapping, 3=Popping. `None` = no slap effect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gp_slap_effect: Option<u8>,
    /// GP4/5 rasgueado flag in beat effects.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gp_rasgueado: bool,
    /// GP beat-level text annotation (fingering numbers, arbitrary strings).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub gp_text: String,
    /// GP4/5 mix table change on this beat (tempo change, volume change, etc.).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gp_mix_table: Option<GpMixTableChange>,
    /// GP4/5 tremolo bar (whammy bar) effect on this beat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gp_tremolo_bar: Option<crate::model::optimized::note::GpBendEffect>,
    /// GP4/5 chord diagram on this beat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gp_chord: Option<GpChord>,
    /// Text directions ("dolce", "rit.", "Solo") at this beat.
    /// Tuplet brackets starting or stopping here, by level (nesting and
    /// how they show); empty: the renderer infers them from the ratios.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tuplet_marks: Vec<TupletMark>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub staff_texts: Vec<StaffText>,
}

/// A text direction attached to a beat.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct StaffText {
    pub text: String,
    /// Place the text below the staff instead of above.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub below: bool,
}

impl Beat {
    /// The octave mark Guitar Pro puts on the beat (GP5 display flags; GP6–7
    /// `<Ottavia>` is read into them too).
    pub fn gp_octave_shift(&self) -> Option<OctaveShiftKind> {
        let flags = self.gp_beat_flags2?;
        [
            (0x0010, OctaveShiftKind::Up8Start),
            (0x0020, OctaveShiftKind::Down8Start),
            (0x0040, OctaveShiftKind::Up15Start),
            (0x0100, OctaveShiftKind::Down15Start),
        ]
        .into_iter()
        .find(|(flag, _)| flags & flag != 0)
        .map(|(_, kind)| kind)
    }

    /// Whether it's a rest: marked as one, or holding no notes.
    pub fn is_rest(&self) -> bool {
        self.gp_rest || self.notes.is_empty()
    }

    /// Whether staff notation shows it as a rest: a rest, or none of its
    /// notes with a pitch (as a GP note on a string beyond the tuning).
    pub fn is_staff_rest(&self) -> bool {
        self.is_rest() || self.notes.iter().all(|note| note.pitch.is_none())
    }

    /// Whether it's a grace beat as GP6–7 imports make them: a beat of its
    /// own before the main one, each note's grace effect repeating its own
    /// fret. GP3–5 put the grace effect on the main note, with the grace's
    /// fret, so a GP3–5 grace on the main note's own fret reads as one too.
    /// It takes no time of the bar (see [`Voice::beat_starts`]).
    pub fn is_grace_beat(&self) -> bool {
        !self.notes.is_empty()
            && self.notes.iter().all(|note| {
                note.gp_grace.as_ref().is_some_and(|grace| {
                    note.fret
                        .is_some_and(|fret| i16::from(grace.fret) == i16::from(fret))
                })
            })
    }
}

/// GP4/5 chord diagram, preserved for byte-identical roundtrip.
/// Stores the values as written by `write_chord_v4`.
#[derive(Serialize, Deserialize, Debug)]
pub struct GpChord {
    /// Whether the chord uses the "new format" encoding in the GP binary.
    /// `false` = old compact format, `true` = extended format.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub new_format: bool,
    /// String count field (chord `length`) used by the GP binary writer.
    #[serde(default, skip_serializing_if = "crate::model::optimized::is_zero_u8")]
    pub length: u8,
    pub sharp: bool,
    /// PitchClass.value of the chord root.
    pub root: i8,
    /// Encoded chord type (from_chord_type result).
    pub kind: u8,
    /// Encoded chord extension.
    pub extension: u8,
    /// PitchClass.value of the bass note as i32.
    pub bass: i32,
    /// Encoded tonality as i32.
    pub tonality: i32,
    pub add: bool,
    pub name: String,
    pub fifth: u8,
    pub ninth: u8,
    pub eleventh: u8,
    pub first_fret: i32,
    /// String fret values (up to 7; -1 = open/unused).
    pub strings: Vec<i32>,
    /// Barre tuples: (fret, start_string, end_string), up to 5.
    pub barres: Vec<(u8, u8, u8)>,
    /// String omission flags (up to 7).
    pub omissions: Vec<bool>,
    /// Raw fingering values for each string (up to 7).
    pub fingerings: Vec<i8>,
    pub show: bool,
    /// GP6/GP7: id of the track's diagram item
    /// ([`Track::gp_diagrams`](crate::model::optimized::track::Track::gp_diagrams))
    /// this chord was read from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpif_id: Option<i32>,
}

/// A single mix table field with a value, a transition duration, and an "all tracks" flag.
#[derive(Serialize, Deserialize, Debug)]
pub struct GpMixTableItem {
    pub value: u8,
    pub duration: u8,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all_tracks: bool,
}

/// GP4/5 mix table change — changes applied to the mix at the point of this beat.
#[derive(Serialize, Deserialize, Debug)]
pub struct GpMixTableChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instrument: Option<GpMixTableItem>,
    // RSE instrument (GP5 only, often default). Stored as 4-byte ints in the
    // legacy file, so keep 32-bit width — some exports use IDs larger than i16.
    #[serde(default)]
    pub rse_instrument: i32,
    #[serde(default)]
    pub rse_unknown: i32,
    #[serde(default)]
    pub rse_sound_bank: i32,
    #[serde(default)]
    pub rse_effect_number: i32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rse_effect_category: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rse_effect: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<GpMixTableItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balance: Option<GpMixTableItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chorus: Option<GpMixTableItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverb: Option<GpMixTableItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phaser: Option<GpMixTableItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tremolo: Option<GpMixTableItem>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tempo_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tempo: Option<GpMixTableItem>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hide_tempo: bool,
    /// GP5 wah effect: `None` = not present, `Some((value, display))`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wah: Option<(i8, bool)>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub use_rse: bool,
}

#[derive(Serialize, Deserialize, Copy, Clone, Debug)]
pub struct Duration {
    pub base: NoteValue,
    pub dots: u8, // 0, 1, or 2
    pub tuplet: Option<Tuplet>,
}

impl Duration {
    /// `base` ticks lengthened by `dots`: each adds half the one before.
    pub fn dotted_ticks(base: u32, dots: u8) -> u32 {
        let mut total = base;
        let mut increment = base / 2;
        for _ in 0..dots {
            if increment == 0 {
                break;
            }
            total = total.saturating_add(increment);
            increment /= 2;
        }
        total
    }

    /// Its written length in ticks (at `divisions` per quarter): the note
    /// value and dots, without the tuplet.
    pub fn written_ticks(&self, divisions: u32) -> u32 {
        Self::dotted_ticks(self.base.ticks(divisions), self.dots)
    }

    /// Its played length in ticks (at `divisions` per quarter): the
    /// written one scaled by the tuplet.
    pub fn ticks(&self, divisions: u32) -> u32 {
        let written = self.written_ticks(divisions);
        match self.tuplet {
            Some(Tuplet { actual, normal }) if actual > 0 => {
                written * u32::from(normal) / u32::from(actual)
            }
            _ => written,
        }
    }
}

#[derive(Serialize, Deserialize, Copy, Clone, Debug, PartialEq, Eq)]
pub struct Tuplet {
    pub actual: u8, // e.g. 3 (triplet plays 3 notes…)
    pub normal: u8, // …in the time of 2
}

/// Where a tuplet bracket starts or stops, one per nesting level on a beat
/// (as [`Beam`] marks do for beams). [`Duration::tuplet`] stays the
/// beat's combined ratio, which its timing uses; the marks say how the
/// tuplets nest and how they're shown. A one-beat tuplet has both a
/// `Start` and a `Stop` mark.
#[derive(Serialize, Deserialize, Copy, Clone, PartialEq, Eq, Debug)]
pub struct TupletMark {
    /// Its nesting slot, 1-based (MusicXML's `number`): marks of one
    /// tuplet share it; the order of starts gives the nesting.
    pub level: u8,
    pub kind: TupletMarkKind,
    /// This tuplet's own ratio (5:2 inside a 3:2, whose beats are 15:4).
    pub actual: u8,
    pub normal: u8,
    /// Drawn with a bracket; `None` = the renderer decides.
    pub bracket: Option<bool>,
    pub number: TupletNumberShown,
}

#[derive(Serialize, Deserialize, Copy, Clone, PartialEq, Eq, Debug)]
pub enum TupletMarkKind {
    Start,
    Stop,
}

/// The number a tuplet shows.
#[derive(Serialize, Deserialize, Copy, Clone, PartialEq, Eq, Debug, Default)]
pub enum TupletNumberShown {
    /// "3".
    #[default]
    Actual,
    /// "3:2".
    Both,
    /// None.
    None,
}
/// A dynamic marking. `Other` holds one with no variant ("sempre p")
/// verbatim.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub enum Dynamic {
    PPP,
    PP,
    P,
    MP,
    MF,
    F,
    FF,
    FFF,
    // Added after the ones above, so a positional (binary) save's indices
    // stay those of its version.
    PPPPPP,
    PPPPP,
    PPPP,
    FFFF,
    FFFFF,
    FFFFFF,
    FP,
    PF,
    SF,
    SFP,
    SFPP,
    SFZ,
    SFF,
    SFFZ,
    SFZP,
    RF,
    RFZ,
    FZ,
    /// Niente.
    N,
    Other(String),
}

impl Dynamic {
    /// The MIDI velocity it plays at; `None` for one without a level:
    /// MuseScore's defaults, which the GP velocities follow too (see
    /// `convert::legacy::dynamics`), so both formats play a marking alike.
    pub(crate) fn playback_velocity(&self) -> Option<u8> {
        use Dynamic as D;
        Some(match self {
            D::PPPPPP => 1,
            D::PPPPP => 5,
            D::PPPP => 10,
            D::PPP => 16,
            D::PP => 33,
            D::P | D::PF => 49,
            D::MP => 64,
            D::MF => 80,
            D::F | D::FP => 96,
            D::FF | D::SF | D::SFZ | D::SFP | D::SFPP | D::RFZ | D::RF | D::FZ => 112,
            D::FFF | D::SFF | D::SFFZ => 126,
            D::FFFF | D::FFFFF | D::FFFFFF => 127,
            D::SFZP | D::N | D::Other(_) => return None,
        })
    }

    /// Every marking but `Other`.
    const MARKINGS: [Dynamic; 27] = [
        Dynamic::PPPPPP,
        Dynamic::PPPPP,
        Dynamic::PPPP,
        Dynamic::PPP,
        Dynamic::PP,
        Dynamic::P,
        Dynamic::MP,
        Dynamic::MF,
        Dynamic::F,
        Dynamic::FF,
        Dynamic::FFF,
        Dynamic::FFFF,
        Dynamic::FFFFF,
        Dynamic::FFFFFF,
        Dynamic::FP,
        Dynamic::PF,
        Dynamic::SF,
        Dynamic::SFP,
        Dynamic::SFPP,
        Dynamic::SFZ,
        Dynamic::SFF,
        Dynamic::SFFZ,
        Dynamic::SFZP,
        Dynamic::RF,
        Dynamic::RFZ,
        Dynamic::FZ,
        Dynamic::N,
    ];

    /// The marking as written (`sfz`; `Other` verbatim).
    pub fn name(&self) -> &str {
        match self {
            Dynamic::PPPPPP => "pppppp",
            Dynamic::PPPPP => "ppppp",
            Dynamic::PPPP => "pppp",
            Dynamic::PPP => "ppp",
            Dynamic::PP => "pp",
            Dynamic::P => "p",
            Dynamic::MP => "mp",
            Dynamic::MF => "mf",
            Dynamic::F => "f",
            Dynamic::FF => "ff",
            Dynamic::FFF => "fff",
            Dynamic::FFFF => "ffff",
            Dynamic::FFFFF => "fffff",
            Dynamic::FFFFFF => "ffffff",
            Dynamic::FP => "fp",
            Dynamic::PF => "pf",
            Dynamic::SF => "sf",
            Dynamic::SFP => "sfp",
            Dynamic::SFPP => "sfpp",
            Dynamic::SFZ => "sfz",
            Dynamic::SFF => "sff",
            Dynamic::SFFZ => "sffz",
            Dynamic::SFZP => "sfzp",
            Dynamic::RF => "rf",
            Dynamic::RFZ => "rfz",
            Dynamic::FZ => "fz",
            Dynamic::N => "n",
            Dynamic::Other(text) => text,
        }
    }

    /// Inverse of [`Dynamic::name`]; anything else is `Other`.
    pub fn from_name(name: &str) -> Dynamic {
        Self::MARKINGS
            .into_iter()
            .find(|dynamic| dynamic.name() == name)
            .unwrap_or_else(|| Dynamic::Other(name.to_string()))
    }
}

#[derive(Serialize, Deserialize, Copy, Clone, Debug)]
pub struct Slur {
    pub slur_id: u8,
    pub kind: SlurKind,
}

#[derive(Serialize, Deserialize, Copy, Clone, PartialEq, Eq, Debug)]
pub enum SlurKind {
    Start,
    End,
    /// One slur ends on this beat and the next one starts on it. The
    /// beat's `slur_id` names both: the new slur takes over the ending
    /// one's id.
    EndStart,
}

/// Binds a beat to a specific syllable in a LyricLine.
#[derive(Serialize, Deserialize, Copy, Clone, Debug, PartialEq, Eq)]
pub struct LyricAnchor {
    pub lyric_line_id: LyricLineId,
    pub syllable_index: u16, // index into LyricLine.syllables
}

/// [`Beat::lyrics`] from a save: a list, or (format 3 and older, as
/// `lyric`) a single anchor or `null`. A binary save is always the list.
fn one_or_many_anchors<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<LyricAnchor>, D::Error> {
    if !deserializer.is_human_readable() {
        return Vec::deserialize(deserializer);
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        Many(Vec<LyricAnchor>),
        One(Option<LyricAnchor>),
    }
    Ok(match OneOrMany::deserialize(deserializer)? {
        OneOrMany::Many(anchors) => anchors,
        OneOrMany::One(anchor) => anchor.into_iter().collect(),
    })
}

// ---------------------------------------------------------------------------
// Beams
// ---------------------------------------------------------------------------

/// Explicit beam segment for one beam level on this beat.
///
/// Level 1 spans eighth notes, level 2 sixteenth notes, etc.
/// `ForwardHook` and `BackwardHook` represent partial beams (e.g. on dotted rhythms).
#[derive(Serialize, Deserialize, Copy, Clone, Debug)]
pub struct Beam {
    /// Beam level, 1-based (1 = outermost / thickest beam).
    pub level: u8,
    pub kind: BeamKind,
}

#[derive(Serialize, Deserialize, Copy, Clone, PartialEq, Eq, Debug)]
pub enum BeamKind {
    Begin,
    Continue,
    End,
    ForwardHook,
    BackwardHook,
}
