//! The MusicBrainz web service client: one request at a time for the whole
//! server, spaced by at least [`ClientConfig::interval`] (MusicBrainz asks
//! for one per second on average), with our User-Agent; a 503 ("busy",
//! per client or server-wide) waits for `Retry-After` or a growing pause,
//! then tries again.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::de::DeserializeOwned;
use tokio::sync::Mutex;
use tokio::time::Instant;

use super::api::{
    ArtistLookup, ArtistSearch, Recording, RecordingSearch, ReleaseGroupLookup, ReleaseGroupSearch,
};

/// MusicBrainz asks for `Application/version ( contact )`; the repository
/// page is the contact.
pub const USER_AGENT: &str = concat!(
    "scorelib/",
    env!("CARGO_PKG_VERSION"),
    " ( https://codeberg.org/slundi/scorelib )"
);
pub const API_BASE: &str = "https://musicbrainz.org/ws/2";

/// Search hits asked for: all the recordings of a song by an artist rarely
/// exceed it once limited to official releases (18 for Queen's "Innuendo").
const SEARCH_LIMIT: &str = "25";

#[derive(Debug, Clone)]
pub struct ClientConfig {
    /// Without the trailing slash.
    pub base: String,
    /// Between two requests (start to start).
    pub interval: Duration,
    /// Tries of one request answered 503 before giving up.
    pub busy_tries: u32,
    /// The first pause after a 503 without `Retry-After`, doubled each time.
    pub busy_pause: Duration,
    pub timeout: Duration,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            base: API_BASE.to_owned(),
            // A margin over one per second: MusicBrainz answered 503 to
            // requests 1.3 s apart while busy.
            interval: Duration::from_millis(1100),
            busy_tries: 6,
            busy_pause: Duration::from_secs(2),
            timeout: Duration::from_secs(30),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("MusicBrainz unreachable: {0}")]
    Network(String),
    #[error("MusicBrainz is busy (503, {0} tries)")]
    Busy(u32),
    #[error("MusicBrainz answered {status}: {detail}")]
    Status { status: u16, detail: String },
    #[error("unexpected answer from MusicBrainz: {0}")]
    Json(String),
}

impl ApiError {
    /// Worth trying the same file again later (the network, a busy or
    /// failing server); a refused query or an odd answer isn't.
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Network(_) | Self::Busy(_) => true,
            Self::Status { status, .. } => *status >= 500,
            Self::Json(_) => false,
        }
    }
}

/// An HTTP client with our User-Agent (for MusicBrainz and the Cover Art
/// Archive). It follows redirects (covers live on archive.org).
pub fn http_client(timeout: Duration) -> Result<reqwest::Client, ApiError> {
    // reqwest is built without a TLS provider: aws-lc (rustls' default,
    // with post-quantum key exchange) doesn't cross-compile for Windows
    // here, so ring, deprecated for that reason only — public metadata
    // doesn't need it. Installing twice is fine.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(timeout)
        .gzip(true)
        .build()
        .map_err(|err| ApiError::Network(err.to_string()))
}

/// A client for long downloads (a dump takes over an hour): no overall
/// timeout, but connecting and each read are bounded.
pub fn streaming_client() -> Result<reqwest::Client, ApiError> {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(Duration::from_secs(120))
        .build()
        .map_err(|err| ApiError::Network(err.to_string()))
}

/// Requests started at least `interval` apart, whoever sends them.
pub struct Throttle {
    interval: Duration,
    /// When the next request may start.
    next_turn: Mutex<Instant>,
}

impl Throttle {
    pub fn new(interval: Duration) -> Self {
        Self {
            interval,
            next_turn: Mutex::new(Instant::now()),
        }
    }

    /// Wait for our turn; the lock is held until the slot is taken, so
    /// callers queue up.
    pub async fn wait_turn(&self) {
        let mut next = self.next_turn.lock().await;
        tokio::time::sleep_until(*next).await;
        *next = Instant::now() + self.interval;
    }
}

pub struct ApiClient {
    http: reqwest::Client,
    config: ClientConfig,
    throttle: Throttle,
    requests: AtomicU64,
}

impl ApiClient {
    pub fn new(config: ClientConfig) -> Result<Self, ApiError> {
        Ok(Self {
            http: http_client(config.timeout)?,
            throttle: Throttle::new(config.interval),
            config,
            requests: AtomicU64::new(0),
        })
    }

    /// Requests sent since the server started.
    pub fn requests(&self) -> u64 {
        self.requests.load(Ordering::Relaxed)
    }

