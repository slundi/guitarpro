use std::collections::HashMap;

use crate::audio::midi::{ChannelSlots, DEFAULT_PERCUSSION_CHANNEL, default_channel_table};
use crate::io::gpif::*;
use crate::io::gpif_notes::{place_pitches, read_pitch};
use crate::model::gpif_chord::GpifChordItem;
use crate::model::legacy::{
    beat::{Beat as SongBeat, Hairpin, Legato, Voice as SongVoice},
    effects::*,
    enums::*,
    headers::{Marker, MeasureHeader},
    key_signature::*,
    measure::Measure,
    note::Note as SongNote,
    song::*,
    track::Track as SongTrack,
};

pub trait SongGpifOps {
    fn read_gpif(&mut self, gpif: &Gpif);
}

// ---------------------------------------------------------------------------
// Helper functions
// ---------------------------------------------------------------------------

/// Extract the tempo number from a Tempo automation's `<Value>`, e.g. the
/// `125` in `<Value>125 2</Value>`. The value may be plain text (`Tempo`) or a
/// structured element (`SyncPoint` wraps `<BarIndex>`, `<ModifiedTempo>`, …);
/// [`AutomationValue`] collects both shapes into a list of text items.
fn automation_tempo(auto: &Automation) -> Option<&str> {
    auto.value
        .as_ref()
        .and_then(|v| v.items.first())
        .and_then(|s| s.split_whitespace().next())
}

/// A track's MIDI output: GP6's `<GeneralMidi>` or GP7's `<MidiConnection>`.
fn track_midi(track: &Track) -> Option<&GeneralMidi> {
    track
        .general_midi
        .as_ref()
        .or(track.midi_connection.as_ref())
}

/// A GP7 track's program from the sound it starts with: the one its
/// earliest `Sound` automation in bar 0 names (`path;name;role`), else its
/// first sound.
fn starting_sound_program(track: &crate::io::gpif::Track) -> Option<i32> {
    let sounds = &track.sounds.as_ref()?.sounds;
    let selected = track
        .automations
        .iter()
        .flat_map(|a| &a.automations)
        .filter(|a| a.automation_type == "Sound" && a.bar == 0)
        .min_by(|a, b| a.position.total_cmp(&b.position))
        .and_then(|a| a.value.as_ref())
        .map(|value| value.items.concat())
        .and_then(|value| {
            let mut parts = value.split(';');
            let path = parts.next().unwrap_or_default().trim().to_owned();
            let name = parts.next().unwrap_or_default().trim().to_owned();
            sounds.iter().find(|sound| {
                sound.name.as_deref().map(str::trim) == Some(name.as_str())
                    && sound.path.as_deref().unwrap_or_default().trim() == path
            })
        });
    selected
        .or(sounds.first())
        .and_then(|sound| sound.midi.as_ref())
        .and_then(|midi| midi.program)
}

/// Whether a GPIF track is a drum track: GP7 marks a drum kit by its
/// instrument set's type, GP6 (and GP7) by MIDI channel 10.
fn track_is_percussion(track: &crate::io::gpif::Track) -> bool {
    track
        .instrument_set
        .as_ref()
        .and_then(|set| set.kind.as_deref())
        .is_some_and(|kind| kind == "drumKit")
        || track_midi(track)
            .and_then(|gm| gm.primary_channel)
            .is_some_and(|channel| channel == i32::from(DEFAULT_PERCUSSION_CHANNEL))
}

/// Each track's slot among the 64 legacy channels and the slot of its
/// effect channel; GPIF numbers ports and channels from 0.
///
/// Tracks get the channel they name where it is free (drum tracks share
/// channel 10). Such a track keeps the effect channel it names unless that
/// is the drum channel or another track's channel; those effect channels
/// are taken next. Tracks whose channel was taken, then tracks without
/// one, get a free channel after that, so none lands on a channel a track
/// names. The other effect channels are handed out last (a drum track's
/// is its own), so none lands on a track's channel.
fn assign_track_slots(gpif: &Gpif) -> Vec<(usize, usize)> {
    let tracks = &gpif.tracks.tracks;
    let drum = usize::from(DEFAULT_PERCUSSION_CHANNEL);
    let mut slots = ChannelSlots::default();
    // Each track's port, channel and drum flag, if it names a channel.
    let requests: Vec<Option<(u8, u8, bool)>> = tracks
        .iter()
        .map(|track| {
            let gm = track_midi(track)?;
            let primary = gm.primary_channel?.clamp(0, 15) as u8;
            let port = gm.port.unwrap_or(0).clamp(0, 3) as u8;
            Some((port, primary, track_is_percussion(track)))
        })
        .collect();
    let granted = slots.take_requested(&requests);
    let named_effects: Vec<Option<usize>> = tracks
        .iter()
        .zip(&granted)
        .map(|(track, slot)| {
            let slot = (*slot)?;
            let secondary = track_midi(track)?.secondary_channel?.clamp(0, 15) as usize;
            let effect = slot - slot % 16 + secondary;
            let mains_elsewhere = granted.iter().flatten().any(|&main| main == effect);
            (slot % 16 != drum && secondary != drum && (effect == slot || !mains_elsewhere))
                .then_some(effect)
        })
        .collect();
    for &effect in named_effects.iter().flatten() {
        slots.mark(effect);
    }
    let moved = slots.place_moved(&requests, &granted);
    let mains: Vec<usize> = tracks
        .iter()
        .zip(moved)
        .map(|(track, slot)| {
            slot.unwrap_or_else(|| {
                if track_is_percussion(track) {
                    slots.claim(0, DEFAULT_PERCUSSION_CHANNEL, true)
                } else {
                    slots.claim_any_pitched()
                }
            })
        })
        .collect();
    mains
        .into_iter()
        .zip(named_effects)
        .map(|(slot, named)| {
            let effect = if slot % 16 == drum {
                slot
            } else {
                named.unwrap_or_else(|| slots.claim_effect(slot))
            };
            (slot, effect)
        })
        .collect()
}

