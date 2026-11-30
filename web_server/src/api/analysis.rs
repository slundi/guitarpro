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
