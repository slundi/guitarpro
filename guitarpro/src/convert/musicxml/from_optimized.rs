//! Conversion from `optimized::LoadedScore` to `musicxml::ScorePartwise`.
//!
//! Entry point: [`loaded_score_to_score_partwise`].
//!
//! This is the reverse of [`crate::convert::optimized::score_partwise_to_loaded_score`].
//! It converts the compact `optimized` model directly into a MusicXML
//! `score-partwise` document, **without** routing through the legacy `Song`
//! model or any other intermediate representation.
//!
//! The conversion is intentionally focused on the core musical content that the
//! two models share — score header, part list, per-measure attributes
//! (divisions, key, time, clef), tempo, and notes (pitch/rest, duration, dots,
//! tuplet, voice, chord, tie), slurs, dynamics, hairpins, octave shifts and
//! trills. Notation detail that the optimized model carries but that does not
//! survive the forward converter's own round-trip (effects, techniques, most
//! ornaments, tab tunings, lyrics, …) is not re-emitted. The result is
//! therefore lossy, but it reaches a **fixed point**: converting a document
//! `musicxml → optimized → musicxml` once and then again yields identical
//! output.

use super::spans::{BeatMarks, TrackMarks, directions_after, directions_before, track_marks};
use crate::model::{
    musicxml,
    optimized::{
        LoadedScore,
        beat::{Beat, Duration, Tuplet, TupletMark, TupletMarkKind, TupletNumberShown, Voice},
        global::{Instrument, Score},
        metadata::Metadata,
        note::{NoteValue, Ornament, Pitch as OptPitch, PitchStep, TieType},
        spans::BeatRef,
        timeline::MeasureDef,
        track::{Clef as OptClef, Track},
    },
};

/// Divisions per quarter note emitted throughout the document.
///
/// A fixed constant: the value is not derived from the source model, so both the
/// first and second `musicxml → optimized → musicxml` passes emit the same
/// `<divisions>` and note durations (guaranteeing idempotency).
const DIVISIONS: u32 = 480;

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

/// Convert an [`LoadedScore`] into a MusicXML [`ScorePartwise`] document.
pub fn loaded_score_to_score_partwise(loaded: &LoadedScore) -> musicxml::ScorePartwise {
    let score = &loaded.score;

    musicxml::ScorePartwise {
        version: Some("4.0".to_string()),
        work: build_work(&score.metadata),
        movement_number: score.metadata.movement_number.clone(),
        movement_title: None,
        identification: score
            .metadata
            .identification
            .as_ref()
            .map(build_identification),
        defaults: None,
        credits: vec![],
        part_list: build_part_list(score),
        parts: build_parts(score),
    }
}

// ---------------------------------------------------------------------------
// Header
// ---------------------------------------------------------------------------

fn build_work(metadata: &Metadata) -> Option<musicxml::Work> {
    let title = if metadata.title.is_empty() {
        None
    } else {
        Some(metadata.title.clone())
    };
    let number = metadata.work.as_ref().and_then(|work| work.number.clone());
    if title.is_none() && number.is_none() {
        return None;
    }
    Some(musicxml::Work {
        work_number: number,
        work_title: title,
        opus: None,
    })
}

fn build_identification(
    id: &crate::model::optimized::metadata::Identification,
) -> musicxml::identification::Identification {
    use musicxml::identification::{Creator, Encoding, Identification, MiscellaneousField, Rights};

    let creators = id
        .creators
        .iter()
        .map(|creator| Creator {
            creator_type: Some(creator.role.clone()),
            value: creator.name.clone(),
        })
        .collect();

    let rights = id
        .rights
        .iter()
        .map(|value| Rights {
            rights_type: None,
            value: value.clone(),
        })
        .collect::<Vec<_>>();

    let encoding = if id.encoding_software.is_some() || id.encoding_date.is_some() {
        Some(Encoding {
            encoding_date: id.encoding_date.clone(),
            encoders: vec![],
            software: id.encoding_software.clone().into_iter().collect(),
            encoding_description: vec![],
            supports: vec![],
        })
    } else {
        None
    };

    let miscellaneous = if id.miscellaneous.is_empty() {
        None
    } else {
        Some(musicxml::identification::Miscellaneous {
            fields: id
                .miscellaneous
                .iter()
                .map(|(name, value)| MiscellaneousField {
                    name: name.clone(),
                    value: value.clone(),
                })
                .collect(),
        })
    };

    Identification {
        creators,
        rights,
        encoding,
        source: id.source.clone(),
        relations: vec![],
        miscellaneous,
    }
}

