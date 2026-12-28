//! Favorites and recent files. Only entries under the current root are
//! listed (the others stay stored, like the index's rows).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;

use super::blocking;
use super::fingerprint::{Fingerprint, similarity};
use super::paths::RootedPath;
use super::score_file::{parse_song, read_score_file};
use super::tune_path;
use crate::service::error::ServiceError;
use crate::store::index::LibraryIndex;
use crate::store::index::store::{
    AlbumYear, IndexedFingerprint, album_and_year, fingerprints_under,
};
use crate::store::userdata::favorite_tracks::{self, FavoriteTrack};
use crate::store::userdata::favorites::{self, Favorite, FavoriteInfo};
use crate::store::userdata::recents::{self, Recent};
use crate::store::userdata::{UserLibrary, unix_millis};
use std::collections::HashMap;

const UNAVAILABLE: &str =
    "Favorites and recent files are unavailable (their database couldn't be opened)";

/// Find's threshold: the duplicate scan's default.
pub const FIND_THRESHOLD: f64 = 0.85;
/// At most this many Find candidates.
pub const FIND_LIMIT: usize = 20;
/// A favorite track's name is kept up to this long.
const MAX_TRACK_NAME_CHARS: usize = 200;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct FavoriteView {
    pub path: String,
    pub title: String,
    pub artist: Option<String>,
    /// From the library index, when the file is in it.
    pub album: Option<String>,
    /// From the file's sure MusicBrainz match (set by the HTTP layer): the
    /// song's first release year and length, the artist's name and the
    /// album's title (the groups' names).
    pub year: Option<u16>,
    pub length_ms: Option<i64>,
    pub mb_artist: Option<String>,
    pub mb_album: Option<String>,
    /// Milliseconds since the Unix epoch.
    pub added_at: i64,
    /// The album whose cover the row shows (MusicBrainz), set by the HTTP
    /// layer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    /// The file is still there.
    pub exists: bool,
    /// Find can look for it: it has a fingerprint and the server an index.
    pub can_find: bool,
    /// Its tracks starred in the score tab, in track order (the first one
    /// is what a fresh open shows).
    pub tracks: Vec<FavoriteTrack>,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct RecentView {
    pub path: String,
    pub title: String,
    pub artist: Option<String>,
    /// Milliseconds since the Unix epoch.
    pub opened_at: i64,
    pub exists: bool,
}

/// An indexed file a moved favorite may now be.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Candidate {
    pub path: String,
    pub title: String,
    pub artist: Option<String>,
    /// 1.0 for the same notes.
    pub similarity: f64,
}

pub struct FavoritesService {
    pub(super) userdata: Option<Arc<UserLibrary>>,
    pub(super) index: Option<Arc<LibraryIndex>>,
    pub(super) root: PathBuf,
}

impl FavoritesService {
    pub fn new(
        userdata: Option<Arc<UserLibrary>>,
        index: Option<Arc<LibraryIndex>>,
        root: PathBuf,
    ) -> Self {
        Self {
            userdata,
            index,
            root,
        }
    }

    pub(super) fn userdata(&self) -> Result<Arc<UserLibrary>, ServiceError> {
        self.userdata
            .clone()
            .ok_or_else(|| ServiceError::Unavailable(UNAVAILABLE.to_owned()))
    }

    // ── Favorites ─────────────────────────────────────────────────────────────

    /// The favorites under the root, latest first.
    pub async fn list(&self) -> Result<Vec<FavoriteView>, ServiceError> {
        let userdata = self.userdata()?;
        let index = self.index.clone();
        let root = self.root.clone();
        blocking(move || {
            let conn = userdata.connect()?;
            let listed: Vec<Favorite> = favorites::list(&conn)?
                .into_iter()
                .filter(|favorite| Path::new(&favorite.path).starts_with(&root))
                .collect();
            let paths: Vec<&str> = listed
                .iter()
                .map(|favorite| favorite.path.as_str())
                .collect();
            let mut details = index_details(index.as_deref(), &paths);
            let mut tracks = favorite_tracks::all(&conn)?;
            Ok(listed
                .into_iter()
                .map(|favorite| {
                    let found = details.remove(&favorite.path).unwrap_or_default();
                    let starred = tracks.remove(&favorite.path).unwrap_or_default();
                    favorite_view(favorite, index.is_some(), found, starred)
                })
                .collect())
        })
        .await
    }

