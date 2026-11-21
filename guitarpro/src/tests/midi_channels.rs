//! Tracks keep their MIDI port and channel through every converter: the
//! legacy model numbers 64 channel slots (4 ports × 16 channels), GPIF and
//! the optimized model a 0-based port and a channel on it, MusicXML a
//! 1-based channel.

use super::common::{TestResult, read_file, read_gp7};
use crate::audio::midi::{ChannelSlots, MidiChannel};
use crate::convert::guitarpro::musicxml_to_legacy_song;
use crate::convert::legacy::loaded_score_to_legacy_song;
use crate::convert::musicxml::song_to_score_partwise;
use crate::convert::optimized::legacy::legacy_song_to_loaded_score;
use crate::io::gpif::Gpif;
use crate::io::gpif_export::SongGpifExportOps;
use crate::io::gpif_import::SongGpifOps;
use crate::model::legacy::song::Song;
use crate::model::musicxml::ScorePartwise;
use crate::model::musicxml::part_list::PartListItem;

/// `test/tempo.gp5` with three tracks on the slots 3 (port 1), 26 (port 2,
/// channel 10: drums) and 5 (port 1), as read back from GP5.
fn song_on_three_ports() -> TestResult<Song> {
    let mut song = Song::default();
    song.read_gp5(&read_file(String::from("test/tempo.gp5")))?;
    let template = song.tracks.first().cloned().unwrap_or_default();
    song.tracks = [2usize, 25, 4]
        .iter()
        .enumerate()
        .map(|(i, &slot)| {
            let mut track = template.clone();
            track.number = i as i32 + 1;
            track.channel_index = slot;
            track.port = (slot / 16) as u8 + 1;
            track.percussion_track = false;
            track
        })
        .collect();
    song.channels[2].instrument = 40;
    song.channels[4].instrument = 73;
    let bytes = song.write((5, 0, 0), None)?;
    let mut back = Song::default();
    back.read_gp5(&bytes)?;
    Ok(back)
}

fn slots(song: &Song) -> Vec<usize> {
    song.tracks.iter().map(|t| t.channel_index).collect()
}

fn ports(song: &Song) -> Vec<u8> {
    song.tracks.iter().map(|t| t.port).collect()
}

fn programs(song: &Song) -> Vec<i32> {
    song.tracks
        .iter()
        .map(|t| {
            song.channels
                .get(t.channel_index)
                .map_or(-1, |c| c.instrument)
        })
        .collect()
}

#[test]
fn gpif_round_trip_keeps_port_and_channel() -> TestResult {
    let song = song_on_three_ports()?;
    let xml = song.write_gpif_xml();
    assert!(xml.contains("<Port>0</Port><PrimaryChannel>2</PrimaryChannel>"));
    // The drum track: port 2 (0-based 1), channel 10, effects on channel 10 too.
    assert!(xml.contains(
        "<Port>1</Port><PrimaryChannel>9</PrimaryChannel><SecondaryChannel>9</SecondaryChannel>"
    ));
    assert!(xml.contains("<Program>40</Program>"));

    let gpif: Gpif = quick_xml::de::from_str(&xml)?;
    let mut back = Song::default();
    back.read_gpif(&gpif);
    assert_eq!(slots(&back), vec![2, 25, 4]);
    assert_eq!(ports(&back), vec![1, 2, 1]);
    let drums: Vec<bool> = back.tracks.iter().map(|t| t.percussion_track).collect();
    assert_eq!(drums, vec![false, true, false]);
    assert_eq!(programs(&back)[0], 40);
    assert_eq!(programs(&back)[2], 73);
    Ok(())
}

/// GP7 names the track's MIDI output `<MidiConnection>`, not `<GeneralMidi>`.
#[test]
fn gp7_midi_connection_sets_the_slot() -> TestResult {
    let song = song_on_three_ports()?;
    let xml = song
        .write_gpif_xml()
        .replace("GeneralMidi>", "MidiConnection>");
    let gpif: Gpif = quick_xml::de::from_str(&xml)?;
    let mut back = Song::default();
    back.read_gpif(&gpif);
    assert_eq!(slots(&back), vec![2, 25, 4]);
    Ok(())
}