// ---------------------------------------------------------------------------
// Part list
// ---------------------------------------------------------------------------

fn build_part_list(score: &Score) -> musicxml::part_list::PartList {
    use musicxml::part_list::{MidiInstrument, PartListItem, PartName, ScoreInstrument, ScorePart};

    let items = score
        .tracks
        .iter()
        .enumerate()
        .map(|(track_idx, track)| {
            let part_id = format!("P{}", track_idx + 1);
            let instrument_id = format!("P{}-I1", track_idx + 1);
            let instrument: Option<&Instrument> =
                score.instruments.get(track.instrument.0 as usize);

            let midi_instrument = MidiInstrument {
                id: instrument_id.clone(),
                // optimized MIDI channel/program are 0-based; MusicXML is 1-based.
                midi_channel: Some(
                    instrument
                        .map(|ins| ins.midi_channel)
                        .unwrap_or(0)
                        .saturating_add(1),
                ),
                midi_name: None,
                midi_bank: instrument.and_then(|ins| ins.midi_bank),
                midi_program: Some(
                    instrument
                        .map(|ins| ins.midi_program)
                        .unwrap_or(0)
                        .saturating_add(1),
                ),
                midi_unpitched: None,
                volume: None,
                pan: None,
                elevation: None,
            };

            let abbreviation = instrument
                .and_then(|ins| ins.abbreviation.clone())
                .filter(|s| !s.is_empty());

            let midi_devices = super::metadata::midi_port_device(
                &instrument_id,
                instrument.map_or(0, |ins| ins.midi_port),
            );
            PartListItem::ScorePart(ScorePart {
                id: part_id,
                identification: None,
                part_name: Some(PartName {
                    print_object: None,
                    justify: None,
                    value: Some(track.name.clone()),
                }),
                part_name_display: None,
                part_abbreviation: abbreviation.map(|value| PartName {
                    print_object: None,
                    justify: None,
                    value: Some(value),
                }),
                part_abbreviation_display: None,
                groups: vec![],
                score_instruments: vec![ScoreInstrument {
                    id: instrument_id,
                    instrument_name: track.name.clone(),
                    instrument_abbreviation: None,
                    // The instrument's own sound; a drum part without one
                    // is marked as a drum set, which every import reads as
                    // drums (a single `<midi-unpitched>` would make other
                    // readers play every hit as that one note).
                    instrument_sound: instrument.and_then(|ins| {
                        ins.instrument_sound.clone().or_else(|| {
                            matches!(
                                ins.kind,
                                crate::model::optimized::global::InstrumentKind::Percussion
                            )
                            .then(|| String::from("drum.group.set"))
                        })
                    }),
                    solo: None,
                    ensemble: None,
                }],
                players: vec![],
                midi_devices,
                midi_instruments: vec![midi_instrument],
            })
        })
        .collect();

    musicxml::part_list::PartList { items }
}

// ---------------------------------------------------------------------------
// Parts
// ---------------------------------------------------------------------------

fn build_parts(score: &Score) -> Vec<musicxml::Part> {
    let measure_count = score.timeline.len();

    score
        .tracks
        .iter()
        .enumerate()
        .map(|(track_idx, track)| {
            let mut marks = track_marks(track);
            let measures = (0..measure_count)
                .map(|measure_idx| build_measure(score, track, track_idx, measure_idx, &mut marks))
                .collect();
            musicxml::Part {
                id: format!("P{}", track_idx + 1),
                measures,
            }
        })
        .collect()
}

