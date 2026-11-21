//! Direct conversion from `musicxml::ScorePartwise` to `legacy::Song`.
//!
//! Entry point: [`musicxml_to_legacy_song`].
//!
//! Converts MusicXML elements directly to the Guitar Pro legacy model without
//! passing through the optimized intermediate representation.

use std::collections::HashMap;

use crate::convert::HeldStrings;
use crate::convert::loss::LossReport;

use crate::{
    audio::midi::{
        ChannelSlots, DEFAULT_PERCUSSION_CHANNEL, assign_effect_channels, default_channel_table,
    },
    model::{
        legacy::{
            beat::{Beat, Voice},
            enums::{BeatStatus, NoteType as LegacyNoteType},
            headers::MeasureHeader,
            key_signature::{
                DURATION_QUARTER_TIME, Duration as LegacyDuration, KeySignature, TimeSignature,
            },
            measure::Measure,
            note::Note as LegacyNote,
            song::Song,
            track::Track,
        },
        musicxml::{
            Part, ScorePartwise, ScoreTimewise,
            measure::MusicData,
            note::{Note as XmlNote, NoteTypeValue},
            part_list::{PartListItem, ScorePart},
        },
    },
};

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

/// Convert a MusicXML [`ScorePartwise`] document into a Guitar Pro [`Song`].
///
/// Maps directly from MusicXML elements without passing through the optimized
/// intermediate model.
pub fn musicxml_to_legacy_song(src: &ScorePartwise) -> Song {
    musicxml_to_legacy_song_with_losses(src).0
}

/// [`musicxml_to_legacy_song`], with what it couldn't keep: notes no free
/// string of their track reaches (out of its range, or every string that
/// reaches them taken by the chord's other notes: GP holds one per string).
pub fn musicxml_to_legacy_song_with_losses(src: &ScorePartwise) -> (Song, LossReport) {
    let mut song = Song::default();
    let mut placement = Placement::default();

    build_metadata(&mut song, src);
    let channel_slots = build_channels(&mut song, src);

    // Extract global tempo from first part's first measure
    let global_tempo = extract_global_tempo(src).unwrap_or(song.tempo);
    song.tempo = global_tempo;

    song.measure_headers = build_measure_headers(src, global_tempo);
    let measure_count = song.measure_headers.len();
    song.tracks = build_tracks(src, measure_count, &channel_slots, &mut placement);

    let mut report = LossReport::new();
    report.note_n("Note on no free string of its track", placement.unplaced);
    (song, report)
}

/// What placing notes on strings keeps from beat to beat, and counts.
#[derive(Default)]
struct Placement {
    /// Per voice (its MusicXML number) of the track: where its tied notes
    /// go on.
    held: HashMap<String, HeldStrings>,
    /// Notes no free string reaches.
    unplaced: usize,
}

/// Convert a MusicXML [`ScoreTimewise`] document into a Guitar Pro [`Song`].
///
/// `score-timewise` and `score-partwise` encode identical musical content with
/// inverse nesting (measure→part vs part→measure). This transposes the timewise
/// document into the equivalent [`ScorePartwise`] — a pure restructuring within
/// the `musicxml` model, via [`ScoreTimewise::into_partwise`] — then reuses
/// [`musicxml_to_legacy_song`]. It never passes through the optimized model.
///
/// The value is consumed because the transpose moves the (non-`Clone`) music
/// data out of the timewise measures rather than duplicating it.
pub fn musicxml_timewise_to_legacy_song(src: ScoreTimewise) -> Song {
    musicxml_to_legacy_song(&src.into_partwise())
}

// ---------------------------------------------------------------------------
// Metadata
// ---------------------------------------------------------------------------

