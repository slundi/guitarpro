//! The tracks of an open score's file moved or removed, through the file
//! edit pipeline (`file_edit`): the view order (13.2) written into the file
//! (Roadmap-web 22.4), tracks removed from it (22.2). Each track kept keeps
//! its notes, instrument and MIDI channel; the user's data kept by track
//! index follows it, a removed track's is deleted (22.1), and the view order
//! is cleared.
//!
//! Saving is off unless the server runs with `--allow-edit`.

use std::path::Path;
use std::sync::Arc;

use guitarpro::Song;
use guitarpro::edit::tracks::{remove_tracks, reorder_tracks};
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

/// The song read back has the tracks `expected` names, in that order.
fn same_names(song: &Song, expected: &[String]) -> Result<(), String> {
    let read = names(song);
    if read == expected {
        Ok(())
    } else {
        Err(format!(
            "the tracks read back as {}, not {}",
            read.join(", "),
            expected.join(", ")
        ))
    }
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
        same_names(&reread.song, &outcome.names)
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

#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RemoveRequest {
    /// The file's track indexes (0-based) to remove, each once; never all.
    pub tracks: Vec<usize>,
    /// The other tracks' changes the user agreed to, from a check.
    #[serde(default)]
    pub accept: Accepted,
}

/// What a removal makes (in the check and the save).
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Removed {
    /// As asked, in the file's order.
    pub tracks: Vec<usize>,
    /// The removed tracks' names, in the file's order.
    pub removed_names: Vec<String>,
    /// The names of the tracks left.
    pub names: Vec<String>,
    /// The file's GP3–5 lyrics were on a removed track: they go too.
    pub lyrics_dropped: bool,
    /// GP3–5 tempo changes on removed tracks' beats, moved onto kept
    /// tracks (named), so the song keeps its tempos.
    pub tempos_moved: usize,
    pub tempo_tracks: Vec<String>,
    /// Those no kept track had a beat for.
    pub tempos_lost: usize,
}

pub type RemoveSaved = EditSaved<Removed>;

struct RemoveEdit {
    tracks: Vec<usize>,
}

impl FileEdit for RemoveEdit {
    type Outcome = Removed;

    fn apply(&self, song: &mut Song, _ext: &str) -> Result<Edited<Removed>, ServiceError> {
        let before = names(song);
        let done = remove_tracks(song, &self.tracks)
            .map_err(|err| ServiceError::invalid("Can't remove these tracks", err.to_string()))?;
        let mut tracks = self.tracks.clone();
        tracks.sort_unstable();
        let outcome = Removed {
            removed_names: tracks
                .iter()
                .map(|&track| before.get(track).cloned().unwrap_or_default())
                .collect(),
            tracks,
            names: names(song),
            lyrics_dropped: done.lyrics_dropped,
            tempos_moved: done.tempos_moved,
            tempo_tracks: done
                .tempo_tracks
                .iter()
                .map(|&track| names(song).get(track).cloned().unwrap_or_default())
                .collect(),
            tempos_lost: done.tempos_lost,
        };
        Ok(Edited::moving(outcome, song, done.remap))
    }

    fn verify(&self, outcome: &Removed, reread: &LoadedFile) -> Result<(), String> {
        same_names(&reread.song, &outcome.names)
    }
}

/// What removing tracks from the session's file would do, without writing.
pub async fn check_remove(
    metadata: &MetadataService,
    root: &Path,
    file: Arc<LoadedFile>,
    request: RemoveRequest,
) -> Result<EditCheck<Removed>, ServiceError> {
    let edit = RemoveEdit {
        tracks: request.tracks,
    };
    file_edit::check(metadata, root, file, edit).await
}

