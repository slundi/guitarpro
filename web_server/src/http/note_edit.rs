//! The web editor's note edits written into an open score's file
//! (docs/Roadmap-editor.md, phase 3).

use axum::Json;
use axum::extract::State;

use super::extract::Session;
use crate::http::error::ApiError;
use crate::service::file_edit::EditCheck;
use crate::service::note_edit::{self, NotesEdited, NotesRequest, NotesSaved};
use crate::state::AppState;

/// `POST /api/score/:id/notes/check`, the body of a save: what writing the
/// edits would do, without writing: `{ tracks: [{ track, name, bars }] }`
/// with `format, lossy, backup, changed, timeline_changed`. 400 for nothing
/// to do, an operation with no place in the score or bars the format can't
/// keep; 403 when editing is off, 409 when the file changed on disk.
pub async fn check(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<NotesRequest>,
) -> Result<Json<EditCheck<NotesEdited>>, ApiError> {
    let checked = note_edit::check(&state.metadata, &state.root, session.into_inner(), req).await?;
    Ok(Json(checked))
}

/// `POST /api/score/:id/notes { ops: [{ kind, at: { track, staff, bar,
/// voice, beat }, … }], accept }` (`guitarpro::edit::notes::Op`): the edits
/// written into the file: the check's outcome with `backup, warnings?`.
/// 400, 403 and 409 as the check, and 400 for other changes `accept`
/// doesn't hold.
pub async fn save(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<NotesRequest>,
) -> Result<Json<NotesSaved>, ApiError> {
    let saved = note_edit::save(&state.metadata, &state.root, session.into_inner(), req).await?;
    Ok(Json(saved))
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use tower::ServiceExt;

    use crate::state::AppState;

    #[tokio::test]
    async fn note_edits_need_editing() -> Result<(), crate::service::error::ServiceError> {
        let state = AppState::new("/".into());
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Chords.gp5");
        let id = state.scores.preload(&path).await?.id;
        let body = r#"{"ops":[{"kind":"removeNote","at":{"track":0,"staff":0,"bar":0,"voice":0,"beat":0},"string":1}]}"#;
        for uri in ["notes/check", "notes"] {
            let request = Request::post(format!("/api/score/{id}/{uri}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body))
                .unwrap_or_default();
            let status = crate::http::api_routes()
                .with_state(state.clone())
                .oneshot(request)
                .await
                .unwrap_or_else(|never| match never {})
                .status();
            assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
        }
        Ok(())
    }
}
