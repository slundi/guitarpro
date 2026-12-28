//! Which recordings go with a score: the files that may be it, those linked,
//! and where a linked file went.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::AudioService;
use crate::service::favorites::favorite_info;
use crate::service::paths::RootedPath;
use crate::service::{ServiceError, blocking};
use crate::store::index::audio::{self, AudioRow, Candidate, Wanted};
use crate::store::index::search::{artist_group_key, song_group_key};
use crate::store::musicbrainz::MusicBrainzDb;
use crate::store::musicbrainz::data;
use crate::store::userdata::audio as links;
use crate::store::userdata::audio::{LinkedAudio, Sync};
use crate::store::userdata::{UserLibrary, unix_millis};

const MAX_CANDIDATES: usize = 30;
const MAX_ANCHORS: usize = 2000;
const TEMPO_FACTORS: std::ops::RangeInclusive<f64> = 0.25..=4.0;

/// `PUT /api/audio/links/sync`.
#[derive(Debug, Clone, Deserialize)]
pub struct SyncRequest {
    /// The score.
    pub path: String,
    pub audio_path: String,
    #[serde(flatten)]
    pub sync: Sync,
}

fn check(sync: &Sync) -> Result<(), ServiceError> {
    let refused = |detail: &str| Err(ServiceError::invalid("Invalid sync", detail));
    if !TEMPO_FACTORS.contains(&sync.tempo_factor) {
        return refused("the tempo factor must be between 0.25 and 4");
    }
    if sync.anchors.len() > MAX_ANCHORS {
        return refused("too many anchors");
    }
    if sync
        .anchors
        .iter()
        .any(|anchor| !(0.0..=1.0).contains(&anchor.position) || !anchor.ms.is_finite())
    {
        return refused("an anchor is out of range");
    }
    if sync.anchors.windows(2).any(|pair| pair[1].ms <= pair[0].ms) {
        return refused("the anchors must go forward in the recording");
    }
    Ok(())
}

/// A linked recording.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LinkView {
    /// The audio index's id; `None` when the file isn't indexed any more.
    pub id: Option<i64>,
    pub path: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub duration_ms: Option<u32>,
    pub is_default: bool,
    pub active: bool,
    pub missing: bool,
    #[serde(flatten)]
    pub sync: Sync,
}

/// `PUT /api/audio/links`.
#[derive(Debug, Clone, Deserialize)]
pub struct LinkRequest {
    /// The score.
    pub path: String,
    /// The recording to link; `None`: only say whether the default plays.
    pub audio_id: Option<i64>,
    pub active: bool,
    pub bar_count: Option<u32>,
}

/// What a score is called, for finding its recording: the MusicBrainz
/// match's names, the file's own, and its file name.
fn wanted(path: &Path, musicbrainz: Option<&MusicBrainzDb>) -> Result<Wanted, ServiceError> {
    let info = favorite_info(path);
    let mut wanted = Wanted::default();
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default();
    // "Artist - Title", as many files are named.
    let (named_artist, named_title) = match stem.split_once(" - ") {
        Some((artist, title)) => (Some(artist), title),
        None => (None, stem),
    };
    let title = Some(info.title.as_str()).filter(|title| !title.trim().is_empty());
    let title = title.unwrap_or(named_title);
    let artist = info
        .artist
        .as_deref()
        .filter(|artist| !artist.trim().is_empty())
        .or(named_artist);
    wanted.title_key = song_group_key(title);
    wanted.artist_key = artist.and_then(artist_group_key);
    wanted.name = title.to_owned();

    if let (Some(db), Some(text)) = (musicbrainz, path.to_str()) {
        let conn = db.connect()?;
        if let Some((matched, _)) = data::file_match(&conn, text)? {
            let song = match &matched.song_mbid {
                Some(mbid) => data::song(&conn, mbid)?,
                None => None,
            };
            let artist = match &matched.artist_mbid {
                Some(mbid) => data::artist(&conn, mbid)?,
                None => None,
            };
            wanted.recording_mbid = matched.song_mbid;
            if let (Some(song), Some(artist)) = (song, artist)
                && let (Some(artist), Some(title)) =
                    (artist_group_key(&artist.name), song_group_key(&song.title))
            {
                wanted.matched = Some((artist, title));
            }
        }
    }
    Ok(wanted)
}

impl AudioService {
    fn userdata(&self) -> Result<std::sync::Arc<UserLibrary>, ServiceError> {
        self.userdata.clone().ok_or_else(|| {
            ServiceError::Unavailable(
                "Recordings can't be linked (the user database couldn't be opened)".to_owned(),
            )
        })
    }

    fn score(&self, raw: &str) -> Result<(PathBuf, String), ServiceError> {
        let path = RootedPath::score_file(&self.root, raw)?.into_path_buf();
        let text = path
            .to_str()
            .ok_or_else(|| ServiceError::InvalidPath(raw.to_owned()))?
            .to_owned();
        Ok((path, text))
    }

    /// The indexed files that may be the score at `raw`, the likeliest first.
    pub async fn candidates(&self, raw: String) -> Result<Vec<Candidate>, ServiceError> {
        let index = self.index()?;
        let (path, _) = self.score(&raw)?;
        let roots = self.roots.clone();
        let musicbrainz = self.musicbrainz.clone();
        blocking(move || {
            let wanted = wanted(&path, musicbrainz.as_deref())?;
            let conn = index.connect()?;
            Ok(audio::candidates(&conn, &roots, &wanted, MAX_CANDIDATES)?)
        })
        .await
    }

