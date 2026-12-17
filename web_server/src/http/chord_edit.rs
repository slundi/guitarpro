//! Chord symbols written into an open score's file (Roadmap-web 22.6): a
//! track's removed, the detected ones saved in their place, chords set or
//! removed by hand.

use axum::Json;
use axum::extract::State;

use super::extract::Session;
use crate::http::error::ApiError;
use crate::service::chord_edit::{self, ChordsEdited, ChordsRequest, ChordsSaved};
use crate::service::file_edit::EditCheck;
use crate::state::AppState;

/// `POST /api/score/:id/chords/check`, the body of a save: what writing the
/// chords would do, without writing: `{ tracks: [{ track, name, set,
/// diagrams, replaced, removed }] }` with `format, lossy, backup, changed,
/// timeline_changed`. 400 for nothing to do, a name the editor doesn't
/// know, a diagram that doesn't fit, no beat there, a drum track, a beat
/// changed twice or a MuseScore file; 403 when editing is off, 409 when the
/// file changed on disk.
pub async fn check(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<ChordsRequest>,
) -> Result<Json<EditCheck<ChordsEdited>>, ApiError> {
    let checked =
        chord_edit::check(&state.metadata, &state.root, session.into_inner(), req).await?;
    Ok(Json(checked))
}

/// `POST /api/score/:id/chords { clear: [tracks], changes: [{ track, bar,
/// voice, onset, chord: { name, diagram?: { frets, first_fret } } | null }],
/// accept }`: the tracks in `clear` lose every chord, then each beat gets
/// its chord or loses it: the check's outcome with `backup, warnings?`.
/// 400, 403 and 409 as the check, and 400 for other tracks that change and
/// `accept` doesn't hold.
pub async fn save(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<ChordsRequest>,
) -> Result<Json<ChordsSaved>, ApiError> {
    let saved = chord_edit::save(&state.metadata, &state.root, session.into_inner(), req).await?;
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
    async fn chord_edits_need_editing() -> Result<(), crate::service::error::ServiceError> {
        let state = AppState::new("/".into());
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Chords.gp5");
        let id = state.scores.preload(&path).await?.id;
        let body = r#"{"clear":[0],"changes":[{"track":0,"bar":0,"voice":0,"onset":0,"chord":{"name":"Am","diagram":{"frets":[0,1,2,2,0,-1],"first_fret":1}}}]}"#;
        for uri in ["chords/check", "chords"] {
            let status = post(&state, format!("/api/score/{id}/{uri}"), body).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
        }
        let status = post(
            &state,
            format!("/api/score/{id}/chords"),
            r#"{"clear":[0],"tracks":[1]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        Ok(())
    }
}