/// Convert GPIF note value string to Duration.value.
/// Falls back to Quarter (4) for unknown values.
fn note_value_to_duration(s: &str) -> u16 {
    match s {
        "Whole" => 1,
        "Half" => 2,
        "Quarter" => 4,
        "Eighth" => 8,
        "16th" => 16,
        "32nd" => 32,
        "64th" => 64,
        "128th" => 128,
        _ => {
            eprintln!(
                "Warning: unknown GPIF note value '{}', defaulting to Quarter",
                s
            );
            4
        }
    }
}

/// Parse space-separated integer IDs from a string.
fn parse_ids(s: &str) -> Vec<i32> {
    s.split_whitespace()
        .filter_map(|tok| tok.parse::<i32>().ok())
        .collect()
}

/// Parse slide flags bitmask into a list of `SlideType` values.
///
/// Uses the same encoding as GP5 binary format:
/// - bit 0 (0x01): Shift slide to next note
/// - bit 1 (0x02): Legato slide to next note
/// - bit 2 (0x04): Slide out downwards
/// - bit 3 (0x08): Slide out upwards
/// - bit 4 (0x10): Slide in from below
/// - bit 5 (0x20): Slide in from above
fn parse_slide_flags(flags: i32) -> Vec<SlideType> {
    let mut v = Vec::with_capacity(6);
    if (flags & 0x01) != 0 {
        v.push(SlideType::ShiftSlideTo);
    }
    if (flags & 0x02) != 0 {
        v.push(SlideType::LegatoSlideTo);
    }
    if (flags & 0x04) != 0 {
        v.push(SlideType::OutDownwards);
    }
    if (flags & 0x08) != 0 {
        v.push(SlideType::OutUpWards);
    }
    if (flags & 0x10) != 0 {
        v.push(SlideType::IntoFromBelow);
    }
    if (flags & 0x20) != 0 {
        v.push(SlideType::IntoFromAbove);
    }
    v
}

/// Parse a GPIF harmonic type string (e.g. "Natural", "Artificial", "Pinch")
/// into a `HarmonicEffect`. Falls back to `Natural` for unrecognised values.
/// "Feedback" is mapped to `Pinch` as Guitar Pro treats them equivalently.
fn parse_harmonic_type(htype: &str) -> HarmonicEffect {
    let kind = match htype {
        "Natural" => HarmonicType::Natural,
        "Artificial" => HarmonicType::Artificial,
        "Pinch" => HarmonicType::Pinch,
        "Tap" | "Tapped" => HarmonicType::Tapped,
        "Semi" => HarmonicType::Semi,
        "Feedback" => HarmonicType::Pinch,
        _ => HarmonicType::Natural,
    };
    HarmonicEffect {
        kind,
        ..Default::default()
    }
}

/// Build bend effect from GPIF origin/destination values (float, in 1/100 semitone).
/// The points of a GPIF bend or whammy bar curve: values in hundredths of
/// a whole tone, offsets in hundredths of the note.
#[derive(Default)]
struct CurvePoints {
    origin_value: Option<f64>,
    middle_value: Option<f64>,
    destination_value: Option<f64>,
    origin_offset: Option<f64>,
    middle_offset1: Option<f64>,
    middle_offset2: Option<f64>,
    destination_offset: Option<f64>,
}

impl CurvePoints {
    /// Takes the property `name` (without its `Bend` or `WhammyBar`
    /// prefix); others are left out.
    fn take(&mut self, name: &str, value: Option<f64>) {
        let slot = match name {
            "OriginValue" => &mut self.origin_value,
            "MiddleValue" => &mut self.middle_value,
            "DestinationValue" => &mut self.destination_value,
            "OriginOffset" => &mut self.origin_offset,
            "MiddleOffset1" => &mut self.middle_offset1,
            "MiddleOffset2" => &mut self.middle_offset2,
            "DestinationOffset" => &mut self.destination_offset,
            _ => return,
        };
        *slot = value;
    }

