//! The web editor's note edits written into an open score's file
//! (docs/Roadmap-editor.md, phase 3), through the file edit pipeline
//! (`file_edit`): the operations the viewer previewed are applied to the
//! song (`guitarpro::edit::notes`), the edited bars are read back as
//! written, and what else the rewrite changes is shown before saving.
//!
//! Saving is off unless the server runs with `--allow-edit`.

use std::path::Path;
use std::sync::Arc;

use guitarpro::Song;
use guitarpro::edit::notes::{
    Op, Target, apply_ops, bar_marks, bar_notation, write_out_bar_repeats,
};
use serde::{Deserialize, Serialize};

use super::error::ServiceError;
use super::file_edit::{self, Accepted, BarRange, EditCheck, EditSaved, Edited, FileEdit};
use super::metadata::MetadataService;
use super::score_file::LoadedFile;

#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct NotesRequest {
    /// The editor's operations, in the order made.
    pub ops: Vec<Op>,
    /// The changes beyond the edit the user agreed to, from a check.
    #[serde(default)]
    pub accept: Accepted,
}

/// The bars an edit writes in one track.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct TrackNotes {
    pub track: usize,
    pub name: String,
    pub bars: Vec<BarRange>,
}

/// A bar as it must read back.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ExpectedBar {
    track: usize,
    bar: usize,
    voices: Vec<Vec<String>>,
    /// Its repeat signs.
    marks: String,
}

/// What a note edit makes (in the check and the save).
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct NotesEdited {
    /// The tracks it touches, in the file's order.
    pub tracks: Vec<TrackNotes>,
    /// Bar repeat signs became the bars they repeat: the format has none.
    pub written_out: bool,
    #[serde(skip)]
    expected: Vec<ExpectedBar>,
}

pub type NotesSaved = EditSaved<NotesEdited>;

struct NotesEdit {
    ops: Vec<Op>,
}

fn refused(reason: impl Into<String>) -> ServiceError {
    ServiceError::invalid("Can't save these notes", reason.into())
}

impl FileEdit for NotesEdit {
    type Outcome = NotesEdited;

    fn apply(&self, song: &mut Song, ext: &str) -> Result<Edited<NotesEdited>, ServiceError> {
        if self.ops.is_empty() {
            return Err(refused("Nothing changes"));
        }
        let target = Target::of_extension(ext);
        let mut edited =
            apply_ops(song, &self.ops, target).map_err(|err| refused(err.to_string()))?;
        let written_out = !target.bar_signs
            && write_out_bar_repeats(song, &mut edited).map_err(|err| refused(err.to_string()))?;
        let repeats = self
            .ops
            .iter()
            .any(|op| matches!(op, Op::RepeatStart { .. } | Op::RepeatEnd { .. }));
        let mut tracks = Vec::with_capacity(edited.len());
        let mut expected = Vec::new();
        for (&track, bars) in &edited {
            let Some(found) = song.tracks.get(track) else {
                continue;
            };
            let numbers: Vec<u32> = bars
                .iter()
                .filter_map(|&bar| u32::try_from(bar).ok())
                .collect();
            tracks.push(TrackNotes {
                track,
                name: found.name.trim().to_owned(),
                bars: file_edit::bar_ranges(&numbers),
            });
            expected.extend(bars.iter().map(|&bar| ExpectedBar {
                track,
                bar,
                voices: bar_notation(found, bar, target.grace),
                marks: bar_marks(song, track, bar, target),
            }));
        }
        let outcome = NotesEdited {
            tracks,
            written_out,
            expected,
        };
        let mut made = Edited::keeping(outcome, song.tracks.len(), song, &[]);
        made.edited_bars = edited;
        made.edits_timeline = repeats;
        Ok(made)
    }

