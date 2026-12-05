//! MusicBrainz metadata (docs/Roadmap-musicbrainz.md). Phase 1: what the
//! database holds; the crawler, covers and the dump importer come next.

use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;

use super::blocking;
use crate::service::error::ServiceError;
use crate::store::musicbrainz::{self, Counts, MusicBrainzDb};

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct MusicBrainzStatus {
    /// `false` with `--no-musicbrainz`, or when its database couldn't be
    /// opened; the counts are then 0.
    pub enabled: bool,
    #[serde(flatten)]
    pub counts: Counts,
}

pub struct MusicBrainzService {
    db: Option<Arc<MusicBrainzDb>>,
    root: PathBuf,
}

impl MusicBrainzService {
    pub fn new(db: Option<Arc<MusicBrainzDb>>, root: PathBuf) -> Self {
        Self { db, root }
    }

    /// How full the database is (files counted under the root).
    pub async fn status(&self) -> Result<MusicBrainzStatus, ServiceError> {
        let Some(db) = self.db.clone() else {
            return Ok(MusicBrainzStatus {
                enabled: false,
                counts: Counts::default(),
            });
        };
        let root = self.root.clone();
        blocking(move || {
            Ok(MusicBrainzStatus {
                enabled: true,
                counts: musicbrainz::counts(&db.connect()?, &root)?,
            })
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn disabled_reports_nothing() -> Result<(), ServiceError> {
        let service = MusicBrainzService::new(None, PathBuf::from("/music"));
        let status = service.status().await?;
        assert!(!status.enabled);
        assert_eq!(status.counts, Counts::default());
        Ok(())
    }

    #[tokio::test]
    async fn enabled_counts_the_database() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let db = MusicBrainzDb::open(&dir.path().join("musicbrainz.db"))?;
        db.connect()?.execute(
            "INSERT INTO mb_artist (mbid, name, name_key, source, fetched_at) VALUES ('a', 'Queen', 'queen', 'api', 1)",
            [],
        )?;
        let service = MusicBrainzService::new(Some(Arc::new(db)), dir.path().to_path_buf());
        let status = service.status().await?;
        assert!(status.enabled);
        assert_eq!(status.counts.artists, 1);
        Ok(())
    }
}
