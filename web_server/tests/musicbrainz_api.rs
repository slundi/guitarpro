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
            "dump": { "folder": "20261202-001001", "imported_at": null }
        })
    );
}
