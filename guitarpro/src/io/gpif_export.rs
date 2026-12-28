use crate::io::gpif_chords::item_from_chord;
use crate::io::gpif_notes::drum_properties;
use crate::model::gpif_chord::GpifChordItem;
use crate::model::legacy::beat::{Beat, Hairpin, Legato};
use crate::model::legacy::chord::Chord;
use crate::model::legacy::effects::{
    BEND_EFFECT_MAX_POSITION, BendEffect, BendPoint, FORTE, GP_BEND_SEMITONE, nearest_dynamic_name,
};
use crate::model::legacy::enums::*;
use crate::model::legacy::key_signature::{DURATION_EIGHTH, DURATION_THIRTY_SECOND};
use crate::model::legacy::note::Note;
use crate::model::legacy::song::Song;
use crate::model::legacy::track::Track;

pub trait SongGpifExportOps {
    /// Serialize this `Song` to a GPIF XML string (GP6 flavour).
    fn write_gpif_xml(&self) -> String;
    /// Serialize this `Song` to a GPIF XML string for a GP7+ (.gp) file:
    /// the GP6 form plus each track's GP7 `<Sounds>` and `<MidiConnection>`,
    /// where GP7 reads its program, port and channels.
    fn write_gpif_xml_gp7(&self) -> String;
}

// ---------------------------------------------------------------------------
// Chord diagrams
// ---------------------------------------------------------------------------

/// A track's `DiagramCollection` as exported: the items read from GPIF
/// (all of them, in order, with their ids), then one item per distinct
/// chord with no GPIF original (GP3–5 chords).
struct TrackDiagrams {
    items: Vec<GpifChordItem>,
    /// The synthesized items, with their ids zeroed, to find a chord's.
    synthesized: Vec<(GpifChordItem, i32)>,
}

impl TrackDiagrams {
    fn new(track: &Track) -> TrackDiagrams {
        let mut diagrams = TrackDiagrams {
            items: track.gpif_diagrams.clone(),
            synthesized: Vec::new(),
        };
        let chords = track
            .measures
            .iter()
            .flat_map(|measure| &measure.voices)
            .flat_map(|voice| &voice.beats)
            .filter_map(|beat| beat.effect.chord.as_ref());
        for chord in chords {
            if diagrams.kept_id(chord).is_some() {
                continue;
            }
            let template = item_from_chord(chord, 0);
            if diagrams.synthesized_id(&template).is_none() {
                let id = diagrams
                    .items
                    .iter()
                    .map(|item| item.id + 1)
                    .max()
                    .unwrap_or(0);
                diagrams.items.push(GpifChordItem {
                    id,
                    ..template.clone()
                });
                diagrams.synthesized.push((template, id));
            }
        }
        diagrams
    }

    /// The id of the GPIF item `chord` was read from, if it's still there.
    fn kept_id(&self, chord: &Chord) -> Option<i32> {
        let id = chord.gpif_id?;
        self.items.iter().any(|item| item.id == id).then_some(id)
    }

    fn synthesized_id(&self, template: &GpifChordItem) -> Option<i32> {
        self.synthesized
            .iter()
            .find(|(item, _)| item == template)
            .map(|&(_, id)| id)
    }

    /// The item id a beat showing `chord` references.
    fn id_for(&self, chord: &Chord) -> Option<i32> {
        self.kept_id(chord)
            .or_else(|| self.synthesized_id(&item_from_chord(chord, 0)))
    }

    /// The `DiagramCollection` property; empty when the track has no chords.
    fn property_xml(&self) -> String {
        if self.items.is_empty() {
            return String::new();
        }
        let items: String = self.items.iter().map(GpifChordItem::to_gpif_xml).collect();
        format!("<Property name=\"DiagramCollection\"><Items>{items}</Items></Property>")
    }
}

// ---------------------------------------------------------------------------
// Lyrics
// ---------------------------------------------------------------------------

/// The lyric lines track `track_index` is written with, as
/// `(line, start bar (1-based), text)`: its own when the song's lyrics are
/// per track; else the song-level lines (GP3–5) on the `track_choice` track.
fn track_lyric_lines(song: &Song, track_index: usize) -> Vec<(u8, u16, String)> {
    if crate::convert::gp_lyrics::has_track_lyrics(song) {
        return song
            .tracks
            .get(track_index)
            .map(|track| track.lyrics.clone())
            .unwrap_or_default();
    }
    if usize::from(song.lyrics.track_choice) != track_index + 1 {
        return Vec::new();
    }
    song.lyrics
        .lines
        .iter()
        .filter(|(.., text)| !text.is_empty())
        .cloned()
        .collect()
}

