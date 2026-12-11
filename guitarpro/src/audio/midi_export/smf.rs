//! Standard MIDI File bytes: events at absolute ticks, sorted and laid out
//! as format 1 track chunks with delta times.

/// Meta event types written.
pub(crate) const META_COPYRIGHT: u8 = 0x02;
pub(crate) const META_TRACK_NAME: u8 = 0x03;
pub(crate) const META_LYRIC: u8 = 0x05;
pub(crate) const META_MARKER: u8 = 0x06;
const META_END_OF_TRACK: u8 = 0x2f;
pub(crate) const META_TEMPO: u8 = 0x51;
pub(crate) const META_TIME_SIGNATURE: u8 = 0x58;

/// The largest delta time a variable-length quantity holds (4 bytes).
pub(crate) const MAX_DELTA: u64 = 0x0fff_ffff;

/// The pitch wheel's rest position (no bend).
pub(crate) const WHEEL_CENTER: u16 = 8192;

/// One MIDI message, without its time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Message {
    NoteOff {
        channel: u8,
        key: u8,
    },
    NoteOn {
        channel: u8,
        key: u8,
        velocity: u8,
    },
    Control {
        channel: u8,
        controller: u8,
        value: u8,
    },
    Program {
        channel: u8,
        program: u8,
    },
    PitchWheel {
        channel: u8,
        value: u16,
    },
    Meta {
        kind: u8,
        data: Vec<u8>,
    },
}

impl Message {
    /// Where it goes among the messages of its tick: names, tempo, time
    /// signatures and markers first, then note-offs (so a note struck
    /// again sounds), the channel setup, the pitch wheel, the lyric, and
    /// the note-ons last (each sung or struck with what's set before it).
    fn rank(&self) -> u8 {
        match self {
            Message::Meta { kind, .. } if *kind == META_LYRIC => 4,
            Message::Meta { .. } => 0,
            Message::NoteOff { .. } => 1,
            Message::Control { .. } | Message::Program { .. } => 2,
            Message::PitchWheel { .. } => 3,
            Message::NoteOn { .. } => 5,
        }
    }

    /// Its bytes: status and data (no running status), or a meta event.
    fn write(&self, out: &mut Vec<u8>) {
        match self {
            Message::NoteOff { channel, key } => out.extend([0x80 | channel, *key, 0]),
            Message::NoteOn {
                channel,
                key,
                velocity,
            } => out.extend([0x90 | channel, *key, *velocity]),
            Message::Control {
                channel,
                controller,
                value,
            } => out.extend([0xb0 | channel, *controller, *value]),
            Message::Program { channel, program } => out.extend([0xc0 | channel, *program]),
            Message::PitchWheel { channel, value } => {
                let value = (*value).min(0x3fff);
                out.extend([0xe0 | channel, (value & 0x7f) as u8, (value >> 7) as u8]);
            }
            Message::Meta { kind, data } => {
                out.extend([0xff, *kind]);
                write_variable(out, data.len() as u64);
                out.extend_from_slice(data);
            }
        }
    }
}

/// A message at an absolute tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Event {
    pub tick: u64,
    pub message: Message,
}

impl Event {
    pub fn new(tick: u64, message: Message) -> Self {
        Event { tick, message }
    }

    pub fn meta(tick: u64, kind: u8, data: Vec<u8>) -> Self {
        Event::new(tick, Message::Meta { kind, data })
    }

    /// A text meta event (`kind`), without the control characters some
    /// files carry in their texts (a GP5 marker's length byte).
    pub fn text(tick: u64, kind: u8, text: &str) -> Self {
        let clean: String = text.chars().filter(|c| !c.is_control()).collect();
        Event::meta(tick, kind, clean.into_bytes())
    }
}

/// A MIDI track: its name and events, in any order.
pub(crate) struct TrackChunk {
    pub name: String,
    pub events: Vec<Event>,
}

/// Sort events by tick, then by [`Message::rank`], keeping the given order
/// otherwise.
pub(crate) fn sort_events(events: &mut [Event]) {
    events.sort_by_key(|event| (event.tick, event.message.rank()));
}

/// Drop pitch wheel messages that leave a channel's wheel where it is
/// (each channel starts at the center). `events` must be sorted.
pub(crate) fn drop_idle_wheel(events: &mut Vec<Event>) {
    let mut wheel = [WHEEL_CENTER; 16];
    events.retain(|event| match event.message {
        Message::PitchWheel { channel, value } => {
            let slot = &mut wheel[usize::from(channel & 0x0f)];
            let changes = *slot != value;
            *slot = value;
            changes
        }
        _ => true,
    });
}

/// The whole file: a format 1 header at `division` ticks a quarter, then
/// each track (its name first), all ending at `end` (or their last event,
/// if later). Events must be sorted ([`sort_events`]).
pub(crate) fn write_file(division: u16, tracks: &[TrackChunk], end: u64) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"MThd");
    out.extend(6u32.to_be_bytes());
    out.extend(1u16.to_be_bytes());
    out.extend((tracks.len().min(usize::from(u16::MAX)) as u16).to_be_bytes());
    out.extend(division.to_be_bytes());
    for track in tracks {
        write_track(&mut out, track, end);
    }
    out
}

