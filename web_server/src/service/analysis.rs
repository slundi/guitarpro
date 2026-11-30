//! Score analyses (Roadmap-web Part 5): repeat structure, form sections and
//! fingering, each computed off the async workers on the shared session.

use std::sync::Arc;

use guitarpro::analysis::fingering::{FingerRole, suggest_fingering};
use guitarpro::analysis::repeats::{RepeatsReport, simile_runs};
use guitarpro::analysis::section_form::{SectionFormOptions, TrackForm, section_form};
use guitarpro::model::optimized::track::MeasureData;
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
}

fn fingering_report(file: &LoadedFile, track_filter: Option<&str>) -> FingeringReport {
    let filter = track_filter.map(str::to_lowercase);
    let tracks = file
        .score
        .score
        .tracks
        .iter()
        .filter(|track| {
            filter
                .as_deref()
                .is_none_or(|filter| track.name.to_lowercase().contains(filter))
        })
        .map(|track| {
            let measures: Vec<&MeasureData> = track.measures.values().collect();
            let assignments = suggest_fingering(&measures, &[]);
            FingeringTrack {
                name: track.name.clone(),
                measures: measures
                    .iter()
                    .zip(assignments.iter())
                    .filter(|(_, measure_assignments)| !measure_assignments.is_empty())
                    .map(|(measure, measure_assignments)| FingeringMeasure {
                        measure: measure.measure_index.0 + 1,
                        assignments: measure_assignments
                            .iter()
                            .map(|assignment| FingeringAssignment {
                                string: assignment.string,
                                fret: assignment.fret,
                                finger: assignment.finger,
                                role: role_name(assignment.role),
                                position_shift: assignment.position_shift,
                            })
                            .collect(),
                    })
                    .collect(),
            }
        })
        .collect();
    FingeringReport { tracks }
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

    #[test]
    fn finger_roles_have_stable_names() {
        assert_eq!(role_name(FingerRole::Single), "single");
        assert_eq!(role_name(FingerRole::BarreAnchor), "barre_anchor");
        assert_eq!(role_name(FingerRole::BarreMember), "barre_member");
    }
}