/// `<Lyrics dispatched="true">` with at least 5 `<Line>`s (empty ones
/// starting at bar 0); empty when there are no lines.
fn track_lyrics_xml(lines: &[(u8, u16, String)]) -> String {
    let Some(last) = lines.iter().map(|(number, ..)| usize::from(*number)).max() else {
        return String::new();
    };
    let count = (last + 1).max(crate::convert::gp_lyrics::LINE_COUNT);
    let mut xml = String::from("<Lyrics dispatched=\"true\">");
    for index in 0..count {
        let (offset, text) = lines
            .iter()
            .find(|(number, ..)| usize::from(*number) == index)
            .map(|(_, start, text)| (start.saturating_sub(1), text.as_str()))
            .unwrap_or((0, ""));
        xml.push_str(&format!(
            "<Line><Text>{}</Text><Offset>{offset}</Offset></Line>",
            escape_xml(text)
        ));
    }
    xml.push_str("</Lyrics>");
    xml
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn note_value_str(value: u16) -> &'static str {
    match value {
        1 => "Whole",
        2 => "Half",
        4 => "Quarter",
        8 => "Eighth",
        16 => "16th",
        32 => "32nd",
        64 => "64th",
        128 => "128th",
        _ => "Quarter",
    }
}

fn slide_types_to_flags(slides: &[SlideType]) -> i32 {
    let mut flags = 0i32;
    for s in slides {
        flags |= match s {
            SlideType::ShiftSlideTo => 0x01,
            SlideType::LegatoSlideTo => 0x02,
            SlideType::OutDownwards => 0x04,
            SlideType::OutUpWards => 0x08,
            SlideType::IntoFromBelow => 0x10,
            SlideType::IntoFromAbove => 0x20,
            SlideType::None => 0,
        };
    }
    flags
}

fn harmonic_type_str(kind: &HarmonicType) -> &'static str {
    match kind {
        HarmonicType::Natural => "Natural",
        HarmonicType::Artificial => "Artificial",
        HarmonicType::Pinch => "Pinch",
        HarmonicType::Tapped => "Tap",
        HarmonicType::Semi => "Semi",
    }
}

/// A bend's or whammy bar's points as GPIF's curve, by property name. It
/// keeps one middle value: of more points, the farthest one's.
fn curve_xml_values(effect: &BendEffect) -> Vec<(&'static str, f64)> {
    let (Some(first), Some(last)) = (effect.points.first(), effect.points.last()) else {
        return Vec::new();
    };
    let inner = effect
        .points
        .get(1..effect.points.len().saturating_sub(1))
        .unwrap_or_default();
    let value = |point: &BendPoint| f64::from(point.value) * f64::from(GP_BEND_SEMITONE);
    let offset =
        |point: &BendPoint| f64::from(point.position) * 100.0 / f64::from(BEND_EFFECT_MAX_POSITION);
    let peak = inner
        .iter()
        .max_by_key(|point| (point.value - first.value.midpoint(last.value)).unsigned_abs());
    let (middle, start, end) = match peak {
        Some(peak) => {
            let mut held = inner.iter().filter(|point| point.value == peak.value);
            let start = held.next().unwrap_or(peak);
            (
                value(peak),
                offset(start),
                offset(held.next_back().unwrap_or(start)),
            )
        }
        None => {
            let middle = (offset(first) + offset(last)) / 2.0;
            ((value(first) + value(last)) / 2.0, middle, middle)
        }
    };
    vec![
        ("OriginValue", value(first)),
        ("OriginOffset", offset(first)),
        ("MiddleValue", middle),
        ("MiddleOffset1", start),
        ("MiddleOffset2", end),
        ("DestinationValue", value(last)),
        ("DestinationOffset", offset(last)),
    ]
}

/// The curve as `<Property>`s, their names starting with `prefix`.
fn curve_properties(prefix: &str, effect: &BendEffect) -> String {
    curve_xml_values(effect)
        .iter()
        .map(|(name, value)| {
            format!("<Property name=\"{prefix}{name}\"><Float>{value:.6}</Float></Property>")
        })
        .collect()
}

fn finger_str(finger: &Fingering) -> Option<&'static str> {
    Some(match finger {
        Fingering::Thumb => "P",
        Fingering::Index => "I",
        Fingering::Middle => "M",
        Fingering::Annular => "A",
        Fingering::Little => "C",
        Fingering::Open | Fingering::Unknown(_) => return None,
    })
}

// ---------------------------------------------------------------------------
// Note export
// ---------------------------------------------------------------------------

/// GP7's standard drum kit (`<InstrumentSet>`), as Guitar Pro writes it.
/// A drum note names one of its articulations by its index in document
/// order, and that articulation's `<OutputMidiNumber>` is the note played.
const GP7_DRUM_KIT: &str = include_str!("gp7_drum_kit.xml");

/// The MIDI note each articulation of [`GP7_DRUM_KIT`] plays, in order.
fn drum_kit_notes() -> Vec<i32> {
    GP7_DRUM_KIT
        .split("<OutputMidiNumber>")
        .skip(1)
        .filter_map(|rest| rest.split('<').next()?.trim().parse().ok())
        .collect()
}

/// How a track's notes name their sound, besides their string and fret.
#[derive(Clone, Copy)]
enum NoteSound<'a> {
    /// By the string and fret alone.
    Pitched,
    /// A GP6 drum: an element of the kit and its variation.
    Gp6Drum,
    /// A GP7 drum: one of the kit's articulations, whose notes these are
    /// (see [`drum_kit_notes`]); omitted if the kit has none playing it.
    Gp7Drum(&'a [i32]),
}

