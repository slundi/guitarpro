//! Left-hand finger assignment for guitar tablature.
//!
//! Suggests which finger (index = 1, middle = 2, ring = 3, pinky = 4) to use
//! for each fretted note in a sequence of measures.
//!
//! ## Algorithm
//!
//! **Per beat** (chord event = all notes starting at the same tick, across
//! voices; a beat's tick comes from the durations before it, as some imports
//! leave every `tick_offset` at 0 — see [`Voice::beat_starts`]):
//! 1. Filter open strings (fret = 0) — they need no left-hand finger.
//! 2. Detect a barre: if ≥ 2 notes share the **minimum** fret of the chord,
//!    the index finger lays flat across those strings.
//! 3. Determine the hand **position** = fret covered by the index finger
//!    (= minimum fret of the chord, which is also the barre fret when present).
//! 4. **Position stability**: if the previous position still accommodates every
//!    fretted note in the current chord (all frets in `[prev, prev+3]`), stay
//!    there rather than shifting.
//! 5. **Assign fingers** positionally: `finger = fret − position + 1` (clamped
//!    to 1–4).  When two non-barre notes land on the same fret (e.g. two
//!    strings fingered at fret 3), each gets a successive finger number so both
//!    remain physically reachable.
//! 6. The first note of a beat that begins a new position carries
//!    `position_shift = true`.
//!
//! **Look-ahead** (applied after the forward pass):
//! For each measure boundary, if the last beat of measure M can be played at
//! the opening position of measure M+1 without violating the span constraint,
//! retarget it.  Because positions are stored and reused for the
//! `position_shift` calculation, this also automatically clears the spurious
//! shift that would otherwise appear on the first beat of M+1.

use std::collections::{BTreeMap, HashMap};

pub use crate::model::optimized::global::StringOrder;
use crate::model::optimized::{
    beat::Voice, global::MeasureIndex, timeline::MeasureDef, track::MeasureData,
};

/// Ticks per quarter note of [`FingerAssignment::onset`]: Guitar Pro's and
/// alphaTab's resolution, whatever the score's own.
pub const ONSET_TICKS_PER_QUARTER: u32 = 960;

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

/// Structural role of a finger in a chord.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FingerRole {
    /// Normal single-string placement.
    Single,
    /// Index finger barring the lowest fret across multiple strings (first string listed).
    BarreAnchor,
    /// Additional string covered by the same barre.
    BarreMember,
}

/// A suggested finger placement for one fretted note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FingerAssignment {
    /// Where the note starts, in ticks from the bar start at
    /// [`ONSET_TICKS_PER_QUARTER`]: with the string and fret, it tells a
    /// note from the same one played again in the bar.
    pub onset: u32,
    /// 1-based string number (matches `Note::string`, so counted from the
    /// top in GP3–5 imports and from the bottom in GP6–7 ones).
    pub string: i8,
    /// Fret number (always ≥ 1; open strings are not included).
    pub fret: i16,
    /// Suggested finger: 1 = index, 2 = middle, 3 = ring, 4 = pinky.
    pub finger: u8,
    pub role: FingerRole,
    /// `true` when this note is the first note after a hand-position shift.
    pub position_shift: bool,
}

