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
use serde::Serialize;
use tower_http::services::ServeFile;

use crate::error::ApiError;
use crate::state::AppState;

/// URL the frontend hands to `api.loadSoundFont()`.
pub const SOUNDFONT_URL: &str = "/api/soundfont";

/// SoundFonts change rarely; let the browser reuse a cached copy for a day
/// (revalidated through `Last-Modified`, which `ServeFile` sets).
const CACHE_CONTROL: &str = "public, max-age=86400";

#[derive(Serialize, Debug)]
pub struct SoundFontInfo {
    pub available: bool,
    /// File name, e.g. `FluidR3Mono_GM.sf3`.
    pub name: Option<String>,
    pub size_bytes: Option<u64>,
    /// Where to fetch it from; `None` when unavailable.
    pub url: Option<&'static str>,
}

pub async fn info(State(state): State<AppState>) -> Result<Json<SoundFontInfo>, ApiError> {
    let Some(font) = state.soundfont.as_deref() else {
        return Ok(Json(SoundFontInfo {
            available: false,
            name: None,
            size_bytes: None,
            url: None,
        }));
    };
    // A file deleted after startup is reported as unavailable so the
    // frontend falls back instead of feeding a 404 to the synthesizer.
    let Ok(size) = font.size() else {
        tracing::warn!(path = %font.path.display(), "configured SoundFont is no longer readable");
        return Ok(Json(SoundFontInfo {
            available: false,
            name: Some(font.name.clone()),
            size_bytes: None,
            url: None,
        }));
    };
    Ok(Json(SoundFontInfo {
        available: true,
        name: Some(font.name.clone()),
        size_bytes: Some(size),
        url: Some(SOUNDFONT_URL),
    }))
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
