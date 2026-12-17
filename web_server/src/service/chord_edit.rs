//! Chord symbols written into an open score's file (Roadmap-web 22.6),
//! through the file edit pipeline (`file_edit`): a track's chords removed
//! (22.6a), the detected ones saved in their place (22.6b), chords set or
//! removed by hand on beats (22.6c). One request carries the tracks to clear
//! and the beats to change; the beats are found by bar, voice and start in
//! the bar (`guitarpro::edit::chords`).
//!
//! The user's choices (2026-12-17): the detected chords replace the
//! track's own (the client clears the track and sets each); diagrams as
//! the overlay shows them (the client sends them); hand edits wait in the
//! tab and are saved together. MuseScore files are refused: our MuseScore
//! writer writes no chord symbols.
//!
//! Saving is off unless the server runs with `--allow-edit`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use guitarpro::Song;
use guitarpro::edit::chords::{
    BeatAt, ChordEditError, ChordSpec, Shape, build_chord, chord_at, chord_beats, clear_chords,
    prune_diagrams, set_chord,
};
use serde::{Deserialize, Serialize};

use super::error::ServiceError;
use super::file_edit::{self, Accepted, EditCheck, EditSaved, Edited, FileEdit};
use super::metadata::MetadataService;
use super::score_file::LoadedFile;

#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ChordsRequest {
    /// Tracks (0-based) whose chords all go first.
    #[serde(default)]
    pub clear: Vec<usize>,
    /// Then the beats to change, each once.
    #[serde(default)]
    pub changes: Vec<ChordChange>,
    /// The other tracks' changes the user agreed to, from a check.
    #[serde(default)]
    pub accept: Accepted,
}

/// A beat's chord set (`chord`) or removed (`null`).
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ChordChange {
    pub track: usize,
    /// 0-based.
    pub bar: usize,
    pub voice: usize,
    /// Where the beat starts in the bar, in MIDI ticks (960 a quarter).
    pub onset: u32,
    pub chord: Option<NewChord>,
}

#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct NewChord {
    /// "Dm/A".
    pub name: String,
    /// Name only when absent.
    #[serde(default)]
    pub diagram: Option<NewDiagram>,
}

/// Absolute frets from the highest string (`-1` not played) and the fret at
/// the diagram's top (1: the nut), as alphaTab draws them.
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct NewDiagram {
    pub frets: Vec<i8>,
    pub first_fret: u8,
}

/// What an edit does to one track's chords.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct TrackChords {
    pub track: usize,
    pub name: String,
    /// Chords written (new or replacing one).
    pub set: usize,
    /// Of those, with a diagram.
    pub diagrams: usize,
    /// The file's chords replaced by another on the same beat.
    pub replaced: usize,
    /// The file's chords taken off with none in their place.
    pub removed: usize,
}

/// What a chords edit makes (in the check and the save).
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct ChordsEdited {
    /// The tracks it touches, in the file's order.
    pub tracks: Vec<TrackChords>,
    /// For the read back: each touched track's chord names in order.
    #[serde(skip)]
    expected: BTreeMap<usize, Vec<String>>,
}

pub type ChordsSaved = EditSaved<ChordsEdited>;

struct ChordsEdit {
    request: ChordsRequest,
}

fn refused(err: ChordEditError) -> ServiceError {
    ServiceError::invalid("Can't write these chords", err.to_string())
}

/// A track's chord names, in order.
fn chord_names(song: &Song, track: usize) -> Vec<String> {
    song.tracks.get(track).map_or_else(Vec::new, |track| {
        chord_beats(track)
            .into_iter()
            .filter_map(|at| chord_at(track, at).map(|chord| chord.name.clone()))
            .collect()
    })
}

impl ChordsEdit {
    fn touched(&self) -> BTreeSet<usize> {
        self.request
            .clear
            .iter()
            .copied()
            .chain(self.request.changes.iter().map(|change| change.track))
            .collect()
    }

