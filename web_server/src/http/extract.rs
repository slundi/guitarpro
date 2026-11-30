//! Request extractors shared by the handlers.

use std::ops::Deref;
use std::sync::Arc;

use axum::extract::{FromRequestParts, Path};
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use uuid::Uuid;

use crate::http::error::ApiError;
use crate::service::score_file::LoadedFile;
use crate::state::AppState;

/// The open session named by the route's `{id}`, marked as accessed; a 404
/// when there's none (a 400 when the id isn't a UUID).
pub struct Session(pub Arc<LoadedFile>);

impl Session {
    pub fn into_inner(self) -> Arc<LoadedFile> {
        self.0
    }
}

impl Deref for Session {
    type Target = LoadedFile;

    fn deref(&self) -> &LoadedFile {
        &self.0
    }
}

impl FromRequestParts<AppState> for Session {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Response> {
        let Path(id) = Path::<Uuid>::from_request_parts(parts, state)
            .await
            .map_err(IntoResponse::into_response)?;
        state
            .scores
            .session(id)
            .await
            .map(Session)
            .map_err(|err| ApiError::from(err).into_response())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use axum::routing::get;
    use tower::ServiceExt;

    async fn file_name(session: Session) -> String {
        session.file_name.clone()
    }

    async fn status_of(state: AppState, uri: &str) -> StatusCode {
        let router = Router::new()
            .route("/score/{id}", get(file_name))
            .with_state(state);
        let request = Request::get(uri).body(Body::empty()).unwrap_or_default();
        router
            .oneshot(request)
            .await
            .map(|response| response.status())
            .unwrap_or_else(|never| match never {})
    }

    #[tokio::test]
    async fn a_session_is_found_by_its_id() -> Result<(), crate::service::error::ServiceError> {
        let state = AppState::new("/".into());
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/let-ring.gp");
        let summary = state.scores.preload(&path).await?;
        let uri = format!("/score/{}", summary.id);
        assert_eq!(status_of(state.clone(), &uri).await, StatusCode::OK);
        assert_eq!(
            status_of(state.clone(), &format!("/score/{}", Uuid::new_v4())).await,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            status_of(state, "/score/not-a-uuid").await,
            StatusCode::BAD_REQUEST
        );
        Ok(())
    }
}