/// Tracks on the same channel of different ports stay apart in GP5.
#[test]
fn gpif_tracks_on_two_ports_write_to_two_slots() -> TestResult {
    let mut song = song_on_three_ports()?;
    song.tracks[0].channel_index = 0;
    song.tracks[2].channel_index = 16;
    let gpif: Gpif = quick_xml::de::from_str(&song.write_gpif_xml())?;
    let mut imported = Song::default();
    imported.read_gpif(&gpif);
    let bytes = imported.write((5, 0, 0), None)?;
    let mut back = Song::default();
    back.read_gp5(&bytes)?;
    assert_eq!(slots(&back), vec![0, 25, 16]);
    Ok(())
}

/// Without the GP metadata the optimized model carries, the converter
/// rebuilds each track's slot from the instrument's port and channel.
#[test]
fn optimized_round_trip_keeps_the_port() -> TestResult {
    let song = song_on_three_ports()?;
    let mut loaded = legacy_song_to_loaded_score(&song);
    let ports: Vec<u8> = loaded
        .score
        .instruments
        .iter()
        .map(|i| i.midi_port)
        .collect();
    assert_eq!(ports, vec![0, 1, 0]);
    if let Some(id) = loaded.score.metadata.identification.as_mut() {
        id.miscellaneous.clear();
    }
    let back = loaded_score_to_legacy_song(&loaded);
    assert_eq!(slots(&back), vec![2, 25, 4]);
    assert_eq!(programs(&back)[0], 40);
    assert_eq!(programs(&back)[2], 73);
    Ok(())
}

fn musicxml_part(id: &str, channel: Option<u8>, program: u8, unpitched: bool) -> String {
    let channel = channel.map_or(String::new(), |c| {
        format!("<midi-channel>{c}</midi-channel>")
    });
    let unpitched = if unpitched {
        "<midi-unpitched>36</midi-unpitched>"
    } else {
        ""
    };
    format!(
        r#"<score-part id="{id}"><part-name>{id}</part-name>
        <score-instrument id="{id}-I1"><instrument-name>{id}</instrument-name></score-instrument>
        <midi-instrument id="{id}-I1">{channel}<midi-program>{program}</midi-program>{unpitched}</midi-instrument>
        </score-part>"#
    )
}

fn musicxml_measure(id: &str) -> String {
    format!(
        r#"<part id="{id}"><measure number="1">
        <attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes>
        <note><rest/><duration>4</duration><voice>1</voice><type>whole</type></note>
        </measure></part>"#
    )
}

/// MusicXML parts keep their `<midi-channel>`: a drum part on channel 10
/// is written to GP5 on channel 10, and two parts asking for channel 1
/// get a channel each on the first port instead of sharing one slot.
#[test]
fn musicxml_parts_keep_their_channels_in_gp5() -> TestResult {
    let parts = [
        ("P1", Some(10), 1, true),
        ("P2", Some(1), 30, false),
        ("P3", Some(1), 34, false),
        ("P4", None, 41, false),
    ];
    let part_list: String = parts
        .iter()
        .map(|&(id, ch, prog, unpitched)| musicxml_part(id, ch, prog, unpitched))
        .collect();
    let bodies: String = parts.iter().map(|&(id, ..)| musicxml_measure(id)).collect();
    let xml = format!(
        r#"<score-partwise version="4.0"><part-list>{part_list}</part-list>{bodies}</score-partwise>"#
    );
    let src: ScorePartwise = quick_xml::de::from_str(&xml)?;
    let song = musicxml_to_legacy_song(&src);
    assert_eq!(slots(&song), vec![9, 0, 1, 2]);

    let bytes = song.write((5, 0, 0), None)?;
    let mut back = Song::default();
    back.read_gp5(&bytes)?;
    assert_eq!(slots(&back), vec![9, 0, 1, 2]);
    assert_eq!(ports(&back), vec![1, 1, 1, 1]);
    assert!(back.tracks[0].percussion_track);
    // MusicXML programs are 1-based.
    assert_eq!(programs(&back)[1..], [29, 33, 40]);
    Ok(())
}