fn write_track(out: &mut Vec<u8>, track: &TrackChunk, end: u64) {
    let mut body = Vec::new();
    write_variable(&mut body, 0);
    Event::text(0, META_TRACK_NAME, &track.name)
        .message
        .write(&mut body);
    let mut previous = 0u64;
    for event in &track.events {
        let tick = event.tick.max(previous);
        write_variable(&mut body, tick - previous);
        event.message.write(&mut body);
        previous = tick;
    }
    write_variable(&mut body, end.saturating_sub(previous));
    Message::Meta {
        kind: META_END_OF_TRACK,
        data: Vec::new(),
    }
    .write(&mut body);
    out.extend_from_slice(b"MTrk");
    out.extend((body.len() as u32).to_be_bytes());
    out.extend_from_slice(&body);
}

/// A variable-length quantity: 7 bits a byte, most significant first, the
/// high bit set on all but the last.
pub(crate) fn write_variable(out: &mut Vec<u8>, value: u64) {
    let mut groups = [0u8; 10];
    let mut count = 0;
    let mut rest = value;
    loop {
        groups[count] = (rest & 0x7f) as u8;
        count += 1;
        rest >>= 7;
        if rest == 0 {
            break;
        }
    }
    for position in (0..count).rev() {
        let more = if position > 0 { 0x80 } else { 0 };
        out.push(groups[position] | more);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variable(value: u64) -> Vec<u8> {
        let mut out = Vec::new();
        write_variable(&mut out, value);
        out
    }

    #[test]
    fn variable_length_quantities_match_the_spec_examples() {
        assert_eq!(variable(0), [0x00]);
        assert_eq!(variable(0x40), [0x40]);
        assert_eq!(variable(0x7f), [0x7f]);
        assert_eq!(variable(0x80), [0x81, 0x00]);
        assert_eq!(variable(0x2000), [0xc0, 0x00]);
        assert_eq!(variable(0x3fff), [0xff, 0x7f]);
        assert_eq!(variable(0x4000), [0x81, 0x80, 0x00]);
        assert_eq!(variable(0x0fff_ffff), [0xff, 0xff, 0xff, 0x7f]);
    }

    #[test]
    fn messages_write_their_status_and_data() {
        let bytes = |message: Message| {
            let mut out = Vec::new();
            message.write(&mut out);
            out
        };
        assert_eq!(
            bytes(Message::NoteOn {
                channel: 2,
                key: 60,
                velocity: 95
            }),
            [0x92, 60, 95]
        );
        assert_eq!(
            bytes(Message::NoteOff {
                channel: 9,
                key: 36
            }),
            [0x89, 36, 0]
        );
        assert_eq!(
            bytes(Message::Control {
                channel: 0,
                controller: 7,
                value: 100
            }),
            [0xb0, 7, 100]
        );
        assert_eq!(
            bytes(Message::Program {
                channel: 1,
                program: 29
            }),
            [0xc1, 29]
        );
        assert_eq!(
            bytes(Message::PitchWheel {
                channel: 0,
                value: WHEEL_CENTER
            }),
            [0xe0, 0x00, 0x40]
        );
        assert_eq!(
            bytes(Message::PitchWheel {
                channel: 0,
                value: 0xffff
            }),
            [0xe0, 0x7f, 0x7f]
        );
        assert_eq!(
            bytes(Message::Meta {
                kind: META_LYRIC,
                data: b"la ".to_vec()
            }),
            [0xff, 0x05, 3, b'l', b'a', b' ']
        );
    }

    #[test]
    fn a_tick_sorts_note_offs_before_lyrics_before_note_ons() {
        let on = Message::NoteOn {
            channel: 0,
            key: 60,
            velocity: 90,
        };
        let off = Message::NoteOff {
            channel: 0,
            key: 60,
        };
        let mut events = vec![
            Event::new(10, on.clone()),
            Event::text(10, META_LYRIC, "la"),
            Event::new(10, off.clone()),
            Event::new(0, on.clone()),
        ];
        sort_events(&mut events);
        assert_eq!(events[0], Event::new(0, on.clone()));
        assert_eq!(events[1], Event::new(10, off));
        assert_eq!(events[2], Event::text(10, META_LYRIC, "la"));
        assert_eq!(events[3], Event::new(10, on));
    }

    #[test]
    fn texts_lose_their_control_characters() {
        assert_eq!(
            Event::text(0, META_MARKER, "\u{5}Intro"),
            Event::meta(0, META_MARKER, b"Intro".to_vec())
        );
    }

    #[test]
    fn a_wheel_that_stays_put_is_dropped() {
        let wheel = |tick, value| Event::new(tick, Message::PitchWheel { channel: 0, value });
        let mut events = vec![
            wheel(0, WHEEL_CENTER),
            wheel(10, 9000),
            wheel(20, 9000),
            wheel(30, WHEEL_CENTER),
        ];
        drop_idle_wheel(&mut events);
        assert_eq!(events, vec![wheel(10, 9000), wheel(30, WHEEL_CENTER)]);
    }

    #[test]
    fn a_file_has_a_header_and_tracks_ending_together() {
        let track = TrackChunk {
            name: "A".into(),
            events: vec![Event::new(
                96,
                Message::NoteOn {
                    channel: 0,
                    key: 60,
                    velocity: 100,
                },
            )],
        };
        let bytes = write_file(960, &[track], 960);
        assert_eq!(&bytes[..14], b"MThd\0\0\0\x06\0\x01\0\x01\x03\xc0");
        assert_eq!(&bytes[14..18], b"MTrk");
        let body = &bytes[22..];
        assert_eq!(
            u32::from_be_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]) as usize,
            body.len()
        );
        assert_eq!(
            body,
            [
                0x00, 0xff, 0x03, 1, b'A', // name
                0x60, 0x90, 60, 100, // note at 96
                0x86, 0x60, 0xff, 0x2f, 0x00, // end at 960 (delta 864)
            ]
        );
    }
}
