//! guitar-io desktop app: the web viewer of `web_server` in a native window.
//!
//! The window loads the app from a custom scheme (`gio://localhost/`) whose
//! requests the server's router answers inside the app, so the frontend is
//! the same one `score_server` serves and no TCP port is opened. Config,
//! databases and SoundFonts are shared with `score_server` (same
//! `score_server.toml`, same default folders).

// No console window behind the app in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod download;
mod protocol;
mod stream;

use anyhow::{Context, Result};
use argh::FromArgs;
use tauri::webview::{DownloadEvent, WebviewWindowBuilder};
use tauri::{Url, WebviewUrl};
use web_server::config::ServerConfig;
use web_server::launch::{self, Overrides};

#[derive(FromArgs)]
/// guitar-io: view, play and search guitar scores
struct Args {
    /// score file to open on launch (.gp, .gp3/4/5, .gpx, .mscz, .abc…)
    #[argh(positional)]
    file: Option<std::path::PathBuf>,
}

/// What to log without `RUST_LOG`: the app's and the server's own info
/// lines, only warnings from the libraries.
const DEFAULT_LOG: &str = "warn,lofty=error,guitar_io=info,web_server=info";

/// The app is the user's own: editing score files is on unless the config
/// says `allow_edit = false` (the server's default is off).
fn overrides_for(config: &ServerConfig) -> Overrides {
    Overrides {
        allow_edit: config.allow_edit.unwrap_or(true),
        ..Overrides::default()
    }
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new(launch::log_directives(
            std::env::var("RUST_LOG").ok(),
            DEFAULT_LOG,
        )))
        .init();

    let args: Args = argh::from_env();
    // Tauri's own Tokio runtime: the state's background tasks keep running
    // on it once this returns, for as long as the app lives.
    let app = tauri::async_runtime::block_on(async {
        let config = launch::load_config(None)?;
        protocol::prepare(overrides_for(&config), &config, args.file.as_deref()).await
    })?;
    let start_url: Url = app
        .start_url
        .parse()
        .context("Invalid start URL for the window")?;
    let router = app.router;
    let streams = stream::Streams::new(router.clone());

    tauri::Builder::default()
        .manage(streams)
        .invoke_handler(tauri::generate_handler![
            download::save_download,
            stream::stream_request,
            stream::cancel_stream
        ])
        .register_asynchronous_uri_scheme_protocol(
            protocol::SCHEME,
            move |_context, request, responder| {
                let router = router.clone();
                tauri::async_runtime::spawn(async move {
                    responder.respond(protocol::serve(router, request).await);
                });
            },
        )
        .setup(move |app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::CustomProtocol(start_url.clone()))
                .title("guitar-io")
                .inner_size(1280.0, 800.0)
                .min_inner_size(800.0, 500.0)
                // The page's own drop zone gets the files (HTML5 drag and
                // drop), not Tauri.
                .disable_drag_drop_handler()
                .on_download(on_download)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .context("Failed to run the guitar-io window")
}

/// The page saves its files (exports, "Save as GP5/GPX") through
/// [`download::save_download`]: WebKitGTK can't download what the custom
/// scheme serves. Anything the webview still downloads by itself goes where
/// it proposes: the OS Downloads folder, under the suggested name.
fn on_download(_webview: tauri::Webview, event: DownloadEvent<'_>) -> bool {
    match event {
        DownloadEvent::Requested { url, destination } => {
            tracing::info!(%url, path = %destination.display(), "download started");
        }
        DownloadEvent::Finished { url, path, success } => {
            let path = path
                .map(|path| path.display().to_string())
                .unwrap_or_default();
            if success {
                tracing::info!(%url, path, "download saved");
            } else {
                tracing::warn!(%url, path, "download failed");
            }
        }
        _ => {}
    }
    true
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_LOG, overrides_for};
    use web_server::config::ServerConfig;

    #[test]
    fn editing_is_on_unless_the_config_turns_it_off() {
        assert!(overrides_for(&ServerConfig::default()).allow_edit);
        let off = ServerConfig {
            allow_edit: Some(false),
            ..ServerConfig::default()
        };
        assert!(!overrides_for(&off).allow_edit);
    }

    #[test]
    fn the_default_log_filter_parses() {
        assert!(DEFAULT_LOG.contains("guitar_io=info"));
        assert!(tracing_subscriber::EnvFilter::try_new(DEFAULT_LOG).is_ok());
    }
}
