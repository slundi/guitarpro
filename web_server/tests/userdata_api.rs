//! Favorites and recent files endpoints through the router.

use std::path::{Path, PathBuf};

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use serde_json::{Value, json};
use tower::ServiceExt;
use web_server::http::api_routes;
use web_server::state::AppState;
use web_server::store::index::LibraryIndex;
use web_server::store::userdata::UserLibrary;

struct Setup {
    _dir: tempfile::TempDir,
    root: PathBuf,
    state: AppState,
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../test")
        .join(name)
}

/// A root with two scores, an index and a user library beside it.
fn setup() -> Setup {
    let dir = tempfile::tempdir().expect("temp dir");
    let base = dir.path().canonicalize().expect("canonical");
    let root = base.join("scores");
    std::fs::create_dir_all(&root).expect("root");
    std::fs::copy(fixture("Demo v5.gp5"), root.join("demo.gp5")).expect("copy");
    std::fs::copy(fixture("let-ring.gp"), root.join("let-ring.gp")).expect("copy");
    let index = LibraryIndex::open(&base.join("cache/index.db")).expect("index");
    let userdata = UserLibrary::open(&base.join("data/library.db")).expect("user library");
    let state = AppState::new(root.clone())
        .with_index(Some(index))
        .with_userdata(Some(userdata));
    Setup {
        _dir: dir,
        root,
        state,
    }
}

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
    let text = String::from_utf8_lossy(&bytes);
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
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

