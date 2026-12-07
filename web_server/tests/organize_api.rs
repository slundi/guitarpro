//! Planning the library's folder layout (Part 16.1) through the router.

use std::path::Path;

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use serde_json::{Value, json};
use tower::ServiceExt;
use web_server::http::api_routes;
use web_server::state::AppState;
use web_server::store::userdata::UserLibrary;

async fn call(state: &AppState, method: Method, uri: &str, body: Value) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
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

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[tokio::test]
async fn a_plan_says_where_files_go_and_moves_nothing() {
    let dir = tempfile::tempdir().expect("temp dir");
    let data = tempfile::tempdir().expect("data dir");
    let root = dir.path().canonicalize().expect("canonical");
    let pack = root.join("pack");
    std::fs::create_dir(&pack).expect("pack");
    let file = pack.join("Mew - Snow.gp5");
    std::fs::write(&file, b"no info: guessed from its name").expect("score");
    std::fs::write(pack.join("Snow.txt"), b"not named like it").expect("notes");

    // Off without --allow-edit.
    let off = AppState::new(root.clone());
    let (status, _) = call(&off, Method::POST, "/api/organize/plan", json!({})).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let library = UserLibrary::open(&data.path().join("library.db")).expect("library");
    let state = AppState::new(root.clone())
        .with_userdata(Some(library))
        .with_allow_edit(true);
    let (status, body) = call(
        &state,
        Method::POST,
        "/api/organize/plan",
        json!({ "path": text(&pack) }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["root"], text(&root));
    assert_eq!(body["scope"], text(&pack));
    let item = &body["items"][0];
    assert_eq!(item["path"], text(&file));
    assert_eq!(
        item["new_path"],
        text(&root.join("M/_Orphan-tracks/Mew - Snow.gp5"))
    );
    assert_eq!(item["status"], "move");
    assert_eq!(item["orphan"], true);
    assert_eq!(item["sources"]["artist"], "file_name");
    assert_eq!(item["names"]["artist"], "Mew");
    assert_eq!(
        item["companions"][0]["new_path"],
        text(&root.join("M/_Orphan-tracks/Mew - Snow.txt"))
    );
    assert!(item["stamp"].is_string());
    assert_eq!(body["counts"]["moves"], 1);
    assert_eq!(body["library_counted"], false);
    assert!(file.exists(), "nothing moved");

    // The settings shape it; bad ones are refused.
    let (status, body) = call(
        &state,
        Method::POST,
        "/api/settings",
        json!({ "orphan_folder": "Singles", "move_companions": false }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["orphan_folder"], "Singles");
    let (status, _) = call(
        &state,
        Method::POST,
        "/api/settings",
        json!({ "layout_pattern": "{artist}" }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, body) = call(&state, Method::POST, "/api/organize/plan", json!({})).await;
    assert_eq!(
        body["items"][0]["new_path"],
        text(&root.join("M/Singles/Mew - Snow.gp5"))
    );
    assert!(body["items"][0].get("companions").is_none());

    // A folder outside the root, or a file, isn't organized.
    let (status, _) = call(
        &state,
        Method::POST,
        "/api/organize/plan",
        json!({ "path": text(data.path()) }),
    )
    .await;
    assert!(status.is_client_error(), "{status}");
    let (status, _) = call(
        &state,
        Method::POST,
        "/api/organize/plan",
        json!({ "path": text(&file) }),
    )
    .await;
    assert!(status.is_client_error(), "{status}");
}

/// Wait for the run to end; the last status.
async fn ended(state: &AppState) -> Value {
    for _ in 0..500 {
        let (status, body) = call(state, Method::GET, "/api/organize/status", json!(null)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        if body["running"] == false {
            return body;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("the run didn't end");
}

#[tokio::test]
async fn a_plan_is_applied_in_the_background() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path().canonicalize().expect("canonical");
    let pack = root.join("pack");
    std::fs::create_dir(&pack).expect("pack");
    let file = pack.join("Mew - Snow.gp5");
    std::fs::write(&file, b"no info: guessed from its name").expect("score");

    let off = AppState::new(root.clone());
    for (method, uri) in [
        (Method::POST, "/api/organize/apply"),
        (Method::GET, "/api/organize/status"),
        (Method::POST, "/api/organize/cancel"),
    ] {
        let (status, _) = call(&off, method, uri, json!({ "moves": [] })).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
    }

    let state = AppState::new(root.clone()).with_allow_edit(true);
    let (status, body) = call(
        &state,
        Method::POST,
        "/api/organize/apply",
        json!({ "moves": [] }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    let (_, plan) = call(&state, Method::POST, "/api/organize/plan", json!({})).await;
    let item = &plan["items"][0];
    let request = json!({
        "path": text(&pack),
        "moves": [{ "path": item["path"], "new_path": item["new_path"], "stamp": item["stamp"] }],
    });
    let (status, body) = call(&state, Method::POST, "/api/organize/apply", request).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"], 1);

    let body = ended(&state).await;
    let target = root.join("M/_Orphan-tracks/Mew - Snow.gp5");
    assert_eq!(body["done"], 1);
    assert_eq!(body["moved"], 1);
    assert_eq!(body["result"]["moved"][0]["new_path"], text(&target));
    assert_eq!(body["result"]["cancelled"], false);
    assert_eq!(
        body["result"]["removed_folders"],
        json!([]),
        "the folder organized stays"
    );
    assert!(target.is_file() && !file.exists());

    // Cancelling with no run changes nothing.
    let (status, body) = call(&state, Method::POST, "/api/organize/cancel", json!(null)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["running"], false);
}

#[tokio::test]
async fn edit_info_previews_a_move_to_its_place() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path().canonicalize().expect("canonical");
    let pack = root.join("pack");
    std::fs::create_dir(&pack).expect("pack");
    let file = pack.join("a.gp5");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5"),
        &file,
    )
    .expect("score");
    std::fs::write(pack.join("a.txt"), b"notes").expect("notes");
    let state = AppState::new(root.clone()).with_allow_edit(true);
    let (status, body) = call(
        &state,
        Method::POST,
        "/api/files/metadata",
        json!({
            "paths": [text(&file)],
            "set": { "artist": "Mew", "title": "Snow" },
            "move_to_place": true,
            "dry_run": true,
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let item = &body["files"][0];
    assert_eq!(
        item["new_path"],
        text(&root.join("M/_Orphan-tracks/Mew - Snow.gp5"))
    );
    assert_eq!(
        item["companions"][0]["new_path"],
        text(&root.join("M/_Orphan-tracks/Mew - Snow.txt"))
    );
    assert!(item.get("also_moved").is_none());

    let (status, _) = call(
        &state,
        Method::POST,
        "/api/files/metadata",
        json!({ "paths": [text(&file)], "move_to_place": true, "rename": true }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