#[test]
fn channel_port_and_number() {
    let channel = MidiChannel {
        channel: 25,
        ..Default::default()
    };
    assert_eq!(channel.midi_port(), 1);
    assert_eq!(channel.midi_channel(), 9);
    assert!(channel.is_percussion_channel());
}

/// A taken pitched channel sends the next track to a free pitched slot on
/// the same port, then on the next; drum tracks share channel 10.
#[test]
fn slots_fall_back_to_a_free_slot_on_the_port() {
    let mut slots = ChannelSlots::default();
    let pitched: Vec<usize> = (0..16).map(|_| slots.claim(0, 0)).collect();
    let mut expected: Vec<usize> = (0..16).filter(|&s| s != 9).collect();
    expected.push(16);
    assert_eq!(pitched, expected);
    let drums: Vec<usize> = (0..2).map(|_| slots.claim(0, 9)).collect();
    assert_eq!(drums, vec![9, 9]);
}

/// Effect channels go to free pitched channels on the track's port, never
/// on another track's channel or the drum channel.
#[test]
fn effect_channels_avoid_track_and_drum_channels() -> TestResult {
    let parts = [
        ("P1", Some(1), 30, false),
        ("P2", Some(2), 34, false),
        ("P3", Some(9), 41, false),
    ];
    let part_list: String = parts
        .iter()
        .map(|&(id, ch, prog, unpitched)| musicxml_part(id, ch, prog, unpitched))
        .collect();
    let bodies: String = parts.iter().map(|&(id, ..)| musicxml_measure(id)).collect();
    let xml = format!(
        r#"<score-partwise version="4.0"><part-list>{part_list}</part-list>{bodies}</score-partwise>"#
    );
    let src: ScorePartwise = quick_xml::de::from_str(&xml)?;
    let song = musicxml_to_legacy_song(&src);
    let mains = slots(&song);
    assert_eq!(mains, vec![0, 1, 8]);
    let effects: Vec<usize> = mains
        .iter()
        .map(|&slot| usize::from(song.channels[slot].effect_channel))
        .collect();
    assert_eq!(effects, vec![2, 3, 10]);
    Ok(())
}

/// Instruments on one channel (as MuseScore gives them all) get slots of
/// their own, and each track's port is the one its slot is on. The drum
/// instrument goes on channel 10, the only way GP3/4 know a drum track.
#[test]
fn optimized_tracks_on_one_channel_get_own_slots_and_ports() -> TestResult {
    let mut loaded = legacy_song_to_loaded_score(&song_on_three_ports()?);
    for instrument in &mut loaded.score.instruments {
        instrument.midi_channel = 0;
        instrument.midi_port = 0;
    }
    if let Some(id) = loaded.score.metadata.identification.as_mut() {
        id.miscellaneous.clear();
    }
    let back = loaded_score_to_legacy_song(&loaded);
    assert_eq!(slots(&back), vec![0, 9, 1]);
    assert_eq!(ports(&back), vec![1, 1, 1]);
    let bytes = back.write((4, 0, 0), None)?;
    let mut gp4 = Song::default();
    gp4.read_gp4(&bytes)?;
    assert!(gp4.tracks[1].percussion_track);
    Ok(())
}