    /// Its points on GP3–5's grid (twelfths of the note, quarters of a
    /// whole tone); `None` for a flat curve at 0.
    fn points(&self) -> Option<Vec<BendPoint>> {
        let origin = self.origin_value.unwrap_or(0.0);
        let destination = self.destination_value.unwrap_or(0.0);
        let middle = self.middle_value.unwrap_or((origin + destination) / 2.0);
        if origin == 0.0 && middle == 0.0 && destination == 0.0 {
            return None;
        }
        let middle_offset = self.middle_offset1.unwrap_or(50.0);
        let mut points: Vec<BendPoint> = Vec::with_capacity(4);
        for (offset, value) in [
            (self.origin_offset.unwrap_or(0.0), origin),
            (middle_offset, middle),
            (self.middle_offset2.unwrap_or(middle_offset), middle),
            (self.destination_offset.unwrap_or(100.0), destination),
        ] {
            let last = f64::from(BEND_EFFECT_MAX_POSITION);
            let point = BendPoint {
                position: (offset / 100.0 * last).round().clamp(0.0, last) as u8,
                value: (value / f64::from(GP_BEND_SEMITONE)).round() as i8,
                vibrato: false,
            };
            if points.last() != Some(&point) {
                points.push(point);
            }
        }
        Some(points)
    }

    fn bend(&self) -> Option<BendEffect> {
        self.effect(|first, peak, last| match (first, last) {
            (0, last) if last < peak => BendType::BendRelease,
            (0, _) => BendType::Bend,
            (first, last) if last < first => BendType::PrebendRelease,
            _ => BendType::Prebend,
        })
    }

    fn whammy(&self) -> Option<BendEffect> {
        self.effect(|first, peak, last| match (first, last) {
            (0, 0) if peak < 0 => BendType::Dip,
            (0, 0) => BendType::InvertedDip,
            (0, last) if last < 0 => BendType::Dive,
            (0, _) => BendType::ReleaseUp,
            _ => BendType::Return,
        })
    }

    /// The curve, its kind from its first, farthest and last values.
    fn effect(&self, kind: impl Fn(i8, i8, i8) -> BendType) -> Option<BendEffect> {
        let points = self.points()?;
        let value_of = |point: Option<&BendPoint>| point.map_or(0, |point| point.value);
        let peak = points
            .iter()
            .map(|point| point.value)
            .max_by_key(|value| value.unsigned_abs())
            .unwrap_or(0);
        Some(BendEffect {
            kind: kind(value_of(points.first()), peak, value_of(points.last())),
            value: i16::from(peak) * GP_BEND_SEMITONE as i16,
            points,
            ..BendEffect::default()
        })
    }
}

fn parse_finger(finger: Option<&str>) -> Option<Fingering> {
    Some(match finger? {
        "P" => Fingering::Thumb,
        "I" => Fingering::Index,
        "M" => Fingering::Middle,
        "A" => Fingering::Annular,
        "C" => Fingering::Little,
        _ => return None,
    })
}

fn parse_stroke(direction: Option<&str>) -> BeatStrokeDirection {
    match direction {
        Some("Down") => BeatStrokeDirection::Down,
        Some("Up") => BeatStrokeDirection::Up,
        _ => BeatStrokeDirection::None,
    }
}

/// Extract tuning pitches from a property list.
fn extract_tuning(properties: &[Property]) -> Vec<(i8, i8)> {
    for prop in properties {
        if prop.name == "Tuning"
            && let Some(pitches_str) = &prop.pitches
        {
            let pitches: Vec<i8> = pitches_str
                .split_whitespace()
                .filter_map(|s| s.parse::<i8>().ok())
                .collect();
            return pitches
                .iter()
                .enumerate()
                .map(|(i, &pitch)| ((i + 1) as i8, pitch))
                .collect();
        }
    }
    Vec::new()
}

/// A GPIF track's tuning: GP6 keeps it in the track-level `<Properties>`,
/// GP7 in the first staff's `<Properties>` (with no track-level ones).
/// Empty when neither has a `Tuning` property.
fn track_tuning(g_track: &crate::io::gpif::Track) -> Vec<(i8, i8)> {
    track_property_lists(g_track)
        .map(extract_tuning)
        .find(|tuning| !tuning.is_empty())
        .unwrap_or_default()
}

/// A GPIF track's property lists, track-level (GP6) first, then each
/// staff's (GP7).
fn track_property_lists(g_track: &crate::io::gpif::Track) -> impl Iterator<Item = &[Property]> {
    let track_level = g_track
        .properties
        .iter()
        .map(|props| props.properties.as_slice());
    let staff_level = g_track
        .staves
        .iter()
        .flat_map(|staves| &staves.staves)
        .filter_map(|staff| staff.properties.as_ref())
        .map(|props| props.properties.as_slice());
    track_level.chain(staff_level)
}

