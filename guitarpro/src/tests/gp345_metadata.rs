use super::common::read_file;
use crate::convert::musicxml::song_to_score_partwise;
use crate::convert::optimized::legacy::legacy_song_to_loaded_score;
use crate::error::GpResult;
use crate::io::gpif_export::SongGpifExportOps;
use crate::model::legacy::song::Song;
use crate::model::musicxml::part_list::PartListItem;

#[test]
fn test_gp3_copyright() {
    let mut song: Song = Song::default();
    song.read_gp3(&read_file(String::from("test/copyright.gp3")))
        .unwrap();
}
#[test]
fn test_gp4_copyright() {
    let mut song: Song = Song::default();
    song.read_gp4(&read_file(String::from("test/copyright.gp4")))
        .unwrap();
}
#[test]
fn test_gp5_copyright() {
    let mut song: Song = Song::default();
    song.read_gp5(&read_file(String::from("test/copyright.gp5")))
        .unwrap();
}

#[test]
fn test_gp3_tempo() {
    let mut song: Song = Song::default();
    song.read_gp3(&read_file(String::from("test/tempo.gp3")))
        .unwrap();
}
#[test]
fn test_gp4_tempo() {
    let mut song: Song = Song::default();
    song.read_gp4(&read_file(String::from("test/tempo.gp4")))
        .unwrap();
}
#[test]
fn test_gp5_tempo() {
    let mut song: Song = Song::default();
    song.read_gp5(&read_file(String::from("test/tempo.gp5")))
        .unwrap();
}

#[test]
fn test_gp3_capo_fret() {
    let mut song: Song = Song::default();
    song.read_gp3(&read_file(String::from("test/capo-fret.gp3")))
        .unwrap();
}
#[test]
fn test_gp4_capo_fret() {
    let mut song: Song = Song::default();
    song.read_gp4(&read_file(String::from("test/capo-fret.gp4")))
        .unwrap();
}
#[test]
fn test_gp5_capo_fret() {
    let mut song: Song = Song::default();
    song.read_gp5(&read_file(String::from("test/capo-fret.gp5")))
        .unwrap();
}

#[test]
fn test_gp5_dynamic() {
    let mut song: Song = Song::default();
    song.read_gp5(&read_file(String::from("test/dynamic.gp5")))
        .unwrap();
}

#[test]
fn test_gp5_all_percussion() {
    let mut song: Song = Song::default();
    song.read_gp5(&read_file(String::from("test/all-percussion.gp5")))
        .unwrap();
}

#[test]
fn test_gp5_beams_stems_ledger_lines() {
    let mut song: Song = Song::default();
    song.read_gp5(&read_file(String::from(
        "test/beams-stems-ledger-lines.gp5",
    )))
    .unwrap();
}

#[test]
fn test_gp4_fingering() {
    let mut song: Song = Song::default();
    song.read_gp4(&read_file(String::from("test/fingering.gp4")))
        .unwrap();
}
#[test]
fn test_gp5_fingering() {
    let mut song: Song = Song::default();
    song.read_gp5(&read_file(String::from("test/fingering.gp5")))
        .unwrap();
}

#[test]
fn test_gp4_fret_diagram() {
    let mut song: Song = Song::default();
    song.read_gp4(&read_file(String::from("test/fret-diagram.gp4")))
        .unwrap();
}
#[test]
fn test_gp5_fret_diagram() {
    let mut song: Song = Song::default();
    song.read_gp5(&read_file(String::from("test/fret-diagram.gp5")))
        .unwrap();
}

#[test]
fn guitar_pros_dynamic_levels_are_the_models_markings() {
    use crate::convert::legacy::dynamics::velocity_to_dynamic;
    use crate::model::legacy::effects::{DYNAMIC_LEVELS, level_velocity};
    use crate::model::optimized::beat::Dynamic;

    for level in 0..DYNAMIC_LEVELS.len() {
        let marking = velocity_to_dynamic(level_velocity(level));
        assert!(!matches!(marking, Dynamic::Other(_)), "{marking:?}");
    }
}

