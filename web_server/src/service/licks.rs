//! Licks and riffs: bars of one track saved from the open score, listed in
//! the Files dialog, opened with those bars looped. Kept with the favorites
//! (same database, root and Find).

use std::path::Path;

use guitarpro::convert::abc::AbcOptions;
use serde::{Deserialize, Serialize};

use super::abc::{AbcText, abc_text};
use super::blocking;
use super::error::ServiceError;
use super::favorites::{
    Candidate, FavoritesService, favorite_info, find_candidates, index_details, info_from_song,
    path_text,
};
use super::paths::RootedPath;
use super::score_file::{load_file_from_disk, parse_song, read_score_file};
use super::tune_path;
use crate::store::index::store::{AlbumYear, fingerprints_under};
use crate::store::userdata::favorites::FavoriteInfo;
use crate::store::userdata::licks::{self, Lick, LickKind, LickPlace};
use crate::store::userdata::unix_millis;

/// Longest name kept, in characters.
pub const MAX_NAME_CHARS: usize = 120;

/// What saving a lick asks for.
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct NewLick {
    pub path: String,
    /// Track index in the score.
    pub track: u8,
    /// 0-based measure indexes, in either order.
    pub first_bar: u16,
    pub last_bar: u16,
    pub kind: LickKind,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct LickView {
    pub id: i64,
    pub path: String,
    pub kind: LickKind,
    /// `""` when the user gave none.
    pub name: String,
    pub track: u8,
    pub track_name: String,
    /// 0-based measure indexes.
    pub first_bar: u16,
    pub last_bar: u16,
    /// The score's.
    pub title: String,
    pub artist: Option<String>,
    /// The score's, from the library index when the file is in it.
    pub album: Option<String>,
    /// From the score's sure MusicBrainz match (set by the HTTP layer).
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
    /// Find can look for a moved file: a fingerprint and an index.
    pub can_find: bool,
}

/// `details`: the album from the index (empty when unknown).
fn lick_view(lick: Lick, has_index: bool, details: AlbumYear) -> LickView {
    LickView {
        exists: tune_path::exists(&lick.place.path),
        can_find: has_index && lick.fingerprint.is_some(),
        id: lick.id,
        kind: lick.kind,
        name: lick.name,
        track: lick.place.track,
        track_name: lick.place.track_name,
        first_bar: lick.place.first_bar,
        last_bar: lick.place.last_bar,
        path: lick.place.path,
        title: lick.title,
        artist: lick.artist,
        album: details.album,
        year: None,
        length_ms: None,
        mb_artist: None,
        mb_album: None,
        added_at: lick.added_at,
        cover: None,
    }
}

/// The trimmed name, `""` for none; refused when too long.
fn clean_name(name: Option<&str>) -> Result<String, ServiceError> {
    let name = name.unwrap_or_default().trim();
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(ServiceError::invalid(
            "Name too long",
            format!("At most {MAX_NAME_CHARS} characters"),
        ));
    }
    Ok(name.to_owned())
}

/// Read the score at `path` and check the track and bars are in it; where
/// the lick is, and what's recorded of the score. Call from blocking code.
fn locate(path: &Path, request: &NewLick) -> Result<(LickPlace, FavoriteInfo), ServiceError> {
    let (ext, bytes) = read_score_file(path)?;
    let song = parse_song(&ext, &bytes)?;
    let track = song.tracks.get(usize::from(request.track)).ok_or_else(|| {
        ServiceError::invalid(
            "No such track",
            format!(
                "Track {} of {}",
                usize::from(request.track) + 1,
                song.tracks.len()
            ),
        )
    })?;
    let (first_bar, last_bar) = if request.first_bar <= request.last_bar {
        (request.first_bar, request.last_bar)
    } else {
        (request.last_bar, request.first_bar)
    };
    let measures = song.measure_headers.len();
    if usize::from(last_bar) >= measures {
        return Err(ServiceError::invalid(
            "No such bar",
            format!("Bar {} of {measures}", usize::from(last_bar) + 1),
        ));
    }
    let place = LickPlace {
        path: path_text(path)?.to_owned(),
        track: request.track,
        track_name: track.name.trim().to_owned(),
        first_bar,
        last_bar,
    };
    Ok((place, info_from_song(path, &song)))
}

impl FavoritesService {
    /// The licks and riffs under the root, latest first.
    pub async fn licks(&self) -> Result<Vec<LickView>, ServiceError> {
        let userdata = self.userdata()?;
        let index = self.index.clone();
        let root = self.root.clone();
        blocking(move || {
            let listed: Vec<Lick> = licks::list(&userdata.connect()?)?
                .into_iter()
                .filter(|lick| Path::new(&lick.place.path).starts_with(&root))
                .collect();
            let paths: Vec<&str> = listed.iter().map(|lick| lick.place.path.as_str()).collect();
            let details = index_details(index.as_deref(), &paths);
            Ok(listed
                .into_iter()
                .map(|lick| {
                    let found = details.get(&lick.place.path).cloned().unwrap_or_default();
                    lick_view(lick, index.is_some(), found)
                })
                .collect())
        })
        .await
    }

