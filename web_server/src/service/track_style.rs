//! How a track is played (the stored shares are
//! `store::index::record::PlayingStyle`): single notes, chords, arpeggios,
//! and a fingerstyle thumb bass under higher notes.
//!
//! - A beat is *played* when a note starts on it (not a rest, an unpitched
//!   note or the end of a tie). Each voice's beats count on their own.
//! - **Chord**: a played beat with 3+ different pitches. Two notes (a power
//!   chord, a double stop) are neither a chord nor a single note.
//! - **Arpeggio**: a chord marked as rolled, or 3+ consecutive single-note
//!   beats of one voice in one bar, each on its own string (each its own
//!   pitch without tab), each shorter than a quarter note or let ring,
//!   together spelling a chord. Those single notes count as arpeggio, not
//!   as single notes.
//! - **Thumb bass** (6+ string tracks that aren't a bass): a bar where notes
//!   on the 3 lowest strings start on the beat at least twice, alone or
//!   with one higher note, and the higher strings play between those beats
//!   or together with a bass note. Bass strings are told by their open
//!   pitch (note pitch minus fret), positions by summing durations, so the
//!   GP6–7 imports (strings numbered from the bottom, every `tick_offset`
//!   0) give the same answer as GP3–5.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use guitarpro::model::optimized::beat::Beat;
use guitarpro::model::optimized::global::Score;
use guitarpro::model::optimized::note::{ArpeggiateKind, Note, TechniqueKind, TieType};
use guitarpro::model::optimized::timeline::MeasureDef;
use guitarpro::model::optimized::track::Track;

use crate::service::index::family::instrument_family;
use crate::service::track_info::instrument_facts;
pub use crate::store::index::record::PlayingStyle;

/// Fewest notes of a broken chord.
const MIN_ARPEGGIO_NOTES: usize = 3;
/// Bass notes on the beat a bar needs to have a thumb bass.
const MIN_THUMB_BEATS: usize = 2;
/// Strings counted as the bass ones, from the lowest.
const BASS_STRINGS: u8 = 3;
/// Chords a broken chord may spell, as intervals from the root.
const CHORD_SHAPES: &[&[u8]] = &[
    &[0, 4, 7],     // major
    &[0, 3, 7],     // minor
    &[0, 3, 6],     // diminished
    &[0, 4, 8],     // augmented
    &[0, 2, 7],     // sus2
    &[0, 5, 7],     // sus4
    &[0, 4, 7, 10], // dominant 7th
    &[0, 4, 7, 11], // major 7th
    &[0, 3, 7, 10], // minor 7th
    &[0, 3, 6, 10], // half-diminished
];

/// What the analysis needs to know of the instrument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StyleContext {
    pub is_percussion: bool,
    /// 0 when not stringed.
    pub string_count: u8,
    /// The open pitch (MIDI) of the third-lowest string: a note whose
    /// string is tuned this low or lower is a bass note. Told from pitches,
    /// not string numbers, which count from the top in GP3–5 and from the
    /// bottom in GP6–7.
    pub bass_limit: i32,
    /// A bass guitar (no thumb bass to look for).
    pub is_bass: bool,
}

/// The open pitch of the string a note is played on (its own pitch without
/// a fret).
fn open_pitch(note: &Note, midi: i32) -> i32 {
    midi - note.fret.map_or(0, i32::from)
}

/// A note that starts here: pitched, not a rest, not tied over.
fn attack(note: &Note) -> Option<i32> {
    if note.gp_is_rest || matches!(note.tie, Some(TieType::End | TieType::Continue)) {
        return None;
    }
    note.pitch.map(|pitch| pitch.midi())
}

fn attacks(beat: &Beat) -> Vec<&Note> {
    if beat.gp_empty {
        return Vec::new();
    }
    beat.notes
        .iter()
        .filter(|note| attack(note).is_some())
        .collect()
}

fn distinct_pitches(notes: &[&Note]) -> usize {
    notes
        .iter()
        .filter_map(|note| attack(note))
        .collect::<HashSet<_>>()
        .len()
}