/// Suggest left-hand fingering for a window of measures.
///
/// `measures` may contain any number of measures; the algorithm processes them
/// all left-to-right and applies look-ahead at each measure boundary.
/// Pass the current measure **plus one look-ahead** measure to let the last
/// beat of each measure anticipate the next phrase.
///
/// `timeline` gives each measure's tick resolution (looked up by
/// `measure_index`; 960 per quarter when missing). Only notes that carry
/// `string` + `fret` are fingered; pitch-only notes are skipped.
///
/// `order` is how the track numbers its strings
/// ([`InstrumentKind::string_order`](crate::model::optimized::global::InstrumentKind::string_order)):
/// notes on one fret get their fingers from the lowest string up, whichever
/// way the file counts. The assignments keep the file's numbers.
///
/// Returns one `Vec<FingerAssignment>` per input measure (empty Vecs for
/// measures that have no fretted notes).
pub fn suggest_fingering(
    measures: &[&MeasureData],
    timeline: &[MeasureDef],
    order: StringOrder,
) -> Vec<Vec<FingerAssignment>> {
    if measures.is_empty() {
        return Vec::new();
    }

    // --- Collect chord events -------------------------------------------------
    // A ChordEvent groups all simultaneously-played fretted notes across voices.
    struct ChordEvent {
        measure_idx: usize,
        onset: u32,
        notes: Vec<TabNote>, // sorted by (fret, string), fret ≥ 1
    }

    let mut events: Vec<ChordEvent> = Vec::new();
    for (m_idx, measure) in measures.iter().enumerate() {
        for (onset, chord) in collect_chord_events(measure, timeline, order) {
            if !chord.is_empty() {
                events.push(ChordEvent {
                    measure_idx: m_idx,
                    onset,
                    notes: chord,
                });
            }
        }
    }

    if events.is_empty() {
        return vec![Vec::new(); measures.len()];
    }

    // --- Forward pass: compute hand positions ---------------------------------
    // Separating position computation from assignment lets the look-ahead pass
    // edit positions in-place; the `position_shift` flags then come out
    // automatically correct when we build assignments.
    let mut positions: Vec<i16> = Vec::with_capacity(events.len());
    let mut prev_pos: Option<i16> = None;

    for event in &events {
        let nat = natural_position(&event.notes);
        let pos = match prev_pos {
            // Stay in the current position if the whole chord fits.
            Some(p) if can_play_at(&event.notes, p) => p,
            _ => nat,
        };
        positions.push(pos);
        prev_pos = Some(pos);
    }

    // --- Look-ahead pass -----------------------------------------------------
    // For each measure boundary m → m+1, try to retarget the last beat of m
    // to the opening position of m+1.  Updating `positions` in-place means
    // the shift recalculation below becomes automatically correct.
    for m in 0..measures.len().saturating_sub(1) {
        let last_idx = events.iter().rposition(|e| e.measure_idx == m);
        let first_next_idx = events.iter().position(|e| e.measure_idx == m + 1);

        if let (Some(li), Some(fi)) = (last_idx, first_next_idx) {
            let next_pos = positions[fi];
            if positions[li] != next_pos && can_play_at(&events[li].notes, next_pos) {
                positions[li] = next_pos;
            }
        }
    }

    // --- Build assignments ---------------------------------------------------
    let mut measure_results: Vec<Vec<FingerAssignment>> = vec![Vec::new(); measures.len()];

    for (i, event) in events.iter().enumerate() {
        let pos = positions[i];
        let shifted = i > 0 && positions[i - 1] != pos;
        let assignments = build_assignments(&event.notes, event.onset, pos, shifted);
        measure_results[event.measure_idx].extend(assignments);
    }

    measure_results
}

// ---------------------------------------------------------------------------
// Internal types and helpers
// ---------------------------------------------------------------------------

/// A fretted note reduced to the coordinates needed for fingering.
#[derive(Clone)]
struct TabNote {
    /// 1 = the lowest string.
    string: u8,
    /// Its number in the file (`Note::string`).
    written: u8,
    fret: u8, // ≥ 1 (open strings filtered out before construction)
}

/// Where each beat of `voice` (of the bar at `measure`) starts, as
/// [`FingerAssignment::onset`] gives it: ticks from the bar start at
/// [`ONSET_TICKS_PER_QUARTER`], from [`Voice::beat_starts`] at the bar's
/// resolution (960 when `timeline` doesn't have it).
pub fn voice_onsets(voice: &Voice, measure: MeasureIndex, timeline: &[MeasureDef]) -> Vec<u32> {
    let quarter = timeline
        .get(usize::from(measure.0))
        .map(|def| u32::from(def.tick_resolution))
        .filter(|resolution| *resolution > 0)
        .unwrap_or(ONSET_TICKS_PER_QUARTER);
    voice
        .beat_starts(quarter)
        .into_iter()
        .map(|start| {
            let onset = u64::from(start) * u64::from(ONSET_TICKS_PER_QUARTER) / u64::from(quarter);
            u32::try_from(onset).unwrap_or(u32::MAX)
        })
        .collect()
}

/// Collect all chord events (groups of simultaneously-played fretted notes)
/// from one measure, with their onset ([`voice_onsets`]), ordered by onset.
/// `order` is how its notes number their strings.
fn collect_chord_events(
    measure: &MeasureData,
    timeline: &[MeasureDef],
    order: StringOrder,
) -> Vec<(u32, Vec<TabNote>)> {
    let mut by_tick: BTreeMap<u32, Vec<TabNote>> = BTreeMap::new();

    for voice in measure.voices.values() {
        let onsets = voice_onsets(voice, measure.measure_index, timeline);
        for (beat, onset) in voice.beats.iter().zip(onsets) {
            // Grace notes get no finger, whether a beat of their own (GP6–7)
            // or an effect on the main note (GP3–5, the main note fingered).
            if beat.gp_empty || beat.gp_rest || beat.is_grace_beat() {
                continue;
            }
            let slot = by_tick.entry(onset).or_default();
            for note in &beat.notes {
                if note.gp_is_rest {
                    continue;
                }
                if let (Some(written), Some(fret)) = (note.string, note.fret)
                    && fret > 0
                    && !slot
                        .iter()
                        .any(|other: &TabNote| other.written == written && other.fret == fret)
                {
                    slot.push(TabNote {
                        string: order.from_lowest(written),
                        written,
                        fret,
                    });
                }
            }
        }
    }

    // Sort each chord by (fret, string from the lowest): notes on one fret
    // get their fingers from the lowest string up.
    by_tick
        .into_iter()
        .filter(|(_, notes)| !notes.is_empty())
        .map(|(onset, mut notes)| {
            notes.sort_by_key(|note| (note.fret, note.string));
            (onset, notes)
        })
        .collect()
}