    /// Star the score at `raw_path` (under the root), recording its title,
    /// artist and fingerprint.
    pub async fn add(&self, raw_path: &str) -> Result<FavoriteView, ServiceError> {
        let userdata = self.userdata()?;
        let path = RootedPath::score_file(&self.root, raw_path)?.into_path_buf();
        let has_index = self.index.is_some();
        blocking(move || {
            let text = path_text(&path)?;
            let info = favorite_info(&path);
            let conn = userdata.connect()?;
            favorites::add(&conn, text, &info, unix_millis())?;
            let stored = favorites::get(&conn, text)?
                .ok_or_else(|| ServiceError::Internal("favorite not stored".to_owned()))?;
            let starred = favorite_tracks::of(&conn, text)?;
            Ok(favorite_view(
                stored,
                has_index,
                AlbumYear::default(),
                starred,
            ))
        })
        .await
    }

    /// Unstar `path` (the file may be gone); whether it was a favorite.
    pub async fn remove(&self, path: String) -> Result<bool, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || Ok(favorites::remove(&userdata.connect()?, &path)?)).await
    }

    /// Where the moved favorite `path` may be now, among the indexed files
    /// under the root.
    pub async fn find(&self, path: String) -> Result<Vec<Candidate>, ServiceError> {
        let userdata = self.userdata()?;
        let index = self.index.clone().ok_or_else(|| {
            ServiceError::Unavailable(
                "Find needs the library index, which is disabled (--no-index)".to_owned(),
            )
        })?;
        let root = self.root.clone();
        blocking(move || {
            let favorite = favorites::get(&userdata.connect()?, &path)?
                .ok_or_else(|| ServiceError::NotFound("Not a favorite".to_owned()))?;
            let target = favorite.fingerprint.ok_or_else(|| {
                ServiceError::invalid(
                    "Can't find this favorite",
                    "It couldn't be read when starred, so there's nothing to compare",
                )
            })?;
            let indexed = fingerprints_under(&index.connect()?, &root)?;
            Ok(find_candidates(&target, &favorite.path, indexed))
        })
        .await
    }

    /// Make the favorite `from` follow its file to `raw_to` (under the
    /// root).
    pub async fn relocate(&self, from: String, raw_to: &str) -> Result<FavoriteView, ServiceError> {
        let userdata = self.userdata()?;
        let to = RootedPath::score_file(&self.root, raw_to)?.into_path_buf();
        let has_index = self.index.is_some();
        blocking(move || {
            let text = path_text(&to)?;
            let info = favorite_info(&to);
            let mut conn = userdata.connect()?;
            if !favorites::relocate(&mut conn, &from, text, &info)? {
                return Err(ServiceError::NotFound("Not a favorite".to_owned()));
            }
            let moved = favorites::get(&conn, text)?
                .ok_or_else(|| ServiceError::Internal("favorite not stored".to_owned()))?;
            let starred = favorite_tracks::of(&conn, text)?;
            Ok(favorite_view(
                moved,
                has_index,
                AlbumYear::default(),
                starred,
            ))
        })
        .await
    }

    /// Star track `index` (named `name`) of the score at `raw_path` (under
    /// the root), starring the score too if it isn't yet.
    pub async fn add_track(
        &self,
        raw_path: &str,
        index: u8,
        name: String,
    ) -> Result<FavoriteView, ServiceError> {
        let userdata = self.userdata()?;
        let path = RootedPath::score_file(&self.root, raw_path)?.into_path_buf();
        let name: String = name.trim().chars().take(MAX_TRACK_NAME_CHARS).collect();
        let has_index = self.index.is_some();
        blocking(move || {
            let text = path_text(&path)?;
            let conn = userdata.connect()?;
            let now = unix_millis();
            if favorites::get(&conn, text)?.is_none() {
                favorites::add(&conn, text, &favorite_info(&path), now)?;
            }
            favorite_tracks::add(&conn, text, index, &name, now)?;
            let stored = favorites::get(&conn, text)?
                .ok_or_else(|| ServiceError::Internal("favorite not stored".to_owned()))?;
            let starred = favorite_tracks::of(&conn, text)?;
            Ok(favorite_view(
                stored,
                has_index,
                AlbumYear::default(),
                starred,
            ))
        })
        .await
    }

    /// Unstar track `index` of `path` (the score stays a favorite); its
    /// favorite tracks left.
    pub async fn remove_track(
        &self,
        path: String,
        index: u8,
    ) -> Result<Vec<FavoriteTrack>, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || {
            let conn = userdata.connect()?;
            favorite_tracks::remove(&conn, &path, index)?;
            Ok(favorite_tracks::of(&conn, &path)?)
        })
        .await
    }

    // ── Recent files ──────────────────────────────────────────────────────────

    /// The recent files under the root, newest first.
    pub async fn recents(&self) -> Result<Vec<RecentView>, ServiceError> {
        let userdata = self.userdata()?;
        let root = self.root.clone();
        blocking(move || {
            Ok(recents::list(&userdata.connect()?)?
                .into_iter()
                .filter(|recent| Path::new(&recent.path).starts_with(&root))
                .map(recent_view)
                .collect())
        })
        .await
    }

    /// Forget the recent file `path`; whether it was listed.
    pub async fn remove_recent(&self, path: String) -> Result<bool, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || Ok(recents::remove(&userdata.connect()?, &path)?)).await
    }

    /// Forget the recent files under the root; how many were.
    pub async fn clear_recents(&self) -> Result<usize, ServiceError> {
        let userdata = self.userdata()?;
        let root = self.root.clone();
        blocking(move || {
            Ok(recents::clear_where(&userdata.connect()?, |path| {
                Path::new(path).starts_with(&root)
            })?)
        })
        .await
    }
}