/// A drum note's fret is its MIDI note.
fn build_note_xml(note: &Note, note_id: i32, tapped: bool, sound: NoteSound) -> String {
    let mut s = format!("<Note id=\"{note_id}\">");
    if let NoteSound::Gp7Drum(kit) = sound
        && let Some(articulation) = kit.iter().position(|&midi| midi == i32::from(note.value))
    {
        s.push_str(&format!(
            "<InstrumentArticulation>{articulation}</InstrumentArticulation>"
        ));
    }
    s.push_str("<Properties>");
    match sound {
        NoteSound::Pitched => {}
        NoteSound::Gp6Drum => s.push_str(&drum_properties(note.value)),
        NoteSound::Gp7Drum(_) => s.push_str(&format!(
            "<Property name=\"Midi\"><Number>{}</Number></Property>",
            note.value
        )),
    }

    s.push_str(&format!(
        "<Property name=\"Fret\"><Fret>{}</Fret></Property>",
        note.value
    ));
    // GPIF stores string index 0-based (top/high-pitched string = 0). Our
    // internal legacy `Note::string` is 1-based to match the model used by
    // GP3/4/5 binary readers and the MSCZ / MusicXML converters — subtract 1
    // on write so AlphaTab and other real GP7 tools see the standard values.
    // `saturating_sub` guards rest/tie sentinel `string == 0` from underflow.
    s.push_str(&format!(
        "<Property name=\"String\"><String>{}</String></Property>",
        note.string.saturating_sub(1)
    ));

    if note.effect.palm_mute {
        s.push_str("<Property name=\"PalmMuted\"><Enable /></Property>");
    }

    if let Some(bend) = note
        .effect
        .bend
        .as_ref()
        .filter(|bend| !bend.points.is_empty())
    {
        s.push_str("<Property name=\"Bended\"><Enable /></Property>");
        s.push_str(&curve_properties("Bend", bend));
    }
    if tapped {
        s.push_str("<Property name=\"Tapped\"><Enable /></Property>");
    }

    if !note.effect.slides.is_empty() {
        let flags = slide_types_to_flags(&note.effect.slides);
        s.push_str(&format!(
            "<Property name=\"Slide\"><Flags>{flags}</Flags></Property>"
        ));
    }

    if let Some(harm) = &note.effect.harmonic {
        s.push_str(&format!(
            "<Property name=\"HarmonicType\"><HType>{}</HType></Property>",
            harmonic_type_str(&harm.kind)
        ));
        if let Some(fret) = harm.fret {
            s.push_str(&format!(
                "<Property name=\"HarmonicFret\"><HFret>{fret}</HFret></Property>"
            ));
        }
    }

    if note.effect.hammer {
        s.push_str("<Property name=\"HopoOrigin\"><Enable /></Property>");
    }

    if note.kind == NoteType::Dead {
        s.push_str("<Property name=\"Dead\"><Enable /></Property>");
    }

    s.push_str("</Properties>");

    if note.kind == NoteType::Tie {
        s.push_str("<Tie destination=\"true\" />");
    }
    if note.effect.vibrato {
        s.push_str("<Vibrato>Slight</Vibrato>");
    }
    if note.effect.let_ring {
        s.push_str("<LetRing />");
    }
    if note.effect.ghost_note {
        s.push_str("<AntiAccent>Normal</AntiAccent>");
    }

    let mut accent = 0i32;
    if note.effect.staccato {
        accent |= 0x01;
    }
    if note.effect.accentuated_note {
        accent |= 0x02;
    }
    if note.effect.heavy_accentuated_note {
        accent |= 0x04;
    }
    if accent != 0 {
        s.push_str(&format!("<Accent>{accent}</Accent>"));
    }

    if let Some(finger) = finger_str(&note.effect.left_hand_finger) {
        s.push_str(&format!("<LeftFingering>{finger}</LeftFingering>"));
    }
    if let Some(finger) = finger_str(&note.effect.right_hand_finger) {
        s.push_str(&format!("<RightFingering>{finger}</RightFingering>"));
    }
    if let Some(trill) = &note.effect.trill {
        s.push_str(&format!("<Trill>{}</Trill>", trill.fret));
    }
    if let Some(orn) = &note.effect.ornament {
        s.push_str(&format!("<Ornament>{}</Ornament>", escape_xml(orn)));
    }

    s.push_str("</Note>");
    s
}

// ---------------------------------------------------------------------------
// Beat export
// ---------------------------------------------------------------------------

struct BeatExport {
    beat_xml: String,
    rhythm_xml: String,
    note_xmls: Vec<String>,
}

