//! Lock the server to one client: the desktop app's own window.
//!
//! The desktop app serves on `127.0.0.1`, where any local process could
//! call the API (read files under the root, change favorites). It opens its
//! window at `/?token=<secret>`; this middleware answers that first request
//! with a cookie holding the secret and a redirect to the same URL without
//! it, then lets through only the requests carrying the cookie. The page's
//! own `fetch`es, alphaTab's worker, fonts and SoundFont are same-origin, so
//! the webview sends the cookie on all of them.
//!
//! `score_server` doesn't use it: a browser user opens the URL by hand.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

/// The query parameter the window's first URL carries the secret in.
pub const QUERY_KEY: &str = "token";

/// The secret, and the name of the cookie that carries it.
#[derive(Clone, Debug)]
pub struct AccessToken {
    secret: Arc<str>,
    cookie: Arc<str>,
}

impl AccessToken {
    /// A fresh secret (two v4 UUIDs, 244 random bits from the OS) for a
    /// server on `port`.
    pub fn random(port: u16) -> Self {
        let secret = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        Self::new(&secret, port)
    }

    /// The token `secret` for a server on `port`. Cookies ignore the port,
    /// so the cookie name has it: two windows on two ports keep their own.
    pub fn new(secret: &str, port: u16) -> Self {
        Self {
            secret: Arc::from(secret),
            cookie: Arc::from(format!("guitar-io-token-{port}")),
        }
    }

    /// The secret, for the window's first URL (`?token=<secret>`).
    pub fn secret(&self) -> &str {
        &self.secret
    }

    fn matches(&self, candidate: &str) -> bool {
        constant_time_eq(self.secret.as_bytes(), candidate.as_bytes())
    }

    /// Whether one of the request's cookies carries the secret.
    fn in_cookies(&self, headers: &HeaderMap) -> bool {
        headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(';'))
            .filter_map(|pair| pair.trim().split_once('='))
            .any(|(name, value)| name == &*self.cookie && self.matches(value))
    }
}

/// Middleware: let through requests with the cookie; turn the first URL
/// (`?token=<secret>`) into the cookie; refuse everything else with a 403.
///
/// `router.layer(axum::middleware::from_fn_with_state(token, require))`
pub async fn require(State(token): State<AccessToken>, request: Request, next: Next) -> Response {
    if token.in_cookies(request.headers()) {
        return next.run(request).await;
    }
    let navigation = matches!(*request.method(), Method::GET | Method::HEAD);
    let query = request.uri().query().unwrap_or_default();
    let (secrets, rest) = split_token(query);
    if navigation && secrets.iter().any(|secret| token.matches(secret)) {
        let path = request.uri().path();
        let location = if rest.is_empty() {
            path.to_owned()
        } else {
            format!("{path}?{rest}")
        };
        let cookie = format!(
            "{}={}; Path=/; HttpOnly; SameSite=Strict",
            token.cookie, token.secret
        );
        return (
            StatusCode::SEE_OTHER,
            [(header::LOCATION, location), (header::SET_COOKIE, cookie)],
        )
            .into_response();
    }
    (
        StatusCode::FORBIDDEN,
        "This server only answers the guitar-io window.",
    )
        .into_response()
}

/// The values of every `token=` in `query`, and the query without them
/// (other parameters kept as they were, still encoded).
fn split_token(query: &str) -> (Vec<&str>, String) {
    let mut secrets = Vec::new();
    let mut rest = Vec::new();
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        match pair.split_once('=') {
            Some((QUERY_KEY, value)) => secrets.push(value),
            _ => rest.push(pair),
        }
    }
    (secrets, rest.join("&"))
}

/// Compare without stopping at the first difference, so the time taken
/// doesn't tell how much of a guess was right.
fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .fold(0u8, |acc, (one, other)| acc | (one ^ other))
            == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::body::Body;
    use axum::routing::{get, post};
    use tower::ServiceExt;

    const SECRET: &str = "0123456789abcdef";

    fn locked() -> Router {
        Router::new()
            .route("/", get(|| async { "page" }))
            .route("/api/thing", get(|| async { "data" }))
            .route("/api/change", post(|| async { "changed" }))
            .layer(axum::middleware::from_fn_with_state(
                AccessToken::new(SECRET, 4242),
                require,
            ))
    }

    async fn send(request: Request<Body>) -> Response {
        locked()
            .oneshot(request)
            .await
            .unwrap_or_else(|never| match never {})
    }

    fn header_of(response: &Response, name: header::HeaderName) -> &str {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
    }

    async fn text_of(response: Response) -> String {
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 16)
            .await
            .unwrap_or_default();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    #[tokio::test]
    async fn without_the_cookie_or_the_token_it_is_refused() -> Result<(), axum::http::Error> {
        for uri in ["/", "/api/thing", "/?token=wrong", "/?token="] {
            let response = send(Request::get(uri).body(Body::empty())?).await;
            assert_eq!(response.status(), StatusCode::FORBIDDEN, "{uri}");
        }
        Ok(())
    }

    #[tokio::test]
    async fn the_first_url_sets_the_cookie_and_drops_the_token() -> Result<(), axum::http::Error> {
        let uri = format!("/?id=abc&token={SECRET}&tab=a%20b");
        let response = send(Request::get(uri).body(Body::empty())?).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_of(&response, header::LOCATION), "/?id=abc&tab=a%20b");
        assert_eq!(
            header_of(&response, header::SET_COOKIE),
            format!("guitar-io-token-4242={SECRET}; Path=/; HttpOnly; SameSite=Strict")
        );

        let response = send(Request::get(format!("/?token={SECRET}")).body(Body::empty())?).await;
        assert_eq!(header_of(&response, header::LOCATION), "/");
        Ok(())
    }

    #[tokio::test]
    async fn with_the_cookie_everything_goes_through() -> Result<(), axum::http::Error> {
        let cookie = format!("other=1; guitar-io-token-4242={SECRET}");
        let response = send(
            Request::get("/api/thing")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())?,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(text_of(response).await, "data");

        let response = send(
            Request::post("/api/change")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())?,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        Ok(())
    }

    #[tokio::test]
    async fn another_port_s_cookie_or_a_post_with_the_token_is_refused()
    -> Result<(), axum::http::Error> {
        let response = send(
            Request::get("/api/thing")
                .header(header::COOKIE, format!("guitar-io-token-3000={SECRET}"))
                .body(Body::empty())?,
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let response =
            send(Request::post(format!("/api/change?token={SECRET}")).body(Body::empty())?).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        Ok(())
    }

    #[test]
    fn random_tokens_differ_and_are_long() {
        let one = AccessToken::random(1);
        let other = AccessToken::random(1);
        assert_ne!(one.secret(), other.secret());
        assert_eq!(one.secret().len(), 64);
        assert!(
            one.secret()
                .chars()
                .all(|letter| letter.is_ascii_hexdigit())
        );
    }

    #[test]
    fn comparing_secrets() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
    }
}
