//! The tags endpoints and the search by tag through the router.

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

impl Setup {
    /// Three indexed scores, an index and a user library beside them.
    async fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let base = dir.path().canonicalize().expect("canonical");
        let root = base.join("scores");
        std::fs::create_dir_all(&root).expect("root");
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../test");
        for (from, to) in [
            ("Demo v5.gp5", "demo.gp5"),
            ("let-ring.gp", "let-ring.gp"),
            ("Slides.gp5", "slides.gp5"),
        ] {
            std::fs::copy(fixtures.join(from), root.join(to)).expect("copy");
        }
        let index = LibraryIndex::open(&base.join("index.db")).expect("index");
        let userdata = UserLibrary::open(&base.join("library.db")).expect("user library");
        let state = AppState::new(root.clone())
            .with_index(Some(index))
            .with_userdata(Some(userdata))
            .with_allow_edit(true);
        let setup = Self {
            _dir: dir,
            root,
            state,
        };
        setup.reindex().await;
        setup
    }

    async fn reindex(&self) {
        let mut events = self.state.library.rebuild(false).expect("run");
        while events.recv().await.is_some() {}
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

    async fn get(&self, uri: &str) -> (StatusCode, Value) {
        self.call(Method::GET, uri, None).await
    }

    async fn post(&self, uri: &str, body: Value) -> (StatusCode, Value) {
        self.call(Method::POST, uri, Some(body)).await
    }

    async fn tag(&self, names: &[&str], add: &[&str]) -> Value {
        let paths: Vec<String> = names.iter().map(|name| self.path(name)).collect();
        let (status, body) = self
            .post("/api/tags/apply", json!({ "paths": paths, "add": add }))
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }

    /// The file names a search finds, in order.
    async fn search(&self, params: &[(&str, &str)]) -> Vec<String> {
        let query = serde_urlencoded::to_string(params).expect("query");
        let (status, body) = self.get(&format!("/api/search?{query}")).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let mut names: Vec<String> = body["results"]
            .as_array()
            .expect("results")
            .iter()
            .filter_map(|hit| hit["path"].as_str()?.rsplit('/').next().map(str::to_owned))
            .collect();
        names.sort();
        names
    }
}

fn id_of(list: &Value, name: &str) -> i64 {
    list.as_array()
        .and_then(|items| items.iter().find(|item| item["name"] == name))
        .and_then(|item| item["id"].as_i64())
        .expect("an id")
}

#[tokio::test]
async fn files_are_tagged_searched_and_grouped() {
    let setup = Setup::new().await;
    let body = setup
        .tag(&["demo.gp5", "slides.gp5"], &["mood:calm", "to learn"])
        .await;
    assert_eq!(
        body["files"][&setup.path("demo.gp5")]
            .as_array()
            .map(Vec::len),
        Some(2)
    );
    assert_eq!(body["skipped"], 0);
    let body = setup.tag(&["let-ring.gp"], &["mood:sad"]).await;
    let (calm, sad) = (id_of(&body["tags"], "calm"), id_of(&body["tags"], "sad"));
    let learn = id_of(&body["tags"], "to learn");
    let mood = id_of(&body["namespaces"], "mood");

    let found = setup.search(&[("tags", &calm.to_string())]).await;
    assert_eq!(found, ["demo.gp5", "slides.gp5"]);
    let either = format!("{calm},{sad}");
    assert_eq!(setup.search(&[("tags", &either)]).await.len(), 3);
    let both = format!("{either}\n{learn}");
    assert_eq!(setup.search(&[("tags", &both)]).await.len(), 2);
    assert!(setup.search(&[("tags", "0")]).await.is_empty());
    let found = setup.search(&[("without_tags", &calm.to_string())]).await;
    assert_eq!(found, ["let-ring.gp"]);

    let (_, grouped) = setup.get(&format!("/api/search?group=tag:{mood}")).await;
    assert_eq!(grouped["groups"][0]["name"], "calm");
    assert_eq!(grouped["groups"][0]["count"], 2);
    let uri = format!("/api/search/paths?group=tag:{mood}&group_key={sad}");
    let (_, paths) = setup.get(&uri).await;
    assert_eq!(paths["paths"], json!([setup.path("let-ring.gp")]));

    let (_, files) = setup
        .post(
            "/api/tags/files",
            json!({ "paths": [setup.path("let-ring.gp"), "/nowhere.gp5"] }),
        )
        .await;
    assert_eq!(files["files"], json!({ setup.path("let-ring.gp"): [sad] }));
}

