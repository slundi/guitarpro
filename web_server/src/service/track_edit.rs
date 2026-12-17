//! The tracks of an open score's file moved (Roadmap-web 22.4): the view
//! order (13.2) written into the file, through the file edit pipeline
//! (`file_edit`). Each track keeps its notes, instrument and MIDI channel;
//! the user's data kept by track index follows it (22.1), and the view
//! order is cleared.
//!
//! Saving is off unless the server runs with `--allow-edit`.

use std::path::Path;
use std::sync::Arc;

use guitarpro::Song;
use guitarpro::edit::tracks::reorder_tracks;
use serde::{Deserialize, Serialize};

use super::error::ServiceError;
use super::file_edit::{self, Accepted, EditCheck, EditSaved, Edited, FileEdit};
use super::metadata::MetadataService;
use super::score_file::LoadedFile;

#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SaveOrder {
    /// The file's track indexes (0-based) in their new order, each once.
    pub order: Vec<usize>,
    /// The other tracks' changes the user agreed to, from a check.
    #[serde(default)]
    pub accept: Accepted,
}

/// What a reorder makes (in the check and the save).
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Reordered {
    /// As asked: the file's track indexes in their new order.
    pub order: Vec<usize>,
    /// The tracks' names in the new order.
    pub names: Vec<String>,
}

pub type ReorderSaved = EditSaved<Reordered>;

struct ReorderEdit {
    order: Vec<usize>,
}

fn names(song: &Song) -> Vec<String> {
    song.tracks
        .iter()
        .map(|track| track.name.trim().to_owned())
        .collect()
}

impl FileEdit for ReorderEdit {
    type Outcome = Reordered;

    fn apply(&self, song: &mut Song, _ext: &str) -> Result<Edited<Reordered>, ServiceError> {
        if self
            .order
            .iter()
            .enumerate()
            .all(|(at, &track)| at == track)
        {
            return Err(ServiceError::invalid(
                "Same order",
                "The tracks are in this order in the file already",
            ));
        }
        let remap = reorder_tracks(song, &self.order)
            .map_err(|err| ServiceError::invalid("Not an order of the tracks", err.to_string()))?;
        let outcome = Reordered {
            order: self.order.clone(),
            names: names(song),
        };
        Ok(Edited::moving(outcome, song, remap))
    }

    fn verify(&self, outcome: &Reordered, reread: &LoadedFile) -> Result<(), String> {
        let read = names(&reread.song);
        if read == outcome.names {
            Ok(())
        } else {
            Err(format!(
                "the tracks read back as {}, not {}",
                read.join(", "),
                outcome.names.join(", ")
            ))
        }
    }
}

/// What writing the order into the session's file would do, without
/// writing.
pub async fn check(
    metadata: &MetadataService,
    root: &Path,
    file: Arc<LoadedFile>,
    request: SaveOrder,
) -> Result<EditCheck<Reordered>, ServiceError> {
    let edit = ReorderEdit {
        order: request.order,
    };
    file_edit::check(metadata, root, file, edit).await
}