    async fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<T, ApiError> {
        let url = format!("{}{path}", self.config.base);
        let mut pause = self.config.busy_pause;
        for attempt in 1..=self.config.busy_tries.max(1) {
            self.throttle.wait_turn().await;
            self.requests.fetch_add(1, Ordering::Relaxed);
            let response = self
                .http
                .get(&url)
                .query(query)
                .query(&[("fmt", "json")])
                .send()
                .await
                .map_err(|err| ApiError::Network(err.to_string()))?;
            let status = response.status().as_u16();
            if status == 503 {
                if attempt == self.config.busy_tries {
                    break;
                }
                let retry_after = response
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|value| value.to_str().ok())
                    .and_then(|value| value.trim().parse::<u64>().ok())
                    .map(Duration::from_secs)
                    .unwrap_or_default();
                let wait = retry_after.max(pause);
                tracing::debug!(%url, attempt, ?wait, "MusicBrainz busy (503), waiting");
                tokio::time::sleep(wait).await;
                pause = pause.saturating_mul(2);
                continue;
            }
            let body = response
                .bytes()
                .await
                .map_err(|err| ApiError::Network(err.to_string()))?;
            if status != 200 {
                let detail = String::from_utf8_lossy(&body).chars().take(200).collect();
                return Err(ApiError::Status { status, detail });
            }
            return serde_json::from_slice(&body).map_err(|err| ApiError::Json(err.to_string()));
        }
        Err(ApiError::Busy(self.config.busy_tries))
    }

    /// The recordings of `title` by `artist`, official releases only, or
    /// any.
    pub async fn search_recordings(
        &self,
        artist: &str,
        title: &str,
        official_only: bool,
    ) -> Result<RecordingSearch, ApiError> {
        let mut query = format!("recording:{} AND artist:{}", phrase(title), phrase(artist));
        if official_only {
            query.push_str(" AND status:official");
        }
        self.get("/recording", &[("query", &query), ("limit", SEARCH_LIMIT)])
            .await
    }

    /// A recording with its genres.
    pub async fn lookup_recording(&self, mbid: &str) -> Result<Recording, ApiError> {
        self.get(&format!("/recording/{mbid}"), &[("inc", "genres")])
            .await
    }

    pub async fn search_artists(&self, name: &str) -> Result<ArtistSearch, ApiError> {
        let query = format!("artist:{}", phrase(name));
        self.get("/artist", &[("query", &query), ("limit", "10")])
            .await
    }

    /// An artist with its links, genres and aliases.
    pub async fn lookup_artist(&self, mbid: &str) -> Result<ArtistLookup, ApiError> {
        self.get(
            &format!("/artist/{mbid}"),
            &[("inc", "url-rels+genres+aliases")],
        )
        .await
    }

    /// The release groups called `title` of the artist `artist_mbid`.
    pub async fn search_release_groups(
        &self,
        title: &str,
        artist_mbid: &str,
    ) -> Result<ReleaseGroupSearch, ApiError> {
        let query = format!(
            "releasegroup:{} AND arid:{}",
            phrase(title),
            phrase(artist_mbid)
        );
        self.get("/release-group", &[("query", &query), ("limit", "10")])
            .await
    }

    /// A release group with its genres and links.
    pub async fn lookup_release_group(&self, mbid: &str) -> Result<ReleaseGroupLookup, ApiError> {
        self.get(
            &format!("/release-group/{mbid}"),
            &[("inc", "genres+url-rels")],
        )
        .await
    }
}

/// A Lucene phrase: in quotes, which leaves only `\` and `"` to escape.
pub fn phrase(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phrases_escape_quotes_and_backslashes() {
        assert_eq!(phrase("Innuendo"), "\"Innuendo\"");
        assert_eq!(phrase("12\" Mix"), "\"12\\\" Mix\"");
        assert_eq!(phrase("AC\\DC"), "\"AC\\\\DC\"");
        // Lucene operators are just text inside a phrase.
        assert_eq!(phrase("AND OR (NOT)"), "\"AND OR (NOT)\"");
    }

    #[test]
    fn the_user_agent_names_the_app_its_version_and_contact() {
        assert!(USER_AGENT.starts_with("scorelib/"));
        assert!(USER_AGENT.ends_with(" ( https://codeberg.org/slundi/scorelib )"));
        assert!(USER_AGENT.contains(env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn transient_errors_are_retried_later() {
        assert!(ApiError::Network("down".to_owned()).is_transient());
        assert!(ApiError::Busy(6).is_transient());
        assert!(
            ApiError::Status {
                status: 502,
                detail: String::new()
            }
            .is_transient()
        );
        assert!(
            !ApiError::Status {
                status: 400,
                detail: String::new()
            }
            .is_transient()
        );
        assert!(!ApiError::Json("eof".to_owned()).is_transient());
    }
}
