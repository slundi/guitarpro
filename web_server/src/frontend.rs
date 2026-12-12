//! The full router: the API ([`crate::http::api_routes`]) plus the frontend.
//!
//! Without the `embed` feature the frontend is read from `frontend/dist/`
//! on disk (dev mode). With it the files are bundled into the binary at
//! compile time: build the frontend first (`pnpm --dir web_server/frontend
//! build`), then `cargo build -p web_server --features embed`.

use axum::Router;
use tower_http::compression::CompressionLayer;
use tower_http::cors::CorsLayer;

use crate::http;
use crate::state::AppState;

/// The router serving `state`. `port` is the one it listens on: with the
/// `embed` feature, only pages from `http://localhost:<port>` and
/// `http://127.0.0.1:<port>` may call the API from a browser.
pub fn router(state: AppState, port: u16) -> Router {
    app(state).layer(cors(port)).layer(CompressionLayer::new())
}

/// Dev mode: any page may call the API (Vite's dev server runs on another
/// port).
#[cfg(not(feature = "embed"))]
fn cors(_port: u16) -> CorsLayer {
    CorsLayer::permissive()
}

/// The API and the frontend without CORS or compression, for a client
/// that is the only one able to reach the router and whose requests are
/// all same-origin: the desktop app's custom protocol.
#[cfg(not(feature = "embed"))]
pub fn app(state: AppState) -> Router {
    use tower_http::services::{ServeDir, ServeFile};

    let dist = concat!(env!("CARGO_MANIFEST_DIR"), "/frontend/dist");
    let index = concat!(env!("CARGO_MANIFEST_DIR"), "/frontend/dist/index.html");

    if !std::path::Path::new(dist).exists() {
        tracing::warn!(
            path = dist,
            "frontend/dist not found — run `pnpm build` in web_server/frontend/ first"
        );
    }

    http::api_routes()
        .fallback_service(ServeDir::new(dist).fallback(ServeFile::new(index)))
        .with_state(state)
}

#[cfg(feature = "embed")]
mod embedded {
    use rust_embed::RustEmbed;

    #[derive(RustEmbed)]
    #[folder = "frontend/dist/"]
    pub struct Assets;
}

/// `Cache-Control` for a frontend file. Vite names its bundles
/// `assets/<name>-<hash>.<ext>`: a new build gets new names, so those can be
/// cached for good. Everything else (index.html, the fonts and SoundFont
/// under `assets/font/`, `assets/soundfont/`) keeps its name across builds
/// and is revalidated, so a server upgrade is picked up.
#[cfg(any(feature = "embed", test))]
fn cache_control(path: &str) -> &'static str {
    let hashed = path
        .strip_prefix("assets/")
        .filter(|name| !name.contains('/'))
        .and_then(|name| name.rsplit_once('.'))
        .and_then(|(stem, _)| stem.rsplit_once('-'))
        .is_some_and(|(_, hash)| {
            hash.len() >= 8
                && hash
                    .chars()
                    .all(|letter| letter.is_ascii_alphanumeric() || letter == '_' || letter == '-')
        });
    if hashed {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    }
}

/// Only pages from `http://localhost:<port>` and `http://127.0.0.1:<port>`
/// may call the API from a browser.
#[cfg(feature = "embed")]
fn cors(port: u16) -> CorsLayer {
    use axum::http::{HeaderValue, Method, header};

    let origins: Vec<HeaderValue> = [
        format!("http://localhost:{port}"),
        format!("http://127.0.0.1:{port}"),
    ]
    .into_iter()
    .filter_map(|origin| origin.parse().ok())
    .collect();

    CorsLayer::new()
        .allow_origin(origins)
        .allow_methods([Method::GET, Method::POST])
        .allow_headers([header::CONTENT_TYPE])
}

/// The API and the frontend without CORS or compression, for a client
/// that is the only one able to reach the router and whose requests are
/// all same-origin: the desktop app's custom protocol.
#[cfg(feature = "embed")]
pub fn app(state: AppState) -> Router {
    use axum::{
        body::Body,
        http::{StatusCode, Uri, header},
        response::{IntoResponse, Response},
        routing::get,
    };
    use embedded::Assets;

    // The embedded data is borrowed from the binary (`Cow::Borrowed`):
    // `Body::from` serves it without a copy.
    fn serve_asset(path: &str) -> Response {
        match Assets::get(path) {
            Some(content) => {
                let mime = mime_guess::from_path(path).first_or_octet_stream();
                (
                    [
                        (header::CONTENT_TYPE, mime.as_ref().to_string()),
                        (header::CACHE_CONTROL, cache_control(path).to_string()),
                    ],
                    Body::from(content.data),
                )
                    .into_response()
            }
            None => match Assets::get("index.html") {
                Some(index) => (
                    [
                        (header::CONTENT_TYPE, "text/html; charset=utf-8".to_string()),
                        (header::CACHE_CONTROL, "no-cache".to_string()),
                    ],
                    Body::from(index.data),
                )
                    .into_response(),
                None => (StatusCode::NOT_FOUND, "index.html not embedded").into_response(),
            },
        }
    }

    async fn static_handler(uri: Uri) -> impl IntoResponse {
        let path = uri.path().trim_start_matches('/');
        let path = if path.is_empty() { "index.html" } else { path };
        serve_asset(path)
    }

    http::api_routes()
        .fallback(get(static_handler))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::cache_control;
    use axum::http::{Request, StatusCode, header};
    use tower::ServiceExt;

    const FOREVER: &str = "public, max-age=31536000, immutable";

    #[test]
    fn vite_bundles_are_cached_for_good() {
        assert_eq!(cache_control("assets/index-fzztazLi.js"), FOREVER);
        assert_eq!(cache_control("assets/alphaTab.worker-BQCj0a_w.js"), FOREVER);
        assert_eq!(cache_control("assets/style-0123abcd.css"), FOREVER);
    }

    #[test]
    fn files_that_keep_their_name_are_revalidated() {
        for path in [
            "index.html",
            "assets/soundfont/sonivox.sf3",
            "assets/font/Bravura.woff2",
            // No hash, or one too short to be Vite's.
            "assets/logo.svg",
            "assets/my-icon.png",
            "favicon-12345678.ico",
        ] {
            assert_eq!(cache_control(path), "no-cache", "{path}");
        }
    }

    #[tokio::test]
    async fn the_page_and_the_api_share_one_router() -> Result<(), Box<dyn std::error::Error>> {
        let router = super::router(crate::state::AppState::new("/".into()), 3000);

        let page = router
            .clone()
            .oneshot(Request::get("/").body(axum::body::Body::empty())?)
            .await?;
        assert_eq!(page.status(), StatusCode::OK);
        let content_type = page
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert!(content_type.starts_with("text/html"), "{content_type}");

        let api = router
            .oneshot(Request::get("/api/soundfont/info").body(axum::body::Body::empty())?)
            .await?;
        assert_eq!(api.status(), StatusCode::OK);
        Ok(())
    }
}