#[tokio::test]
async fn tags_and_namespaces_are_managed() {
    let setup = Setup::new().await;
    let body = setup
        .tag(&["demo.gp5"], &["band:testing", "mood:calm"])
        .await;
    let band = id_of(&body["namespaces"], "band");
    let edit = json!({ "id": band, "one_value": true, "color": "red" });
    let (status, body) = setup.post("/api/tags/namespace", edit).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["namespaces"][0]["color"], "red");
    let body = setup.tag(&["demo.gp5"], &["band:approved"]).await;
    let testing = id_of(&body["tags"], "testing");
    assert_eq!(
        body["files"][&setup.path("demo.gp5")]
            .as_array()
            .map(Vec::len),
        Some(2)
    );

    let clash = json!({ "id": band, "name": "Mood" });
    let (status, _) = setup.post("/api/tags/namespace", clash).await;
    assert_eq!(status, StatusCode::CONFLICT);

    let rename = json!({ "id": testing, "name": "band:approved" });
    let (status, body) = setup.post("/api/tags/rename", rename).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["tags"].as_array().map(Vec::len), Some(2), "merged");
    let (status, _) = setup
        .post("/api/tags/rename", json!({ "id": testing, "name": "x" }))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let approved = id_of(&body["tags"], "approved");
    let (_, body) = setup
        .post("/api/tags/remove", json!({ "id": approved }))
        .await;
    assert_eq!(body["namespaces"].as_array().map(Vec::len), Some(1));

    for bad in ["", "tag:x", "two words:x"] {
        let body = json!({ "paths": [setup.path("demo.gp5")], "add": [bad] });
        let (status, _) = setup.post("/api/tags/apply", body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad:?}");
    }
    // Without a file, a tag is only created.
    let (status, body) = setup
        .post("/api/tags/apply", json!({ "paths": [], "add": ["later"] }))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["tags"][0]["name"], "later");
    assert_eq!(body["tags"][0]["files"], 0);

    let outside = json!({ "paths": ["/etc/passwd"], "add": ["x"] });
    let (status, _) = setup.post("/api/tags/apply", outside).await;
    assert!(status.is_client_error());
}

#[tokio::test]
async fn tags_follow_their_files() {
    let setup = Setup::new().await;
    setup.tag(&["demo.gp5"], &["calm"]).await;
    let count = async |name: &str| {
        let body = json!({ "paths": [setup.path(name)] });
        let (_, files) = setup.post("/api/tags/files", body).await;
        files["files"][&setup.path(name)]
            .as_array()
            .map_or(0, Vec::len)
    };

    // Renamed outside the app: at the end of the next index run.
    std::fs::rename(setup.path("demo.gp5"), setup.path("moved.gp5")).expect("rename");
    setup.reindex().await;
    assert_eq!(count("moved.gp5").await, 1);

    // Gone for good: listed, then forgotten.
    std::fs::remove_file(setup.path("moved.gp5")).expect("remove");
    setup.reindex().await;
    let (_, missing) = setup.get("/api/tags/missing").await;
    assert_eq!(missing["files"][0]["path"], json!(setup.path("moved.gp5")));
    let query = serde_urlencoded::to_string([("path", setup.path("moved.gp5"))]).expect("query");
    let (_, found) = setup.get(&format!("/api/tags/find?{query}")).await;
    assert_eq!(found["candidates"], json!([]));
    let to_other = json!({ "from": setup.path("moved.gp5"), "to": setup.path("slides.gp5") });
    let (status, moved) = setup.post("/api/tags/move", to_other).await;
    assert_eq!((status, &moved["moved"]), (StatusCode::OK, &json!(1)));
    let body = json!({ "path": setup.path("slides.gp5") });
    let (_, forgotten) = setup.post("/api/tags/forget", body).await;
    assert_eq!(forgotten["forgotten"], 1);
}

#[tokio::test]
async fn without_the_user_database_tags_say_so() {
    let dir = tempfile::tempdir().expect("temp dir");
    let setup = Setup {
        root: dir.path().to_path_buf(),
        state: AppState::new(dir.path().to_path_buf()),
        _dir: dir,
    };
    let (status, _) = setup.get("/api/tags").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}
