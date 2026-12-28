//! Tiny tagged audio files for tests, made here: the tests never read a
//! real music folder.

use std::path::Path;

use lofty::config::WriteOptions;
use lofty::tag::{ItemKey, Tag, TagExt, TagType};

use super::mp3::tests::frame;

pub struct Tags {
    pub title: &'static str,
    pub artist: &'static str,
    pub album: &'static str,
    pub recording: Option<&'static str>,
    pub artist_id: Option<&'static str>,
}

fn write_tags(path: &Path, kind: TagType, tags: &Tags) -> Result<(), Box<dyn std::error::Error>> {
    let mut tag = Tag::new(kind);
    tag.insert_text(ItemKey::TrackTitle, tags.title.to_owned());
    tag.insert_text(ItemKey::TrackArtist, tags.artist.to_owned());
    tag.insert_text(ItemKey::AlbumTitle, tags.album.to_owned());
    if let Some(id) = tags.recording {
        tag.insert_text(ItemKey::MusicBrainzRecordingId, id.to_owned());
    }
    if let Some(id) = tags.artist_id {
        tag.insert_text(ItemKey::MusicBrainzArtistId, id.to_owned());
    }
    tag.save_to_path(path, WriteOptions::default())?;
    Ok(())
}

/// Ten silent frames of each bitrate index, tagged (ID3v2) with `tags`.
pub fn mp3_file(
    path: &Path,
    bitrates: &[u8],
    tags: Option<&Tags>,
) -> Result<(), Box<dyn std::error::Error>> {
    let bytes: Vec<u8> = bitrates
        .iter()
        .flat_map(|index| std::iter::repeat_n(*index, 10))
        .flat_map(frame)
        .collect();
    std::fs::write(path, bytes)?;
    if let Some(tags) = tags {
        write_tags(path, TagType::Id3v2, tags)?;
    }
    Ok(())
}

/// A tenth of a second of silence, 8 kHz mono.
pub fn wav(path: &Path, tags: Option<&Tags>) -> Result<(), Box<dyn std::error::Error>> {
    let data = vec![0u8; 1600];
    let mut bytes = b"RIFF".to_vec();
    bytes.extend(u32::try_from(36 + data.len())?.to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    for half in [1u16, 1] {
        bytes.extend(half.to_le_bytes());
    }
    bytes.extend(8000u32.to_le_bytes());
    bytes.extend(16000u32.to_le_bytes());
    for half in [2u16, 16] {
        bytes.extend(half.to_le_bytes());
    }
    bytes.extend(b"data");
    bytes.extend(u32::try_from(data.len())?.to_le_bytes());
    bytes.extend(data);
    std::fs::write(path, bytes)?;
    if let Some(tags) = tags {
        write_tags(path, TagType::Id3v2, tags)?;
    }
    Ok(())
}

/// A FLAC of its stream information alone: one second at 44.1 kHz.
pub fn flac(path: &Path, tags: Option<&Tags>) -> Result<(), Box<dyn std::error::Error>> {
    let mut bytes = b"fLaC".to_vec();
    // The last metadata block, STREAMINFO, 34 bytes.
    bytes.extend([0x80, 0, 0, 34]);
    bytes.extend(4096u16.to_be_bytes());
    bytes.extend(4096u16.to_be_bytes());
    bytes.extend([0; 6]);
    // 20 bits of rate, 3 of channels (0: mono), 5 of depth, 36 of samples.
    let packed: u64 = (44_100u64 << 44) | (15 << 36) | 44_100;
    bytes.extend(packed.to_be_bytes());
    bytes.extend([0; 16]);
    std::fs::write(path, bytes)?;
    if let Some(tags) = tags {
        write_tags(path, TagType::VorbisComments, tags)?;
    }
    Ok(())
}
