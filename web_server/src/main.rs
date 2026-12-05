use anyhow::{Context, Result};
use argh::FromArgs;
use axum::Router;
use std::net::{IpAddr, SocketAddr};
use tokio::net::TcpListener;
use tower_http::compression::CompressionLayer;
use tower_http::cors::CorsLayer;

use web_server::config::ServerConfig;
use web_server::http;
use web_server::service::musicbrainz::covers::{CoverConfig, DEFAULT_CAP_MB};
use web_server::service::soundfont;
use web_server::state::AppState;
use web_server::store::index::{LibraryIndex, default_db_path};
use web_server::store::musicbrainz::{self, MusicBrainzDb};
use web_server::store::userdata::{self, UserLibrary};
use web_server::store::{DbLocation, choose_location};

const DEFAULT_PORT: u16 = 3000;
const DEFAULT_HOST: &str = "127.0.0.1";

#[derive(FromArgs)]
/// Guitar score web viewer and analysis tool
struct Args {
    /// port to listen on (default: 3000, overrides score_server.toml)
    #[argh(option, short = 'p')]
    port: Option<u16>,

    /// address to bind to (default: 127.0.0.1; use 0.0.0.0 to expose to the network / Docker)
    #[argh(option)]
    host: Option<String>,

    /// suppress auto-opening the browser after binding
    #[argh(switch)]
    no_open: bool,

    /// root directory allowed for /api/score/open (default: $HOME)
    #[argh(option)]
    root: Option<std::path::PathBuf>,

    /// path to the playback SoundFont, .sf2/.sf3 (default: first one in
    /// guitar-io/soundfonts/ in the user data folder, e.g.
    /// ~/.local/share or %APPDATA%; else alphaTab's bundled font)
    #[argh(option)]
    soundfont: Option<std::path::PathBuf>,

    /// path to a score_server.toml config file (default: the current folder,
    /// then guitar-io/ in the user config folder, e.g. ~/.config or %APPDATA%)
    #[argh(option, short = 'c')]
    config: Option<std::path::PathBuf>,

    /// library index database (default: guitar-io/index.db in the user cache
    /// folder, e.g. ~/.cache or %LOCALAPPDATA%)
    #[argh(option)]
    index: Option<std::path::PathBuf>,

    /// disable the library index (search, and the duplicate scan's cache)
    #[argh(switch)]
    no_index: bool,

    /// favorites / recent files database (default: guitar-io/library.db in
    /// the user data folder, e.g. ~/.local/share or %APPDATA%)
    #[argh(option)]
    favorites: Option<std::path::PathBuf>,

    /// metadata database for MusicBrainz (default: guitar-io/musicbrainz.db in
    /// the user data folder, e.g. ~/.local/share or %APPDATA%)
    #[argh(option)]
    musicbrainz: Option<std::path::PathBuf>,

    /// disable MusicBrainz metadata (covers, artist and song details)
    #[argh(switch)]
    no_musicbrainz: bool,

    /// optional GP file to load and display on launch
    #[argh(positional)]
    file: Option<std::path::PathBuf>,
}

/// What to log without `RUST_LOG`: this server's own info lines (where it
/// listens, the root, the SoundFont, a browser that failed to open), only
/// warnings from the libraries.
const DEFAULT_LOG: &str = "warn,score_server=info,web_server=info";

