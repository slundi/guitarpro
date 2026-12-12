//! A file's notation fingerprints for the duplicate view: the library's
//! notation hashes (`guitarpro::analysis::notation`) and what tells copies
//! of one notation apart (the bytes, the mixer, the credits).

use std::hash::Hasher;

use guitarpro::analysis::notation::{NOTATION_HASH_VERSION, score_notation};
use guitarpro::model::legacy::song::Song;
use twox_hash::XxHash3_64;

use crate::service::score_file::LoadedFile;
use crate::store::index::record::{FileNotation, TrackNotation};

/// The most of the notes text kept: enough to recognise a credit or an ad.
const NOTES_TEXT_MAX_CHARS: usize = 400;

/// The file's notation, and each track's (in the file's order).
pub fn file_notation(loaded: &LoadedFile) -> (FileNotation, Vec<TrackNotation>) {
    let notation = score_notation(&loaded.score.score);
    let tracks: Vec<TrackNotation> = notation
        .tracks
        .iter()
        .map(|track| TrackNotation {
            hash: track.hash,
            written: track.written,
        })
        .collect();
    let file = FileNotation {
        version: NOTATION_HASH_VERSION,
        score_hash: notation.score_hash(),
        timeline_hash: notation.timeline,
        bytes_hash: XxHash3_64::oneshot(&loaded.bytes),
        mixer_hash: mixer_hash(&loaded.song, &tracks),
        tab_writer: tab_writer(&loaded.song, &loaded.ext),
        notes_text: notes_text(&loaded.song),
    };
    (file, tracks)
}

/// Each track's mixer settings, paired with its notation and sorted by it:
/// the same mixer in another track order hashes the same.
fn mixer_hash(song: &Song, tracks: &[TrackNotation]) -> u64 {
    let mut settings: Vec<(u64, [i32; 11])> = song
        .tracks
        .iter()
        .enumerate()
        .map(|(index, track)| {
            let notation = tracks.get(index).map_or(0, |track| track.hash);
            let channel = song.channels.get(track.channel_index);
            let mixer = channel.map_or([0; 9], |channel| {
                [
                    channel.instrument,
                    i32::from(channel.bank),
                    i32::from(channel.volume),
                    i32::from(channel.balance),
                    i32::from(channel.chorus),
                    i32::from(channel.reverb),
                    i32::from(channel.phaser),
                    i32::from(channel.tremolo),
                    i32::from(channel.channel),
                ]
            });
            let mut all = [0; 11];
            all[..9].copy_from_slice(&mixer);
            all[9] = i32::from(track.mute);
            all[10] = i32::from(track.solo);
            (notation, all)
        })
        .collect();
    settings.sort_unstable();
    let mut hasher = XxHash3_64::new();
    for (notation, values) in settings {
        hasher.write(&notation.to_le_bytes());
        for value in values {
            hasher.write(&value.to_le_bytes());
        }
    }
    hasher.finish()
}

/// Who wrote the tab: GP3–5 keep it as the "tab" field (`writer`), GP6–7
/// as the tabber (`transcriber`, their `writer` being the music's author).
fn tab_writer(song: &Song, ext: &str) -> Option<String> {
    let text = match ext {
        "gp3" | "gp4" | "gp5" => &song.writer,
        _ => &song.transcriber,
    };
    Some(text.trim().to_owned()).filter(|text| !text.is_empty())
}

/// The notice, comments and instructions, one per line, cut to
/// [`NOTES_TEXT_MAX_CHARS`].
fn notes_text(song: &Song) -> Option<String> {
    let lines: Vec<&str> = song
        .notice
        .iter()
        .map(String::as_str)
        .chain([song.comments.as_str(), song.instructions.as_str()])
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let text: String = lines
        .join("\n")
        .chars()
        .take(NOTES_TEXT_MAX_CHARS)
        .collect();
    Some(text).filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::score_file::{load_file_from_disk, session_from_bytes};
    use std::path::Path;

    fn fixture(name: &str) -> LoadedFile {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test")
            .join(name);
        load_file_from_disk(&path).unwrap_or_else(|err| panic!("{name}: {err}"))
    }

    fn reloaded(song: &Song, name: &str) -> LoadedFile {
        let bytes = song
            .write((5, 1, 0), None)
            .unwrap_or_else(|err| panic!("{err:?}"));
        session_from_bytes(bytes.into(), name.to_owned()).unwrap_or_else(|err| panic!("{err}"))
    }

    #[test]
    fn a_file_has_a_hash_per_track_and_its_credits() {
        let loaded = fixture("Demo v5.gp5");
        let (file, tracks) = file_notation(&loaded);
        assert_eq!(file.version, NOTATION_HASH_VERSION);
        assert_eq!(tracks.len(), loaded.score.score.tracks.len());
        assert!(tracks.iter().all(|track| track.written));
        assert_ne!(file.score_hash, 0);
        assert_eq!(file, file_notation(&fixture("Demo v5.gp5")).0);
    }

    #[test]
    fn the_mixer_and_the_credits_change_but_not_the_notation() {
        let loaded = fixture("Demo v5.gp5");
        let (original, tracks) = file_notation(&loaded);
        let mut song = loaded.song.clone();
        for channel in &mut song.channels {
            channel.volume = channel.volume.saturating_sub(10);
        }
        song.notice = vec!["Tabbed for www.example.com".to_owned()];
        song.writer = "  T-Bozz ".to_owned();
        let (edited, edited_tracks) = file_notation(&reloaded(&song, "edited.gp5"));
        assert_eq!(edited.score_hash, original.score_hash);
        assert_eq!(edited_tracks, tracks);
        assert_ne!(edited.mixer_hash, original.mixer_hash);
        assert_ne!(edited.bytes_hash, original.bytes_hash);
        assert_eq!(edited.tab_writer.as_deref(), Some("T-Bozz"));
        assert!(
            edited
                .notes_text
                .as_deref()
                .is_some_and(|text| text.starts_with("Tabbed for www.example.com")),
            "{:?}",
            edited.notes_text
        );
    }

    #[test]
    fn the_mixer_hash_ignores_the_track_order() {
        let loaded = fixture("Demo v5.gp5");
        let (original, _) = file_notation(&loaded);
        let mut song = loaded.song.clone();
        song.tracks.swap(0, 1);
        let (swapped, _) = file_notation(&reloaded(&song, "swapped.gp5"));
        assert_eq!(swapped.mixer_hash, original.mixer_hash);
    }

    #[test]
    fn notes_text_is_cut() {
        let song = Song {
            notice: vec!["x".repeat(1000)],
            ..Song::default()
        };
        assert_eq!(
            notes_text(&song).map(|text| text.chars().count()),
            Some(NOTES_TEXT_MAX_CHARS)
        );
        assert_eq!(notes_text(&Song::default()), None);
    }
}