pub(super) fn path_text(path: &Path) -> Result<&str, ServiceError> {
    path.to_str()
        .ok_or_else(|| ServiceError::invalid("Invalid path", "Path isn't valid UTF-8"))
}

/// The album (and year, unused: rows take MusicBrainz's) the library index
/// has for `paths`; none without an index, or when reading it fails
/// (grouping only loses them).
pub(super) fn index_details(
    index: Option<&LibraryIndex>,
    paths: &[&str],
) -> HashMap<String, AlbumYear> {
    let Some(index) = index else {
        return HashMap::new();
    };
    index
        .connect()
        .and_then(|conn| album_and_year(&conn, paths))
        .unwrap_or_else(|err| {
            tracing::warn!("reading albums and years for favorites failed: {err}");
            HashMap::new()
        })
}

/// `details`: the album from the index (empty when unknown).
fn favorite_view(
    favorite: Favorite,
    has_index: bool,
    details: AlbumYear,
    tracks: Vec<FavoriteTrack>,
) -> FavoriteView {
    FavoriteView {
        exists: tune_path::exists(&favorite.path),
        can_find: has_index && favorite.fingerprint.is_some(),
        path: favorite.path,
        title: favorite.title,
        artist: favorite.artist,
        album: details.album,
        year: None,
        length_ms: None,
        mb_artist: None,
        mb_album: None,
        added_at: favorite.added_at,
        cover: None,
        tracks,
    }
}

fn recent_view(recent: Recent) -> RecentView {
    RecentView {
        exists: tune_path::exists(&recent.path),
        path: recent.path,
        title: recent.title,
        artist: recent.artist,
        opened_at: recent.opened_at,
    }
}

