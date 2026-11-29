use crate::error::{GpResult, ToPrimitiveGp};
use crate::{
    audio::midi::*,
    io::primitive::*,
    model::legacy::{enums::*, measure::*, rse::*, song::*},
};

/// Settings of the track.
#[derive(Debug, Clone)]
pub struct TrackSettings {
    pub tablature: bool,
    pub notation: bool,
    pub diagram_are_below: bool,
    pub show_rhythm: bool,
    pub force_horizontal: bool,
    pub force_channels: bool,
    pub diagram_list: bool,
    pub diagram_in_score: bool,
    pub auto_let_ring: bool,
    pub auto_brush: bool,
    pub extend_rhythmic: bool,
}
impl Default for TrackSettings {
    fn default() -> Self {
        TrackSettings {
            tablature: true,
            notation: true,
            diagram_are_below: false,
            show_rhythm: false,
            force_horizontal: false,
            force_channels: false,
            diagram_list: true,
            diagram_in_score: false,
            auto_let_ring: false,
            auto_brush: false,
            extend_rhythmic: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Track {
    pub number: i32,
    pub offset: i32,
    pub channel_index: usize, //pub channel_id: i32,
    pub solo: bool,
    pub mute: bool,
    pub visible: bool,
    pub name: String,
    pub short_name: String,
    /// A guitar string with a special tuning.
    pub strings: Vec<(i8, i8)>,
    pub color: i32,
    pub percussion_track: bool,
    pub twelve_stringed_guitar_track: bool,
    pub banjo_track: bool,
    /// The 1-based MIDI port as the GP3/4/5 file stores it, kept (also
    /// through the optimized model) so the file writes back unchanged.
    /// Exports to other formats take the port from `channel_index`
    /// (`channel_index / 16 + 1`), which Guitar Pro keeps in step with it.
    pub port: u8,
    pub fret_count: u8,
    pub indicate_tuning: bool,
    pub use_rse: bool,
    pub rse: TrackRse,
    pub measures: Vec<Measure>,
    pub settings: TrackSettings,
    /// MIDI program from GPIF (GP6/GP7)
    pub midi_program_gpif: Option<i32>,
    /// Chromatic transposition (GP6/GP7)
    pub transpose_chromatic: i32,
    /// Octave transposition (GP6/GP7)
    pub transpose_octave: i32,
    /// GP6/GP7 chord diagrams (`DiagramCollection`), as read, including
    /// items no beat uses. Beats' chords point at them by
    /// [`Chord::gpif_id`](crate::model::legacy::chord::Chord::gpif_id).
    pub gpif_diagrams: Vec<crate::model::gpif_chord::GpifChordItem>,
    /// GP6/GP7 lyrics of this track (`<Track><Lyrics>`): its non-empty lines
    /// as `(line index, start measure (1-based), text)`, like
    /// [`Lyrics::lines`](crate::model::legacy::lyric::Lyrics::lines). GP3–5
    /// keep lyrics on the song only.
    pub lyrics: Vec<(u8, u16, String)>,
}
impl Default for Track {
    fn default() -> Self {
        Track {
            number: 1,
            offset: 0,
            channel_index: 0, //channel_id: 25,
            solo: false,
            mute: false,
            visible: true,
            name: String::from("Track 1"),
            short_name: String::new(),
            strings: vec![(1, 64), (2, 59), (3, 55), (4, 50), (5, 45), (6, 40)],
            banjo_track: false,
            twelve_stringed_guitar_track: false,
            percussion_track: false,
            fret_count: 24,
            color: 0xff0000,
            port: 1,
            indicate_tuning: false,
            use_rse: false,
            rse: TrackRse::default(),
            measures: Vec::new(),
            settings: TrackSettings::default(),
            midi_program_gpif: None,
            transpose_chromatic: 0,
            transpose_octave: 0,
            gpif_diagrams: Vec::new(),
            lyrics: Vec::new(),
        }
    }
}

pub trait SongTrackOps {
    fn read_tracks(&mut self, data: &[u8], seek: &mut usize, track_count: usize) -> GpResult<()>;
    fn read_tracks_v5(&mut self, data: &[u8], seek: &mut usize, track_count: usize)
    -> GpResult<()>;
    fn read_track(&mut self, data: &[u8], seek: &mut usize, number: usize) -> GpResult<()>;
    fn read_track_v5(&mut self, data: &[u8], seek: &mut usize, number: usize) -> GpResult<()>;
    fn write_tracks(&self, data: &mut Vec<u8>, version: &(u8, u8, u8)) -> GpResult<()>;
    fn write_track(&self, data: &mut Vec<u8>, number: usize) -> GpResult<()>;
    fn write_track_v5(
        &self,
        data: &mut Vec<u8>,
        number: usize,
        version: &(u8, u8, u8),
    ) -> GpResult<()>;
}

impl SongTrackOps for Song {
    /// Read tracks. The tracks are written one after another, their number having been specified previously in :meth:`GP3File.readSong`.
    /// - `track_count`: number of tracks to expect.
    fn read_tracks(&mut self, data: &[u8], seek: &mut usize, track_count: usize) -> GpResult<()> {
        //println!("read_tracks()");
        for i in 0..track_count {
            self.read_track(data, seek, i)?;
        }
        Ok(())
    }

    fn read_tracks_v5(
        &mut self,
        data: &[u8],
        seek: &mut usize,
        track_count: usize,
    ) -> GpResult<()> {
        //println!("read_tracks_v5(): {:?} {}", self.version.number, self.version.number == (5,1,0));
        for i in 0..track_count {
            self.read_track_v5(data, seek, i)?;
        }
        *seek += if self.version.number == (5, 0, 0) {
            2
        } else {
            1
        };
        Ok(())
    }

    /// Read a  track. The first byte is the track's flags. It presides the track's attributes:
    ///
    /// | **bit 7 to 3** | **bit 2**   | **bit 1**                | **bit 0**   |
    /// |----------------|-------------|--------------------------|-------------|
    /// | Blank bits     | Banjo track | 12 stringed guitar track | Drums track |
    ///
    /// Flags are followed by:
    ///
    /// * **Name**: `string`. A 40 characters long string containing the track's name.
    /// * **Number of strings**: `integer`. An integer equal to the number of strings of the track.
    /// * **Tuning of the strings**: Table of integers. The tuning of the strings is stored as a 7-integers table, the "Number of strings" first integers being really used. The strings are stored from the highest to the lowest.
    /// * **Port**: `integer`. The number of the MIDI port used.
    /// * **Channel**: `integer`. The number of the MIDI channel used. The channel 10 is the drums channel.
    /// * **ChannelE**: `integer`. The number of the MIDI channel used for effects.
    /// * **Number of frets**: `integer`. The number of frets of the instrument.
    /// * **Height of the capo**: `integer`. The number of the fret on which a capo is present. If no capo is used, the value is `0x00000000`.
    /// * **Track's color**: `color`. The track's displayed color in Guitar Pro.
    fn read_track(&mut self, data: &[u8], seek: &mut usize, number: usize) -> GpResult<()> {
        let mut track = Track {
            number: number.to_i32_gp("track number")?,
            ..Default::default()
        };
        //read the flag
        let flags = read_byte(data, seek)?;
        //println!("read_track(), flags: {}", flags);
        track.percussion_track = (flags & 0x01) == 0x01; //Drums track
        track.twelve_stringed_guitar_track = (flags & 0x02) == 0x02; //12 stringed guitar track
        track.banjo_track = (flags & 0x04) == 0x04; //Banjo track

        track.name = read_byte_size_string(data, seek, 40)?;
        // Clamp string_count: valid range is 0..=7 (Guitar Pro caps at 7),
        // but malformed files may store larger ints.
        let string_count = (read_int(data, seek)?.clamp(0, 7)) as u8;
        track.strings.clear();
        for i in 0..7i8 {
            // Truncate rather than fail: MIDI note pitches fit in i8; garbage
            // slots (0x00_00_7F_00, etc.) just mean an unused string.
            let i_tuning = read_int(data, seek)? as i8;
            if string_count as i8 > i {
                track.strings.push((i + 1, i_tuning));
            }
        }
        //println!("tuning: {:?}", track.strings);
        track.port = read_int(data, seek)?.clamp(0, 255) as u8;
        track.channel_index =
            self.read_track_channel(data, seek, track.percussion_track, track.port)?;
        if self.channels[track.channel_index].is_percussion_channel() {
            track.percussion_track = true;
        }
        track.fret_count = read_int(data, seek)?.clamp(0, 255) as u8;
        track.offset = read_int(data, seek)?;
        track.color = read_color(data, seek)?;
        //println!("\tInstrument: {} \t Strings: {}/{} ({:?})", self.channels[index].get_instrument_name(), string_count, track.strings.len(), track.strings);
        self.tracks.push(track);
        Ok(())
    }

    /// Read track. If it's Guitar Pro 5.0 format and track is first then one blank byte is read. Then go track's flags. It presides the track's attributes:
    /// - *0x01*: drums track
    /// - *0x02*: 12 stringed guitar track
    /// - *0x04*: banjo track
    /// - *0x08*: track visibility
    /// - *0x10*: track is soloed
    /// - *0x20*: track is muted
    /// - *0x40*: RSE is enabled
    /// - *0x80*: show tuning in the header of the sheet.
    ///
    /// Flags are followed by:
    /// - Name: `String`. A 40 characters long string containing the track's name.
    /// - Number of strings: :ref:`int`. An integer equal to the number of strings of the track.
    /// - Tuning of the strings: `Table of integers`. The tuning of the strings is stored as a 7-integers table, the "Number of strings" first integers being really used. The strings are stored from the highest to the lowest.
    /// - Port: :ref:`int`. The number of the MIDI port used.
    /// - Channel. See `GP3File.readChannel`.
    /// - Number of frets: :ref:`int`. The number of frets of the instrument.
    /// - Height of the capo: :ref:`int`. The number of the fret on which a capo is set. If no capo is used, the value is 0.
    /// - Track's color. The track's displayed color in Guitar Pro.
    ///
    /// The properties are followed by second set of flags stored in a :ref:`short`:
    /// - *0x0001*: show tablature
    /// - *0x0002*: show standard notation
    /// - *0x0004*: chord diagrams are below standard notation
    /// - *0x0008*: show rhythm with tab
    /// - *0x0010*: force horizontal beams
    /// - *0x0020*: force channels 11 to 16
    /// - *0x0040*: diagram list on top of the score
    /// - *0x0080*: diagrams in the score
    /// - *0x0200*: auto let-ring
    /// - *0x0400*: auto brush
    /// - *0x0800*: extend rhythmic inside the tab
    ///
    /// Then follow:
    /// - Auto accentuation: :ref:`byte`. See :class:`guitarpro.models.Accentuation`.
    /// - MIDI bank: :ref:`byte`.
    /// - Track RSE. See `readTrackRSE`.
    fn read_track_v5(&mut self, data: &[u8], seek: &mut usize, number: usize) -> GpResult<()> {
        let mut track = Track {
            number: number.to_i32_gp("track number")?,
            ..Default::default()
        };
        if number == 0 || self.version.number == (5, 0, 0) {
            *seek += 1;
        } //always 0 //missing 3 skips?
        let flags1 = read_byte(data, seek)?;
        //println!("read_track_v5(), flags1: {} \t seek: {}", flags1, *seek);
        track.percussion_track = (flags1 & 0x01) == 0x01;
        track.twelve_stringed_guitar_track = (flags1 & 0x02) == 0x02;
        track.banjo_track = (flags1 & 0x04) == 0x04;
        track.visible = (flags1 & 0x08) == 0x08;
        track.solo = (flags1 & 0x10) == 0x10;
        track.mute = (flags1 & 0x20) == 0x20;
        track.use_rse = (flags1 & 0x40) == 0x40;
        track.indicate_tuning = (flags1 & 0x80) == 0x80;
        track.name = read_byte_size_string(data, seek, 40)?;
        let sc = read_int(data, seek)?;
        //println!("read_track_v5(), track:name: \"{}\", string count: {}", track.name, sc);
        let string_count = sc.to_u8_gp("string count")?;
        track.strings.clear();
        for i in 0i8..7i8 {
            let i_tuning = read_int(data, seek)?.to_i8_gp("string tuning")?;
            if string_count.to_i8_gp("string count")? > i {
                track.strings.push((i + 1, i_tuning));
            }
        }
        track.port = read_int(data, seek)?.clamp(0, 255) as u8;
        track.channel_index =
            self.read_track_channel(data, seek, track.percussion_track, track.port)?;
        if self.channels[track.channel_index].is_percussion_channel() {
            track.percussion_track = true;
        }
        track.fret_count = read_int(data, seek)?.clamp(0, 255) as u8;
        track.offset = read_int(data, seek)?;
        track.color = read_color(data, seek)?;

        let flags2 = read_short(data, seek)?;
        //println!("read_track_v5(), flags2: {}", flags2);
        track.settings.tablature = (flags2 & 0x0001) == 0x0001;
        track.settings.notation = (flags2 & 0x0002) == 0x0002;
        track.settings.diagram_are_below = (flags2 & 0x0004) == 0x0004;
        track.settings.show_rhythm = (flags2 & 0x0008) == 0x0008;
        track.settings.force_horizontal = (flags2 & 0x0010) == 0x0010;
        track.settings.force_channels = (flags2 & 0x0020) == 0x0020;
        track.settings.diagram_list = (flags2 & 0x0040) == 0x0040;
        track.settings.diagram_in_score = (flags2 & 0x0080) == 0x0080;
        //0x0100 ???
        track.settings.auto_let_ring = (flags2 & 0x0200) == 0x0200;
        track.settings.auto_brush = (flags2 & 0x0400) == 0x0400;
        track.settings.extend_rhythmic = (flags2 & 0x0800) == 0x0800;

        track.rse.auto_accentuation = get_accentuation(read_byte(data, seek)?)?;
        self.channels[track.channel_index].bank = read_byte(data, seek)?;
        self.read_track_rse(data, seek, &mut track)?;
        self.tracks.push(track);
        Ok(())
    }

    fn write_tracks(&self, data: &mut Vec<u8>, version: &(u8, u8, u8)) -> GpResult<()> {
        for i in 0..self.tracks.len() {
            if version.0 < 5 {
                self.write_track(data, i)?;
            } else {
                self.write_track_v5(data, i, version)?;
            }
        }
        if version.0 == 5 {
            write_placeholder_default(data, if version == &(5, 0, 0) { 2 } else { 1 });
        }
        Ok(())
    }
    fn write_track(&self, data: &mut Vec<u8>, number: usize) -> GpResult<()> {
        let mut flags = 0x00;
        if self.tracks[number].percussion_track {
            flags |= 0x01;
        }
        if self.tracks[number].twelve_stringed_guitar_track {
            flags |= 0x02;
        }
        if self.tracks[number].banjo_track {
            flags |= 0x04;
        }
        write_byte(data, flags);
        write_fixed_byte_size_string(data, &self.tracks[number].name, 40);
        write_i32(
            data,
            self.tracks[number].strings.len().to_i32_gp("strings len")?,
        );
        for i in 0..7usize {
            let mut tuning = 0i8;
            if i < self.tracks[number].strings.len() {
                tuning = self.tracks[number].strings[i].1;
            }
            write_i32(data, tuning.to_i32_gp("string tuning")?);
        }
        write_i32(data, self.tracks[number].port.to_i32_gp("port")?);
        write_track_channel(data, &self.channels, &self.tracks[number])?;
        write_i32(
            data,
            self.tracks[number].fret_count.to_i32_gp("fret count")?,
        );
        write_i32(data, self.tracks[number].offset);
        write_color(data, self.tracks[number].color);
        Ok(())
    }
    fn write_track_v5(
        &self,
        data: &mut Vec<u8>,
        number: usize,
        version: &(u8, u8, u8),
    ) -> GpResult<()> {
        if number == 0 || version == &(5, 0, 0) {
            write_placeholder_default(data, 1);
        }
        let mut flags1 = 0u8;
        if self.tracks[number].percussion_track {
            flags1 |= 0x01;
        }
        if self.tracks[number].twelve_stringed_guitar_track {
            flags1 |= 0x02;
        }
        if self.tracks[number].banjo_track {
            flags1 |= 0x04;
        }
        if self.tracks[number].visible {
            flags1 |= 0x08;
        }
        if self.tracks[number].solo {
            flags1 |= 0x10;
        }
        if self.tracks[number].mute {
            flags1 |= 0x20;
        }
        if self.tracks[number].use_rse {
            flags1 |= 0x40;
        }
        if self.tracks[number].indicate_tuning {
            flags1 |= 0x80;
        }
        write_byte(data, flags1);

        write_fixed_byte_size_string(data, &self.tracks[number].name, 40);

        write_i32(
            data,
            self.tracks[number].strings.len().to_i32_gp("strings len")?,
        );
        for i in 0..7usize {
            let mut tuning = 0i8;
            if i < self.tracks[number].strings.len() {
                tuning = self.tracks[number].strings[i].1;
            }
            write_i32(data, tuning.to_i32_gp("string tuning")?);
        }
        write_i32(data, self.tracks[number].port.to_i32_gp("port")?);
        write_track_channel(data, &self.channels, &self.tracks[number])?;
        write_i32(
            data,
            self.tracks[number].fret_count.to_i32_gp("fret count")?,
        );
        write_i32(data, self.tracks[number].offset);
        write_color(data, self.tracks[number].color);

        let mut flags2 = 0i16;
        if self.tracks[number].settings.tablature {
            flags2 |= 0x0001;
        }
        if self.tracks[number].settings.notation {
            flags2 |= 0x0002;
        }
        if self.tracks[number].settings.diagram_are_below {
            flags2 |= 0x0004;
        }
        if self.tracks[number].settings.show_rhythm {
            flags2 |= 0x0008;
        }
        if self.tracks[number].settings.force_horizontal {
            flags2 |= 0x0010;
        }
        if self.tracks[number].settings.force_channels {
            flags2 |= 0x0020;
        }
        if self.tracks[number].settings.diagram_list {
            flags2 |= 0x0040;
        }
        if self.tracks[number].settings.diagram_in_score {
            flags2 |= 0x0080;
        }
        if self.tracks[number].settings.auto_let_ring {
            flags2 |= 0x0200;
        }
        if self.tracks[number].settings.auto_brush {
            flags2 |= 0x0400;
        }
        if self.tracks[number].settings.extend_rhythmic {
            flags2 |= 0x0800;
        }
        write_i16(data, flags2);

        write_byte(
            data,
            from_accentuation(&self.tracks[number].rse.auto_accentuation),
        );
        write_byte(
            data,
            self.channels
                .get(track_channel_slot(&self.tracks[number]))
                .map_or(0, |c| c.bank),
        );
        self.write_track_rse(data, &self.tracks[number].rse, version);
        Ok(())
    }
}

/// The slot of `track`'s channel among the 64 the legacy formats store,
/// capped so a bad index (e.g. from converter metadata) still writes a
/// channel the reader accepts.
fn track_channel_slot(track: &Track) -> usize {
    track.channel_index.min(MIDI_CHANNEL_COUNT as usize - 1)
}

/// Write the track's channel pair: the 1-based channel slot that
/// `read_channel` turns back into `channel_index`, then the 1-based effect
/// channel. Both index all 64 channels (1–64, port 1 channel 1 first), not
/// a channel within the track's port, as PyGuitarPro also reads and writes
/// them. A song without that channel (one built by a converter) gets the
/// default effect channel, the slot after its own.
fn write_track_channel(
    data: &mut Vec<u8>,
    channels: &[MidiChannel],
    track: &Track,
) -> GpResult<()> {
    let slot = track_channel_slot(track);
    let effect_channel = channels
        .get(slot)
        .map_or((slot + 1) % MIDI_CHANNEL_COUNT as usize, |c| {
            c.effect_channel as usize
        });
    write_i32(data, (slot + 1).to_i32_gp("channel")?);
    write_i32(data, (effect_channel + 1).to_i32_gp("effect channel")?);
    Ok(())
}
