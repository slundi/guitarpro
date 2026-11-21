use crate::{
    error::{GpResult, ToPrimitiveGp},
    io::primitive::*,
    model::legacy::song::*,
};

//MIDI channels

pub const CHANNEL_DEFAULT_NAMES: [&str; 128] = [
    "Piano",
    "Bright Piano",
    "Electric Grand",
    "Honky Tonk Piano",
    "Electric Piano 1",
    "Electric Piano 2",
    "Harpsichord",
    "Clavinet",
    "Celesta",
    "Glockenspiel",
    "Music Box",
    "Vibraphone",
    "Marimba",
    "Xylophone",
    "Tubular Bell",
    "Dulcimer",
    "Hammond Organ",
    "Perc Organ",
    "Rock Organ",
    "Church Organ",
    "Reed Organ",
    "Accordion",
    "Harmonica",
    "Tango Accordion",
    "Nylon Str Guitar",
    "Steel String Guitar",
    "Jazz Electric Gtr",
    "Clean Guitar",
    "Muted Guitar",
    "Overdrive Guitar",
    "Distortion Guitar",
    "Guitar Harmonics",
    "Acoustic Bass",
    "Fingered Bass",
    "Picked Bass",
    "Fretless Bass",
    "Slap Bass 1",
    "Slap Bass 2",
    "Syn Bass 1",
    "Syn Bass 2",
    "Violin",
    "Viola",
    "Cello",
    "Contrabass",
    "Tremolo Strings",
    "Pizzicato Strings",
    "Orchestral Harp",
    "Timpani",
    "Ensemble Strings",
    "Slow Strings",
    "Synth Strings 1",
    "Synth Strings 2",
    "Choir Aahs",
    "Voice Oohs",
    "Syn Choir",
    "Orchestra Hit",
    "Trumpet",
    "Trombone",
    "Tuba",
    "Muted Trumpet",
    "French Horn",
    "Brass Ensemble",
    "Syn Brass 1",
    "Syn Brass 2",
    "Soprano Sax",
    "Alto Sax",
    "Tenor Sax",
    "Baritone Sax",
    "Oboe",
    "English Horn",
    "Bassoon",
    "Clarinet",
    "Piccolo",
    "Flute",
    "Recorder",
    "Pan Flute",
    "Bottle Blow",
    "Shakuhachi",
    "Whistle",
    "Ocarina",
    "Syn Square Wave",
    "Syn Square Wave",
    "Syn Calliope",
    "Syn Chiff",
    "Syn Charang",
    "Syn Voice",
    "Syn Fifths Saw",
    "Syn Brass and Lead",
    "Fantasia",
    "Warm Pad",
    "Polysynth",
    "Space Vox",
    "Bowed Glass",
    "Metal Pad",
    "Halo Pad",
    "Sweep Pad",
    "Ice Rain",
    "Soundtrack",
    "Crystal",
    "Atmosphere",
    "Brightness",
    "Goblins",
    "Echo Drops",
    "Sci Fu",
    "Sitar",
    "Banjo",
    "Shamisen",
    "Koto",
    "Kalimba",
    "Bag Pipe",
    "Fiddle",
    "Shanai",
    "Tinkle Bell",
    "Agogo",
    "Steel Drums",
    "Woodblock",
    "Taiko Drum",
    "Melodic Tom",
    "Syn Drum",
    "Reverse Cymbal",
    "Guitar Fret Noise",
    "Breath Noise",
    "Seashore",
    "Bird",
    "Telephone",
    "Helicopter",
    "Applause",
    "Gunshot",
];

