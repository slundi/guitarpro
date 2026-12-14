//! Score analyses (Roadmap-web Part 5): repeat structure, form sections and
//! fingering, each computed off the async workers on the shared session;
//! chord alternatives (19.2) and passage positions (20.3), from what the
//! client sends.

use std::sync::Arc;

use guitarpro::analysis::alternatives::{Alternatives, AlternativesRequest, chord_alternatives};
use guitarpro::analysis::fingering::{FingerRole, StringOrder, suggest_fingering};
use guitarpro::analysis::positions::{PassagePositions, PassageRequest, passage_positions};
use guitarpro::analysis::repeats::{RepeatsReport, simile_runs};
use guitarpro::analysis::section_form::{SectionFormOptions, TrackForm, section_form};
use guitarpro::model::optimized::global::{InstrumentKind, Score};
use guitarpro::model::optimized::timeline::MeasureDef;
use guitarpro::model::optimized::track::{MeasureData, Track};
use serde::Serialize;

use super::blocking;
use super::score_file::LoadedFile;
use crate::service::error::ServiceError;

/// The form of each track (the library's `TrackForm`, shared with the
/// CLI's `form --json`).
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct FormReport {
    pub tracks: Vec<TrackForm>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct FingeringReport {
    pub tracks: Vec<FingeringTrack>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct FingeringTrack {
    pub name: String,
    pub measures: Vec<FingeringMeasure>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct FingeringMeasure {
    /// 1-based.
    pub measure: u16,
    pub assignments: Vec<FingeringAssignment>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct FingeringAssignment {
    /// Where the note starts: ticks from the bar start at 960 per quarter,
    /// as alphaTab's `Beat.displayStart`.
    pub onset: u32,
    /// 1 = the lowest string, as alphaTab counts them (the file may count
    /// from the top).
    pub string: i8,
    pub fret: i16,
    pub finger: u8,
    /// "single", "barre_anchor" or "barre_member".
    pub role: &'static str,
    pub position_shift: bool,
}

/// Stateless: a unit struct so it sits in `AppState` like the others.
#[derive(Debug, Clone, Copy, Default)]
pub struct AnalysisService;

impl AnalysisService {
    /// Repeats, endings and the play order. Nested repeats can take up to
    /// the resolver's million steps, which mustn't hold up other requests.
    pub async fn repeats(&self, file: Arc<LoadedFile>) -> Result<RepeatsReport, ServiceError> {
        blocking(move || {
            // Repeats and endings from the score's own timeline: the song
            // loses other formats' endings past pass 8, their texts and
            // repeat counts. Only a GP file's song has the one direction
            // sign its reader kept.
            Ok(RepeatsReport::from_parts(
                &file.song.measure_headers,
                &file.score.score.timeline,
                file.gp_version(),
                simile_runs(&file.song, None),
            ))
        })
        .await
    }

    /// The form sections of each track whose name contains `track` (any
    /// case). The similarity matrix is O(sections²) per track.
    pub async fn form(
        &self,
        file: Arc<LoadedFile>,
        options: SectionFormOptions,
        track: Option<String>,
    ) -> Result<FormReport, ServiceError> {
        blocking(move || {
            Ok(FormReport {
                tracks: section_form(&file.song, &options, track.as_deref()),
            })
        })
        .await
    }

    /// Suggested fingers for the notes of each track whose name contains
    /// `track` (any case).
    pub async fn fingering(
        &self,
        file: Arc<LoadedFile>,
        track: Option<String>,
    ) -> Result<FingeringReport, ServiceError> {
        blocking(move || Ok(fingering_report(&file, track.as_deref()))).await
    }

    /// Other ways to play a chord (Roadmap-web 19.2): stateless, from the
    /// tuning, capo and notes the client sends.
    pub async fn chord_alternatives(
        &self,
        request: AlternativesRequest,
    ) -> Result<Alternatives, ServiceError> {
        blocking(move || {
            chord_alternatives(&request)
                .map_err(|err| ServiceError::invalid("Invalid chord", err.to_string()))
        })
        .await
    }

    /// Other positions for a passage (Roadmap-web 20.3): stateless, from the
    /// tuning, capo, notes and links the client sends.
    pub async fn passage_positions(
        &self,
        request: PassageRequest,
    ) -> Result<PassagePositions, ServiceError> {
        blocking(move || {
            passage_positions(&request)
                .map_err(|err| ServiceError::invalid("Invalid passage", err.to_string()))
        })
        .await
    }
}

/// How a tab track numbers its strings; `None` for a track without tab
/// (drums, keys…): nothing to finger.
fn tab_string_order(score: &Score, track: &Track) -> Option<StringOrder> {
    match score
        .instruments
        .get(usize::from(track.instrument.0))
        .map(|instrument| &instrument.kind)
    {
        Some(kind @ InstrumentKind::Stringed { string_count, .. }) if *string_count > 0 => {
            Some(kind.string_order())
        }
        _ => None,
    }
}

fn fingering_report(file: &LoadedFile, track_filter: Option<&str>) -> FingeringReport {
    let filter = track_filter.map(str::to_lowercase);
    let score = &file.score.score;
    let tracks = score
        .tracks
        .iter()
        .filter(|track| {
            filter
                .as_deref()
                .is_none_or(|filter| track.name.to_lowercase().contains(filter))
        })
        .map(|track| FingeringTrack {
            name: track.name.clone(),
            // A track without tab stays listed, empty: the client matches
            // tracks by their place in the list.
            measures: tab_string_order(score, track)
                .map(|order| fingering_measures(track, &score.timeline, order))
                .unwrap_or_default(),
        })
        .collect();
    FingeringReport { tracks }
}

/// The fingered bars of `track`, each note's string counted from the lowest
/// as alphaTab counts them (the file may count from the top), in the order
/// of the notes' onsets, then strings and frets.
fn fingering_measures(
    track: &Track,
    timeline: &[MeasureDef],
    order: StringOrder,
) -> Vec<FingeringMeasure> {
    let measures: Vec<&MeasureData> = track.measures.values().collect();
    let assignments = suggest_fingering(&measures, timeline, order);
    measures
        .iter()
        .zip(assignments.iter())
        .filter(|(_, measure_assignments)| !measure_assignments.is_empty())
        .map(|(measure, measure_assignments)| {
            let mut assignments: Vec<FingeringAssignment> = measure_assignments
                .iter()
                .map(|assignment| FingeringAssignment {
                    onset: assignment.onset,
                    string: u8::try_from(assignment.string)
                        .ok()
                        .and_then(|string| i8::try_from(order.from_lowest(string)).ok())
                        .unwrap_or(assignment.string),
                    fret: assignment.fret,
                    finger: assignment.finger,
                    role: role_name(assignment.role),
                    position_shift: assignment.position_shift,
                })
                .collect();
            assignments
                .sort_by_key(|assignment| (assignment.onset, assignment.string, assignment.fret));
            FingeringMeasure {
                measure: measure.measure_index.0 + 1,
                assignments,
            }
        })
        .collect()
}

fn role_name(role: FingerRole) -> &'static str {
    match role {
        FingerRole::Single => "single",
        FingerRole::BarreAnchor => "barre_anchor",
        FingerRole::BarreMember => "barre_member",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::score_file::load_file_from_disk;

    /// `Demo v5.gp5`: 5 tracks, 49 bars, repeats.
    fn demo() -> Arc<LoadedFile> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5");
        match load_file_from_disk(&path) {
            Ok(loaded) => Arc::new(loaded),
            Err(err) => panic!("Demo v5.gp5: {err}"),
        }
    }

    #[tokio::test]
    async fn repeats_report_the_written_bars() -> Result<(), ServiceError> {
        let json = serde_json::to_value(AnalysisService.repeats(demo()).await?)
            .map_err(|err| ServiceError::Internal(err.to_string()))?;
        assert_eq!(json["written_measures"], 49);
        assert!(json["repeat_blocks"].is_array());
        Ok(())
    }

    #[tokio::test]
    async fn form_covers_every_bar_of_each_track() -> Result<(), ServiceError> {
        let report = AnalysisService
            .form(demo(), SectionFormOptions::default(), None)
            .await?;
        assert_eq!(report.tracks.len(), 5);
        for track in &report.tracks {
            let sections = &track.sections;
            assert_eq!(sections.first().map(|section| section.bar_start), Some(1));
            assert_eq!(sections.last().map(|section| section.bar_end), Some(49));
            assert!(
                sections
                    .windows(2)
                    .all(|pair| pair[0].bar_end + 1 == pair[1].bar_start)
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn form_and_fingering_filter_tracks_by_name() -> Result<(), ServiceError> {
        let form = AnalysisService
            .form(
                demo(),
                SectionFormOptions::default(),
                Some("MELODY".to_owned()),
            )
            .await?;
        let names: Vec<&str> = form
            .tracks
            .iter()
            .map(|track| track.name.as_str())
            .collect();
        assert_eq!(names, ["Melody"]);
        let fingering = AnalysisService
            .fingering(demo(), Some("melody".to_owned()))
            .await?;
        assert_eq!(fingering.tracks.len(), 1);
        Ok(())
    }

    #[tokio::test]
    async fn fingering_assigns_fingers_one_to_four() -> Result<(), ServiceError> {
        let report = AnalysisService.fingering(demo(), None).await?;
        let assignments: Vec<&FingeringAssignment> = report
            .tracks
            .iter()
            .flat_map(|track| &track.measures)
            .flat_map(|measure| &measure.assignments)
            .collect();
        assert!(!assignments.is_empty());
        assert!(assignments.iter().all(|assignment| assignment.finger <= 4));
        assert!(
            report
                .tracks
                .iter()
                .flat_map(|track| &track.measures)
                .all(|measure| measure.measure >= 1 && !measure.assignments.is_empty())
        );
        Ok(())
    }

    fn test_file(name: &str) -> LoadedFile {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test")
            .join(name);
        match load_file_from_disk(&path) {
            Ok(loaded) => loaded,
            Err(err) => panic!("{name}: {err}"),
        }
    }

    fn measures_of(report: &FingeringReport) -> Vec<&Vec<FingeringMeasure>> {
        report.tracks.iter().map(|track| &track.measures).collect()
    }

    #[test]
    fn gp5_and_gp7_files_get_the_same_fingering() {
        // GP3–5 count strings from the top and place beats by tick offset;
        // GP6–7 imports count from the bottom with every tick offset 0 and
        // grace notes as beats of their own. Track names may differ.
        for name in [
            "beams-stems-ledger-lines",
            "bend",
            "brush",
            "dotted-tuplets",
            "dynamic",
            "fret-diagram",
            "grace",
            "keysig",
            "slur-notes-effect-mask",
        ] {
            let five = fingering_report(&test_file(&format!("{name}.gp5")), None);
            assert!(
                five.tracks.iter().any(|track| !track.measures.is_empty()),
                "{name}.gp5 has no fingering"
            );
            for ext in ["gp", "gpx"] {
                let other = fingering_report(&test_file(&format!("{name}.{ext}")), None);
                assert_eq!(measures_of(&five), measures_of(&other), "{name}.{ext}");
            }
        }
    }

    #[test]
    fn strings_are_counted_from_the_lowest_and_notes_carry_their_onset() {
        // `fingering.gp5` bar 1: quarters on its strings 3, 4, 5 (from the
        // top) then a half note, so strings 4, 3, 2 from the lowest.
        let report = fingering_report(&test_file("fingering.gp5"), None);
        let first = report.tracks[0].measures.first().map(|measure| {
            measure
                .assignments
                .iter()
                .map(|assignment| (assignment.onset, assignment.string, assignment.fret))
                .collect::<Vec<_>>()
        });
        assert_eq!(
            first,
            Some(vec![(0, 4, 7), (960, 3, 3), (1920, 2, 2), (2880, 3, 5)])
        );
    }

    #[test]
    fn a_track_without_tab_stays_listed_without_fingers() {
        // GP5 drum notes carry a string and a fret, but nothing to finger.
        let report = fingering_report(&test_file("all-percussion.gp5"), None);
        assert_eq!(report.tracks.len(), 1);
        assert!(report.tracks[0].measures.is_empty());
    }

    #[test]
    fn finger_roles_have_stable_names() {
        assert_eq!(role_name(FingerRole::Single), "single");
        assert_eq!(role_name(FingerRole::BarreAnchor), "barre_anchor");
        assert_eq!(role_name(FingerRole::BarreMember), "barre_member");
    }
}