fn non_empty(text: &str) -> Option<String> {
    Some(text.trim())
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// The title, artist and fingerprint of the parsed score at `path`.
pub fn info_from_song(path: &Path, song: &guitarpro::Song) -> FavoriteInfo {
    FavoriteInfo {
        title: song.name.trim().to_owned(),
        artist: non_empty(&song.artist),
        fingerprint: Some(Fingerprint::from_song(path, song)),
    }
}

/// What starring the score at `path` records: its title, artist and
/// fingerprint. An unreadable file is still starred, without them (Find
/// can't follow it). Parses the file: call from blocking code.
pub fn favorite_info(path: &Path) -> FavoriteInfo {
    let song = read_score_file(path)
        .and_then(|(ext, bytes)| parse_song(&ext, &bytes))
        .ok();
    match song {
        Some(song) => info_from_song(path, &song),
        None => FavoriteInfo {
            title: String::new(),
            artist: None,
            fingerprint: None,
        },
    }
}

/// The indexed files a moved favorite (fingerprint `target`) may now be:
/// the same notes first, then similar ones (≥ [`FIND_THRESHOLD`]); files
/// gone from disk and the favorite's own path left out.
pub fn find_candidates(
    target: &Fingerprint,
    own_path: &str,
    indexed: Vec<IndexedFingerprint>,
) -> Vec<Candidate> {
    let mut found: Vec<Candidate> = indexed
        .into_iter()
        .filter_map(|file| {
            let path = file.fingerprint.path.to_str()?.to_owned();
            if path == own_path || !tune_path::exists(&file.fingerprint.path) {
                return None;
            }
            let score = similarity(target, &file.fingerprint);
            (score >= FIND_THRESHOLD).then(|| Candidate {
                path,
                title: file.title,
                artist: file.artist,
                similarity: (score * 1000.0).round() / 1000.0,
            })
        })
        .collect();
    found.sort_by(|left, right| {
        right
            .similarity
            .total_cmp(&left.similarity)
            .then_with(|| left.path.cmp(&right.path))
    });
    found.truncate(FIND_LIMIT);
    found
}

/// Note that the file at `path` was just opened from disk; a failure is
/// only logged (the file opened fine, the list is a convenience).
pub fn record_recent(userdata: &UserLibrary, path: &Path, title: &str, artist: &str) {
    let Some(text) = path.to_str() else {
        return;
    };
    let artist = non_empty(artist);
    let outcome = userdata.connect().and_then(|conn| {
        recents::record(&conn, text, title.trim(), artist.as_deref(), unix_millis())
    });
    if let Err(err) = outcome {
        tracing::warn!(path = %path.display(), "recording a recent file failed: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test")
            .join(name)
    }

    #[test]
    fn favorite_info_reads_title_artist_and_fingerprint() {
        let info = favorite_info(&fixture("Demo v5.gp5"));
        assert!(!info.title.is_empty());
        assert!(info.artist.is_some());
        assert!(info.fingerprint.is_some());
    }

    #[test]
    fn an_unreadable_favorite_has_no_fingerprint() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("broken.gp5");
        std::fs::write(&path, b"nope")?;
        let info = favorite_info(&path);
        assert_eq!(
            (info.title.as_str(), info.artist, info.fingerprint),
            ("", None, None)
        );
        Ok(())
    }

    fn indexed(path: &Path, fingerprint: &Fingerprint) -> IndexedFingerprint {
        IndexedFingerprint {
            title: "T".to_owned(),
            artist: None,
            fingerprint: Fingerprint {
                path: path.to_path_buf(),
                ..fingerprint.clone()
            },
        }
    }

    #[test]
    fn candidates_put_the_same_notes_first_and_skip_missing_files() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let demo = fixture("Demo v5.gp5");
        let target = Fingerprint::build(&demo).map_err(std::io::Error::other)?;
        let copy = dir.path().join("moved.gp5");
        std::fs::copy(&demo, &copy)?;
        let other = fixture("let-ring.gp");
        let other_fingerprint = Fingerprint::build(&other).map_err(std::io::Error::other)?;
        let found = find_candidates(
            &target,
            "/gone/demo.gp5",
            vec![
                indexed(&copy, &target),
                indexed(&other, &other_fingerprint),
                // In the index but deleted since.
                indexed(&dir.path().join("deleted.gp5"), &target),
                // The favorite's own (missing) path.
                indexed(Path::new("/gone/demo.gp5"), &target),
            ],
        );
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].path, copy.to_string_lossy());
        assert_eq!(found[0].similarity, 1.0);
        Ok(())
    }

    #[test]
    fn candidates_are_capped_and_ordered() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let target = Fingerprint::build(&fixture("Demo v5.gp5")).map_err(std::io::Error::other)?;
        let candidates: Vec<IndexedFingerprint> = (0..FIND_LIMIT + 5)
            .map(|number| {
                let path = dir.path().join(format!("copy-{number:02}.gp5"));
                std::fs::write(&path, b"x").map(|()| indexed(&path, &target))
            })
            .collect::<std::io::Result<_>>()?;
        let found = find_candidates(&target, "/elsewhere.gp5", candidates);
        assert_eq!(found.len(), FIND_LIMIT);
        // Equal similarity: by path.
        assert!(found.windows(2).all(|pair| pair[0].path < pair[1].path));
        Ok(())
    }

    #[tokio::test]
    async fn without_a_user_library_everything_is_unavailable() {
        let service = FavoritesService::new(None, None, "/".into());
        assert!(matches!(
            service.list().await,
            Err(ServiceError::Unavailable(_))
        ));
        assert!(matches!(
            service.recents().await,
            Err(ServiceError::Unavailable(_))
        ));
        assert!(matches!(
            service.remove("/a.gp5".to_owned()).await,
            Err(ServiceError::Unavailable(_))
        ));
    }

    #[tokio::test]
    async fn star_find_and_follow_a_favorite() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?.join("root");
        std::fs::create_dir_all(&root)?;
        std::fs::copy(fixture("Demo v5.gp5"), root.join("demo.gp5"))?;
        let userdata = Arc::new(UserLibrary::open(&dir.path().join("library.db"))?);
        let service = FavoritesService::new(Some(userdata), None, root.clone());

        let starred = service
            .add(&root.join("demo.gp5").to_string_lossy())
            .await?;
        assert!(starred.exists && !starred.can_find, "{starred:?}");
        assert_eq!(service.list().await?.len(), 1);
        // Find needs the index.
        assert!(matches!(
            service.find(starred.path.clone()).await,
            Err(ServiceError::Unavailable(_))
        ));

        std::fs::rename(root.join("demo.gp5"), root.join("moved.gp5"))?;
        let moved = service
            .relocate(
                starred.path.clone(),
                &root.join("moved.gp5").to_string_lossy(),
            )
            .await?;
        assert!(moved.path.ends_with("moved.gp5") && moved.exists);
        assert!(matches!(
            service
                .relocate(starred.path, &root.join("moved.gp5").to_string_lossy())
                .await,
            Err(ServiceError::NotFound(_))
        ));
        assert!(service.remove(moved.path.clone()).await?);
        assert!(!service.remove(moved.path).await?);
        Ok(())
    }
}