pub const DEFAULT_PERCUSSION_CHANNEL: u8 = 9;
/// Guitar Pro always stores 64 MIDI channels: 4 ports of 16 channels each.
pub const MIDI_CHANNEL_COUNT: u8 = 64;
/// A MIDI channel describes playing data for a track.
#[derive(Debug, Copy, Clone)]
pub struct MidiChannel {
    pub channel: u8,
    pub effect_channel: u8,
    pub instrument: i32,
    pub volume: i8,
    pub balance: i8,
    pub chorus: i8,
    pub reverb: i8,
    pub phaser: i8,
    pub tremolo: i8,
    pub bank: u8,
}
impl Default for MidiChannel {
    fn default() -> Self {
        MidiChannel {
            channel: 0,
            effect_channel: 1,
            instrument: 25,
            volume: 104,
            balance: 64,
            chorus: 0,
            reverb: 0,
            phaser: 0,
            tremolo: 0,
            bank: 0,
        }
    }
}
impl MidiChannel {
    pub(crate) fn is_percussion_channel(&self) -> bool {
        self.midi_channel() == DEFAULT_PERCUSSION_CHANNEL
    }
    /// The 0-based channel (0–15) on this channel's MIDI port. `channel`
    /// itself numbers all 64 channels across the four ports.
    pub fn midi_channel(&self) -> u8 {
        self.channel % 16
    }
    /// The 0-based MIDI port (0–3) this channel is on.
    pub fn midi_port(&self) -> u8 {
        self.channel / 16
    }
    pub(crate) fn set_instrument(&mut self, instrument: i32) {
        if instrument == -1 && self.is_percussion_channel() {
            self.instrument = 0;
        } else {
            self.instrument = instrument;
        }
    }

    pub(crate) fn _get_instrument(self) -> i32 {
        self.instrument
    }
}

pub trait SongMidiOps {
    fn read_midi_channels(&mut self, data: &[u8], seek: &mut usize) -> GpResult<()>;
    fn read_midi_channel(
        &self,
        data: &[u8],
        seek: &mut usize,
        channel: u8,
    ) -> GpResult<MidiChannel>;
    fn read_channel(&mut self, data: &[u8], seek: &mut usize) -> GpResult<usize>;
    fn write_midi_channels(&self, data: &mut Vec<u8>);
}

impl SongMidiOps for Song {
    /// Read all the MIDI channels
    fn read_midi_channels(&mut self, data: &[u8], seek: &mut usize) -> GpResult<()> {
        for i in 0u8..MIDI_CHANNEL_COUNT {
            self.channels.push(self.read_midi_channel(data, seek, i)?);
        }
        Ok(())
    }
    /// Read MIDI channels. Guitar Pro format provides 64 channels (4 MIDI ports by 16 hannels), the channels are stored in this order:
    ///`port1/channel1`, `port1/channel2`, ..., `port1/channel16`, `port2/channel1`, ..., `port4/channel16`.
    ///
    /// Each channel has the following form:
    ///
    /// * **Instrument**: `int`
    /// * **Volume**: `byte`
    /// * **Balance**: `byte`
    /// * **Chorus**: `byte`
    /// * **Reverb**: `byte`
    /// * **Phaser**: `byte`
    /// * **Tremolo**: `byte`
    /// * **blank1**: `byte` => Backward compatibility with version 3.0
    /// * **blank2**: `byte` => Backward compatibility with version 3.0
    fn read_midi_channel(
        &self,
        data: &[u8],
        seek: &mut usize,
        channel: u8,
    ) -> GpResult<MidiChannel> {
        let instrument = read_int(data, seek)?;
        let mut c = MidiChannel {
            channel,
            effect_channel: channel,
            ..Default::default()
        };
        c.volume = read_signed_byte(data, seek)?;
        c.balance = read_signed_byte(data, seek)?;
        c.chorus = read_signed_byte(data, seek)?;
        c.reverb = read_signed_byte(data, seek)?;
        c.phaser = read_signed_byte(data, seek)?;
        c.tremolo = read_signed_byte(data, seek)?;
        c.set_instrument(instrument);
        //println!("Channel: {}\t Volume: {}\tBalance: {}\tInstrument={}, {}, {}", c.channel, c.volume, c.balance, instrument, c.get_instrument(), c.get_instrument_name());
        *seek += 2; //Backward compatibility with version 3.0
        Ok(c)
    }