fn build_metadata(song: &mut Song, src: &ScorePartwise) {
    if let Some(work) = &src.work
        && let Some(title) = &work.work_title
    {
        song.name = title.clone();
    }
    if song.name.is_empty()
        && let Some(mt) = &src.movement_title
    {
        song.name = mt.clone();
    }

    let Some(ident) = &src.identification else {
        return;
    };

    for creator in &ident.creators {
        match creator.creator_type.as_deref() {
            Some("composer") => song.artist = creator.value.clone(),
            Some("arranger") => song.author = creator.value.clone(),
            Some("lyricist") => song.words = creator.value.clone(),
            Some("transcriber") => song.writer = creator.value.clone(),
            _ => {}
        }
    }

    if let Some(rights) = ident.rights.first() {
        song.copyright = rights.value.clone();
    }

    if let Some(misc) = &ident.miscellaneous {
        for field in &misc.fields {
            match field.name.as_str() {
                "subtitle" => song.subtitle = field.value.clone(),
                "album" => song.album = field.value.clone(),
                "date" => song.date = field.value.clone(),
                "instructions" => song.instructions = field.value.clone(),
                name if name.starts_with("notice-") => {
                    song.notice.push(field.value.clone());
                }
                _ => {}
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Channels (one per score-part)
// ---------------------------------------------------------------------------

/// Fill the song's 64 channel slots from the parts' `<midi-instrument>`s
/// and return each score part's slot, in part-list order. A part goes in
/// the slot of its `<midi-channel>` on its `<midi-device port>` (or the
/// first port where that channel is still free), so it keeps its channel.
/// Parts without a channel get a free slot (on their port, if they name
/// one) after every part with one has claimed its own. Drum parts ([`ScorePart::is_percussion`]) all go on
/// channel 10.
fn build_channels(song: &mut Song, src: &ScorePartwise) -> Vec<usize> {
    song.channels = default_channel_table();
    let score_parts: Vec<&ScorePart> = src
        .part_list
        .items
        .iter()
        .filter_map(|item| match item {
            PartListItem::ScorePart(sp) => Some(sp),
            _ => None,
        })
        .collect();
    let mut slots = ChannelSlots::default();
    let requests: Vec<Option<(u8, u8, bool)>> = score_parts
        .iter()
        .map(|sp| {
            let midi = sp.midi_instruments.first()?;
            // GP knows a drum track by its channel, so a drum part goes on
            // channel 10 whatever channel it names.
            let percussion = sp.is_percussion();
            let channel = if percussion {
                DEFAULT_PERCUSSION_CHANNEL
            } else {
                midi.midi_channel?.saturating_sub(1)
            };
            Some((part_port(sp).unwrap_or(0), channel, percussion))
        })
        .collect();
    let granted = slots.take_requested(&requests);
    let explicit = slots.place_moved(&requests, &granted);
    let mut part_slots: Vec<usize> = Vec::with_capacity(score_parts.len());
    for (sp, explicit) in score_parts.iter().zip(explicit) {
        let slot = match explicit {
            Some(slot) => slot,
            None if sp.is_percussion() => slots.claim(0, DEFAULT_PERCUSSION_CHANNEL, true),
            // A port without a channel: a free channel on that port.
            None => match part_port(sp) {
                Some(port) => slots.claim(port, 0, false),
                None => slots.claim_any_pitched(),
            },
        };
        // Parts sharing a slot (drum parts on channel 10) share its
        // settings: the first part's.
        let first_on_slot = !part_slots.contains(&slot);
        part_slots.push(slot);
        let Some(channel) = song.channels.get_mut(slot).filter(|_| first_on_slot) else {
            continue;
        };
        let midi = sp.midi_instruments.first();
        // A drum part without a program plays the standard kit, program 0.
        match midi.and_then(|m| m.midi_program) {
            Some(prog) => channel.instrument = (prog as i32).saturating_sub(1),
            None if sp.is_percussion() => channel.instrument = 0,
            None => {}
        }
        let Some(midi) = midi else {
            continue;
        };
        if let Some(vol) = midi.volume {
            channel.volume = (vol / 100.0 * 127.0).round().clamp(0.0, 127.0) as i8;
        }
        if let Some(pan) = midi.pan {
            channel.balance = ((pan / 90.0 * 63.0) + 64.0).round().clamp(0.0, 127.0) as i8;
        }
        if let Some(bank) = midi.midi_bank {
            channel.bank = bank as u8;
        }
    }
    assign_effect_channels(&mut song.channels, &part_slots, &mut slots);
    part_slots
}

/// The 0-based port of the part's first `<midi-instrument>`, from the
/// `<midi-device>` for it (or for every instrument of the part).
fn part_port(sp: &ScorePart) -> Option<u8> {
    let midi = sp.midi_instruments.first()?;
    sp.midi_devices
        .iter()
        .find(|d| d.id.as_deref().is_none_or(|id| id == midi.id))
        .and_then(|d| d.port)
        .map(|p| p.saturating_sub(1))
}

// ---------------------------------------------------------------------------
// Tempo extraction
// ---------------------------------------------------------------------------

fn extract_global_tempo(src: &ScorePartwise) -> Option<i16> {
    let first = first_part(src)?;
    let first_measure = first.measures.first()?;
    for event in &first_measure.music_data {
        match event {
            MusicData::Direction(dir) => {
                if let Some(sound) = &dir.sound
                    && let Some(t) = sound.tempo
                {
                    return Some(t.round() as i16);
                }
            }
            MusicData::Sound(sound) => {
                if let Some(t) = sound.tempo {
                    return Some(t.round() as i16);
                }
            }
            _ => {}
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Measure headers (from first part)
// ---------------------------------------------------------------------------

fn build_measure_headers(src: &ScorePartwise, global_tempo: i16) -> Vec<MeasureHeader> {
    let Some(first) = first_part(src) else {
        return vec![];
    };

    let mut headers = Vec::with_capacity(first.measures.len());
    let mut running_key = KeySignature::default();
    let mut running_time = TimeSignature::default();
    let mut current_tempo = global_tempo;
    let mut start: i64 = DURATION_QUARTER_TIME;

    for (mi, xml_measure) in first.measures.iter().enumerate() {
        let mut tempo_change: Option<i16> = None;
        let mut repeat_open = false;
        let mut repeat_close: i8 = -1;

        for event in &xml_measure.music_data {
            match event {
                MusicData::Attributes(attr) => {
                    if let Some(key) = attr.keys.first()
                        && let Some(fifths) = key.fifths
                    {
                        running_key.key = fifths;
                        running_key.is_minor = key.mode.as_deref() == Some("minor");
                    }
                    if let Some(time) = attr.times.first() {
                        let num = time
                            .beats
                            .as_deref()
                            .unwrap_or("4")
                            .parse::<i8>()
                            .unwrap_or(4);
                        let den = time
                            .beat_type
                            .as_deref()
                            .unwrap_or("4")
                            .parse::<u16>()
                            .unwrap_or(4);
                        running_time = TimeSignature {
                            numerator: num,
                            denominator: LegacyDuration {
                                value: den,
                                ..LegacyDuration::default()
                            },
                            beams: vec![2, 2, 2, 2],
                        };
                    }
                }
                MusicData::Direction(dir) => {
                    if let Some(sound) = &dir.sound
                        && let Some(t) = sound.tempo
                    {
                        let t = t.round() as i16;
                        if mi > 0 {
                            current_tempo = t;
                            tempo_change = Some(t);
                        }
                    }
                }
                MusicData::Sound(sound) => {
                    if let Some(t) = sound.tempo {
                        let t = t.round() as i16;
                        if mi > 0 {
                            current_tempo = t;
                            tempo_change = Some(t);
                        }
                    }
                }
                MusicData::Barline(b) => {
                    if let Some(rep) = &b.repeat {
                        match rep.direction.as_str() {
                            "forward" => repeat_open = true,
                            "backward" => repeat_close = rep.times.unwrap_or(1) as i8,
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }

        let _ = current_tempo; // used to track running tempo

        let header = MeasureHeader {
            number: (mi + 1) as u16,
            start,
            time_signature: running_time.clone(),
            tempo: tempo_change.map(|t| t as i32).unwrap_or(0),
            repeat_open,
            repeat_close,
            key_signature: running_key.clone(),
            ..MeasureHeader::default()
        };

        let beat_duration = DURATION_QUARTER_TIME * 4 / running_time.denominator.value as i64;
        start += running_time.numerator as i64 * beat_duration;

        headers.push(header);
    }

    headers
}

// ---------------------------------------------------------------------------
// Track building
// ---------------------------------------------------------------------------

fn build_tracks(
    src: &ScorePartwise,
    measure_count: usize,
    channel_slots: &[usize],
    placement: &mut Placement,
) -> Vec<Track> {
    let score_parts: Vec<_> = src
        .part_list
        .items
        .iter()
        .filter_map(|item| {
            if let PartListItem::ScorePart(sp) = item {
                Some(sp)
            } else {
                None
            }
        })
        .collect();

    score_parts
        .iter()
        .enumerate()
        .map(|(ti, sp)| {
            let part = src.parts.iter().find(|p| p.id == sp.id);
            let strings = extract_string_tunings(part);
            let percussion = sp.is_percussion();
            let midi_program_gpif = sp
                .midi_instruments
                .first()
                .and_then(|m| m.midi_program)
                .map(|p| i32::from(p.saturating_sub(1)));
            let name = sp
                .part_name
                .as_ref()
                .and_then(|on| on.value.as_deref())
                .unwrap_or("Track")
                .to_string();
            let short_name = sp
                .part_abbreviation
                .as_ref()
                .and_then(|on| on.value.as_deref())
                .unwrap_or("")
                .to_string();

            let mut track = Track {
                number: ti as i32,
                name,
                short_name,
                strings: strings.clone(),
                channel_index: channel_slots.get(ti).copied().unwrap_or(0),
                port: channel_slots
                    .get(ti)
                    .map_or(1, |slot| (slot / 16) as u8 + 1),
                percussion_track: percussion,
                midi_program_gpif,
                ..Track::default()
            };

            if let Some(part) = part {
                let mut divisions: u32 = 960;
                placement.held.clear();
                for (mi, xml_measure) in part.measures.iter().enumerate() {
                    let measure = build_legacy_measure(
                        xml_measure,
                        mi,
                        ti,
                        &strings,
                        &mut divisions,
                        placement,
                    );
                    track.measures.push(measure);
                }
            }

            // Pad with empty measures if the part has fewer measures than headers
            while track.measures.len() < measure_count {
                let mi = track.measures.len();
                track.measures.push(Measure {
                    header_index: mi,
                    track_index: ti,
                    voices: vec![Voice::default()],
                    ..Measure::default()
                });
            }

            track
        })
        .collect()
}

fn extract_string_tunings(part: Option<&Part>) -> Vec<(i8, i8)> {
    if let Some(part) = part
        && let Some(first_measure) = part.measures.first()
    {
        for event in &first_measure.music_data {
            if let MusicData::Attributes(attr) = event {
                for sd in &attr.staff_details {
                    if !sd.staff_tunings.is_empty() {
                        // MusicXML: line 1 = lowest string.
                        // GP: string 1 = highest-pitched.
                        // Reverse so highest-pitched becomes string 1.
                        let mut midis: Vec<i8> = sd
                            .staff_tunings
                            .iter()
                            .map(|st| {
                                pitch_step_to_midi(
                                    &st.tuning_step,
                                    st.tuning_alter,
                                    st.tuning_octave,
                                )
                            })
                            .collect();
                        midis.reverse();
                        return midis
                            .into_iter()
                            .enumerate()
                            .map(|(i, midi)| ((i + 1) as i8, midi))
                            .collect();
                    }
                }
            }
        }
    }
    // Default: standard 6-string guitar (E4 B3 G3 D3 A2 E2)
    vec![(1, 64), (2, 59), (3, 55), (4, 50), (5, 45), (6, 40)]
}

fn pitch_step_to_midi(step: &str, alter: Option<f64>, octave: i8) -> i8 {
    let base: i32 = match step {
        "C" => 0,
        "D" => 2,
        "E" => 4,
        "F" => 5,
        "G" => 7,
        "A" => 9,
        "B" => 11,
        _ => 0,
    };
    let alt = alter.unwrap_or(0.0).round() as i32;
    ((octave as i32 + 1) * 12 + base + alt).clamp(-128, 127) as i8
}

// ---------------------------------------------------------------------------
// Measure → legacy
// ---------------------------------------------------------------------------

fn build_legacy_measure(
    xml_measure: &crate::model::musicxml::measure::Measure,
    header_index: usize,
    track_index: usize,
    strings: &[(i8, i8)],
    divisions: &mut u32,
    placement: &mut Placement,
) -> Measure {
    let voices = build_voices(xml_measure, strings, divisions, placement);
    Measure {
        header_index,
        track_index,
        voices,
        ..Measure::default()
    }
}

// ---------------------------------------------------------------------------
// Voice / beat building
// ---------------------------------------------------------------------------

fn build_voices(
    xml_measure: &crate::model::musicxml::measure::Measure,
    strings: &[(i8, i8)],
    divisions: &mut u32,
    placement: &mut Placement,
) -> Vec<Voice> {
    let mut cursor: i64 = 0;
    let mut last_onset: HashMap<String, i64> = HashMap::new();
    // Collect (voice_str, onset, &XmlNote)
    let mut pending: Vec<(String, i64, &XmlNote)> = vec![];

    for event in &xml_measure.music_data {
        match event {
            MusicData::Attributes(attr) => {
                if let Some(div) = attr.divisions {
                    *divisions = div;
                }
            }
            MusicData::Backup(b) => {
                cursor = (cursor - b.duration as i64).max(0);
            }
            MusicData::Forward(f) => {
                cursor += f.duration as i64;
            }
            MusicData::Note(note) => {
                if note.grace.is_some() {
                    continue; // skip grace notes
                }
                let voice_str = note.voice.clone().unwrap_or_else(|| "1".to_string());
                let onset = if note.chord.is_some() {
                    // Chord note: same onset as preceding note in this voice
                    *last_onset.get(&voice_str).unwrap_or(&cursor)
                } else {
                    let o = cursor;
                    cursor += note.duration.unwrap_or(0) as i64;
                    o
                };
                last_onset.insert(voice_str.clone(), onset);
                pending.push((voice_str, onset, note));
            }
            _ => {}
        }
    }

    // Group by voice, then by onset (consecutive same-onset = chord)
    let mut voices_map: HashMap<String, Vec<(i64, Vec<&XmlNote>)>> = HashMap::new();
    for (voice_str, onset, note) in &pending {
        let beats = voices_map.entry(voice_str.clone()).or_default();
        match beats.last_mut() {
            Some(last) if last.0 == *onset => last.1.push(note),
            _ => beats.push((*onset, vec![note])),
        }
    }

    // Build Voices in sorted voice order
    let mut voice_keys: Vec<String> = voices_map.keys().cloned().collect();
    voice_keys.sort();

    if voice_keys.is_empty() {
        // Empty measure: one voice with a whole-measure rest
        return vec![Voice::default()];
    }

    voice_keys
        .iter()
        .map(|vk| {
            let beats_data = &voices_map[vk];
            let held = placement.held.entry(vk.clone()).or_default();
            let unplaced = &mut placement.unplaced;
            let beats = beats_data
                .iter()
                .map(|(_, notes)| build_beat(notes, strings, *divisions, held, unplaced))
                .collect();
            Voice {
                beats,
                ..Voice::default()
            }
        })
        .collect()
}

/// `held`: where this voice's tied notes go on (updated with this beat's
/// notes); `unplaced`
/// counts the notes no free string reaches.
fn build_beat(
    notes: &[&XmlNote],
    strings: &[(i8, i8)],
    divisions: u32,
    held: &mut HeldStrings,
    unplaced: &mut usize,
) -> Beat {
    let first = notes[0];
    let duration = xml_note_to_duration(first, divisions);

    let all_rests = notes.iter().all(|n| n.rest.is_some());
    if all_rests {
        return Beat {
            duration,
            status: BeatStatus::Rest,
            ..Beat::default()
        };
    }

    // One note per string: those with a <technical> string take theirs
    // first, then each placed by pitch takes a free one.
    let mut taken: Vec<i8> = notes
        .iter()
        .filter_map(|n| xml_tab(n).map(|(string, _)| string))
        .collect();
    // A note tied from another, placed by pitch, keeps that one's string
    // (GP ties a note to the one before it on its string), claimed before
    // the others are placed.
    let presets: Vec<Option<(i8, i16)>> = notes
        .iter()
        .map(|n| {
            let pitch = n.pitch.as_ref().filter(|_| {
                n.rest.is_none()
                    && xml_tab(n).is_none()
                    && n.ties.iter().any(|t| t.tie_type == "stop")
            })?;
            held.claim(xml_pitch_to_midi(pitch), strings, &mut taken)
        })
        .collect();
    let mut legacy_notes: Vec<LegacyNote> = Vec::with_capacity(notes.len());
    for (n, preset) in notes.iter().zip(presets) {
        let placed = xml_note_to_legacy(n, strings, &mut taken, preset);
        match (&placed, &n.pitch) {
            (Some(note), Some(pitch)) => {
                if n.ties.iter().any(|t| t.tie_type == "start") {
                    held.start(xml_pitch_to_midi(pitch), note.string);
                }
            }
            // A pitched note on no string (with none of its own).
            (None, Some(_)) if n.rest.is_none() && xml_tab(n).is_none() => *unplaced += 1,
            _ => {}
        }
        legacy_notes.extend(placed);
    }

    if legacy_notes.is_empty() {
        return Beat {
            duration,
            status: BeatStatus::Rest,
            ..Beat::default()
        };
    }

    Beat {
        notes: legacy_notes,
        duration,
        status: BeatStatus::Normal,
        ..Beat::default()
    }
}

/// A note's explicit string and fret, from its `<technical>`.
fn xml_tab(note: &XmlNote) -> Option<(i8, i16)> {
    note.notations.iter().find_map(|n| {
        n.technical.as_ref().and_then(|tech| {
            if let (Some(s), Some(f)) = (&tech.string, &tech.fret) {
                Some((s.value as i8, f.value as i16))
            } else {
                None
            }
        })
    })
}

/// `preset`: the string and fret already claimed for it (a tied note's).
fn xml_note_to_legacy(
    note: &XmlNote,
    strings: &[(i8, i8)],
    taken: &mut Vec<i8>,
    preset: Option<(i8, i16)>,
) -> Option<LegacyNote> {
    if note.rest.is_some() {
        return None;
    }

    let kind = if note.ties.iter().any(|t| t.tie_type == "stop") {
        LegacyNoteType::Tie
    } else {
        LegacyNoteType::Normal
    };

    // Prefer explicit string/fret from <technical> if present
    let (string_num, fret_val) = if let Some(tab) = xml_tab(note) {
        tab
    } else if let Some(placed) = preset {
        placed
    } else if let Some(pitch) = &note.pitch {
        let placed = crate::convert::free_string_fret(xml_pitch_to_midi(pitch), strings, taken)?;
        taken.push(placed.0);
        placed
    } else {
        return None;
    };

    Some(LegacyNote {
        value: fret_val,
        string: string_num,
        kind,
        ..LegacyNote::default()
    })
}

// ---------------------------------------------------------------------------
// Duration helpers
// ---------------------------------------------------------------------------

fn xml_note_to_duration(note: &XmlNote, divisions: u32) -> LegacyDuration {
    let value = if let Some(nt) = &note.note_type {
        note_type_value_to_u16(nt.value)
    } else if let Some(dur) = note.duration {
        if dur == 0 || divisions == 0 {
            4
        } else {
            let v = ((divisions as f64 * 4.0) / dur as f64).round() as u16;
            match v {
                1 | 2 | 4 | 8 | 16 | 32 | 64 | 128 => v,
                _ => 4,
            }
        }
    } else {
        4
    };

    let dotted = !note.dots.is_empty();
    let (tuplet_enters, tuplet_times) = note
        .time_modification
        .as_ref()
        .map(|tm| (tm.actual_notes, tm.normal_notes))
        .unwrap_or((1, 1));

    LegacyDuration {
        value,
        dotted,
        tuplet_enters,
        tuplet_times,
        ..LegacyDuration::default()
    }
}

fn note_type_value_to_u16(v: NoteTypeValue) -> u16 {
    match v {
        NoteTypeValue::Whole => 1,
        NoteTypeValue::Half => 2,
        NoteTypeValue::Quarter => 4,
        NoteTypeValue::Eighth => 8,
        NoteTypeValue::N16th => 16,
        NoteTypeValue::N32nd => 32,
        NoteTypeValue::N64th => 64,
        NoteTypeValue::N128th => 128,
        _ => 4, // Breve, Long, Maxima, N256th, N512th, N1024th → fallback
    }
}

// ---------------------------------------------------------------------------
// Pitch helpers
// ---------------------------------------------------------------------------

fn xml_pitch_to_midi(pitch: &crate::model::musicxml::note::Pitch) -> i32 {
    let base: i32 = match pitch.step.as_str() {
        "C" => 0,
        "D" => 2,
        "E" => 4,
        "F" => 5,
        "G" => 7,
        "A" => 9,
        "B" => 11,
        _ => 0,
    };
    let alter = pitch.alter.unwrap_or(0.0).round() as i32;
    (pitch.octave as i32 + 1) * 12 + base + alter
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn first_part(src: &ScorePartwise) -> Option<&Part> {
    let first_id = src.part_list.items.iter().find_map(|i| {
        if let PartListItem::ScorePart(sp) = i {
            Some(sp.id.as_str())
        } else {
            None
        }
    })?;
    src.parts.iter().find(|p| p.id == first_id)
}
