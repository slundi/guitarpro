use crate::audio::midi::*;
use crate::error::{GpResult, ToPrimitiveGp};
use crate::io::gpif_import::*;
use crate::io::primitive::*;
use crate::model::legacy::enums::*;
use crate::model::legacy::headers::*;
use crate::model::legacy::key_signature::*;
use crate::model::legacy::lyric::*;
use crate::model::legacy::measure::*;
use crate::model::legacy::page::*;
use crate::model::legacy::rse::*;
use crate::model::legacy::track::*;

// Struct utility to read file: https://stackoverflow.com/questions/55555538/what-is-the-correct-way-to-read-a-binary-file-in-chunks-of-a-fixed-size-and-stor
/// A musical-position → audio-time anchor used to synchronize the score with an
/// embedded backing track (**GP8** feature). Derived from `<Automation
/// Type="SyncPoint">` in the GPIF; `frame_offset` is an absolute audio-frame
/// offset, so `frame_offset / sample_rate` yields a playback timestamp.
#[derive(Debug, Clone, Default)]
pub struct SyncPoint {
    pub bar_index: i32,
    pub bar_occurrence: i32,
    pub modified_tempo: Option<f64>,
    pub original_tempo: Option<f64>,
    pub frame_offset: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct Song {
    pub version: Version,
    pub clipboard: Option<Clipboard>,

    pub name: String,
    pub subtitle: String, //Guitar Pro
    pub artist: String,
    pub album: String,
    pub words: String,  //GP
    pub author: String, //music by
    pub date: String,
    pub copyright: String,
    /// Tab writer
    pub writer: String,
    pub transcriber: String,
    pub instructions: String,
    pub comments: String,
    pub notice: Vec<String>,

    pub tracks: Vec<Track>,
    pub measure_headers: Vec<MeasureHeader>,
    pub channels: Vec<MidiChannel>,
    pub lyrics: Lyrics,
    pub tempo: i16,
    pub hide_tempo: bool,
    pub tempo_name: String,
    /// The first bar is a pickup, shorter than its meter (GP6+).
    pub anacrusis: bool,
    pub key: KeySignature,

    /// SyncPoint anchors (GP8), in file order.
    pub sync_points: Vec<SyncPoint>,
    /// Embedded backing-track audio (e.g. `Content/Assets/*.mp3`), raw bytes
    /// (GP8 feature).
    pub backing_track_audio: Option<Vec<u8>>,

    pub triplet_feel: TripletFeel,
    pub master_effect: RseMasterEffect,

    pub page_setup: PageSetup,

    //Used to read the file
    pub current_measure_number: Option<usize>,
    pub current_track: Option<usize>,
    pub current_voice_number: Option<usize>,
    pub current_beat_number: Option<usize>,
}

impl Default for Song {
    fn default() -> Self {
        Song {
            version: Version {
                data: String::with_capacity(30),
                clipboard: false,
                number: (5, 1, 0),
            },
            clipboard: None,
            name: String::new(),
            subtitle: String::new(),
            artist: String::new(),
            album: String::new(),
            words: String::new(),
            author: String::new(),
            date: String::new(),
            copyright: String::new(),
            writer: String::new(),
            transcriber: String::new(),
            comments: String::new(),
            notice: Vec::new(),
            instructions: String::new(),
            tracks: Vec::new(),
            measure_headers: Vec::new(),
            channels: Vec::with_capacity(64),
            lyrics: Lyrics::default(),
            tempo: 120,
            hide_tempo: false,
            tempo_name: String::from("Moderate"),
            anacrusis: false,
            key: KeySignature::default(),
            sync_points: Vec::new(),
            backing_track_audio: None,

            triplet_feel: TripletFeel::None,
            current_measure_number: None,
            current_track: None,
            current_voice_number: None,
            current_beat_number: None,

            page_setup: PageSetup::default(),

            master_effect: RseMasterEffect::default(),
        }
    }
}

/// Parse a GPIF `<GPVersion>` string like `"8.1.3"` into a `(major, minor,
/// patch)` tuple. Falls back to `(7, 0, 0)` for unparseable values (the `.gp`
/// container format starts at GP7).
fn parse_gpif_version(s: &str) -> (u8, u8, u8) {
    let parts: Vec<&str> = s.split('.').collect();
    let num = |i: usize| parts.get(i).and_then(|p| p.parse().ok()).unwrap_or(0);
    (num(0).max(7), num(1), num(2))
}

impl Song {
    /// Read the song. A song consists of score information, triplet feel, tempo, song key, MIDI channels, measure and track count, measure headers, tracks, measures.
    /// - Version: `byte-size-string` of size 30.
    /// - Score information. See `readInfo`.
    /// - Triplet feel: `bool`. If value is true, then triplet feel is set to eigth.
    /// - Tempo: `int`.
    /// - Key: `int`. Key signature of the song.
    /// - MIDI channels. See `readMidiChannels`.
    /// - Number of measures: `int`.
    /// - Number of tracks: `int`.
    /// - Measure headers. See `readMeasureHeaders`.
    /// - Tracks. See `read_tracks()`.
    /// - Measures. See `read_measures()`.
    pub fn read_gp3(&mut self, data: &[u8]) -> GpResult<()> {
        self.read_gp3_to_end(data).map(|_| ())
    }