fn build_beat_xml(
    beat: &Beat,
    (beat_id, rhythm_id): (i32, i32),
    chord_id: Option<i32>,
    next_note_id: &mut i32,
    prev_velocity: &mut i16,
    sound: NoteSound,
    gp7: bool,
) -> BeatExport {
    let mut note_xmls: Vec<String> = Vec::new();
    let mut note_ids: Vec<i32> = Vec::new();

    let is_grace_beat =
        !beat.notes.is_empty() && beat.notes.iter().all(|n| n.effect.grace.is_some());

    let tapped = beat.effect.slap_effect == SlapEffect::Tapping;
    // Build note XMLs. A GP3–5 rest note (a string and a value, shown as
    // nothing) has no GPIF form: written, it would sound.
    if beat.status == BeatStatus::Normal {
        for note in beat.notes.iter().filter(|note| note.kind != NoteType::Rest) {
            let note_id = *next_note_id;
            *next_note_id += 1;
            note_ids.push(note_id);
            note_xmls.push(build_note_xml(note, note_id, tapped, sound));
        }
    }

    // Determine beat velocity (from first note)
    let beat_velocity = beat
        .notes
        .first()
        .map(|n| n.velocity)
        .unwrap_or(*prev_velocity);

    let mut bxml = format!("<Beat id=\"{beat_id}\">");

    // Grace notes marker
    if is_grace_beat {
        let on_beat = beat.notes[0]
            .effect
            .grace
            .as_ref()
            .map(|g| g.is_on_beat)
            .unwrap_or(false);
        if on_beat {
            bxml.push_str("<GraceNotes>OnBeat</GraceNotes>");
        } else {
            bxml.push_str("<GraceNotes>BeforeBeat</GraceNotes>");
        }
    }

    // Chord diagram shown on this beat (Guitar Pro writes it before Notes)
    if let Some(id) = chord_id {
        bxml.push_str(&format!("<Chord>{id}</Chord>"));
    }

    match beat.octave {
        Octave::None => {}
        Octave::Ottava => bxml.push_str("<Ottavia>8va</Ottavia>"),
        Octave::OttavaBassa => bxml.push_str("<Ottavia>8vb</Ottavia>"),
        Octave::Quindicesima => bxml.push_str("<Ottavia>15ma</Ottavia>"),
        Octave::QuindicesimaBassa => bxml.push_str("<Ottavia>15mb</Ottavia>"),
    }
    if beat.legato != Legato::default() {
        bxml.push_str(&format!(
            "<Legato origin=\"{}\" destination=\"{}\"/>",
            beat.legato.origin, beat.legato.destination
        ));
    }
    match beat.hairpin {
        Some(Hairpin::Crescendo) => bxml.push_str("<Hairpin>Crescendo</Hairpin>"),
        Some(Hairpin::Decrescendo) => bxml.push_str("<Hairpin>Decrescendo</Hairpin>"),
        None => {}
    }

    match beat.effect.arpeggio {
        BeatStrokeDirection::None => {}
        BeatStrokeDirection::Up => bxml.push_str("<Arpeggio>Up</Arpeggio>"),
        BeatStrokeDirection::Down => bxml.push_str("<Arpeggio>Down</Arpeggio>"),
    }
    let tremolo_picking = beat
        .notes
        .iter()
        .find_map(|note| note.effect.tremolo_picking.as_ref());
    if let Some(picking) = tremolo_picking {
        let speed = match u8::try_from(picking.duration.value) {
            Ok(DURATION_EIGHTH) => "1/2",
            Ok(DURATION_THIRTY_SECOND) => "1/8",
            _ => "1/4",
        };
        bxml.push_str(&format!("<Tremolo>{speed}</Tremolo>"));
    }
    let whammy = beat
        .effect
        .tremolo_bar
        .as_ref()
        .filter(|whammy| !whammy.points.is_empty());
    if let Some(whammy) = whammy.filter(|_| gp7) {
        bxml.push_str("<Whammy");
        for (name, value) in curve_xml_values(whammy) {
            let mut letters = name.chars();
            let first = letters.next().map(|letter| letter.to_ascii_lowercase());
            let name: String = first.into_iter().chain(letters).collect();
            bxml.push_str(&format!(" {name}=\"{value:.6}\""));
        }
        bxml.push_str("/>");
    }

    // Notes reference
    if !note_ids.is_empty() {
        let ids_str: Vec<String> = note_ids.iter().map(|id| id.to_string()).collect();
        bxml.push_str(&format!("<Notes>{}</Notes>", ids_str.join(" ")));
    }

    // Dynamic (only when velocity changes)
    if beat_velocity != *prev_velocity {
        bxml.push_str(&format!(
            "<Dynamic>{}</Dynamic>",
            nearest_dynamic_name(beat_velocity)
        ));
        *prev_velocity = beat_velocity;
    }

    // Free text
    if !beat.text.is_empty() {
        bxml.push_str(&format!("<FreeText>{}</FreeText>", escape_xml(&beat.text)));
    }

    // Fade in
    if beat.effect.fade_in {
        bxml.push_str("<Fadding>FadeIn</Fadding>");
    }

    // Beat properties
    let has_brush = !matches!(beat.effect.stroke.direction, BeatStrokeDirection::None);
    let has_pick = !matches!(beat.effect.pick_stroke, BeatStrokeDirection::None);
    let has_rasg = beat.effect.has_rasgueado;

    let slap = match beat.effect.slap_effect {
        SlapEffect::Slapping => Some("Slapped"),
        SlapEffect::Popping => Some("Popped"),
        // On the notes.
        SlapEffect::Tapping | SlapEffect::None => None,
    };
    let has_vibrato = beat.effect.vibrato;

    if has_brush || has_pick || has_rasg || has_vibrato || slap.is_some() || whammy.is_some() {
        bxml.push_str("<Properties>");
        if let Some(name) = slap {
            bxml.push_str(&format!("<Property name=\"{name}\"><Enable /></Property>"));
        }
        if has_vibrato {
            bxml.push_str(
                "<Property name=\"VibratoWTremBar\"><Strength>Slight</Strength></Property>",
            );
        }
        if let Some(whammy) = whammy {
            bxml.push_str("<Property name=\"WhammyBar\"><Enable /></Property>");
            if !gp7 {
                bxml.push_str(&curve_properties("WhammyBar", whammy));
            }
        }
        if has_brush {
            let dir = if matches!(beat.effect.stroke.direction, BeatStrokeDirection::Down) {
                "Down"
            } else {
                "Up"
            };
            bxml.push_str(&format!(
                "<Property name=\"Brush\"><Direction>{dir}</Direction></Property>"
            ));
        }
        if has_pick {
            let dir = if matches!(beat.effect.pick_stroke, BeatStrokeDirection::Down) {
                "Down"
            } else {
                "Up"
            };
            bxml.push_str(&format!(
                "<Property name=\"PickStroke\"><Direction>{dir}</Direction></Property>"
            ));
        }
        if has_rasg {
            bxml.push_str("<Property name=\"Rasgueado\"><Enable /></Property>");
        }
        bxml.push_str("</Properties>");
    }

    // Lyrics: the syllable of each line sung on this beat
    if !beat.lyrics.is_empty() {
        bxml.push_str("<Lyrics>");
        for syllable in &beat.lyrics {
            bxml.push_str(&format!("<Line>{}</Line>", escape_xml(syllable)));
        }
        bxml.push_str("</Lyrics>");
    }

    // Rhythm reference
    bxml.push_str(&format!("<Rhythm ref=\"{rhythm_id}\"/>"));

    bxml.push_str("</Beat>");

    // Rhythm XML
    let dur = &beat.duration;
    let mut rxml = format!(
        "<Rhythm id=\"{rhythm_id}\"><NoteValue>{}</NoteValue>",
        note_value_str(dur.value)
    );
    if dur.dotted {
        rxml.push_str("<AugmentationDot count=\"1\"/>");
    } else if dur.double_dotted {
        rxml.push_str("<AugmentationDot count=\"2\"/>");
    }
    if dur.tuplet_enters != 1 || dur.tuplet_times != 1 {
        rxml.push_str(&format!(
            "<PrimaryTuplet num=\"{}\" den=\"{}\"/>",
            dur.tuplet_enters, dur.tuplet_times
        ));
    }
    rxml.push_str("</Rhythm>");

    BeatExport {
        beat_xml: bxml,
        rhythm_xml: rxml,
        note_xmls,
    }
}

