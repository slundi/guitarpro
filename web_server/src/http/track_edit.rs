//! The tracks of an open score's file moved (Roadmap-web 22.4: the view
//! order written into the file) or removed (22.2).

use axum::Json;
use axum::extract::State;

use super::extract::Session;
use crate::http::error::ApiError;
use crate::service::file_edit::EditCheck;
use crate::service::track_edit::{
    self, RemoveRequest, RemoveSaved, Removed, ReorderSaved, Reordered, SaveOrder,
};
use crate::state::AppState;

/// `POST /api/score/:id/tracks/order/check`, the body of a save: what the
/// save would write, without writing (`file_edit`): `{ order, names }`
/// (the tracks' names in the new order) with `format, lossy, backup,
/// changed, timeline_changed`. 400 for an order that isn't one of the
/// file's tracks or is the file's, 403 when editing is off, 409 when the
/// file changed on disk.
pub async fn check(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<SaveOrder>,
) -> Result<Json<EditCheck<Reordered>>, ApiError> {
    let checked =
        track_edit::check(&state.metadata, &state.root, session.into_inner(), req).await?;
    Ok(Json(checked))
}

/// `POST /api/score/:id/tracks/order { order: [file track indexes, new
/// order], accept: { tracks, timeline } }`: the file's tracks written in
/// that order; the user's data by track follows, the view order is
/// cleared: `{ order, names, backup, warnings? }`. 400, 403 and 409 as the
/// check, and 400 for other tracks that change and `accept` doesn't hold.
pub async fn save(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<SaveOrder>,
) -> Result<Json<ReorderSaved>, ApiError> {
    let saved = track_edit::save(&state.metadata, &state.root, session.into_inner(), req).await?;
    Ok(Json(saved))
}

/// `POST /api/score/:id/tracks/remove/check`, the body of a save: what
/// removing the tracks would write, without writing: `{ tracks,
/// removed_names, names, lyrics_dropped, tempos_moved, tempo_tracks,
/// tempos_lost }` with `format, lossy, backup, changed, timeline_changed,
/// removed_data` (what the user keeps on the removed tracks). 400 for no
/// track, every track or one the file doesn't have, 403 when editing is
/// off, 409 when the file changed on disk.
pub async fn check_remove(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<RemoveRequest>,
) -> Result<Json<EditCheck<Removed>>, ApiError> {
    let checked =
        track_edit::check_remove(&state.metadata, &state.root, session.into_inner(), req).await?;
    Ok(Json(checked))
}

/// `POST /api/score/:id/tracks/remove { tracks: [file indexes], accept: {
/// tracks, timeline } }`: the tracks removed from the file; the user's data
/// on them is deleted, the others' follows, the view order is cleared: the
/// check's outcome with `backup, dropped?, warnings?`. 400, 403 and 409 as
/// the check, and 400 for other tracks that change and `accept` doesn't
/// hold.
pub async fn save_remove(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<RemoveRequest>,
) -> Result<Json<RemoveSaved>, ApiError> {
    let saved =
        track_edit::save_remove(&state.metadata, &state.root, session.into_inner(), req).await?;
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
    async fn track_edits_need_editing() -> Result<(), crate::service::error::ServiceError> {
        let state = AppState::new("/".into());
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5");
        let id = state.scores.preload(&path).await?.id;

        for (uri, body) in [
            ("tracks/order/check", r#"{"order":[4,0,1,2,3]}"#),
            ("tracks/order", r#"{"order":[4,0,1,2,3]}"#),
            ("tracks/remove/check", r#"{"tracks":[4]}"#),
            ("tracks/remove", r#"{"tracks":[4]}"#),
        ] {
            let (status, error) = post(&state, format!("/api/score/{id}/{uri}"), body).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{uri}: {error}");
        }
        let (status, _) = post(
            &state,
            format!("/api/score/{id}/tracks/order"),
            r#"{"order":[4,0,1,2,3],"extra":1}"#,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        Ok(())
    }
}
