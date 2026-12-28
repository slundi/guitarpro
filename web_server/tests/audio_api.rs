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
use web_server::store::userdata::UserLibrary;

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
        .with_userdata(Some(UserLibrary::open(&dir.join("library.db"))?))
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

fn send(method: &str, uri: &str, body: &Value) -> Result<Request<Body>, axum::http::Error> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
}

/// A constant or variable bitrate MP3 of silent frames at 44.1 kHz.
fn mp3(path: &Path, frames: &[(u8, usize)]) -> std::io::Result<()> {
    let mut bytes = Vec::new();
    for &(index, length) in frames {
        let mut frame = vec![0; length];
        frame[..4].copy_from_slice(&[0xFF, 0xFB, index << 4, 0x00]);
        bytes.extend(frame);
    }
    std::fs::write(path, bytes)
}

async fn ranged(
    app: &Router,
    uri: &str,
    range: &str,
) -> Result<(StatusCode, header::HeaderMap, Vec<u8>), Box<dyn std::error::Error>> {
    let mut request = Request::get(uri);
    if !range.is_empty() {
        request = request.header(header::RANGE, range);
    }
    let response = app.clone().oneshot(request.body(Body::empty())?).await?;
    let (status, headers) = (response.status(), response.headers().clone());
    let body = to_bytes(response.into_body(), usize::MAX).await?;
    Ok((status, headers, body.to_vec()))
}

#[tokio::test]
async fn a_recording_is_offered_linked_served_and_followed() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let music = root.join("music");
    std::fs::create_dir_all(&music)?;
    // The score only needs a name: an unreadable one has none of its own.
    let score = root.join("Deep Purple - Hush.gp5");
    std::fs::write(&score, b"not a score")?;
    let recording = music.join("Deep Purple - Hush.wav");
    wav(&recording)?;
    mp3(
        &music.join("other.mp3"),
        &[[(9, 417); 8], [(5, 208); 8]].concat(),
    )?;
    let app = app(&root, vec![music.clone()])?;
    call(&app, rebuild()?).await?;

    let score_path = score.to_str().ok_or("path")?;
    let query = format!("?path={}", score_path.replace(' ', "%20"));
    let (status, offered) = get(&app, &format!("/api/audio/candidates{query}")).await?;
    assert_eq!(status, StatusCode::OK, "{offered}");
    assert_eq!(offered["candidates"][0]["reason"], "name", "{offered}");
    let id = offered["candidates"][0]["id"].clone();

    let body = json!({ "path": score_path, "active": true });
    let (status, _) = call(&app, send("PUT", "/api/audio/links", &body)?).await?;
    assert_eq!(status, StatusCode::NOT_FOUND, "nothing linked yet");
    let body = json!({ "path": score_path, "audio_id": id, "active": true });
    let (status, text) = call(&app, send("PUT", "/api/audio/links", &body)?).await?;
    assert_eq!(status, StatusCode::NO_CONTENT, "{text}");

    let (_, shown) = get(&app, &format!("/api/audio/links{query}")).await?;
    let link = &shown["links"][0];
    assert_eq!(
        (&link["active"], &link["is_default"], &link["missing"]),
        (&json!(true), &json!(true), &json!(false)),
        "{shown}"
    );

    // Its sync map is saved; one going back is refused.
    let audio_path = link["path"].clone();
    let anchor =
        |bar: u32, ms: f64| json!({ "bar": bar, "occurrence": 0, "position": 0, "ms": ms });
    let sync = |anchors: Value| {
        json!({ "path": score_path, "audio_path": audio_path, "tempo_factor": 1.5,
                "anchors": anchors, "bar_count": 12 })
    };
    let back = sync(json!([anchor(0, 500.0), anchor(1, 400.0)]));
    let (status, _) = call(&app, send("PUT", "/api/audio/links/sync", &back)?).await?;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let good = sync(json!([anchor(0, -250.0), anchor(4, 9000.0)]));
    let (status, text) = call(&app, send("PUT", "/api/audio/links/sync", &good)?).await?;
    assert_eq!(status, StatusCode::NO_CONTENT, "{text}");
    let (_, synced) = get(&app, &format!("/api/audio/links{query}")).await?;
    let synced = &synced["links"][0];
    assert_eq!(
        (&synced["tempo_factor"], &synced["bar_count"]),
        (&json!(1.5), &json!(12))
    );
    assert_eq!(synced["anchors"][1]["ms"], 9000.0, "{synced}");

    // Served as it is, whole and in part.
    let uri = format!("/api/audio/file/{id}");
    let file = std::fs::read(&recording)?;
    let (status, headers, served) = ranged(&app, &uri, "").await?;
    assert_eq!((status, &served), (StatusCode::OK, &file));
    assert_eq!(headers[header::CONTENT_TYPE], "audio/wav");
    let (status, headers, part) = ranged(&app, &uri, "bytes=4-11").await?;
    assert_eq!(
        (status, part.as_slice()),
        (StatusCode::PARTIAL_CONTENT, &file[4..12])
    );
    assert_eq!(
        headers[header::CONTENT_RANGE],
        format!("bytes 4-11/{}", file.len())
    );
    let (status, _, _) = ranged(&app, &uri, "bytes=999999-").await?;
    assert_eq!(status, StatusCode::RANGE_NOT_SATISFIABLE);

    // The VBR file comes wrapped in MP4, ranges across the header too.
    let (_, all) = get(&app, "/api/audio/search?q=other").await?;
    let uri = format!("/api/audio/file/{}", all["results"][0]["id"]);
    let (status, headers, whole) = ranged(&app, &uri, "").await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "audio/mp4");
    assert_eq!(&whole[4..8], b"ftyp");
    let media = std::fs::read(music.join("other.mp3"))?;
    assert!(whole.ends_with(&media));
    let at = whole.len() - media.len() - 20;
    let (status, _, part) = ranged(&app, &uri, &format!("bytes={at}-{}", at + 39)).await?;
    assert_eq!(
        (status, part.as_slice()),
        (StatusCode::PARTIAL_CONTENT, &whole[at..at + 40])
    );
    let (_, _, tail) = ranged(&app, &uri, "bytes=-10").await?;
    assert_eq!(tail.as_slice(), &whole[whole.len() - 10..]);

    // A moved recording is found again once indexed.
    std::fs::rename(&recording, music.join("Hush (moved).wav"))?;
    let (_, gone) = get(&app, &format!("/api/audio/links{query}")).await?;
    assert_eq!(gone["links"][0]["missing"], true, "{gone}");
    call(&app, rebuild()?).await?;
    let (_, found) = get(&app, &format!("/api/audio/links{query}")).await?;
    assert_eq!(found["links"][0]["missing"], false, "{found}");
    let path = found["links"][0]["path"].clone();
    assert!(
        path.as_str()
            .is_some_and(|path| path.ends_with("Hush (moved).wav"))
    );

    let body = json!({ "path": score_path, "audio_path": path });
    let (status, text) = call(&app, send("DELETE", "/api/audio/links", &body)?).await?;
    assert_eq!(status, StatusCode::NO_CONTENT, "{text}");
    let (_, empty) = get(&app, &format!("/api/audio/links{query}")).await?;
    assert_eq!(empty["links"], json!([]));
    let (status, _, _) = ranged(&app, "/api/audio/file/999", "").await?;
    assert_eq!(status, StatusCode::NOT_FOUND);
    Ok(())
}