/// The optimized model reads a velocity as the marking GPIF writes for it.
#[test]
fn a_velocity_reads_as_the_marking_gpif_writes() {
    use crate::convert::legacy::dynamics::velocity_to_dynamic;
    use crate::model::legacy::effects::nearest_dynamic_name;
    use crate::model::optimized::beat::Dynamic;

    for velocity in [i16::MIN, 0, 15, 23, 24, 87, 95, 96, 103, 104, 127, i16::MAX] {
        assert_eq!(
            velocity_to_dynamic(velocity),
            Dynamic::from_name(&nearest_dynamic_name(velocity).to_ascii_lowercase()),
            "{velocity}"
        );
    }
}

/// GPIF writes the dynamic level nearest a note's velocity, the quieter
/// one between two.
#[test]
fn gpif_writes_the_nearest_dynamic_level() {
    use crate::model::legacy::effects::{level_velocity, nearest_dynamic_name};

    let mf = level_velocity(4);
    let increment = level_velocity(5) - mf;
    assert_eq!(nearest_dynamic_name(mf), "MF");
    assert_eq!(nearest_dynamic_name(mf + 1), "MF");
    assert_eq!(nearest_dynamic_name(mf + increment / 2), "MF");
    assert_eq!(nearest_dynamic_name(mf + increment / 2 + 1), "F");
    assert_eq!(nearest_dynamic_name(i16::MIN), "PPP");
    assert_eq!(nearest_dynamic_name(i16::MAX), "FFF");
}

type Version = (u8, u8, u8);

fn read_legacy(song: &mut Song, data: &[u8], version: Version) -> GpResult<()> {
    match version.0 {
        3 => song.read_gp3(data),
        4 => song.read_gp4(data),
        _ => song.read_gp5(data),
    }
}

/// A song read from `path` with three tracks on the legacy channel slots
/// 3 (port 1), 26 (port 2, channel 10: drums) and 5 (port 1). No track is
/// flagged as drums: that must come from its channel.
fn song_on_channels(path: &str, version: Version) -> GpResult<Song> {
    let mut song = Song::default();
    read_legacy(&mut song, &read_file(String::from(path)), version)?;
    let template = song.tracks.first().cloned().unwrap_or_default();
    song.tracks = [2usize, 25, 4]
        .iter()
        .enumerate()
        .map(|(i, &channel)| {
            let mut track = template.clone();
            track.number = i as i32 + 1;
            track.channel_index = channel;
            track.percussion_track = false;
            track
        })
        .collect();
    song.channels[2].instrument = 40;
    song.channels[2].bank = 3;
    song.channels[4].instrument = 73;
    Ok(song)
}

/// Each track reads back on the MIDI channel it was written to (not the
/// one numbered like the track), so its program, bank and drum flag are
/// its own channel's.
fn assert_tracks_keep_their_channels(path: &str, version: Version) -> GpResult<()> {
    let bytes = song_on_channels(path, version)?.write(version, None)?;

    let mut back = Song::default();
    read_legacy(&mut back, &bytes, version)?;
    let channels: Vec<usize> = back.tracks.iter().map(|t| t.channel_index).collect();
    assert_eq!(channels, vec![2, 25, 4]);
    let drums: Vec<bool> = back.tracks.iter().map(|t| t.percussion_track).collect();
    assert_eq!(drums, vec![false, true, false]);
    let programs: Vec<i32> = back
        .tracks
        .iter()
        .map(|t| back.channels[t.channel_index].instrument)
        .collect();
    assert_eq!(programs[0], 40);
    assert_eq!(programs[2], 73);
    if version.0 == 5 {
        assert_eq!(back.channels[2].bank, 3);
    }
    Ok(())
}

