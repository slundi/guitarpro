//! Reading the audio folders into the index. Files are only ever read.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use lofty::config::ParseOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::ItemKey;
use rayon::prelude::*;
use rusqlite::Connection;
use serde::Serialize;

use super::mp3;
use crate::store::index::IndexError;
use crate::store::index::audio::{self, AudioRecord};
use crate::store::index::search::{artist_group_key, song_group_key};

const EXTENSIONS: [&str; 6] = ["mp3", "flac", "ogg", "opus", "m4a", "wav"];

/// Files read between two writes to the database.
const BATCH_SIZE: usize = 32;

/// A longer mp3 isn't read whole to count its frames.
const MAX_MP3_BYTES: i64 = 512 * 1024 * 1024;

/// What a scan did.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub struct ScanSummary {
    pub files: u64,
    pub failed: u64,
    /// Read by this scan (new or changed).
    pub indexed: usize,
    pub removed: usize,
    /// Audio folders that couldn't be listed: what the index has of them
    /// stays.
    pub unavailable: Vec<String>,
}

/// An audio file on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Found {
    path: String,
    size: i64,
    mtime: i64,
}

fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

/// The audio files under `root`, like the scores' walk: nothing hidden, no
/// symlinked folder. Only an unreadable `root` is an error.
fn walk(root: &Path, found: &mut BTreeMap<String, Found>) -> std::io::Result<()> {
    let mut stack = vec![root.to_path_buf()];
    let mut first = true;
    while let Some(dir) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if first => return Err(err),
            Err(_) => continue,
        };
        first = false;
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(text) = path.to_str() else {
                continue;
            };
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            if hidden || (path.is_symlink() && path.is_dir()) {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if !is_audio(&path) {
                continue;
            }
            let Ok(metadata) = fs::metadata(&path) else {
                continue;
            };
            let mtime = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .and_then(|elapsed| i64::try_from(elapsed.as_nanos()).ok())
                .unwrap_or(0);
            let file = Found {
                path: text.to_owned(),
                size: i64::try_from(metadata.len()).unwrap_or(i64::MAX),
                mtime,
            };
            found.insert(file.path.clone(), file);
        }
    }
    Ok(())
}

/// The first of several identifiers written as one value ("a/b", "a; b").
fn first_id(value: &str) -> &str {
    value.split(['/', ';', '\0']).next().unwrap_or("").trim()
}

/// Its tags and length. A file whose tags can't be read is still indexed
/// when its length can.
fn read(found: &Found) -> AudioRecord {
    let mut record = AudioRecord {
        path: found.path.clone(),
        size: found.size,
        mtime: found.mtime,
        ..AudioRecord::default()
    };
    let path = PathBuf::from(&found.path);
    let is_mp3 = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("mp3"));
    if is_mp3
        && found.size <= MAX_MP3_BYTES
        && let Some(info) = fs::read(&path).ok().and_then(|bytes| mp3::inspect(&bytes))
    {
        record.duration_ms = Some(info.duration_ms);
        record.vbr = info.vbr;
    }
    let parsed = Probe::open(&path)
        .map_err(|err| err.to_string())
        .and_then(|probe| probe.guess_file_type().map_err(|err| err.to_string()))
        .and_then(|probe| {
            probe
                .options(ParseOptions::new().read_cover_art(false))
                .read()
                .map_err(|err| err.to_string())
        });
    match parsed {
        Ok(file) => {
            if record.duration_ms.is_none() {
                let length = file.properties().duration().as_millis();
                record.duration_ms = u32::try_from(length).ok().filter(|length| *length > 0);
            }
            let tags = file
                .primary_tag()
                .into_iter()
                .chain(file.tags())
                .collect::<Vec<_>>();
            let value = |key: ItemKey| {
                tags.iter()
                    .filter_map(|tag| tag.get_string(key))
                    .map(str::trim)
                    .find(|value| !value.is_empty())
                    .map(str::to_owned)
            };
            record.title = value(ItemKey::TrackTitle);
            record.artist = value(ItemKey::TrackArtist);
            record.album = value(ItemKey::AlbumTitle);
            let id = |key| {
                value(key)
                    .map(|text| first_id(&text).to_owned())
                    .filter(|text| !text.is_empty())
            };
            record.recording_mbid = id(ItemKey::MusicBrainzRecordingId);
            record.artist_mbid = id(ItemKey::MusicBrainzArtistId);
        }
        Err(err) if record.duration_ms.is_none() => record.error = Some(err),
        Err(_) => {}
    }
    record.artist_key = record.artist.as_deref().and_then(artist_group_key);
    record.title_key = record.title.as_deref().and_then(song_group_key);
    record
}