    /// Read MIDI channel. MIDI channel in Guitar Pro is represented by two integers. First is zero-based number of channel, second is zero-based number of channel used for effects.
    fn read_channel(&mut self, data: &[u8], seek: &mut usize) -> GpResult<usize> {
        //TODO: fixme for writing
        let index = read_int(data, seek)? - 1;
        let effect_channel = read_int(data, seek)? - 1;
        let channels_len = self.channels.len().to_i32_gp("channels length")?;
        if 0 <= index && index < channels_len {
            let idx = index.to_usize_gp("channel index")?;
            if self.channels[idx].instrument < 0 {
                self.channels[idx].instrument = 0;
            }
            if !self.channels[idx].is_percussion_channel() {
                // Some legacy files store junk in the second int of the
                // channel pair (GP2 upgraded to GP3, byte-mis-alignment). Cap
                // to u8 rather than fail.
                self.channels[idx].effect_channel = effect_channel.clamp(0, 255) as u8;
            }
            return Ok(idx);
        }
        // Malformed file: raw index is out of range. Clamp to a safe slot so
        // callers indexing `self.channels[…]` don't panic. `channels` is
        // always initialised with at least one entry before this is called.
        Ok(0)
    }

    fn write_midi_channels(&self, data: &mut Vec<u8>) {
        // The format always stores `MIDI_CHANNEL_COUNT` channels, and
        // `read_midi_channels` always consumes that many. A `Song` built by a
        // converter rather than read from a GP file carries only the channels
        // it actually uses, so pad the rest with defaults — writing fewer
        // truncates the stream and every later section is misread.
        for index in 0..MIDI_CHANNEL_COUNT as usize {
            let fallback = MidiChannel {
                channel: index as u8,
                ..Default::default()
            };
            let channel = self.channels.get(index).unwrap_or(&fallback);

            if channel.is_percussion_channel() && channel.instrument == 0 {
                write_i32(data, -1);
            } else {
                write_i32(data, channel.instrument);
            }
            write_signed_byte(data, channel.volume);
            write_signed_byte(data, channel.balance);
            write_signed_byte(data, channel.chorus);
            write_signed_byte(data, channel.reverb);
            write_signed_byte(data, channel.phaser);
            write_signed_byte(data, channel.tremolo);
            write_placeholder_default(data, 2); //Backward compatibility with version 3.0
        }
    }
}

/// The 64 legacy channel slots (4 ports × 16 channels) with default
/// settings: slot `i` is channel `i`, its effect channel the slot after.
pub(crate) fn default_channel_table() -> Vec<MidiChannel> {
    (0..MIDI_CHANNEL_COUNT)
        .map(|i| MidiChannel {
            channel: i,
            effect_channel: (i + 1) % MIDI_CHANNEL_COUNT,
            ..Default::default()
        })
        .collect()
}

/// Hands out the 64 legacy channel slots to tracks that each want a MIDI
/// channel, so tracks with their own settings don't share a slot.
#[derive(Debug, Default)]
pub(crate) struct ChannelSlots {
    /// Bit `i` is set once slot `i` is taken.
    used: u64,
}

impl ChannelSlots {
    /// The slot for `channel` (0–15) on `port` (0–3) if it is free, else
    /// the same channel on the first free port. A pitched channel taken on
    /// every port falls back to any free pitched slot, so the track keeps
    /// its own program; a drum channel stays a drum channel and shares its
    /// slot on `port` (as does anything once all 64 slots are taken).
    pub(crate) fn claim(&mut self, port: u8, channel: u8) -> usize {
        let channel = usize::from(channel % 16);
        let port = usize::from(port.min(3));
        let wanted = port * 16 + channel;
        let same_channel = std::iter::once(wanted)
            .chain((0..4).map(|p| p * 16 + channel))
            .find(|&slot| !self.is_used(slot));
        let slot = match same_channel {
            Some(slot) => slot,
            None if channel == usize::from(DEFAULT_PERCUSSION_CHANNEL) => wanted,
            None => self.free_pitched_slot().unwrap_or(wanted),
        };
        self.used |= 1 << slot;
        slot
    }

    /// The first free slot that isn't a percussion channel, for a pitched
    /// track with no channel of its own; once all are taken, slot 0.
    pub(crate) fn claim_any_pitched(&mut self) -> usize {
        let slot = self.free_pitched_slot().unwrap_or(0);
        self.used |= 1 << slot;
        slot
    }

    fn free_pitched_slot(&self) -> Option<usize> {
        (0..MIDI_CHANNEL_COUNT as usize).find(|&slot| {
            !self.is_used(slot) && slot % 16 != usize::from(DEFAULT_PERCUSSION_CHANNEL)
        })
    }

    fn is_used(&self, slot: usize) -> bool {
        self.used & (1 << slot) != 0
    }
}
