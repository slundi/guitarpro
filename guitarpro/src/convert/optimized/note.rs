//! Note, beat, and voice construction from MusicXML measure data.

use std::collections::HashMap;

use super::directions::PartDirections;
use crate::model::{
    musicxml::{
        attributes::{MeasureRepeat as XmlMeasureRepeat, MeasureStyleContent},
        measure::MusicData,
        note as mx_note,
    },
    optimized::{
        beat::{
            Beam, BeamKind, Beat, Duration, GraceNote, LyricAnchor, Slur, SlurKind, Tuplet,
            TupletMark, TupletMarkKind, TupletNumberShown, Voice,
        },
        global::{LyricLineId, MeasureIndex, TrackId},
        note::{
            AccidentalDisplay, ArpeggiateDirection, ArpeggiateKind, Articulation, Finger, Note,
            NoteValue, Notehead, Ornament, Pitch, PitchStep, StemDirection, Technique,
            TechniqueKind, TechniqueParams, TieType,
        },
        track::{Clef, MeasureData, MeasureRepeat, MeasureRepeatKind},
    },
};

// ---------------------------------------------------------------------------
// Lyric state passed in from the outer lyric collector
// ---------------------------------------------------------------------------

/// Tracks which syllable index comes next for each (part_idx, lyric_number) pair.
pub struct LyricState<'a> {
    /// (part_idx, lyric_number) → (LyricLineId, next_syllable_counter)
    pub counters: &'a mut HashMap<(usize, String), (LyricLineId, u16)>,
}

