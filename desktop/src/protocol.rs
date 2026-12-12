//! The embedded `web_server` behind a Tauri custom protocol: the window
//! loads `gio://localhost/` (`http://gio.localhost/` on Windows) and every
//! request it makes goes to the same axum router `score_server` serves, in
//! memory. No TCP port is opened, so no other process can reach the API and
//! the app never clashes with a `score_server` running on the same machine.

use std::path::Path;

use anyhow::Result;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, Response, StatusCode, header};
use tower::ServiceExt;
use web_server::config::ServerConfig;
use web_server::frontend;
use web_server::launch::{self, Overrides};

/// The custom scheme the window is served on.
pub const SCHEME: &str = "gio";

/// The router and the window's first URL.
pub struct App {
    pub router: Router,
    /// `/`, with the preloaded score's id when there is one.
    pub start_url: String,
}

/// Build the state from `overrides` and `config`, start its background
/// sweep and preload `file` when given (call it from inside a Tokio
/// runtime: the sweep is a task on it).
pub async fn prepare(
    overrides: Overrides,
    config: &ServerConfig,
    file: Option<&Path>,
) -> Result<App> {
    let state = launch::build_state(overrides, config)?;
    state.spawn_sweep();
    let preloaded = match file {
        Some(path) => Some(launch::preload_file(&state, path).await?),
        None => None,
    };
    Ok(App {
        router: frontend::app(state),
        start_url: start_url(origin(), preloaded),
    })
}

/// Where wry serves a custom scheme: `<scheme>://localhost` on Linux and
/// macOS, `http://<scheme>.localhost` on Windows (WebView2 can't serve
/// unknown schemes, so wry maps them onto a host).
fn origin() -> String {
    if cfg!(windows) {
        format!("http://{SCHEME}.localhost")
    } else {
        format!("{SCHEME}://localhost")
    }
}

/// `<origin>/[?id=<uuid>]`.
fn start_url(origin: String, preloaded: Option<uuid::Uuid>) -> String {
    match preloaded {
        Some(id) => format!("{origin}/?id={id}"),
        None => format!("{origin}/"),
    }
}

/// Answer one webview request with `router`.
///
/// The webview hands over the whole request body (uploads included) and
/// takes the whole response back: streamed responses (the SSE progress of
/// index runs and duplicate scans) arrive in one piece once they end.
pub async fn serve(router: Router, request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    let (mut parts, body) = request.into_parts();
    // The webview may not decode a compressed custom-scheme response, and
    // nothing is gained by compressing in memory.
    parts.headers.remove(header::ACCEPT_ENCODING);
    let method = parts.method.clone();
    let uri = parts.uri.clone();
    let request = Request::from_parts(parts, Body::from(body));

    let response = match router.oneshot(request).await {
        Ok(response) => response,
        Err(never) => match never {},
    };
    let (parts, body) = response.into_parts();
    tracing::debug!(%method, %uri, status = parts.status.as_u16(), "gio request");
    match axum::body::to_bytes(body, usize::MAX).await {
        Ok(bytes) => Response::from_parts(parts, bytes.to_vec()),
        Err(err) => {
            tracing::error!("cannot read the response body: {err}");
            let mut failed = Response::new(err.to_string().into_bytes());
            *failed.status_mut() = StatusCode::INTERNAL_SERVER_ERROR;
            failed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every database explicit inside `dir`, so the test never touches the
    /// user's own.
    fn overrides_in(dir: &Path) -> Overrides {
        Overrides {
            root: Some(dir.to_path_buf()),
            index: Some(dir.join("index.db")),
            favorites: Some(dir.join("library.db")),
            musicbrainz: Some(dir.join("musicbrainz.db")),
            ..Overrides::default()
        }
    }

    fn get(uri: &str) -> Result<Request<Vec<u8>>> {
        Ok(Request::get(uri).body(Vec::new())?)
    }

    fn content_type(response: &Response<Vec<u8>>) -> &str {
        response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
    }

    #[test]
    fn the_start_url_carries_the_score() {
        assert_eq!(
            start_url("gio://localhost".into(), None),
            "gio://localhost/"
        );
        let id = uuid::Uuid::nil();
        assert_eq!(
            start_url("http://gio.localhost".into(), Some(id)),
            format!("http://gio.localhost/?id={id}")
        );
    }

    #[test]
    fn the_origin_is_the_one_wry_serves_the_scheme_on() {
        let expected = if cfg!(windows) {
            "http://gio.localhost"
        } else {
            "gio://localhost"
        };
        assert_eq!(origin(), expected);
    }

    #[tokio::test]
    async fn the_page_and_the_api_answer_on_the_custom_scheme() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let score = Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Chords.gp5");
        let app = prepare(
            overrides_in(dir.path()),
            &ServerConfig::default(),
            Some(&score),
        )
        .await?;
        assert!(app.start_url.contains("/?id="), "{}", app.start_url);

        let page = serve(app.router.clone(), get(&app.start_url)?).await;
        assert_eq!(page.status(), StatusCode::OK);
        assert!(content_type(&page).starts_with("text/html"));

        let api = serve(
            app.router.clone(),
            get("gio://localhost/api/soundfont/info")?,
        )
        .await;
        assert_eq!(api.status(), StatusCode::OK);
        assert!(content_type(&api).starts_with("application/json"));

        // The preloaded score is there under the id in the start URL.
        let id = app.start_url.rsplit('=').next().unwrap_or_default();
        let score = serve(
            app.router,
            get(&format!("gio://localhost/api/score/{id}/raw"))?,
        )
        .await;
        assert_eq!(score.status(), StatusCode::OK, "{id}");
        Ok(())
    }

    #[tokio::test]
    async fn responses_are_never_compressed() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let app = prepare(overrides_in(dir.path()), &ServerConfig::default(), None).await?;
        let mut request = get("gio://localhost/")?;
        request
            .headers_mut()
            .insert(header::ACCEPT_ENCODING, "gzip, br".parse()?);
        let page = serve(app.router, request).await;
        assert_eq!(page.status(), StatusCode::OK);
        assert!(page.headers().get(header::CONTENT_ENCODING).is_none());
        assert!(String::from_utf8_lossy(page.body()).contains("<html"));
        Ok(())
    }

    #[tokio::test]
    async fn uploads_arrive_whole() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let app = prepare(overrides_in(dir.path()), &ServerConfig::default(), None).await?;
        let bytes =
            std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Chords.gp5"))?;
        let boundary = "guitar-io-test-boundary";
        let mut body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"Chords.gp5\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        )
        .into_bytes();
        body.extend_from_slice(&bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let request = Request::post("gio://localhost/api/score/upload")
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(body)?;
        let response = serve(app.router, request).await;
        assert!(
            response.status().is_success(),
            "{}: {}",
            response.status(),
            String::from_utf8_lossy(response.body())
        );
        Ok(())
    }
}