/// Bring the index in line with `roots`: read the new and changed files
/// (all of them with `full`), forget those gone. `on_progress(path,
/// current, total)` is called once per file read.
pub fn scan(
    conn: &mut Connection,
    roots: &[PathBuf],
    full: bool,
    mut on_progress: impl FnMut(&str, usize, usize),
) -> Result<ScanSummary, IndexError> {
    let mut found = BTreeMap::new();
    let mut unavailable = Vec::new();
    for root in roots {
        if let Err(err) = walk(root, &mut found) {
            tracing::warn!(root = %root.display(), "audio folder unavailable: {err}");
            unavailable.push(root.clone());
        }
    }
    let known = audio::known(conn)?;
    let on_disk: HashSet<&str> = found.keys().map(String::as_str).collect();
    let gone: Vec<String> = known
        .keys()
        .filter(|path| {
            !on_disk.contains(path.as_str())
                && !unavailable
                    .iter()
                    .any(|root| Path::new(path).starts_with(root))
        })
        .cloned()
        .collect();
    let tx = conn.transaction()?;
    audio::remove(&tx, &gone)?;
    tx.commit()?;

    let changed: Vec<&Found> = found
        .values()
        .filter(|file| full || known.get(&file.path) != Some(&(file.size, file.mtime)))
        .collect();
    let total = changed.len();
    let mut current = 0;
    for batch in changed.chunks(BATCH_SIZE) {
        let records: Vec<AudioRecord> = batch.par_iter().map(|file| read(file)).collect();
        let tx = conn.transaction()?;
        for record in &records {
            audio::write(&tx, record)?;
        }
        tx.commit()?;
        for record in &records {
            current += 1;
            on_progress(&record.path, current, total);
        }
    }
    let now = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok())
        .unwrap_or(0);
    audio::set_last_run(conn, now)?;
    let (files, failed) = audio::counts(conn, roots)?;
    Ok(ScanSummary {
        files,
        failed,
        indexed: total,
        removed: gone.len(),
        unavailable: unavailable
            .iter()
            .map(|root| root.to_string_lossy().into_owned())
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::audio::fixtures::{Tags, flac, mp3_file, wav};
    use crate::store::index::LibraryIndex;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn run(conn: &mut Connection, roots: &[PathBuf]) -> Result<ScanSummary, IndexError> {
        scan(conn, roots, false, |_, _, _| {})
    }

    fn database(dir: &Path) -> Result<Connection, IndexError> {
        LibraryIndex::open(&dir.join("index.db"))?.connect()
    }

    #[test]
    fn tags_lengths_and_vbr_are_read() -> TestResult {
        let dir = tempfile::tempdir()?;
        let music = dir.path().join("music");
        fs::create_dir_all(music.join("sub"))?;
        let tags = Tags {
            title: "01 - Enter Sandman",
            artist: "The Metallica",
            album: "Metallica",
            recording: Some("11111111-2222-3333-4444-555555555555"),
            artist_id: Some("aaaaaaaa-2222-3333-4444-555555555555/bbbbbbbb"),
        };
        mp3_file(&music.join("a.MP3"), &[5, 9], Some(&tags))?;
        mp3_file(&music.join("sub/b.mp3"), &[9], None)?;
        wav(&music.join("c.wav"), Some(&tags))?;
        flac(&music.join("d.flac"), Some(&tags))?;
        fs::write(music.join("broken.ogg"), b"not audio")?;
        fs::write(music.join("notes.txt"), b"no")?;
        fs::write(music.join(".hidden.mp3"), b"no")?;

        let mut conn = database(dir.path())?;
        let summary = run(&mut conn, std::slice::from_ref(&music))?;
        assert_eq!((summary.files, summary.failed, summary.indexed), (5, 1, 5));

        let rows = audio::search(&conn, std::slice::from_ref(&music), "sandman metal", 10)?;
        assert_eq!(rows.len(), 3, "{rows:?}");
        for row in &rows {
            assert_eq!(row.artist.as_deref(), Some("The Metallica"), "{}", row.path);
            assert_eq!(row.album.as_deref(), Some("Metallica"));
            assert_eq!(
                row.recording_mbid.as_deref(),
                Some("11111111-2222-3333-4444-555555555555"),
                "{}",
                row.path
            );
        }
        assert_eq!(
            rows.iter().map(|row| row.vbr).collect::<Vec<_>>(),
            [true, false, false]
        );
        let keys: (String, String, String) = conn.query_row(
            "SELECT artist_key, title_key, artist_mbid FROM audio_files WHERE path LIKE '%a.MP3'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        assert_eq!(
            keys,
            (
                "metallica".to_owned(),
                "enter sandman".to_owned(),
                "aaaaaaaa-2222-3333-4444-555555555555".to_owned()
            )
        );
        // An untagged file is found by its name, with its length.
        let rows = audio::search(&conn, &[music], "B", 10)?;
        let untagged = rows.iter().find(|row| row.path.ends_with("b.mp3"));
        assert_eq!(untagged.and_then(|row| row.duration_ms), Some(261));
        Ok(())
    }

    #[test]
    fn later_scans_only_read_what_changed() -> TestResult {
        let dir = tempfile::tempdir()?;
        let music = dir.path().join("music");
        fs::create_dir_all(&music)?;
        mp3_file(&music.join("a.mp3"), &[9], None)?;
        mp3_file(&music.join("b.mp3"), &[9], None)?;
        let mut conn = database(dir.path())?;
        let roots = [music.clone()];
        assert_eq!(run(&mut conn, &roots)?.indexed, 2);
        let id = audio::search(&conn, &roots, "a", 1)?[0].id;
        assert_eq!(run(&mut conn, &roots)?.indexed, 0);
        assert_eq!(scan(&mut conn, &roots, true, |_, _, _| {})?.indexed, 2);

        mp3_file(&music.join("a.mp3"), &[9, 9], None)?;
        fs::remove_file(music.join("b.mp3"))?;
        let summary = run(&mut conn, &roots)?;
        assert_eq!((summary.indexed, summary.removed, summary.files), (1, 1, 1));
        assert_eq!(audio::search(&conn, &roots, "a", 1)?[0].id, id);
        assert!(audio::last_run(&conn)?.is_some());
        Ok(())
    }

    #[test]
    fn an_unavailable_folder_keeps_its_files_a_removed_one_does_not() -> TestResult {
        let dir = tempfile::tempdir()?;
        let (disk, other) = (dir.path().join("disk"), dir.path().join("other"));
        fs::create_dir_all(&disk)?;
        fs::create_dir_all(&other)?;
        mp3_file(&disk.join("a.mp3"), &[9], None)?;
        mp3_file(&other.join("b.mp3"), &[9], None)?;
        let mut conn = database(dir.path())?;
        let both = [disk.clone(), other.clone()];
        assert_eq!(run(&mut conn, &both)?.files, 2);

        fs::rename(&disk, dir.path().join("unplugged"))?;
        let summary = run(&mut conn, &both)?;
        assert_eq!((summary.removed, summary.files), (0, 2));
        assert_eq!(summary.unavailable, [disk.to_string_lossy()]);

        // No longer an audio folder: forgotten.
        let summary = run(&mut conn, std::slice::from_ref(&other))?;
        assert_eq!((summary.removed, summary.files), (1, 1));
        Ok(())
    }

    #[test]
    fn nested_folders_count_a_file_once() -> TestResult {
        let dir = tempfile::tempdir()?;
        let music = dir.path().join("music");
        fs::create_dir_all(music.join("rock"))?;
        mp3_file(&music.join("rock/a.mp3"), &[9], None)?;
        let mut conn = database(dir.path())?;
        let summary = run(&mut conn, &[music.clone(), music.join("rock")])?;
        assert_eq!((summary.files, summary.indexed), (1, 1));
        Ok(())
    }
}
