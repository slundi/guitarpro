//! Editing score metadata in the files (Part 15.2) through the router.

use std::path::{Path, PathBuf};

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use serde_json::{Value, json};
use tower::ServiceExt;
use web_server::http::api_routes;
use web_server::state::AppState;
use web_server::store::index::LibraryIndex;
use web_server::store::userdata::UserLibrary;

async fn call(
    state: &AppState,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut request = Request::builder().method(method).uri(uri);
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request
        .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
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

async fn get(state: &AppState, uri: &str) -> (StatusCode, Value) {
    call(state, Method::GET, uri, None).await
}

async fn post(state: &AppState, uri: &str, body: Value) -> (StatusCode, Value) {
    call(state, Method::POST, uri, Some(body)).await
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

struct Setup {
    _dir: tempfile::TempDir,
    root: PathBuf,
    state: AppState,
}

/// A root with copies of `fixtures` (`(fixture, name)`), a user library, an
/// index, and editing on.
fn setup(fixtures: &[(&str, &str)]) -> Setup {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path().canonicalize().expect("canonical");
    let scores = root.join("scores");
    std::fs::create_dir(&scores).expect("scores folder");
    for (fixture, name) in fixtures {
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../test")
                .join(fixture),
            scores.join(name),
        )
        .expect("copy");
    }
    let library = UserLibrary::open(&root.join("library.db")).expect("library");
    let index = LibraryIndex::open(&root.join("index.db")).expect("index");
    let state = AppState::new(root.clone())
        .with_index(Some(index))
        .with_userdata(Some(library))
        .with_allow_edit(true);
    Setup {
        _dir: dir,
        root: scores,
        state,
    }
}

async fn read_one(state: &AppState, path: &Path) -> Value {
    let (status, body) = post(
        state,
        "/api/files/metadata/read",
        json!({ "paths": [text(path)] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["files"][0].clone()
}

#[tokio::test]
async fn editing_is_refused_unless_allowed() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path().canonicalize().expect("canonical");
    let score = root.join("demo.gp5");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5"),
        &score,
    )
    .expect("copy");
    let state = AppState::new(root);

    let (status, body) = get(&state, "/api/capabilities").await;
    assert_eq!(
        (status, body),
        (StatusCode::OK, json!({ "allow_edit": false }))
    );
    // Reading is always fine.
    let read = read_one(&state, &score).await;
    assert_eq!(read["metadata"]["format"], "gp5", "{read}");
    let original = std::fs::read(&score).expect("read");
    let (status, body) = post(
        &state,
        "/api/files/metadata",
        json!({ "paths": [text(&score)], "set": { "title": "Nope" } }),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert!(
        body["detail"]
            .as_str()
            .unwrap_or("")
            .contains("--allow-edit")
    );
    assert_eq!(std::fs::read(&score).expect("read"), original);

    let state = state.with_allow_edit(true);
    assert_eq!(get(&state, "/api/capabilities").await.1["allow_edit"], true);
}

#[tokio::test]
async fn a_save_writes_the_file_and_keeps_the_first_backup() {
    let setup = setup(&[("Demo v5.gp5", "demo.gp5")]);
    let score = setup.root.join("demo.gp5");
    let original = std::fs::read(&score).expect("read");

    let before = read_one(&setup.state, &score).await;
    let fields = before["metadata"]["fields"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(fields.contains(&json!("words")) && fields.contains(&json!("notice")));
    let stamp = before["metadata"]["stamp"]
        .as_str()
        .expect("stamp")
        .to_owned();

    let (status, saved) = post(
        &setup.state,
        "/api/files/metadata",
        json!({
            "paths": [text(&score)],
            "set": { "title": "  Edited title  ", "notice": "line one\r\nline two" },
            "stamps": { text(&score): stamp },
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let item = &saved["files"][0];
    assert_eq!(item["status"], "saved", "{item}");
    assert!(item["new_path"].is_null());
    assert_eq!(item["metadata"]["values"]["title"], "Edited title");
    assert_eq!(item["metadata"]["values"]["notice"], "line one\nline two");

    let backup = setup.root.join("demo.gp5.bak");
    assert_eq!(std::fs::read(&backup).expect("backup"), original);
    let after = read_one(&setup.state, &score).await;
    assert_eq!(after["metadata"]["values"]["title"], "Edited title");
    assert_ne!(after["metadata"]["stamp"], before["metadata"]["stamp"]);

    // The old stamp: the file changed since, a single file is a 409.
    let (status, body) = post(
        &setup.state,
        "/api/files/metadata",
        json!({
            "paths": [text(&score)],
            "set": { "title": "Stale" },
            "stamps": { text(&score): before["metadata"]["stamp"] },
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        read_one(&setup.state, &score).await["metadata"]["values"]["title"],
        "Edited title"
    );

    // A second save keeps the first backup.
    let (_, saved) = post(
        &setup.state,
        "/api/files/metadata",
        json!({ "paths": [text(&score)], "set": { "artist": "Someone" } }),
    )
    .await;
    assert_eq!(saved["files"][0]["status"], "saved", "{saved}");
    assert_eq!(std::fs::read(&backup).expect("backup"), original);

    // The same values again: nothing written.
    let (_, again) = post(
        &setup.state,
        "/api/files/metadata",
        json!({ "paths": [text(&score)], "set": { "artist": "Someone" } }),
    )
    .await;
    assert_eq!(again["files"][0]["status"], "unchanged", "{again}");
}

#[tokio::test]
async fn bad_requests_and_bad_files() {
    let setup = setup(&[("Demo v5.gp5", "demo.gp5")]);
    let score = setup.root.join("demo.gp5");
    let save = |body: Value| post(&setup.state, "/api/files/metadata", body);

    let (status, _) = save(json!({ "paths": [text(&score)], "set": {} })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "nothing to save");
    let (status, _) = save(json!({ "paths": [], "set": { "title": "x" } })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "no files");
    let (status, body) = save(json!({ "paths": [text(&score)], "set": { "title": "a\nb" } })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (status, _) = save(json!({ "paths": [text(&score)], "set": { "year": "1999" } })).await;
    assert!(status.is_client_error(), "unknown field: {status}");
    let long = "x".repeat(2001);
    let (status, _) = save(json!({ "paths": [text(&score)], "set": { "title": long } })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "too long");

    let notes = setup.root.join("notes.txt");
    std::fs::write(&notes, b"hello").expect("write");
    let (status, body) = save(json!({
        "paths": ["/etc/passwd", text(&setup.root.join("missing.gp5")), text(&notes)],
        "set": { "title": "x" },
    }))
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let kinds: Vec<&str> = body["files"]
        .as_array()
        .map(|files| {
            files
                .iter()
                .filter_map(|file| file["error"]["kind"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        kinds,
        ["outside_root", "not_found", "not_a_score"],
        "{body}"
    );

    // A character the format can't hold: refused, the file untouched.
    let original = std::fs::read(&score).expect("read");
    let (_, body) = save(json!({ "paths": [text(&score)], "set": { "title": "日本" } })).await;
    assert_eq!(body["files"][0]["error"]["kind"], "cannot_store", "{body}");
    assert_eq!(std::fs::read(&score).expect("read"), original);
    assert!(!setup.root.join("demo.gp5.bak").exists());
}

#[tokio::test]
async fn fields_a_format_lacks_are_skipped() {
    let setup = setup(&[("Chords.gp3", "chords.gp3"), ("let-ring.gp", "ring.gp")]);
    let (gp3, gp7) = (setup.root.join("chords.gp3"), setup.root.join("ring.gp"));
    let (status, body) = post(
        &setup.state,
        "/api/files/metadata",
        json!({
            "paths": [text(&gp3), text(&gp7)],
            "set": { "words": "Lyricist", "album": "Album" },
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (first, second) = (&body["files"][0], &body["files"][1]);
    assert_eq!(first["status"], "saved", "{first}");
    assert_eq!(first["skipped"], json!(["words"]));
    assert_eq!(first["metadata"]["values"]["album"], "Album");
    assert_eq!(second["status"], "saved", "{second}");
    assert!(second["skipped"].is_null());
    assert_eq!(second["metadata"]["values"]["words"], "Lyricist");
}

#[tokio::test]
async fn a_rename_follows_the_pattern_and_takes_the_users_data_along() {
    let setup = setup(&[("Demo v5.gp5", "a.gp5"), ("Demo v5.gp5", "b.gp5")]);
    let (first, second) = (setup.root.join("a.gp5"), setup.root.join("b.gp5"));
    let state = &setup.state;

    // Indexed, starred, ordered and open before the edit.
    post(state, "/api/index/rebuild", json!({ "full": false })).await;
    // A batch of a whole search: every path it finds.
    let (status, found) = get(state, "/api/search/paths?q=demo").await;
    assert_eq!(status, StatusCode::OK, "{found}");
    let (_, all) = get(state, "/api/search/paths").await;
    assert_eq!(all["paths"], json!([text(&first), text(&second)]), "{all}");
    assert_eq!(all["total"], 2);
    let artist_key = get(state, "/api/search?group=artist").await.1["groups"][0]["key"].clone();
    let group_query = serde_urlencoded::to_string([
        ("group", "artist"),
        ("group_key", artist_key.as_str().unwrap_or("?")),
    ])
    .expect("query");
    let (_, group) = get(state, &format!("/api/search/paths?{group_query}")).await;
    assert_eq!(group["total"], 2, "{group}");
    post(state, "/api/favorites/add", json!({ "path": text(&first) })).await;
    let (status, body) = post(
        state,
        "/api/track-order",
        json!({ "path": text(&first), "tracks": [{ "index": 2, "name": "Melody" }] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, opened) = post(state, "/api/score/open", json!({ "path": text(&first) })).await;
    let id = opened["id"].as_str().expect("id").to_owned();

    let (status, body) = post(
        state,
        "/api/settings",
        json!({ "rename_pattern": "{artist} - {title}" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _) = post(
        state,
        "/api/settings",
        json!({ "rename_pattern": "{year}" }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, saved) = post(
        state,
        "/api/files/metadata",
        json!({
            "paths": [text(&first), text(&second)],
            "set": { "artist": "The Band", "title": "A: Song?" },
            "rename": true,
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let renamed = setup.root.join("The Band - A_ Song_.gp5");
    let numbered = setup.root.join("The Band - A_ Song_ (2).gp5");
    assert_eq!(saved["files"][0]["new_path"], text(&renamed), "{saved}");
    assert_eq!(saved["files"][1]["new_path"], text(&numbered), "{saved}");
    assert!(renamed.is_file() && numbered.is_file());
    assert!(!first.exists() && !second.exists());
    assert!(setup.root.join("The Band - A_ Song_.gp5.bak").is_file());
    assert!(!setup.root.join("a.gp5.bak").exists(), "the backup moved");
    assert!(saved["files"][0]["warnings"].is_null(), "{saved}");

    // The favorite and the track order follow.
    let (_, favorites) = get(state, "/api/favorites").await;
    assert_eq!(favorites[0]["path"], text(&renamed), "{favorites}");
    assert_eq!(favorites[0]["title"], "A: Song?");
    let query = serde_urlencoded::to_string([("path", text(&renamed))]).expect("query");
    let (_, order) = get(state, &format!("/api/track-order?{query}")).await;
    assert_eq!(order["tracks"][0]["index"], 2, "{order}");

    // The index rows too (no stale old path).
    let (_, found) = get(state, "/api/search?q=band").await;
    assert_eq!(found["total"], 2, "{found}");
    let (_, all) = get(state, "/api/search").await;
    assert_eq!(all["total"], 2, "{all}");

    // The open tab sees the new title and path.
    let (_, info) = get(state, &format!("/api/score/{id}/info")).await;
    assert_eq!(info["title"], "A: Song?", "{info}");
    assert_eq!(info["path"], text(&renamed));

    // Renaming again to the same name: unchanged, the file keeps its name.
    let (_, again) = post(
        state,
        "/api/files/metadata",
        json!({ "paths": [text(&renamed)], "set": {}, "rename": true }),
    )
    .await;
    assert_eq!(again["files"][0]["status"], "unchanged", "{again}");
}

#[tokio::test]
async fn a_file_that_was_not_indexed_stays_out_of_the_index() {
    let setup = setup(&[("Demo v5.gp5", "demo.gp5")]);
    let score = setup.root.join("demo.gp5");
    let (_, saved) = post(
        &setup.state,
        "/api/files/metadata",
        json!({ "paths": [text(&score)], "set": { "title": "Edited" } }),
    )
    .await;
    assert_eq!(saved["files"][0]["status"], "saved", "{saved}");
    assert!(saved["files"][0]["warnings"].is_null(), "{saved}");
    let (_, all) = get(&setup.state, "/api/search").await;
    assert_eq!(all["total"], 0, "{all}");
}
