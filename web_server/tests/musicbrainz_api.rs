//! MusicBrainz metadata endpoints (docs/Roadmap-musicbrainz.md) through the
//! router.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use tower::ServiceExt;
use web_server::http::api_routes;
use web_server::state::AppState;
use web_server::store::musicbrainz::MusicBrainzDb;

async fn get_json(state: &AppState, uri: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .uri(uri)
        .body(Body::empty())
        .expect("request");
    let response = api_routes()
        .with_state(state.clone())
        .oneshot(request)
        .await
        .expect("response");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn status_is_disabled_without_a_database() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = AppState::new(dir.path().to_path_buf());
    let (status, body) = get_json(&state, "/api/musicbrainz/status").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["enabled"], false);
    assert_eq!(body["artists"], 0);
    assert_eq!(body["dump"], Value::Null);
}

#[tokio::test]
async fn status_counts_what_the_database_holds() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path().canonicalize().expect("canonical").join("scores");
    std::fs::create_dir_all(&root).expect("root");
    let db = MusicBrainzDb::open(&dir.path().join("data/musicbrainz.db")).expect("database");
    let in_root = root.join("a.gp5");
    db.connect()
        .expect("connection")
        .execute_batch(&format!(
            "INSERT INTO mb_song (mbid, artist_mbid, title, title_key, source, fetched_at)
                 VALUES ('r1', 'a1', 'Innuendo', 'innuendo', 'dump', 1);
             INSERT INTO file_match (path, confidence, chosen_by, matched_at)
                 VALUES ('{}', 50, 'auto', 1), ('/elsewhere/b.gp5', 90, 'auto', 1);
             INSERT INTO meta (key, value) VALUES ('dump_folder', '20261202-001001');",
            in_root.display()
        ))
        .expect("rows");
    let state = AppState::new(root).with_musicbrainz(Some(db));
    let (status, body) = get_json(&state, "/api/musicbrainz/status").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({
            "enabled": true,
            "artists": 0,
            "albums": 0,
            "songs": 1,
            "files_matched": 1,
            "unsure": 1,
            "queued": 0,
            "dump": { "folder": "20261202-001001", "imported_at": null },
            "crawler": {
                "busy": false,
                "current": null,
                "done": 0,
                "last_error": null,
                "library_queued": 0,
                "requests": 0
            }
        })
    );
}

// ── The crawler, against a fake MusicBrainz ──────────────────────────────────

mod fake {
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::Router;
    use axum::extract::{Path, Query, State};
    use axum::http::StatusCode;
    use axum::response::{IntoResponse, Response};
    use axum::routing::get;
    use serde_json::Value;

    const ARTIST: &str = include_str!("../src/service/musicbrainz/fixtures/artist.json");
    const RELEASE_GROUP: &str =
        include_str!("../src/service/musicbrainz/fixtures/release_group.json");
    const RELEASE_GROUP_SEARCH: &str =
        include_str!("../src/service/musicbrainz/fixtures/release_group_search.json");
    pub const QUEEN: &str = "0383dadf-2a4e-4d10-a46a-e9e041da8eb3";

    pub type Requests = Arc<AtomicUsize>;

    fn json(text: String) -> Response {
        ([("content-type", "application/json")], text).into_response()
    }