    /// [`Self::read_gp3`], telling where in `data` the reading stopped.
    pub(crate) fn read_gp3_to_end(&mut self, data: &[u8]) -> GpResult<usize> {
        let mut seek: usize = 0;
        self.version = read_version_string(data, &mut seek)?;
        self.read_info(data, &mut seek)?;
        self.triplet_feel = if read_bool(data, &mut seek)? {
            TripletFeel::Eighth
        } else {
            TripletFeel::None
        };
        //println!("Triplet feel: {}", self.triplet_feel);
        // Tempo is written as `int` but semantically fits `i16` (real BPM).
        // Garbage in this slot (e.g. GP2 files loaded via the GP3 reader) is
        // truncated rather than rejected.
        self.tempo =
            read_int(data, &mut seek)?.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        // Key signature is `-7..=7`; garbage values mean the file was written
        // with an unusual editor. Truncate rather than fail.
        self.key.key = read_int(data, &mut seek)? as i8;
        //println!("Tempo: {} bpm\t\tKey: {}", self.tempo, self.key.to_string());
        self.read_midi_channels(data, &mut seek)?;
        // Guard against negative counts in malformed files. Cap at a very
        // generous ceiling (100k) so we don't try to allocate absurd amounts
        // for a garbage-in-garbage-out header.
        let measure_count = read_int(data, &mut seek)?.clamp(0, 100_000) as usize;
        let track_count = read_int(data, &mut seek)?.clamp(0, 100_000) as usize;
        //println!("Measures count: {}\tTrack count: {}", measure_count, track_count);
        // Read measure headers. The *measures* are written one after another, their number have been specified previously.
        self.read_measure_headers(data, &mut seek, measure_count)?;
        self.current_measure_number = Some(0);
        self.read_tracks(data, &mut seek, track_count)?;
        self.read_measures(data, &mut seek)?;
        Ok(seek)
    }
    /// Read the song. A song consists of score information, triplet feel, tempo, song key, MIDI channels, measure and track count, measure headers, tracks, measures.
    /// - Version: `byte-size-string` of size 30.
    /// - Score information. See `readInfo`.
    /// - Triplet feel: `bool`. If value is true, then triplet feel is set to eigth.
    /// - Lyrics. See `read_lyrics()`.
    /// - Tempo: `int`.
    /// - Key: `int`. Key signature of the song.
    /// - Octave: `signed-byte`. Reserved for future uses.
    /// - MIDI channels. See `readMidiChannels`.
    /// - Number of measures: `int`.
    /// - Number of tracks: `int`.
    /// - Measure headers. See `readMeasureHeaders`.
    /// - Tracks. See `read_tracks()`.
    /// - Measures. See `read_measures()`.
    pub fn read_gp4(&mut self, data: &[u8]) -> GpResult<()> {
        self.read_gp4_to_end(data).map(|_| ())
    }

    /// [`Self::read_gp4`], telling where in `data` the reading stopped.
    pub(crate) fn read_gp4_to_end(&mut self, data: &[u8]) -> GpResult<usize> {
        let mut seek: usize = 0;
        self.version = read_version_string(data, &mut seek)?;
        self.read_clipboard(data, &mut seek)?;
        self.read_info(data, &mut seek)?;
        self.triplet_feel = if read_bool(data, &mut seek)? {
            TripletFeel::Eighth
        } else {
            TripletFeel::None
        };
        //println!("Triplet feel: {}", self.triplet_feel);
        self.lyrics = self.read_lyrics(data, &mut seek)?; //read lyrics
        // Tempo is written as `int` but semantically fits `i16` (real BPM).
        // Garbage in this slot (e.g. GP2 files loaded via the GP3 reader) is
        // truncated rather than rejected.
        self.tempo =
            read_int(data, &mut seek)?.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        // Key signature is `-7..=7`; garbage values mean the file was written
        // with an unusual editor. Truncate rather than fail.
        self.key.key = read_int(data, &mut seek)? as i8;
        //println!("Tempo: {} bpm\t\tKey: {}", self.tempo, self.key.to_string());
        read_signed_byte(data, &mut seek)?; //octave
        self.read_midi_channels(data, &mut seek)?;
        // Guard against negative counts in malformed files. Cap at a very
        // generous ceiling (100k) so we don't try to allocate absurd amounts
        // for a garbage-in-garbage-out header.
        let measure_count = read_int(data, &mut seek)?.clamp(0, 100_000) as usize;
        let track_count = read_int(data, &mut seek)?.clamp(0, 100_000) as usize;
        //println!("Measures count: {}\tTrack count: {}", measure_count, track_count);
        // Read measure headers. The *measures* are written one after another, their number have been specified previously.
        self.read_measure_headers(data, &mut seek, measure_count)?;
        //self.current_measure_number = Some(0);
        self.read_tracks(data, &mut seek, track_count)?;
        self.read_measures(data, &mut seek)?;
        Ok(seek)
    }
    pub fn read_gp5(&mut self, data: &[u8]) -> GpResult<()> {
        self.read_gp5_to_end(data).map(|_| ())
    }