fn build_measure(
    score: &Score,
    track: &Track,
    track_idx: usize,
    measure_idx: usize,
    marks: &mut TrackMarks,
) -> musicxml::measure::Measure {
    use musicxml::measure::MusicData;

    let measure_def = score.timeline.get(measure_idx);
    let mut music_data: Vec<MusicData> = vec![];

    // --- Attributes: divisions + clefs on measure 0; key/time on any change ---
    if let Some(attrs) = build_attributes(score, track, measure_idx, measure_def) {
        music_data.push(MusicData::Attributes(attrs));
    }

    // --- Tempo (first track only, when the timeline records a change) ---
    if track_idx == 0
        && let Some(tempo) = measure_def.and_then(|md| md.tempo)
    {
        music_data.push(MusicData::Sound(make_sound_tempo(tempo)));
    }

    // --- Voices → notes ---
    music_data.extend(build_voices(track, measure_idx, marks));

    let number = measure_def
        .map(|md| md.index.0 + 1)
        .unwrap_or((measure_idx + 1) as u16);

    musicxml::measure::Measure {
        number: number.to_string(),
        implicit: None,
        non_controlling: None,
        width: None,
        text: None,
        id: None,
        music_data,
    }
}

fn build_attributes(
    score: &Score,
    track: &Track,
    measure_idx: usize,
    measure_def: Option<&MeasureDef>,
) -> Option<musicxml::attributes::Attributes> {
    use musicxml::attributes::{Attributes, Key, Time};

    let is_first = measure_idx == 0;
    let time_sig = measure_def.and_then(|md| md.time_signature);
    let key_sig = measure_def.and_then(|md| md.key_signature);
    // A clef change taking effect here (on the track's first staff).
    let clef_change = measure_def
        .and_then(|md| track.measures.get(&md.index))
        .and_then(|data| data.clef);

    // Nothing to emit unless it's the first measure or a signature or clef
    // change.
    if !is_first && time_sig.is_none() && key_sig.is_none() && clef_change.is_none() {
        return None;
    }

    let keys = key_sig
        .map(|ks| {
            vec![Key {
                number: None,
                print_object: None,
                cancel: None,
                fifths: Some(ks.fifths()),
                mode: Some(ks.mode.name().to_string()),
                key_steps: vec![],
                key_alters: vec![],
                key_accidentals: vec![],
                key_octaves: vec![],
            }]
        })
        .unwrap_or_default();

    let times = time_sig
        .map(|ts| {
            vec![Time {
                number: None,
                symbol: None,
                separator: None,
                print_object: None,
                beats: Some(ts.numerator.to_string()),
                beat_type: Some(ts.denominator.to_string()),
                senza_misura: None,
                interchangeable: None,
            }]
        })
        .unwrap_or_default();

    let clefs = if is_first {
        build_clefs(score, track)
    } else {
        let number = (track.staves.len() > 1).then_some(1);
        clef_change
            .map(|clef| vec![make_clef(clef, number)])
            .unwrap_or_default()
    };

    Some(Attributes {
        divisions: if is_first { Some(DIVISIONS) } else { None },
        keys,
        times,
        staves: None,
        part_symbol: None,
        instruments: None,
        clefs,
        staff_details: vec![],
        transposes: vec![],
        for_parts: vec![],
        directives: vec![],
        measure_styles: vec![],
    })
}

fn build_clefs(score: &Score, track: &Track) -> Vec<musicxml::attributes::Clef> {
    let multi = track.staves.len() > 1;
    // The first measure's own clef (first staff) wins over the staff's.
    let first_measure_clef = score
        .timeline
        .first()
        .and_then(|md| track.measures.get(&md.index))
        .and_then(|data| data.clef);
    track
        .staves
        .iter()
        .enumerate()
        .filter_map(|(staff_idx, staff_id)| {
            let staff = score.staves.get(staff_id.0 as usize)?;
            let number = if multi {
                Some((staff_idx + 1) as u8)
            } else {
                None
            };
            let clef = if staff_idx == 0 {
                first_measure_clef.unwrap_or(staff.clef)
            } else {
                staff.clef
            };
            Some(make_clef(clef, number))
        })
        .collect()
}

