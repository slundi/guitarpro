//! guitar-io desktop app: the web viewer of `web_server` in a native window.
//!
//! The server runs inside the app on `127.0.0.1` (a port the OS picks) and
//! the window loads it like a browser would, so the frontend is the same
//! one `score_server` serves. Config, databases and SoundFonts are shared
//! with `score_server` (same `score_server.toml`, same default folders).

// No console window behind the app in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod server;

use anyhow::{Context, Result};
use argh::FromArgs;
use tauri::webview::{DownloadEvent, WebviewWindowBuilder};
use tauri::{Url, WebviewUrl};
use web_server::config::ServerConfig;
use web_server::launch::{self, Overrides};

#[derive(FromArgs)]
/// guitar-io: view, play and search guitar scores
struct Args {
    /// score file to open on launch (.gp, .gp3/4/5, .gpx, .mscz, .musicxml…)
    #[argh(positional)]
    file: Option<std::path::PathBuf>,
}

/// What to log without `RUST_LOG`: the app's and the server's own info
/// lines, only warnings from the libraries.
const DEFAULT_LOG: &str = "warn,guitar_io=info,web_server=info";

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
    // Tauri's own Tokio runtime: the server keeps running on it once this
    // returns, for as long as the app lives.
    let server = tauri::async_runtime::block_on(async {
        let config = launch::load_config(None)?;
        server::start(overrides_for(&config), &config, args.file.as_deref()).await
    })?;
    let start_url: Url = server
        .start_url
        .parse()
        .context("Invalid start URL for the window")?;

    tauri::Builder::default()
        .setup(move |app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::External(start_url.clone()))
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

/// Downloads (exports, "Save as GP5/GPX") go where the webview proposes:
/// the OS Downloads folder, under the suggested name, ` (1)` added when
/// the file exists — as a browser does.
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
