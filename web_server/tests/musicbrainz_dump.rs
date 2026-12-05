//! Importing a MusicBrainz dump (docs/Roadmap-musicbrainz.md, phase 4)
//! through the router, from a fake data.metabrainz.org: real dump lines,
//! archives built here, range requests and a download cut midway.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tower::ServiceExt;
use web_server::http::api_routes;
use web_server::service::musicbrainz::dump::import::DumpConfig;
use web_server::state::AppState;
use web_server::store::index::LibraryIndex;
use web_server::store::musicbrainz::MusicBrainzDb;

const FOLDER: &str = "20261202-001001";
const QUEEN: &str = "0383dadf-2a4e-4d10-a46a-e9e041da8eb3";
const INNUENDO: &str = "daf57856-a734-3441-b0fd-26aa5f28ca64";

/// A `.tar.xz` holding `mbdump/<entity>` with `lines`, as the dumps are.
fn archive(entity: &str, lines: &[String]) -> Vec<u8> {
    let body = lines.join("\n") + "\n";
    let mut tarball = tar::Builder::new(Vec::new());
    for (path, content) in [
        ("TIMESTAMP", "2026-12-02".as_bytes()),
        (&*format!("mbdump/{entity}"), body.as_bytes()),
    ] {
        let mut header = tar::Header::new_gnu();
        header.set_size(content.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        tarball
            .append_data(&mut header, path, content)
            .expect("append");
    }
    let mut xz = Vec::new();
    lzma_rs::xz_compress(
        &mut std::io::Cursor::new(tarball.into_inner().expect("tar")),
        &mut xz,
    )
    .expect("compress");
    xz
}

fn real_lines(fixture: &str) -> Vec<String> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/service/musicbrainz/fixtures")
        .join(fixture);
    std::fs::read_to_string(path)
        .expect("fixture")
        .lines()
        .map(str::to_owned)
        .collect()
}