/// GP7 keeps the program in the track's `<Sounds>`, not in
/// `<MidiConnection>`; it reaches GPX and the GP5 channel table.
#[test]
fn gp7_program_comes_from_its_sound() -> TestResult {
    let song = read_gp7("test/bend.gp");
    assert_eq!(song.tracks[0].midi_program_gpif, Some(29));
    let xml = song.write_gpif_xml();
    assert!(xml.contains("<Program>29</Program>"), "{xml}");
    let bytes = song.write((5, 0, 0), None)?;
    let mut gp5 = Song::default();
    gp5.read_gp5(&bytes)?;
    assert_eq!(programs(&gp5)[0], 29);
    Ok(())
}

/// A GP7 track without a sound gets no invented program.
#[test]
fn gp7_track_without_sound_writes_no_program() -> TestResult {
    let song = read_gp7("test/volta.gp");
    let xml = song.write_gpif_xml();
    let without_program = xml.replace("<Program>25</Program>", "");
    let gpif: Gpif = quick_xml::de::from_str(&without_program)?;
    let mut back = Song::default();
    back.read_gpif(&gpif);
    assert!(!back.write_gpif_xml().contains("<Program>"));
    Ok(())
}

/// A score built from another format (here: GP5 through the internal
/// model, with no GP data kept) still exports each track's program.
#[test]
fn programs_reach_gpif_from_the_internal_model() -> TestResult {
    let mut loaded = legacy_song_to_loaded_score(&song_on_three_ports()?);
    if let Some(id) = loaded.score.metadata.identification.as_mut() {
        id.miscellaneous.clear();
    }
    let xml = loaded_score_to_legacy_song(&loaded).write_gpif_xml();
    assert!(xml.contains("<Program>40</Program>"), "{xml}");
    assert!(xml.contains("<Program>73</Program>"), "{xml}");
    Ok(())
}

/// Two GPIF drum tracks on the same channel 10 (a kit and a percussion
/// track) keep sharing it instead of one moving to another port.
#[test]
fn gpif_drum_tracks_share_channel_ten() -> TestResult {
    let mut song = song_on_three_ports()?;
    song.tracks[0].channel_index = 9;
    song.tracks[0].percussion_track = true;
    song.tracks[2].channel_index = 9;
    song.tracks[2].percussion_track = true;
    let gpif: Gpif = quick_xml::de::from_str(&song.write_gpif_xml())?;
    let mut back = Song::default();
    back.read_gpif(&gpif);
    assert_eq!(slots(&back), vec![9, 25, 9]);
    Ok(())
}

/// An effect channel on another port can't be written to GPIF, so the
/// track plays its effects on its own channel, not on channel 0.
#[test]
fn gpif_effect_channel_on_another_port_falls_back() -> TestResult {
    let mut song = song_on_three_ports()?;
    song.tracks[0].channel_index = 15;
    song.channels[15].effect_channel = 16;
    let xml = song.write_gpif_xml();
    assert!(
        xml.contains("<PrimaryChannel>15</PrimaryChannel><SecondaryChannel>15</SecondaryChannel>"),
        "{xml}"
    );
    Ok(())
}

/// A MusicXML drum part naming a channel other than 10 still goes on
/// channel 10, the only way GP knows a drum track.
#[test]
fn musicxml_drum_part_goes_on_channel_ten() -> TestResult {
    let xml = format!(
        r#"<score-partwise version="4.0"><part-list>{}</part-list>{}</score-partwise>"#,
        musicxml_part("P1", Some(1), 1, true),
        musicxml_measure("P1")
    );
    let src: ScorePartwise = quick_xml::de::from_str(&xml)?;
    let song = musicxml_to_legacy_song(&src);
    assert_eq!(slots(&song), vec![9]);
    assert!(song.tracks[0].percussion_track);
    Ok(())
}

/// A track without MIDI data doesn't take a channel a later track names.
#[test]
fn gpif_explicit_channels_are_claimed_first() -> TestResult {
    let mut song = song_on_three_ports()?;
    song.tracks[2].channel_index = 0;
    let xml = song.write_gpif_xml();
    let start = xml.find("<GeneralMidi>").ok_or("no GeneralMidi")?;
    let end = xml.find("</GeneralMidi>").ok_or("no GeneralMidi")? + "</GeneralMidi>".len();
    let xml = format!("{}{}", &xml[..start], &xml[end..]);
    let gpif: Gpif = quick_xml::de::from_str(&xml)?;
    let mut back = Song::default();
    back.read_gpif(&gpif);
    assert_eq!(slots(&back), vec![1, 25, 0]);
    Ok(())
}

