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
/// the same port, then on the next; drum tracks share channel 10, which a
/// pitched track never gets.
#[test]
fn slots_fall_back_to_a_free_slot_on_the_port() {
    let mut slots = ChannelSlots::default();
    let pitched: Vec<usize> = (0..16).map(|_| slots.claim(0, 0, false)).collect();
    let mut expected: Vec<usize> = (0..16).filter(|&s| s != 9).collect();
    expected.push(16);
    assert_eq!(pitched, expected);
    let drums: Vec<usize> = (0..2).map(|_| slots.claim(0, 9, true)).collect();
    assert_eq!(drums, vec![9, 9]);
    assert_eq!(slots.claim(1, 9, false), 17);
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

/// A GP7 track without a sound gets the program of a new Guitar Pro
/// track, as Guitar Pro would play it; GPIF always has one.
#[test]
fn gp7_track_without_sound_gets_guitar_pros_default_program() -> TestResult {
    let song = read_gp7("test/volta.gp");
    let xml = song.write_gpif_xml().replace("<Program>25</Program>", "");
    let gpif: Gpif = quick_xml::de::from_str(&xml)?;
    let mut back = Song::default();
    back.read_gpif(&gpif);
    assert_eq!(back.tracks[0].midi_program_gpif, None);
    assert!(back.write_gpif_xml().contains("<Program>25</Program>"));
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

/// A MusicXML part's program reaches GPIF; a drum part without one plays
/// the standard kit.
#[test]
fn musicxml_programs_reach_gpif() -> TestResult {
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
    assert!(gpif.contains("<Program>29</Program>"), "{gpif}");
    assert!(gpif.contains("<Program>0</Program>"), "{gpif}");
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

/// A GPIF track without MIDI settings doesn't take the effect channel
/// another track names.
#[test]
fn gpif_track_without_midi_avoids_named_effect_channels() -> TestResult {
    let mut song = song_on_three_ports()?;
    song.tracks[0].channel_index = 0;
    song.channels[0].effect_channel = 1;
    let xml = song.write_gpif_xml();
    // Drop the MIDI settings of the third track.
    let third = xml
        .match_indices("<GeneralMidi>")
        .nth(2)
        .ok_or("no third track")?
        .0;
    let end =
        third + xml[third..].find("</GeneralMidi>").ok_or("unclosed")? + "</GeneralMidi>".len();
    let xml = format!("{}{}", &xml[..third], &xml[end..]);
    let gpif: Gpif = quick_xml::de::from_str(&xml)?;
    let mut back = Song::default();
    back.read_gpif(&gpif);
    assert_eq!(slots(&back), vec![0, 25, 2]);
    assert_eq!(back.channels[0].effect_channel, 1);
    assert_ne!(back.channels[2].effect_channel, 1);
    Ok(())
}

/// A program the user changed on the instrument wins over the one an
/// earlier conversion stored.
#[test]
fn changed_instrument_program_reaches_gpif() -> TestResult {
    let song = loaded_score_to_legacy_song(&legacy_song_to_loaded_score(&song_on_three_ports()?));
    let mut loaded = legacy_song_to_loaded_score(&song);
    loaded.score.instruments[0].midi_program = 30;
    let xml = loaded_score_to_legacy_song(&loaded).write_gpif_xml();
    assert!(xml.contains("<Program>30</Program>"), "{xml}");
    assert!(!xml.contains("<Program>40</Program>"), "{xml}");
    Ok(())
}

/// A save from before format 3 kept the GP channel slot (0–63) in
/// `midi_channel`; loading it splits that into port and channel.
#[test]
fn older_saves_split_the_channel_slot_into_port_and_channel() -> TestResult {
    let loaded = legacy_song_to_loaded_score(&song_on_three_ports()?);
    let mut json = serde_json::to_value(&loaded.score)?;
    json["format_version"] = 2.into();
    let instruments = json["instruments"].as_array_mut().ok_or("no instruments")?;
    for instrument in instruments.iter_mut() {
        let object = instrument.as_object_mut().ok_or("not an object")?;
        let port = object
            .remove("midi_port")
            .and_then(|p| p.as_u64())
            .unwrap_or(0);
        let channel = object["midi_channel"].as_u64().ok_or("no channel")?;
        object.insert("midi_channel".into(), (port * 16 + channel).into());
    }
    let score: crate::model::optimized::global::Score = serde_json::from_value(json)?;
    let ports: Vec<(u8, u8)> = score
        .instruments
        .iter()
        .map(|i| (i.midi_port, i.midi_channel))
        .collect();
    assert_eq!(ports, vec![(0, 2), (1, 9), (0, 4)]);
    assert_eq!(
        score.format_version,
        crate::model::optimized::global::SCORE_FORMAT_VERSION
    );
    Ok(())
}

/// Drum parts sharing channel 10 keep the first part's settings, and the
/// shared channel gets one effect channel, not one per part.
#[test]
fn shared_drum_channel_keeps_the_first_parts_settings() -> TestResult {
    let kit = r#"<score-part id="P1"><part-name>Kit</part-name>
        <midi-instrument id="P1-I1"><midi-channel>10</midi-channel><volume>80</volume><midi-unpitched>36</midi-unpitched></midi-instrument>
        </score-part>"#;
    let perc = r#"<score-part id="P2"><part-name>Perc</part-name>
        <midi-instrument id="P2-I1"><midi-channel>10</midi-channel><volume>40</volume><midi-unpitched>60</midi-unpitched></midi-instrument>
        </score-part>"#;
    let xml = format!(
        r#"<score-partwise version="4.0"><part-list>{kit}{perc}{}</part-list>{}{}{}</score-partwise>"#,
        musicxml_part("P3", Some(1), 30, false),
        musicxml_measure("P1"),
        musicxml_measure("P2"),
        musicxml_measure("P3"),
    );
    let src: ScorePartwise = quick_xml::de::from_str(&xml)?;
    let song = musicxml_to_legacy_song(&src);
    assert_eq!(slots(&song), vec![9, 9, 0]);
    assert_eq!(song.channels[9].volume, (0.8f64 * 127.0).round() as i8);
    // A drum part without a program plays the standard kit.
    assert_eq!(song.channels[9].instrument, 0);
    assert_eq!(song.channels[0].effect_channel, 1);
    Ok(())
}

/// A pitched instrument on channel 10 doesn't share the drum channel: GP4
/// would read it back as a drum track.
#[test]
fn pitched_instrument_on_channel_ten_gets_a_pitched_slot() -> TestResult {
    let mut loaded = legacy_song_to_loaded_score(&song_on_three_ports()?);
    loaded.score.instruments[0].midi_channel = 9;
    loaded.score.instruments[0].midi_port = 1;
    if let Some(id) = loaded.score.metadata.identification.as_mut() {
        id.miscellaneous.clear();
    }
    let back = loaded_score_to_legacy_song(&loaded);
    assert_eq!(slots(&back), vec![16, 25, 4]);
    assert!(!back.tracks[0].percussion_track);
    Ok(())
}

/// A GP5 track's stored port survives the optimized model, so the file
/// writes back unchanged; GPIF export still takes the port from the slot.
#[test]
fn stored_gp5_port_survives_the_optimized_model() -> TestResult {
    let mut song = song_on_three_ports()?;
    song.tracks[0].port = 2;
    let back = loaded_score_to_legacy_song(&legacy_song_to_loaded_score(&song));
    assert_eq!(slots(&back), vec![2, 25, 4]);
    assert_eq!(ports(&back), vec![2, 2, 1]);
    assert!(
        back.write_gpif_xml()
            .contains("<Port>0</Port><PrimaryChannel>2</PrimaryChannel>")
    );
    Ok(())
}

/// Tracks sharing a channel keep their own GPIF programs through the
/// optimized model.
#[test]
fn shared_channel_tracks_keep_their_own_programs() -> TestResult {
    let mut song = song_on_three_ports()?;
    for index in [0, 2] {
        song.tracks[index].channel_index = 9;
        song.tracks[index].percussion_track = true;
    }
    song.tracks[0].midi_program_gpif = Some(0);
    song.tracks[2].midi_program_gpif = Some(48);
    let gpif: Gpif = quick_xml::de::from_str(&song.write_gpif_xml())?;
    let mut read = Song::default();
    read.read_gpif(&gpif);
    let back = loaded_score_to_legacy_song(&legacy_song_to_loaded_score(&read));
    let programs: Vec<Option<i32>> = back.tracks.iter().map(|t| t.midi_program_gpif).collect();
    assert_eq!(programs[0], Some(0));
    assert_eq!(programs[2], Some(48));
    Ok(())
}

/// A MusicXML part naming a port but no channel gets a channel on that
/// port.
#[test]
fn musicxml_part_with_port_but_no_channel_keeps_its_port() -> TestResult {
    let part = r#"<score-part id="P1"><part-name>P1</part-name>
        <midi-device id="P1-I1" port="3"></midi-device>
        <midi-instrument id="P1-I1"><midi-program>30</midi-program></midi-instrument>
        </score-part>"#;
    let xml = format!(
        r#"<score-partwise version="4.0"><part-list>{part}</part-list>{}</score-partwise>"#,
        musicxml_measure("P1")
    );
    let src: ScorePartwise = quick_xml::de::from_str(&xml)?;
    let song = musicxml_to_legacy_song(&src);
    assert_eq!(slots(&song), vec![32]);
    assert_eq!(ports(&song), vec![3]);
    Ok(())
}

/// `midi_port` is always saved, also when it is 0, so a positional save
/// keeps every later field in place.
#[test]
fn midi_port_is_always_saved() -> TestResult {
    let loaded = legacy_song_to_loaded_score(&song_on_three_ports()?);
    let json = serde_json::to_value(&loaded.score)?;
    assert_eq!(json["instruments"][0]["midi_port"], 0);
    Ok(())
}

/// A track whose stored channel index is out of range gets a channel no
/// earlier track uses instead of the first track's.
#[test]
fn bad_channel_index_takes_a_free_channel() -> TestResult {
    let song = song_on_three_ports()?;
    let mut reader = Song {
        channels: song.channels.clone(),
        tracks: song.tracks[..1].to_vec(),
        ..Default::default()
    };
    reader.tracks[0].channel_index = 0;
    let mut data = Vec::new();
    data.extend_from_slice(&0i32.to_le_bytes());
    data.extend_from_slice(&0i32.to_le_bytes());
    let mut seek = 0;
    assert_eq!(reader.read_track_channel(&data, &mut seek, false, 1)?, 1);
    Ok(())
}

/// A pitched MusicXML part on channel 10 (tools numbering channels in
/// order put one there) stays pitched in every import, and the GP import
/// moves it off the drum channel.
#[test]
fn musicxml_pitched_part_on_channel_ten_stays_pitched() -> TestResult {
    let xml = format!(
        r#"<score-partwise version="4.0"><part-list>{}</part-list>{}</score-partwise>"#,
        musicxml_part("P1", Some(10), 1, false),
        musicxml_measure("P1")
    );
    let src: ScorePartwise = quick_xml::de::from_str(&xml)?;
    let song = musicxml_to_legacy_song(&src);
    assert!(!song.tracks[0].percussion_track);
    assert_eq!(slots(&song), vec![0]);
    let loaded = crate::convert::optimized::score_partwise_to_loaded_score(&src);
    assert!(!matches!(
        loaded.score.instruments[0].kind,
        crate::model::optimized::global::InstrumentKind::Percussion
    ));
    Ok(())
}

/// GPIF tracks asking for the same channel and effect channel: the moved
/// track doesn't keep the effect channel it named (now its own channel or
/// the first track's effects), and a named drum channel is no effect.
#[test]
fn gpif_named_effects_avoid_moved_tracks_and_drums() -> TestResult {
    let mut song = song_on_three_ports()?;
    song.tracks[0].channel_index = 0;
    song.channels[0].effect_channel = 1;
    song.tracks[1].channel_index = 0;
    song.tracks[1].percussion_track = false;
    song.tracks[2].channel_index = 8;
    song.channels[8].effect_channel = 9;
    let gpif: Gpif = quick_xml::de::from_str(&song.write_gpif_xml())?;
    let mut back = Song::default();
    back.read_gpif(&gpif);
    assert_eq!(slots(&back), vec![0, 2, 8]);
    let effects: Vec<u8> = slots(&back)
        .iter()
        .map(|&slot| back.channels[slot].effect_channel)
        .collect();
    assert_eq!(effects, vec![1, 3, 10]);
    Ok(())
}

/// GPIF drum tracks sharing channel 10 keep the first track's program.
#[test]
fn gpif_shared_drum_channel_keeps_the_first_program() -> TestResult {
    let mut song = song_on_three_ports()?;
    for index in [0, 2] {
        song.tracks[index].channel_index = 9;
        song.tracks[index].percussion_track = true;
    }
    song.tracks[0].midi_program_gpif = Some(0);
    song.tracks[2].midi_program_gpif = Some(48);
    let gpif: Gpif = quick_xml::de::from_str(&song.write_gpif_xml())?;
    let mut back = Song::default();
    back.read_gpif(&gpif);
    assert_eq!(back.channels[9].instrument, 0);
    Ok(())
}

/// A drum track whose stored channel is out of range goes on channel 10
/// of its port; a pitched one avoids earlier tracks' effect channels.
#[test]
fn bad_channel_index_respects_drums_and_effects() -> TestResult {
    let song = song_on_three_ports()?;
    let mut reader = Song {
        channels: song.channels.clone(),
        tracks: song.tracks[..1].to_vec(),
        ..Default::default()
    };
    reader.tracks[0].channel_index = 0;
    reader.channels[0].effect_channel = 1;
    let mut data = Vec::new();
    for _ in 0..4 {
        data.extend_from_slice(&0i32.to_le_bytes());
    }
    let mut seek = 0;
    assert_eq!(reader.read_track_channel(&data, &mut seek, true, 2)?, 25);
    assert_eq!(reader.read_track_channel(&data, &mut seek, false, 1)?, 2);
    Ok(())
}

/// A moved MusicXML part doesn't take the channel a later part names.
#[test]
fn musicxml_moved_part_leaves_later_channels_alone() -> TestResult {
    let parts = [
        ("P1", Some(1), 30, false),
        ("P2", Some(1), 34, false),
        ("P3", Some(2), 41, false),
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
    assert_eq!(slots(&song), vec![0, 2, 1]);
    Ok(())
}

/// The same in the optimized → legacy fallback.
#[test]
fn optimized_moved_instrument_leaves_later_channels_alone() -> TestResult {
    let mut loaded = legacy_song_to_loaded_score(&song_on_three_ports()?);
    for (instrument, channel) in loaded.score.instruments.iter_mut().zip([0, 0, 1]) {
        instrument.kind = crate::model::optimized::global::InstrumentKind::Pitched;
        instrument.midi_port = 0;
        instrument.midi_channel = channel;
    }
    if let Some(id) = loaded.score.metadata.identification.as_mut() {
        id.miscellaneous.clear();
    }
    let back = loaded_score_to_legacy_song(&loaded);
    assert_eq!(slots(&back), vec![0, 2, 1]);
    Ok(())
}

/// MusicXML export writes each track's own program, also for tracks
/// sharing a channel.
#[test]
fn musicxml_export_writes_each_tracks_program() -> TestResult {
    let mut song = song_on_three_ports()?;
    song.tracks[2].channel_index = 2;
    song.tracks[0].midi_program_gpif = Some(40);
    song.tracks[2].midi_program_gpif = Some(73);
    let partwise = song_to_score_partwise(&song);
    let programs: Vec<Option<u8>> = partwise
        .part_list
        .items
        .iter()
        .filter_map(|item| match item {
            PartListItem::ScorePart(sp) => {
                Some(sp.midi_instruments.first().and_then(|m| m.midi_program))
            }
            _ => None,
        })
        .collect();
    assert_eq!(programs[0], Some(41));
    assert_eq!(programs[2], Some(74));
    Ok(())
}

/// A drum track off channel 10 is exported to GPIF on channel 10 of its
/// port, so it reads back as a drum track.
#[test]
fn gpif_drum_track_off_channel_ten_stays_drums() -> TestResult {
    let mut song = song_on_three_ports()?;
    song.tracks[0].percussion_track = true;
    let gpif: Gpif = quick_xml::de::from_str(&song.write_gpif_xml())?;
    let mut back = Song::default();
    back.read_gpif(&gpif);
    assert!(back.tracks[0].percussion_track);
    assert_eq!(back.tracks[0].channel_index % 16, 9);
    Ok(())
}

/// A port or channel changed on the instrument of a GP-sourced score
/// wins over the stored one.
#[test]
fn changed_instrument_channel_wins_over_stored_one() -> TestResult {
    let mut loaded = legacy_song_to_loaded_score(&song_on_three_ports()?);
    loaded.score.instruments[0].midi_port = 2;
    loaded.score.instruments[0].midi_channel = 5;
    let back = loaded_score_to_legacy_song(&loaded);
    assert_eq!(slots(&back), vec![37, 25, 4]);
    assert_eq!(ports(&back), vec![3, 2, 1]);
    Ok(())
}

/// A GP7 drum kit is a drum track by its instrument set, also when its
/// MIDI connection names no channel.
#[test]
fn gp7_drum_kit_without_channel_is_drums() -> TestResult {
    let mut gpif = crate::io::gpx::read_gp(&read_file(String::from("test/all-percussion.gp")))?;
    for track in &mut gpif.tracks.tracks {
        if let Some(connection) = track.midi_connection.as_mut() {
            connection.primary_channel = None;
        }
    }
    let mut song = Song::default();
    song.read_gpif(&gpif);
    assert!(song.tracks.iter().all(|t| t.percussion_track));
    assert!(song.tracks.iter().all(|t| t.channel_index % 16 == 9));
    Ok(())
}

/// A channel program set in code (no GP file read, no per-track program)
/// is exported.
#[test]
fn gpif_exports_a_channel_program_set_in_code() -> TestResult {
    let mut song = song_on_three_ports()?;
    song.version.data.clear();
    song.version.number = (7, 0, 0);
    for track in &mut song.tracks {
        track.midi_program_gpif = None;
    }
    let xml = song.write_gpif_xml();
    assert!(xml.contains("<Program>40</Program>"), "{xml}");
    assert!(xml.contains("<Program>73</Program>"), "{xml}");
    Ok(())
}

/// An instrument moved to another channel after a GP import takes its
/// own program, volume and pan there, on a channel no other track uses.
#[test]
fn edited_instrument_channel_carries_its_settings() -> TestResult {
    let mut loaded = legacy_song_to_loaded_score(&song_on_three_ports()?);
    // Onto track 3's channel (slot 4): it moves to a free one instead.
    loaded.score.instruments[0].midi_channel = 4;
    loaded.score.instruments[0].volume = Some(0.5);
    let back = loaded_score_to_legacy_song(&loaded);
    let moved = back.tracks[0].channel_index;
    assert!(![25, 4].contains(&moved), "{moved}");
    assert_eq!(moved / 16, 0);
    assert_eq!(back.channels[moved].instrument, 40);
    assert_eq!(back.channels[moved].volume, 64);
    assert_eq!(back.channels[4].instrument, 73);
    Ok(())
}

/// A track with an out-of-range channel index gets its fallback slot
/// cleaned up like any other (no negative program), and plays its effects
/// on its own channel rather than the file's (likely bad as well) or one a
/// later track may use.
#[test]
fn bad_channel_index_slot_is_cleaned_up() -> TestResult {
    let song = song_on_three_ports()?;
    let mut reader = Song {
        channels: song.channels.clone(),
        ..Default::default()
    };
    reader.channels[0].instrument = -1;
    let mut data = Vec::new();
    data.extend_from_slice(&99i32.to_le_bytes());
    data.extend_from_slice(&6i32.to_le_bytes());
    let mut seek = 0;
    let slot = reader.read_track_channel(&data, &mut seek, false, 1)?;
    assert_eq!(slot, 0);
    assert_eq!(reader.channels[0].instrument, 0);
    assert_eq!(reader.channels[0].effect_channel, 0);
    Ok(())
}

/// A .gp file carries each track's GP7 `<Sounds>` program and
/// `<MidiConnection>`, which Guitar Pro 7+ reads; the GPX doesn't.
#[test]
fn gp7_export_writes_sounds_and_midi_connection() -> TestResult {
    let song = song_on_three_ports()?;
    let gp7 = song.write_gpif_xml_gp7();
    assert!(
        gp7.contains("<MIDI><LSB>0</LSB><MSB>0</MSB><Program>40</Program></MIDI>"),
        "{gp7}"
    );
    assert!(gp7.contains(
        "<MidiConnection><Port>1</Port><PrimaryChannel>9</PrimaryChannel><SecondaryChannel>9</SecondaryChannel>"
    ));
    assert!(!song.write_gpif_xml().contains("<MidiConnection>"));
    // Read back from GP7's elements alone.
    let mut only_gp7 = gp7.clone();
    while let (Some(start), Some(end)) = (
        only_gp7.find("<GeneralMidi>"),
        only_gp7.find("</GeneralMidi>"),
    ) {
        only_gp7.replace_range(start..end + "</GeneralMidi>".len(), "");
    }
    let gpif: Gpif = quick_xml::de::from_str(&only_gp7)?;
    let mut back = Song::default();
    back.read_gpif(&gpif);
    assert_eq!(slots(&back), vec![2, 25, 4]);
    assert_eq!(programs(&back), vec![40, 0, 73]);
    Ok(())
}

/// A drum instrument exported from the score model to MusicXML is still a
/// drum instrument when read back.
#[test]
fn musicxml_from_score_model_keeps_drums() -> TestResult {
    let loaded = legacy_song_to_loaded_score(&song_on_three_ports()?);
    let partwise =
        crate::convert::musicxml::from_optimized::loaded_score_to_score_partwise(&loaded);
    let back = crate::convert::optimized::score_partwise_to_loaded_score(&partwise);
    assert!(matches!(
        back.score.instruments[1].kind,
        crate::model::optimized::global::InstrumentKind::Percussion
    ));
    assert!(musicxml_to_legacy_song(&partwise).tracks[1].percussion_track);
    Ok(())
}

/// A drum instrument moved onto a port where another drum track sits
/// shares its channel 10 without changing that track's settings.
#[test]
fn moved_drum_instrument_keeps_the_shared_channels_settings() -> TestResult {
    let mut song = song_on_three_ports()?;
    song.tracks[0].channel_index = 9;
    song.tracks[0].percussion_track = true;
    song.channels[9].volume = 100;
    let mut loaded = legacy_song_to_loaded_score(&song);
    loaded.score.instruments[1].midi_port = 0;
    loaded.score.instruments[1].volume = Some(0.3);
    let back = loaded_score_to_legacy_song(&loaded);
    assert_eq!(slots(&back), vec![9, 9, 4]);
    assert_eq!(back.channels[9].volume, 100);
    Ok(())
}

/// A channel the user picks that is only another track's effect channel
/// is kept; that track's effects move.
#[test]
fn picked_channel_wins_over_another_tracks_effects() -> TestResult {
    let mut song = song_on_three_ports()?;
    song.channels[2].effect_channel = 3;
    let mut loaded = legacy_song_to_loaded_score(&song);
    loaded.score.instruments[2].midi_channel = 3;
    let back = loaded_score_to_legacy_song(&loaded);
    assert_eq!(slots(&back), vec![2, 25, 3]);
    let effect = usize::from(back.channels[2].effect_channel);
    assert!(![2, 3, 9, 25].contains(&effect), "{effect}");
    Ok(())
}

/// A .gp drum track's sound is a drum kit, not program 0's piano.
#[test]
fn gp7_drum_track_sound_is_a_drum_kit() -> TestResult {
    let xml = song_on_three_ports()?.write_gpif_xml_gp7();
    assert!(xml.contains("<Name><![CDATA[Drumkit]]></Name>"), "{xml}");
    assert!(!xml.contains("Piano"), "{xml}");
    Ok(())
}

/// A drum channel keeps its program through GPIF export, also 25 (the
/// TR-808 kit).
#[test]
fn gpif_keeps_a_drum_kit_program_of_25() -> TestResult {
    let mut song = song_on_three_ports()?;
    song.channels[25].instrument = 25;
    let xml = song.write_gpif_xml();
    assert!(
        xml.contains("<Program>25</Program><Port>1</Port><PrimaryChannel>9</PrimaryChannel>"),
        "{xml}"
    );
    Ok(())
}

/// A MusicXML part on channel 10 without a program is a drum part (as
/// TuxGuitar marks drums); with a program, it stays pitched.
#[test]
fn musicxml_channel_ten_without_program_is_drums() -> TestResult {
    let drums = r#"<score-part id="P1"><part-name>P1</part-name>
        <midi-instrument id="P1-I1"><midi-channel>10</midi-channel></midi-instrument>
        </score-part>"#;
    let xml = format!(
        r#"<score-partwise version="4.0"><part-list>{drums}{}</part-list>{}{}</score-partwise>"#,
        musicxml_part("P2", Some(10), 1, false),
        musicxml_measure("P1"),
        musicxml_measure("P2"),
    );
    let src: ScorePartwise = quick_xml::de::from_str(&xml)?;
    let song = musicxml_to_legacy_song(&src);
    assert!(song.tracks[0].percussion_track);
    assert!(!song.tracks[1].percussion_track);
    assert_eq!(slots(&song), vec![9, 0]);
    let loaded = crate::convert::optimized::score_partwise_to_loaded_score(&src);
    assert!(matches!(
        loaded.score.instruments[0].kind,
        crate::model::optimized::global::InstrumentKind::Percussion
    ));
    Ok(())
}

/// A GP7 track starts with the sound its bar-0 `Sound` automation names,
/// not necessarily its first.
#[test]
fn gp7_program_comes_from_the_starting_sound() -> TestResult {
    let mut gpif = crate::io::gpx::read_gp(&read_file(String::from("test/bend.gp")))?;
    let track = gpif.tracks.tracks.first_mut().ok_or("no track")?;
    let sounds = &mut track.sounds.as_mut().ok_or("no sounds")?.sounds;
    let first = sounds.first().ok_or("no sound")?;
    let second = crate::io::gpif::Sound {
        name: Some(String::from("Distortion")),
        path: Some(String::from("Stringed/Electric Guitars/Distortion")),
        midi: Some(crate::io::gpif::SoundMidi { program: Some(30) }),
    };
    assert_ne!(first.name, second.name);
    sounds.push(second);
    track.automations = Some(crate::io::gpif::AutomationsWrapper {
        automations: vec![crate::io::gpif::Automation {
            automation_type: String::from("Sound"),
            value: Some(crate::io::gpif::AutomationValue {
                items: vec![String::from(
                    "Stringed/Electric Guitars/Distortion;Distortion;User",
                )],
                ..Default::default()
            }),
            bar: 0,
            position: 0.0,
        }],
    });
    let mut song = Song::default();
    song.read_gpif(&gpif);
    assert_eq!(song.tracks[0].midi_program_gpif, Some(30));
    Ok(())
}

/// A program, volume or pan edited on an instrument that keeps its
/// channel reaches GP5 as it reaches GPX; unchanged ones stay as stored.
#[test]
fn edited_settings_on_the_same_channel_reach_gp5() -> TestResult {
    let song = song_on_three_ports()?;
    let mut loaded = legacy_song_to_loaded_score(&song);
    let unchanged = loaded_score_to_legacy_song(&loaded);
    for slot in [2, 25, 4] {
        assert_eq!(unchanged.channels[slot].volume, song.channels[slot].volume);
        assert_eq!(
            unchanged.channels[slot].balance,
            song.channels[slot].balance
        );
        assert_eq!(
            unchanged.channels[slot].instrument,
            song.channels[slot].instrument
        );
    }
    loaded.score.instruments[0].midi_program = 30;
    loaded.score.instruments[0].volume = Some(0.25);
    let back = loaded_score_to_legacy_song(&loaded);
    assert_eq!(slots(&back), vec![2, 25, 4]);
    assert_eq!(back.channels[2].instrument, 30);
    assert_eq!(back.channels[2].volume, 32);
    Ok(())
}

/// Drum parts are exported to MusicXML as a drum set sound, not as one
/// unpitched note for every hit.
#[test]
fn musicxml_marks_drum_parts_by_sound() -> TestResult {
    let song = song_on_three_ports()?;
    let loaded = legacy_song_to_loaded_score(&song);
    for partwise in [
        song_to_score_partwise(&song),
        crate::convert::musicxml::from_optimized::loaded_score_to_score_partwise(&loaded),
    ] {
        let drums = partwise
            .part_list
            .items
            .iter()
            .filter_map(|item| match item {
                PartListItem::ScorePart(sp) => Some(sp),
                _ => None,
            })
            .nth(1)
            .ok_or("no drum part")?;
        assert_eq!(
            drums.score_instruments[0].instrument_sound.as_deref(),
            Some("drum.group.set")
        );
        assert!(drums.midi_instruments[0].midi_unpitched.is_none());
        assert!(drums.is_percussion());
    }
    Ok(())
}

/// A drum channel's stored effect channel is written back unchanged.
#[test]
fn drum_channel_effect_channel_round_trips() -> TestResult {
    let mut song = song_on_three_ports()?;
    song.channels[25].effect_channel = 26;
    let bytes = song.write((5, 0, 0), None)?;
    let mut back = Song::default();
    back.read_gp5(&bytes)?;
    assert_eq!(back.channels[25].effect_channel, 26);
    Ok(())
}

/// A .gp drum track carries GP7's drum kit instrument set, and each drum
/// note names the kit articulation playing its MIDI note; the file reads
/// back with its drums and notes. GPX output has no kit.
#[test]
fn gp7_drum_track_writes_the_drum_kit() -> TestResult {
    let mut song = song_on_three_ports()?;
    for measure in &mut song.tracks[1].measures {
        for voice in &mut measure.voices {
            for beat in &mut voice.beats {
                for note in &mut beat.notes {
                    note.value = 38;
                }
            }
        }
    }
    let xml = song.write_gpif_xml_gp7();
    assert_eq!(xml.matches("<Type>drumKit</Type>").count(), 1);
    assert!(xml.contains(
        "<InstrumentArticulation>0</InstrumentArticulation><Properties><Property name=\"Midi\"><Number>38</Number></Property>"
    ));
    assert!(!song.write_gpif_xml().contains("drumKit"));

    let bytes = crate::io::gpx::write_gp_bytes(&song)?;
    let gpif = crate::io::gpx::read_gp(&bytes)?;
    let mut back = Song::default();
    back.read_gpif(&gpif);
    assert!(back.tracks[1].percussion_track);
    assert!(!back.tracks[0].percussion_track);
    let values: Vec<i16> = back.tracks[1].measures[0].voices[0].beats[0]
        .notes
        .iter()
        .map(|n| n.value)
        .collect();
    assert!(values.iter().all(|&v| v == 38), "{values:?}");
    Ok(())
}
