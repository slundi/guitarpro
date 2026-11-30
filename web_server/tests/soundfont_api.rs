//! Integration tests for the SoundFont endpoints (Roadmap-web Part 4.1).
//!
//! Each test writes a small fake `.sf3` into a temp dir (real SoundFonts are
//! tens of MB and are never committed), routes requests through the real
//! `api_routes()` router and asserts on status, headers and body.

use std::path::Path;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use tower::ServiceExt;
use tower_http::compression::CompressionLayer;

use web_server::http::{SOUNDFONT_URL, api_routes};
use web_server::service::soundfont::SoundFont;
use web_server::state::AppState;

/// Bytes large enough that `CompressionLayer` (32-byte threshold) would
/// otherwise kick in, and compressible so a gzip body would differ.
fn fake_soundfont_bytes() -> Vec<u8> {
    let mut bytes = b"RIFF\0\0\0\0sfbkLIST".to_vec();
    bytes.extend(std::iter::repeat_n(b'A', 4096));
    bytes
}

fn write_font(dir: &Path, name: &str) -> SoundFont {
    let path = dir.join(name);
    std::fs::write(&path, fake_soundfont_bytes()).unwrap();
    SoundFont::from_path(&path).unwrap()
}

fn app(soundfont: Option<SoundFont>) -> axum::Router {
    let state = AppState::new(std::env::temp_dir()).with_soundfont(soundfont);
    api_routes().with_state(state)
}

/// Same router wrapped like `main.rs` does, to check compression behaviour.
fn compressed_app(soundfont: Option<SoundFont>) -> axum::Router {
    app(soundfont).layer(CompressionLayer::new())
}

fn get(uri: &str) -> Request<Body> {
    Request::builder().uri(uri).body(Body::empty()).unwrap()
}

async fn json_body(response: axum::response::Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn info_without_soundfont_reports_unavailable() {
    let response = app(None).oneshot(get("/api/soundfont/info")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["available"], false);
    assert!(body["name"].is_null());
    assert!(body["size_bytes"].is_null());
    assert!(body["url"].is_null());
}

#[tokio::test]
async fn info_with_soundfont_reports_name_size_and_url() {
    let dir = tempfile::tempdir().unwrap();
    let font = write_font(dir.path(), "FluidR3Mono_GM.sf3");

    let response = app(Some(font))
        .oneshot(get("/api/soundfont/info"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["available"], true);
    assert_eq!(body["name"], "FluidR3Mono_GM.sf3");
    assert_eq!(body["size_bytes"], fake_soundfont_bytes().len());
    assert_eq!(body["url"], SOUNDFONT_URL);
}

#[tokio::test]
async fn info_reports_unavailable_when_file_vanished_after_startup() {
    let dir = tempfile::tempdir().unwrap();
    let font = write_font(dir.path(), "gone.sf3");
    std::fs::remove_file(&font.path).unwrap();

    let body = json_body(
        app(Some(font))
            .oneshot(get("/api/soundfont/info"))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(body["available"], false);
    assert_eq!(body["name"], "gone.sf3");
    assert!(body["url"].is_null());
}

#[tokio::test]
async fn file_without_soundfont_is_404_json() {
    let response = app(None).oneshot(get(SOUNDFONT_URL)).await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body = json_body(response).await;
    assert_eq!(body["error"], "Not found");
}

#[tokio::test]
async fn file_streams_exact_bytes_with_length_and_cache_headers() {
    let dir = tempfile::tempdir().unwrap();
    let font = write_font(dir.path(), "MS Basic.sf3");

    let response = app(Some(font)).oneshot(get(SOUNDFONT_URL)).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let headers = response.headers();
    assert_eq!(
        headers[header::CONTENT_LENGTH],
        fake_soundfont_bytes().len().to_string()
    );
    assert_eq!(headers[header::CACHE_CONTROL], "public, max-age=86400");
    assert!(headers.contains_key(header::LAST_MODIFIED));

    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert_eq!(bytes.as_ref(), fake_soundfont_bytes().as_slice());
}

#[tokio::test]
async fn file_is_never_gzipped_so_progress_total_is_known() {
    let dir = tempfile::tempdir().unwrap();
    let font = write_font(dir.path(), "MS Basic.sf3");

    let request = Request::builder()
        .uri(SOUNDFONT_URL)
        .header(header::ACCEPT_ENCODING, "gzip")
        .body(Body::empty())
        .unwrap();
    let response = compressed_app(Some(font)).oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_ENCODING], "identity");
    assert_eq!(
        response.headers()[header::CONTENT_LENGTH],
        fake_soundfont_bytes().len().to_string()
    );
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert_eq!(bytes.as_ref(), fake_soundfont_bytes().as_slice());
}

#[tokio::test]
async fn info_json_is_still_compressible() {
    // Guard: the identity override is scoped to the file response only.
    let dir = tempfile::tempdir().unwrap();
    let font = write_font(dir.path(), "MS Basic.sf3");
    let request = Request::builder()
        .uri("/api/soundfont/info")
        .header(header::ACCEPT_ENCODING, "gzip")
        .body(Body::empty())
        .unwrap();
    let response = compressed_app(Some(font)).oneshot(request).await.unwrap();
    assert_ne!(
        response
            .headers()
            .get(header::CONTENT_ENCODING)
            .map(|value| value.as_bytes()),
        Some(b"identity".as_slice())
    );
}

#[tokio::test]
async fn file_supports_range_requests() {
    let dir = tempfile::tempdir().unwrap();
    let font = write_font(dir.path(), "MS Basic.sf3");

    let request = Request::builder()
        .uri(SOUNDFONT_URL)
        .header(header::RANGE, "bytes=0-3")
        .body(Body::empty())
        .unwrap();
    let response = app(Some(font)).oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert_eq!(bytes.as_ref(), b"RIFF");
}

#[tokio::test]
async fn file_vanished_after_startup_is_404_without_cache_headers() {
    let dir = tempfile::tempdir().unwrap();
    let font = write_font(dir.path(), "gone.sf3");
    std::fs::remove_file(&font.path).unwrap();

    let response = app(Some(font)).oneshot(get(SOUNDFONT_URL)).await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(!response.headers().contains_key(header::CACHE_CONTROL));
}