/// Minimum fret of a chord (≥ 1), used as the natural hand position.
fn natural_position(notes: &[TabNote]) -> i16 {
    notes
        .iter()
        .map(|n| n.fret as i16)
        .min()
        .unwrap_or(1)
        .max(1)
}

/// Whether every note in `notes` can be played with the hand at `pos`
/// (all frets within the comfortable 4-fret span `[pos, pos+3]`).
fn can_play_at(notes: &[TabNote], pos: i16) -> bool {
    notes.iter().all(|n| {
        let f = n.fret as i16;
        f >= pos && f <= pos + 3
    })
}

/// Build `FingerAssignment`s for a single chord event.
///
/// `onset` is where the chord starts (see [`FingerAssignment::onset`]).
/// `position` is the fret the index finger sits on.
/// `shifted` is `true` when the position changed from the previous beat.
fn build_assignments(
    notes: &[TabNote],
    onset: u32,
    position: i16,
    shifted: bool,
) -> Vec<FingerAssignment> {
    // Barre: ≥ 2 notes share the position fret (= minimum fret).
    let at_pos_count = notes.iter().filter(|n| n.fret as i16 == position).count();
    let is_barre = at_pos_count >= 2;

    // Per-fret counters for same-fret non-barre notes (e.g. two strings at fret 3):
    // each successive note at the same fret gets the next finger number.
    let mut fret_extra: HashMap<u8, u8> = HashMap::new();
    let mut barre_anchor_done = false;
    let mut first = true;

    notes
        .iter()
        .map(|note| {
            let fret = note.fret as i16;
            let at_barre_fret = fret == position && is_barre;

            let (finger, role) = if at_barre_fret {
                let role = if barre_anchor_done {
                    FingerRole::BarreMember
                } else {
                    barre_anchor_done = true;
                    FingerRole::BarreAnchor
                };
                (1u8, role)
            } else {
                // Base finger from hand position; offset for multiple notes at same fret.
                let base = ((fret - position + 1) as u8).max(1);
                let extra = fret_extra.entry(note.fret).or_insert(0);
                let finger = (base + *extra).min(4);
                *extra += 1;
                (finger, FingerRole::Single)
            };

            let assignment = FingerAssignment {
                onset,
                string: note.written as i8,
                fret,
                finger,
                role,
                position_shift: first && shifted,
            };
            first = false;
            assignment
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    use crate::model::optimized::{
        beat::{Beat, Duration},
        global::{MeasureIndex, TrackId},
        note::{Note, NoteValue},
        track::{MeasureData, MeasureRepeat},
    };

    // -------------------------------------------------------------------------
    // Constructors
    // -------------------------------------------------------------------------

    fn tab_note(string: u8, fret: u8) -> Note {
        Note {
            pitch: None,
            string: Some(string),
            fret: Some(fret),
            tie: None,
            techniques: vec![],
            ornaments: vec![],
            articulations: vec![],
            left_finger: None,
            right_finger: None,
            fingerings: Vec::new(),
            notehead: None,
            stem: None,
            accidental: None,
            arpeggiate: None,
            display_pitch: None,
            gp_harmonic: None,
            gp_grace: None,
            gp_bend: None,
            gp_trill: None,
            gp_ghost: false,
            gp_duration_percent: 1.0,
            gp_swap_accidentals: false,
            gp_velocity: None,
            gp_note_type_raw: None,
            gp_is_rest: false,
            gp_ornament: None,
            gp_note_duration: None,
            gp_note_tuplet: None,
        }
    }

    fn beat_at_tick(tick: u32, notes: Vec<Note>) -> Beat {
        Beat {
            tick_offset: tick,
            duration: Duration {
                base: NoteValue::Quarter,
                dots: 0,
                tuplet: None,
            },
            notes,
            events: vec![],
            dynamic: None,
            slur: None,
            lyrics: Vec::new(),
            beam_group: None,
            tuplet: None,
            beams: vec![],
            grace_notes: vec![],
            cue: false,
            chord: None,
            fermata: false,
            gp_empty: false,
            gp_rest: false,
            gp_vibrato: false,
            gp_fade_in: false,
            gp_stroke: None,
            gp_pick_stroke: None,
            gp_beat_flags2: None,
            gp_break_secondary: None,
            gp_slap_effect: None,
            gp_rasgueado: false,
            gp_text: String::new(),
            gp_mix_table: None,
            gp_tremolo_bar: None,
            gp_chord: None,
            staff_texts: Vec::new(),
            tuplet_marks: Vec::new(),
        }
    }

    fn measure_with_voice(index: u16, beats: Vec<Beat>) -> MeasureData {
        use crate::model::optimized::beat::Voice;
        let mut voices = HashMap::new();
        voices.insert(0u8, Voice { voice_id: 0, beats });
        MeasureData {
            measure_index: MeasureIndex(index),
            track_id: TrackId(0),
            repeat: None,
            voices,
            barline_right: None,
            gp_line_break: 0,
            gp_simile_mark: None,
            clef: None,
        }
    }

    fn run(measures: &[&MeasureData]) -> Vec<Vec<FingerAssignment>> {
        suggest_fingering(measures, &[], StringOrder::FromLowest)
    }

    // -------------------------------------------------------------------------
    // Helpers
    // -------------------------------------------------------------------------

    fn find(assignments: &[FingerAssignment], string: i8, fret: i16) -> Option<&FingerAssignment> {
        assignments
            .iter()
            .find(|a| a.string == string && a.fret == fret)
    }

    // -------------------------------------------------------------------------
    // Tests: basic cases
    // -------------------------------------------------------------------------

    #[test]
    fn empty_measures_returns_empty() {
        assert!(run(&[]).is_empty());
    }

    #[test]
    fn measure_with_no_fretted_notes_returns_empty_vec() {
        // Only open strings (fret 0) — no finger assignments.
        let beat = beat_at_tick(0, vec![tab_note(1, 0), tab_note(2, 0)]);
        let m = measure_with_voice(0, vec![beat]);
        let result = run(&[&m]);
        assert_eq!(result.len(), 1);
        assert!(result[0].is_empty());
    }

    #[test]
    fn single_fretted_note_gets_index_finger() {
        // One note at fret 5 → position 5 → finger 1, no shift.
        let beat = beat_at_tick(0, vec![tab_note(3, 5)]);
        let m = measure_with_voice(0, vec![beat]);
        let result = run(&[&m]);
        let a = find(&result[0], 3, 5).unwrap();
        assert_eq!(a.finger, 1);
        assert_eq!(a.role, FingerRole::Single);
        assert!(!a.position_shift);
    }

    #[test]
    fn ascending_chord_gets_fingers_one_two_three() {
        // Notes at frets 5, 6, 7 → position 5 → fingers 1, 2, 3.
        let beat = beat_at_tick(0, vec![tab_note(4, 5), tab_note(3, 6), tab_note(2, 7)]);
        let m = measure_with_voice(0, vec![beat]);
        let result = run(&[&m]);
        assert_eq!(find(&result[0], 4, 5).unwrap().finger, 1);
        assert_eq!(find(&result[0], 3, 6).unwrap().finger, 2);
        assert_eq!(find(&result[0], 2, 7).unwrap().finger, 3);
    }

    // -------------------------------------------------------------------------
    // Tests: barre detection
    // -------------------------------------------------------------------------

    #[test]
    fn barre_chord_at_position() {
        // F-shape barre: fret 1 across strings 6,2,1; fret 2 string 3; fret 3 strings 5,4.
        let beat = beat_at_tick(
            0,
            vec![
                tab_note(6, 1),
                tab_note(5, 3),
                tab_note(4, 3),
                tab_note(3, 2),
                tab_note(2, 1),
                tab_note(1, 1),
            ],
        );
        let m = measure_with_voice(0, vec![beat]);
        let result = run(&[&m]);
        let assignments = &result[0];

        // All three notes at fret 1 should get finger 1.
        let f1_s6 = find(assignments, 6, 1).unwrap();
        let f1_s2 = find(assignments, 2, 1).unwrap();
        let f1_s1 = find(assignments, 1, 1).unwrap();
        assert_eq!(f1_s6.finger, 1);
        assert_eq!(f1_s2.finger, 1);
        assert_eq!(f1_s1.finger, 1);

        // Exactly one BarreAnchor among the three.
        let anchor_count = [f1_s6, f1_s2, f1_s1]
            .iter()
            .filter(|a| a.role == FingerRole::BarreAnchor)
            .count();
        let member_count = [f1_s6, f1_s2, f1_s1]
            .iter()
            .filter(|a| a.role == FingerRole::BarreMember)
            .count();
        assert_eq!(anchor_count, 1);
        assert_eq!(member_count, 2);

        // Fret 2 → finger 2.
        assert_eq!(find(assignments, 3, 2).unwrap().finger, 2);

        // Two notes at fret 3 → fingers 3 and 4.
        let fret3: Vec<_> = assignments.iter().filter(|a| a.fret == 3).collect();
        assert_eq!(fret3.len(), 2);
        let f3_fingers: Vec<u8> = {
            let mut v: Vec<u8> = fret3.iter().map(|a| a.finger).collect();
            v.sort();
            v
        };
        assert_eq!(f3_fingers, vec![3, 4]);
    }

    #[test]
    fn two_notes_at_minimum_fret_is_barre() {
        // Open-A style: strings 4,3,2 all at fret 2 (no notes below).
        let beat = beat_at_tick(0, vec![tab_note(4, 2), tab_note(3, 2), tab_note(2, 2)]);
        let m = measure_with_voice(0, vec![beat]);
        let result = run(&[&m]);
        let anchor_count = result[0]
            .iter()
            .filter(|a| a.role == FingerRole::BarreAnchor)
            .count();
        let member_count = result[0]
            .iter()
            .filter(|a| a.role == FingerRole::BarreMember)
            .count();
        assert_eq!(anchor_count, 1);
        assert_eq!(member_count, 2);
        assert!(result[0].iter().all(|a| a.finger == 1));
    }

    #[test]
    fn two_notes_at_non_minimum_fret_are_not_barre() {
        // One note at fret 1 (min), two at fret 2 — the pair at fret 2 must NOT
        // form a barre (barre only applies at the minimum fret).
        let beat = beat_at_tick(0, vec![tab_note(3, 1), tab_note(2, 2), tab_note(1, 2)]);
        let m = measure_with_voice(0, vec![beat]);
        let result = run(&[&m]);
        // No barre roles at all.
        assert!(result[0].iter().all(|a| a.role == FingerRole::Single));
        // Note at fret 1 → finger 1.
        assert_eq!(find(&result[0], 3, 1).unwrap().finger, 1);
        // Two notes at fret 2 → fingers 2 and 3 (consecutive).
        let fret2: Vec<u8> = {
            let mut v: Vec<u8> = result[0]
                .iter()
                .filter(|a| a.fret == 2)
                .map(|a| a.finger)
                .collect();
            v.sort();
            v
        };
        assert_eq!(fret2, vec![2, 3]);
    }

    // -------------------------------------------------------------------------
    // Tests: position stability
    // -------------------------------------------------------------------------

    #[test]
    fn hand_stays_in_position_when_chord_fits() {
        // Beat 1: frets 5, 7 → position 5.
        // Beat 2: frets 6, 8 → natural position 6, but fits in [5, 8] → stays at 5.
        let b1 = beat_at_tick(0, vec![tab_note(3, 5), tab_note(2, 7)]);
        let b2 = beat_at_tick(960, vec![tab_note(3, 6), tab_note(2, 8)]);
        let m = measure_with_voice(0, vec![b1, b2]);
        let result = run(&[&m]);

        // Beat 2 notes: position still 5 → fingers 2 and 4, no shift.
        let a6 = find(&result[0], 3, 6).unwrap();
        let a8 = find(&result[0], 2, 8).unwrap();
        assert_eq!(a6.finger, 2); // fret 6 = pos 5 + 1 → finger 2
        assert_eq!(a8.finger, 4); // fret 8 = pos 5 + 3 → finger 4
        assert!(!a6.position_shift);
        assert!(!a8.position_shift);
    }

    #[test]
    fn position_shift_when_chord_does_not_fit() {
        // Beat 1: fret 2 → position 2.
        // Beat 2: fret 8 → doesn't fit in [2, 5] → new position 8, shift.
        let b1 = beat_at_tick(0, vec![tab_note(3, 2)]);
        let b2 = beat_at_tick(960, vec![tab_note(3, 8)]);
        let m = measure_with_voice(0, vec![b1, b2]);
        let result = run(&[&m]);

        let a = find(&result[0], 3, 8).unwrap();
        assert_eq!(a.finger, 1); // index at new position
        assert!(a.position_shift, "should mark a position shift");
    }

    // -------------------------------------------------------------------------
    // Tests: look-ahead
    // -------------------------------------------------------------------------

    #[test]
    fn lookahead_retargets_last_beat_toward_next_measure() {
        // Measure 0: two beats at positions 1 and 3.
        // Measure 1: beat at position 5.
        // Last beat of measure 0 (position 3) fits in [5, 8]? 3 < 5 → no.
        // Last beat of measure 0 (fret 3) fits in [5, 8]? fret 3 < 5 → no.
        // Let's use fret 5 for the last beat of measure 0:
        //   Can it play at position 5 (next measure opening)? fret 5 = pos 5 → yes.
        //   Was at position 3 before look-ahead → retargeted to 5.

        let b0a = beat_at_tick(0, vec![tab_note(3, 3)]); // pos 3
        let b0b = beat_at_tick(960, vec![tab_note(3, 5)]); // natural pos 5; also fits at 5
        let m0 = measure_with_voice(0, vec![b0a, b0b]);

        let b1 = beat_at_tick(0, vec![tab_note(3, 5), tab_note(2, 7)]); // pos 5
        let m1 = measure_with_voice(1, vec![b1]);

        let result = run(&[&m0, &m1]);

        // After look-ahead: last beat of m0 retargeted to pos 5.
        // Its finger = 5 - 5 + 1 = 1 (index), no shift relative to its new position.
        let last = find(&result[0], 3, 5).unwrap();
        assert_eq!(last.finger, 1);

        // Because m0's last beat is now at pos 5, the first beat of m1 has
        // the same position → no position_shift.
        let first_m1 = find(&result[1], 3, 5).unwrap();
        assert!(
            !first_m1.position_shift,
            "no shift at start of m1 after look-ahead"
        );
    }

    #[test]
    fn lookahead_does_not_retarget_when_chord_does_not_fit() {
        // Last beat of m0 has notes at frets 2 and 3 (natural pos 2).
        // Next measure opens at position 9 — frets 2,3 don't fit in [9, 12].
        // Look-ahead should NOT retarget.
        let b0 = beat_at_tick(0, vec![tab_note(3, 2), tab_note(2, 3)]);
        let m0 = measure_with_voice(0, vec![b0]);

        let b1 = beat_at_tick(0, vec![tab_note(3, 9)]);
        let m1 = measure_with_voice(1, vec![b1]);

        let result = run(&[&m0, &m1]);

        // m0 last beat should keep position 2.
        let a = find(&result[0], 3, 2).unwrap();
        assert_eq!(a.finger, 1); // still at position 2

        // m1 first beat should mark a position shift (jumping from 2 to 9).
        let b = find(&result[1], 3, 9).unwrap();
        assert!(b.position_shift);
    }

    // -------------------------------------------------------------------------
    // Tests: open strings and rests are skipped
    // -------------------------------------------------------------------------

    #[test]
    fn open_strings_produce_no_assignments() {
        let beat = beat_at_tick(0, vec![tab_note(1, 0), tab_note(2, 0), tab_note(3, 3)]);
        let m = measure_with_voice(0, vec![beat]);
        let result = run(&[&m]);
        // Open-string notes have no assignments; only fret 3 appears.
        assert_eq!(result[0].len(), 1);
        assert_eq!(result[0][0].fret, 3);
    }

    #[test]
    fn rest_beat_produces_no_assignments() {
        let mut rest_beat = beat_at_tick(0, vec![tab_note(1, 5)]);
        rest_beat.gp_rest = true;
        let m = measure_with_voice(0, vec![rest_beat]);
        let result = run(&[&m]);
        assert!(result[0].is_empty());
    }

    // -------------------------------------------------------------------------
    // Tests: multi-voice merge
    // -------------------------------------------------------------------------

    #[test]
    fn notes_from_multiple_voices_combined_at_same_tick() {
        use crate::model::optimized::beat::Voice;

        // Voice 0: string 1 fret 5 at tick 0.
        // Voice 1: string 2 fret 7 at tick 0.
        // Both should be part of the same chord event.
        let mut voices = HashMap::new();
        voices.insert(
            0u8,
            Voice {
                voice_id: 0,
                beats: vec![beat_at_tick(0, vec![tab_note(1, 5)])],
            },
        );
        voices.insert(
            1u8,
            Voice {
                voice_id: 1,
                beats: vec![beat_at_tick(0, vec![tab_note(2, 7)])],
            },
        );
        let m = MeasureData {
            measure_index: MeasureIndex(0),
            track_id: TrackId(0),
            repeat: None::<MeasureRepeat>,
            voices,
            barline_right: None,
            gp_line_break: 0,
            gp_simile_mark: None,
            clef: None,
        };

        let result = suggest_fingering(&[&m], &[], StringOrder::FromLowest);
        // Both notes at the same tick → same chord → two assignments.
        assert_eq!(result[0].len(), 2);
        // Position = 5 (min fret); fret 5 → finger 1, fret 7 → finger 3.
        assert_eq!(find(&result[0], 1, 5).unwrap().finger, 1);
        assert_eq!(find(&result[0], 2, 7).unwrap().finger, 3);
    }

    // -------------------------------------------------------------------------
    // Tests: onsets from the beat cursor
    // -------------------------------------------------------------------------

    fn onsets_of(assignments: &[FingerAssignment]) -> Vec<(u32, i8, i16, u8)> {
        assignments
            .iter()
            .map(|assignment| {
                (
                    assignment.onset,
                    assignment.string,
                    assignment.fret,
                    assignment.finger,
                )
            })
            .collect()
    }

    fn measure_def(index: u16, tick_resolution: u16) -> MeasureDef {
        MeasureDef {
            index: MeasureIndex(index),
            tempo: None,
            time_signature: None,
            key_signature: None,
            marker: None,
            navigation: Vec::new(),
            tick_resolution,
            duration_ticks: 4 * u32::from(tick_resolution),
            barline_left: None,
            barline_right: None,
            gp_beams: None,
            gp_fermatas: Vec::new(),
            gp_free_time: false,
        }
    }

    #[test]
    fn beats_all_at_tick_zero_are_placed_by_their_durations() {
        // As GP6–7 imports come: every tick_offset 0. Each beat is its own
        // chord, not one chord for the whole bar.
        let m = measure_with_voice(
            0,
            vec![
                beat_at_tick(0, vec![tab_note(3, 2)]),
                beat_at_tick(0, vec![tab_note(3, 8)]),
                beat_at_tick(0, vec![tab_note(2, 9)]),
            ],
        );
        let result = run(&[&m]);
        assert_eq!(
            onsets_of(&result[0]),
            vec![(0, 3, 2, 1), (960, 3, 8, 1), (1920, 2, 9, 2)]
        );
        assert!(find(&result[0], 3, 8).is_some_and(|a| a.position_shift));
    }

    #[test]
    fn the_same_note_again_gets_its_own_assignment() {
        // String 3 fret 5 played twice: first as the low note of position 5,
        // then reached from position 2 with the pinky.
        let m = measure_with_voice(
            0,
            vec![
                beat_at_tick(0, vec![tab_note(3, 5)]),
                beat_at_tick(0, vec![tab_note(4, 2)]),
                beat_at_tick(0, vec![tab_note(4, 3), tab_note(3, 5)]),
            ],
        );
        let result = run(&[&m]);
        let fives: Vec<(u32, u8)> = result[0]
            .iter()
            .filter(|a| a.string == 3 && a.fret == 5)
            .map(|a| (a.onset, a.finger))
            .collect();
        assert_eq!(fives, vec![(0, 1), (1920, 4)]);
    }

    #[test]
    fn rests_and_empty_beats_take_their_time() {
        let mut rest = beat_at_tick(0, vec![]);
        rest.gp_rest = true;
        let mut empty = beat_at_tick(0, vec![tab_note(1, 4)]);
        empty.gp_empty = true;
        let m = measure_with_voice(0, vec![rest, empty, beat_at_tick(0, vec![tab_note(1, 3)])]);
        let result = run(&[&m]);
        assert_eq!(onsets_of(&result[0]), vec![(1920, 1, 3, 1)]);
    }

    #[test]
    fn a_later_tick_offset_wins_over_the_cursor() {
        let m = measure_with_voice(
            0,
            vec![
                beat_at_tick(0, vec![tab_note(1, 3)]),
                beat_at_tick(2880, vec![tab_note(1, 5)]),
            ],
        );
        let starts = m.voices.get(&0).map(|voice| voice.beat_starts(960));
        assert_eq!(starts, Some(vec![0, 2880]));
        let result = run(&[&m]);
        assert_eq!(
            result[0].iter().map(|a| a.onset).collect::<Vec<_>>(),
            vec![0, 2880]
        );
    }

    #[test]
    fn onsets_are_scaled_to_960_per_quarter() {
        // A score at 480 per quarter (MusicXML divisions): the second
        // quarter starts at 480 of its own ticks, 960 of the onset's.
        let m = measure_with_voice(
            2,
            vec![
                beat_at_tick(0, vec![tab_note(1, 3)]),
                beat_at_tick(0, vec![tab_note(1, 5)]),
            ],
        );
        let timeline = [
            measure_def(0, 960),
            measure_def(1, 960),
            measure_def(2, 480),
        ];
        let result = suggest_fingering(&[&m], &timeline, StringOrder::FromLowest);
        assert_eq!(
            result[0].iter().map(|a| a.onset).collect::<Vec<_>>(),
            vec![0, 960]
        );
    }

    #[test]
    fn voices_at_tick_zero_merge_by_onset() {
        use crate::model::optimized::beat::Voice;

        // Voice 0: two quarters; voice 1: one half note. Only the first
        // quarter sounds with the half note.
        let mut half = beat_at_tick(0, vec![tab_note(4, 7)]);
        half.duration.base = NoteValue::Half;
        let mut voices = HashMap::new();
        voices.insert(
            0u8,
            Voice {
                voice_id: 0,
                beats: vec![
                    beat_at_tick(0, vec![tab_note(1, 5)]),
                    beat_at_tick(0, vec![tab_note(1, 8)]),
                ],
            },
        );
        voices.insert(
            1u8,
            Voice {
                voice_id: 1,
                beats: vec![half],
            },
        );
        let m = MeasureData {
            measure_index: MeasureIndex(0),
            track_id: TrackId(0),
            repeat: None::<MeasureRepeat>,
            voices,
            barline_right: None,
            gp_line_break: 0,
            gp_simile_mark: None,
            clef: None,
        };
        let result = run(&[&m]);
        assert_eq!(
            onsets_of(&result[0]),
            vec![(0, 1, 5, 1), (0, 4, 7, 3), (960, 1, 8, 4)]
        );
    }

    // -------------------------------------------------------------------------
    // Tests: string order
    // -------------------------------------------------------------------------

    #[test]
    fn notes_on_one_fret_get_fingers_from_the_lowest_string_whatever_the_numbering() {
        // G chord, low E and high E at fret 3, A at fret 2: the low E gets
        // the lower finger of the two at fret 3.
        let from_top = measure_with_voice(
            0,
            vec![beat_at_tick(
                0,
                vec![tab_note(6, 3), tab_note(5, 2), tab_note(1, 3)],
            )],
        );
        let from_bottom = measure_with_voice(
            0,
            vec![beat_at_tick(
                0,
                vec![tab_note(1, 3), tab_note(2, 2), tab_note(6, 3)],
            )],
        );
        let top = suggest_fingering(&[&from_top], &[], StringOrder::FromHighest { count: 6 });
        let bottom = suggest_fingering(&[&from_bottom], &[], StringOrder::FromLowest);
        // The file's own numbers come back.
        assert_eq!(find(&top[0], 6, 3).map(|a| a.finger), Some(2));
        assert_eq!(find(&top[0], 1, 3).map(|a| a.finger), Some(3));
        assert_eq!(find(&bottom[0], 1, 3).map(|a| a.finger), Some(2));
        assert_eq!(find(&bottom[0], 6, 3).map(|a| a.finger), Some(3));
        assert_eq!(find(&top[0], 5, 2).map(|a| a.finger), Some(1));
    }

    #[test]
    fn a_barre_is_anchored_on_its_lowest_string() {
        let from_top = measure_with_voice(
            0,
            vec![beat_at_tick(
                0,
                vec![tab_note(6, 1), tab_note(2, 1), tab_note(1, 1)],
            )],
        );
        let result = suggest_fingering(&[&from_top], &[], StringOrder::FromHighest { count: 6 });
        assert_eq!(
            find(&result[0], 6, 1).map(|a| a.role),
            Some(FingerRole::BarreAnchor)
        );
    }

    #[test]
    fn grace_beats_take_no_time_and_no_finger() {
        use crate::model::optimized::note::GpGraceEffect;

        // As GP6–7 imports come: a 32nd grace beat on fret 2 before the
        // main note on fret 3; the grace effect repeats the note's fret.
        let mut grace_note = tab_note(5, 2);
        grace_note.gp_grace = Some(GpGraceEffect {
            fret: 2,
            velocity: 95,
            duration: 1,
            transition: 0,
            is_dead: false,
            is_on_beat: false,
        });
        let mut grace = beat_at_tick(0, vec![grace_note]);
        grace.duration.base = NoteValue::ThirtySecond;
        assert!(grace.is_grace_beat());
        // GP3–5: the grace (fret 2) is an effect on the main note (fret 3).
        let mut main_note = tab_note(5, 3);
        main_note.gp_grace = Some(GpGraceEffect {
            fret: 2,
            velocity: 95,
            duration: 1,
            transition: 0,
            is_dead: false,
            is_on_beat: false,
        });
        let main = beat_at_tick(0, vec![main_note]);
        assert!(!main.is_grace_beat());

        let m = measure_with_voice(0, vec![grace, main, beat_at_tick(0, vec![tab_note(4, 5)])]);
        assert_eq!(
            m.voices.get(&0).map(|voice| voice.beat_starts(960)),
            Some(vec![0, 0, 960])
        );
        let result = run(&[&m]);
        assert_eq!(
            result[0]
                .iter()
                .map(|a| (a.onset, a.string, a.fret))
                .collect::<Vec<_>>(),
            vec![(0, 5, 3), (960, 4, 5)]
        );
    }

    #[test]
    fn string_order_turns_numbers_both_ways() {
        let order = StringOrder::FromHighest { count: 6 };
        assert_eq!(order.from_lowest(1), 6);
        assert_eq!(order.from_lowest(6), 1);
        assert_eq!(order.from_lowest(order.from_lowest(2)), 2);
        assert_eq!(order.from_lowest(9), 9);
        assert_eq!(StringOrder::FromLowest.from_lowest(2), 2);
    }
}
