//! The bands endpoints through the router.

use std::path::{Path, PathBuf};

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use serde_json::{Value, json};
use tower::ServiceExt;
use web_server::http::api_routes;
use web_server::state::AppState;
use web_server::store::userdata::UserLibrary;

struct Setup {
    _dir: tempfile::TempDir,
    root: PathBuf,
    state: AppState,
}

impl Setup {
    /// A score in the root, a user library beside it.
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let base = dir.path().canonicalize().expect("canonical");
        let root = base.join("scores");
        std::fs::create_dir_all(&root).expect("root");
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5");
        std::fs::copy(fixture, root.join("demo.gp5")).expect("copy");
        let userdata = UserLibrary::open(&base.join("library.db")).expect("user library");
        let state = AppState::new(root.clone()).with_userdata(Some(userdata));
        Self {
            _dir: dir,
            root,
            state,
        }
    }

    fn path(&self, name: &str) -> String {
        self.root.join(name).to_string_lossy().into_owned()
    }

    async fn call(&self, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        let mut request = Request::builder().method(method).uri(uri);
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let request = request
            .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
            .expect("request");
        let response = api_routes()
            .with_state(self.state.clone())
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

    async fn get(&self, uri: &str) -> Value {
        let (status, body) = self.call(Method::GET, uri, None).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
        body
    }

    async fn post(&self, uri: &str, body: Value) -> Value {
        let (status, body) = self.call(Method::POST, uri, Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
        body
    }

    async fn refused(&self, uri: &str, body: Value) -> StatusCode {
        self.call(Method::POST, uri, Some(body)).await.0
    }
}

#[tokio::test]
async fn people_and_bands_are_managed() {
    let setup = Setup::new();
    assert_eq!(
        setup.get("/api/bands").await,
        json!({ "people": [], "bands": [] })
    );
    let body = setup
        .post(
            "/api/bands/person",
            json!({ "name": " Maxime  Dupont ", "nickname": "Max", "is_me": true }),
        )
        .await;
    let max = body["people"][0]["id"].clone();
    assert_eq!(body["people"][0]["name"], "Maxime Dupont");
    let body = setup
        .post("/api/bands/person", json!({ "name": "Léa" }))
        .await;
    let lea = body["people"][0]["id"].clone();
    assert_eq!(body["people"][0]["name"], "Léa", "by shown name");

    let body = setup
        .post(
            "/api/bands/band",
            json!({ "name": "The Foxes", "members": [max, lea] }),
        )
        .await;
    let foxes = body["bands"][0]["id"].clone();
    assert_eq!(body["bands"][0]["color"], "blue");
    assert_eq!(
        body["bands"][0]["members"].as_array().map(Vec::len),
        Some(2)
    );

    for (uri, body, expected) in [
        ("person", json!({ "name": "max" }), StatusCode::CONFLICT),
        ("person", json!({ "name": " " }), StatusCode::BAD_REQUEST),
        (
            "person",
            json!({ "id": 99, "name": "Nobody" }),
            StatusCode::NOT_FOUND,
        ),
        ("person/remove", json!({ "id": 99 }), StatusCode::NOT_FOUND),
        ("band", json!({ "name": "the foxes" }), StatusCode::CONFLICT),
        (
            "band",
            json!({ "name": "Duo", "color": "beige" }),
            StatusCode::BAD_REQUEST,
        ),
        (
            "band",
            json!({ "id": 99, "name": "Duo" }),
            StatusCode::NOT_FOUND,
        ),
        ("band/remove", json!({ "id": 99 }), StatusCode::NOT_FOUND),
    ] {
        let uri = format!("/api/bands/{uri}");
        assert_eq!(setup.refused(&uri, body).await, expected, "{uri}");
    }

    let body = setup
        .post("/api/bands/person/remove", json!({ "id": lea }))
        .await;
    assert_eq!(
        body["bands"][0]["members"].as_array().map(Vec::len),
        Some(1)
    );
    let body = setup
        .post("/api/bands/band/remove", json!({ "id": foxes }))
        .await;
    assert_eq!(body["bands"], json!([]));
    assert_eq!(body["people"].as_array().map(Vec::len), Some(1));
}

#[tokio::test]
async fn players_are_saved_per_band() {
    let setup = Setup::new();
    let max = setup
        .post("/api/bands/person", json!({ "name": "Max" }))
        .await["people"][0]["id"]
        .clone();
    let mut bands = Vec::new();
    for name in ["Duo", "Foxes"] {
        let body = setup
            .post("/api/bands/band", json!({ "name": name, "members": [max] }))
            .await;
        let found = body["bands"]
            .as_array()
            .and_then(|all| all.iter().find(|band| band["name"] == name));
        bands.push(found.expect("the band")["id"].clone());
    }
    let path = setup.path("demo.gp5");
    let of_file = format!(
        "/api/bands/songs?{}",
        serde_urlencoded::to_string([("path", &path)]).expect("query")
    );
    assert_eq!(setup.get(&of_file).await, json!({ "songs": [] }));
    for (band, track) in [(&bands[0], 0), (&bands[1], 1)] {
        setup
            .post(
                "/api/bands/players",
                json!({ "band": band, "path": path, "players": [{ "person": max, "track": track }] }),
            )
            .await;
    }
    let songs = setup.get(&of_file).await["songs"].clone();
    assert_eq!(songs.as_array().map(Vec::len), Some(2));
    assert_eq!(songs[1]["players"][0]["track"], 1);
    assert_eq!(songs[1]["players"][0]["setup"], Value::Null);
    assert_eq!(setup.get("/api/bands/songs").await["songs"], songs);

    let outside = json!({ "band": bands[0], "path": "/etc/passwd", "players": [] });
    let status = setup.refused("/api/bands/players", outside).await;
    assert!(status.is_client_error(), "{status}");

    let left = setup
        .post(
            "/api/bands/songs/remove",
            json!({ "band": bands[0], "path": path }),
        )
        .await;
    assert_eq!(left["songs"].as_array().map(Vec::len), Some(1));
    // No index here: nothing to look in.
    let find = of_file.replace("songs?", "find?");
    let (status, _) = setup.call(Method::GET, &find, None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);

    let to = setup.path("moved.gp5");
    std::fs::rename(&path, &to).expect("rename");
    assert_eq!(
        setup.get("/api/bands/songs").await["songs"][0]["exists"],
        false
    );
    let moved = setup
        .post("/api/bands/move", json!({ "from": path, "to": to }))
        .await;
    assert_eq!(moved["moved"], 1);
    let forgotten = setup.post("/api/bands/forget", json!({ "path": to })).await;
    assert_eq!(forgotten["forgotten"], 1);
}

#[tokio::test]
async fn a_band_gives_its_songs_a_status() {
    let setup = Setup::new();
    let body = setup
        .post("/api/bands/band", json!({ "name": "Duo" }))
        .await;
    let band = body["bands"][0]["id"].clone();
    let path = setup.path("demo.gp5");
    let edit = |status: &str| json!({ "band": band, "paths": [path], "status": status });
    for status in ["proposal", "testing", "approved", "rejected", "dropped"] {
        assert_eq!(
            setup.post("/api/bands/status", edit(status)).await,
            json!({ "changed": 1, "skipped": 0 })
        );
        let songs = setup.get("/api/bands/songs").await["songs"].clone();
        assert_eq!(songs.as_array().map(Vec::len), Some(1));
        assert_eq!(songs[0]["status"], status);
    }
    for refused in [
        edit("someday"),
        // Nothing said isn't "take it out".
        json!({ "band": band, "paths": [path] }),
        json!({ "band": band, "paths": [path], "status": null }),
    ] {
        let status = setup.refused("/api/bands/status", refused).await;
        assert!(status.is_client_error(), "{status}");
    }
    let outside = json!({ "band": band, "paths": ["/etc/passwd"], "status": "testing" });
    let status = setup.refused("/api/bands/status", outside).await;
    assert!(status.is_client_error(), "{status}");
    setup.post("/api/bands/status", edit("none")).await;
    assert_eq!(setup.get("/api/bands/songs").await, json!({ "songs": [] }));
}

#[tokio::test]
async fn band_tags_become_song_statuses() {
    let setup = Setup::new();
    let band = setup
        .post("/api/bands/band", json!({ "name": "Duo" }))
        .await["bands"][0]["id"]
        .clone();
    let path = setup.path("demo.gp5");
    let tagged = setup
        .post(
            "/api/tags/apply",
            json!({ "paths": [path], "add": ["band:approved"], "remove": [] }),
        )
        .await;
    let tag = tagged["tags"][0]["id"].clone();
    let refused = json!({ "band": band, "tags": [{ "tag": tag, "status": "someday" }] });
    let status = setup.refused("/api/bands/convert-tags", refused).await;
    assert!(status.is_client_error(), "{status}");
    let done = setup
        .post(
            "/api/bands/convert-tags",
            json!({ "band": band, "tags": [{ "tag": tag, "status": "approved" }] }),
        )
        .await;
    assert_eq!(done, json!({ "changed": 1, "skipped": 0 }));
    assert_eq!(
        setup.get("/api/bands/songs").await["songs"][0]["status"],
        "approved"
    );
    assert_eq!(setup.get("/api/tags").await["tags"], json!([]));
}

#[tokio::test]
async fn a_band_plays_gigs() {
    let setup = Setup::new();
    let band = setup
        .post("/api/bands/band", json!({ "name": "Duo" }))
        .await["bands"][0]["id"]
        .clone();
    let path = setup.path("demo.gp5");
    setup
        .post(
            "/api/bands/status",
            json!({ "band": band, "paths": [path], "status": "approved" }),
        )
        .await;
    let songs = setup
        .post(
            "/api/bands/length",
            json!({ "band": band, "path": path, "length_s": 340 }),
        )
        .await["songs"]
        .clone();
    assert_eq!(songs[0]["length_s"], 340);
    assert_eq!(songs[0]["mb_length_s"], Value::Null);
    let song = songs[0]["id"].clone();

    assert_eq!(setup.get("/api/gigs").await, json!({ "gigs": [] }));
    let gig = json!({
        "band": band, "venue": "Le Bar", "date": "2027-06-20", "time": "21:00", "target_s": 5400,
        "entries": [{ "kind": "song", "song": song }, { "kind": "break", "length_s": 900 }],
    });
    let saved = setup.post("/api/gigs/save", gig).await;
    assert_eq!(
        saved["gigs"][0]["entries"][1],
        json!({ "kind": "break", "length_s": 900, "label": "" })
    );
    let bad =
        json!({ "band": band, "date": "2027-06-20", "entries": [{ "kind": "song", "song": 999 }] });
    assert_eq!(
        setup.refused("/api/gigs/save", bad).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(setup.get("/api/bands").await["bands"][0]["gigs"], 1);
    let left = setup
        .post("/api/gigs/remove", json!({ "id": saved["id"] }))
        .await;
    assert_eq!(left, json!({ "gigs": [] }));
    let none = json!({ "band": band, "path": setup.path("none.gp5"), "length_s": 60 });
    assert_eq!(
        setup.refused("/api/bands/length", none).await,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn without_the_user_database_bands_say_so() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path().canonicalize().expect("canonical");
    let setup = Setup {
        state: AppState::new(root.clone()),
        root,
        _dir: dir,
    };
    let (status, _) = setup.call(Method::GET, "/api/bands", None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}