/// The track's chord diagrams (`DiagramCollection`), from the track-level
/// (GP6) or staff (GP7) properties, in document order.
fn track_diagrams(g_track: &crate::io::gpif::Track) -> Vec<GpifChordItem> {
    track_property_lists(g_track)
        .flatten()
        .find(|prop| prop.name == "DiagramCollection")
        .and_then(|prop| prop.items.as_ref())
        .map(|items| {
            items
                .items
                .iter()
                .map(crate::io::gpif_chords::item_from_xml)
                .collect()
        })
        .unwrap_or_default()
}

/// The track's capo fret (`<Property name="CapoFret"><Fret>N</Fret>`),
/// from the track-level (GP6) or staff (GP7) properties. 0 when absent.
fn track_capo(g_track: &crate::io::gpif::Track) -> i32 {
    track_property_lists(g_track)
        .flatten()
        .find(|prop| prop.name == "CapoFret")
        .and_then(|prop| prop.fret)
        .unwrap_or(0)
        .max(0)
}

// ---------------------------------------------------------------------------
// Main conversion
// ---------------------------------------------------------------------------

impl SongGpifOps for Song {
    fn read_gpif(&mut self, gpif: &Gpif) {
        // 1. Metadata
        self.name = gpif.score.title.clone();
        self.subtitle = gpif.score.sub_title.clone();
        self.artist = gpif.score.artist.clone();
        self.album = gpif.score.album.clone();
        self.words = gpif.score.words.clone();
        self.author = gpif.score.music.clone();
        self.writer = gpif.score.music.clone();
        self.transcriber = gpif.score.tabber.clone();
        self.copyright = gpif.score.copyright.clone();
        self.comments = gpif.score.instructions.clone();
        // Notices
        if !gpif.score.notices.is_empty() {
            self.notice = gpif.score.notices.lines().map(|l| l.to_string()).collect();
        }

        self.anacrusis = gpif.master_track.anacrusis.is_some();

        // 2. Tempo from MasterTrack automations
        if let Some(automations) = &gpif.master_track.automations {
            for auto in &automations.automations {
                if auto.automation_type == "Tempo"
                    && auto.bar == 0
                    && let Some(tempo_str) = automation_tempo(auto)
                {
                    self.tempo = match tempo_str.parse::<f64>() {
                        Ok(v) => v as i16,
                        Err(_) => {
                            eprintln!(
                                "Warning: failed to parse tempo '{}', defaulting to 120",
                                tempo_str
                            );
                            120
                        }
                    };
                }
            }
        }

        // 2b. SyncPoint anchors (GP8 audio sync): musical position → audio
        // frame offset into the embedded backing track.
        self.sync_points.clear();
        if let Some(automations) = &gpif.master_track.automations {
            for auto in &automations.automations {
                if auto.automation_type != "SyncPoint" {
                    continue;
                }
                let Some(value) = &auto.value else { continue };
                let Some(bar_index) = value.bar_index else {
                    continue;
                };
                self.sync_points.push(SyncPoint {
                    bar_index,
                    bar_occurrence: value.bar_occurrence.unwrap_or(0),
                    modified_tempo: value.modified_tempo,
                    original_tempo: value.original_tempo,
                    frame_offset: value.frame_offset,
                });
            }
        }

        // 3. Build lookup maps
        let bars_map: HashMap<i32, &Bar> = gpif.bars.bars.iter().map(|b| (b.id, b)).collect();
        let voices_map: HashMap<i32, &Voice> =
            gpif.voices.voices.iter().map(|v| (v.id, v)).collect();
        let beats_map: HashMap<i32, &Beat> = gpif.beats.beats.iter().map(|b| (b.id, b)).collect();
        let notes_map: HashMap<i32, &Note> = gpif.notes.notes.iter().map(|n| (n.id, n)).collect();
        let rhythms_map: HashMap<i32, &Rhythm> =
            gpif.rhythms.rhythms.iter().map(|r| (r.id, r)).collect();

        // 4. Measure Headers (MasterBars) — also collects per-track bar IDs
        self.measure_headers.clear();
        let num_tracks = gpif.tracks.tracks.len();
        let mut track_bar_ids: Vec<Vec<i32>> = vec![Vec::new(); num_tracks];

        for (mh_idx, mb) in gpif.master_bars.master_bars.iter().enumerate() {
            let mut mh = MeasureHeader {
                number: (mh_idx + 1) as u16,
                ..Default::default()
            };

            // Time signature
            let time_parts: Vec<&str> = mb.time.split('/').collect();
            if time_parts.len() == 2 {
                mh.time_signature.numerator = time_parts[0].parse().unwrap_or(4) as i8;
                mh.time_signature.denominator.value = time_parts[1].parse().unwrap_or(4) as u16;
            }

            // Key signature
            if let Some(key) = &mb.key {
                mh.key_signature.key = key.accidental_count as i8;
                mh.key_signature.is_minor = key.mode == "Minor";
            }

            // Tempo at this bar
            if let Some(automations) = &gpif.master_track.automations {
                for auto in &automations.automations {
                    if auto.automation_type == "Tempo"
                        && auto.bar == mh_idx as i32
                        && let Some(tempo_str) = automation_tempo(auto)
                    {
                        mh.tempo = tempo_str.parse::<f64>().unwrap_or(0.0) as i32;
                    }
                }
            }

            // Repeat
            if let Some(repeat) = &mb.repeat {
                mh.repeat_open = repeat.start == "true";
                if repeat.end == "true" {
                    mh.repeat_close = repeat.count.max(1) as i8;
                }
            }

            // Alternate endings (volta)
            if let Some(alt_str) = &mb.alternate_endings {
                let mut bitmask: u8 = 0;
                for tok in alt_str.split_whitespace() {
                    if let Ok(n) = tok.parse::<u8>()
                        && n > 0
                        && n <= 8
                    {
                        bitmask |= 1 << (n - 1);
                    }
                }
                mh.repeat_alternative = bitmask;
            }

            // Double bar
            mh.double_bar = mb.double_bar.is_some();

            // Marker (Section)
            if let Some(section) = &mb.section {
                let title = section
                    .text
                    .as_deref()
                    .unwrap_or(section.letter.as_deref().unwrap_or("Section"));
                // GP6/7 GPIF XML does not include marker color; use the default (red).
                mh.marker = Some(Marker {
                    title: title.to_string(),
                    color: 0xff0000,
                });
            }

            // Fermatas
            if let Some(fermatas_w) = &mb.fermatas {
                for f in &fermatas_w.fermatas {
                    let ftype = f.fermata_type.as_deref().unwrap_or("Medium").to_string();
                    let offset = f.offset.as_deref().unwrap_or("").to_string();
                    mh.fermatas.push((ftype, offset));
                }
            }

            // Free time
            mh.free_time = mb.free_time.is_some();

            // Directions
            if let Some(dirs) = &mb.directions {
                mh.directions.clear();
                mh.add_directions(
                    dirs.signs
                        .iter()
                        .filter_map(|sign| DirectionSign::from_name(sign.name()?.trim())),
                );
            }

            // Per-track bar IDs
            let bar_ids = parse_ids(&mb.bars);
            for (t_idx, &bar_id) in bar_ids.iter().enumerate() {
                if t_idx < num_tracks {
                    track_bar_ids[t_idx].push(bar_id);
                }
            }

            self.measure_headers.push(mh);
        }

        let num_measures = self.measure_headers.len();

        // 5. Tracks
        self.tracks.clear();

        self.channels = default_channel_table();
        let track_slots = assign_track_slots(gpif);
        for (t_idx, g_track) in gpif.tracks.tracks.iter().enumerate() {
            let mut track = SongTrack {
                name: g_track.name.clone(),
                short_name: g_track.short_name.clone(),
                number: (t_idx + 1) as i32,
                ..Default::default()
            };

            // Color
            if let Some(color_str) = &g_track.color {
                let rgb: Vec<i32> = color_str
                    .split_whitespace()
                    .filter_map(|s| s.parse().ok())
                    .collect();
                if rgb.len() == 3 {
                    track.color = rgb[0] * 65536 + rgb[1] * 256 + rgb[2];
                }
            }

            // Tuning: GP6 track-level properties, else GP7 staff properties,
            // else the default (standard 6-string) `track.strings` stays.
            let tuning = track_tuning(g_track);
            let tuned = !tuning.is_empty();
            if tuned {
                track.strings = tuning;
            }
            // Capo: legacy `Track.offset` is GP3–5's capo fret.
            track.offset = track_capo(g_track);
            track.gpif_diagrams = track_diagrams(g_track);
            track.lyrics = track_lyrics(g_track);

            track.fret_count = 24;

            // MIDI: GPIF numbers ports and channels from 0; the legacy
            // model keeps the track's slot among all 64 channels and a
            // 1-based port.
            let (slot, effect) = track_slots.get(t_idx).copied().unwrap_or((0, 1));
            track.channel_index = slot;
            track.port = (slot / 16) as u8 + 1;
            // GP6 keeps the program in `<GeneralMidi>`, GP7 in the sound
            // the track starts with.
            let program = track_midi(g_track)
                .and_then(|gm| gm.program)
                .or_else(|| starting_sound_program(g_track));
            track.percussion_track = track_is_percussion(g_track);
            track.midi_program_gpif = program;
            // Tracks sharing a slot (drum tracks on channel 10) share its
            // settings: the first track's, as in the MusicXML import.
            let first_on_slot = !track_slots[..t_idx.min(track_slots.len())]
                .iter()
                .any(|&(other, _)| other == slot);
            if first_on_slot && let Some(channel) = self.channels.get_mut(slot) {
                channel.effect_channel = effect as u8;
                if let Some(program) = program {
                    channel.instrument = program.clamp(0, 127);
                } else if track.percussion_track {
                    channel.instrument = 0;
                }
            }

            // Transpose
            if let Some(tr) = &g_track.transpose {
                track.transpose_chromatic = tr.chromatic.unwrap_or(0);
                track.transpose_octave = tr.octave.unwrap_or(0);
            }

            // Current dynamic (persists across beats)
            let mut current_velocity: i16 = FORTE;

            // Measures
            for m_idx in 0..num_measures {
                let mut measure = Measure {
                    number: m_idx + 1,
                    track_index: t_idx,
                    ..Default::default()
                };

                if m_idx < self.measure_headers.len() {
                    measure.time_signature = self.measure_headers[m_idx].time_signature.clone();
                    measure.key_signature = self.measure_headers[m_idx].key_signature.clone();
                }

                let bar_id = if m_idx < track_bar_ids[t_idx].len() {
                    track_bar_ids[t_idx][m_idx]
                } else {
                    -1
                };

                if let Some(bar) = bars_map.get(&bar_id) {
                    measure.simile_mark = bar.simile_mark.clone();
                    measure.clef =
                        bar.clef
                            .as_deref()
                            .and_then(MeasureClef::from_gpif)
                            .map(|sign| BarClef {
                                sign,
                                octaves: bar
                                    .ottavia
                                    .as_deref()
                                    .and_then(BarClef::octaves_from_gpif)
                                    .unwrap_or(0),
                            });
                    let voice_ids = parse_ids(&bar.voices);
                    measure.voices.clear();

                    // A voice the bar doesn't have (-1) before one it
                    // has keeps its place, so voices keep their numbers.
                    let used = voice_ids
                        .iter()
                        .rposition(|&vid| vid >= 0)
                        .map_or(0, |last| last + 1);
                    for &vid in &voice_ids[..used] {
                        if vid < 0 {
                            measure.voices.push(SongVoice::default());
                            continue;
                        }
                        let mut s_voice = SongVoice::default();

                        if let Some(g_voice) = voices_map.get(&vid) {
                            let beat_ids = parse_ids(&g_voice.beats);

                            for &bid in &beat_ids {
                                if let Some(g_beat) = beats_map.get(&bid) {
                                    let mut s_beat = convert_beat(
                                        g_beat,
                                        &rhythms_map,
                                        &notes_map,
                                        &mut current_velocity,
                                    );
                                    s_beat.effect.chord = beat_chord(g_beat, &track.gpif_diagrams);
                                    s_beat.lyrics = beat_lyrics(g_beat);
                                    s_voice.beats.push(s_beat);
                                }
                            }
                        }
                        measure.voices.push(s_voice);
                    }
                }
                track.measures.push(measure);
            }
            place_pitches(&mut track, tuned);
            self.tracks.push(track);
        }

        // 6. Song-level lyrics: a copy of the first lyric track's, for the
        // GP3–5 writers (per-track lyrics win on a GPIF export).
        if let Some(lyrics) = crate::convert::gp_lyrics::song_lyrics_from_tracks(&self.tracks) {
            self.lyrics = lyrics;
        }
    }
}

