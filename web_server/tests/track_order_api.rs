//! The track order endpoints through the router.

use std::path::{Path, PathBuf};

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use serde_json::{Value, json};
use tower::ServiceExt;
use web_server::http::api_routes;
use web_server::state::AppState;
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

#[tokio::test]
async fn keep_read_and_reset_a_track_order() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root: PathBuf = dir.path().canonicalize().expect("canonical");
    let score = root.join("demo.gp5");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5"),
        &score,
    )
    .expect("copy");
    let library = UserLibrary::open(&root.join("library.db")).expect("library");
    let state = AppState::new(root.clone()).with_userdata(Some(library));
    let query = format!(
        "/api/track-order?{}",
        serde_urlencoded::to_string([("path", score.to_string_lossy())]).expect("query")
    );

    let (status, body) = call(&state, Method::GET, &query, None).await;
    assert_eq!((status, body), (StatusCode::OK, json!({ "tracks": null })));

    let order = json!([{ "index": 2, "name": "Melody" }, { "index": 0, "name": "Rhythm Guitar" }]);
    let (status, body) = call(
        &state,
        Method::POST,
        "/api/track-order",
        Some(json!({ "path": score.to_string_lossy(), "tracks": order })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, body) = call(&state, Method::GET, &query, None).await;
    assert_eq!(body["tracks"], order);

    let (status, body) = call(
        &state,
        Method::POST,
        "/api/track-order",
        Some(json!({
            "path": score.to_string_lossy(), "tracks": [{ "index": 99, "name": "?" }]
        })),
    )
    .await;
    assert_eq!(
        (status, body["error"].clone()),
        (StatusCode::BAD_REQUEST, json!("Invalid track order"))
    );

    let (_, body) = call(
        &state,
        Method::POST,
        "/api/track-order/reset",
        Some(json!({ "path": score.to_string_lossy() })),
    )
    .await;
    assert_eq!(body, json!({ "reset": true }));
    let (_, body) = call(&state, Method::GET, &query, None).await;
    assert_eq!(body, json!({ "tracks": null }));

    let without = AppState::new(root);
    assert_eq!(
        call(&without, Method::GET, &query, None).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}
