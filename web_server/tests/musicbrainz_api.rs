//! MusicBrainz metadata endpoints (docs/Roadmap-musicbrainz.md) through the
//! router.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use tower::ServiceExt;
use web_server::http::api_routes;
use web_server::service::musicbrainz::dump::import::DumpConfig;
use web_server::state::AppState;
use web_server::store::musicbrainz::MusicBrainzDb;

/// A dump base nothing listens on: the status's background "latest dump"
/// check never reaches data.metabrainz.org from the tests.
fn offline_dump() -> DumpConfig {
    DumpConfig {
        base: "http://127.0.0.1:1/json-dumps".to_owned(),
        ..DumpConfig::default()
    }
}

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
    let state = AppState::new(root)
        .with_musicbrainz(Some(db))
        .with_dump(offline_dump());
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
            },
            "import": {
                "running": false,
                "folder": null,
                "pass": null,
                "step": 0,
                "received": 0,
                "size": null,
                "decoded": 0,
                "decoded_size": null,
                "lines": 0,
                "kept": 0,
                "outcome": null,
                "error": null,
                "latest": null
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
        })
        .with_dump(offline_dump());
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

// ── Phase 3: what a score is, covers ─────────────────────────────────────────

const QUEEN: &str = "0383dadf-2a4e-4d10-a46a-e9e041da8eb3";
const INNUENDO: &str = "daf57856-a734-3441-b0fd-26aa5f28ca64";
const SONG: &str = "2cb525eb-6ebd-43f6-9baf-36d8b0713e0c";

/// A fake Cover Art Archive: Innuendo's cover, 404 for the rest; how many
/// times it was asked.
async fn fake_archive() -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    use axum::extract::{Path, State};
    use axum::response::{IntoResponse, Response};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    async fn front(State(hits): State<Arc<AtomicUsize>>, Path(id): Path<String>) -> Response {
        hits.fetch_add(1, Ordering::SeqCst);
        if id == INNUENDO {
            ([("content-type", "image/jpeg")], vec![0xD8_u8; 64]).into_response()
        } else {
            StatusCode::NOT_FOUND.into_response()
        }
    }
    let hits = Arc::new(AtomicUsize::new(0));
    let app = axum::Router::new()
        .route("/release-group/{id}/front-250", axum::routing::get(front))
        .with_state(Arc::clone(&hits));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move { axum::serve(listener, app).await });
    (format!("http://{address}"), hits)
}