    async fn search(
        State(requests): State<Requests>,
        Path(entity): Path<String>,
        Query(query): Query<HashMap<String, String>>,
    ) -> Response {
        requests.fetch_add(1, Ordering::SeqCst);
        let text = query.get("query").cloned().unwrap_or_default();
        match entity.as_str() {
            // No song known: the artist and album are found on their own.
            "recording" => json(r#"{"recordings": []}"#.to_owned()),
            "artist" if text.contains("Queen") => json(format!(
                r#"{{"artists": [{{"id": "{QUEEN}", "name": "Queen", "sort-name": "Queen", "score": 100}}]}}"#
            )),
            "artist" => json(r#"{"artists": []}"#.to_owned()),
            "release-group" => json(RELEASE_GROUP_SEARCH.to_owned()),
            _ => StatusCode::NOT_FOUND.into_response(),
        }
    }

    async fn lookup(
        State(requests): State<Requests>,
        Path((entity, id)): Path<(String, String)>,
    ) -> Response {
        requests.fetch_add(1, Ordering::SeqCst);
        let saved = match entity.as_str() {
            "artist" => ARTIST,
            "release-group" => RELEASE_GROUP,
            _ => return StatusCode::NOT_FOUND.into_response(),
        };
        let mut value: Value = serde_json::from_str(saved).unwrap_or_default();
        value["id"] = Value::String(id);
        json(value.to_string())
    }

    /// Serve it; its base URL and request counter.
    pub async fn start() -> (String, Requests) {
        let requests = Requests::default();
        let app = Router::new()
            .route("/ws/2/{entity}", get(search))
            .route("/ws/2/{entity}/{id}", get(lookup))
            .with_state(Arc::clone(&requests));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("address");
        tokio::spawn(async move { axum::serve(listener, app).await });
        (format!("http://{address}/ws/2"), requests)
    }
}

async fn send_json(state: &AppState, uri: &str, body: Value) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .expect("request");
    let response = api_routes()
        .with_state(state.clone())
        .oneshot(request)
        .await
        .expect("response");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// The status once the crawler has done `done` files (or after 5 s).
async fn status_after(state: &AppState, done: u64) -> Value {
    for _ in 0..500 {
        let (_, status) = get_json(state, "/api/musicbrainz/status").await;
        let idle = status["crawler"]["busy"] == false && status["queued"] == 0;
        if status["crawler"]["done"].as_u64() >= Some(done) && idle {
            return status;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    get_json(state, "/api/musicbrainz/status").await.1
}

#[tokio::test]
async fn the_library_run_and_the_triggers_look_files_up() {
    use std::time::Duration;
    use web_server::service::musicbrainz::client::ClientConfig;
    use web_server::store::index::LibraryIndex;
    use web_server::store::userdata::UserLibrary;

    let (base, requests) = fake::start().await;
    let dir = tempfile::tempdir().expect("temp dir");
    let base_dir = dir.path().canonicalize().expect("canonical");
    let root = base_dir.join("scores");
    std::fs::create_dir_all(&root).expect("root");
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../test");
    // Queen, "All God´s People", album "Innuendo"; and Franck Duhamel.
    std::fs::copy(fixtures.join("dotted-gliss.gp3"), root.join("queen.gp3")).expect("copy");
    std::fs::copy(fixtures.join("Demo v5.gp5"), root.join("demo.gp5")).expect("copy");
    let state = AppState::new(root.clone())
        .with_index(Some(
            LibraryIndex::open(&base_dir.join("index.db")).expect("index"),
        ))
        .with_userdata(Some(
            UserLibrary::open(&base_dir.join("library.db")).expect("user library"),
        ))
        .with_musicbrainz(Some(
            MusicBrainzDb::open(&base_dir.join("musicbrainz.db")).expect("database"),
        ))
        .with_musicbrainz_api(ClientConfig {
            base,
            interval: Duration::ZERO,
            busy_tries: 2,
            busy_pause: Duration::from_millis(1),
            timeout: Duration::from_secs(5),
        });
    state.spawn_sweep();
    send_json(&state, "/api/index/rebuild", json!({ "full": false })).await;

    let (status, started) = send_json(
        &state,
        "/api/musicbrainz/crawl",
        json!({ "action": "start" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(started["files"], 2);
    let after = status_after(&state, 2).await;
    assert_eq!(after["crawler"]["last_error"], Value::Null, "{after}");
    // Queen and its album "Innuendo"; Franck Duhamel isn't on the fake.
    assert_eq!(
        (
            &after["files_matched"],
            &after["artists"],
            &after["albums"],
            &after["songs"]
        ),
        (&json!(1), &json!(1), &json!(1), &json!(0)),
        "{after}"
    );
    assert_eq!(after["crawler"]["library_queued"], 0);
    let asked = requests.load(std::sync::atomic::Ordering::SeqCst);

    // Again: only the unmatched file, answered from the cache.
    let (_, again) = send_json(
        &state,
        "/api/musicbrainz/crawl",
        json!({ "action": "start" }),
    )
    .await;
    assert_eq!(again["files"], 1);
    status_after(&state, 3).await;
    assert_eq!(requests.load(std::sync::atomic::Ordering::SeqCst), asked);
    let (status, stopped) = send_json(
        &state,
        "/api/musicbrainz/crawl",
        json!({ "action": "stop" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(stopped["files"].as_u64() <= Some(1));

    // A search page queues its unmatched hits; starring queues the file.
    get_json(&state, "/api/search").await;
    let searched = status_after(&state, 4).await;
    assert_eq!(searched["queued"], 0, "{searched}");
    let queen = root.join("queen.gp3");
    send_json(
        &state,
        "/api/favorites/add",
        json!({ "path": queen.to_string_lossy() }),
    )
    .await;
    status_after(&state, 5).await;

    let (status, _) = send_json(
        &state,
        "/api/musicbrainz/crawl",
        json!({ "action": "maybe" }),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn the_library_run_needs_the_index_and_musicbrainz() {
    let dir = tempfile::tempdir().expect("temp dir");
    let off = AppState::new(dir.path().to_path_buf());
    let (status, _) = send_json(&off, "/api/musicbrainz/crawl", json!({ "action": "start" })).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let without_index = AppState::new(dir.path().to_path_buf()).with_musicbrainz(Some(
        MusicBrainzDb::open(&dir.path().join("musicbrainz.db")).expect("database"),
    ));
    let (status, body) = send_json(
        &without_index,
        "/api/musicbrainz/crawl",
        json!({ "action": "start" }),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(
        body["detail"]
            .as_str()
            .is_some_and(|detail| detail.contains("index")),
        "{body}"
    );
}
