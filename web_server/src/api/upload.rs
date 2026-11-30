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

#[cfg(test)]
mod tests {
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode, header};
    use tower::ServiceExt;

    use crate::api::api_routes;
    use crate::state::AppState;

    const BOUNDARY: &str = "XBOUNDARYX";

    /// POST a multipart body with one part (`name`, optional `filename`).
    async fn upload(
        name: &str,
        filename: Option<&str>,
        data: &[u8],
    ) -> (StatusCode, serde_json::Value) {
        let disposition = match filename {
            Some(filename) => format!("form-data; name=\"{name}\"; filename=\"{filename}\""),
            None => format!("form-data; name=\"{name}\""),
        };
        let mut body = format!(
            "--{BOUNDARY}\r\nContent-Disposition: {disposition}\r\nContent-Type: application/octet-stream\r\n\r\n"
        )
        .into_bytes();
        body.extend_from_slice(data);
        body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
        let request = Request::post("/api/score/upload")
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={BOUNDARY}"),
            )
            .body(Body::from(body))
            .unwrap_or_default();
        let router = api_routes().with_state(AppState::new("/".into()));
        let response = router
            .oneshot(request)
            .await
            .unwrap_or_else(|never| match never {});
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1 << 16)
            .await
            .unwrap_or_default();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }

    #[tokio::test]
    async fn an_upload_opens_a_session() {
        let demo = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5"),
        )
        .unwrap_or_default();
        let (status, json) = upload("file", Some("Demo v5.gp5"), &demo).await;
        assert_eq!(status, StatusCode::OK, "{json}");
        assert_eq!(json["name"], "Demo v5.gp5");
        assert_eq!(json["track_count"], 5);
        assert_eq!(json["measure_count"], 49);
    }

    #[tokio::test]
    async fn uploads_without_a_file_or_a_name_are_refused() {
        let (status, json) = upload("other", Some("a.gp5"), b"x").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["error"], "Missing file field");
        let (status, json) = upload("file", None, b"x").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["error"], "Missing filename");
    }

    #[tokio::test]
    async fn uploads_of_other_formats_or_garbage_are_refused() {
        let (status, json) = upload("file", Some("notes.txt"), b"x").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["error"], "Unsupported format");
        let (status, json) = upload("file", Some("broken.gp5"), b"not a score").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["error"], "Parse error");
    }
}
