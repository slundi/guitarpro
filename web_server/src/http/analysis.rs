//! Analysis endpoints (Roadmap-web Part 5): repeats, form and fingering;
//! chord alternatives (19.2); passage positions (20.3).

use axum::Json;
use axum::extract::{Query, State};
use axum::response::IntoResponse;
use guitarpro::analysis::alternatives::AlternativesRequest;
use guitarpro::analysis::positions::PassageRequest;
use guitarpro::analysis::section_form::SectionFormOptions;
use serde::Deserialize;

use super::extract::Session;
use crate::http::error::ApiError;
use crate::state::AppState;

/// `GET /api/score/:id/analysis/repeats`: the library's `RepeatsReport`,
/// shared with the CLI's `repeats --json`.
pub async fn repeats(
    State(state): State<AppState>,
    session: Session,
) -> Result<impl IntoResponse, ApiError> {
    Ok(Json(state.analysis.repeats(session.into_inner()).await?))
}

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

/// `GET /api/score/:id/analysis/form?track=&threshold=&variant_threshold=&min_section=`.
pub async fn form(
    State(state): State<AppState>,
    session: Session,
    Query(query): Query<FormQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let options = SectionFormOptions {
        threshold: query.threshold,
        variant_threshold: query.variant_threshold,
        min_section: query.min_section,
        // The viewer has no window setting: always the automatic one.
        window: 0,
    };
    let report = state
        .analysis
        .form(session.into_inner(), options, query.track)
        .await?;
    Ok(Json(report))
}

#[derive(Deserialize)]
pub struct FingeringQuery {
    pub track: Option<String>,
}

/// `GET /api/score/:id/analysis/fingering?track=`.
pub async fn fingering(
    State(state): State<AppState>,
    session: Session,
    Query(query): Query<FingeringQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let report = state
        .analysis
        .fingering(session.into_inner(), query.track)
        .await?;
    Ok(Json(report))
}

/// `POST /api/chords/alternatives { tuning, capo, notes, chord, before,
/// after }`: other ways to play a chord, stateless (Roadmap-web 19.2).
pub async fn chord_alternatives(
    State(state): State<AppState>,
    Json(request): Json<AlternativesRequest>,
) -> Result<impl IntoResponse, ApiError> {
    Ok(Json(state.analysis.chord_alternatives(request).await?))
}

/// `POST /api/passage/positions { tuning, capo, events, links, before,
/// after }`: other positions for a passage, stateless (Roadmap-web 20.3).
pub async fn passage_positions(
    State(state): State<AppState>,
    Json(request): Json<PassageRequest>,
) -> Result<impl IntoResponse, ApiError> {
    Ok(Json(state.analysis.passage_positions(request).await?))
}

#[derive(Deserialize)]
pub struct PassageMelodyQuery {
    pub track: usize,
    /// 1-based bars, the first not after the last.
    pub first: u16,
    pub last: u16,
}

/// `GET /api/score/:id/passage/melody?track=&first=&last=`: the melody of
/// those bars of a track, as the library index reads melodies, to search
/// for the passage (Roadmap-web 20.5).
pub async fn passage_melody(
    session: Session,
    Query(query): Query<PassageMelodyQuery>,
) -> Result<impl IntoResponse, ApiError> {
    if query.first == 0 || query.first > query.last {
        return Err(ApiError::bad_request(
            "Invalid bars",
            "expected 1-based first and last bars, first ≤ last",
        ));
    }
    let melody = crate::service::index::melody::passage_melody(
        &session,
        query.track,
        query.first - 1,
        query.last - 1,
    )
    .ok_or_else(|| {
        ApiError::bad_request(
            "Invalid track",
            format!("the score has no track {}", query.track),
        )
    })?;
    Ok(Json(melody))
}