/// The three archives: real lines nobody's library has, plus Queen, its
/// album Innuendo and a release with "All God's People" on it.
fn archives() -> HashMap<String, Vec<u8>> {
    let mut artists = real_lines("dump_artist.jsonl");
    artists.push(
        json!({
            "id": QUEEN, "name": "Queen", "sort-name": "Queen", "type": "Group", "country": "GB",
            "area": { "name": "United Kingdom" }, "genres": [{ "name": "rock", "count": 9 }],
            "aliases": [{ "name": "クイーン" }],
            "relations": [{ "type": "wikidata", "url": { "resource": "https://www.wikidata.org/wiki/Q15862" } }]
        })
        .to_string(),
    );
    let credit = json!([{ "name": "Queen", "artist": { "id": QUEEN, "name": "Queen", "sort-name": "Queen" } }]);
    let mut groups = real_lines("dump_release_group.jsonl");
    groups.push(
        json!({
            "id": INNUENDO, "title": "Innuendo", "primary-type": "Album", "first-release-date": "1991-02-04",
            "genres": [{ "name": "art rock", "count": 3 }], "relations": [], "artist-credit": credit
        })
        .to_string(),
    );
    let mut releases = real_lines("dump_release.jsonl");
    releases.push(
        json!({
            "id": "75970015-733d-4e48-a45b-5bae26f342a3", "date": "1991-02-04",
            "release-group": { "id": INNUENDO, "first-release-date": "1991-02-04" },
            "cover-art-archive": { "front": true }, "artist-credit": credit,
            "media": [{ "tracks": [
                { "recording": { "id": "2cb525eb-6ebd-43f6-9baf-36d8b0713e0c", "title": "All God’s People",
                                 "length": 261000, "genres": [], "artist-credit": credit } },
                { "recording": { "id": "00000000-0000-0000-0000-000000000001", "title": "Headlong",
                                 "length": 278000, "genres": [], "artist-credit": credit } }
            ] }]
        })
        .to_string(),
    );
    HashMap::from([
        ("artist.tar.xz".to_owned(), archive("artist", &artists)),
        (
            "release-group.tar.xz".to_owned(),
            archive("release-group", &groups),
        ),
        ("release.tar.xz".to_owned(), archive("release", &releases)),
    ])
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[derive(Default)]
struct Fake {
    files: Mutex<HashMap<String, Vec<u8>>>,
    /// SHA256SUMS as served (a test may break a line).
    sums: Mutex<String>,
    /// Full downloads asked, by file.
    downloads: Mutex<HashMap<String, usize>>,
    /// The next full downloads of these files are cut midway.
    cut: Mutex<HashMap<String, usize>>,
    requests: AtomicUsize,
}

type Shared = Arc<Fake>;

async fn latest(State(fake): State<Shared>) -> String {
    fake.requests.fetch_add(1, Ordering::SeqCst);
    format!("{FOLDER}\n")
}

async fn dump_file(
    State(fake): State<Shared>,
    Path((folder, file)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    fake.requests.fetch_add(1, Ordering::SeqCst);
    if folder != FOLDER {
        return StatusCode::NOT_FOUND.into_response();
    }
    if file == "SHA256SUMS" {
        return fake
            .sums
            .lock()
            .map(|sums| sums.clone())
            .unwrap_or_default()
            .into_response();
    }
    let Some(bytes) = fake
        .files
        .lock()
        .ok()
        .and_then(|files| files.get(&file).cloned())
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if let Some(range) = headers.get("range").and_then(|value| value.to_str().ok()) {
        let count: usize = range.trim_start_matches("bytes=-").parse().unwrap_or(0);
        let start = bytes.len().saturating_sub(count);
        return (StatusCode::PARTIAL_CONTENT, bytes[start..].to_vec()).into_response();
    }
    if let Ok(mut downloads) = fake.downloads.lock() {
        *downloads.entry(file.clone()).or_default() += 1;
    }
    let cut = fake
        .cut
        .lock()
        .ok()
        .is_some_and(|mut cut| match cut.get_mut(&file) {
            Some(left) if *left > 0 => {
                *left -= 1;
                true
            }
            _ => false,
        });
    if cut {
        // Half the file, then the connection breaks.
        let half = Bytes::copy_from_slice(&bytes[..bytes.len() / 2]);
        let pieces: Vec<Result<Bytes, std::io::Error>> = vec![
            Ok(half),
            Err(std::io::Error::new(
                std::io::ErrorKind::ConnectionReset,
                "cut",
            )),
        ];
        return Response::new(Body::from_stream(futures_util::stream::iter(pieces)));
    }
    bytes.into_response()
}

async fn fake_dumps() -> (String, Shared) {
    let fake = Shared::default();
    let files = archives();
    let sums: String = files
        .iter()
        .map(|(file, bytes)| format!("{} *{file}\n", sha256_hex(bytes)))
        .collect();
    *fake.sums.lock().expect("sums") = sums;
    *fake.files.lock().expect("files") = files;
    let app = Router::new()
        .route("/json-dumps/LATEST", get(latest))
        .route("/json-dumps/{folder}/{file}", get(dump_file))
        .with_state(Arc::clone(&fake));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move { axum::serve(listener, app).await });
    (format!("http://{address}/json-dumps"), fake)
}

struct Setup {
    _dir: tempfile::TempDir,
    state: AppState,
    fake: Shared,
}

async fn setup(max_block: u64) -> Setup {
    let (base, fake) = fake_dumps().await;
    let dir = tempfile::tempdir().expect("temp dir");
    let base_dir = dir.path().canonicalize().expect("canonical");
    let root: PathBuf = base_dir.join("scores");
    std::fs::create_dir_all(&root).expect("root");
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../test");
    // Queen, "All God´s People", album Innuendo; and Franck Duhamel.
    std::fs::copy(fixtures.join("dotted-gliss.gp3"), root.join("queen.gp3")).expect("copy");
    std::fs::copy(fixtures.join("Demo v5.gp5"), root.join("demo.gp5")).expect("copy");
    let state = AppState::new(root)
        .with_index(Some(
            LibraryIndex::open(&base_dir.join("index.db")).expect("index"),
        ))
        .with_musicbrainz(Some(
            MusicBrainzDb::open(&base_dir.join("musicbrainz.db")).expect("database"),
        ))
        .with_dump(DumpConfig {
            base,
            max_block,
            tries: 2,
            retry_pause: Duration::from_millis(1),
        });
    post(&state, "/api/index/rebuild", Some(json!({ "full": false }))).await;
    Setup {
        _dir: dir,
        state,
        fake,
    }
}

async fn post(state: &AppState, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let mut request = Request::builder().method("POST").uri(uri);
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

async fn status(state: &AppState) -> Value {
    let request = Request::builder()
        .uri("/api/musicbrainz/status")
        .body(Body::empty())
        .expect("request");
    let response = api_routes()
        .with_state(state.clone())
        .oneshot(request)
        .await
        .expect("response");
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

/// Start an import and wait for it to end; the status then.
async fn import(state: &AppState) -> Value {
    let (code, started) = post(state, "/api/musicbrainz/import", None).await;
    assert_eq!(code, StatusCode::ACCEPTED, "{started}");
    for _ in 0..1000 {
        let now = status(state).await;
        if now["import"]["running"] == false {
            return now;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    status(state).await
}

fn downloads(fake: &Fake, file: &str) -> usize {
    fake.downloads
        .lock()
        .map(|downloads| downloads.get(file).copied().unwrap_or(0))
        .unwrap_or(0)
}

#[tokio::test]
async fn a_dump_is_streamed_in_and_the_library_matched_locally() {
    let setup = setup(256 * 1024 * 1024).await;
    let after = import(&setup.state).await;
    let report = &after["import"];
    assert_eq!(report["error"], Value::Null, "{after}");
    assert_eq!(
        report["outcome"],
        format!("dump {FOLDER} imported: 1 artists, 1 albums, 1 songs; 1 files matched"),
        "only what the library needs: Queen, Innuendo, \"All God's People\" (not \"Headlong\")"
    );
    assert_eq!(
        (&after["artists"], &after["albums"], &after["songs"]),
        (&json!(1), &json!(1), &json!(1))
    );
    assert_eq!(after["files_matched"], 1);
    assert_eq!(after["unsure"], 0);
    assert_eq!(after["dump"]["folder"], FOLDER);
    assert_eq!(
        after["crawler"]["requests"], 0,
        "no request to the MusicBrainz API"
    );
    for file in ["artist.tar.xz", "release-group.tar.xz", "release.tar.xz"] {
        assert_eq!(downloads(&setup.fake, file), 1, "{file}");
    }

    // The same dump again: nothing downloaded.
    let again = import(&setup.state).await;
    assert_eq!(
        again["import"]["outcome"],
        format!("dump {FOLDER} already imported")
    );
    assert_eq!(downloads(&setup.fake, "artist.tar.xz"), 1);
}

#[tokio::test]
async fn a_checksum_mismatch_stops_and_the_next_try_resumes_at_that_pass() {
    let setup = setup(256 * 1024 * 1024).await;
    let good = setup.fake.sums.lock().expect("sums").clone();
    let broken: String = good
        .lines()
        .map(|line| {
            if line.ends_with("release.tar.xz") {
                format!("{} *release.tar.xz\n", "0".repeat(64))
            } else {
                format!("{line}\n")
            }
        })
        .collect();
    *setup.fake.sums.lock().expect("sums") = broken;
    let failed = import(&setup.state).await;
    let error = failed["import"]["error"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(
        error.contains("release.tar.xz") && error.contains("SHA-256"),
        "{failed}"
    );
    assert_eq!(failed["artists"], 0, "nothing swapped in");
    assert_eq!(failed["dump"], Value::Null);

    *setup.fake.sums.lock().expect("sums") = good;
    let fixed = import(&setup.state).await;
    assert_eq!(fixed["import"]["error"], Value::Null, "{fixed}");
    assert_eq!(fixed["files_matched"], 1);
    assert_eq!(
        downloads(&setup.fake, "artist.tar.xz"),
        1,
        "the artist pass was kept"
    );
    assert_eq!(downloads(&setup.fake, "release.tar.xz"), 2);
}

#[tokio::test]
async fn a_cut_download_restarts_its_pass() {
    let setup = setup(256 * 1024 * 1024).await;
    setup
        .fake
        .cut
        .lock()
        .expect("cut")
        .insert("release-group.tar.xz".to_owned(), 1);
    let after = import(&setup.state).await;
    assert_eq!(after["import"]["error"], Value::Null, "{after}");
    assert_eq!(after["albums"], 1);
    assert_eq!(
        downloads(&setup.fake, "release-group.tar.xz"),
        2,
        "cut, then again"
    );
}

#[tokio::test]
async fn archives_with_too_big_blocks_are_refused_before_decoding() {
    let setup = setup(16).await;
    let after = import(&setup.state).await;
    let error = after["import"]["error"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(
        error.contains("artist.tar.xz") && error.contains("block"),
        "{after}"
    );
    assert_eq!(
        downloads(&setup.fake, "artist.tar.xz"),
        0,
        "only its last bytes were read"
    );
}

#[tokio::test]
async fn one_import_at_a_time_and_only_with_the_index() {
    let setup = setup(256 * 1024 * 1024).await;
    let (first, _) = post(&setup.state, "/api/musicbrainz/import", None).await;
    let (second, body) = post(&setup.state, "/api/musicbrainz/import", None).await;
    assert_eq!(
        (first, second),
        (StatusCode::ACCEPTED, StatusCode::CONFLICT),
        "{body}"
    );
    let dir = tempfile::tempdir().expect("temp dir");
    let without_index = AppState::new(dir.path().to_path_buf()).with_musicbrainz(Some(
        MusicBrainzDb::open(&dir.path().join("musicbrainz.db")).expect("database"),
    ));
    let (code, body) = post(&without_index, "/api/musicbrainz/import", None).await;
    assert_eq!(code, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    let off = AppState::new(dir.path().to_path_buf());
    assert_eq!(
        post(&off, "/api/musicbrainz/import", None).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}
