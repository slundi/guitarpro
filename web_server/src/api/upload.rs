use axum::Json;
use axum::body::Bytes;
use axum::extract::{Multipart, State};
use uuid::Uuid;

use crate::api::{ScoreSummary, blocking};
use crate::error::ApiError;
use crate::scores::session_from_bytes;
use crate::state::AppState;

pub async fn handler(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Result<Json<ScoreSummary>, ApiError> {
    let mut file_bytes: Option<Bytes> = None;
    let mut file_name: Option<String> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::bad_request("Invalid multipart data", e.to_string()))?
    {
        if field.name() == Some("file") {
            file_name = field.file_name().map(str::to_owned);
            file_bytes =
                Some(field.bytes().await.map_err(|e| {
                    ApiError::bad_request("Failed to read upload data", e.to_string())
                })?);
        }
    }

    let bytes = file_bytes.ok_or_else(|| {
        ApiError::bad_request("Missing file field", "Upload must include a `file` field")
    })?;

    let name = file_name.ok_or_else(|| {
        ApiError::bad_request("Missing filename", "The `file` field must have a filename")
    })?;

    // The format and size are checked first thing, before any parsing.
    let file_name = name.clone();
    let loaded = blocking(move || Ok(session_from_bytes(bytes, file_name)?)).await?;

    let (track_count, measure_count) = (loaded.track_count(), loaded.measure_count());

    let id = Uuid::new_v4();
    state.sessions.insert(id, loaded).await;

    Ok(Json(ScoreSummary {
        id,
        name,
        track_count,
        measure_count,
    }))
}