pub(crate) fn make_clef(clef: OptClef, number: Option<u8>) -> musicxml::attributes::Clef {
    let (sign, line) = match clef {
        OptClef::Treble => ("G", Some(2)),
        OptClef::Bass => ("F", Some(4)),
        OptClef::Alto => ("C", Some(3)),
        OptClef::Tenor => ("C", Some(4)),
        OptClef::Percussion => ("percussion", None),
        OptClef::Tab => ("TAB", None),
        OptClef::Treble8vb | OptClef::Treble8va | OptClef::Treble15mb | OptClef::Treble15ma => {
            ("G", Some(2))
        }
        OptClef::Bass8vb | OptClef::Bass8va | OptClef::Bass15mb | OptClef::Bass15ma => {
            ("F", Some(4))
        }
    };
    musicxml::attributes::Clef {
        number,
        additional: None,
        size: None,
        after_barline: None,
        print_object: None,
        sign: sign.to_string(),
        line,
        clef_octave_change: Some(clef.octave_change()).filter(|&octaves| octaves != 0),
    }
}

// ---------------------------------------------------------------------------
// Voices → notes
// ---------------------------------------------------------------------------

fn build_voices(
    track: &Track,
    measure_idx: usize,
    marks: &mut TrackMarks,
) -> Vec<musicxml::measure::MusicData> {
    use musicxml::measure::{Backup, MusicData};

    let mut result: Vec<MusicData> = vec![];

    let Some(measure_data) = track
        .measures
        .get(&crate::model::optimized::global::MeasureIndex(
            measure_idx as u16,
        ))
    else {
        return result;
    };

    // Deterministic voice order (HashMap iteration is unordered).
    let mut voice_ids: Vec<u8> = measure_data.voices.keys().copied().collect();
    voice_ids.sort_unstable();

    let mut prev_voice_ticks: u32 = 0;
    for (voice_pos, voice_id) in voice_ids.iter().enumerate() {
        let Some(voice) = measure_data.voices.get(voice_id) else {
            continue;
        };

        // Rewind the time cursor to the measure start before voices 2+.
        if voice_pos > 0 && prev_voice_ticks > 0 {
            result.push(MusicData::Backup(Backup {
                duration: prev_voice_ticks,
            }));
        }

        let voice_num = (voice_pos + 1).to_string();
        prev_voice_ticks = {
            let at = |beat| BeatRef {
                measure: measure_data.measure_index,
                voice: *voice_id,
                beat,
            };
            emit_voice(voice, &voice_num, at, marks, &mut result)
        };
    }

    result
}

/// Emit one voice's beats as note events, returning the total ticks consumed.
fn emit_voice(
    voice: &Voice,
    voice_num: &str,
    at: impl Fn(usize) -> BeatRef,
    marks: &mut TrackMarks,
    out: &mut Vec<musicxml::measure::MusicData>,
) -> u32 {
    use musicxml::measure::MusicData;

    let mut total_ticks: u32 = 0;
    let mut beats: Vec<(usize, &Beat)> = voice.beats.iter().enumerate().collect();
    beats.sort_by_key(|(_, beat)| beat.tick_offset);

    for (index, beat) in beats {
        let mut beat_marks = marks.get_mut(&at(index));
        out.extend(directions_before(
            beat,
            beat_marks.as_deref_mut(),
            voice_num,
        ));
        let divisions = beat.duration.ticks(DIVISIONS);
        total_ticks += divisions;

        if beat.is_staff_rest() {
            let mut rest = make_note(
                None,
                false,
                false,
                divisions,
                &beat.duration,
                None,
                voice_num,
            );
            rest.notations = beat_notations(beat, beat_marks.as_deref_mut());
            out.push(MusicData::Note(rest));
            out.extend(directions_after(beat_marks, voice_num));
            continue;
        }

        let mut first = true;
        for note in &beat.notes {
            let Some(pitch) = note.pitch else {
                continue;
            };
            let mut written = make_note(
                Some(pitch),
                false,
                !first, // chord flag on all but the first note
                divisions,
                &beat.duration,
                note.tie,
                voice_num,
            );
            // The beat's tuplet brackets, slurs and wavy lines go on its
            // first note.
            if first {
                written.notations = beat_notations(beat, beat_marks.as_deref_mut());
            }
            first = false;
            out.push(MusicData::Note(written));
        }
        out.extend(directions_after(beat_marks, voice_num));
    }

    total_ticks
}

