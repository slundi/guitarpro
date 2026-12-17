//! Lyrics written into an open score's file (Roadmap-web 22.5): the lyrics
//! a track shows from another saved as its own, or a track's removed.

use axum::Json;
use axum::extract::State;

use super::extract::Session;
use crate::http::error::ApiError;
use crate::service::file_edit::EditCheck;
use crate::service::lyrics_edit::{
    self, ClearRequest, ClearSaved, Cleared, ProjectRequest, ProjectSaved, Projected,
};
use crate::state::AppState;

/// `POST /api/score/:id/lyrics/project/check`, the body of a save: what
/// saving the lyrics `target` shows from `source` would write, without
/// writing: `{ target, source, target_name, source_name, replaced, copied,
/// merged, dropped, source_loses, moved }` with `format, lossy, backup,
/// changed, timeline_changed`. GP4–5 keep one lyric track: the source
/// loses its lyrics (`source_loses`). 400 for a source without lyrics, a
/// drum target, the same track twice or a GP3 or MSCZ file, 403 when editing is
/// off, 409 when the file changed on disk.
pub async fn check_project(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<ProjectRequest>,
) -> Result<Json<EditCheck<Projected>>, ApiError> {
    let checked =
        lyrics_edit::check_project(&state.metadata, &state.root, session.into_inner(), req).await?;
    Ok(Json(checked))
}

/// `POST /api/score/:id/lyrics/project { target, source, accept: { tracks,
/// timeline } }`: the lyrics written on the target in the file: the check's
/// outcome with `backup, warnings?`. 400, 403 and 409 as the check, and 400
/// for other tracks that change and `accept` doesn't hold.
pub async fn save_project(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<ProjectRequest>,
) -> Result<Json<ProjectSaved>, ApiError> {
    let saved =
        lyrics_edit::save_project(&state.metadata, &state.root, session.into_inner(), req).await?;
    Ok(Json(saved))
}

/// `POST /api/score/:id/lyrics/clear/check`, the body of a save: what
/// removing the track's lyrics (line `line`, or all) would write, without
/// writing: `{ track, name, line }` with `format, lossy, backup, changed,
/// timeline_changed`. 400 for a track without such lyrics or a GP3 or MSCZ file,
/// 403 when editing is off, 409 when the file changed on disk.
pub async fn check_clear(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<ClearRequest>,
) -> Result<Json<EditCheck<Cleared>>, ApiError> {
    let checked =
        lyrics_edit::check_clear(&state.metadata, &state.root, session.into_inner(), req).await?;
    Ok(Json(checked))
}

/// `POST /api/score/:id/lyrics/clear { track, line?, accept }`: the lyrics
/// removed from the file: `{ track, name, line, backup, warnings? }`. 400,
/// 403 and 409 as the check, and 400 for other tracks that change and
/// `accept` doesn't hold.
pub async fn save_clear(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<ClearRequest>,
) -> Result<Json<ClearSaved>, ApiError> {
    let saved =
        lyrics_edit::save_clear(&state.metadata, &state.root, session.into_inner(), req).await?;
    Ok(Json(saved))
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use tower::ServiceExt;

    use crate::state::AppState;

    async fn post(state: &AppState, uri: String, body: &str) -> StatusCode {
        let request = Request::post(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap_or_default();
        crate::http::api_routes()
            .with_state(state.clone())
            .oneshot(request)
            .await
            .unwrap_or_else(|never| match never {})
            .status()
    }

    #[tokio::test]
    async fn lyrics_edits_need_editing() -> Result<(), crate::service::error::ServiceError> {
        let state = AppState::new("/".into());
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5");
        let id = state.scores.preload(&path).await?.id;

        for (uri, body) in [
            ("lyrics/project/check", r#"{"target":0,"source":2}"#),
            ("lyrics/project", r#"{"target":0,"source":2}"#),
            ("lyrics/clear/check", r#"{"track":2}"#),
            ("lyrics/clear", r#"{"track":2,"line":0}"#),
        ] {
            let status = post(&state, format!("/api/score/{id}/{uri}"), body).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
        }
        let status = post(
            &state,
            format!("/api/score/{id}/lyrics/clear"),
            r#"{"track":2,"lines":[0]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        Ok(())
    }
}
