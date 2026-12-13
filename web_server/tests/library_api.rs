//! Library index endpoints (Roadmap-web 10.3) through the router.

use std::path::{Path, PathBuf};

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use tower::ServiceExt;
use web_server::http::api_routes;
use web_server::state::AppState;
use web_server::store::index::LibraryIndex;

struct Library {
    _dir: tempfile::TempDir,
    root: PathBuf,
    state: AppState,
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../test")
        .join(name)
}

/// A root with two scores (one in a sub-folder), a broken file and a hidden
/// one, and an index next to it.
fn library() -> Library {
    let dir = tempfile::tempdir().expect("temp dir");
    let base = dir.path().canonicalize().expect("canonical temp dir");
    let root = base.join("scores");
    std::fs::create_dir_all(root.join("sub")).expect("folders");
    std::fs::copy(fixture("Demo v5.gp5"), root.join("demo.gp5")).expect("copy");
    std::fs::copy(fixture("let-ring.gp"), root.join("sub/let-ring.gp")).expect("copy");
    std::fs::write(root.join("broken.gp5"), b"not a score").expect("write");
    std::fs::write(root.join(".hidden.gp5"), b"skipped").expect("write");
    let index = LibraryIndex::open(&base.join("cache/index.db")).expect("index");
    let state = AppState::new(root.clone()).with_index(Some(index));
    Library {
        _dir: dir,
        root,
        state,
    }
}

async fn send(
    state: &AppState,
    method: Method,
    uri: &str,
    body: Option<&str>,
) -> (StatusCode, String) {
    let mut request = Request::builder().method(method).uri(uri);
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request
        .body(body.map_or_else(Body::empty, |body| Body::from(body.to_owned())))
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
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

async fn get_json(state: &AppState, uri: &str) -> (StatusCode, serde_json::Value) {
    let (status, body) = send(state, Method::GET, uri, None).await;
    (
        status,
        serde_json::from_str(&body).unwrap_or(serde_json::Value::Null),
    )
}

/// The `data:` payloads of an SSE body.
fn events(body: &str) -> Vec<serde_json::Value> {
    body.lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .filter_map(|data| serde_json::from_str(data).ok())
        .collect()
}

async fn rebuild(state: &AppState, full: bool) -> (StatusCode, Vec<serde_json::Value>) {
    let body = format!("{{\"full\": {full}}}");
    let (status, text) = send(state, Method::POST, "/api/index/rebuild", Some(&body)).await;
    (status, events(&text))
}

#[tokio::test]
async fn a_disabled_index_says_so() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = AppState::new(dir.path().to_path_buf());
    let (status, json) = get_json(&state, "/api/index/status").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["enabled"], false);
    for uri in ["/api/search?q=x", "/api/search/facets"] {
        assert_eq!(
            get_json(&state, uri).await.0,
            StatusCode::SERVICE_UNAVAILABLE,
            "{uri}"
        );
    }
    let (status, _) = rebuild(&state, false).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn a_rebuild_streams_progress_then_a_summary() {
    let library = library();
    let (status, events) = rebuild(&library.state, false).await;
    assert_eq!(status, StatusCode::OK);
    let progress: Vec<_> = events
        .iter()
        .filter(|event| event["type"] == "progress")
        .collect();
    assert_eq!(
        progress.len(),
        3,
        "two scores and the broken file: {events:?}"
    );
    assert_eq!(progress[2]["current"], 3);
    assert_eq!(progress[2]["total"], 3);
    let done = events.last().expect("a last event");
    assert_eq!(done["type"], "done");
    assert_eq!(
        (done["files"].as_u64(), done["failed"].as_u64()),
        (Some(2), Some(1))
    );

    // Unchanged files aren't parsed again; a full run parses them all.
    let (_, events) = rebuild(&library.state, false).await;
    assert_eq!(
        events.last().map(|event| event["indexed"].clone()),
        Some(0.into())
    );
    let (_, events) = rebuild(&library.state, true).await;
    assert_eq!(
        events.last().map(|event| event["indexed"].clone()),
        Some(3.into())
    );
}

