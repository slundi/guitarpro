//! A second `score_server` on a port that is taken: when a guitar-io server
//! answers there, the browser opens on it (with the score asked for)
//! instead of failing. The desktop launcher of the `.deb` starts
//! `score_server` on every click, and the user unit may already run one.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The `name` `GET /api/server` answers with.
pub const SERVER_NAME: &str = "guitar-io";

/// How long the server already there has to say what it is.
const PROBE_TIMEOUT: Duration = Duration::from_secs(3);

/// How long it may take to open the score (a large file is parsed first).
const OPEN_TIMEOUT: Duration = Duration::from_secs(60);

/// `GET /api/server`: which program answers on the port.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerInfo {
    pub name: String,
    pub version: String,
}

impl ServerInfo {
    /// This server.
    pub fn current() -> Self {
        Self {
            name: SERVER_NAME.to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
        }
    }
}

/// The page the browser opens, on the score `id` when there is one.
pub fn page_url(port: u16, id: Option<Uuid>) -> String {
    match id {
        Some(id) => format!("http://localhost:{port}/?id={id}"),
        None => format!("http://localhost:{port}"),
    }
}

/// Where this machine reaches a server bound to `addr`: the loopback
/// address for "every address" (`0.0.0.0`, `::`).
pub fn local_addr(addr: SocketAddr) -> SocketAddr {
    let ip = match addr.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        ip => ip,
    };
    SocketAddr::new(ip, addr.port())
}

/// The page to open on the guitar-io server already listening on `addr`,
/// with `file` opened there; `None` when what answers isn't one.
///
/// A file the server refuses (outside its root, unreadable) is logged and
/// the page opens without it.
pub async fn page_on_running(addr: SocketAddr, file: Option<&Path>) -> Option<String> {
    let client = local_client()?;
    let base = format!("http://{}", local_addr(addr));
    if !is_guitar_io(&client, &base).await {
        return None;
    }
    let id = match file {
        Some(file) => open_there(&client, &base, file).await,
        None => None,
    };
    Some(page_url(addr.port(), id))
}

/// A client for this machine only: no proxy (`HTTP_PROXY` would catch
/// `localhost`), no TLS needed but reqwest wants a provider installed.
fn local_client() -> Option<reqwest::Client> {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .no_proxy()
        .build()
        .inspect_err(|err| tracing::warn!("no HTTP client to reach the running server: {err}"))
        .ok()
}

async fn is_guitar_io(client: &reqwest::Client, base: &str) -> bool {
    let response = client
        .get(format!("{base}/api/server"))
        .timeout(PROBE_TIMEOUT)
        .send()
        .await;
    let Ok(response) = response else {
        return false;
    };
    if !response.status().is_success() {
        return false;
    }
    response
        .json::<ServerInfo>()
        .await
        .is_ok_and(|info| info.name == SERVER_NAME)
}

#[derive(Deserialize)]
struct Opened {
    id: Uuid,
}

/// Open `file` on the running server: the id of its session, `None` when
/// it can't.
async fn open_there(client: &reqwest::Client, base: &str, file: &Path) -> Option<Uuid> {
    let path = match file.canonicalize() {
        Ok(path) => path,
        Err(err) => {
            tracing::warn!(path = %file.display(), "cannot open the score: {err}");
            return None;
        }
    };
    let response = client
        .post(format!("{base}/api/score/open"))
        .timeout(OPEN_TIMEOUT)
        .json(&serde_json::json!({ "path": path.to_string_lossy() }))
        .send()
        .await;
    let response = match response {
        Ok(response) => response,
        Err(err) => {
            tracing::warn!(path = %path.display(), "the running server did not open the score: {err}");
            return None;
        }
    };
    let status = response.status();
    if !status.is_success() {
        let detail = response.text().await.unwrap_or_default();
        tracing::warn!(
            path = %path.display(),
            "the running server refused the score ({status}): {detail}"
        );
        return None;
    }
    response.json::<Opened>().await.ok().map(|opened| opened.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_opens_on_the_score_when_there_is_one() {
        assert_eq!(page_url(3000, None), "http://localhost:3000");
        let id = Uuid::nil();
        assert_eq!(
            page_url(8080, Some(id)),
            format!("http://localhost:8080/?id={id}")
        );
    }

    #[test]
    fn every_address_is_reached_through_loopback() {
        let cases = [
            ("0.0.0.0:3000", "127.0.0.1:3000"),
            ("[::]:3000", "[::1]:3000"),
            ("127.0.0.1:3000", "127.0.0.1:3000"),
            ("192.168.1.5:80", "192.168.1.5:80"),
        ];
        for (bound, reached) in cases {
            let bound: SocketAddr = bound.parse().unwrap_or_else(|err| panic!("{bound}: {err}"));
            assert_eq!(local_addr(bound).to_string(), reached, "{bound}");
        }
    }

    #[test]
    fn the_current_server_says_its_name() {
        let info = ServerInfo::current();
        assert_eq!(info.name, SERVER_NAME);
        assert!(!info.version.is_empty());
    }
}
