//! A second `score_server` on a taken port (`web_server::running`): it
//! opens the browser on the guitar-io server already there, with the score
//! asked for, and leaves anything else alone.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use axum::Router;
use axum::routing::get;
use tokio::net::TcpListener;

use web_server::http::api_routes;
use web_server::running::{SERVER_NAME, ServerInfo, page_on_running};
use web_server::state::AppState;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn sample_score() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/001_Funky_Guy.gp5")
}

/// Serve `router` on a free loopback port.
async fn serve(router: Router) -> std::io::Result<SocketAddr> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    Ok(addr)
}

/// A guitar-io API whose root is `root`.
async fn serve_guitar_io(root: &Path) -> std::io::Result<SocketAddr> {
    serve(api_routes().with_state(AppState::new(root.canonicalize()?))).await
}

#[tokio::test]
async fn the_server_says_what_it_is() -> TestResult {
    let root = tempfile::tempdir()?;
    let addr = serve_guitar_io(root.path()).await?;
    // reqwest is built without a TLS provider and won't build a client
    // until one is installed.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let body = reqwest::get(format!("http://{addr}/api/server")).await?;
    let info: ServerInfo = serde_json::from_slice(&body.bytes().await?)?;
    assert_eq!(info, ServerInfo::current());
    assert_eq!(info.name, SERVER_NAME);
    Ok(())
}

#[tokio::test]
async fn a_running_guitar_io_server_is_reused() -> TestResult {
    let root = tempfile::tempdir()?;
    let addr = serve_guitar_io(root.path()).await?;
    let url = page_on_running(addr, None).await;
    assert_eq!(url, Some(format!("http://localhost:{}", addr.port())));
    Ok(())
}

#[tokio::test]
async fn the_score_asked_for_opens_on_the_running_server() -> TestResult {
    let root = tempfile::tempdir()?;
    let file = root.path().join("song.gp5");
    std::fs::copy(sample_score(), &file)?;
    let addr = serve_guitar_io(root.path()).await?;

    let url = page_on_running(addr, Some(&file)).await.unwrap_or_default();
    let prefix = format!("http://localhost:{}/?id=", addr.port());
    let id = url.strip_prefix(&prefix).unwrap_or_default();
    assert!(uuid::Uuid::parse_str(id).is_ok(), "{url}");
    Ok(())
}

#[tokio::test]
async fn a_score_the_running_server_refuses_still_opens_its_page() -> TestResult {
    let root = tempfile::tempdir()?;
    let addr = serve_guitar_io(root.path()).await?;
    // Outside that server's root.
    let url = page_on_running(addr, Some(&sample_score())).await;
    assert_eq!(url, Some(format!("http://localhost:{}", addr.port())));
    // Missing.
    let url = page_on_running(addr, Some(&root.path().join("missing.gp5"))).await;
    assert_eq!(url, Some(format!("http://localhost:{}", addr.port())));
    Ok(())
}

#[tokio::test]
async fn another_program_on_the_port_is_left_alone() -> TestResult {
    let other = Router::new().route(
        "/api/server",
        get(|| async { r#"{"name":"other","version":"1"}"# }),
    );
    let addr = serve(other).await?;
    assert_eq!(page_on_running(addr, None).await, None);

    let not_found = serve(Router::new()).await?;
    assert_eq!(page_on_running(not_found, None).await, None);
    Ok(())
}

#[tokio::test]
async fn nothing_listening_is_not_a_server() -> TestResult {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    drop(listener);
    assert_eq!(page_on_running(addr, None).await, None);
    Ok(())
}