/// The track's non-empty lyric lines (`<Lyrics><Line>`), as
/// `(line, start bar (1-based), text)`.
fn track_lyrics(g_track: &crate::io::gpif::Track) -> Vec<(u8, u16, String)> {
    g_track
        .lyrics
        .iter()
        .flat_map(|lyrics| lyrics.lines.iter().enumerate())
        .filter(|(_, line)| !line.text.is_empty())
        .filter_map(|(number, line)| {
            let number = u8::try_from(number).ok()?;
            let start = u16::try_from(line.offset.max(0))
                .unwrap_or(u16::MAX)
                .saturating_add(1);
            Some((number, start, line.text.clone()))
        })
        .collect()
}

/// A beat's syllables, one per lyric line: at least 5 entries when any is
/// sung, none when all are blank.
fn beat_lyrics(g_beat: &Beat) -> Vec<String> {
    let Some(lyrics) = &g_beat.lyrics else {
        return Vec::new();
    };
    if lyrics.lines.iter().all(String::is_empty) {
        return Vec::new();
    }
    let mut lines = lyrics.lines.clone();
    if lines.len() < crate::convert::gp_lyrics::LINE_COUNT {
        lines.resize(crate::convert::gp_lyrics::LINE_COUNT, String::new());
    }
    lines
}