    /// [`Self::read_gp5`], telling where in `data` the reading stopped.
    pub(crate) fn read_gp5_to_end(&mut self, data: &[u8]) -> GpResult<usize> {
        let mut seek: usize = 0;
        self.version = read_version_string(data, &mut seek)?;
        self.read_clipboard(data, &mut seek)?;
        self.read_info(data, &mut seek)?;
        self.lyrics = self.read_lyrics(data, &mut seek)?; //read lyrics
        self.master_effect = self.read_rse_master_effect(data, &mut seek)?;
        self.read_page_setup(data, &mut seek)?;
        self.tempo_name = read_int_size_string(data, &mut seek)?;
        // Tempo is written as `int` but semantically fits `i16` (real BPM).
        // Garbage in this slot (e.g. GP2 files loaded via the GP3 reader) is
        // truncated rather than rejected.
        self.tempo =
            read_int(data, &mut seek)?.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        self.hide_tempo = if self.version.number > (5, 0, 0) {
            read_bool(data, &mut seek)?
        } else {
            false
        };
        self.key.key = read_signed_byte(data, &mut seek)?;
        read_int(data, &mut seek)?; //octave
        self.read_midi_channels(data, &mut seek)?;
        let directions = self.read_directions(data, &mut seek)?;
        self.master_effect.reverb = read_int(data, &mut seek)?.to_f32_gp("reverb")?;
        // Guard against negative counts in malformed files. Cap at a very
        // generous ceiling (100k) so we don't try to allocate absurd amounts
        // for a garbage-in-garbage-out header.
        let measure_count = read_int(data, &mut seek)?.clamp(0, 100_000) as usize;
        let track_count = read_int(data, &mut seek)?.clamp(0, 100_000) as usize;
        self.read_measure_headers_v5(data, &mut seek, measure_count, &directions)?;
        self.read_tracks_v5(data, &mut seek, track_count)?;
        self.read_measures(data, &mut seek)?;
        Ok(seek)
    }
    /// Read Guitar Pro 7+ file (.gp)
    pub fn read_gp(&mut self, data: &[u8]) -> GpResult<()> {
        use crate::io::gpx::read_gp_with_audio;
        let (gpif, audio) = read_gp_with_audio(data)?;
        self.backing_track_audio = audio;
        // The ZIP `VERSION` marker stays "7.0" for both GP7 and GP8; the GPIF
        // declares the true format version (e.g. "8.1.3" for GP8).
        self.version = match gpif.version.as_deref().map(parse_gpif_version) {
            Some(n) => Version {
                data: gpif.version.clone().unwrap_or_default(),
                number: n,
                clipboard: false,
            },
            None => Version {
                data: String::from("7.0"),
                number: (7, 0, 0),
                clipboard: false,
            },
        };
        self.read_gpif(&gpif);
        Ok(())
    }
    /// Read Guitar Pro 6 file (.gpx)
    pub fn read_gpx(&mut self, data: &[u8]) -> GpResult<()> {
        use crate::io::gpx::read_gpx;
        let gpif = read_gpx(data)?;
        self.version.number = (6, 0, 0);
        self.read_gpif(&gpif);
        Ok(())
    }

    /// Write this song as a Guitar Pro 6 (.gpx) binary.
    pub fn write_gpx(&self) -> GpResult<Vec<u8>> {
        crate::io::gpx::write_gpx_bytes(self)
    }

    /// Write this song as a Guitar Pro 7+ (.gp) binary.
    pub fn write_gp(&self) -> GpResult<Vec<u8>> {
        crate::io::gpx::write_gp_bytes(self)
    }