    fn verify(&self, outcome: &NotesEdited, reread: &LoadedFile) -> Result<(), String> {
        let target = Target::of_extension(&reread.ext);
        for expected in &outcome.expected {
            let read = reread.song.tracks.get(expected.track).map(|track| {
                (
                    bar_notation(track, expected.bar, target.grace),
                    bar_marks(&reread.song, expected.track, expected.bar, target),
                )
            });
            let kept = read.is_some_and(|(voices, marks)| {
                voices == expected.voices && marks == expected.marks
            });
            if !kept {
                return Err(format!(
                    "bar {} of track {} can't be kept in this format",
                    expected.bar + 1,
                    expected.track + 1
                ));
            }
        }
        Ok(())
    }
}

/// What writing the notes into the session's file would do, without
/// writing.
pub async fn check(
    metadata: &MetadataService,
    root: &Path,
    file: Arc<LoadedFile>,
    request: NotesRequest,
) -> Result<EditCheck<NotesEdited>, ServiceError> {
    let edit = NotesEdit { ops: request.ops };
    file_edit::check(metadata, root, file, edit).await
}

/// Write the notes into the session's file, over it.
pub async fn save(
    metadata: &MetadataService,
    root: &Path,
    file: Arc<LoadedFile>,
    request: NotesRequest,
) -> Result<NotesSaved, ServiceError> {
    let edit = NotesEdit { ops: request.ops };
    file_edit::save(metadata, root, file, request.accept, edit).await
}

#[cfg(test)]
mod tests {
    use guitarpro::edit::notes::Address;

    use super::*;
    use crate::service::edit_fixtures::{TestResult, setup, setup_with, setup_written};
    use crate::service::score_file::load_file_from_disk;
    use guitarpro::io::mscz::{read_mscz_bytes, write_mscz};

    fn at(bar: usize, beat: usize) -> Address {
        Address {
            track: 0,
            staff: 0,
            bar,
            voice: 0,
            beat,
        }
    }

    fn some_edits() -> Vec<Op> {
        vec![
            Op::Fret {
                at: at(0, 0),
                string: 2,
                fret: 7,
                duration: 3,
            },
            Op::Tie {
                at: at(0, 1),
                string: 2,
                on: true,
                duration: 3,
            },
            Op::InsertBeat {
                at: at(1, 0),
                duration: 5,
                dots: 1,
            },
            Op::Rest {
                at: at(2, 0),
                duration: 3,
            },
        ]
    }

    fn request(ops: Vec<Op>, accept: Accepted) -> NotesRequest {
        NotesRequest { ops, accept }
    }

    fn agreed<T>(check: &EditCheck<T>) -> Accepted {
        Accepted {
            tracks: check.changed.iter().map(|change| change.track).collect(),
            timeline: check.timeline_changed,
        }
    }

    #[tokio::test]
    async fn each_format_keeps_the_edited_bars() -> TestResult {
        for ext in ["gp3", "gp4", "gp5", "gpx", "gp", "mscz"] {
            let setup = setup_written(ext)?;
            let file = || Arc::clone(&setup.file);
            let ops = some_edits();
            let checked = check(
                &setup.metadata,
                &setup.root,
                file(),
                request(ops.clone(), Accepted::default()),
            )
            .await
            .map_err(|err| format!("{ext}: {err}"))?;
            let [track] = checked.outcome.tracks.as_slice() else {
                return Err(format!("{ext}: {:?}", checked.outcome.tracks).into());
            };
            assert_eq!(track.bars, [BarRange { first: 0, last: 2 }], "{ext}");
            if matches!(ext, "gp4" | "gp5" | "gpx" | "gp") {
                assert_eq!(checked.changed, [], "{ext}");
            }
            let accept = agreed(&checked);
            save(
                &setup.metadata,
                &setup.root,
                file(),
                request(ops.clone(), accept),
            )
            .await?;
            let reread = load_file_from_disk(&setup.path)?;
            let target = Target::of_extension(ext);
            let grace = target.grace;
            let mut song = setup.file.song.clone();
            apply_ops(&mut song, &ops, target)?;
            for bar in 0..3 {
                assert_eq!(
                    bar_notation(&reread.song.tracks[0], bar, grace),
                    bar_notation(&song.tracks[0], bar, grace),
                    "{ext}: bar {bar}"
                );
            }
        }
        Ok(())
    }

