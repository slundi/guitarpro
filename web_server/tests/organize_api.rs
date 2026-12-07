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
