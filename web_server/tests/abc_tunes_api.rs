//! Each tune of an ABC file is opened, starred, saved from and found on its
//! own (Roadmap-abc phase 5).

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use tower::ServiceExt;
use web_server::http::api_routes;
use web_server::state::AppState;
use web_server::store::index::LibraryIndex;
use web_server::store::userdata::UserLibrary;

async fn call(state: &AppState, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let request = match body {
        Some(body) => Request::post(uri)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string())),
        None => Request::get(uri).body(Body::empty()),
    };
    let response = api_routes()
        .with_state(state.clone())
        .oneshot(request.expect("request"))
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

const BOOK: &str = "X:1\nT:Morning Reel\nC:Anon\nM:4/4\nK:D\nDFAd fdAF|d8|]\n\n\
                    X:2\nT:Evening Jig\nC:Anon\nM:6/8\nK:G\nGBd gdB|G6|]\n";

#[tokio::test]
async fn a_tune_of_a_book_stands_on_its_own() {
    let dir = tempfile::tempdir().expect("temp dir");
    let base = dir.path().canonicalize().expect("canonical");
    let root = base.join("scores");
    std::fs::create_dir_all(&root).expect("root");
    let book = root.join("book.abc");
    std::fs::write(&book, BOOK).expect("write");
    let state = AppState::new(root.clone())
        .with_index(Some(
            LibraryIndex::open(&base.join("cache/index.db")).expect("index"),
        ))
        .with_userdata(Some(
            UserLibrary::open(&base.join("data/library.db")).expect("user library"),
        ));
    let jig = format!("{}#2", book.to_string_lossy());

    // Indexed and found tune by tune.
    let (status, run) = call(&state, "/api/index/rebuild", Some(json!({ "full": false }))).await;
    assert!(status.is_success(), "{status} {run}");
    let mut found = Value::Null;
    for _ in 0..100 {
        found = call(&state, "/api/search?q=evening", None).await.1;
        if found.to_string().contains("Evening") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let listed = found.to_string();
    assert!(listed.contains(&jig), "{listed}");
    assert!(!listed.contains("Morning"), "{listed}");

    // Opened: that tune, named after it.
    let (status, opened) = call(&state, "/api/score/open", Some(json!({ "path": jig }))).await;
    assert_eq!(status, StatusCode::OK, "{opened}");
    assert_eq!(opened["name"], "book #2.abc");
    let id = opened["id"].as_str().expect("id");
    let (_, abc) = call(&state, &format!("/api/score/{id}/abc"), None).await;
    assert!(
        abc["text"]
            .as_str()
            .is_some_and(|text| text.contains("T:Evening Jig"))
    );

    // Starred, tagged and saved from on its own.
    let (status, starred) = call(&state, "/api/favorites/add", Some(json!({ "path": jig }))).await;
    assert_eq!(status, StatusCode::OK, "{starred}");
    assert_eq!(
        (starred["title"].as_str(), starred["exists"].as_bool()),
        (Some("Evening Jig"), Some(true))
    );
    let (status, lick) = call(
        &state,
        "/api/licks/add",
        Some(json!({ "path": jig, "track": 0, "first_bar": 0, "last_bar": 0, "kind": "lick" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{lick}");
    let (_, written) = call(&state, &format!("/api/licks/abc?id={}", lick["id"]), None).await;
    assert!(
        written["text"]
            .as_str()
            .is_some_and(|text| text.contains("M:6/8"))
    );

    // Its tune gone from the file: no longer there.
    std::fs::write(&book, BOOK.replace("X:2", "X:5")).expect("write");
    let (_, favorites) = call(&state, "/api/favorites", None).await;
    assert_eq!(favorites[0]["exists"], false, "{favorites}");
    let (status, _) = call(&state, "/api/score/open", Some(json!({ "path": jig }))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