    #[tokio::test]
    async fn a_track_with_two_staves_is_not_written() -> TestResult {
        // MuseScore: a second staff in the first track's part, which our
        // writer can't make.
        let mscz = {
            let setup = setup_written("mscz")?;
            let mut file = read_mscz_bytes(&std::fs::read(&setup.path)?)?;
            let second = "</Staff>\n      <Staff id=\"99\"></Staff>";
            file.mscx.raw_xml = file.mscx.raw_xml.replacen("</Staff>", second, 1);
            setup_with("piano.mscz", &write_mscz(&file)?)?
        };
        assert_eq!(mscz.file.score.score.tracks[0].staves.len(), 2);
        let others = [
            setup("chordnames_keyboard.gp")?,
            setup("chordnames_keyboard.gpx")?,
        ];
        for setup in others.iter().chain([&mscz]) {
            let before = std::fs::read(&setup.path)?;
            let result = save(
                &setup.metadata,
                &setup.root,
                Arc::clone(&setup.file),
                request(some_edits(), Accepted::default()),
            )
            .await;
            let Err(ServiceError::Invalid { detail, .. }) = result else {
                return Err(format!("{}: {result:?}", setup.path.display()).into());
            };
            assert!(detail.contains("two staves"), "{detail}");
            assert_eq!(std::fs::read(&setup.path)?, before);
        }
        Ok(())
    }

    #[tokio::test]
    async fn each_format_keeps_the_structure() -> TestResult {
        for ext in ["gp3", "gp4", "gp5", "gpx", "gp", "mscz"] {
            let setup = setup_written(ext)?;
            let target = Target::of_extension(ext);
            let mut ops = vec![
                Op::RepeatStart {
                    at: at(1, 0),
                    on: true,
                },
                Op::RepeatEnd {
                    at: at(2, 0),
                    count: 3,
                },
                Op::BarRepeat {
                    at: at(5, 0),
                    bars: 1,
                },
                Op::BarRepeat {
                    at: at(7, 0),
                    bars: 2,
                },
                Op::CopyBars {
                    at: at(12, 0),
                    count: 4,
                },
                Op::Triplet {
                    at: at(20, 0),
                    duration: 3,
                },
            ];
            if target.voices > 1 {
                ops.push(Op::Fret {
                    at: Address {
                        voice: 1,
                        ..at(3, 0)
                    },
                    string: 2,
                    fret: 5,
                    duration: 1,
                });
            }
            let checked = check(
                &setup.metadata,
                &setup.root,
                Arc::clone(&setup.file),
                request(ops.clone(), Accepted::default()),
            )
            .await
            .map_err(|err| format!("{ext}: {err}"))?;
            assert_eq!(checked.outcome.written_out, !target.bar_signs, "{ext}");
            if matches!(ext, "gp4" | "gp5" | "gpx" | "gp") {
                assert!(!checked.timeline_changed, "{ext}");
                assert_eq!(checked.changed, [], "{ext}");
            }
            let accept = agreed(&checked);
            save(
                &setup.metadata,
                &setup.root,
                Arc::clone(&setup.file),
                request(ops, accept),
            )
            .await
            .map_err(|err| format!("{ext}: {err}"))?;
            let reread = load_file_from_disk(&setup.path)?.song;
            let marks = |bar| bar_marks(&reread, 0, bar, target);
            assert_eq!((marks(1), marks(2)), ("|:".into(), ":|3".into()), "{ext}");
            let simile = if target.bar_signs { "%" } else { "" };
            assert_eq!(marks(5), simile, "{ext}");
        }
        Ok(())
    }

    #[tokio::test]
    async fn refusals() -> TestResult {
        let setup = setup_written("gp5")?;
        let nothing = Vec::new();
        let nowhere = vec![Op::RemoveBeat { at: at(9999, 0) }];
        for ops in [nothing, nowhere] {
            let result = check(
                &setup.metadata,
                &setup.root,
                Arc::clone(&setup.file),
                request(ops, Accepted::default()),
            )
            .await;
            assert!(matches!(result, Err(ServiceError::Invalid { .. })));
        }
        Ok(())
    }
}