#[allow(clippy::too_many_arguments)]
fn make_note(
    pitch: Option<OptPitch>,
    _cue: bool,
    is_chord: bool,
    divisions: u32,
    duration: &Duration,
    tie: Option<TieType>,
    voice: &str,
) -> musicxml::note::Note {
    use musicxml::note::{Dot, NoteType, Rest, Tie};

    let (pitch_out, rest_out) = match pitch {
        Some(pitch) => (Some(pitch_out(&pitch)), None),
        None => (
            None,
            Some(Rest {
                measure: None,
                display_step: None,
                display_octave: None,
            }),
        ),
    };

    // A tie's stop goes before the next one's start.
    let ties = [
        tie.is_some_and(TieType::ends_tie).then_some("stop"),
        tie.is_some_and(TieType::starts_tie).then_some("start"),
    ]
    .into_iter()
    .flatten()
    .map(|tie_type| Tie {
        tie_type: tie_type.to_string(),
        time_only: None,
    })
    .collect();

    let dots = (0..duration.dots)
        .map(|_| Dot {
            default_x: None,
            default_y: None,
            placement: None,
        })
        .collect();

    musicxml::note::Note {
        grace: None,
        cue: None,
        pitch: pitch_out,
        rest: rest_out,
        unpitched: None,
        chord: if is_chord { Some(()) } else { None },
        duration: Some(divisions),
        ties,
        footnote: None,
        level: None,
        instrument: None,
        voice: Some(voice.to_string()),
        note_type: Some(NoteType {
            size: None,
            value: note_value_to_type(duration.base),
        }),
        dots,
        accidental: None,
        time_modification: build_time_modification(duration),
        stem: None,
        notehead: None,
        notehead_text: None,
        staff: None,
        beams: vec![],
        notations: vec![],
        lyrics: vec![],
        play: None,
        listen: None,
        print_object: None,
        print_dot: None,
        print_spacing: None,
        print_lyric: None,
        dynamics: None,
        end_dynamics: None,
        attack: None,
        release_time: None,
        default_x: None,
        default_y: None,
        time_only: None,
        pizzicato: None,
        id: None,
    }
}

fn make_sound_tempo(tempo: f32) -> musicxml::direction::Sound {
    musicxml::direction::Sound {
        tempo: Some(tempo as f64),
        dynamics: None,
        dacapo: None,
        segno: None,
        dalsegno: None,
        coda: None,
        tocoda: None,
        divisions: None,
        forward_repeat: None,
        fine: None,
        time_only: None,
        pizzicato: None,
        pan: None,
        elevation: None,
        damper_pedal: None,
        soft_pedal: None,
        sostenuto_pedal: None,
        id: None,
        midi_devices: vec![],
        midi_instruments: vec![],
        plays: vec![],
        swing: None,
        offset: None,
    }
}

// ---------------------------------------------------------------------------
// Pitch / duration / key helpers
// ---------------------------------------------------------------------------

fn pitch_out(pitch: &OptPitch) -> musicxml::note::Pitch {
    let step = match pitch.step {
        PitchStep::C => "C",
        PitchStep::D => "D",
        PitchStep::E => "E",
        PitchStep::F => "F",
        PitchStep::G => "G",
        PitchStep::A => "A",
        PitchStep::B => "B",
    };
    musicxml::note::Pitch {
        step: step.to_string(),
        alter: if pitch.alter != 0 {
            Some(pitch.alter as f64)
        } else {
            None
        },
        octave: pitch.octave as i8,
    }
}

/// The MusicXML `<type>` of a note value; a non-standard one is written
/// as a quarter.
fn note_value_to_type(value: NoteValue) -> musicxml::note::NoteTypeValue {
    use musicxml::note::NoteTypeValue as T;
    match value {
        NoteValue::Whole => T::Whole,
        NoteValue::Half => T::Half,
        NoteValue::Quarter => T::Quarter,
        NoteValue::Eighth => T::Eighth,
        NoteValue::Sixteenth => T::N16th,
        NoteValue::ThirtySecond => T::N32nd,
        NoteValue::SixtyFourth => T::N64th,
        NoteValue::HundredTwentyEighth => T::N128th,
        NoteValue::Other(_) => T::Quarter,
    }
}