struct Matched {
    _dir: tempfile::TempDir,
    root: std::path::PathBuf,
    state: AppState,
    archive_hits: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

/// Queen's "All God´s People" (album Innuendo) in the root, matched; the
/// Demo score in the root, not matched; covers from a fake archive.
async fn matched() -> Matched {
    use std::time::Duration;
    use web_server::service::musicbrainz::covers::CoverConfig;
    use web_server::store::userdata::UserLibrary;

    let (base, archive_hits) = fake_archive().await;
    let dir = tempfile::tempdir().expect("temp dir");
    let base_dir = dir.path().canonicalize().expect("canonical");
    let root = base_dir.join("scores");
    std::fs::create_dir_all(&root).expect("root");
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../test");
    std::fs::copy(fixtures.join("dotted-gliss.gp3"), root.join("queen.gp3")).expect("copy");
    std::fs::copy(fixtures.join("Demo v5.gp5"), root.join("demo.gp5")).expect("copy");
    let db = MusicBrainzDb::open(&base_dir.join("musicbrainz.db")).expect("database");
    db.connect()
        .expect("connection")
        .execute_batch(&format!(
            "INSERT INTO mb_artist (mbid, name, name_key, type, country, area, genres, links, source, fetched_at)
                 VALUES ('{QUEEN}', 'Queen', 'queen', 'Group', 'GB', 'United Kingdom', '[\"rock\",\"glam rock\"]',
                         '[{{\"type\":\"wikidata\",\"url\":\"https://www.wikidata.org/wiki/Q15862\"}}]', 'api', 1);
             INSERT INTO mb_album (mbid, artist_mbid, title, title_key, primary_type, year, genres, source, fetched_at)
                 VALUES ('{INNUENDO}', '{QUEEN}', 'Innuendo', 'innuendo', 'Album', 1991, '[\"art rock\"]', 'api', 1);
             INSERT INTO mb_song (mbid, artist_mbid, title, title_key, length_ms, year, album_mbid, source, fetched_at)
                 VALUES ('{SONG}', '{QUEEN}', 'All God’s People', 'allgodspeople', 235000, 1991, '{INNUENDO}', 'api', 1);
             INSERT INTO file_match (path, artist_mbid, album_mbid, song_mbid, confidence, chosen_by, matched_at)
                 VALUES ('{}', '{QUEEN}', '{INNUENDO}', '{SONG}', 100, 'auto', 1);",
            root.join("queen.gp3").display()
        ))
        .expect("rows");
    let state = AppState::new(root.clone())
        .with_userdata(Some(
            UserLibrary::open(&base_dir.join("library.db")).expect("user library"),
        ))
        .with_musicbrainz(Some(db))
        .with_covers(CoverConfig {
            base,
            dir: Some(base_dir.join("covers")),
            cap_bytes: 1024 * 1024,
            interval: Duration::ZERO,
            timeout: Duration::from_secs(5),
        });
    Matched {
        _dir: dir,
        root,
        state,
        archive_hits,
    }
}

async fn open(state: &AppState, path: &std::path::Path) -> String {
    let (status, opened) = send_json(
        state,
        "/api/score/open",
        json!({ "path": path.to_string_lossy() }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{opened}");
    opened["id"].as_str().unwrap_or_default().to_owned()
}

#[tokio::test]
async fn an_opened_score_shows_what_musicbrainz_knows() {
    let setup = matched().await;
    let id = open(&setup.state, &setup.root.join("queen.gp3")).await;
    let (status, details) = get_json(&setup.state, &format!("/api/score/{id}/musicbrainz")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(details["state"], "matched");
    assert_eq!(
        (&details["confidence"], &details["unsure"]),
        (&json!(100), &json!(false))
    );
    assert_eq!(details["artist"]["name"], "Queen");
    assert_eq!(details["artist"]["type"], "Group");
    assert_eq!(details["artist"]["country"], "GB");
    assert_eq!(details["artist"]["genres"], json!(["rock", "glam rock"]));
    assert_eq!(details["artist"]["links"][0]["type"], "wikidata");
    assert_eq!(
        (&details["album"]["title"], &details["album"]["year"]),
        (&json!("Innuendo"), &json!(1991))
    );
    assert_eq!(details["song"]["length_ms"], 235_000);
    assert_eq!(details["song"]["genres"], Value::Null, "not fetched yet");

    // Not matched: queued by opening it (no crawler runs here).
    let other = open(&setup.state, &setup.root.join("demo.gp5")).await;
    let mut state = Value::Null;
    for _ in 0..100 {
        state = get_json(&setup.state, &format!("/api/score/{other}/musicbrainz"))
            .await
            .1["state"]
            .clone();
        if state == "queued" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(state, "queued");
    let (status, _) = get_json(
        &setup.state,
        "/api/score/00000000-0000-0000-0000-000000000000/musicbrainz",
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn covers_are_served_then_kept() {
    use std::sync::atomic::Ordering;

    let setup = matched().await;
    let request = Request::builder()
        .uri(format!("/api/musicbrainz/cover/{INNUENDO}"))
        .body(Body::empty())
        .expect("request");
    let response = api_routes()
        .with_state(setup.state.clone())
        .oneshot(request)
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-type"], "image/jpeg");
    assert!(
        response.headers()["cache-control"]
            .to_str()
            .is_ok_and(|value| value.starts_with("public"))
    );
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    assert_eq!(bytes.len(), 64);
    get_json(&setup.state, &format!("/api/musicbrainz/cover/{INNUENDO}")).await;
    assert_eq!(
        setup.archive_hits.load(Ordering::SeqCst),
        1,
        "kept in the folder"
    );

    // An album the database doesn't know is never asked for.
    let (status, body) = get_json(&setup.state, &format!("/api/musicbrainz/cover/{QUEEN}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(setup.archive_hits.load(Ordering::SeqCst), 1);
    let off = AppState::new(setup.root.clone());
    let (status, _) = get_json(&off, &format!("/api/musicbrainz/cover/{INNUENDO}")).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn rows_carry_the_cover_of_their_album() {
    let setup = matched().await;
    for name in ["queen.gp3", "demo.gp5"] {
        let path = setup.root.join(name);
        send_json(
            &setup.state,
            "/api/favorites/add",
            json!({ "path": path.to_string_lossy() }),
        )
        .await;
    }
    let (_, favorites) = get_json(&setup.state, "/api/favorites").await;
    let covers: Vec<(String, Value)> = favorites
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|favorite| {
            (
                favorite["path"]
                    .as_str()
                    .unwrap_or_default()
                    .rsplit('/')
                    .next()
                    .unwrap_or_default()
                    .to_owned(),
                favorite.get("cover").cloned().unwrap_or(Value::Null),
            )
        })
        .collect();
    assert!(
        covers.contains(&("queen.gp3".to_owned(), json!(INNUENDO))),
        "{covers:?}"
    );
    assert!(
        covers.contains(&("demo.gp5".to_owned(), Value::Null)),
        "{covers:?}"
    );
}

#[tokio::test]
async fn search_and_rows_read_the_sure_matches() {
    use web_server::store::index::LibraryIndex;

    let setup = matched().await;
    let state = setup.state.clone().with_index(Some(
        LibraryIndex::open(&setup.root.with_file_name("index.db")).expect("index"),
    ));
    send_json(&state, "/api/index/rebuild", json!({ "full": false })).await;

    // Grouped by the song's first release year; the Demo has no match.
    let (status, by_year) = get_json(&state, "/api/search?group=year").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        by_year["groups"],
        json!([{ "key": "1991", "count": 1 }, { "key": "", "count": 1 }])
    );
    let queen = &by_year["results"][0];
    assert_eq!(
        (
            &queen["year"],
            &queen["length_ms"],
            &queen["mb_artist"],
            &queen["mb_album"],
            &queen["cover"]
        ),
        (
            &json!(1991),
            &json!(235_000),
            &json!("Queen"),
            &json!("Innuendo"),
            &json!(INNUENDO)
        )
    );
    assert_eq!(by_year["results"][1]["year"], Value::Null);

    // The filters and their lists (the song has no genre: the album's).
    for query in [
        "genre=art%20rock",
        "artist_type=Group&country=GB",
        "q=queen%20people",
    ] {
        let (_, found) = get_json(&state, &format!("/api/search?{query}")).await;
        assert_eq!(found["total"], 1, "{query}");
    }
    let (_, facets) = get_json(&state, "/api/search/facets").await;
    assert_eq!(
        facets["genres"],
        json!([{ "value": "art rock", "count": 1 }])
    );
    assert_eq!(facets["countries"], json!([{ "value": "GB", "count": 1 }]));
    assert_eq!(
        facets["artist_types"],
        json!([{ "value": "Group", "count": 1 }])
    );

    // Favorites and licks carry the same.
    let queen_path = setup.root.join("queen.gp3").to_string_lossy().into_owned();
    send_json(&state, "/api/favorites/add", json!({ "path": queen_path })).await;
    let (status, _) = send_json(
        &state,
        "/api/licks/add",
        json!({ "path": queen_path, "track": 0, "first_bar": 0, "last_bar": 0, "kind": "lick" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for list in ["/api/favorites", "/api/licks"] {
        let (_, rows) = get_json(&state, list).await;
        let row = &rows[0];
        assert_eq!(
            (&row["year"], &row["length_ms"], &row["mb_artist"]),
            (&json!(1991), &json!(235_000), &json!("Queen")),
            "{list}"
        );
    }
}
