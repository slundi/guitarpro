//! The tags, track setups and band songs of files moved outside the app:
//! at the end of an index run they go to the one indexed file with the
//! same notes. With none or several, they wait for the user (Find / Move /
//! Forget).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::Connection;

use super::favorites::favorite_info;
use super::tune_path;
use crate::service::error::ServiceError;
use crate::store::index::LibraryIndex;
use crate::store::index::store::{IndexedFingerprint, fingerprints_of, fingerprints_with};
use crate::store::userdata::favorites::FavoriteInfo;
use crate::store::userdata::known_files::{
    AUDIO_SCORES, BANDS, FileTable, KnownFile, SETUPS, TAGGED,
};
use crate::store::userdata::{UserDataError, UserLibrary, audio, bands, setups, tags};

/// A kind of data kept by file, and how it goes to another path.
struct Kept {
    what: &'static str,
    files: FileTable,
    relocate: fn(&mut Connection, &str, &str, &FavoriteInfo) -> Result<usize, UserDataError>,
    /// It can join what a file has already; else that file is left alone.
    joins: bool,
}

const KEPT: [Kept; 4] = [
    Kept {
        what: "recordings",
        files: AUDIO_SCORES,
        relocate: audio::relocate,
        joins: false,
    },
    Kept {
        what: "tags",
        files: TAGGED,
        relocate: tags::relocate,
        joins: true,
    },
    Kept {
        what: "track setups",
        files: SETUPS,
        relocate: setups::relocate,
        joins: false,
    },
    Kept {
        what: "band songs",
        files: BANDS,
        relocate: bands::relocate,
        joins: false,
    },
];

fn info_of(indexed: IndexedFingerprint) -> FavoriteInfo {
    FavoriteInfo {
        title: indexed.title,
        artist: indexed.artist,
        fingerprint: Some(indexed.fingerprint),
    }
}

/// What's known of each of `paths`: from the index when it has them, else
/// by reading the file.
pub fn infos_of(index: Option<&LibraryIndex>, paths: Vec<String>) -> Vec<(String, FavoriteInfo)> {
    let texts: Vec<&str> = paths.iter().map(String::as_str).collect();
    let mut known: HashMap<String, FavoriteInfo> = index
        .map(|index| {
            index
                .connect()
                .and_then(|conn| fingerprints_of(&conn, &texts))
                .unwrap_or_else(|err| {
                    tracing::warn!("reading the index for known files failed: {err}");
                    Vec::new()
                })
        })
        .unwrap_or_default()
        .into_iter()
        .filter_map(|file| {
            let path = file.fingerprint.path.to_str()?.to_owned();
            Some((path, info_of(file)))
        })
        .collect();
    paths
        .into_iter()
        .map(|path| {
            let info = known
                .remove(&path)
                .unwrap_or_else(|| favorite_info(Path::new(&path)));
            (path, info)
        })
        .collect()
}

/// Refresh what's known of the files still there.
fn refresh(
    conn: &Connection,
    index: &Connection,
    files: FileTable,
    present: &[KnownFile],
) -> Result<(), ServiceError> {
    let before: HashMap<&str, &KnownFile> = present
        .iter()
        .map(|file| (file.path.as_str(), file))
        .collect();
    let paths: Vec<&str> = before.keys().copied().collect();
    for now in fingerprints_of(index, &paths)? {
        let Some(path) = now.fingerprint.path.to_str().map(str::to_owned) else {
            continue;
        };
        let same = before.get(path.as_str()).is_some_and(|file| {
            file.title == now.title
                && file.artist == now.artist
                && file.fingerprint.as_ref() == Some(&now.fingerprint)
        });
        if !same {
            files.upsert(conn, &path, &info_of(now))?;
        }
    }
    Ok(())
}

/// [`follow_moved_files`] for one kind of data; how many files' moved.
fn follow_moved(
    conn: &mut Connection,
    index: &Connection,
    root: &Path,
    kept: &Kept,
) -> Result<usize, ServiceError> {
    let (present, missing): (Vec<KnownFile>, Vec<KnownFile>) = kept
        .files
        .under(conn, root)?
        .into_iter()
        .partition(|file| tune_path::exists(&file.path));
    refresh(conn, index, kept.files, &present)?;

    // Scores without a note all look the same: nothing to tell them by.
    let wanted: Vec<(String, u64)> = missing
        .into_iter()
        .filter_map(|file| {
            let fingerprint = file.fingerprint?;
            let has_notes = fingerprint.note_hist.iter().any(|count| *count > 0);
            has_notes.then_some((file.path, fingerprint.content_hash))
        })
        .collect();
    if wanted.is_empty() {
        return Ok(0);
    }
    let hashes: Vec<u64> = wanted.iter().map(|(_, hash)| *hash).collect();
    let same_notes: Vec<IndexedFingerprint> = fingerprints_with(index, root, &hashes)?
        .into_iter()
        .filter(|file| tune_path::exists(&file.fingerprint.path))
        .collect();
    let mut busy: HashSet<String> = present.into_iter().map(|file| file.path).collect();
    let mut moved = 0;
    for (from, hash) in wanted {
        let mut candidates = same_notes
            .iter()
            .filter(|file| file.fingerprint.content_hash == hash);
        let (Some(only), None) = (candidates.next(), candidates.next()) else {
            continue;
        };
        let Some(to) = only.fingerprint.path.to_str() else {
            continue;
        };
        if !busy.insert(to.to_owned()) && !kept.joins {
            continue;
        }
        (kept.relocate)(conn, &from, to, &info_of(only.clone()))?;
        tracing::info!(from, to, "{} followed a moved file", kept.what);
        moved += 1;
    }
    Ok(moved)
}

/// At the end of an index run: refresh what's known of the files under
/// `root` the user's data is on, and give the data of each one gone from
/// disk to the one indexed file with exactly its notes. A failure is only
/// logged (the run itself went well).
pub fn follow_moved_files(userdata: Option<&UserLibrary>, index: &LibraryIndex, root: &Path) {
    let Some(userdata) = userdata else {
        return;
    };
    for kept in &KEPT {
        let followed = userdata
            .connect()
            .map_err(ServiceError::from)
            .and_then(|mut conn| follow_moved(&mut conn, &index.connect()?, root, kept));
        if let Err(err) = followed {
            tracing::warn!("following the {} of moved files failed: {err}", kept.what);
        }
    }
}