fn paths(list: &Value) -> Vec<String> {
    list.as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["path"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// Recording a recent file runs in the background: poll `/api/recents`
/// until it lists `count` files (or give up after ~1 s).
async fn wait_for_recents(state: &AppState, count: usize) -> Value {
    let mut recents = Value::Null;
    for _ in 0..50 {
        recents = get(state, "/api/recents").await.1;
        if paths(&recents).len() == count {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    recents
}

fn query(path: &Path) -> String {
    serde_urlencoded::to_string([("path", text(path))]).expect("query")
}

#[tokio::test]
async fn without_a_user_library_the_endpoints_say_so() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = AppState::new(dir.path().to_path_buf());
    for uri in [
        "/api/favorites",
        "/api/recents",
        "/api/licks",
        "/api/settings",
    ] {
        assert_eq!(
            get(&state, uri).await.0,
            StatusCode::SERVICE_UNAVAILABLE,
            "{uri}"
        );
    }
    let (status, _) = post(&state, "/api/favorites/add", json!({ "path": "/x.gp5" })).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let (status, _) = post(&state, "/api/settings", json!({ "language": "fr" })).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn the_language_setting_is_kept_and_reset() {
    let setup = setup();
    let (status, body) = get(&setup.state, "/api/settings").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({ "language": null, "rename_pattern": null, "layout_pattern": null, "orphan_folder": null, "move_companions": null })
    );

    let (status, body) = post(&setup.state, "/api/settings", json!({ "language": "fr" })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({ "language": "fr", "rename_pattern": null, "layout_pattern": null, "orphan_folder": null, "move_companions": null })
    );
    assert_eq!(get(&setup.state, "/api/settings").await.1["language"], "fr");

    // Unknown languages and keys are refused, the stored value kept.
    for bad in [json!({ "language": "de" }), json!({ "theme": "dark" })] {
        let (status, _) = post(&setup.state, "/api/settings", bad.clone()).await;
        assert!(status.is_client_error(), "{bad}: {status}");
    }
    assert_eq!(get(&setup.state, "/api/settings").await.1["language"], "fr");

    // null: back to Auto.
    let (_, body) = post(&setup.state, "/api/settings", json!({ "language": null })).await;
    assert_eq!(
        body,
        json!({ "language": null, "rename_pattern": null, "layout_pattern": null, "orphan_folder": null, "move_companions": null })
    );
}

#[tokio::test]
async fn star_list_and_unstar() {
    let setup = setup();
    let demo = setup.root.join("demo.gp5");
    let (status, added) = post(
        &setup.state,
        "/api/favorites/add",
        json!({ "path": text(&demo) }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(added["title"], "Demo for Guitar Pro 5");
    assert_eq!(
        (added["exists"].as_bool(), added["can_find"].as_bool()),
        (Some(true), Some(true))
    );

    post(
        &setup.state,
        "/api/favorites/add",
        json!({ "path": text(&setup.root.join("let-ring.gp")) }),
    )
    .await;
    let (_, listed) = get(&setup.state, "/api/favorites").await;
    assert_eq!(
        paths(&listed),
        [text(&setup.root.join("let-ring.gp")), text(&demo)],
        "newest first"
    );

    let (_, removed) = post(
        &setup.state,
        "/api/favorites/remove",
        json!({ "path": text(&demo) }),
    )
    .await;
    assert_eq!(removed["removed"], true);
    let (_, again) = post(
        &setup.state,
        "/api/favorites/remove",
        json!({ "path": text(&demo) }),
    )
    .await;
    assert_eq!(again["removed"], false);
    assert_eq!(
        get(&setup.state, "/api/favorites")
            .await
            .1
            .as_array()
            .map(Vec::len),
        Some(1)
    );
}

#[tokio::test]
async fn starring_refuses_what_isnt_a_score_under_the_root() {
    let setup = setup();
    std::fs::write(setup.root.join("notes.txt"), b"x").expect("write");
    for path in [
        text(&setup.root.join("notes.txt")),
        text(&setup.root.join("missing.gp5")),
        text(&fixture("Demo v5.gp5")),
    ] {
        let (status, _) = post(&setup.state, "/api/favorites/add", json!({ "path": path })).await;
        assert!(status.is_client_error(), "{path}: {status}");
    }
}

#[tokio::test]
async fn opening_records_recents_and_info_knows_the_star() {
    let setup = setup();
    let demo = setup.root.join("demo.gp5");
    let ring = setup.root.join("let-ring.gp");
    let (status, opened) = post(
        &setup.state,
        "/api/score/open",
        json!({ "path": text(&demo) }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let id = opened["id"].as_str().expect("id").to_owned();
    // Let the first one land (in an earlier millisecond) before the second
    // open, or both background records could race / share a timestamp and
    // tie-break by path instead of by time.
    assert_eq!(
        paths(&wait_for_recents(&setup.state, 1).await),
        [text(&demo)]
    );
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    post(
        &setup.state,
        "/api/score/open",
        json!({ "path": text(&ring) }),
    )
    .await;

    let recents = wait_for_recents(&setup.state, 2).await;
    assert_eq!(paths(&recents), [text(&ring), text(&demo)], "newest first");
    assert_eq!(recents[0]["exists"], true);

    let (_, info) = get(&setup.state, &format!("/api/score/{id}/info")).await;
    assert_eq!(info["path"], text(&demo));
    assert_eq!(info["favorite"], false);
    post(
        &setup.state,
        "/api/favorites/add",
        json!({ "path": text(&demo) }),
    )
    .await;
    let (_, info) = get(&setup.state, &format!("/api/score/{id}/info")).await;
    assert_eq!(info["favorite"], true);

    let (_, removed) = post(
        &setup.state,
        "/api/recents/remove",
        json!({ "path": text(&ring) }),
    )
    .await;
    assert_eq!(removed["removed"], true);
    let (_, cleared) = call(&setup.state, Method::POST, "/api/recents/clear", None).await;
    assert_eq!(cleared["removed"], 1);
    assert_eq!(
        get(&setup.state, "/api/recents")
            .await
            .1
            .as_array()
            .map(Vec::len),
        Some(0)
    );
}

#[tokio::test]
async fn an_uploaded_score_has_no_path() {
    let setup = setup();
    let boundary = "XBOUNDARY";
    let bytes = std::fs::read(fixture("Demo v5.gp5")).expect("fixture");
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"demo.gp5\"\r\nContent-Type: application/octet-stream\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(&bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let request = Request::builder()
        .method(Method::POST)
        .uri("/api/score/upload")
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .expect("request");
    let response = api_routes()
        .with_state(setup.state.clone())
        .oneshot(request)
        .await
        .expect("response");
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    let uploaded: Value = serde_json::from_slice(&bytes).expect("json");
    let id = uploaded["id"].as_str().expect("id");
    let (_, info) = get(&setup.state, &format!("/api/score/{id}/info")).await;
    assert!(info["path"].is_null());
    assert_eq!(info["favorite"], false);
    // Uploads aren't recent files either.
    assert_eq!(
        get(&setup.state, "/api/recents")
            .await
            .1
            .as_array()
            .map(Vec::len),
        Some(0)
    );
}

#[tokio::test]
async fn a_moved_favorite_is_found_and_followed() {
    let setup = setup();
    let demo = setup.root.join("demo.gp5");
    post(
        &setup.state,
        "/api/favorites/add",
        json!({ "path": text(&demo) }),
    )
    .await;

    // The file moves; the index learns where.
    let moved = setup.root.join("renamed.gp5");
    std::fs::rename(&demo, &moved).expect("rename");
    post(&setup.state, "/api/index/rebuild", json!({ "full": false })).await;

    let (_, listed) = get(&setup.state, "/api/favorites").await;
    assert_eq!(listed[0]["exists"], false);
    assert_eq!(listed[0]["can_find"], true);

    let (status, found) = get(
        &setup.state,
        &format!("/api/favorites/find?{}", query(&demo)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let candidates = found["candidates"].as_array().cloned().unwrap_or_default();
    assert_eq!(candidates.len(), 1, "{found}");
    assert_eq!(candidates[0]["path"], text(&moved));
    assert_eq!(candidates[0]["similarity"], 1.0);

    let (status, followed) = post(
        &setup.state,
        "/api/favorites/move",
        json!({ "from": text(&demo), "to": text(&moved) }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        (followed["path"].as_str(), followed["exists"].as_bool()),
        (Some(text(&moved).as_str()), Some(true))
    );
    assert_eq!(
        paths(&get(&setup.state, "/api/favorites").await.1),
        [text(&moved)]
    );

    // Find and move refuse what isn't a favorite.
    let (status, _) = get(
        &setup.state,
        &format!("/api/favorites/find?{}", query(&demo)),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = post(
        &setup.state,
        "/api/favorites/move",
        json!({ "from": text(&demo), "to": text(&moved) }),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn search_marks_and_filters_favorites() {
    let setup = setup();
    post(&setup.state, "/api/index/rebuild", json!({ "full": false })).await;
    let demo = setup.root.join("demo.gp5");
    post(
        &setup.state,
        "/api/favorites/add",
        json!({ "path": text(&demo) }),
    )
    .await;

    let (_, all) = get(&setup.state, "/api/search").await;
    assert_eq!(all["total"], 2);
    let starred: Vec<bool> = all["results"]
        .as_array()
        .map(|hits| {
            hits.iter()
                .filter_map(|hit| hit["favorite"].as_bool())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(starred.iter().filter(|starred| **starred).count(), 1);

    let (_, only) = get(&setup.state, "/api/search?favorite=true").await;
    assert_eq!(only["total"], 1);
    assert_eq!(only["results"][0]["path"], text(&demo));
    let (status, _) = get(&setup.state, "/api/search?favorite=maybe").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn save_list_find_move_and_remove_licks() {
    let setup = setup();
    let demo = setup.root.join("demo.gp5");
    let (status, saved) = post(
        &setup.state,
        "/api/licks/add",
        json!({ "path": text(&demo), "track": 2, "first_bar": 3, "last_bar": 1, "kind": "lick", "name": " Hook " }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["kind"], "lick");
    assert_eq!(saved["name"], "Hook");
    assert_eq!(
        (saved["first_bar"].as_u64(), saved["last_bar"].as_u64()),
        (Some(1), Some(3))
    );
    assert_eq!(saved["track_name"], "Melody");
    assert_eq!(saved["exists"], true);
    let (_, riff) = post(
        &setup.state,
        "/api/licks/add",
        json!({ "path": text(&demo), "track": 0, "first_bar": 0, "last_bar": 0, "kind": "riff" }),
    )
    .await;
    assert_eq!(riff["name"], "");

    let (status, listed) = get(&setup.state, "/api/licks").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed.as_array().map(Vec::len), Some(2));
    assert_eq!(listed[0]["kind"], "riff", "newest first");

    let (status, written) = get(&setup.state, &format!("/api/licks/abc?id={}", saved["id"])).await;
    assert_eq!(status, StatusCode::OK, "{written}");
    assert!(
        written["text"]
            .as_str()
            .is_some_and(|abc| abc.starts_with("X:1\n"))
    );
    let (status, _) = get(&setup.state, "/api/licks/abc?id=999").await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Bad requests: unknown kind, a track the score hasn't, a file outside the root.
    let (status, _) = post(
        &setup.state,
        "/api/licks/add",
        json!({ "path": text(&demo), "track": 0, "first_bar": 0, "last_bar": 0, "kind": "solo" }),
    )
    .await;
    assert!(status.is_client_error(), "{status}");
    let (status, error) = post(
        &setup.state,
        "/api/licks/add",
        json!({ "path": text(&demo), "track": 40, "first_bar": 0, "last_bar": 0, "kind": "riff" }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(error["error"], "No such track");
    let (status, _) = post(
        &setup.state,
        "/api/licks/add",
        json!({ "path": text(&fixture("Demo v5.gp5")), "track": 0, "first_bar": 0, "last_bar": 0, "kind": "riff" }),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // The file moves: Find (from the index) points at it, both licks follow.
    let moved = setup.root.join("moved.gp5");
    std::fs::rename(&demo, &moved).expect("rename");
    post(&setup.state, "/api/index/rebuild", json!({ "full": false })).await;
    let (status, found) = get(&setup.state, &format!("/api/licks/find?id={}", saved["id"])).await;
    assert_eq!(status, StatusCode::OK, "{found}");
    assert_eq!(found["candidates"][0]["path"], text(&moved));
    let (_, result) = post(
        &setup.state,
        "/api/licks/move",
        json!({ "id": saved["id"], "to": text(&moved) }),
    )
    .await;
    assert_eq!(result["moved"], 2);
    let (_, listed) = get(&setup.state, "/api/licks").await;
    assert!(paths(&listed).iter().all(|path| path == &text(&moved)));

    let (_, removed) = post(
        &setup.state,
        "/api/licks/remove",
        json!({ "id": saved["id"] }),
    )
    .await;
    assert_eq!(removed["removed"], true);
    let (_, again) = post(
        &setup.state,
        "/api/licks/remove",
        json!({ "id": saved["id"] }),
    )
    .await;
    assert_eq!(again["removed"], false);
    let (status, _) = get(&setup.state, &format!("/api/licks/find?id={}", saved["id"])).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn favorites_and_licks_carry_the_index_album_and_no_year_without_a_match() {
    let setup = setup();
    let queen = setup.root.join("queen.gp3");
    std::fs::copy(fixture("dotted-gliss.gp3"), &queen).expect("copy");
    post(&setup.state, "/api/index/rebuild", json!({ "full": false })).await;
    let path = text(&queen);
    post(&setup.state, "/api/favorites/add", json!({ "path": path })).await;
    let (status, saved) = post(
        &setup.state,
        "/api/licks/add",
        json!({ "path": path, "track": 0, "first_bar": 0, "last_bar": 0, "kind": "riff" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (_, favorites) = get(&setup.state, "/api/favorites").await;
    assert_eq!(favorites[0]["album"], "Innuendo", "{favorites}");
    // The year is MusicBrainz's only (the file's copyright says 1991).
    assert_eq!(favorites[0]["year"], Value::Null);
    let (_, licks) = get(&setup.state, "/api/licks").await;
    assert_eq!(licks[0]["album"], "Innuendo", "{licks}");
    assert_eq!(licks[0]["year"], Value::Null);

    // Without MusicBrainz, every file is in "Unknown year".
    let (_, grouped) = get(&setup.state, "/api/search?group=year").await;
    assert_eq!(grouped["results"][0]["year"], Value::Null);
    assert_eq!(
        grouped["groups"][0],
        json!({ "key": "", "count": 3, "name": "" })
    );
    let (status, _) = get(&setup.state, "/api/search?group=decade").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn pin_list_search_and_unpin_an_artist() {
    let setup = setup();
    post(&setup.state, "/api/index/rebuild", json!({ "full": false })).await;
    // A hit says who its artist is (here a name: no MusicBrainz).
    let (_, all) = get(&setup.state, "/api/search").await;
    let named: Vec<&Value> = all["results"]
        .as_array()
        .map(|hits| {
            hits.iter()
                .filter(|hit| hit["artist_ref"].is_object())
                .collect()
        })
        .unwrap_or_default();
    let artist = &named.first().expect("a hit with an artist")["artist_ref"];
    let key = artist["key"].as_str().expect("a key").to_owned();
    assert!(key.starts_with("text:"), "{key}");
    assert_eq!(artist["mbid"], Value::Null);

    let (status, pinned) = post(
        &setup.state,
        "/api/artists/pin",
        json!({ "name": artist["name"] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(pinned["key"], key.as_str());
    let expected = all["results"]
        .as_array()
        .map(|hits| {
            hits.iter()
                .filter(|hit| hit["artist_ref"]["key"] == key.as_str())
                .count()
        })
        .unwrap_or(0);
    assert_eq!(pinned["files"], expected);

    let (_, list) = get(&setup.state, "/api/artists").await;
    assert_eq!(list.as_array().map(Vec::len), Some(1));
    assert_eq!(list[0]["key"], key.as_str());
    assert!(list[0]["added_at"].as_i64().is_some_and(|added| added > 0));

    let uri = format!(
        "/api/search?{}",
        serde_urlencoded::to_string([("artist_ref", key.as_str())]).expect("query")
    );
    let (_, theirs) = get(&setup.state, &uri).await;
    assert_eq!(theirs["total"], expected);
    let (status, _) = get(&setup.state, "/api/search?artist_ref=spotify:x").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    for bad in [
        json!({ "name": "  " }),
        json!({ "name": "Queen", "mbid": "no way" }),
    ] {
        let (status, _) = post(&setup.state, "/api/artists/pin", bad.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }

    let (_, removed) = post(&setup.state, "/api/artists/unpin", json!({ "key": key })).await;
    assert_eq!(removed["removed"], true);
    let (_, again) = post(&setup.state, "/api/artists/unpin", json!({ "key": key })).await;
    assert_eq!(again["removed"], false);
    let (_, list) = get(&setup.state, "/api/artists").await;
    assert_eq!(list.as_array().map(Vec::len), Some(0));
}

#[tokio::test]
async fn pinned_artists_need_the_user_library_not_the_index() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = AppState::new(dir.path().to_path_buf());
    assert_eq!(
        get(&state, "/api/artists").await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    let base = dir.path().canonicalize().expect("canonical");
    let userdata = UserLibrary::open(&base.join("library.db")).expect("user library");
    let state = AppState::new(base).with_userdata(Some(userdata));
    let (status, pinned) = post(
        &state,
        "/api/artists/pin",
        json!({ "name": "Queen", "mbid": "0383dadf-2a4e-4d10-a46a-e9e041da8eb3" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(pinned["key"], "mb:0383dadf-2a4e-4d10-a46a-e9e041da8eb3");
    // Without an index, no count.
    assert_eq!(pinned["files"], Value::Null);
    let (_, list) = get(&state, "/api/artists").await;
    assert_eq!(list[0]["name"], "Queen");
    assert_eq!(list[0]["files"], Value::Null);
}

#[tokio::test]
async fn starring_a_track_stars_the_score_and_unstarring_the_score_forgets_it() {
    let setup = setup();
    let demo = setup.root.join("demo.gp5");
    let (_, opened) = post(
        &setup.state,
        "/api/score/open",
        json!({ "path": text(&demo) }),
    )
    .await;
    let id = opened["id"].as_str().expect("id").to_owned();
    let info_uri = format!("/api/score/{id}/info");
    let (_, info) = get(&setup.state, &info_uri).await;
    assert_eq!(info["favorite_tracks"], json!([]));

    // A track: the score becomes a favorite.
    let (status, starred) = post(
        &setup.state,
        "/api/favorites/tracks/add",
        json!({ "path": text(&demo), "track": 3, "name": " Bass " }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(starred["path"], text(&demo));
    assert_eq!(starred["tracks"], json!([{ "index": 3, "name": "Bass" }]));
    post(
        &setup.state,
        "/api/favorites/tracks/add",
        json!({ "path": text(&demo), "track": 1, "name": "Rhythm" }),
    )
    .await;
    let (_, info) = get(&setup.state, &info_uri).await;
    assert_eq!(info["favorite"], true);
    // In track order: a fresh open shows the first.
    assert_eq!(
        info["favorite_tracks"],
        json!([{ "index": 1, "name": "Rhythm" }, { "index": 3, "name": "Bass" }])
    );
    let (_, favorites) = get(&setup.state, "/api/favorites").await;
    assert_eq!(favorites[0]["tracks"].as_array().map(Vec::len), Some(2));

    // Unstarring a track leaves the score a favorite.
    let (_, left) = post(
        &setup.state,
        "/api/favorites/tracks/remove",
        json!({ "path": text(&demo), "track": 1 }),
    )
    .await;
    assert_eq!(left["tracks"], json!([{ "index": 3, "name": "Bass" }]));
    let (_, info) = get(&setup.state, &info_uri).await;
    assert_eq!(info["favorite"], true);

    // Unstarring the score forgets its tracks.
    post(
        &setup.state,
        "/api/favorites/remove",
        json!({ "path": text(&demo) }),
    )
    .await;
    let (_, info) = get(&setup.state, &info_uri).await;
    assert_eq!(
        (info["favorite"].clone(), info["favorite_tracks"].clone()),
        (json!(false), json!([]))
    );

    // Not a score under the root; not a track index.
    let outside = json!({ "path": "/etc/passwd", "track": 0, "name": "x" });
    let (status, _) = post(&setup.state, "/api/favorites/tracks/add", outside).await;
    assert!(status.is_client_error(), "{status}");
    let too_far = json!({ "path": text(&demo), "track": 300, "name": "x" });
    let (status, _) = post(&setup.state, "/api/favorites/tracks/add", too_far).await;
    assert!(status.is_client_error(), "{status}");
}