    fn check_request(&self, song: &Song, ext: &str) -> Result<(), ServiceError> {
        if ext == "mscz" {
            return Err(ServiceError::invalid(
                "Chords can't be saved in this file",
                "MuseScore files are written without chord symbols",
            ));
        }
        if self.touched().is_empty() {
            return Err(ServiceError::invalid(
                "No chords to write",
                "Nothing changes",
            ));
        }
        let mut seen = BTreeSet::new();
        for change in &self.request.changes {
            let at = (change.track, change.bar, change.voice, change.onset);
            if !seen.insert(at) {
                return Err(ServiceError::invalid(
                    "Can't write these chords",
                    format!(
                        "bar {}, voice {} of track {} is changed twice",
                        change.bar + 1,
                        change.voice + 1,
                        change.track + 1
                    ),
                ));
            }
        }
        for &track in &self.touched() {
            match song.tracks.get(track) {
                None => return Err(refused(ChordEditError::NoTrack(track))),
                Some(found) if found.percussion_track => {
                    return Err(refused(ChordEditError::Percussion(track)));
                }
                Some(_) => {}
            }
        }
        Ok(())
    }
}

impl FileEdit for ChordsEdit {
    type Outcome = ChordsEdited;

    fn apply(&self, song: &mut Song, ext: &str) -> Result<Edited<ChordsEdited>, ServiceError> {
        self.check_request(song, ext)?;
        let touched = self.touched();
        let before: BTreeMap<usize, BTreeSet<BeatAt>> = touched
            .iter()
            .map(|&track| {
                (
                    track,
                    chord_beats(&song.tracks[track]).into_iter().collect(),
                )
            })
            .collect();
        for &track in &self.request.clear {
            clear_chords(song, track).map_err(refused)?;
        }
        let mut set: BTreeMap<usize, BTreeSet<BeatAt>> = BTreeMap::new();
        let mut diagrams: BTreeMap<usize, usize> = BTreeMap::new();
        for change in &self.request.changes {
            let at = BeatAt {
                bar: change.bar,
                voice: change.voice,
                onset: change.onset,
            };
            let chord = match &change.chord {
                Some(new) => {
                    let spec = ChordSpec::parse(&new.name).map_err(refused)?;
                    let shape = new.diagram.as_ref().map(|diagram| Shape {
                        frets: diagram.frets.clone(),
                        first_fret: diagram.first_fret,
                    });
                    let chord = build_chord(&spec, &song.tracks[change.track], shape.as_ref())
                        .map_err(refused)?;
                    set.entry(change.track).or_default().insert(at);
                    *diagrams.entry(change.track).or_default() += usize::from(shape.is_some());
                    Some(chord)
                }
                None => None,
            };
            set_chord(song, change.track, at, chord).map_err(refused)?;
        }
        let mut tracks = Vec::with_capacity(touched.len());
        let mut expected = BTreeMap::new();
        for &track in &touched {
            prune_diagrams(&mut song.tracks[track]);
            let after: BTreeSet<BeatAt> = chord_beats(&song.tracks[track]).into_iter().collect();
            let had = &before[&track];
            let written = set.remove(&track).unwrap_or_default();
            tracks.push(TrackChords {
                track,
                name: song.tracks[track].name.trim().to_owned(),
                set: written.len(),
                diagrams: diagrams.get(&track).copied().unwrap_or(0),
                replaced: had.intersection(&written).count(),
                removed: had.difference(&after).count(),
            });
            expected.insert(track, chord_names(song, track));
        }
        let changed: Vec<usize> = touched.into_iter().collect();
        let outcome = ChordsEdited { tracks, expected };
        Ok(Edited::keeping(outcome, song.tracks.len(), song, &changed))
    }

    fn verify(&self, outcome: &ChordsEdited, reread: &LoadedFile) -> Result<(), String> {
        for (&track, names) in &outcome.expected {
            let read = chord_names(&reread.song, track);
            if &read != names {
                return Err(format!(
                    "track {} read back with the chords {}, not {}",
                    track + 1,
                    read.join(" "),
                    names.join(" ")
                ));
            }
        }
        Ok(())
    }
}

