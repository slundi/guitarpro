use axum::Json;
use axum::extract::{Path, Query, State};
use axum::response::IntoResponse;
use guitarpro::analysis::fingering::{FingerRole, suggest_fingering};
use guitarpro::analysis::repeats::{RepeatsReport, simile_runs};
use guitarpro::analysis::section_form::{SectionFormOptions, TrackForm, section_form};
use guitarpro::model::optimized::track::MeasureData;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::api::{blocking, session};
use crate::error::ApiError;
use crate::scores::LoadedFile;
use crate::state::AppState;

// ── JSON output types ──────────────────────────────────────────────────────────

// The repeats response is the library's `RepeatsReport`, shared with
// the CLI's `repeats --json`.

// ── Handler ────────────────────────────────────────────────────────────────────

pub async fn repeats(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, ApiError> {
    // Resolved off the async workers, on the shared session (no copy):
    // nested repeats can take up to the resolver's million steps, which
    // mustn't hold up other requests.
    let loaded = session(&state, id).await?;
    let report = blocking(move || {
        // Repeats and endings from the score's own timeline: the song loses
        // other formats' endings past pass 8, their texts and repeat counts.
        // Only a GP file's song has the one direction sign its reader kept.
        Ok(RepeatsReport::from_parts(
            &loaded.song.measure_headers,
            &loaded.score.score.timeline,
            loaded.gp_version(),
            simile_runs(&loaded.song, None),
        ))
    })
    .await?;
    Ok(Json(report))
}

// ════════════════════════════════════════════════════════════════════════════════
// Form analysis — `guitarpro::analysis::section_form`, shared with the CLI's
// `form` command
// ════════════════════════════════════════════════════════════════════════════════

#[derive(Deserialize)]
pub struct FormQuery {
    pub track: Option<String>,
    #[serde(default = "form_thresh_default")]
    pub threshold: f64,
    #[serde(default = "form_variant_default")]
    pub variant_threshold: f64,
    #[serde(default = "form_min_section_default")]
    pub min_section: usize,
}

fn form_thresh_default() -> f64 {
    SectionFormOptions::default().threshold
}
fn form_variant_default() -> f64 {
    SectionFormOptions::default().variant_threshold
}
fn form_min_section_default() -> usize {
    SectionFormOptions::default().min_section
}

#[derive(Serialize)]
pub struct FormResponse {
    tracks: Vec<TrackForm>,
}

pub async fn form(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Query(params): Query<FormQuery>,
) -> Result<impl IntoResponse, ApiError> {
    // The similarity matrix is O(sections²) per track: computed off the
    // async workers, on the shared session.
    let loaded = session(&state, id).await?;
    let report = blocking(move || Ok(form_report(&loaded, &params))).await?;
    Ok(Json(report))
}

fn form_report(loaded: &LoadedFile, params: &FormQuery) -> FormResponse {
    let options = SectionFormOptions {
        threshold: params.threshold,
        variant_threshold: params.variant_threshold,
        min_section: params.min_section,
        // The viewer has no window setting: always the automatic one.
        window: 0,
    };
    FormResponse {
        tracks: section_form(&loaded.song, &options, params.track.as_deref()),
    }
}

// ════════════════════════════════════════════════════════════════════════════════
// Fingering analysis  (Part 5.3)
// ════════════════════════════════════════════════════════════════════════════════

#[derive(Deserialize)]
pub struct FingeringQuery {
    pub track: Option<String>,
}

#[derive(Serialize)]
pub struct FingeringResponse {
    tracks: Vec<FingeringTrack>,
}

#[derive(Serialize)]
struct FingeringTrack {
    name: String,
    measures: Vec<FingeringMeasure>,
}

#[derive(Serialize)]
struct FingeringMeasure {
    measure: u16,
    assignments: Vec<FingeringAssignment>,
}

#[derive(Serialize)]
struct FingeringAssignment {
    string: i8,
    fret: i16,
    finger: u8,
    role: &'static str,
    position_shift: bool,
}

pub async fn fingering(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Query(params): Query<FingeringQuery>,
) -> Result<impl IntoResponse, ApiError> {
    // Every track's fingering is searched: off the async workers, on the
    // shared session.
    let loaded = session(&state, id).await?;
    let report = blocking(move || Ok(fingering_report(&loaded, &params))).await?;
    Ok(Json(report))
}

fn fingering_report(loaded: &LoadedFile, params: &FingeringQuery) -> FingeringResponse {
    let filter = params.track.as_deref().map(|s| s.to_lowercase());
    let mut result_tracks: Vec<FingeringTrack> = Vec::new();

    for track in &loaded.score.score.tracks {
        if filter
            .as_deref()
            .is_some_and(|f| !track.name.to_lowercase().contains(f))
        {
            continue;
        }

        let measures: Vec<&MeasureData> = track.measures.values().collect();
        let all_assignments = suggest_fingering(&measures, &[]);

        let mut result_measures: Vec<FingeringMeasure> = Vec::new();
        for (mdata, measure_assignments) in track.measures.values().zip(all_assignments.iter()) {
            if measure_assignments.is_empty() {
                continue;
            }
            result_measures.push(FingeringMeasure {
                measure: mdata.measure_index.0 + 1,
                assignments: measure_assignments
                    .iter()
                    .map(|a| FingeringAssignment {
                        string: a.string,
                        fret: a.fret,
                        finger: a.finger,
                        role: find_role_str(a.role),
                        position_shift: a.position_shift,
                    })
                    .collect(),
            });
        }

        result_tracks.push(FingeringTrack {
            name: track.name.clone(),
            measures: result_measures,
        });
    }

    FingeringResponse {
        tracks: result_tracks,
    }
}

fn find_role_str(role: FingerRole) -> &'static str {
    match role {
        FingerRole::Single => "single",
        FingerRole::BarreAnchor => "barre_anchor",
        FingerRole::BarreMember => "barre_member",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use axum::response::Response;

    /// A state with `Demo v5.gp5` open (5 tracks, 49 bars, repeats).
    async fn demo_session() -> (AppState, Uuid) {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5");
        let loaded = match crate::scores::load_file_from_disk(&path) {
            Ok(loaded) => loaded,
            Err(err) => panic!("Demo v5.gp5: {err}"),
        };
        let state = AppState::new("/".into());
        let id = Uuid::new_v4();
        state.sessions.insert(id, loaded).await;
        (state, id)
    }

    async fn json_of(
        response: Result<impl IntoResponse, ApiError>,
    ) -> (StatusCode, serde_json::Value) {
        let response: Response = match response {
            Ok(response) => response.into_response(),
            Err(err) => err.into_response(),
        };
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 22)
            .await
            .unwrap_or_default();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }

    fn form_query(track: Option<&str>) -> FormQuery {
        FormQuery {
            track: track.map(str::to_owned),
            threshold: form_thresh_default(),
            variant_threshold: form_variant_default(),
            min_section: form_min_section_default(),
        }
    }

    #[tokio::test]
    async fn repeats_report_the_written_and_sounding_bars() {
        let (state, id) = demo_session().await;
        let (status, json) = json_of(repeats(State(state), Path(id)).await).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["written_measures"], 49);
        assert!(json["repeat_blocks"].is_array());
        assert!(json["play_sequence"].is_array());
    }

    #[tokio::test]
    async fn form_covers_every_bar_of_each_track() {
        let (state, id) = demo_session().await;
        let (status, json) =
            json_of(form(State(state), Path(id), Query(form_query(None))).await).await;
        assert_eq!(status, StatusCode::OK);
        let tracks = json["tracks"].as_array().cloned().unwrap_or_default();
        assert_eq!(tracks.len(), 5);
        for track in &tracks {
            let sections = track["sections"].as_array().cloned().unwrap_or_default();
            let bounds: Vec<(u64, u64)> = sections
                .iter()
                .filter_map(|section| {
                    Some((section["bar_start"].as_u64()?, section["bar_end"].as_u64()?))
                })
                .collect();
            assert_eq!(bounds.first().map(|bound| bound.0), Some(1), "{track}");
            assert_eq!(bounds.last().map(|bound| bound.1), Some(49), "{track}");
            assert!(
                bounds.windows(2).all(|pair| pair[0].1 + 1 == pair[1].0),
                "{track}"
            );
            assert!(
                track["form"]
                    .as_str()
                    .is_some_and(|form| form.starts_with('['))
            );
        }
    }

    #[tokio::test]
    async fn form_and_fingering_filter_tracks_by_name() {
        let (state, id) = demo_session().await;
        let (_, json) = json_of(
            form(
                State(state.clone()),
                Path(id),
                Query(form_query(Some("MELODY"))),
            )
            .await,
        )
        .await;
        assert_eq!(json["tracks"].as_array().map(Vec::len), Some(1));
        assert_eq!(json["tracks"][0]["name"], "Melody");

        let query = FingeringQuery {
            track: Some("melody".to_owned()),
        };
        let (status, json) = json_of(fingering(State(state), Path(id), Query(query)).await).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["tracks"].as_array().map(Vec::len), Some(1));
    }

    #[tokio::test]
    async fn fingering_assigns_fingers_one_to_four() {
        let (state, id) = demo_session().await;
        let (_, json) = json_of(
            fingering(
                State(state),
                Path(id),
                Query(FingeringQuery { track: None }),
            )
            .await,
        )
        .await;
        let assignments: Vec<serde_json::Value> = json["tracks"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|track| track["measures"].as_array().cloned().unwrap_or_default())
            .flat_map(|measure| {
                measure["assignments"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
            })
            .collect();
        assert!(!assignments.is_empty());
        for assignment in &assignments {
            assert!(
                assignment["finger"]
                    .as_u64()
                    .is_some_and(|finger| finger <= 4),
                "{assignment}"
            );
            assert!(
                ["single", "barre_anchor", "barre_member"]
                    .contains(&assignment["role"].as_str().unwrap_or_default()),
                "{assignment}"
            );
        }
    }

    #[tokio::test]
    async fn analyses_of_an_unknown_session_are_404() {
        let state = AppState::new("/".into());
        let id = Uuid::new_v4();
        let (status, _) = json_of(repeats(State(state.clone()), Path(id)).await).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _) =
            json_of(form(State(state.clone()), Path(id), Query(form_query(None))).await).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _) = json_of(
            fingering(
                State(state),
                Path(id),
                Query(FingeringQuery { track: None }),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[test]
    fn finger_roles_have_stable_names() {
        assert_eq!(find_role_str(FingerRole::Single), "single");
        assert_eq!(find_role_str(FingerRole::BarreAnchor), "barre_anchor");
        assert_eq!(find_role_str(FingerRole::BarreMember), "barre_member");
    }
}
