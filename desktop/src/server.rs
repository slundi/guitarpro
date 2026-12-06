//! The embedded `web_server`: the same state and router as `score_server`,
//! on `127.0.0.1` at a port the OS picks, locked to the app's window by an
//! [`AccessToken`].

use std::net::Ipv4Addr;
use std::path::Path;

use anyhow::{Context, Result};
use tokio::net::TcpListener;
use web_server::config::ServerConfig;
use web_server::frontend;
use web_server::http::access_token::{self, AccessToken};
use web_server::launch::{self, Overrides};

/// A server running in the background of the current Tokio runtime.
#[derive(Debug)]
pub struct Server {
    /// The URL to open the window at: it carries the access token once, and
    /// the preloaded score's id when there is one.
    pub start_url: String,
}

/// Build the state from `overrides` and `config`, preload `file` when
/// given, bind `127.0.0.1:0` and serve in the background (a task on the
/// current Tokio runtime, so call it from inside one).
pub async fn start(
    overrides: Overrides,
    config: &ServerConfig,
    file: Option<&Path>,
) -> Result<Server> {
    let state = launch::build_state(overrides, config)?;
    state.spawn_sweep();
    let preloaded = match file {
        Some(path) => Some(launch::preload_file(&state, path).await?),
        None => None,
    };

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .context("Cannot listen on 127.0.0.1")?;
    let port = listener.local_addr()?.port();
    let token = AccessToken::random(port);
    let start_url = start_url(port, token.secret(), preloaded);

    let router = frontend::router(state, port).layer(axum::middleware::from_fn_with_state(
        token,
        access_token::require,
    ));
    tokio::spawn(async move {
        if let Err(err) = axum::serve(listener, router).await {
            tracing::error!("the embedded server stopped: {err}");
        }
    });
    tracing::info!(port, "serving the window on 127.0.0.1");
    Ok(Server { start_url })
}

/// `http://127.0.0.1:<port>/?token=<secret>[&id=<uuid>]`.
fn start_url(port: u16, secret: &str, preloaded: Option<uuid::Uuid>) -> String {
    let key = access_token::QUERY_KEY;
    match preloaded {
        Some(id) => format!("http://127.0.0.1:{port}/?{key}={secret}&id={id}"),
        None => format!("http://127.0.0.1:{port}/?{key}={secret}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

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

    /// Send a bare HTTP/1.1 GET and return the whole response as text.
    async fn http_get(port: u16, target: &str, cookie: Option<&str>) -> Result<String> {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await?;
        let cookie = cookie
            .map(|value| format!("Cookie: {value}\r\n"))
            .unwrap_or_default();
        let request = format!(
            "GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n{cookie}Connection: close\r\n\r\n"
        );
        stream.write_all(request.as_bytes()).await?;
        let mut response = Vec::new();
        stream.read_to_end(&mut response).await?;
        Ok(String::from_utf8_lossy(&response).into_owned())
    }

    fn header<'a>(response: &'a str, name: &str) -> Option<&'a str> {
        response.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name).then(|| value.trim())
        })
    }

    #[test]
    fn the_start_url_carries_the_token_and_the_score() {
        assert_eq!(
            start_url(4242, "abc", None),
            "http://127.0.0.1:4242/?token=abc"
        );
        let id = uuid::Uuid::nil();
        assert_eq!(
            start_url(4242, "abc", Some(id)),
            format!("http://127.0.0.1:4242/?token=abc&id={id}")
        );
    }

    #[tokio::test]
    async fn only_the_window_with_the_token_gets_the_app() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let score = Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Chords.gp5");
        let server = start(
            overrides_in(dir.path()),
            &ServerConfig::default(),
            Some(&score),
        )
        .await?;

        let rest = server
            .start_url
            .strip_prefix("http://127.0.0.1:")
            .unwrap_or_default();
        let (port, target) = rest.split_once('/').unwrap_or_default();
        let port: u16 = port.parse()?;
        let target = format!("/{target}");
        assert!(target.contains("&id="), "{target}");

        // Another local client, without the token.
        let refused = http_get(port, "/api/soundfont/info", None).await?;
        assert!(refused.starts_with("HTTP/1.1 403"), "{refused}");

        // The window's first request: a cookie, and the URL without the token.
        let first = http_get(port, &target, None).await?;
        assert!(first.starts_with("HTTP/1.1 303"), "{first}");
        let location = header(&first, "location").unwrap_or_default();
        assert!(location.starts_with("/?id="), "{location}");
        let cookie = header(&first, "set-cookie")
            .and_then(|value| value.split(';').next())
            .unwrap_or_default()
            .to_owned();

        let page = http_get(port, location, Some(&cookie)).await?;
        assert!(page.starts_with("HTTP/1.1 200"), "{page}");
        let api = http_get(port, "/api/soundfont/info", Some(&cookie)).await?;
        assert!(api.starts_with("HTTP/1.1 200"), "{api}");
        Ok(())
    }
}