/// What writing the chords into the session's file would do, without
/// writing.
pub async fn check(
    metadata: &MetadataService,
    root: &Path,
    file: Arc<LoadedFile>,
    request: ChordsRequest,
) -> Result<EditCheck<ChordsEdited>, ServiceError> {
    file_edit::check(metadata, root, file, ChordsEdit { request }).await
}

/// Write the chords into the session's file, over it.
pub async fn save(
    metadata: &MetadataService,
    root: &Path,
    file: Arc<LoadedFile>,
    request: ChordsRequest,
) -> Result<ChordsSaved, ServiceError> {
    let accept = request.accept.clone();
    file_edit::save(metadata, root, file, accept, ChordsEdit { request }).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::edit_fixtures::{TestResult, setup, setup_written};
    use crate::service::score_file::load_file_from_disk;

    /// `Demo v5.gp5`: drums on track 5.
    const RHYTHM: usize = 0;
    const DRUMS: usize = 4;

    /// The first beat of voice 1 of bar `bar`.
    fn bar_start(bar: usize) -> BeatAt {
        BeatAt {
            bar,
            voice: 0,
            onset: 0,
        }
    }

    fn change(track: usize, at: BeatAt, chord: Option<(&str, Option<Vec<i8>>)>) -> ChordChange {
        ChordChange {
            track,
            bar: at.bar,
            voice: at.voice,
            onset: at.onset,
            chord: chord.map(|(name, frets)| NewChord {
                name: name.to_owned(),
                diagram: frets.map(|frets| NewDiagram {
                    frets,
                    first_fret: 1,
                }),
            }),
        }
    }

    fn agreed<T>(check: &EditCheck<T>) -> Accepted {
        Accepted {
            tracks: check.changed.iter().map(|change| change.track).collect(),
            timeline: check.timeline_changed,
        }
    }

    fn is_invalid<T: std::fmt::Debug>(result: Result<T, ServiceError>) -> bool {
        matches!(result, Err(ServiceError::Invalid { .. }))
    }

    #[tokio::test]
    async fn each_format_replaces_a_track_s_chords() -> TestResult {
        for ext in ["gp3", "gp4", "gp5", "gpx", "gp"] {
            let setup = setup_written(ext)?;
            let file = || Arc::clone(&setup.file);
            let song = &setup.file.song;
            let had = chord_beats(&song.tracks[RHYTHM]).len();
            let first = bar_start(0);
            let second = bar_start(1);
            let request = ChordsRequest {
                clear: vec![RHYTHM],
                changes: vec![
                    change(
                        RHYTHM,
                        first,
                        Some(("C5", Some(vec![-1, -1, -1, 5, 3, -1]))),
                    ),
                    change(RHYTHM, second, Some(("Bb/D", None))),
                ],
                accept: Accepted::default(),
            };
            let checked = check(&setup.metadata, &setup.root, file(), request.clone()).await?;
            let [track] = checked.outcome.tracks.as_slice() else {
                return Err(format!("{ext}: {:?}", checked.outcome.tracks).into());
            };
            assert_eq!(
                (track.track, track.set, track.diagrams),
                (RHYTHM, 2, 1),
                "{ext}"
            );
            assert_eq!(track.replaced + track.removed, had, "{ext}: {track:?}");
            let accept = agreed(&checked);
            let saved = save(
                &setup.metadata,
                &setup.root,
                file(),
                ChordsRequest { accept, ..request },
            )
            .await?;
            assert_eq!(saved.outcome.tracks, checked.outcome.tracks, "{ext}");
            let reread = load_file_from_disk(&setup.path)?;
            assert_eq!(chord_names(&reread.song, RHYTHM), ["C5", "Bb/D"], "{ext}");
            let chord = chord_at(&reread.song.tracks[RHYTHM], first).ok_or("no chord")?;
            assert_eq!(chord.first_fret, Some(1), "{ext}");
        }
        Ok(())
    }

    #[tokio::test]
    async fn a_track_s_chords_removed() -> TestResult {
        for name in ["Chords.gp5", "fret-diagram.gpx"] {
            let setup = setup(name)?;
            let had = chord_beats(&setup.file.song.tracks[0]).len();
            assert!(had > 0, "{name}");
            let request = ChordsRequest {
                clear: vec![0],
                changes: Vec::new(),
                accept: Accepted::default(),
            };
            let checked = check(
                &setup.metadata,
                &setup.root,
                Arc::clone(&setup.file),
                request.clone(),
            )
            .await?;
            assert_eq!(checked.outcome.tracks[0].removed, had, "{name}");
            let accept = agreed(&checked);
            save(
                &setup.metadata,
                &setup.root,
                Arc::clone(&setup.file),
                ChordsRequest { accept, ..request },
            )
            .await?;
            let reread = load_file_from_disk(&setup.path)?;
            assert!(chord_beats(&reread.song.tracks[0]).is_empty(), "{name}");
            assert!(reread.song.tracks[0].gpif_diagrams.is_empty(), "{name}");
        }
        Ok(())
    }

    #[tokio::test]
    async fn hand_edits_set_and_remove_beats() -> TestResult {
        let setup = setup("Chords.gp5")?;
        let song = &setup.file.song;
        let chords = chord_beats(&song.tracks[0]);
        let names = chord_names(song, 0);
        let request = ChordsRequest {
            clear: Vec::new(),
            changes: vec![
                change(0, chords[0], None),
                change(0, chords[1], Some(("Em", Some(vec![0, 0, 0, 2, 2, 0])))),
            ],
            accept: Accepted::default(),
        };
        let checked = check(
            &setup.metadata,
            &setup.root,
            Arc::clone(&setup.file),
            request.clone(),
        )
        .await?;
        let track = &checked.outcome.tracks[0];
        assert_eq!((track.set, track.replaced, track.removed), (1, 1, 1));
        let accept = agreed(&checked);
        save(
            &setup.metadata,
            &setup.root,
            Arc::clone(&setup.file),
            ChordsRequest { accept, ..request },
        )
        .await?;
        let reread = load_file_from_disk(&setup.path)?;
        let mut expected = names[1..].to_vec();
        expected[0] = "Em".to_owned();
        assert_eq!(chord_names(&reread.song, 0), expected);
        Ok(())
    }

    #[tokio::test]
    async fn refusals() -> TestResult {
        let setup = setup("Demo v5.gp5")?;
        let (metadata, root) = (&setup.metadata, &setup.root);
        let first = bar_start(0);
        let nowhere = BeatAt { onset: 7, ..first };
        let requests = [
            (Vec::new(), Vec::new()),
            (vec![DRUMS], Vec::new()),
            (vec![9], Vec::new()),
            (Vec::new(), vec![change(RHYTHM, first, Some(("Hm", None)))]),
            (Vec::new(), vec![change(RHYTHM, nowhere, None)]),
            (
                Vec::new(),
                vec![change(RHYTHM, first, Some(("C", Some(vec![0; 7]))))],
            ),
            (
                Vec::new(),
                vec![
                    change(RHYTHM, first, None),
                    change(RHYTHM, first, Some(("C", None))),
                ],
            ),
        ];
        for (clear, changes) in requests {
            let what = format!("{clear:?} {changes:?}");
            let request = ChordsRequest {
                clear,
                changes,
                accept: Accepted::default(),
            };
            let result = check(metadata, root, Arc::clone(&setup.file), request).await;
            assert!(is_invalid(result), "{what}");
        }
        let mscz = setup_written("mscz")?;
        let request = ChordsRequest {
            clear: vec![RHYTHM],
            changes: Vec::new(),
            accept: Accepted::default(),
        };
        let result = check(&mscz.metadata, &mscz.root, Arc::clone(&mscz.file), request).await;
        assert!(is_invalid(result));
        Ok(())
    }
}