/// `GET /api/score/:id/passage/bars?track=&first=&last=`: those bars of a
/// track as the library index reads them (shape and base pitch), to search
/// for the same bars (Roadmap-web 20.5).
pub async fn passage_bars(
    session: Session,
    Query(query): Query<PassageMelodyQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let max = crate::store::index::bars::MAX_PASSAGE_BARS;
    if query.first == 0 || query.first > query.last || usize::from(query.last - query.first) >= max
    {
        return Err(ApiError::bad_request(
            "Invalid bars",
            format!("expected 1-based first and last bars, first ≤ last, at most {max} bars"),
        ));
    }
    let bars = crate::service::index::bars::passage_bars(
        &session,
        query.track,
        query.first - 1,
        query.last - 1,
    )
    .ok_or_else(|| {
        ApiError::bad_request(
            "Invalid track",
            format!("the score has no track {}", query.track),
        )
    })?;
    Ok(Json(bars))
}

#[cfg(test)]
mod tests {
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    use crate::state::AppState;

    async fn get(state: &AppState, uri: &str) -> (StatusCode, serde_json::Value) {
        let response = crate::http::api_routes()
            .with_state(state.clone())
            .oneshot(Request::get(uri).body(Body::empty()).unwrap_or_default())
            .await
            .unwrap_or_else(|never| match never {});
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1 << 22)
            .await
            .unwrap_or_default();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }

    #[tokio::test]
    async fn the_analyses_answer_with_their_reports()
    -> Result<(), crate::service::error::ServiceError> {
        let state = AppState::new("/".into());
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5");
        let id = state.scores.preload(&path).await?.id;

        let (status, repeats) = get(&state, &format!("/api/score/{id}/analysis/repeats")).await;
        assert_eq!(
            (status, repeats["written_measures"].as_u64()),
            (StatusCode::OK, Some(49))
        );
        let (status, form) = get(
            &state,
            &format!("/api/score/{id}/analysis/form?track=melody&min_section=4"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(form["tracks"].as_array().map(Vec::len), Some(1));
        let (status, fingering) = get(&state, &format!("/api/score/{id}/analysis/fingering")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(fingering["tracks"].as_array().map(Vec::len), Some(5));

        // The melody of bars 1–2 of the rhythm guitar, as the index reads it.
        let (status, melody) = get(
            &state,
            &format!("/api/score/{id}/passage/melody?track=0&first=1&last=2"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(melody["family"], "Guitar");
        let passage = melody["passage"].as_str().unwrap_or_default();
        assert!(
            passage
                .chars()
                .all(|symbol| matches!(symbol, 'a'..='l' | '|'))
        );
        assert_eq!(
            melody["notes"].as_u64(),
            Some(passage.chars().filter(|symbol| *symbol != '|').count() as u64)
        );
        assert!(melody["notes"].as_u64().unwrap_or_default() > 0);
        for bad in [
            "track=0&first=0&last=2",
            "track=0&first=3&last=2",
            "track=99&first=1&last=1",
        ] {
            let (status, _) = get(&state, &format!("/api/score/{id}/passage/melody?{bad}")).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
            let (status, _) = get(&state, &format!("/api/score/{id}/passage/bars?{bad}")).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
        }
        // The same bars as the index reads them: shape + base per bar.
        let (status, bars) = get(
            &state,
            &format!("/api/score/{id}/passage/bars?track=0&first=1&last=4"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(bars["family"], "Guitar");
        let text = bars["bars"].as_str().unwrap_or_default();
        let each: Vec<&str> = text.split('.').collect();
        assert_eq!(each.len(), 4, "{text}");
        assert_eq!(bars["with_notes"].as_u64(), Some(4));
        // Demo v5 plays its rhythm guitar's bars 1–2 again in 3–4.
        assert_eq!(each[..2], each[2..]);
        let (status, drums) = get(
            &state,
            &format!("/api/score/{id}/passage/bars?track=4&first=1&last=2"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(drums["with_notes"].as_u64(), Some(0), "drums have no bars");
        let (status, _) = get(
            &state,
            &format!("/api/score/{id}/passage/bars?track=0&first=1&last=300"),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "too many bars");

        let unknown = uuid::Uuid::new_v4();
        let (status, _) = get(&state, &format!("/api/score/{unknown}/analysis/form")).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        Ok(())
    }
}