    /// Read information (name, artist, ...)
    fn read_info(&mut self, data: &[u8], seek: &mut usize) -> GpResult<()> {
        self.name = read_int_byte_size_string(data, seek)?; //.replace("\r", " ").replace("\n", " ").trim().to_owned();
        self.subtitle = read_int_byte_size_string(data, seek)?;
        self.artist = read_int_byte_size_string(data, seek)?;
        self.album = read_int_byte_size_string(data, seek)?;
        self.words = read_int_byte_size_string(data, seek)?; //music
        self.author = if self.version.number.0 < 5 {
            self.words.clone()
        } else {
            read_int_byte_size_string(data, seek)?
        };
        self.copyright = read_int_byte_size_string(data, seek)?;
        self.writer = read_int_byte_size_string(data, seek)?; //tabbed by
        self.instructions = read_int_byte_size_string(data, seek)?; //instructions
        //notices
        // Guard against negative / absurd counts in malformed files. Cap to a
        // sensible upper bound so a corrupt count doesn't allocate wildly or
        // panic.
        let nc = read_int(data, seek)?.clamp(0, 10_000) as usize;
        for _ in 0..nc {
            self.notice.push(read_int_byte_size_string(data, seek)?);
        }
        Ok(())
    }

    /*pub const _MAX_STRINGS: i32 = 25;
    pub const _MIN_STRINGS: i32 = 1;
    pub const _MAX_OFFSET: i32 = 24;
    pub const _MIN_OFFSET: i32 = -24;*/

    /// Write data to a Vec<u8>, you are free to use the encoded data to write it in a file or in a database or do something else.
    pub fn write(&self, version: (u8, u8, u8), clipboard: Option<bool>) -> GpResult<Vec<u8>> {
        let mut data: Vec<u8> = Vec::with_capacity(8388608); //capacity of 8MB, should be sufficient
        write_version(&mut data, version);
        if clipboard.is_some_and(|c| c) && version.0 >= 4 {
            self.write_clipboard(&mut data, &version)?;
        }
        self.write_info(&mut data, version)?;
        if version.0 < 5 {
            write_bool(&mut data, self.triplet_feel != TripletFeel::None);
        }
        if version.0 >= 4 {
            self.write_lyrics(&mut data)?;
        }
        if version > (5, 0, 0) {
            self.write_rse_master_effect(&mut data);
        }
        if version.0 >= 5 {
            self.write_page_setup(&mut data)?;
            write_int_size_string(&mut data, &self.tempo_name);
        }
        write_i32(&mut data, self.tempo.to_i32_gp("tempo")?);
        if version > (5, 0, 0) {
            write_bool(&mut data, self.hide_tempo);
        }
        write_i32(&mut data, self.key.key.to_i32_gp("key signature")?);

        if version.0 >= 4 {
            write_signed_byte(&mut data, 0);
        } //octave
        self.write_midi_channels(&mut data); //TODO: fixme for writing
        //return data;

        if version.0 == 5 {
            self.write_directions(&mut data)?;
            self.write_master_reverb(&mut data);
        }

        write_i32(
            &mut data,
            self.tracks[0].measures.len().to_i32_gp("measures count")?,
        );
        write_i32(&mut data, self.tracks.len().to_i32_gp("tracks count")?);
        self.write_measure_headers(&mut data, &version)?;
        self.write_tracks(&mut data, &version)?;
        self.write_measures(&mut data, &version)?;
        write_i32(&mut data, 0);
        Ok(data)
    }
    fn write_info(&self, data: &mut Vec<u8>, version: (u8, u8, u8)) -> GpResult<()> {
        write_int_byte_size_string(data, &self.name);
        write_int_byte_size_string(data, &self.subtitle);
        write_int_byte_size_string(data, &self.artist);
        write_int_byte_size_string(data, &self.album);
        if version.0 < 5 {
            write_int_byte_size_string(data, &self.pack_author());
        } else {
            write_int_byte_size_string(data, &self.words);
            write_int_byte_size_string(data, &self.author);
        }
        write_int_byte_size_string(data, &self.copyright);
        write_int_byte_size_string(data, &self.writer);
        write_int_byte_size_string(data, &self.instructions);
        write_i32(data, self.notice.len().to_i32_gp("notice count")?);
        for i in 0..self.notice.len() {
            write_int_byte_size_string(data, &self.notice[i]);
        }
        Ok(())
    }
    fn pack_author(&self) -> String {
        if !self.words.is_empty() && !self.author.is_empty() {
            if self.words != self.author {
                let mut s = self.words.clone();
                s.push_str(", ");
                s.push_str(&self.author);
                s
            } else {
                self.words.clone()
            }
        } else {
            let mut s = self.words.clone();
            s.push_str(&self.author);
            s
        }
    }
}