/// A beat's notations: its slurs, tuplets, trill and wavy lines.
fn beat_notations(beat: &Beat, marks: Option<&mut BeatMarks>) -> Vec<musicxml::note::Notations> {
    use musicxml::note::{Notations, Ornaments, PlacedEmpty};
    let (slurs, wavy_lines) = marks.map_or_else(Default::default, |marks| {
        (
            std::mem::take(&mut marks.slurs),
            std::mem::take(&mut marks.wavy_lines),
        )
    });
    let tuplets = tuplets(&beat.tuplet_marks);
    let trill = beat
        .notes
        .iter()
        .any(|note| note.ornaments.contains(&Ornament::Trill));
    let ornaments = (trill || !wavy_lines.is_empty()).then(|| Ornaments {
        trill_mark: trill.then_some(PlacedEmpty {
            placement: None,
            default_x: None,
            default_y: None,
        }),
        turn: None,
        delayed_turn: None,
        inverted_turn: None,
        delayed_inverted_turn: None,
        vertical_turn: None,
        inverted_vertical_turn: None,
        shake: None,
        wavy_lines,
        mordent: None,
        inverted_mordent: None,
        schleifer: None,
        tremolo: None,
        haydn: None,
        other_ornament: None,
        accidental_marks: vec![],
    });
    if slurs.is_empty() && tuplets.is_empty() && ornaments.is_none() {
        return Vec::new();
    }
    vec![Notations {
        print_object: None,
        footnote: None,
        level: None,
        tied: Vec::new(),
        slurs,
        tuplets,
        glissandos: Vec::new(),
        slides: Vec::new(),
        ornaments,
        technical: None,
        articulations: Vec::new(),
        dynamics: Vec::new(),
        fermatas: Vec::new(),
        arpeggiate: None,
        non_arpeggiate: None,
        accidental_marks: Vec::new(),
        other_notations: Vec::new(),
    }]
}

/// A beat's tuplet marks as `<tuplet>`s, each with its own ratio
/// printed (`<tuplet-actual>`/`<tuplet-normal>`), so nesting survives.
fn tuplets(marks: &[TupletMark]) -> Vec<musicxml::note::Tuplet> {
    use musicxml::note::{TupletNumber, TupletPortion};
    let portion = |value: u8| {
        Some(TupletPortion {
            tuplet_number: Some(TupletNumber {
                font_size: None,
                value,
            }),
            tuplet_type: None,
            tuplet_dots: Vec::new(),
        })
    };
    marks
        .iter()
        .map(|mark| {
            let start = mark.kind == TupletMarkKind::Start;
            musicxml::note::Tuplet {
                tuplet_type: if start { "start" } else { "stop" }.to_string(),
                number: Some(mark.level),
                bracket: mark
                    .bracket
                    .filter(|_| start)
                    .map(|bracket| if bracket { "yes" } else { "no" }.to_string()),
                show_number: match mark.number {
                    TupletNumberShown::Actual => None,
                    TupletNumberShown::Both => Some("both".to_string()),
                    TupletNumberShown::None => Some("none".to_string()),
                }
                .filter(|_| start),
                show_type: None,
                placement: None,
                tuplet_actual: if start { portion(mark.actual) } else { None },
                tuplet_normal: if start { portion(mark.normal) } else { None },
            }
        })
        .collect()
}