/// Write the order into the session's file, over it.
pub async fn save(
    metadata: &MetadataService,
    root: &Path,
    file: Arc<LoadedFile>,
    request: SaveOrder,
) -> Result<ReorderSaved, ServiceError> {
    let edit = ReorderEdit {
        order: request.order,
    };
    file_edit::save(metadata, root, file, request.accept, edit).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::file_edit::encode_as;
    use crate::service::metadata::MetadataResources;
    use crate::service::metadata::write::backup_path;
    use crate::service::musicbrainz::{MusicBrainzConfig, MusicBrainzService};
    use crate::service::score_file::load_file_from_disk;
    use crate::service::sessions::SessionStore;
    use crate::service::settings::SettingsService;
    use crate::store::userdata::UserLibrary;
    use guitarpro::analysis::notation::track_diff;
    use guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test")
            .join(name)
    }

    /// A copy of `name` in a temporary root, with a user database.
    struct Setup {
        _dir: tempfile::TempDir,
        root: PathBuf,
        path: PathBuf,
        file: Arc<LoadedFile>,
        userdata: Arc<UserLibrary>,
        metadata: MetadataService,
    }

    fn setup(name: &str) -> Result<Setup, Box<dyn std::error::Error>> {
        let file_name = Path::new(name)
            .file_name()
            .and_then(|file_name| file_name.to_str())
            .unwrap_or(name);
        setup_with(file_name, &std::fs::read(fixture(name))?)
    }

    /// Demo v5.gp5 (five tracks) written as a file of extension `ext`.
    fn setup_written(ext: &str) -> Result<Setup, Box<dyn std::error::Error>> {
        let mut song = load_file_from_disk(&fixture("Demo v5.gp5"))?.song;
        match ext {
            "gp3" => song.version.number = (3, 0, 0),
            "gp4" => song.version.number = (4, 0, 0),
            _ => {}
        }
        setup_with(&format!("demo.{ext}"), &encode_as(&song, ext)?)
    }

    fn setup_with(name: &str, bytes: &[u8]) -> Result<Setup, Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        let path = root.join(name);
        std::fs::write(&path, bytes)?;
        let file = Arc::new(load_file_from_disk(&path)?.with_source_path(path.clone()));
        let userdata = Arc::new(UserLibrary::open(&root.join("user.db"))?);
        let metadata = MetadataService::new(MetadataResources {
            allow_edit: true,
            root: root.clone(),
            sessions: Arc::new(SessionStore::default()),
            index: None,
            userdata: Some(Arc::clone(&userdata)),
            musicbrainz_db: None,
            musicbrainz: Arc::new(MusicBrainzService::new(
                None,
                None,
                None,
                root.clone(),
                MusicBrainzConfig::default(),
            )),
            settings: Arc::new(SettingsService::new(None)),
        });
        Ok(Setup {
            _dir: dir,
            root,
            path,
            file,
            userdata,
            metadata,
        })
    }

    /// The last track first, the others after it.
    fn last_first(count: usize) -> Vec<usize> {
        std::iter::once(count - 1).chain(0..count - 1).collect()
    }

    fn order(order: Vec<usize>) -> SaveOrder {
        SaveOrder {
            order,
            accept: Accepted::default(),
        }
    }

    /// Writes the file again as it is: what the format's writer loses
    /// anyway.
    struct Rewrite;

    impl FileEdit for Rewrite {
        type Outcome = ();
        fn apply(&self, song: &mut Song, _ext: &str) -> Result<Edited<()>, ServiceError> {
            Ok(Edited::keeping((), song.tracks.len(), song, &[]))
        }
    }

    /// Every format: the tracks read back in the new order, each with the
    /// notation it had (but what a plain rewrite of the file changes too).
    #[tokio::test]
    async fn each_format_writes_the_order() -> Result<(), Box<dyn std::error::Error>> {
        let written = ["gp3", "gp4", "gpx", "gp", "mscz"];
        let fixtures = [
            "edge_cases/gp3_int_chord_layout_diagram.gp3",
            "Demo v5.gp5",
            "all-percussion.gpx",
            "fret-diagram_2instruments.gp",
        ];
        let setups = written
            .iter()
            .map(|ext| (format!("demo.{ext}"), setup_written(ext)))
            .chain(
                fixtures
                    .iter()
                    .map(|name| ((*name).to_owned(), setup(name))),
            );
        for (name, setup) in setups {
            let setup = setup?;
            let count = setup.file.song.tracks.len();
            assert!(count >= 2, "{name}: {count} tracks");
            let wanted = last_first(count);
            let check = check(
                &setup.metadata,
                &setup.root,
                Arc::clone(&setup.file),
                order(wanted.clone()),
            )
            .await?;
            let plain = file_edit::check(
                &setup.metadata,
                &setup.root,
                Arc::clone(&setup.file),
                Rewrite,
            )
            .await?;
            assert_eq!(
                (&check.changed, check.timeline_changed),
                (&plain.changed, plain.timeline_changed),
                "{name}"
            );
            assert!(check.removed_data.is_empty());
            let lost: Vec<usize> = check.changed.iter().map(|change| change.track).collect();

            save(
                &setup.metadata,
                &setup.root,
                Arc::clone(&setup.file),
                SaveOrder {
                    order: wanted.clone(),
                    accept: Accepted {
                        tracks: lost.clone(),
                        timeline: check.timeline_changed,
                    },
                },
            )
            .await?;
            let reread = load_file_from_disk(&setup.path)?;
            let before = legacy_song_to_loaded_score(&setup.file.song).score;
            let after = &reread.score.score;
            for (new, &old) in wanted.iter().enumerate() {
                assert_eq!(
                    reread.song.tracks[new].name.trim(),
                    setup.file.song.tracks[old].name.trim(),
                    "{name}"
                );
                if lost.contains(&old) {
                    continue;
                }
                let diff = track_diff(&before, &before.tracks[old], after, &after.tracks[new]);
                assert!(diff.is_empty(), "{name}: track {old} → {new}: {diff:?}");
            }
        }
        Ok(())
    }

    #[tokio::test]
    async fn the_lyrics_track_follows_in_gp5() -> Result<(), Box<dyn std::error::Error>> {
        let setup = setup("Demo v5.gp5")?;
        let count = setup.file.song.tracks.len();
        let choice = usize::from(setup.file.song.lyrics.track_choice);
        let wanted = last_first(count);
        save(
            &setup.metadata,
            &setup.root,
            Arc::clone(&setup.file),
            order(wanted.clone()),
        )
        .await?;
        let reread = load_file_from_disk(&setup.path)?;
        let expected = match choice {
            0 => 0,
            choice => wanted
                .iter()
                .position(|&old| old == choice - 1)
                .map_or(0, |new| new + 1),
        };
        assert_eq!(usize::from(reread.song.lyrics.track_choice), expected);
        Ok(())
    }

    #[tokio::test]
    async fn the_user_s_data_follows_and_the_view_order_goes()
    -> Result<(), Box<dyn std::error::Error>> {
        let setup = setup("Demo v5.gp5")?;
        let path = setup.path.to_string_lossy().into_owned();
        let conn = setup.userdata.connect()?;
        conn.execute(
            "INSERT INTO licks (path, track, track_name, first_bar, last_bar, kind, added_at)
             VALUES (?1, 0, 'x', 0, 1, 'riff', 1)",
            [&path],
        )?;
        conn.execute(
            "INSERT INTO track_orders (path, tracks, updated_at) VALUES (?1, '[]', 1)",
            [&path],
        )?;
        let count = setup.file.song.tracks.len();
        let saved = save(
            &setup.metadata,
            &setup.root,
            Arc::clone(&setup.file),
            order(last_first(count)),
        )
        .await?;
        assert!(saved.backup && saved.dropped.is_empty(), "{saved:?}");
        assert!(backup_path(&setup.path).exists());
        let (track, name): (i64, String) = conn.query_row(
            "SELECT track, track_name FROM licks WHERE path = ?1",
            [&path],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(
            (track, name.as_str()),
            (1, setup.file.song.tracks[0].name.trim())
        );
        let orders: i64 =
            conn.query_row("SELECT COUNT(*) FROM track_orders", [], |row| row.get(0))?;
        assert_eq!(orders, 0);
        Ok(())
    }

    #[tokio::test]
    async fn an_order_that_changes_nothing_or_isn_t_one_is_refused()
    -> Result<(), Box<dyn std::error::Error>> {
        let setup = setup("Demo v5.gp5")?;
        let count = setup.file.song.tracks.len();
        let original = std::fs::read(&setup.path)?;
        for wanted in [
            (0..count).collect::<Vec<_>>(),
            vec![0],
            vec![1; count],
            (1..=count).collect(),
        ] {
            let result = save(
                &setup.metadata,
                &setup.root,
                Arc::clone(&setup.file),
                order(wanted.clone()),
            )
            .await;
            assert!(
                matches!(result, Err(ServiceError::Invalid { .. })),
                "{wanted:?}: {result:?}"
            );
        }
        assert_eq!(std::fs::read(&setup.path)?, original);
        Ok(())
    }

    /// Removes the file's last track (what 22.2 will do), to try the
    /// pipeline's remap with a removed track.
    struct DropLast;

    impl FileEdit for DropLast {
        type Outcome = ();
        fn apply(&self, song: &mut Song, _ext: &str) -> Result<Edited<()>, ServiceError> {
            let count = song.tracks.len();
            song.tracks.pop();
            let remap = (0..count)
                .map(|old| (old + 1 < count).then_some(old))
                .collect();
            Ok(Edited::moving((), song, remap))
        }
    }

    #[tokio::test]
    async fn a_removed_track_s_data_is_listed_then_deleted()
    -> Result<(), Box<dyn std::error::Error>> {
        let setup = setup("Demo v5.gp5")?;
        let path = setup.path.to_string_lossy().into_owned();
        let conn = setup.userdata.connect()?;
        // Percussions (4) has a lick and a star, Bass (3) a lick.
        conn.execute_batch(&format!(
            "INSERT INTO licks (path, track, track_name, first_bar, last_bar, kind, added_at)
                 VALUES ('{path}', 4, 'Percussions', 0, 1, 'riff', 1),
                        ('{path}', 3, 'Bass', 0, 1, 'riff', 1);
             INSERT INTO favorite_tracks (path, track, name, added_at)
                 VALUES ('{path}', 4, 'Percussions', 1);"
        ))?;
        let check = file_edit::check(
            &setup.metadata,
            &setup.root,
            Arc::clone(&setup.file),
            DropLast,
        )
        .await?;
        assert_eq!(check.removed_data.len(), 1, "{check:?}");
        let removed = &check.removed_data[0];
        assert_eq!(removed.name, "Percussions");
        assert_eq!(
            (
                removed.data.track,
                removed.data.licks,
                removed.data.favorite
            ),
            (4, 1, true)
        );
        let json = serde_json::to_value(&check)?;
        assert_eq!(json["removed_data"][0]["licks"], 1);

        let saved = file_edit::save(
            &setup.metadata,
            &setup.root,
            Arc::clone(&setup.file),
            Accepted::default(),
            DropLast,
        )
        .await?;
        assert_eq!((saved.dropped.licks, saved.dropped.favorite_tracks), (1, 1));
        let left: i64 = conn.query_row("SELECT COUNT(*) FROM licks", [], |row| row.get(0))?;
        assert_eq!(left, 1);
        Ok(())
    }
}