/// GPIF ports are 0-based, also when no track is on the first port.
#[test]
fn gpif_tracks_only_on_later_ports_round_trip() -> TestResult {
    let mut song = song_on_three_ports()?;
    for track in &mut song.tracks {
        track.channel_index += 16;
    }
    let gpif: Gpif = quick_xml::de::from_str(&song.write_gpif_xml())?;
    let mut back = Song::default();
    back.read_gpif(&gpif);
    assert_eq!(slots(&back), vec![18, 41, 20]);
    assert_eq!(ports(&back), vec![2, 3, 2]);
    Ok(())
}

/// MusicXML keeps the port in `<midi-device port>`, so tracks on the same
/// channel of two ports stay apart through MusicXML.
#[test]
fn musicxml_round_trip_keeps_the_port() -> TestResult {
    let mut song = song_on_three_ports()?;
    song.tracks[2].channel_index = 18;
    song.channels[18].instrument = 73;
    let partwise = song_to_score_partwise(&song);
    let ports: Vec<Option<u8>> = partwise
        .part_list
        .items
        .iter()
        .filter_map(|item| match item {
            PartListItem::ScorePart(sp) => Some(sp.midi_devices.first().and_then(|d| d.port)),
            _ => None,
        })
        .collect();
    assert_eq!(ports, vec![None, Some(2), Some(2)]);

    let back = musicxml_to_legacy_song(&partwise);
    assert_eq!(slots(&back), vec![2, 25, 18]);
    assert_eq!(programs(&back)[0], 40);
    assert_eq!(programs(&back)[2], 73);
    Ok(())
}

/// A MusicXML part's program reaches GPIF; a part without one gets no
/// invented default program.
#[test]
fn musicxml_programs_reach_gpif_only_when_given() -> TestResult {
    let part_list = format!(
        "{}{}",
        musicxml_part("P1", Some(1), 30, false),
        r#"<score-part id="P2"><part-name>P2</part-name>
        <midi-instrument id="P2-I1"><midi-channel>10</midi-channel><midi-unpitched>36</midi-unpitched></midi-instrument>
        </score-part>"#
    );
    let xml = format!(
        r#"<score-partwise version="4.0"><part-list>{part_list}</part-list>{}{}</score-partwise>"#,
        musicxml_measure("P1"),
        musicxml_measure("P2")
    );
    let src: ScorePartwise = quick_xml::de::from_str(&xml)?;
    let gpif = musicxml_to_legacy_song(&src).write_gpif_xml();
    assert_eq!(gpif.matches("<Program>").count(), 1, "{gpif}");
    assert!(gpif.contains("<Program>29</Program>"));
    Ok(())
}

/// The last slot's effect channel stays on its port, off the other tracks'
/// channels, instead of naming a 65th channel.
#[test]
fn last_slot_effect_channel_stays_in_range() -> TestResult {
    let mut loaded = legacy_song_to_loaded_score(&song_on_three_ports()?);
    for instrument in &mut loaded.score.instruments {
        instrument.midi_channel = 15;
        instrument.midi_port = 3;
    }
    if let Some(id) = loaded.score.metadata.identification.as_mut() {
        id.miscellaneous.clear();
    }
    let back = loaded_score_to_legacy_song(&loaded);
    assert_eq!(slots(&back), vec![63, 57, 48]);
    assert_eq!(back.channels[63].effect_channel, 49);
    let bytes = back.write((5, 0, 0), None)?;
    let mut gp5 = Song::default();
    gp5.read_gp5(&bytes)?;
    assert_eq!(slots(&gp5)[0], 63);
    Ok(())
}