/// `RUST_LOG` when set and not blank, else [`DEFAULT_LOG`]. Without it the
/// filter would show errors only, and a server started from a terminal
/// where no browser opens would say nothing at all.
fn log_directives(rust_log: Option<String>) -> String {
    rust_log
        .filter(|directives| !directives.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_LOG.to_owned())
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new(log_directives(
            std::env::var("RUST_LOG").ok(),
        )))
        .init();

    let args: Args = argh::from_env();

    let file_config = match args.config.as_deref() {
        Some(path) => ServerConfig::load_from(path)
            .with_context(|| format!("Failed to load config from '{}'", path.display()))?,
        None => ServerConfig::load_default().context("Failed to load default config file")?,
    };

    // CLI flag > config file > built-in default.
    let port = args.port.or(file_config.port).unwrap_or(DEFAULT_PORT);
    let host_str = args
        .host
        .or(file_config.host)
        .unwrap_or_else(|| DEFAULT_HOST.to_string());
    let host: IpAddr = host_str
        .parse()
        .with_context(|| format!("Invalid --host value '{host_str}' (expected an IP address)"))?;
    let auto_open = if args.no_open {
        false
    } else {
        file_config.open.unwrap_or(true)
    };
    let root_input = args.root.or(file_config.root).unwrap_or_else(default_root);

    let addr = SocketAddr::from((host, port));

    let root = root_input.canonicalize().with_context(|| {
        format!(
            "Root directory '{}' does not exist or is not accessible",
            root_input.display()
        )
    })?;
    tracing::info!(root = %root.display(), "file open root");

    let soundfont_input = args.soundfont.or(file_config.soundfont);
    let soundfont = soundfont::resolve(
        soundfont_input.as_deref(),
        &soundfont::default_soundfont_dirs(),
    )
    .context("Invalid --soundfont / `soundfont` config value")?;
    match &soundfont {
        Some(font) => tracing::info!(path = %font.path.display(), "serving SoundFont"),
        None => tracing::info!(
            "no SoundFont configured — playback uses alphaTab's bundled font (run `just soundfont` for a better one)"
        ),
    }

    let index_location = choose_location(args.no_index, args.index, file_config.index);
    let index = open_index(index_location)?;

    let userdata = open_userdata(args.favorites.or(file_config.favorites))?;

    let musicbrainz_location = choose_location(
        args.no_musicbrainz,
        args.musicbrainz,
        file_config.musicbrainz,
    );
    let musicbrainz = open_musicbrainz(musicbrainz_location)?;

    let state = AppState::new(root)
        .with_soundfont(soundfont)
        .with_index(index)
        .with_userdata(userdata)
        .with_musicbrainz(musicbrainz)
        .with_covers(CoverConfig {
            cap_bytes: file_config
                .cover_cache_mb
                .unwrap_or(DEFAULT_CAP_MB)
                .saturating_mul(1024 * 1024),
            ..CoverConfig::default()
        });
    state.spawn_sweep();

    let preloaded_id = match args.file.as_deref() {
        Some(path) => Some(preload_file(&state, path).await?),
        None => None,
    };

    let router = build_router(state, port);
    let listener = TcpListener::bind(addr).await?;
    tracing::info!("Listening on http://{}", addr);

    if auto_open {
        let url = match preloaded_id {
            Some(id) => format!("http://localhost:{port}/?id={id}"),
            None => format!("http://localhost:{port}"),
        };
        // Detached: `open::that` waits for the opener (xdg-open, a fresh
        // browser) to exit, and nothing is served until it does.
        if let Err(e) = open::that_detached(&url) {
            tracing::warn!("Failed to open browser: {e}");
        }
    }

    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

/// Open a score passed on the CLI as a session so the frontend can pick it
/// up via `?id=<uuid>`. A bad path or an unparsable file is a hard error at
/// launch.
async fn preload_file(state: &AppState, path: &std::path::Path) -> Result<uuid::Uuid> {
    let summary = state
        .scores
        .preload(path)
        .await
        .with_context(|| format!("Failed to preload '{}'", path.display()))?;
    tracing::info!(id = ?summary.id, path = %path.display(), "preloaded score");
    Ok(summary.id)
}

/// Open the library index. One asked for by path must open (a typo is a
/// startup error); the default one only warns and stays off. It's never
/// filled automatically: "Re-index" (`POST /api/index/rebuild`) does.
fn open_index(location: DbLocation) -> Result<Option<LibraryIndex>> {
    let (path, explicit) = match location {
        DbLocation::Disabled => {
            tracing::info!("library index disabled");
            return Ok(None);
        }
        DbLocation::Explicit(path) => (path, true),
        DbLocation::Default => match default_db_path() {
            Some(path) => (path, false),
            None => {
                tracing::warn!("no cache directory for the library index — search is off");
                return Ok(None);
            }
        },
    };
    match LibraryIndex::open(&path) {
        Ok(index) => {
            tracing::info!(path = %path.display(), "library index");
            Ok(Some(index))
        }
        Err(err) if explicit => Err(anyhow::Error::new(err))
            .with_context(|| format!("Cannot open the library index '{}'", path.display())),
        Err(err) => {
            tracing::warn!(path = %path.display(), "library index unavailable, search is off: {err}");
            Ok(None)
        }
    }
}