/// Whether the pitch classes spell one of [`CHORD_SHAPES`] (or part of a
/// 7th chord with its triad), rooted on one of them.
pub fn spells_chord(pitch_classes: &BTreeSet<u8>) -> bool {
    if pitch_classes.len() < 3 {
        return false;
    }
    pitch_classes.iter().any(|root| {
        let intervals: BTreeSet<u8> = pitch_classes
            .iter()
            .map(|class| (class + 12 - root) % 12)
            .collect();
        CHORD_SHAPES
            .iter()
            .any(|shape| intervals.iter().all(|interval| shape.contains(interval)))
    })
}

/// One single-note beat of a voice: its pitch and string.
#[derive(Debug, Clone, Copy)]
struct Single {
    midi: i32,
    string: Option<u8>,
    /// Shorter than a quarter note, or let ring: may be part of an arpeggio
    /// (a slow line crossing the strings is a melody).
    flowing: bool,
}

/// Which of `run` (consecutive single notes) are part of a broken chord:
/// windows of 3+ flowing notes on distinct strings (pitches without a
/// string) spelling a chord, taken greedily from the left, each as long as
/// it can.
fn broken_chords(run: &[Single]) -> Vec<bool> {
    let mut marked = vec![false; run.len()];
    let mut start = 0;
    while start < run.len() {
        let mut best_end = None;
        let mut strings: HashSet<(bool, i32)> = HashSet::new();
        let mut classes: BTreeSet<u8> = BTreeSet::new();
        for (end, single) in run.iter().enumerate().skip(start) {
            let key = match single.string {
                Some(string) => (true, i32::from(string)),
                None => (false, single.midi),
            };
            if !single.flowing || !strings.insert(key) {
                break;
            }
            classes.insert(u8::try_from(single.midi.rem_euclid(12)).unwrap_or(0));
            if classes.len() > 4 {
                break;
            }
            if end + 1 - start >= MIN_ARPEGGIO_NOTES && spells_chord(&classes) {
                best_end = Some(end + 1);
            }
        }
        match best_end {
            Some(end) => {
                marked[start..end].fill(true);
                start = end;
            }
            None => start += 1,
        }
    }
    marked
}

/// Ticks of one beat of `def`'s time signature: a dotted quarter in 6/8,
/// 9/8, 12/8; else one denominator note.
fn beat_ticks(numerator: u8, denominator: u8, quarter: u16) -> u32 {
    let quarter = u32::from(quarter.max(1));
    let unit = quarter * 4 / u32::from(denominator.max(1));
    if denominator == 8 && numerator.is_multiple_of(3) && numerator > 3 {
        unit * 3
    } else {
        unit.max(1)
    }
}

/// Whether a bar has a thumb bass (see the module doc), from whether each
/// of its notes is a bass note, by start tick (all voices).
fn thumb_bass_bar(onsets: &BTreeMap<u32, Vec<bool>>, beat: u32) -> bool {
    // Higher notes between the bass beats or pinched with a bass note: a
    // single line wandering across the strings on the beat isn't one.
    let has_treble = onsets
        .iter()
        .any(|(tick, notes)| notes.contains(&false) && (tick % beat != 0 || notes.contains(&true)));
    let bass_beats = onsets
        .iter()
        .filter(|(tick, notes)| *tick % beat == 0 && notes.len() <= 2 && notes.contains(&true))
        .count();
    has_treble && bass_beats >= MIN_THUMB_BEATS
}

/// Count a run of single notes as arpeggio or single notes, and empty it.
fn flush(run: &mut Vec<Single>, singles: &mut usize, arpeggios: &mut usize) {
    let in_arpeggio = broken_chords(run).iter().filter(|marked| **marked).count();
    *arpeggios += in_arpeggio;
    *singles += run.len() - in_arpeggio;
    run.clear();
}

fn share(count: usize, total: usize) -> f32 {
    if total == 0 {
        0.0
    } else {
        (count as f64 / total as f64) as f32
    }
}

/// The playing style of `track` of `score`, its instrument telling what to
/// look for.
pub fn track_style(score: &Score, track: &Track) -> Option<PlayingStyle> {
    let facts = instrument_facts(score, track);
    let program = score
        .instruments
        .get(usize::from(track.instrument.0))
        .map_or(0, |instrument| instrument.midi_program);
    let mut tuning = facts.tuning.clone();
    tuning.sort_unstable();
    let context = StyleContext {
        is_percussion: facts.is_percussion,
        string_count: facts.string_count,
        bass_limit: tuning
            .get(usize::from(BASS_STRINGS) - 1)
            .map_or(i32::MIN, |pitch| i32::from(*pitch)),
        is_bass: instrument_family(program, facts.is_percussion) == "Bass",
    };
    playing_style(track, &score.timeline, context)
}

