//! SoundFont endpoints for the alphaTab player (Roadmap-web Part 4.1).
//!
//! - `GET /api/soundfont/info` — always 200; tells the frontend whether a
//!   server-side SoundFont is configured so it can fall back to alphaTab's
//!   bundled one without probing the (large) file itself.
//! - `GET /api/soundfont` — streams the configured file (Range-aware via
//!   `ServeFile`), or 404 when none is configured.

use axum::Json;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use tower_http::services::ServeFile;

use crate::http::error::ApiError;
use crate::service::soundfont::{self, SoundFontInfo};
use crate::state::AppState;

/// URL the frontend hands to `api.loadSoundFont()`.
pub const SOUNDFONT_URL: &str = "/api/soundfont";

/// SoundFonts change rarely; let the browser reuse a cached copy for a day
/// (revalidated through `Last-Modified`, which `ServeFile` sets).
const CACHE_CONTROL: &str = "public, max-age=86400";

pub async fn info(State(state): State<AppState>) -> Json<SoundFontInfo> {
    Json(soundfont::describe(
        state.soundfont.as_deref(),
        SOUNDFONT_URL,
    ))
}

pub async fn file(State(state): State<AppState>, request: Request) -> Response {
    let Some(font) = state.soundfont.as_deref() else {
        return ApiError::not_found("no SoundFont configured on the server").into_response();
    };
    let served = match ServeFile::new(&font.path).try_call(request).await {
        Ok(response) => response,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            tracing::warn!(path = %font.path.display(), "configured SoundFont was removed");
            return ApiError::not_found(format!("SoundFont '{}' was removed", font.name))
                .into_response();
        }
        Err(err) => {
            tracing::warn!(path = %font.path.display(), "failed to serve SoundFont: {err}");
            return ApiError::internal(format!("failed to read SoundFont: {err}")).into_response();
        }
    };
    let mut response = served.map(Body::new);
    if response.status().is_success() {
        let headers = response.headers_mut();
        // `.sf3` is already Ogg-compressed; gzipping 20–50 MB burns CPU for
        // nothing and drops `Content-Length`, which the frontend needs for its
        // progress bar. An explicit identity encoding makes `CompressionLayer`
        // leave the response alone.
        headers.insert(
            header::CONTENT_ENCODING,
            HeaderValue::from_static("identity"),
        );
        headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static(CACHE_CONTROL),
        );
    }
    response
}