/// Open the favorites / recents database. One asked for by path must open;
/// the default one only warns (favorites and recents are then off).
fn open_userdata(explicit: Option<std::path::PathBuf>) -> Result<Option<UserLibrary>> {
    let is_explicit = explicit.is_some();
    let Some(path) = explicit.or_else(userdata::default_db_path) else {
        tracing::warn!("no data directory for favorites — favorites and recent files are off");
        return Ok(None);
    };
    match UserLibrary::open(&path) {
        Ok(library) => {
            tracing::info!(path = %path.display(), "favorites and recent files");
            Ok(Some(library))
        }
        Err(err) if is_explicit => Err(anyhow::Error::new(err))
            .with_context(|| format!("Cannot open the favorites database '{}'", path.display())),
        Err(err) => {
            tracing::warn!(path = %path.display(), "favorites and recent files are off: {err}");
            Ok(None)
        }
    }
}

/// Open the MusicBrainz database. One asked for by path must open; the
/// default one only warns (MusicBrainz metadata is then off).
fn open_musicbrainz(location: DbLocation) -> Result<Option<MusicBrainzDb>> {
    let (path, explicit) = match location {
        DbLocation::Disabled => {
            tracing::info!("MusicBrainz metadata disabled");
            return Ok(None);
        }
        DbLocation::Explicit(path) => (path, true),
        DbLocation::Default => match musicbrainz::default_db_path() {
            Some(path) => (path, false),
            None => {
                tracing::warn!("no data directory for MusicBrainz metadata — it's off");
                return Ok(None);
            }
        },
    };
    match MusicBrainzDb::open(&path) {
        Ok(db) => {
            tracing::info!(path = %path.display(), "MusicBrainz metadata");
            Ok(Some(db))
        }
        Err(err) if explicit => Err(anyhow::Error::new(err))
            .with_context(|| format!("Cannot open the MusicBrainz database '{}'", path.display())),
        Err(err) => {
            tracing::warn!(path = %path.display(), "MusicBrainz metadata is off: {err}");
            Ok(None)
        }
    }
}

fn default_root() -> std::path::PathBuf {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from("/"))
}

async fn shutdown_signal() {
    if let Err(e) = tokio::signal::ctrl_c().await {
        tracing::error!("failed to install Ctrl+C handler: {e}");
        return;
    }
    tracing::info!("Shutting down");
}

// ── Dev mode: serve files from frontend/dist/ on disk ────────────────────────

#[cfg(not(feature = "embed"))]
fn build_router(state: AppState, _port: u16) -> Router {
    use tower_http::services::{ServeDir, ServeFile};

    let dist = concat!(env!("CARGO_MANIFEST_DIR"), "/frontend/dist");
    let index = concat!(env!("CARGO_MANIFEST_DIR"), "/frontend/dist/index.html");

    if !std::path::Path::new(dist).exists() {
        tracing::warn!(
            path = dist,
            "frontend/dist not found — run `pnpm build` in web_server/frontend/ first"
        );
    }

    http::api_routes()
        .fallback_service(ServeDir::new(dist).fallback(ServeFile::new(index)))
        .with_state(state)
        .layer(CorsLayer::permissive())
        .layer(CompressionLayer::new())
}

// ── Embed mode: assets bundled into the binary at compile time ────────────────
// Build the frontend first: `pnpm --dir web_server/frontend build`
// Then: `cargo build -p web_server --features embed`

#[cfg(feature = "embed")]
mod embedded {
    use rust_embed::RustEmbed;

    #[derive(RustEmbed)]
    #[folder = "frontend/dist/"]
    pub struct Assets;
}