#[tokio::test]
async fn files_added_since_the_first_run_come_first_by_date_added() {
    let library = library();
    // The first run dates the files by their modification: long ago.
    for name in ["demo.gp5", "sub/let-ring.gp"] {
        std::fs::File::options()
            .write(true)
            .open(library.root.join(name))
            .and_then(|file| {
                file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1 << 30))
            })
            .expect("backdated");
    }
    let (_, events) = rebuild(&library.state, false).await;
    let done = events.last().cloned().unwrap_or_default();
    assert_eq!(done["added"], 0, "the first run finds the library: {done}");

    std::fs::copy(fixture("Demo v5.gp5"), library.root.join("sub/new.gp5")).expect("copy");
    let (_, events) = rebuild(&library.state, false).await;
    let done = events.last().cloned().unwrap_or_default();
    assert_eq!(
        (done["added"].as_u64(), done["indexed"].as_u64()),
        (Some(1), Some(1))
    );

    let (status, newest) = get_json(&library.state, "/api/search?sort=added&limit=1").await;
    assert_eq!(status, StatusCode::OK);
    let first = &newest["results"][0];
    assert!(
        first["path"]
            .as_str()
            .is_some_and(|path| path.ends_with("new.gp5")),
        "{newest}"
    );
    assert!(first["added_at"].as_i64().is_some_and(|when| when > 0));
    let (_, json) = get_json(&library.state, "/api/index/status").await;
    assert_eq!(json["watching"], false, "not asked for");
}

#[tokio::test]
async fn the_library_event_stream_lasts_until_the_server_closes_it() {
    let library = library();
    let request = Request::builder()
        .method(Method::POST)
        .uri("/api/library/events")
        .header("content-type", "application/json")
        .body(Body::from("{}"))
        .expect("request");
    let response = api_routes()
        .with_state(library.state.clone())
        .oneshot(request)
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()["content-type"],
        "text/event-stream",
        "an SSE stream"
    );
    let body = tokio::spawn(to_bytes(response.into_body(), usize::MAX));
    library.state.library.close_events();
    let bytes = tokio::time::timeout(std::time::Duration::from_secs(5), body)
        .await
        .expect("ended")
        .expect("joined")
        .expect("body");
    assert!(events(&String::from_utf8_lossy(&bytes)).is_empty());
}

#[tokio::test]
async fn status_reports_the_last_run() {
    let library = library();
    let (_, before) = get_json(&library.state, "/api/index/status").await;
    assert_eq!(before["enabled"], true);
    assert_eq!(before["files"], 0);
    assert!(before["last_run"].is_null());
    rebuild(&library.state, false).await;
    let (status, after) = get_json(&library.state, "/api/index/status").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        (after["files"].as_u64(), after["failed"].as_u64()),
        (Some(2), Some(1))
    );
    assert!(after["last_run"].as_i64().is_some_and(|when| when > 0));
    assert_eq!(after["running"], false);
    assert!(after["progress"].is_null());
}

#[tokio::test]
async fn a_second_run_is_refused_while_one_runs() {
    let library = library();
    let index = library.state.index.clone().expect("enabled");
    let guard = index.try_start().expect("free");
    let (status, _) = rebuild(&library.state, false).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (_, json) = get_json(&library.state, "/api/index/status").await;
    assert_eq!(json["running"], true);
    drop(guard);
    assert_eq!(rebuild(&library.state, false).await.0, StatusCode::OK);
}