/// Remove tracks from the session's file, written over it.
pub async fn save_remove(
    metadata: &MetadataService,
    root: &Path,
    file: Arc<LoadedFile>,
    request: RemoveRequest,
) -> Result<RemoveSaved, ServiceError> {
    let edit = RemoveEdit {
        tracks: request.tracks,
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

    fn removing(tracks: Vec<usize>, accept: Accepted) -> RemoveRequest {
        RemoveRequest { tracks, accept }
    }

    /// Every format: the bass (or a track) removed, the others read back
    /// with their notation (but what a plain rewrite changes too).
    #[tokio::test]
    async fn each_format_removes_a_track() -> Result<(), Box<dyn std::error::Error>> {
        let written = ["gp3", "gp4", "gp5", "gpx", "gp", "mscz"];
        let fixtures = [
            ("edge_cases/gp3_int_chord_layout_diagram.gp3", 3),
            ("all-percussion.gpx", 5),
            ("fret-diagram_2instruments.gp", 0),
        ];
        // Demo v5's bass is its fourth track.
        let setups = written
            .iter()
            .map(|ext| (format!("demo.{ext}"), 3, setup_written(ext)))
            .chain(
                fixtures
                    .iter()
                    .map(|(name, track)| ((*name).to_owned(), *track, setup(name))),
            );
        for (name, gone, setup) in setups {
            let setup = setup?;
            let count = setup.file.song.tracks.len();
            let check = check_remove(
                &setup.metadata,
                &setup.root,
                Arc::clone(&setup.file),
                removing(vec![gone], Accepted::default()),
            )
            .await?;
            let plain = file_edit::check(
                &setup.metadata,
                &setup.root,
                Arc::clone(&setup.file),
                Rewrite,
            )
            .await?;
            let plain_changed: Vec<_> = plain
                .changed
                .iter()
                .filter(|change| change.track != gone)
                .collect();
            assert_eq!(
                (
                    check.changed.iter().collect::<Vec<_>>(),
                    check.timeline_changed
                ),
                (plain_changed, plain.timeline_changed),
                "{name}: {:?}",
                check.outcome
            );
            assert_eq!(check.outcome.tracks, [gone]);
            assert_eq!(
                check.outcome.removed_names,
                [setup.file.song.tracks[gone].name.trim()]
            );
            let lost: Vec<usize> = check.changed.iter().map(|change| change.track).collect();

            let saved = save_remove(
                &setup.metadata,
                &setup.root,
                Arc::clone(&setup.file),
                removing(
                    vec![gone],
                    Accepted {
                        tracks: lost.clone(),
                        timeline: check.timeline_changed,
                    },
                ),
            )
            .await?;
            let reread = load_file_from_disk(&setup.path)?;
            assert_eq!(reread.song.tracks.len(), count - 1, "{name}");
            assert_eq!(names(&reread.song), saved.outcome.names, "{name}");
            let before = legacy_song_to_loaded_score(&setup.file.song).score;
            let after = &reread.score.score;
            let kept = (0..count).filter(|&old| old != gone);
            for (new, old) in kept.enumerate() {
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
    async fn the_gp5_lyrics_go_with_their_track() -> Result<(), Box<dyn std::error::Error>> {
        let mut song = load_file_from_disk(&fixture("Demo v5.gp5"))?.song;
        // On the melody (third track).
        song.lyrics.track_choice = 3;
        song.lyrics.lines = vec![(0, 1, "Hel-lo world".to_owned())];
        let setup = setup_with("lyrics.gp5", &encode_as(&song, "gp5")?)?;
        assert_eq!(setup.file.song.lyrics.track_choice, 3);

        // Before it: they follow it.
        let check = check_remove(
            &setup.metadata,
            &setup.root,
            Arc::clone(&setup.file),
            removing(vec![0], Accepted::default()),
        )
        .await?;
        assert!(!check.outcome.lyrics_dropped);

        // Itself: they go.
        let check = check_remove(
            &setup.metadata,
            &setup.root,
            Arc::clone(&setup.file),
            removing(vec![2], Accepted::default()),
        )
        .await?;
        assert!(check.outcome.lyrics_dropped);
        let accept = Accepted {
            tracks: check.changed.iter().map(|change| change.track).collect(),
            timeline: check.timeline_changed,
        };
        save_remove(
            &setup.metadata,
            &setup.root,
            Arc::clone(&setup.file),
            removing(vec![2], accept),
        )
        .await?;
        let reread = load_file_from_disk(&setup.path)?;
        assert!(
            reread
                .song
                .lyrics
                .lines
                .iter()
                .all(|(_, _, text)| text.trim().is_empty()),
            "{:?}",
            reread.song.lyrics
        );
        Ok(())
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
        // Solo Guitar (1) and Percussions (4) removed: the bass moves to 2.
        let check = check_remove(
            &setup.metadata,
            &setup.root,
            Arc::clone(&setup.file),
            removing(vec![4, 1], Accepted::default()),
        )
        .await?;
        assert_eq!(check.outcome.tracks, [1, 4]);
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

        let saved = save_remove(
            &setup.metadata,
            &setup.root,
            Arc::clone(&setup.file),
            removing(vec![4, 1], Accepted::default()),
        )
        .await?;
        assert_eq!((saved.dropped.licks, saved.dropped.favorite_tracks), (1, 1));
        let (track, name): (i64, String) = conn.query_row(
            "SELECT track, track_name FROM licks WHERE path = ?1",
            [&path],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!((track, name.as_str()), (2, "Bass"));
        Ok(())
    }

    #[tokio::test]
    async fn every_track_or_none_is_refused() -> Result<(), Box<dyn std::error::Error>> {
        let setup = setup("fret-diagram_2instruments.gp")?;
        for tracks in [vec![], vec![0, 1], vec![2], vec![0, 0]] {
            let result = check_remove(
                &setup.metadata,
                &setup.root,
                Arc::clone(&setup.file),
                removing(tracks.clone(), Accepted::default()),
            )
            .await;
            assert!(
                matches!(result, Err(ServiceError::Invalid { .. })),
                "{tracks:?}: {result:?}"
            );
        }
        Ok(())
    }

    /// "Pad 2" holds a tempo change in bar 112, where no other track plays:
    /// it can't be kept, which the check tells (and the timeline changes).
    #[tokio::test]
    async fn a_tempo_change_no_kept_track_can_hold_is_told()
    -> Result<(), Box<dyn std::error::Error>> {
        let setup = setup("edge_cases/gp3_int_chord_layout_diagram.gp3")?;
        let check = check_remove(
            &setup.metadata,
            &setup.root,
            Arc::clone(&setup.file),
            removing(vec![1], Accepted::default()),
        )
        .await?;
        assert_eq!(
            (check.outcome.tempos_moved, check.outcome.tempos_lost),
            (0, 1)
        );
        assert!(check.timeline_changed);
        Ok(())
    }

    /// A tempo change on the drums' beat, the drums removed: the file keeps
    /// the tempo (on another track's beat), so the bars don't change.
    #[tokio::test]
    async fn a_removed_track_s_tempo_change_stays_in_the_file()
    -> Result<(), Box<dyn std::error::Error>> {
        use guitarpro::model::legacy::mix_table::{MixTableChange, MixTableItem};
        let mut song = load_file_from_disk(&fixture("Demo v5.gp5"))?.song;
        let beat = song.tracks[4].measures[9]
            .voices
            .iter_mut()
            .flat_map(|voice| voice.beats.iter_mut())
            .next()
            .ok_or("no beat")?;
        beat.effect.mix_table_change = Some(MixTableChange {
            tempo: Some(MixTableItem {
                value: 120,
                ..MixTableItem::default()
            }),
            hide_tempo: false,
            ..MixTableChange::default()
        });
        let setup = setup_with("tempo.gp5", &encode_as(&song, "gp5")?)?;
        let check = check_remove(
            &setup.metadata,
            &setup.root,
            Arc::clone(&setup.file),
            removing(vec![4], Accepted::default()),
        )
        .await?;
        assert_eq!(
            (check.outcome.tempos_moved, check.outcome.tempos_lost),
            (1, 0)
        );
        assert_eq!(check.outcome.tempo_tracks, ["Rhythm Guitar"]);
        assert!(
            !check.timeline_changed && check.changed.is_empty(),
            "{check:?}"
        );
        Ok(())
    }
}