    /// Save bars of a track of the score at `request.path` (under the root).
    pub async fn add_lick(&self, request: NewLick) -> Result<LickView, ServiceError> {
        let userdata = self.userdata()?;
        let path = RootedPath::score_file(&self.root, &request.path)?.into_path_buf();
        let name = clean_name(request.name.as_deref())?;
        let has_index = self.index.is_some();
        blocking(move || {
            let (place, info) = locate(&path, &request)?;
            let conn = userdata.connect()?;
            let id = licks::add(&conn, &place, request.kind, &name, &info, unix_millis())?;
            let stored = licks::get(&conn, id)?
                .ok_or_else(|| ServiceError::Internal("lick not stored".to_owned()))?;
            Ok(lick_view(stored, has_index, AlbumYear::default()))
        })
        .await
    }

    /// Forget a lick; whether there was one.
    pub async fn remove_lick(&self, id: i64) -> Result<bool, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || Ok(licks::remove(&userdata.connect()?, id)?)).await
    }

    /// The bars of the lick `id`, of its track, as ABC.
    pub async fn lick_abc(&self, id: i64) -> Result<AbcText, ServiceError> {
        let userdata = self.userdata()?;
        let root = self.root.clone();
        blocking(move || {
            let lick = licks::get(&userdata.connect()?, id)?
                .ok_or_else(|| ServiceError::NotFound("No such lick".to_owned()))?;
            let place = lick.place;
            let path = RootedPath::score_file(&root, &place.path)?.into_path_buf();
            let file = load_file_from_disk(&path)?;
            let options = AbcOptions {
                track: Some(usize::from(place.track)),
                bars: Some((usize::from(place.first_bar), usize::from(place.last_bar))),
            };
            abc_text(&file.score, &options)
        })
        .await
    }

    /// Where the file of the lick `id` may be now, if it moved.
    pub async fn find_lick(&self, id: i64) -> Result<Vec<Candidate>, ServiceError> {
        let userdata = self.userdata()?;
        let index = self.index.clone().ok_or_else(|| {
            ServiceError::Unavailable(
                "Find needs the library index, which is disabled (--no-index)".to_owned(),
            )
        })?;
        let root = self.root.clone();
        blocking(move || {
            let lick = licks::get(&userdata.connect()?, id)?
                .ok_or_else(|| ServiceError::NotFound("No such lick".to_owned()))?;
            let target = lick.fingerprint.ok_or_else(|| {
                ServiceError::invalid(
                    "Can't find this file",
                    "It couldn't be read when the lick was saved",
                )
            })?;
            let indexed = fingerprints_under(&index.connect()?, &root)?;
            Ok(find_candidates(&target, &lick.place.path, indexed))
        })
        .await
    }

    /// Make every lick of the file of lick `id` follow it to `raw_to`
    /// (under the root); how many moved.
    pub async fn move_licks(&self, id: i64, raw_to: &str) -> Result<usize, ServiceError> {
        let userdata = self.userdata()?;
        let to = RootedPath::score_file(&self.root, raw_to)?.into_path_buf();
        blocking(move || {
            let conn = userdata.connect()?;
            let lick = licks::get(&conn, id)?
                .ok_or_else(|| ServiceError::NotFound("No such lick".to_owned()))?;
            let info = favorite_info(&to);
            Ok(licks::relocate(
                &conn,
                &lick.place.path,
                path_text(&to)?,
                &info,
            )?)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::userdata::UserLibrary;
    use std::path::PathBuf;
    use std::sync::Arc;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test")
            .join(name)
    }

    struct Setup {
        _dir: tempfile::TempDir,
        root: PathBuf,
        service: FavoritesService,
    }

    fn setup() -> Result<Setup, Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?.join("root");
        std::fs::create_dir_all(&root)?;
        std::fs::copy(fixture("Demo v5.gp5"), root.join("demo.gp5"))?;
        let userdata = Arc::new(UserLibrary::open(&dir.path().join("library.db"))?);
        let service = FavoritesService::new(Some(userdata), None, root.clone());
        Ok(Setup {
            _dir: dir,
            root,
            service,
        })
    }

    fn request(root: &Path, track: u8, bars: (u16, u16)) -> NewLick {
        NewLick {
            path: root.join("demo.gp5").to_string_lossy().into_owned(),
            track,
            first_bar: bars.0,
            last_bar: bars.1,
            kind: LickKind::Riff,
            name: Some("  Main riff ".to_owned()),
        }
    }

    #[tokio::test]
    async fn save_list_and_remove_a_lick() -> Result<(), Box<dyn std::error::Error>> {
        let setup = setup()?;
        // Bars in either order are put in order.
        let saved = setup
            .service
            .add_lick(request(&setup.root, 2, (5, 2)))
            .await?;
        assert_eq!((saved.first_bar, saved.last_bar), (2, 5));
        assert_eq!(saved.track_name, "Melody");
        assert_eq!(
            (saved.kind, saved.name.as_str()),
            (LickKind::Riff, "Main riff")
        );
        assert!(!saved.title.is_empty());
        assert!(saved.exists && !saved.can_find, "{saved:?}");

        let listed = setup.service.licks().await?;
        assert_eq!(listed, std::slice::from_ref(&saved));
        assert!(setup.service.remove_lick(saved.id).await?);
        assert!(!setup.service.remove_lick(saved.id).await?);
        assert!(setup.service.licks().await?.is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn a_lick_must_fit_the_score() -> Result<(), Box<dyn std::error::Error>> {
        let setup = setup()?;
        let no_track = setup
            .service
            .add_lick(request(&setup.root, 9, (0, 0)))
            .await;
        assert!(
            matches!(&no_track, Err(ServiceError::Invalid { title, .. }) if title == "No such track"),
            "{no_track:?}"
        );
        let no_bar = setup
            .service
            .add_lick(request(&setup.root, 0, (0, u16::MAX)))
            .await;
        assert!(
            matches!(&no_bar, Err(ServiceError::Invalid { title, .. }) if title == "No such bar"),
            "{no_bar:?}"
        );
        let long_name = NewLick {
            name: Some("x".repeat(MAX_NAME_CHARS + 1)),
            ..request(&setup.root, 0, (0, 0))
        };
        assert!(matches!(
            setup.service.add_lick(long_name).await,
            Err(ServiceError::Invalid { .. })
        ));
        let outside = NewLick {
            path: fixture("Demo v5.gp5").to_string_lossy().into_owned(),
            ..request(&setup.root, 0, (0, 0))
        };
        assert!(matches!(
            setup.service.add_lick(outside).await,
            Err(ServiceError::OutsideRoot)
        ));
        Ok(())
    }

    #[tokio::test]
    async fn licks_follow_their_moved_file() -> Result<(), Box<dyn std::error::Error>> {
        let setup = setup()?;
        let first = setup
            .service
            .add_lick(request(&setup.root, 0, (0, 1)))
            .await?;
        setup
            .service
            .add_lick(request(&setup.root, 1, (3, 3)))
            .await?;
        // Find needs the index.
        assert!(matches!(
            setup.service.find_lick(first.id).await,
            Err(ServiceError::Unavailable(_))
        ));
        std::fs::rename(setup.root.join("demo.gp5"), setup.root.join("moved.gp5"))?;
        assert!(setup.service.licks().await?.iter().all(|lick| !lick.exists));
        let moved = setup
            .service
            .move_licks(first.id, &setup.root.join("moved.gp5").to_string_lossy())
            .await?;
        assert_eq!(moved, 2);
        let listed = setup.service.licks().await?;
        assert!(
            listed
                .iter()
                .all(|lick| lick.exists && lick.path.ends_with("moved.gp5"))
        );
        assert!(matches!(
            setup
                .service
                .move_licks(-1, &setup.root.join("moved.gp5").to_string_lossy())
                .await,
            Err(ServiceError::NotFound(_))
        ));
        Ok(())
    }

    #[tokio::test]
    async fn without_a_user_library_licks_are_unavailable() {
        let service = FavoritesService::new(None, None, "/".into());
        assert!(matches!(
            service.licks().await,
            Err(ServiceError::Unavailable(_))
        ));
        assert!(matches!(
            service.remove_lick(1).await,
            Err(ServiceError::Unavailable(_))
        ));
    }

    #[test]
    fn names_are_trimmed_and_capped() {
        assert_eq!(clean_name(None).ok().as_deref(), Some(""));
        assert_eq!(clean_name(Some("  Solo ")).ok().as_deref(), Some("Solo"));
        let longest = "é".repeat(MAX_NAME_CHARS);
        assert_eq!(clean_name(Some(&longest)).ok(), Some(longest.clone()));
        assert!(clean_name(Some(&format!("{longest}é"))).is_err());
    }

    #[tokio::test]
    async fn a_lick_is_written_as_abc() -> Result<(), Box<dyn std::error::Error>> {
        let setup = setup()?;
        let saved = setup
            .service
            .add_lick(request(&setup.root, 2, (2, 3)))
            .await?;
        let written = setup.service.lick_abc(saved.id).await?;
        // Two bars of the one track.
        assert!(!written.text.contains("\nV:"), "{}", written.text);
        let tunes = guitarpro::convert::abc::abc_to_loaded_score(&written.text)?;
        assert_eq!(
            tunes.first().map(|tune| tune.score.score.timeline.len()),
            Some(2)
        );
        assert!(matches!(
            setup.service.lick_abc(-1).await,
            Err(ServiceError::NotFound(_))
        ));
        Ok(())
    }
}