/// The chord a beat shows (`<Chord>id</Chord>`), from the track's diagram
/// items. `None` when it shows none or its id names no item.
fn beat_chord(
    g_beat: &Beat,
    diagrams: &[GpifChordItem],
) -> Option<crate::model::legacy::chord::Chord> {
    let id: i32 = g_beat.chord.as_deref()?.trim().parse().ok()?;
    diagrams
        .iter()
        .find(|item| item.id == id)
        .map(crate::io::gpif_chords::chord_from_item)
}

fn convert_beat(
    g_beat: &Beat,
    rhythms_map: &HashMap<i32, &Rhythm>,
    notes_map: &HashMap<i32, &Note>,
    current_velocity: &mut i16,
) -> SongBeat {
    let mut s_beat = SongBeat::default();

    // Duration from Rhythm
    if let Some(rhythm_ref) = &g_beat.rhythm
        && let Some(rhythm) = rhythms_map.get(&rhythm_ref.r#ref)
    {
        s_beat.duration.value = note_value_to_duration(&rhythm.note_value);
        if let Some(dot) = &rhythm.augmentation_dot {
            match dot.count {
                1 => s_beat.duration.dotted = true,
                2 => s_beat.duration.double_dotted = true,
                _ => {}
            }
        }
        if let Some(tuplet) = &rhythm.primary_tuplet {
            s_beat.duration.tuplet_enters = tuplet.num as u8;
            s_beat.duration.tuplet_times = tuplet.den as u8;
        }
    }

    // Dynamic
    if let Some(dyn_str) = &g_beat.dynamic {
        *current_velocity = named_velocity(dyn_str).unwrap_or(FORTE);
    }

    // Grace notes
    let is_grace_beat = g_beat.grace_notes.is_some();
    let grace_on_beat = g_beat.grace_notes.as_deref() == Some("OnBeat");

    // Text
    if let Some(text) = &g_beat.free_text {
        s_beat.text = text.clone();
    }

    // Fade in
    if let Some(fadding) = &g_beat.fadding
        && fadding == "FadeIn"
    {
        s_beat.effect.fade_in = true;
    }

    // Wah effect
    if let Some(wah_str) = &g_beat.wah
        && wah_str == "Open"
    {
        s_beat.effect.slap_effect = SlapEffect::None; // placeholder, wah is stored at mix table level in GP5
    }

    s_beat.octave = match g_beat.ottavia.as_deref() {
        Some("8va") => Octave::Ottava,
        Some("8vb") => Octave::OttavaBassa,
        Some("15ma") => Octave::Quindicesima,
        Some("15mb") => Octave::QuindicesimaBassa,
        _ => Octave::None,
    };
    if let Some(legato) = &g_beat.legato {
        s_beat.legato = Legato {
            origin: legato.origin == "true",
            destination: legato.destination == "true",
        };
    }
    s_beat.hairpin = match g_beat.hairpin.as_deref() {
        Some("Crescendo") => Some(Hairpin::Crescendo),
        Some("Decrescendo") => Some(Hairpin::Decrescendo),
        _ => None,
    };

    s_beat.effect.arpeggio = parse_stroke(g_beat.arpeggio.as_deref());
    let mut whammy = CurvePoints::default();
    if let Some(curve) = &g_beat.whammy {
        whammy = CurvePoints {
            origin_value: Some(curve.origin_value),
            middle_value: Some(curve.middle_value),
            destination_value: Some(curve.destination_value),
            origin_offset: Some(curve.origin_offset),
            middle_offset1: Some(curve.middle_offset1),
            middle_offset2: Some(curve.middle_offset2),
            destination_offset: Some(curve.destination_offset),
        };
    }

    // Beat properties
    if let Some(beat_props) = &g_beat.properties {
        for bp in &beat_props.properties {
            match bp.name.as_str() {
                "Brush" => {
                    if bp.direction.is_some() {
                        s_beat.effect.stroke.direction = parse_stroke(bp.direction.as_deref());
                        s_beat.effect.stroke.value = DURATION_EIGHTH as u16;
                    }
                }
                "Rasgueado" => {
                    s_beat.effect.has_rasgueado = true;
                }
                "PickStroke" => {
                    s_beat.effect.pick_stroke = parse_stroke(bp.direction.as_deref());
                }
                "Slapped" => s_beat.effect.slap_effect = SlapEffect::Slapping,
                "Popped" => s_beat.effect.slap_effect = SlapEffect::Popping,
                "VibratoWTremBar" => s_beat.effect.vibrato = true,
                name => {
                    if let Some(point) = name.strip_prefix("WhammyBar") {
                        whammy.take(point, bp.float);
                    }
                }
            }
        }
    }

    s_beat.effect.tremolo_bar = whammy.whammy();

    // Tremolo picking: each note's, as in GP3–5.
    let tremolo_picking = match g_beat.tremolo.as_deref() {
        Some("1/2") => Some(DURATION_EIGHTH),
        Some("1/4") => Some(DURATION_SIXTEENTH),
        Some("1/8") => Some(DURATION_THIRTY_SECOND),
        _ => None,
    }
    .map(|value| TremoloPickingEffect {
        duration: Duration {
            value: u16::from(value),
            ..Duration::default()
        },
    });

    // Notes
    match &g_beat.notes {
        Some(notes_str) => {
            let note_ids = parse_ids(notes_str);
            s_beat.status = if note_ids.is_empty() {
                BeatStatus::Rest
            } else {
                BeatStatus::Normal
            };

            for &nid in &note_ids {
                if let Some(g_note) = notes_map.get(&nid) {
                    let mut s_note = convert_note(
                        g_note,
                        *current_velocity,
                        is_grace_beat,
                        grace_on_beat,
                        s_beat.notes.len(),
                    );
                    s_note.effect.tremolo_picking = tremolo_picking.clone();
                    // GP3–5 keep tapping on the beat.
                    if note_property(g_note, "Tapped") {
                        s_beat.effect.slap_effect = SlapEffect::Tapping;
                    }
                    s_beat.notes.push(s_note);
                }
            }
        }
        None => {
            s_beat.status = BeatStatus::Rest;
        }
    }

    s_beat
}

/// Whether a note has the property `name` on.
fn note_property(g_note: &Note, name: &str) -> bool {
    g_note
        .properties
        .properties
        .iter()
        .any(|property| property.name == name && property.enable.is_some())
}

fn convert_note(
    g_note: &Note,
    velocity: i16,
    is_grace_beat: bool,
    grace_on_beat: bool,
    notes_before: usize,
) -> SongNote {
    let mut s_note = SongNote {
        velocity,
        kind: NoteType::Normal,
        ..Default::default()
    };

    let mut bend = CurvePoints::default();

    for prop in &g_note.properties.properties {
        match prop.name.as_str() {
            "Fret" => {
                if let Some(f) = prop.fret {
                    s_note.value = f as i16;
                }
            }
            "String" => {
                if let Some(s) = prop.string {
                    // GPIF stores string index 0-based; our internal legacy
                    // `Note::string` is 1-based (matches GP3/4/5 binary readers
                    // and the MSCZ / MusicXML converters). Shift on read so
                    // downstream code doesn't need to know the format quirk.
                    s_note.string = (s as i8).saturating_add(1);
                }
            }
            "PalmMuted" if prop.enable.is_some() => {
                s_note.effect.palm_mute = true;
            }
            "Slide" => {
                if let Some(flags) = prop.flags {
                    s_note.effect.slides = parse_slide_flags(flags);
                }
            }
            "HarmonicType" => {
                if let Some(htype) = &prop.htype {
                    s_note.effect.harmonic = Some(parse_harmonic_type(htype));
                }
            }
            "HarmonicFret" => {
                if let Some(hfret) = prop.hfret
                    && let Some(ref mut h) = s_note.effect.harmonic
                {
                    h.fret = Some(hfret as i8);
                }
            }
            // The note after it (`HopoDestination`) is the end of it.
            "HopoOrigin" if prop.enable.is_some() => {
                s_note.effect.hammer = true;
            }
            "Dead" | "Muted" if prop.enable.is_some() => {
                s_note.kind = NoteType::Dead;
            }
            name => {
                if let Some(point) = name.strip_prefix("Bend") {
                    bend.take(point, prop.float);
                }
            }
        }
    }

    read_pitch(g_note, &mut s_note, notes_before);

    s_note.effect.bend = bend.bend();
    if let Some(finger) = parse_finger(g_note.left_fingering.as_deref()) {
        s_note.effect.left_hand_finger = finger;
    }
    if let Some(finger) = parse_finger(g_note.right_fingering.as_deref()) {
        s_note.effect.right_hand_finger = finger;
    }

    // Tie
    if let Some(tie) = &g_note.tie
        && tie.destination == "true"
    {
        s_note.kind = NoteType::Tie;
    }

    // Vibrato
    if g_note.vibrato.is_some() {
        s_note.effect.vibrato = true;
    }

    // Let Ring
    if g_note.let_ring.is_some() {
        s_note.effect.let_ring = true;
    }

    // Ghost note
    if g_note.anti_accent.is_some() {
        s_note.effect.ghost_note = true;
    }

    // Accent bitmask
    if let Some(accent) = g_note.accent {
        if (accent & 0x01) != 0 {
            s_note.effect.staccato = true;
        }
        if (accent & 0x02) != 0 || (accent & 0x08) != 0 {
            s_note.effect.accentuated_note = true;
        }
        if (accent & 0x04) != 0 {
            s_note.effect.heavy_accentuated_note = true;
        }
    }

    // Ornament
    if let Some(orn) = &g_note.ornament {
        s_note.effect.ornament = Some(orn.clone());
    }

    // Trill
    if let Some(trill_fret) = g_note.trill {
        s_note.effect.trill = Some(TrillEffect {
            fret: trill_fret as i8,
            duration: Duration::default(),
        });
    }

    // Grace note
    if is_grace_beat {
        s_note.effect.grace = Some(GraceEffect {
            fret: s_note.value as i8,
            velocity: s_note.velocity,
            duration: 1,
            is_dead: s_note.kind == NoteType::Dead,
            is_on_beat: grace_on_beat,
            transition: if s_note.effect.hammer {
                GraceEffectTransition::Hammer
            } else if !s_note.effect.slides.is_empty() {
                GraceEffectTransition::Slide
            } else {
                GraceEffectTransition::None
            },
        });
    }

    s_note
}