fn build_time_modification(duration: &Duration) -> Option<musicxml::note::TimeModification> {
    let Tuplet { actual, normal } = duration.tuplet?;
    Some(musicxml::note::TimeModification {
        actual_notes: actual,
        normal_notes: normal,
        normal_type: None,
        normal_dots: vec![],
    })
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn dur(base: NoteValue, dots: u8, tuplet: Option<Tuplet>) -> Duration {
        Duration { base, dots, tuplet }
    }

    #[test]
    fn note_values_map_to_denominators() {
        assert_eq!(NoteValue::Whole.denominator(), 1);
        assert_eq!(NoteValue::Quarter.denominator(), 4);
        assert_eq!(NoteValue::SixtyFourth.denominator(), 64);
        assert_eq!(NoteValue::Other(3).denominator(), 3);
        // Other(0) must not become a divide-by-zero.
        assert_eq!(NoteValue::Other(0).denominator(), 1);
    }

    #[test]
    fn quarter_note_is_one_division_unit() {
        assert_eq!(dur(NoteValue::Quarter, 0, None).ticks(DIVISIONS), DIVISIONS);
    }

    #[test]
    fn whole_note_is_four_division_units() {
        assert_eq!(
            dur(NoteValue::Whole, 0, None).ticks(DIVISIONS),
            DIVISIONS * 4
        );
    }

    #[test]
    fn dotted_quarter_adds_half() {
        assert_eq!(
            dur(NoteValue::Quarter, 1, None).ticks(DIVISIONS),
            DIVISIONS + DIVISIONS / 2
        );
    }

    #[test]
    fn double_dotted_quarter_adds_half_then_quarter() {
        assert_eq!(
            dur(NoteValue::Quarter, 2, None).ticks(DIVISIONS),
            DIVISIONS + DIVISIONS / 2 + DIVISIONS / 4
        );
    }

    #[test]
    fn triplet_eighth_scales_by_two_thirds() {
        // Eighth = DIVISIONS/2; triplet 3:2 → * 2 / 3.
        let tuplet = Tuplet {
            actual: 3,
            normal: 2,
        };
        let base = DIVISIONS / 2;
        assert_eq!(
            (dur(NoteValue::Eighth, 0, Some(tuplet))).ticks(DIVISIONS),
            base * 2 / 3
        );
    }

    #[test]
    fn note_value_to_type_roundtrips_supported_values() {
        use musicxml::note::NoteTypeValue as T;
        assert_eq!(note_value_to_type(NoteValue::Whole), T::Whole);
        assert_eq!(note_value_to_type(NoteValue::Sixteenth), T::N16th);
        assert_eq!(note_value_to_type(NoteValue::ThirtySecond), T::N32nd);
        assert_eq!(note_value_to_type(NoteValue::SixtyFourth), T::N64th);
    }

    #[test]
    fn pitch_out_natural_has_no_alter() {
        let pitch = OptPitch {
            step: PitchStep::C,
            alter: 0,
            octave: 4,
        };
        let out = pitch_out(&pitch);
        assert_eq!(out.step, "C");
        assert_eq!(out.octave, 4);
        assert!(out.alter.is_none());
    }

    #[test]
    fn pitch_out_sharp_has_positive_alter() {
        let pitch = OptPitch {
            step: PitchStep::F,
            alter: 1,
            octave: 5,
        };
        let out = pitch_out(&pitch);
        assert_eq!(out.step, "F");
        assert_eq!(out.alter, Some(1.0));
        assert_eq!(out.octave, 5);
    }

    #[test]
    fn time_modification_none_without_tuplet() {
        assert!(build_time_modification(&dur(NoteValue::Quarter, 0, None)).is_none());
    }

    #[test]
    fn time_modification_some_with_tuplet() {
        let tuplet = Tuplet {
            actual: 3,
            normal: 2,
        };
        let tm = build_time_modification(&dur(NoteValue::Eighth, 0, Some(tuplet))).unwrap();
        assert_eq!(tm.actual_notes, 3);
        assert_eq!(tm.normal_notes, 2);
    }

    #[test]
    fn clef_signs_map_correctly() {
        assert_eq!(make_clef(OptClef::Treble, None).sign, "G");
        assert_eq!(make_clef(OptClef::Bass, None).sign, "F");
        assert_eq!(make_clef(OptClef::Tab, Some(2)).sign, "TAB");
        assert_eq!(make_clef(OptClef::Tab, Some(2)).number, Some(2));
        assert_eq!(make_clef(OptClef::Percussion, None).sign, "percussion");
    }
}