/// A GP7 track's `<Sounds>` (its program, as a General MIDI sound, or a
/// drum kit) and `<MidiConnection>` (0-based port and channels).
fn write_gp7_midi(
    xml: &mut String,
    percussion: bool,
    program: Option<i32>,
    port: usize,
    primary_channel: usize,
    secondary_channel: usize,
) {
    if let Some(program) = program {
        let program = program.clamp(0, 127);
        // A drum track's program picks a kit, not a General MIDI sound
        // (program 0 there is a piano).
        let name = if percussion {
            "Drumkit"
        } else {
            crate::audio::midi::CHANNEL_DEFAULT_NAMES
                .get(program as usize)
                .copied()
                .unwrap_or_default()
        };
        xml.push_str("<Sounds><Sound>");
        xml.push_str(&format!("<Name><![CDATA[{name}]]></Name>"));
        xml.push_str(&format!("<Label><![CDATA[{name}]]></Label>"));
        xml.push_str("<Path></Path><Role>User</Role>");
        xml.push_str(&format!(
            "<MIDI><LSB>0</LSB><MSB>0</MSB><Program>{program}</Program></MIDI>"
        ));
        xml.push_str("</Sound></Sounds>");
    }
    xml.push_str("<MidiConnection>");
    xml.push_str(&format!("<Port>{port}</Port>"));
    xml.push_str(&format!(
        "<PrimaryChannel>{primary_channel}</PrimaryChannel>"
    ));
    xml.push_str(&format!(
        "<SecondaryChannel>{secondary_channel}</SecondaryChannel>"
    ));
    xml.push_str("<ForeOneChannelPerString>false</ForeOneChannelPerString>");
    xml.push_str("</MidiConnection>");
}

// ---------------------------------------------------------------------------
// Main implementation
// ---------------------------------------------------------------------------

