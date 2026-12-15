//! Merging two tracks of an open score into a new one written into the
//! file (Roadmap-web Part 13 › Merge tracks).

use axum::Json;
use axum::extract::State;
use serde::Deserialize;

use super::extract::Session;
use crate::http::error::ApiError;
use crate::service::file_edit::EditCheck;
use crate::service::merge::{self, MergeDone, MergePreview, MergeSaved, SaveMerge};
use crate::state::AppState;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewRequest {
    first: usize,
    second: usize,
}

/// `POST /api/score/:id/merge/preview { first, second }`: `{ bars: [{
/// first, second, both_fit, out_of_range }], refret, voice_limit, format,
/// lossy, name }`; 400 for tracks that can't be merged.
pub async fn preview(
    session: Session,
    Json(req): Json<PreviewRequest>,
) -> Result<Json<MergePreview>, ApiError> {
    Ok(Json(
        merge::preview(session.into_inner(), req.first, req.second).await?,
    ))
}

/// `POST /api/score/:id/merge/check`, the body of a save: what the save
/// would write, without writing (`file_edit`): the merge's `{ track, name,
/// dropped_notes, untied_notes, shared_channel }` with `format, lossy,
/// backup, changed: [{ track, name, setup, bars: [{ first, last }], lyrics
/// }], timeline_changed`. 403 when editing is off, 409 when the file
/// changed on disk.
pub async fn check(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<SaveMerge>,
) -> Result<Json<EditCheck<MergeDone>>, ApiError> {
    let checked = merge::check(&state.metadata, &state.root, session.into_inner(), req).await?;
    Ok(Json(checked))
}

/// `POST /api/score/:id/merge { first, second, takes: [{ bar, take:
/// first|second|both }], name, accept: { tracks, timeline } }`: the merged
/// track appended to the file itself: `{ track, name, dropped_notes,
/// untied_notes, shared_channel, backup, warnings? }`. 403 when editing is
/// off, 400 for an upload, a refused merge, or other tracks that change
/// and `accept` (from a check) doesn't hold, 409 when the file changed on
/// disk since it was opened.
pub async fn save(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<SaveMerge>,
) -> Result<Json<MergeSaved>, ApiError> {
    let saved = merge::save(&state.metadata, &state.root, session.into_inner(), req).await?;
    Ok(Json(saved))
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use tower::ServiceExt;

    use crate::state::AppState;

    async fn post(state: &AppState, uri: String, body: &str) -> (StatusCode, serde_json::Value) {
        let request = Request::post(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap_or_default();
        let response = crate::http::api_routes()
            .with_state(state.clone())
            .oneshot(request)
            .await
            .unwrap_or_else(|never| match never {});
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap_or_default();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }

    #[tokio::test]
    async fn the_preview_answers_and_a_save_needs_editing()
    -> Result<(), crate::service::error::ServiceError> {
        let state = AppState::new("/".into());
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5");
        let id = state.scores.preload(&path).await?.id;

        let (status, preview) = post(
            &state,
            format!("/api/score/{id}/merge/preview"),
            r#"{"first":0,"second":1}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(preview["bars"].as_array().map(Vec::len), Some(49));
        assert_eq!(preview["voice_limit"], 2);
        assert!(preview["bars"][0]["both_fit"].is_boolean());

        let (status, _) = post(
            &state,
            format!("/api/score/{id}/merge/preview"),
            r#"{"first":0,"second":9}"#,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let (status, error) = post(
            &state,
            format!("/api/score/{id}/merge"),
            r#"{"first":0,"second":1,"takes":[{"bar":3,"take":"both"}]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{error}");

        let (status, error) = post(
            &state,
            format!("/api/score/{id}/merge/check"),
            r#"{"first":0,"second":1,"accept":{"tracks":[2]}}"#,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{error}");
        Ok(())
    }
}