/// `Cache-Control` for a frontend file. Vite names its bundles
/// `assets/<name>-<hash>.<ext>`: a new build gets new names, so those can be
/// cached for good. Everything else (index.html, the fonts and SoundFont
/// under `assets/font/`, `assets/soundfont/`) keeps its name across builds
/// and is revalidated, so a server upgrade is picked up.
#[cfg(any(feature = "embed", test))]
fn cache_control(path: &str) -> &'static str {
    let hashed = path
        .strip_prefix("assets/")
        .filter(|name| !name.contains('/'))
        .and_then(|name| name.rsplit_once('.'))
        .and_then(|(stem, _)| stem.rsplit_once('-'))
        .is_some_and(|(_, hash)| {
            hash.len() >= 8
                && hash
                    .chars()
                    .all(|letter| letter.is_ascii_alphanumeric() || letter == '_' || letter == '-')
        });
    if hashed {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    }
}

#[cfg(feature = "embed")]
fn build_router(state: AppState, port: u16) -> Router {
    use axum::{
        body::Body,
        http::{HeaderValue, Method, StatusCode, Uri, header},
        response::{IntoResponse, Response},
        routing::get,
    };
    use embedded::Assets;

    // The embedded data is borrowed from the binary (`Cow::Borrowed`):
    // `Body::from` serves it without a copy.
    fn serve_asset(path: &str) -> Response {
        match Assets::get(path) {
            Some(content) => {
                let mime = mime_guess::from_path(path).first_or_octet_stream();
                (
                    [
                        (header::CONTENT_TYPE, mime.as_ref().to_string()),
                        (header::CACHE_CONTROL, cache_control(path).to_string()),
                    ],
                    Body::from(content.data),
                )
                    .into_response()
            }
            None => match Assets::get("index.html") {
                Some(index) => (
                    [
                        (header::CONTENT_TYPE, "text/html; charset=utf-8".to_string()),
                        (header::CACHE_CONTROL, "no-cache".to_string()),
                    ],
                    Body::from(index.data),
                )
                    .into_response(),
                None => (StatusCode::NOT_FOUND, "index.html not embedded").into_response(),
            },
        }
    }

    async fn static_handler(uri: Uri) -> impl IntoResponse {
        let path = uri.path().trim_start_matches('/');
        let path = if path.is_empty() { "index.html" } else { path };
        serve_asset(path)
    }

    let origins: Vec<HeaderValue> = [
        format!("http://localhost:{port}"),
        format!("http://127.0.0.1:{port}"),
    ]
    .into_iter()
    .filter_map(|s| s.parse().ok())
    .collect();

    let cors = CorsLayer::new()
        .allow_origin(origins)
        .allow_methods([Method::GET, Method::POST])
        .allow_headers([header::CONTENT_TYPE]);

    http::api_routes()
        .fallback(get(static_handler))
        .with_state(state)
        .layer(cors)
        .layer(CompressionLayer::new())
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_LOG, cache_control, log_directives};

    const FOREVER: &str = "public, max-age=31536000, immutable";

    #[test]
    fn without_rust_log_the_server_says_where_it_listens() {
        assert_eq!(log_directives(None), DEFAULT_LOG);
        assert_eq!(log_directives(Some("  ".to_owned())), DEFAULT_LOG);
        assert!(DEFAULT_LOG.contains("score_server=info"));
        // The filter accepts it.
        assert!(tracing_subscriber::EnvFilter::try_new(DEFAULT_LOG).is_ok());
    }

    #[test]
    fn rust_log_wins_when_set() {
        assert_eq!(log_directives(Some("debug".to_owned())), "debug");
    }

    #[test]
    fn vite_bundles_are_cached_for_good() {
        assert_eq!(cache_control("assets/index-fzztazLi.js"), FOREVER);
        assert_eq!(cache_control("assets/alphaTab.worker-BQCj0a_w.js"), FOREVER);
        assert_eq!(cache_control("assets/style-0123abcd.css"), FOREVER);
    }

    #[test]
    fn files_that_keep_their_name_are_revalidated() {
        for path in [
            "index.html",
            "assets/soundfont/sonivox.sf3",
            "assets/font/Bravura.woff2",
            // No hash, or one too short to be Vite's.
            "assets/logo.svg",
            "assets/my-icon.png",
            "favicon-12345678.ico",
        ] {
            assert_eq!(cache_control(path), "no-cache", "{path}");
        }
    }
}