impl SongGpifExportOps for Song {
    fn write_gpif_xml(&self) -> String {
        write_gpif(self, false)
    }

    fn write_gpif_xml_gp7(&self) -> String {
        write_gpif(self, true)
    }
}

/// The tempo a GP3–5 mix table sets on a beat of bar `bar` (the first track
/// with one), for a GPIF tempo automation.
fn mix_table_tempo(song: &Song, bar: usize) -> Option<i32> {
    song.tracks
        .iter()
        .filter_map(|track| track.measures.get(bar))
        .flat_map(|measure| &measure.voices)
        .flat_map(|voice| &voice.beats)
        .find_map(|beat| {
            let change = beat.effect.mix_table_change.as_ref()?;
            change.tempo.as_ref().map(|item| i32::from(item.value))
        })
}

fn write_gpif(song: &Song, gp7: bool) -> String {
    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?><GPIF>");

    // Score
    xml.push_str("<Score>");
    xml.push_str(&format!("<Title>{}</Title>", escape_xml(&song.name)));
    xml.push_str(&format!(
        "<SubTitle>{}</SubTitle>",
        escape_xml(&song.subtitle)
    ));
    xml.push_str(&format!("<Artist>{}</Artist>", escape_xml(&song.artist)));
    xml.push_str(&format!("<Album>{}</Album>", escape_xml(&song.album)));
    xml.push_str(&format!("<Words>{}</Words>", escape_xml(&song.words)));
    xml.push_str(&format!("<Music>{}</Music>", escape_xml(&song.author)));
    xml.push_str(&format!(
        "<Copyright>{}</Copyright>",
        escape_xml(&song.copyright)
    ));
    xml.push_str(&format!(
        "<Tabber>{}</Tabber>",
        escape_xml(&song.transcriber)
    ));
    xml.push_str(&format!(
        "<Instructions>{}</Instructions>",
        escape_xml(&song.comments)
    ));
    let notices = song.notice.join("\n");
    xml.push_str(&format!("<Notices>{}</Notices>", escape_xml(&notices)));
    xml.push_str("</Score>");

    // MasterTrack
    let num_tracks = song.tracks.len();
    let track_ids: Vec<String> = (0..num_tracks).map(|i| i.to_string()).collect();
    xml.push_str("<MasterTrack>");
    xml.push_str(&format!("<Tracks>{}</Tracks>", track_ids.join(" ")));
    xml.push_str("<Automations>");
    // Bar-0 tempo (always)
    xml.push_str(&format!(
        "<Automation><Type>Tempo</Type><Value>{} 2</Value><Bar>0</Bar><Position>0</Position></Automation>",
        song.tempo
    ));
    // Per-measure tempo changes: the bar's own (GP6–7), else a GP3–5 mix
    // table's on a beat of the bar.
    for (i, mh) in song.measure_headers.iter().enumerate() {
        if i == 0 {
            continue;
        }
        let tempo = if mh.tempo > 0 {
            Some(mh.tempo)
        } else {
            mix_table_tempo(song, i)
        };
        if let Some(tempo) = tempo {
            xml.push_str(&format!(
                "<Automation><Type>Tempo</Type><Value>{tempo} 2</Value><Bar>{i}</Bar><Position>0</Position></Automation>"
            ));
        }
    }
    xml.push_str("</Automations>");
    if song.anacrusis {
        xml.push_str("<Anacrusis/>");
    }
    xml.push_str("</MasterTrack>");

    // Chord diagrams per track (written in the track, referenced by beats)
    let track_diagrams: Vec<TrackDiagrams> = song.tracks.iter().map(TrackDiagrams::new).collect();

    // Tracks
    xml.push_str("<Tracks>");
    for (t_idx, track) in song.tracks.iter().enumerate() {
        xml.push_str(&format!("<Track id=\"{t_idx}\">"));
        xml.push_str(&format!("<Name>{}</Name>", escape_xml(&track.name)));
        xml.push_str(&format!(
            "<ShortName>{}</ShortName>",
            escape_xml(&track.short_name)
        ));
        let r = (track.color >> 16) & 0xFF;
        let g = (track.color >> 8) & 0xFF;
        let b = track.color & 0xFF;
        xml.push_str(&format!("<Color>{r} {g} {b}</Color>"));
        // GP7 knows a drum kit by its instrument set; a pitched track
        // needs none (Guitar Pro defaults to a pitched one).
        if gp7 && track.percussion_track {
            xml.push_str(GP7_DRUM_KIT.trim());
        }
        xml.push_str("<Properties>");
        let pitches: Vec<String> = track.strings.iter().map(|(_, p)| p.to_string()).collect();
        xml.push_str(&format!(
            "<Property name=\"Tuning\"><Pitches>{}</Pitches></Property>",
            pitches.join(" ")
        ));
        // Capo (legacy `Track.offset`); absent reads back as 0.
        if track.offset > 0 {
            xml.push_str(&format!(
                "<Property name=\"CapoFret\"><Fret>{}</Fret></Property>",
                track.offset
            ));
        }
        xml.push_str(&track_diagrams[t_idx].property_xml());
        xml.push_str("</Properties>");
        xml.push_str(&track_lyrics_xml(&track_lyric_lines(song, t_idx)));
        xml.push_str("<GeneralMidi>");
        // `channel_index` is the track's slot among the 64 legacy
        // channels (4 ports × 16); GPIF numbers the port and the
        // channel on it from 0.
        let slot = track.channel_index;
        let channel = song.channels.get(slot);
        // The track's own program (GPX/GP7 keep one per track), else
        // its channel's, as stored: for a drum channel that picks the
        // kit (25 is the TR-808 there). Guitar Pro always writes one; a
        // pitched channel nobody set holds the default of a new Guitar
        // Pro track (25), and the importers put drum channels nobody set
        // on the standard kit (0).
        let program = track.midi_program_gpif.or(channel.map(|c| c.instrument));
        if let Some(prog) = program {
            xml.push_str(&format!("<Program>{prog}</Program>"));
        }
        // GPIF knows a drum track by channel 10, so a drum track goes
        // there (on its port) whatever channel it has.
        let primary_channel = if track.percussion_track {
            usize::from(crate::audio::midi::DEFAULT_PERCUSSION_CHANNEL)
        } else {
            slot % 16
        };
        // GPIF has no port for the effect channel: one on another port
        // can't be written, so the track plays its effects on its own
        // channel rather than on a channel of another track.
        let secondary_channel = if track.percussion_track {
            primary_channel
        } else {
            channel
                .map(|c| usize::from(c.effect_channel))
                .filter(|&effect| effect / 16 == slot / 16)
                .map_or(primary_channel, |effect| effect % 16)
        };
        xml.push_str(&format!("<Port>{}</Port>", (slot / 16).min(3)));
        xml.push_str(&format!(
            "<PrimaryChannel>{primary_channel}</PrimaryChannel>"
        ));
        xml.push_str(&format!(
            "<SecondaryChannel>{secondary_channel}</SecondaryChannel>"
        ));
        xml.push_str("</GeneralMidi>");
        if gp7 {
            write_gp7_midi(
                &mut xml,
                track.percussion_track,
                program,
                (slot / 16).min(3),
                primary_channel,
                secondary_channel,
            );
        }
        if track.transpose_chromatic != 0 || track.transpose_octave != 0 {
            xml.push_str("<Transpose>");
            xml.push_str(&format!(
                "<Chromatic>{}</Chromatic>",
                track.transpose_chromatic
            ));
            xml.push_str(&format!("<Octave>{}</Octave>", track.transpose_octave));
            xml.push_str("</Transpose>");
        }
        xml.push_str("</Track>");
    }
    xml.push_str("</Tracks>");

    // Build all bars/voices/beats/notes/rhythms with sequential IDs
    let num_measures = song.measure_headers.len();

    // (bar_id, voice_ids_string)
    // (bar id, voice ids, simile mark, clef)
    let mut bars: Vec<(i32, String, Option<String>, Option<BarClef>)> = Vec::new();
    let mut voices_xml: Vec<String> = Vec::new();
    let mut beats_xml: Vec<String> = Vec::new();
    let mut notes_xml: Vec<String> = Vec::new();
    let mut rhythms_xml: Vec<String> = Vec::new();

    let mut next_voice_id: i32 = 0;
    let mut next_beat_id: i32 = 0;
    let mut next_note_id: i32 = 0;
    let mut next_rhythm_id: i32 = 0;

    // bar_id = t_idx * num_measures + m_idx
    let kit_notes = drum_kit_notes();
    for (t_idx, (track, diagrams)) in song.tracks.iter().zip(&track_diagrams).enumerate() {
        // How GP6 or GP7 names this track's sounds.
        let sound = match (track.percussion_track, gp7) {
            (false, _) => NoteSound::Pitched,
            (true, false) => NoteSound::Gp6Drum,
            (true, true) => NoteSound::Gp7Drum(&kit_notes),
        };
        // Velocity persists across all measures/voices for a given track
        let mut prev_velocity: i16 = FORTE;

        for m_idx in 0..num_measures {
            let bar_id = (t_idx * num_measures + m_idx) as i32;
            let measure = &track.measures[m_idx];
            let mut voice_ids: Vec<String> = Vec::new();

            for voice in &measure.voices {
                if voice.beats.is_empty() {
                    voice_ids.push("-1".to_string());
                    continue;
                }

                let voice_id = next_voice_id;
                next_voice_id += 1;
                let mut beat_ids: Vec<i32> = Vec::new();

                for beat in &voice.beats {
                    let beat_id = next_beat_id;
                    next_beat_id += 1;
                    let rhythm_id = next_rhythm_id;
                    next_rhythm_id += 1;
                    beat_ids.push(beat_id);

                    let chord_id = beat
                        .effect
                        .chord
                        .as_ref()
                        .and_then(|chord| diagrams.id_for(chord));
                    let export = build_beat_xml(
                        beat,
                        (beat_id, rhythm_id),
                        chord_id,
                        &mut next_note_id,
                        &mut prev_velocity,
                        sound,
                        gp7,
                    );
                    beats_xml.push(export.beat_xml);
                    rhythms_xml.push(export.rhythm_xml);
                    notes_xml.extend(export.note_xmls);
                }

                let beat_ids_str: Vec<String> = beat_ids.iter().map(|id| id.to_string()).collect();
                voices_xml.push(format!(
                    "<Voice id=\"{voice_id}\"><Beats>{}</Beats></Voice>",
                    beat_ids_str.join(" ")
                ));
                voice_ids.push(voice_id.to_string());
            }

            bars.push((
                bar_id,
                voice_ids.join(" "),
                measure.simile_mark.clone(),
                measure.clef,
            ));
        }
    }

    // MasterBars
    xml.push_str("<MasterBars>");
    for (m_idx, mh) in song.measure_headers.iter().enumerate() {
        xml.push_str("<MasterBar>");
        xml.push_str(&format!(
            "<Time>{}/{}</Time>",
            mh.time_signature.numerator, mh.time_signature.denominator.value
        ));
        let mode = if mh.key_signature.is_minor {
            "Minor"
        } else {
            "Major"
        };
        xml.push_str(&format!(
            "<Key><AccidentalCount>{}</AccidentalCount><Mode>{mode}</Mode></Key>",
            mh.key_signature.key
        ));
        let bar_ids: Vec<String> = (0..song.tracks.len())
            .map(|t| (t * num_measures + m_idx).to_string())
            .collect();
        xml.push_str(&format!("<Bars>{}</Bars>", bar_ids.join(" ")));

        if mh.repeat_open || mh.repeat_close > 0 {
            let start = if mh.repeat_open { "true" } else { "false" };
            let end = if mh.repeat_close > 0 { "true" } else { "false" };
            xml.push_str(&format!(
                "<Repeat start=\"{start}\" end=\"{end}\" count=\"{}\"/>",
                mh.repeat_close
            ));
        }
        if mh.repeat_alternative > 0 {
            let mut endings: Vec<String> = Vec::new();
            for i in 0..8u8 {
                if (mh.repeat_alternative >> i) & 1 != 0 {
                    endings.push((i + 1).to_string());
                }
            }
            xml.push_str(&format!(
                "<AlternateEndings>{}</AlternateEndings>",
                endings.join(" ")
            ));
        }
        if mh.double_bar {
            xml.push_str("<DoubleBar/>");
        }
        if let Some(marker) = &mh.marker {
            xml.push_str(&format!(
                "<Section><Text>{}</Text></Section>",
                escape_xml(&marker.title)
            ));
        }
        if !mh.fermatas.is_empty() {
            xml.push_str("<Fermatas>");
            for (ftype, offset) in &mh.fermatas {
                xml.push_str(&format!(
                    "<Fermata><Type>{ftype}</Type><Offset>{offset}</Offset></Fermata>"
                ));
            }
            xml.push_str("</Fermatas>");
        }
        if mh.free_time {
            xml.push_str("<FreeTime/>");
        }
        if !mh.directions.is_empty() {
            xml.push_str("<Directions>");
            let (targets, jumps): (Vec<DirectionSign>, Vec<DirectionSign>) =
                mh.directions.iter().partition(|sign| sign.is_target());
            for sign in targets {
                xml.push_str(&format!("<Target>{}</Target>", sign.name()));
            }
            for sign in jumps {
                xml.push_str(&format!("<Jump>{}</Jump>", sign.name()));
            }
            xml.push_str("</Directions>");
        }
        xml.push_str("</MasterBar>");
    }
    xml.push_str("</MasterBars>");

    // Bars
    xml.push_str("<Bars>");
    for (bar_id, voices, simile, clef) in &bars {
        xml.push_str(&format!("<Bar id=\"{bar_id}\">"));
        if let Some(clef) = clef {
            xml.push_str(&format!("<Clef>{}</Clef>", clef.sign.gpif_name()));
            if let Some(ottavia) = clef.ottavia_gpif() {
                xml.push_str(&format!("<Ottavia>{ottavia}</Ottavia>"));
            }
        }
        xml.push_str(&format!("<Voices>{voices}</Voices>"));
        if let Some(simile) = simile {
            xml.push_str(&format!("<SimileMark>{simile}</SimileMark>"));
        }
        xml.push_str("</Bar>");
    }
    xml.push_str("</Bars>");

    // Voices
    xml.push_str("<Voices>");
    for v in &voices_xml {
        xml.push_str(v);
    }
    xml.push_str("</Voices>");

    // Beats
    xml.push_str("<Beats>");
    for b in &beats_xml {
        xml.push_str(b);
    }
    xml.push_str("</Beats>");

    // Notes
    xml.push_str("<Notes>");
    for n in &notes_xml {
        xml.push_str(n);
    }
    xml.push_str("</Notes>");

    // Rhythms
    xml.push_str("<Rhythms>");
    for r in &rhythms_xml {
        xml.push_str(r);
    }
    xml.push_str("</Rhythms>");

    xml.push_str("</GPIF>");
    xml
}