/// `track`'s playing style; `None` for drums and a track without a note.
pub fn playing_style(
    track: &Track,
    timeline: &[MeasureDef],
    context: StyleContext,
) -> Option<PlayingStyle> {
    if context.is_percussion {
        return None;
    }
    let look_for_thumb = context.string_count >= 6 && !context.is_bass;
    let (mut played, mut singles, mut chords, mut arpeggios) = (0usize, 0usize, 0usize, 0usize);
    let (mut played_bars, mut thumb_bars) = (0usize, 0usize);
    let mut time = (4u8, 4u8);

    for (index, measure) in &track.measures {
        let def = timeline.get(usize::from(index.0));
        if let Some(signature) = def.and_then(|def| def.time_signature.as_ref()) {
            time = (signature.numerator, signature.denominator);
        }
        let quarter = def.map_or(960, |def| def.tick_resolution);
        let mut onsets: BTreeMap<u32, Vec<bool>> = BTreeMap::new();
        let mut bar_played = false;

        let mut voice_ids: Vec<&u8> = measure.voices.keys().collect();
        voice_ids.sort_unstable();
        for voice_id in voice_ids {
            let Some(voice) = measure.voices.get(voice_id) else {
                continue;
            };
            // Consecutive single-note beats of this voice, flushed at any
            // other beat.
            let mut run: Vec<Single> = Vec::new();
            // Where the next beat starts, from the durations so far: some
            // imports leave every `tick_offset` at 0.
            let mut cursor: u32 = 0;
            for beat in &voice.beats {
                let start = beat.tick_offset.max(cursor);
                cursor = start + beat.duration.ticks(u32::from(quarter));
                let notes = attacks(beat);
                if notes.is_empty() {
                    flush(&mut run, &mut singles, &mut arpeggios);
                    continue;
                }
                played += 1;
                bar_played = true;
                if look_for_thumb {
                    let onset = onsets.entry(start).or_default();
                    onset.extend(notes.iter().filter_map(|note| {
                        attack(note).map(|midi| open_pitch(note, midi) <= context.bass_limit)
                    }));
                }
                match distinct_pitches(&notes) {
                    1 => run.push(Single {
                        midi: notes.iter().find_map(|note| attack(note)).unwrap_or(0),
                        string: notes[0].string,
                        flowing: beat.duration.ticks(u32::from(quarter)) < u32::from(quarter)
                            || notes.iter().any(|note| {
                                note.techniques
                                    .iter()
                                    .any(|technique| technique.kind == TechniqueKind::LetRing)
                            }),
                    }),
                    count => {
                        flush(&mut run, &mut singles, &mut arpeggios);
                        if count >= 3 {
                            chords += 1;
                            if notes.iter().any(|note| {
                                matches!(note.arpeggiate, Some(ArpeggiateKind::Arpeggiate(_)))
                            }) {
                                arpeggios += 1;
                            }
                        }
                    }
                }
            }
            flush(&mut run, &mut singles, &mut arpeggios);
        }

        if bar_played {
            played_bars += 1;
            let beat = beat_ticks(time.0, time.1, quarter);
            if look_for_thumb && thumb_bass_bar(&onsets, beat) {
                thumb_bars += 1;
            }
        }
    }

    (played > 0).then(|| PlayingStyle {
        single: share(singles, played),
        chords: share(chords, played),
        arpeggios: share(arpeggios, played),
        thumb_bass: share(thumb_bars, played_bars),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use guitarpro::model::optimized::global::{InstrumentId, TrackId};
    use guitarpro::model::optimized::track::MeasureData;
    use serde_json::{Value, json};

    const STEPS: [&str; 7] = ["C", "D", "E", "F", "G", "A", "B"];

    /// A note: `name` like "E4" or "F#3", on `string` (1 = highest).
    fn note(name: &str, string: Option<u8>) -> Value {
        let mut chars = name.chars();
        let step = chars
            .next()
            .map(|step| step.to_string())
            .unwrap_or_default();
        assert!(STEPS.contains(&step.as_str()), "{name}");
        let rest: String = chars.collect();
        let (alter, octave) = match rest.strip_prefix('#') {
            Some(octave) => (1, octave),
            None => (0, rest.as_str()),
        };
        json!({
            "pitch": {"step": step, "alter": alter, "octave": octave.parse::<u8>().expect("octave")},
            "string": string, "fret": null, "tie": null,
            "techniques": [], "ornaments": [], "articulations": [],
            "left_finger": null, "right_finger": null, "notehead": null,
            "stem": null, "accidental": null, "arpeggiate": null,
            "display_pitch": null, "gp_is_rest": false
        })
    }

    /// [`note`] with its fret.
    fn fretted(name: &str, string: u8, fret: u8) -> Value {
        let mut fretted = note(name, Some(string));
        fretted["fret"] = json!(fret);
        fretted
    }

    fn beat(tick: u32, notes: Vec<Value>) -> Value {
        beat_of(tick, "Eighth", notes)
    }

    fn beat_of(tick: u32, base: &str, notes: Vec<Value>) -> Value {
        json!({
            "tick_offset": tick,
            "duration": {"base": base, "dots": 0, "tuplet": null},
            "notes": notes, "events": [], "dynamic": null, "slur": null,
            "lyrics": [], "beam_group": null, "tuplet": null, "beams": [],
            "grace_notes": [], "cue": false, "chord": null, "gp_empty": false
        })
    }

    fn measure(index: u16, voices: Vec<Vec<Value>>) -> MeasureData {
        let voices: serde_json::Map<String, Value> = voices
            .into_iter()
            .enumerate()
            .map(|(id, beats)| (id.to_string(), json!({"voice_id": id, "beats": beats})))
            .collect();
        serde_json::from_value(json!({
            "measure_index": index, "track_id": 0, "repeat": null, "voices": voices,
        }))
        .expect("a measure")
    }

    fn track(measures: Vec<MeasureData>) -> Track {
        Track {
            id: TrackId(0),
            name: String::new(),
            instrument: InstrumentId(0),
            staves: Vec::new(),
            measures: measures
                .into_iter()
                .map(|measure| (measure.measure_index, measure))
                .collect(),
            gp_diagrams: Vec::new(),
        }
    }

    const GUITAR: StyleContext = StyleContext {
        is_percussion: false,
        string_count: 6,
        // Standard tuning: E2 A2 D3 are the bass strings.
        bass_limit: 50,
        is_bass: false,
    };

    /// Eighth notes at 960 a quarter.
    fn ticks(eighth: u32) -> u32 {
        eighth * 480
    }

    fn style(measures: Vec<MeasureData>, context: StyleContext) -> PlayingStyle {
        playing_style(&track(measures), &[], context).expect("played")
    }

    #[test]
    fn chord_shapes_are_recognised_in_any_inversion() {
        let set = |classes: &[u8]| classes.iter().copied().collect::<BTreeSet<u8>>();
        assert!(spells_chord(&set(&[0, 4, 7])), "C");
        assert!(spells_chord(&set(&[4, 7, 0])), "C/E");
        assert!(spells_chord(&set(&[9, 0, 4])), "Am");
        assert!(spells_chord(&set(&[7, 11, 2, 5])), "G7");
        assert!(spells_chord(&set(&[2, 7, 9])), "Dsus4");
        assert!(!spells_chord(&set(&[0, 2, 4])), "a scale run");
        assert!(!spells_chord(&set(&[0, 7])), "two notes");
    }

    #[test]
    fn single_notes_chords_and_double_stops() {
        let shares = style(
            vec![measure(
                0,
                vec![vec![
                    beat(ticks(0), vec![note("C4", Some(2))]),
                    beat(ticks(1), vec![note("D4", Some(2))]),
                    beat(ticks(2), vec![note("E3", Some(4)), note("B3", Some(3))]),
                    beat(
                        ticks(3),
                        vec![
                            note("C3", Some(5)),
                            note("E3", Some(4)),
                            note("G3", Some(3)),
                        ],
                    ),
                ]],
            )],
            GUITAR,
        );
        assert_eq!(shares.single, 0.5);
        assert_eq!(shares.chords, 0.25);
        assert_eq!(shares.arpeggios, 0.0);
        assert_eq!(shares.thumb_bass, 0.0);
    }

    #[test]
    fn broken_chords_count_as_arpeggios() {
        // C E G C on four strings, then a scale run D E F.
        let shares = style(
            vec![measure(
                0,
                vec![vec![
                    beat(ticks(0), vec![note("C3", Some(5))]),
                    beat(ticks(1), vec![note("E3", Some(4))]),
                    beat(ticks(2), vec![note("G3", Some(3))]),
                    beat(ticks(3), vec![note("C4", Some(2))]),
                    beat(ticks(4), vec![note("D4", Some(2))]),
                    beat(ticks(5), vec![note("E4", Some(1))]),
                    beat(ticks(6), vec![note("F4", Some(1))]),
                ]],
            )],
            GUITAR,
        );
        assert!((shares.arpeggios - 4.0 / 7.0).abs() < 1e-6, "{shares:?}");
        assert!((shares.single - 3.0 / 7.0).abs() < 1e-6, "{shares:?}");
    }

    #[test]
    fn slow_notes_are_an_arpeggio_only_when_let_ring() {
        let bar = |ring: bool| {
            let notes: Vec<Value> = [("C3", 5), ("E3", 4), ("G3", 3)]
                .into_iter()
                .map(|(name, string)| {
                    let mut played = note(name, Some(string));
                    if ring {
                        played["techniques"] = json!([{"kind": "LetRing", "params": "None"}]);
                    }
                    beat_of(0, "Quarter", vec![played])
                })
                .collect();
            measure(0, vec![notes])
        };
        assert_eq!(style(vec![bar(false)], GUITAR).arpeggios, 0.0, "a melody");
        assert_eq!(style(vec![bar(true)], GUITAR).arpeggios, 1.0, "let ring");
    }

    #[test]
    fn notes_on_one_string_are_not_an_arpeggio() {
        let shares = style(
            vec![measure(
                0,
                vec![vec![
                    beat(ticks(0), vec![note("C4", Some(2))]),
                    beat(ticks(1), vec![note("E4", Some(2))]),
                    beat(ticks(2), vec![note("G4", Some(2))]),
                ]],
            )],
            GUITAR,
        );
        assert_eq!((shares.single, shares.arpeggios), (1.0, 0.0));
    }

    #[test]
    fn without_tab_distinct_pitches_make_the_arpeggio() {
        let piano = StyleContext {
            string_count: 0,
            ..GUITAR
        };
        let shares = style(
            vec![measure(
                0,
                vec![vec![
                    beat(ticks(0), vec![note("A3", None)]),
                    beat(ticks(1), vec![note("C4", None)]),
                    beat(ticks(2), vec![note("E4", None)]),
                ]],
            )],
            piano,
        );
        assert_eq!(shares.arpeggios, 1.0);
    }

    #[test]
    fn a_rolled_chord_is_a_chord_and_an_arpeggio() {
        let mut rolled = note("G3", Some(3));
        rolled["arpeggiate"] = json!({"Arpeggiate": null});
        let shares = style(
            vec![measure(
                0,
                vec![vec![beat(
                    0,
                    vec![note("C3", Some(5)), note("E3", Some(4)), rolled],
                )]],
            )],
            GUITAR,
        );
        assert_eq!((shares.chords, shares.arpeggios), (1.0, 1.0));
    }

    /// Travis picking: bass on strings 6/4 on each beat (voice 2), melody on
    /// string 1–2 off the beat (voice 1).
    fn travis_bar(index: u16) -> MeasureData {
        measure(
            index,
            vec![
                vec![
                    beat(ticks(1), vec![note("E4", Some(1))]),
                    beat(ticks(3), vec![note("C4", Some(2))]),
                    beat(ticks(5), vec![note("E4", Some(1))]),
                    beat(ticks(7), vec![note("D4", Some(2))]),
                ],
                vec![
                    beat(ticks(0), vec![note("C3", Some(5))]),
                    beat(ticks(2), vec![note("G3", Some(4)), note("G4", Some(1))]),
                    beat(ticks(4), vec![note("C3", Some(5))]),
                    beat(ticks(6), vec![note("G3", Some(4))]),
                ],
            ],
        )
    }

    #[test]
    fn a_thumb_bass_under_a_melody_is_found() {
        let strummed = measure(
            1,
            vec![vec![
                beat(
                    0,
                    vec![
                        note("E2", Some(6)),
                        note("B2", Some(5)),
                        note("E3", Some(4)),
                        note("G#3", Some(3)),
                    ],
                ),
                beat(
                    ticks(2),
                    vec![
                        note("E2", Some(6)),
                        note("B2", Some(5)),
                        note("E3", Some(4)),
                        note("G#3", Some(3)),
                    ],
                ),
            ]],
        );
        let shares = style(vec![travis_bar(0), strummed], GUITAR);
        assert_eq!(
            shares.thumb_bass, 0.5,
            "the strummed bar isn't one: {shares:?}"
        );
        // A bass guitar and a 4-string track aren't looked at.
        let bass = StyleContext {
            is_bass: true,
            ..GUITAR
        };
        assert_eq!(style(vec![travis_bar(0)], bass).thumb_bass, 0.0);
        let ukulele = StyleContext {
            string_count: 4,
            ..GUITAR
        };
        assert_eq!(style(vec![travis_bar(0)], ukulele).thumb_bass, 0.0);
    }

    #[test]
    fn positions_and_bass_strings_hold_without_offsets_or_top_down_strings() {
        // As GP7 imports come: every tick_offset 0, string 1 the lowest.
        // Bass (quarters): C3 at the 3rd fret of the A string (2), G2 at the
        // 3rd fret of the low E (1); melody (eighths) off the beat on the B
        // and high E strings (5 and 6), each after an empty eighth.
        let bar = measure(
            0,
            vec![
                vec![
                    beat_of(0, "Eighth", vec![]),
                    beat_of(0, "Eighth", vec![fretted("E4", 6, 0)]),
                    beat_of(0, "Eighth", vec![]),
                    beat_of(0, "Eighth", vec![fretted("C4", 5, 1)]),
                ],
                vec![
                    beat_of(0, "Quarter", vec![fretted("C3", 2, 3)]),
                    beat_of(0, "Quarter", vec![fretted("G2", 1, 3)]),
                ],
            ],
        );
        assert_eq!(style(vec![bar], GUITAR).thumb_bass, 1.0);
        // The same notes stacked on one onset are not a thumb bass.
        let stacked = measure(
            0,
            vec![vec![
                beat_of(0, "Quarter", vec![fretted("C3", 2, 3), fretted("E4", 6, 0)]),
                beat_of(
                    0,
                    "Quarter",
                    vec![
                        fretted("G2", 1, 3),
                        fretted("C4", 5, 1),
                        fretted("E4", 6, 0),
                    ],
                ),
            ]],
        );
        assert_eq!(style(vec![stacked], GUITAR).thumb_bass, 0.0);
    }

    #[test]
    fn a_single_line_across_the_strings_is_no_thumb_bass() {
        // D4 F3 B2 G3 in quarters: bass strings on beats 2 and 3, but the
        // higher notes only on the beat, never with the bass.
        let line = measure(
            0,
            vec![vec![
                beat_of(0, "Quarter", vec![fretted("D4", 3, 7)]),
                beat_of(0, "Quarter", vec![fretted("F3", 4, 3)]),
                beat_of(0, "Quarter", vec![fretted("B2", 5, 2)]),
                beat_of(0, "Quarter", vec![fretted("G3", 3, 0)]),
            ]],
        );
        assert_eq!(style(vec![line], GUITAR).thumb_bass, 0.0);
    }

    #[test]
    fn a_bass_alone_is_no_thumb_bass() {
        let bass_only = measure(
            0,
            vec![vec![
                beat(0, vec![note("E2", Some(6))]),
                beat(ticks(2), vec![note("A2", Some(5))]),
            ]],
        );
        assert_eq!(style(vec![bass_only], GUITAR).thumb_bass, 0.0);
    }

    #[test]
    fn compound_time_beats_are_dotted_quarters() {
        assert_eq!(beat_ticks(6, 8, 960), 1440);
        assert_eq!(beat_ticks(3, 8, 960), 480);
        assert_eq!(beat_ticks(4, 4, 960), 960);
        assert_eq!(beat_ticks(2, 2, 960), 1920);
        assert_eq!(beat_ticks(4, 0, 0), 4);
    }

    #[test]
    fn drums_and_silent_tracks_have_no_style() {
        let drums = StyleContext {
            is_percussion: true,
            ..GUITAR
        };
        let bar = || measure(0, vec![vec![beat(0, vec![note("C4", Some(1))])]]);
        assert_eq!(playing_style(&track(vec![bar()]), &[], drums), None);
        let silent = measure(0, vec![vec![beat(0, vec![])]]);
        assert_eq!(playing_style(&track(vec![silent]), &[], GUITAR), None);
    }
}