#[tokio::test]
async fn search_finds_by_text_and_filters() {
    let library = library();
    rebuild(&library.state, false).await;

    let (status, all) = get_json(&library.state, "/api/search").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(all["total"], 2, "the broken file isn't a result: {all}");
    let paths: Vec<&str> = all["results"]
        .as_array()
        .map(|results| {
            results
                .iter()
                .filter_map(|hit| hit["path"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        paths
            .iter()
            .all(|path| path.starts_with(library.root.to_str().unwrap_or("?")))
    );

    // The demo's Melody track carries lyrics; its tracks come along.
    let (_, lyrics) = get_json(&library.state, "/api/search?has_lyrics=true").await;
    assert_eq!(lyrics["total"], 1);
    let hit = &lyrics["results"][0];
    assert!(
        hit["path"]
            .as_str()
            .is_some_and(|path| path.ends_with("demo.gp5"))
    );
    assert_eq!(hit["tracks"].as_array().map(Vec::len), Some(5));
    assert_eq!(hit["tracks"][4]["family"], "Drums");
    assert!(hit["snippet"].is_null());

    // Free text reaches track names; every word must match a prefix.
    let (_, melody) = get_json(&library.state, "/api/search?q=melo").await;
    assert_eq!(melody["total"], 1);
    assert!(melody["results"][0]["snippet"].is_string());
    let (_, none) = get_json(&library.state, "/api/search?q=melo%20zzzz").await;
    assert_eq!(none["total"], 0);

    let (_, drums) = get_json(&library.state, "/api/search?family=Drums&limit=1").await;
    assert_eq!(drums["total"], 1);

    let (status, _) = get_json(&library.state, "/api/search?has_lyrics=maybe").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, titled) = get_json(&library.state, "/api/search?q=melo&sort=title").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(titled["total"], 1);
    let (status, _) = get_json(
        &library.state,
        "/api/search?songs=true&q=melo&sort=most_versions",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = get_json(&library.state, "/api/search?q=melo&sort=newest").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // By song: a song found once is its file's row, with its snippet.
    let (status, songs) = get_json(&library.state, "/api/search?songs=true&q=melo").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(songs["total"], 1);
    assert_eq!(songs["results"], serde_json::json!([]));
    assert_eq!(songs["rows"][0]["kind"], "file");
    assert!(songs["rows"][0]["snippet"].is_string(), "{songs}");
    let (status, _) = get_json(&library.state, "/api/search?songs=often").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

/// Note names of stored pitch-class letters (`a` = C … `l` = B).
fn note_names(letters: &str) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    letters
        .bytes()
        .filter_map(|letter| NAMES.get(usize::from(letter.wrapping_sub(b'a'))))
        .copied()
        .collect::<Vec<_>>()
        .join(" ")
}

#[tokio::test]
async fn search_by_notes_finds_the_track_and_bar() {
    let library = library();
    rebuild(&library.state, false).await;

    // The demo's Melody track (index 2): its first five notes, as stored.
    let db = library
        .root
        .parent()
        .expect("a parent")
        .join("cache/index.db");
    let conn = rusqlite::Connection::open(db).expect("index");
    let pitches: String = conn
        .query_row(
            "SELECT t.melody_pitches FROM tracks t JOIN files f ON f.id = t.file_id
             WHERE f.path LIKE '%demo.gp5' AND t.idx = 2",
            [],
            |row| row.get(0),
        )
        .expect("the melody line");
    let opening = note_names(&pitches[..5]);

    let uri = format!(
        "/api/search?notes={}",
        opening.replace('#', "%23").replace(' ', "%20")
    );
    let (status, found) = get_json(&library.state, &uri).await;
    assert_eq!(status, StatusCode::OK, "{found}");
    let hit = found["results"]
        .as_array()
        .and_then(|results| {
            results.iter().find(|hit| {
                hit["path"]
                    .as_str()
                    .is_some_and(|path| path.ends_with("demo.gp5"))
            })
        })
        .cloned()
        .unwrap_or_default();
    let matches = hit["note_matches"].as_array().cloned().unwrap_or_default();
    let melody = matches.iter().find(|found| found["track"] == 2);
    assert!(
        melody.is_some_and(|found| found["bar"].as_u64().is_some_and(|bar| bar >= 1)),
        "{opening}: {hit}"
    );

    // Any key finds it too; a plain search carries no matches.
    let (_, any_key) = get_json(&library.state, &format!("{uri}&any_key=true")).await;
    assert!(any_key["total"].as_u64().is_some_and(|total| total >= 1));
    let (_, plain) = get_json(&library.state, "/api/search").await;
    assert_eq!(plain["results"][0]["note_matches"], serde_json::json!([]));

    let (status, error) = get_json(&library.state, "/api/search?notes=C").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(error["error"], "Invalid notes");
}

#[tokio::test]
async fn facets_list_values_with_counts() {
    let library = library();
    rebuild(&library.state, false).await;
    let (status, facets) = get_json(&library.state, "/api/search/facets").await;
    assert_eq!(status, StatusCode::OK);
    for key in ["tunings", "families"] {
        assert!(facets[key].is_array(), "{key}: {facets}");
    }
    // Too many to list in a big library: suggested instead.
    assert!(facets.get("artists").is_none(), "{facets}");
    let families = facets["families"].as_array().cloned().unwrap_or_default();
    let drums = families.iter().find(|facet| facet["value"] == "Drums");
    assert_eq!(drums.map(|facet| facet["count"].clone()), Some(1.into()));
    assert!(families.iter().any(|facet| facet["value"] == "Guitar"));
}

#[tokio::test]
async fn artists_are_suggested_and_matched_by_text_anywhere() {
    let library = library();
    rebuild(&library.state, false).await;
    let (status, artists) =
        get_json(&library.state, "/api/search/suggest?field=artist&q=UHAM").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        artists,
        serde_json::json!([{ "value": "Franck Duhamel", "count": 1 }])
    );
    let (_, found) = get_json(&library.state, "/api/search?artist_contains=franck").await;
    assert_eq!(found["total"], 1, "{found}");
    let (_, exact) = get_json(&library.state, "/api/search?artist=franck").await;
    assert_eq!(exact["total"], 0, "an exact artist is the whole name");
    let (status, error) = get_json(&library.state, "/api/search/suggest?field=title").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(error["error"], "Invalid field");
}

#[tokio::test]
async fn the_duplicate_scan_fills_the_index() {
    let library = library();
    let body = serde_json::json!({ "dir": library.root, "recursive": true }).to_string();
    let (status, text) = send(&library.state, Method::POST, "/api/duplicates", Some(&body)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(events(&text).iter().any(|event| event["type"] == "result"));
    // The scan parsed and stored files the index didn't have.
    let (_, json) = get_json(&library.state, "/api/index/status").await;
    assert_eq!(json["files"], 2, "{json}");
}

#[tokio::test]
async fn the_folder_listing_carries_indexed_track_styles() {
    let library = library();
    let listing_uri = format!("/api/files?path={}", library.root.display()).replace(' ', "%20");
    let entry = |listing: &serde_json::Value, name: &str| {
        listing["entries"]
            .as_array()
            .and_then(|entries| entries.iter().find(|entry| entry["name"] == name))
            .cloned()
            .unwrap_or_default()
    };

    // Not indexed yet: no styles.
    let (status, before) = get_json(&library.state, &listing_uri).await;
    assert_eq!(status, StatusCode::OK, "{before}");
    assert!(entry(&before, "demo.gp5").get("tracks").is_none());

    rebuild(&library.state, false).await;
    let (_, after) = get_json(&library.state, &listing_uri).await;
    let demo = entry(&after, "demo.gp5");
    let tracks = demo["tracks"].as_array().cloned().unwrap_or_default();
    // Five tracks, the drums left out.
    assert_eq!(tracks.len(), 4, "{demo}");
    assert!(
        tracks
            .iter()
            .all(|track| track["style"]["single"].is_number())
    );
    assert!(tracks.iter().all(|track| track["index"] != 4));
    assert!(entry(&after, "broken.gp5").get("tracks").is_none());
    assert!(entry(&after, "sub").get("tracks").is_none(), "a folder");
    // The search results' tracks carry their style too.
    let (_, found) = get_json(&library.state, "/api/search?q=melo").await;
    assert!(found["results"][0]["tracks"][0]["style"]["chords"].is_number());

    // Changed since it was indexed: left out until the next run.
    std::fs::copy(fixture("let-ring.gp"), library.root.join("demo.gp5")).expect("overwrite");
    let (_, changed) = get_json(&library.state, &listing_uri).await;
    assert!(entry(&changed, "demo.gp5").get("tracks").is_none());
}