#[test]
fn gp3_tracks_keep_their_channels() -> GpResult<()> {
    assert_tracks_keep_their_channels("test/tempo.gp3", (3, 0, 0))
}

#[test]
fn gp4_tracks_keep_their_channels() -> GpResult<()> {
    assert_tracks_keep_their_channels("test/tempo.gp4", (4, 0, 0))
}

#[test]
fn gp5_tracks_keep_their_channels() -> GpResult<()> {
    assert_tracks_keep_their_channels("test/tempo.gp5", (5, 0, 0))
}

/// A song from a converter carries no MIDI channels; writing its tracks'
/// channels must not index past them, and the slot still round-trips.
#[test]
fn tracks_write_without_midi_channels() -> GpResult<()> {
    for (path, version) in [
        ("test/tempo.gp3", (3, 0, 0)),
        ("test/tempo.gp4", (4, 0, 0)),
        ("test/tempo.gp5", (5, 0, 0)),
    ] {
        let mut song = song_on_channels(path, version)?;
        song.channels.clear();
        song.tracks[2].channel_index = 500;
        let bytes = song.write(version, None)?;

        let mut back = Song::default();
        read_legacy(&mut back, &bytes, version)?;
        let channels: Vec<usize> = back.tracks.iter().map(|t| t.channel_index).collect();
        assert_eq!(channels, vec![2, 25, 63], "{path}");
    }
    Ok(())
}

/// GP5 stores the 12-string, banjo and visible flags in bits 0x02, 0x04
/// and 0x08 of the track's first flag byte.
#[test]
fn gp5_track_flags_round_trip() -> GpResult<()> {
    let version = (5, 0, 0);
    let mut song = song_on_channels("test/tempo.gp5", version)?;
    let flags = [
        (true, false, true),
        (false, true, false),
        (false, false, true),
    ];
    for (track, &(twelve, banjo, visible)) in song.tracks.iter_mut().zip(&flags) {
        track.twelve_stringed_guitar_track = twelve;
        track.banjo_track = banjo;
        track.visible = visible;
    }
    let bytes = song.write(version, None)?;

    let mut back = Song::default();
    read_legacy(&mut back, &bytes, version)?;
    let read: Vec<(bool, bool, bool)> = back
        .tracks
        .iter()
        .map(|t| (t.twelve_stringed_guitar_track, t.banjo_track, t.visible))
        .collect();
    assert_eq!(read, flags);
    Ok(())
}

/// Exporters write the channel on the track's port (0–15, or 1–16 in
/// MusicXML), not the legacy slot numbering all four ports.
#[test]
fn exports_use_the_channel_on_the_port() -> GpResult<()> {
    let version = (5, 0, 0);
    let mut song = Song::default();
    let bytes = song_on_channels("test/tempo.gp5", version)?.write(version, None)?;
    read_legacy(&mut song, &bytes, version)?;

    let gpif = song.write_gpif_xml();
    for channel in ["2", "9", "4"] {
        assert!(
            gpif.contains(&format!("<PrimaryChannel>{channel}</PrimaryChannel>")),
            "missing PrimaryChannel {channel}"
        );
    }
    assert!(!gpif.contains("<PrimaryChannel>25</PrimaryChannel>"));

    let partwise = song_to_score_partwise(&song);
    let midi_channels: Vec<Option<u8>> = partwise
        .part_list
        .items
        .iter()
        .filter_map(|item| match item {
            PartListItem::ScorePart(sp) => sp.midi_instruments.first().map(|m| m.midi_channel),
            _ => None,
        })
        .collect();
    assert_eq!(midi_channels, vec![Some(3), Some(10), Some(5)]);

    let loaded = legacy_song_to_loaded_score(&song);
    let instrument_channels: Vec<u8> = loaded
        .score
        .instruments
        .iter()
        .map(|i| i.midi_channel)
        .collect();
    assert_eq!(instrument_channels, vec![2, 9, 4]);
    Ok(())
}