    /// The recordings linked to the score at `raw`. One whose file moved is
    /// linked to where the index has it now.
    pub async fn links(&self, raw: String) -> Result<Vec<LinkView>, ServiceError> {
        let index = self.index()?;
        let userdata = self.userdata()?;
        let (_, score) = self.score(&raw)?;
        let roots = self.roots.clone();
        blocking(move || {
            let index = index.connect()?;
            let user = userdata.connect()?;
            let linked = links::links_of(&user, &score)?;
            let mut taken: HashSet<String> =
                linked.iter().map(|link| link.audio.path.clone()).collect();
            let mut views = Vec::with_capacity(linked.len());
            for link in linked {
                let present = Path::new(&link.audio.path).is_file();
                let mut row = audio::by_path(&index, &roots, &link.audio.path)?;
                if !present
                    && let Some(moved) = moved_to(&index, &roots, &link.audio)?
                    && taken.insert(moved.path.clone())
                {
                    links::move_audio(&user, &score, &link.audio.path, &moved.path)?;
                    row = Some(moved);
                }
                let missing = !row
                    .as_ref()
                    .is_some_and(|row| Path::new(&row.path).is_file());
                let shown = |row: &AudioRow| LinkView {
                    id: Some(row.id),
                    path: row.path.clone(),
                    title: row.title.clone(),
                    artist: row.artist.clone(),
                    duration_ms: row.duration_ms,
                    is_default: link.is_default,
                    active: link.active,
                    missing,
                    sync: link.sync.clone(),
                };
                views.push(row.as_ref().map_or_else(
                    || LinkView {
                        id: None,
                        path: link.audio.path.clone(),
                        title: link.audio.title.clone(),
                        artist: link.audio.artist.clone(),
                        duration_ms: link.audio.duration_ms,
                        is_default: link.is_default,
                        active: link.active,
                        missing: true,
                        sync: link.sync.clone(),
                    },
                    shown,
                ));
            }
            Ok(views)
        })
        .await
    }

    /// Link a recording to a score as its default, or say whether the
    /// default one plays.
    pub async fn link(&self, request: LinkRequest) -> Result<(), ServiceError> {
        let index = self.index()?;
        let userdata = self.userdata()?;
        let (path, score) = self.score(&request.path)?;
        let roots = self.roots.clone();
        blocking(move || {
            let mut user = userdata.connect()?;
            let Some(id) = request.audio_id else {
                return if links::set_active(&user, &score, request.active)? {
                    Ok(())
                } else {
                    Err(ServiceError::NotFound(
                        "No recording is linked to this score".to_owned(),
                    ))
                };
            };
            let found = audio::by_id(&index.connect()?, &roots, id)?
                .ok_or_else(|| ServiceError::NotFound("No such audio file".to_owned()))?;
            let linked = LinkedAudio {
                path: found.0.path,
                size: found.1,
                duration_ms: found.0.duration_ms,
                title: found.0.title,
                artist: found.0.artist,
            };
            links::link(
                &mut user,
                &score,
                &favorite_info(&path),
                &linked,
                request.active,
                request.bar_count,
                unix_millis(),
            )?;
            Ok(())
        })
        .await
    }

    /// Keep the sync map of a linked recording.
    pub async fn set_sync(&self, request: SyncRequest) -> Result<(), ServiceError> {
        let userdata = self.userdata()?;
        let (_, score) = self.score(&request.path)?;
        check(&request.sync)?;
        blocking(move || {
            if links::set_sync(
                &userdata.connect()?,
                &score,
                &request.audio_path,
                &request.sync,
            )? {
                Ok(())
            } else {
                Err(ServiceError::NotFound("Not linked".to_owned()))
            }
        })
        .await
    }

    /// Unlink the recording at `audio` from the score at `raw` (which may be
    /// gone).
    pub async fn unlink(&self, raw: String, audio: String) -> Result<(), ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || {
            if links::unlink(&mut userdata.connect()?, &raw, &audio)? {
                Ok(())
            } else {
                Err(ServiceError::NotFound("Not linked".to_owned()))
            }
        })
        .await
    }
}

/// The one indexed file that is `audio` gone from its path: the same size
/// and length, or with other tags the same artist, title and length.
fn moved_to(
    conn: &rusqlite::Connection,
    roots: &[PathBuf],
    audio: &LinkedAudio,
) -> Result<Option<AudioRow>, ServiceError> {
    let only_present = |rows: Vec<AudioRow>| {
        let mut present = rows
            .into_iter()
            .filter(|row| row.path != audio.path && Path::new(&row.path).is_file());
        present.next().filter(|_| present.next().is_none())
    };
    let Some(duration) = audio.duration_ms else {
        return Ok(None);
    };
    let same_bytes = audio::of_size(conn, roots, audio.size, duration)?;
    if let Some(found) = only_present(same_bytes) {
        return Ok(Some(found));
    }
    let (Some(artist), Some(title)) = (&audio.artist, &audio.title) else {
        return Ok(None);
    };
    Ok(only_present(audio::of_tags(
        conn, roots, artist, title, duration,
    )?))
}
