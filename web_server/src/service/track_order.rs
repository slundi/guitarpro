//! The order a score's tracks are shown in (Part 13.2): view only — the
//! file keeps its own — kept per file in the user database, so the score
//! opens in that order everywhere. Each track is kept by index and name, to
//! be found again if the file's tracks were reordered (by the client).

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::blocking;
use super::favorites::path_text;
use super::paths::RootedPath;
use super::score_file::{parse_song, read_score_file};
use crate::service::error::ServiceError;
use crate::store::userdata::track_orders;
use crate::store::userdata::{UserLibrary, unix_millis};

const MAX_NAME_CHARS: usize = 200;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct OrderedTrack {
    /// The track's index in the file.
    pub index: u8,
    /// Its name when ordered.
    #[serde(default)]
    pub name: String,
}

fn invalid(detail: impl Into<String>) -> ServiceError {
    ServiceError::invalid("Invalid track order", detail)
}

/// `tracks` checked against a score of `count` tracks: each index there
/// and once, names trimmed.
pub fn checked_order(
    tracks: Vec<OrderedTrack>,
    count: usize,
) -> Result<Vec<OrderedTrack>, ServiceError> {
    if tracks.is_empty() {
        return Err(invalid("No tracks"));
    }
    let mut seen = HashSet::new();
    tracks
        .into_iter()
        .map(|track| {
            if usize::from(track.index) >= count {
                return Err(invalid(format!(
                    "Track {} of {count}",
                    usize::from(track.index) + 1
                )));
            }
            if !seen.insert(track.index) {
                return Err(invalid(format!(
                    "Track {} is listed twice",
                    usize::from(track.index) + 1
                )));
            }
            let name: String = track.name.trim().chars().take(MAX_NAME_CHARS).collect();
            Ok(OrderedTrack {
                index: track.index,
                name,
            })
        })
        .collect()
}

pub struct TrackOrderService {
    userdata: Option<Arc<UserLibrary>>,
    root: PathBuf,
}

impl TrackOrderService {
    pub fn new(userdata: Option<Arc<UserLibrary>>, root: PathBuf) -> Self {
        Self { userdata, root }
    }

    fn userdata(&self) -> Result<Arc<UserLibrary>, ServiceError> {
        self.userdata.clone().ok_or_else(|| {
            ServiceError::Unavailable(
                "Track orders are unavailable (the user database couldn't be opened)".to_owned(),
            )
        })
    }

    /// The order kept for the score at `raw_path`, if any (an unreadable
    /// one counts as none).
    pub async fn get(&self, raw_path: &str) -> Result<Option<Vec<OrderedTrack>>, ServiceError> {
        let userdata = self.userdata()?;
        let path = RootedPath::score_file(&self.root, raw_path)?.into_path_buf();
        blocking(move || {
            let stored = track_orders::get(&userdata.connect()?, path_text(&path)?)?;
            Ok(stored.and_then(|json| serde_json::from_str(&json).ok()))
        })
        .await
    }

    /// Keep `tracks` as the order of the score at `raw_path` (checked
    /// against the file); the order kept.
    pub async fn set(
        &self,
        raw_path: &str,
        tracks: Vec<OrderedTrack>,
    ) -> Result<Vec<OrderedTrack>, ServiceError> {
        let userdata = self.userdata()?;
        let path = RootedPath::score_file(&self.root, raw_path)?.into_path_buf();
        blocking(move || {
            let (ext, bytes) = read_score_file(&path)?;
            let count = parse_song(&ext, &bytes)?.tracks.len();
            let tracks = checked_order(tracks, count)?;
            let json = serde_json::to_string(&tracks)
                .map_err(|err| ServiceError::Internal(err.to_string()))?;
            track_orders::set(
                &userdata.connect()?,
                path_text(&path)?,
                &json,
                unix_millis(),
            )?;
            Ok(tracks)
        })
        .await
    }

    /// Back to the file's order; whether there was another.
    pub async fn reset(&self, raw_path: &str) -> Result<bool, ServiceError> {
        let userdata = self.userdata()?;
        let path = RootedPath::score_file(&self.root, raw_path)?.into_path_buf();
        blocking(move || {
            Ok(track_orders::remove(
                &userdata.connect()?,
                path_text(&path)?,
            )?)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn ordered(index: u8, name: &str) -> OrderedTrack {
        OrderedTrack {
            index,
            name: name.to_owned(),
        }
    }

    #[test]
    fn orders_are_checked_against_the_score() -> Result<(), ServiceError> {
        let kept = checked_order(vec![ordered(2, " Bass "), ordered(0, "Lead")], 3)?;
        assert_eq!(kept, [ordered(2, "Bass"), ordered(0, "Lead")]);
        assert!(checked_order(vec![], 3).is_err());
        assert!(checked_order(vec![ordered(3, "X")], 3).is_err());
        assert!(checked_order(vec![ordered(1, "A"), ordered(1, "B")], 3).is_err());
        Ok(())
    }

    #[tokio::test]
    async fn set_get_reset() -> Result<(), ServiceError> {
        let dir = tempfile::tempdir().map_err(|err| ServiceError::Internal(err.to_string()))?;
        let root = dir
            .path()
            .canonicalize()
            .map_err(|err| ServiceError::Internal(err.to_string()))?;
        let score = root.join("demo.gp5");
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5"),
            &score,
        )
        .map_err(|err| ServiceError::Internal(err.to_string()))?;
        let library = UserLibrary::open(&root.join("library.db"))?;
        let service = TrackOrderService::new(Some(Arc::new(library)), root);
        let text = score.to_string_lossy().into_owned();
        assert_eq!(service.get(&text).await?, None);
        let kept = service
            .set(&text, vec![ordered(1, "Solo"), ordered(0, "Rhythm")])
            .await?;
        assert_eq!(service.get(&text).await?, Some(kept));
        assert!(service.set(&text, vec![ordered(200, "X")]).await.is_err());
        assert!(service.reset(&text).await?);
        assert!(!service.reset(&text).await?);
        assert_eq!(service.get(&text).await?, None);
        assert!(service.get("/etc/passwd").await.is_err());
        let without = TrackOrderService::new(None, PathBuf::from("/"));
        assert!(matches!(
            without.get(&text).await,
            Err(ServiceError::Unavailable(_))
        ));
        Ok(())
    }
}
