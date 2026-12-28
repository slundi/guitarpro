//! `/api/audio/*`: indexing the audio folders and searching them.

use std::path::Path;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use serde_json::{Value, json};
use tower::ServiceExt;
use web_server::http::api_routes;
use web_server::state::AppState;
use web_server::store::index::LibraryIndex;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// A silent WAV: a tenth of a second, 8 kHz mono.
fn wav(path: &Path) -> std::io::Result<()> {
    let mut bytes = b"RIFF".to_vec();
    bytes.extend(1636u32.to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend([1u16, 1].iter().flat_map(|half| half.to_le_bytes()));
    bytes.extend(8000u32.to_le_bytes());
    bytes.extend(16000u32.to_le_bytes());
    bytes.extend([2u16, 16].iter().flat_map(|half| half.to_le_bytes()));
    bytes.extend(b"data");
    bytes.extend(1600u32.to_le_bytes());
    bytes.extend([0; 1600]);
    std::fs::write(path, bytes)
}

async fn call(
    app: &Router,
    request: Request<Body>,
) -> Result<(StatusCode, String), Box<dyn std::error::Error>> {
    let response = app.clone().oneshot(request).await?;
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await?;
    Ok((status, String::from_utf8(body.to_vec())?))
}

async fn get(app: &Router, uri: &str) -> Result<(StatusCode, Value), Box<dyn std::error::Error>> {
    let (status, body) = call(app, Request::get(uri).body(Body::empty())?).await?;
    Ok((status, serde_json::from_str(&body)?))
}

fn rebuild() -> Result<Request<Body>, axum::http::Error> {
    Request::post("/api/audio/index")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "full": false }).to_string()))
}

fn app(dir: &Path, roots: Vec<std::path::PathBuf>) -> Result<Router, Box<dyn std::error::Error>> {
    let index = LibraryIndex::open(&dir.join("index.db"))?;
    let state = AppState::new(dir.to_path_buf())
        .with_index(Some(index))
        .with_audio_roots(roots);
    Ok(api_routes().with_state(state))
}

#[tokio::test]
async fn audio_folders_are_indexed_and_searched() -> TestResult {
    let dir = tempfile::tempdir()?;
    let music = dir.path().canonicalize()?.join("music");
    std::fs::create_dir_all(&music)?;
    wav(&music.join("Deep Purple - Hush.wav"))?;
    let app = app(dir.path(), vec![music])?;

    let (status, before) = get(&app, "/api/audio/index").await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        (&before["enabled"], &before["files"]),
        (&json!(true), &json!(0))
    );

    let (status, events) = call(&app, rebuild()?).await?;
    assert_eq!(status, StatusCode::OK);
    assert!(events.contains(r#""type":"progress""#), "{events}");
    assert!(events.contains(r#""type":"done""#), "{events}");

    let (_, after) = get(&app, "/api/audio/index").await?;
    assert_eq!(after["files"], 1);
    assert!(after["last_run"].is_i64());

    let (status, found) = get(&app, "/api/audio/search?q=purple%20HUSH").await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(found["results"][0]["duration_ms"], 100);
    let (_, none) = get(&app, "/api/audio/search?q=metallica").await?;
    assert_eq!(none["results"], json!([]));
    Ok(())
}

#[tokio::test]
async fn without_audio_folders_the_index_is_unavailable() -> TestResult {
    let dir = tempfile::tempdir()?;
    let app = app(dir.path(), Vec::new())?;
    let (status, shown) = get(&app, "/api/audio/index").await?;
    assert_eq!((status, &shown["enabled"]), (StatusCode::OK, &json!(false)));
    let (status, _) = call(&app, rebuild()?).await?;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let (status, _) = get(&app, "/api/audio/search?q=a").await?;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    Ok(())
}