impl LyricState<'_> {
    /// Where a note's syllables are in their lines. To be called for every
    /// note, in the file's order: `collect_lyrics` went through them so.
    fn anchors(&mut self, note: &mx_note::Note, part_idx: usize) -> Vec<LyricAnchor> {
        note.lyrics
            .iter()
            .filter_map(|lyric| {
                let number = lyric.number.clone().unwrap_or_else(|| "1".to_string());
                let (lyric_line_id, next) = self.counters.get_mut(&(part_idx, number))?;
                let syllable_index = *next;
                *next = next.saturating_add(1);
                Some(LyricAnchor {
                    lyric_line_id: *lyric_line_id,
                    syllable_index,
                })
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Measure conversion
// ---------------------------------------------------------------------------

/// The repeat a `<measure-repeat>` starts, by how many measures it repeats
/// (one when unsaid); none for its stop, or for another count.
fn measure_repeat_kind(sign: &XmlMeasureRepeat) -> Option<MeasureRepeatKind> {
    if sign.repeat_type != "start" {
        return None;
    }
    match sign.value.as_deref().map(str::trim) {
        None | Some("" | "1") => Some(MeasureRepeatKind::Single),
        Some("2") => Some(MeasureRepeatKind::Double),
        Some("4") => Some(MeasureRepeatKind::Fourth),
        Some(_) => None,
    }
}

pub fn build_measure_data(
    measure: &crate::model::musicxml::measure::Measure,
    measure_index: MeasureIndex,
    track_id: TrackId,
    part_idx: usize,
    divisions: &mut u32,
    lyric_state: &mut LyricState<'_>,
    carried: &mut PartCarry,
) -> MeasureData {
    let PartCarry {
        clef: carried_clef,
        slurs: open_slurs,
        tuplets: open_tuplets,
        directions,
        repeat,
    } = carried;
    // cursor = absolute tick position within the measure
    let mut cursor: u32 = 0;
    // last onset used for <chord> grouping
    let mut last_onset: u32 = 0;
    // voice string → list of beats (accumulator)
    let mut voice_beats: HashMap<String, Vec<BeatAcc>> = HashMap::new();
    // A clef change at the measure's start (first staff), or carried over
    // from the end of the measure before; the first measure's clefs are
    // the staves' own.
    let mut clef = carried_clef.take().filter(|_| measure_index.0 > 0);
    // The last clef met after the start. The model holds one clef per
    // measure, so it takes effect in the next measure: exactly for one at
    // the measure's end (before the barline); one in mid-measure loses its
    // place but still holds from then on.
    let mut later_clef: Option<Clef> = None;

    for event in &measure.music_data {
        // Its bars are written out: the signs only change what's drawn.
        if let MusicData::Attributes(attributes) = event {
            for measure_style in &attributes.measure_styles {
                if let MeasureStyleContent::MeasureRepeat(sign) = &measure_style.style {
                    *repeat = measure_repeat_kind(sign);
                }
            }
        }
        match event {
            MusicData::Note(n) => {
                let lyrics = lyric_state.anchors(n, part_idx);
                // Grace notes are appended to the next real beat's grace_notes
                if let Some(grace) = &n.grace {
                    handle_grace_note(n, grace, &mut voice_beats, cursor);
                    continue;
                }

                let voice = n.voice.clone().unwrap_or_else(|| "1".to_string());
                let onset = if n.chord.is_some() {
                    last_onset
                } else {
                    let o = cursor;
                    last_onset = cursor;
                    if let Some(dur) = n.duration {
                        cursor += dur;
                    }
                    o
                };

                directions.add_voice(measure_index, &voice, n.staff);
                let mut note = convert_note(n);
                let mut wavy = false;
                for (starts, number) in note_wavy_lines(n) {
                    wavy = true;
                    directions.wavy_line((measure_index, onset), &voice, number, starts);
                }
                if wavy {
                    note.ornaments.push(Ornament::WavyLine);
                }
                let duration = note_duration(n);
                let beams = note_beams(n);
                let marks = note_tuplet_marks(n, &voice, open_tuplets);
                let dynamic = super::directions::note_dynamic(n);
                let chord = None; // chord symbol from direction, not per-note

                let beat_at = (voice.parse().unwrap_or(1), onset);
                let beats = voice_beats.entry(voice.clone()).or_default();

                if n.chord.is_some() {
                    // Add note to the existing beat at `onset`
                    if let Some(b) = beats.iter_mut().rev().find(|b| b.tick == onset) {
                        b.notes.push(note);
                        b.lyrics.extend(lyrics);
                        b.dynamic = b.dynamic.take().or(dynamic);
                        for mark in marks {
                            if !b.tuplet_marks.contains(&mark) {
                                b.tuplet_marks.push(mark);
                            }
                        }
                        note_slur(n, beat_at, &mut b.slur, open_slurs);
                    } else {
                        let mut slur = None;
                        note_slur(n, beat_at, &mut slur, open_slurs);
                        beats.push(BeatAcc {
                            tick: onset,
                            duration,
                            notes: vec![note],
                            events: vec![],
                            dynamic,
                            slur,
                            beams,
                            lyrics,
                            grace_notes: vec![],
                            chord,
                            tuplet_marks: marks,
                        });
                    }
                } else {
                    let mut slur = None;
                    note_slur(n, beat_at, &mut slur, open_slurs);
                    beats.push(BeatAcc {
                        tick: onset,
                        duration,
                        notes: vec![note],
                        events: vec![],
                        dynamic,
                        slur,
                        beams,
                        lyrics,
                        grace_notes: vec![],
                        chord,
                        tuplet_marks: marks,
                    });
                }
            }

            MusicData::Backup(b) => {
                cursor = cursor.saturating_sub(b.duration);
                last_onset = cursor;
            }

            MusicData::Forward(f) => {
                cursor += f.duration;
                last_onset = cursor;
            }

            MusicData::Attributes(a) => {
                if let Some(d) = a.divisions {
                    *divisions = d;
                }
                if let Some(change) = a
                    .clefs
                    .iter()
                    .find(|c| c.number.is_none_or(|number| number == 1))
                {
                    let change = super::convert_clef(change);
                    if cursor == 0 {
                        if measure_index.0 > 0 {
                            clef = Some(change);
                        }
                    } else {
                        later_clef = Some(change);
                    }
                }
            }

            MusicData::Direction(direction) => {
                directions.add((measure_index, cursor), *divisions, direction);
            }

            _ => {}
        }
    }
    directions.set_divisions(measure_index, *divisions);
    if later_clef.is_some() {
        *carried_clef = later_clef;
    }

    // Slurs ending on a beat read before the one they start on.
    for ((voice, tick), slur_id) in open_slurs.end_measure() {
        let beat = voice_beats
            .iter_mut()
            .filter(|(name, _)| name.parse().unwrap_or(1) == voice)
            .flat_map(|(_, beats)| beats)
            .find(|beat| beat.tick == tick && beat.slur.is_none());
        if let Some(beat) = beat {
            beat.slur = Some(Slur {
                slur_id,
                kind: SlurKind::End,
            });
        }
    }

    // Assemble voices
    let mut voices: HashMap<u8, Voice> = HashMap::new();
    for (voice_str, mut accs) in voice_beats {
        let voice_id: u8 = voice_str.parse().unwrap_or(1);
        accs.sort_by_key(|b| b.tick);
        let beats = accs
            .into_iter()
            .map(|acc| Beat {
                tick_offset: acc.tick,
                duration: acc.duration,
                notes: acc.notes,
                events: acc.events,
                dynamic: acc.dynamic,
                slur: acc.slur,
                lyrics: acc.lyrics,
                beam_group: None,
                tuplet: acc.duration.tuplet,
                beams: acc.beams,
                grace_notes: acc.grace_notes,
                cue: false,
                chord: acc.chord,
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
                tuplet_marks: acc.tuplet_marks,
            })
            .collect();
        voices.insert(voice_id, Voice { voice_id, beats });
    }

    MeasureData {
        measure_index,
        track_id,
        repeat: repeat.map(|kind| MeasureRepeat { kind }),
        voices,
        barline_right: None,
        gp_line_break: 0,
        gp_simile_mark: None,
        clef,
    }
}

// ---------------------------------------------------------------------------
// Beat accumulator
// ---------------------------------------------------------------------------

struct BeatAcc {
    tick: u32,
    duration: Duration,
    notes: Vec<Note>,
    events: Vec<crate::model::optimized::effect::BeatEvent>,
    dynamic: Option<crate::model::optimized::beat::Dynamic>,
    slur: Option<Slur>,
    beams: Vec<Beam>,
    lyrics: Vec<LyricAnchor>,
    grace_notes: Vec<GraceNote>,
    chord: Option<crate::model::optimized::metadata::ChordSymbol>,
    tuplet_marks: Vec<TupletMark>,
}

// ---------------------------------------------------------------------------
// Grace note handling
// ---------------------------------------------------------------------------

fn handle_grace_note(
    n: &mx_note::Note,
    grace: &mx_note::Grace,
    voice_beats: &mut HashMap<String, Vec<BeatAcc>>,
    cursor: u32,
) {
    let slash = grace.slash.as_deref() == Some("yes");
    let steal_time = grace
        .steal_time_following
        .map(|v| v as f32)
        .or_else(|| grace.steal_time_previous.map(|v| v as f32));

    let note = convert_note(n);
    let voice = n.voice.clone().unwrap_or_else(|| "1".to_string());
    let grace_note = GraceNote {
        note,
        slash,
        steal_time,
        duration: None,
        with_previous: false,
        after: false,
    };

    // Attach to the next existing beat or create a placeholder beat
    let beats = voice_beats.entry(voice).or_default();
    if let Some(last) = beats.last_mut() {
        // grace notes precede the following beat; store on the next beat to be created
        // For now, attach to the latest beat as a "next beat" marker
        last.grace_notes.push(grace_note);
    } else {
        // No beats yet — store a placeholder that will be consumed by the next real note
        beats.push(BeatAcc {
            tick: cursor,
            duration: Duration {
                base: NoteValue::Quarter,
                dots: 0,
                tuplet: None,
            },
            notes: vec![],
            events: vec![],
            dynamic: None,
            slur: None,
            beams: vec![],
            lyrics: vec![],
            grace_notes: vec![grace_note],
            chord: None,
            tuplet_marks: Vec::new(),
        });
    }
}

// ---------------------------------------------------------------------------
// Note conversion
// ---------------------------------------------------------------------------

pub fn convert_note(n: &mx_note::Note) -> Note {
    let pitch = n.pitch.as_ref().map(convert_pitch);
    let (string, fret) = note_tab(n);
    let tie = note_tie(n);
    let techniques = note_techniques(n);
    let ornaments = note_ornaments(n);
    let articulations = note_articulations(n);
    let (left_finger, right_finger) = note_fingers(n);
    let notehead = n.notehead.as_ref().map(convert_notehead);
    let stem = n.stem.as_ref().map(convert_stem);
    let accidental = n.accidental.as_ref().map(|a| AccidentalDisplay {
        cautionary: a.cautionary.as_deref() == Some("yes"),
        editorial: a.editorial.as_deref() == Some("yes"),
        parentheses: a.parentheses.as_deref() == Some("yes"),
    });
    let arpeggiate = note_arpeggiate(n);
    let display_pitch = note_display_pitch(n);

    Note {
        pitch,
        string,
        fret,
        tie,
        techniques,
        ornaments,
        articulations,
        left_finger,
        right_finger,
        fingerings: Vec::new(),
        notehead,
        stem,
        accidental,
        arpeggiate,
        display_pitch,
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
        gp_note_duration: None,
        gp_note_tuplet: None,
        gp_ornament: None,
    }
}

// ---------------------------------------------------------------------------
// Pitch
// ---------------------------------------------------------------------------

pub fn convert_pitch(p: &mx_note::Pitch) -> Pitch {
    let step = match p.step.as_str() {
        "C" => PitchStep::C,
        "D" => PitchStep::D,
        "E" => PitchStep::E,
        "F" => PitchStep::F,
        "G" => PitchStep::G,
        "A" => PitchStep::A,
        "B" => PitchStep::B,
        _ => PitchStep::C,
    };
    let alter = p.alter.unwrap_or(0.0).round() as i8;
    Pitch {
        step,
        alter,
        octave: p.octave as u8,
    }
}

fn pitch_from_step_alter_octave(step: &str, alter: Option<f64>, octave: i8) -> Pitch {
    let step = match step {
        "C" => PitchStep::C,
        "D" => PitchStep::D,
        "E" => PitchStep::E,
        "F" => PitchStep::F,
        "G" => PitchStep::G,
        "A" => PitchStep::A,
        "B" => PitchStep::B,
        _ => PitchStep::C,
    };
    Pitch {
        step,
        alter: alter.unwrap_or(0.0).round() as i8,
        octave: octave as u8,
    }
}

// ---------------------------------------------------------------------------
// Duration
// ---------------------------------------------------------------------------

pub fn note_duration(n: &mx_note::Note) -> Duration {
    let base = n
        .note_type
        .as_ref()
        .map(|t| convert_note_type(t.value))
        .unwrap_or(NoteValue::Quarter);
    let dots = n.dots.len().min(2) as u8;
    let tuplet = n.time_modification.as_ref().map(|tm| Tuplet {
        actual: tm.actual_notes,
        normal: tm.normal_notes,
    });
    Duration { base, dots, tuplet }
}

fn convert_note_type(t: mx_note::NoteTypeValue) -> NoteValue {
    use mx_note::NoteTypeValue as T;
    match t {
        T::N64th => NoteValue::SixtyFourth,
        T::N32nd => NoteValue::ThirtySecond,
        T::N16th => NoteValue::Sixteenth,
        T::Eighth => NoteValue::Eighth,
        T::Quarter => NoteValue::Quarter,
        T::Half => NoteValue::Half,
        T::Whole => NoteValue::Whole,
        // Rarer values: map to nearest supported
        T::N128th | T::N256th | T::N512th | T::N1024th => NoteValue::SixtyFourth,
        T::Breve | T::Long | T::Maxima => NoteValue::Whole,
    }
}

// ---------------------------------------------------------------------------
// Tab info
// ---------------------------------------------------------------------------

fn note_tab(n: &mx_note::Note) -> (Option<u8>, Option<u8>) {
    let tech = n.notations.iter().find_map(|no| no.technical.as_ref());
    let fret = tech.and_then(|t| t.fret.as_ref()).map(|f| f.value);
    let string = tech.and_then(|t| t.string.as_ref()).map(|s| s.value);
    (string, fret)
}

// ---------------------------------------------------------------------------
// Tie
// ---------------------------------------------------------------------------

fn note_tie(n: &mx_note::Note) -> Option<TieType> {
    // Use the <tie> elements (not <tied> in notations)
    let has = |kind: &str| n.ties.iter().any(|tie| tie.tie_type == kind);
    TieType::from_ends(has("stop"), has("start"))
}

// ---------------------------------------------------------------------------
// Techniques
// ---------------------------------------------------------------------------

fn note_techniques(n: &mx_note::Note) -> Vec<Technique> {
    let mut out = Vec::new();
    let Some(notations) = n.notations.first() else {
        return out;
    };
    // Joined notes are told on both: the model has it on the first.
    for glissando in &notations.glissandos {
        if glissando.glissando_type == "start" {
            // Wavy unless said otherwise, unlike slides.
            let chromatic = !matches!(glissando.line_type.as_deref(), None | Some("wavy"));
            out.push(Technique {
                kind: TechniqueKind::Glissando,
                params: TechniqueParams::Glissando { chromatic },
            });
        }
    }
    if notations
        .slides
        .iter()
        .any(|slide| slide.slide_type == "start")
    {
        out.push(Technique {
            kind: TechniqueKind::SlideUp,
            params: TechniqueParams::None,
        });
    }
    let Some(tech) = &notations.technical else {
        return out;
    };
    let starts = |joined: &Option<mx_note::HammerPull>| {
        joined
            .as_ref()
            .is_some_and(|joined| joined.technique_type == "start")
    };

    if let Some(bend) = &tech.bend {
        out.push(Technique {
            kind: TechniqueKind::Bend,
            params: TechniqueParams::Bend {
                value: bend.bend_alter as f32,
                vibrato: false,
            },
        });
    }
    if starts(&tech.hammer_on) {
        out.push(Technique {
            kind: TechniqueKind::HammerOn,
            params: TechniqueParams::None,
        });
    }
    if starts(&tech.pull_off) {
        out.push(Technique {
            kind: TechniqueKind::PullOff,
            params: TechniqueParams::None,
        });
    }
    if tech.up_bow.is_some() {
        out.push(Technique {
            kind: TechniqueKind::UpBow,
            params: TechniqueParams::None,
        });
    }
    if tech.down_bow.is_some() {
        out.push(Technique {
            kind: TechniqueKind::DownBow,
            params: TechniqueParams::None,
        });
    }
    if tech.open_string.is_some() {
        out.push(Technique {
            kind: TechniqueKind::OpenString,
            params: TechniqueParams::None,
        });
    }
    if tech.stopped.is_some() {
        out.push(Technique {
            kind: TechniqueKind::Stopped,
            params: TechniqueParams::None,
        });
    }
    if tech.snap_pizzicato.is_some() {
        out.push(Technique {
            kind: TechniqueKind::SnapPizzicato,
            params: TechniqueParams::None,
        });
    }
    if tech.fingernails.is_some() {
        out.push(Technique {
            kind: TechniqueKind::Fingernails,
            params: TechniqueParams::None,
        });
    }
    if let Some(h) = &tech.harmonic {
        let natural = h.natural.is_some();
        out.push(Technique {
            kind: TechniqueKind::Harmonic,
            params: TechniqueParams::Harmonic { natural },
        });
    }
    if let Some(hm) = &tech.harmon_mute {
        let open = hm.harmon_closed.as_ref().map(|hc| match hc.value.as_str() {
            "no" => true,
            "yes" => false,
            _ => false,
        });
        out.push(Technique {
            kind: TechniqueKind::HarmonMute,
            params: TechniqueParams::HarmonMute { open },
        });
    }
    if tech.half_muted.is_some() {
        out.push(Technique {
            kind: TechniqueKind::HalfMuted,
            params: TechniqueParams::None,
        });
    }
    if tech.tap.is_some() {
        out.push(Technique {
            kind: TechniqueKind::Tapping,
            params: TechniqueParams::None,
        });
    }

    out
}

// ---------------------------------------------------------------------------
// Ornaments
// ---------------------------------------------------------------------------

fn note_ornaments(n: &mx_note::Note) -> Vec<Ornament> {
    let mut out = Vec::new();
    let Some(notations) = n.notations.first() else {
        return out;
    };
    let Some(orns) = &notations.ornaments else {
        return out;
    };

    if orns.trill_mark.is_some() {
        out.push(Ornament::Trill);
    }
    if orns.turn.is_some() {
        out.push(Ornament::Turn);
    }
    if orns.delayed_turn.is_some() {
        out.push(Ornament::DelayedTurn);
    }
    if orns.inverted_turn.is_some() {
        out.push(Ornament::InvertedTurn);
    }
    if orns.delayed_inverted_turn.is_some() {
        out.push(Ornament::DelayedInvertedTurn);
    }
    if orns.shake.is_some() {
        out.push(Ornament::Shake);
    }
    if orns.mordent.is_some() {
        out.push(Ornament::Mordent);
    }
    if let Some(im) = &orns.inverted_mordent {
        let long = im.long.as_deref() == Some("yes");
        out.push(Ornament::InvertedMordent { long });
    }
    if let Some(t) = &orns.tremolo {
        let marks = t.marks.unwrap_or(1);
        out.push(Ornament::Tremolo(marks));
    }

    out
}

/// The wavy lines starting and stopping on a note: (start, number).
fn note_wavy_lines(n: &mx_note::Note) -> impl Iterator<Item = (bool, u8)> {
    n.notations
        .iter()
        .filter_map(|notations| notations.ornaments.as_ref())
        .flat_map(|ornaments| &ornaments.wavy_lines)
        .map(|line| (line.wavy_type != "stop", line.number.unwrap_or(1)))
}

// ---------------------------------------------------------------------------
// Articulations
// ---------------------------------------------------------------------------

fn note_articulations(n: &mx_note::Note) -> Vec<Articulation> {
    let mut out = Vec::new();
    for notations in &n.notations {
        for arts in &notations.articulations {
            if arts.accent.is_some() {
                out.push(Articulation::Accent);
            }
            if arts.strong_accent.is_some() {
                out.push(Articulation::Marcato);
            }
            if arts.staccato.is_some() {
                out.push(Articulation::Staccato);
            }
            if arts.tenuto.is_some() {
                out.push(Articulation::Tenuto);
            }
            if arts.staccatissimo.is_some() {
                out.push(Articulation::Staccatissimo);
            }
            if arts.spiccato.is_some() {
                out.push(Articulation::Spiccato);
            }
            if arts.scoop.is_some() {
                out.push(Articulation::Scoop);
            }
            if arts.plop.is_some() {
                out.push(Articulation::Plop);
            }
            if arts.doit.is_some() {
                out.push(Articulation::Doit);
            }
            if arts.falloff.is_some() {
                out.push(Articulation::Falloff);
            }
            if arts.breath_mark.is_some() {
                out.push(Articulation::BreathMark);
            }
            if arts.caesura.is_some() {
                out.push(Articulation::Caesura);
            }
            if arts.stress.is_some() {
                out.push(Articulation::Stress);
            }
            if arts.unstress.is_some() {
                out.push(Articulation::Unstress);
            }
            if arts.soft_accent.is_some() {
                out.push(Articulation::SoftAccent);
            }
        }
        // Fermata in notations
        if !notations.fermatas.is_empty() {
            out.push(Articulation::Fermata);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Fingering
// ---------------------------------------------------------------------------

fn note_fingers(n: &mx_note::Note) -> (Option<Finger>, Option<Finger>) {
    let tech = n.notations.iter().find_map(|no| no.technical.as_ref());
    let left = tech
        .and_then(|t| t.fingering.as_ref())
        .and_then(|f| parse_finger(&f.value));
    let right: Option<Finger> = tech.and_then(|t| t.pluck.as_ref()).and(None); // pluck doesn't carry a digit in this model
    (left, right)
}

fn parse_finger(s: &str) -> Option<Finger> {
    match s.trim() {
        "0" | "T" => Some(Finger::Thumb),
        "1" => Some(Finger::Index),
        "2" => Some(Finger::Middle),
        "3" => Some(Finger::Ring),
        "4" | "5" => Some(Finger::Pinky),
        "O" | "o" => Some(Finger::Open),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Notehead / stem / arpeggiate / display pitch
// ---------------------------------------------------------------------------

fn convert_notehead(nh: &mx_note::Notehead) -> Notehead {
    match nh.value.as_str() {
        "normal" => Notehead::Normal,
        "x" => Notehead::X,
        "circle-x" => Notehead::CircleX,
        "diamond" => Notehead::Diamond,
        "square" => Notehead::Square,
        "slash" => Notehead::Slash,
        "triangle" => Notehead::Triangle,
        "arrow up" => Notehead::ArrowUp,
        "arrow down" => Notehead::ArrowDown,
        "none" => Notehead::None,
        _ => Notehead::Normal,
    }
}

fn convert_stem(stem: &mx_note::Stem) -> StemDirection {
    match stem.value.as_str() {
        "up" => StemDirection::Up,
        "down" => StemDirection::Down,
        _ => StemDirection::None,
    }
}

fn note_arpeggiate(n: &mx_note::Note) -> Option<ArpeggiateKind> {
    let notations = n.notations.first()?;
    if notations.non_arpeggiate.is_some() {
        return Some(ArpeggiateKind::NonArpeggiate);
    }
    notations.arpeggiate.as_ref().map(|a| {
        let dir = a.direction.as_deref().map(|d| match d {
            "up" => ArpeggiateDirection::Up,
            "down" => ArpeggiateDirection::Down,
            _ => ArpeggiateDirection::Up,
        });
        ArpeggiateKind::Arpeggiate(dir)
    })
}

fn note_display_pitch(n: &mx_note::Note) -> Option<Pitch> {
    // Rest with display pitch
    if let Some(rest) = &n.rest
        && let (Some(step), Some(oct)) = (&rest.display_step, rest.display_octave)
    {
        return Some(pitch_from_step_alter_octave(step, None, oct));
    }
    // Unpitched
    if let Some(unp) = &n.unpitched
        && let (Some(step), Some(oct)) = (&unp.display_step, unp.display_octave)
    {
        return Some(pitch_from_step_alter_octave(step, None, oct));
    }
    None
}

// ---------------------------------------------------------------------------
// Beams
// ---------------------------------------------------------------------------

fn note_beams(n: &mx_note::Note) -> Vec<Beam> {
    n.beams
        .iter()
        .map(|b| {
            let level = b.number.unwrap_or(1);
            let kind = match b.value.as_str() {
                "begin" => BeamKind::Begin,
                "continue" => BeamKind::Continue,
                "end" => BeamKind::End,
                "forward hook" => BeamKind::ForwardHook,
                "backward hook" => BeamKind::BackwardHook,
                _ => BeamKind::Continue,
            };
            Beam { level, kind }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Slurs
// ---------------------------------------------------------------------------

/// What a part's measure leaves open for the next ones.
#[derive(Default)]
pub struct PartCarry {
    /// A clef change written before a barline, for the next measure.
    pub clef: Option<Clef>,
    pub slurs: OpenSlurs,
    /// Per voice, the tuplets started and not yet stopped, outermost first.
    pub tuplets: OpenTuplets,
    /// The hairpins, octave shifts, dynamics and wavy lines read so far.
    pub directions: PartDirections,
    /// The measure repeat shown from here until its `stop`.
    pub repeat: Option<MeasureRepeatKind>,
}

/// The slurs open in a part, by MusicXML `number` (one per level of
/// nesting, shared by the part's voices), with their ids. Held across the
/// part's measures, as slurs cross barlines.
#[derive(Default)]
pub struct OpenSlurs {
    by_number: HashMap<u8, u8>,
    /// The slurs closed in the measure being read: id and the voice whose
    /// beat ended it. Another voice, read after it but sounding with it,
    /// takes a new id.
    closed: Vec<(u8, u8)>,
    /// The measure's stops with no slur open yet: number and beat. The
    /// start may be in a voice read later.
    early: Vec<(u8, BeatAt)>,
    /// The ends those starts found: beat and slur id.
    late_ends: Vec<(BeatAt, u8)>,
}

/// A beat of the measure being read: its voice and tick.
type BeatAt = (u8, u32);

impl OpenSlurs {
    /// The lowest id free for a slur starting in `voice`.
    fn free_id(&self, voice: u8) -> Option<u8> {
        (0..=u8::MAX).find(|id| {
            !self.by_number.values().any(|open| open == id)
                && !self
                    .closed
                    .iter()
                    .any(|(closed, other)| closed == id && *other != voice)
        })
    }

    /// Opens a slur, or ends it at once on an earlier read stop.
    fn open(&mut self, number: u8, id: u8, (voice, tick): BeatAt) {
        let early = self
            .early
            .iter()
            .position(|(stop, (other, end))| *stop == number && *other != voice && *end > tick);
        match early {
            Some(index) => {
                let (_, end) = self.early.remove(index);
                self.late_ends.push((end, id));
                // Its own voice can't use the id either before that end.
                self.closed.push((id, end.0));
            }
            None => {
                self.by_number.insert(number, id);
            }
        }
    }

    /// Forgets the measure just read; the ends to put on its beats.
    fn end_measure(&mut self) -> Vec<(BeatAt, u8)> {
        self.closed.clear();
        self.early.clear();
        std::mem::take(&mut self.late_ends)
    }
}

/// Takes a note's slur stops, then its starts, into its beat's `mark`
/// (`None`, or what the beat's earlier chord notes left): the first stop
/// of an open slur ends it under its id, the first start opens a slur
/// under a free one, and both make an `EndStart`, the new slur taking the
/// ending one's id. A beat holds one slur end and one start: further ones are dropped, and so are stops of slurs that never start.
fn note_slur(n: &mx_note::Note, at: BeatAt, mark: &mut Option<Slur>, slurs_open: &mut OpenSlurs) {
    let slurs = || n.notations.iter().flat_map(|notations| &notations.slurs);
    let number = |slur: &mx_note::Slur| slur.number.unwrap_or(1);
    for slur in slurs().filter(|slur| slur.slur_type == "stop") {
        let ends = matches!(
            mark,
            Some(Slur {
                kind: SlurKind::End | SlurKind::EndStart,
                ..
            })
        );
        if ends {
            break;
        }
        let Some(id) = slurs_open.by_number.remove(&number(slur)) else {
            slurs_open.early.push((number(slur), at));
            continue;
        };
        slurs_open.closed.push((id, at.0));
        *mark = Some(match *mark {
            // A slur an earlier chord note started here hands its number
            // over to the ending slur's id.
            Some(Slur {
                slur_id: started,
                kind: SlurKind::Start,
            }) => {
                for open_id in slurs_open
                    .by_number
                    .values_mut()
                    .filter(|open_id| **open_id == started)
                {
                    *open_id = id;
                }
                Slur {
                    slur_id: id,
                    kind: SlurKind::EndStart,
                }
            }
            _ => Slur {
                slur_id: id,
                kind: SlurKind::End,
            },
        });
    }
    for slur in slurs().filter(|slur| slur.slur_type == "start") {
        match *mark {
            Some(Slur {
                kind: SlurKind::Start | SlurKind::EndStart,
                ..
            }) => break,
            Some(Slur { slur_id, .. }) => {
                slurs_open.open(number(slur), slur_id, at);
                *mark = Some(Slur {
                    slur_id,
                    kind: SlurKind::EndStart,
                });
            }
            None => {
                let Some(slur_id) = slurs_open.free_id(at.0) else {
                    break;
                };
                slurs_open.open(number(slur), slur_id, at);
                *mark = Some(Slur {
                    slur_id,
                    kind: SlurKind::Start,
                });
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Tuplet marks
// ---------------------------------------------------------------------------

/// Per voice, the open tuplets: (number, actual, normal, bracket, shown),
/// outermost first.
type OpenTuplet = (u8, u8, u8, Option<bool>, TupletNumberShown);

#[derive(Default)]
pub struct OpenTuplets(HashMap<String, Vec<OpenTuplet>>);

/// The note's `<tuplet>` starts and stops as marks. A tuplet's own ratio
/// is its printed `<tuplet-actual>`/`<tuplet-normal>`, else the note's
/// `<time-modification>` (the combined ratio) divided by the tuplets
/// around it (when several start on one note, only the innermost can be
/// told that way). Starts are opened before stops close, so a one-note
/// tuplet gets both marks.
fn note_tuplet_marks(n: &mx_note::Note, voice: &str, open: &mut OpenTuplets) -> Vec<TupletMark> {
    let stack = open.0.entry(voice.to_string()).or_default();
    let tuplets: Vec<&mx_note::Tuplet> = n
        .notations
        .iter()
        .flat_map(|notations| &notations.tuplets)
        .collect();
    let number = |tuplet: &mx_note::Tuplet| tuplet.number.unwrap_or(1);
    let mut starts = Vec::new();
    let mut stops = Vec::new();
    for tuplet in tuplets
        .iter()
        .filter(|tuplet| tuplet.tuplet_type == "start")
    {
        // Some files repeat a chord's tuplet start on each of its notes.
        if n.chord.is_some() && stack.iter().any(|open| open.0 == number(tuplet)) {
            continue;
        }
        let printed = |portion: &Option<mx_note::TupletPortion>| {
            portion
                .as_ref()
                .and_then(|portion| portion.tuplet_number.as_ref())
                .map(|number| number.value)
                .filter(|value| *value > 0)
        };
        let (outer_actual, outer_normal) =
            stack.iter().fold((1u32, 1u32), |(actual, normal), open| {
                (actual * u32::from(open.1), normal * u32::from(open.2))
            });
        let own = |combined: u8, outer: u32| -> u8 {
            let combined = u32::from(combined);
            if outer > 1 && combined.is_multiple_of(outer) {
                u8::try_from(combined / outer).unwrap_or(1)
            } else {
                u8::try_from(combined).unwrap_or(1)
            }
        };
        let (combined_actual, combined_normal) =
            n.time_modification.as_ref().map_or((3, 2), |modification| {
                (modification.actual_notes, modification.normal_notes)
            });
        let actual = printed(&tuplet.tuplet_actual).unwrap_or(own(combined_actual, outer_actual));
        let normal = printed(&tuplet.tuplet_normal).unwrap_or(own(combined_normal, outer_normal));
        let bracket = match tuplet.bracket.as_deref() {
            Some("yes") => Some(true),
            Some("no") => Some(false),
            _ => None,
        };
        let shown = match tuplet.show_number.as_deref() {
            Some("both") => TupletNumberShown::Both,
            Some("none") => TupletNumberShown::None,
            _ => TupletNumberShown::Actual,
        };
        let entry = (number(tuplet), actual, normal, bracket, shown);
        stack.push(entry);
        starts.push(entry);
    }
    let mark = |kind: TupletMarkKind, entry: OpenTuplet| TupletMark {
        level: entry.0,
        kind,
        actual: entry.1,
        normal: entry.2,
        bracket: entry.3,
        number: entry.4,
    };
    for tuplet in tuplets.iter().filter(|tuplet| tuplet.tuplet_type == "stop") {
        if let Some(position) = stack.iter().rposition(|open| open.0 == number(tuplet)) {
            stops.push(stack.remove(position));
        }
    }
    starts
        .into_iter()
        .map(|entry| mark(TupletMarkKind::Start, entry))
        .chain(
            stops
                .into_iter()
                .map(|entry| mark(TupletMarkKind::Stop, entry)),
        )
        .collect()
}
