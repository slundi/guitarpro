use anyhow::{Context, Result};
use argh::FromArgs;
use std::io::ErrorKind;
use std::net::{IpAddr, SocketAddr};
use tokio::net::TcpListener;

use web_server::launch::{self, Overrides};
use web_server::{frontend, running};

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

    /// folder of audio files to play along the scores (repeatable,
    /// overrides `audio_roots` of the config)
    #[argh(option)]
    audio_root: Vec<std::path::PathBuf>,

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

    /// let clients edit score files: metadata (title, artist…), moves and
    /// merged tracks; the first version of an edited file is kept as
    /// <name>.bak
    #[argh(switch)]
    allow_edit: bool,

    /// index the changes under the root as they happen, after catching up
    /// at startup (`watch = true` in the config does too)
    #[argh(switch)]
    watch: bool,

    /// do not watch the library, whatever the config says
    #[argh(switch)]
    no_watch: bool,

    /// optional GP file to load and display on launch
    #[argh(positional)]
    file: Option<std::path::PathBuf>,
}

/// `--watch` / `--no-watch`, or neither (the config decides); `--no-watch`
/// wins.
fn watch_flag(watch: bool, no_watch: bool) -> Option<bool> {
    match (watch, no_watch) {
        (_, true) => Some(false),
        (true, false) => Some(true),
        (false, false) => None,
    }
}

/// What to log without `RUST_LOG`: this server's own info lines (where it
/// listens, the root, the SoundFont, a browser that failed to open), only
/// warnings from the libraries.
const DEFAULT_LOG: &str = "warn,lofty=error,score_server=info,web_server=info";

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new(launch::log_directives(
            std::env::var("RUST_LOG").ok(),
            DEFAULT_LOG,
        )))
        .init();

    let args: Args = argh::from_env();
    let file_config = launch::load_config(args.config.as_deref())?;

    // CLI flag > config file > built-in default.
    let port = args.port.or(file_config.port).unwrap_or(DEFAULT_PORT);
    let host_str = args
        .host
        .or_else(|| file_config.host.clone())
        .unwrap_or_else(|| DEFAULT_HOST.to_string());
    let host: IpAddr = host_str
        .parse()
        .with_context(|| format!("Invalid --host value '{host_str}' (expected an IP address)"))?;
    let auto_open = if args.no_open {
        false
    } else {
        file_config.open.unwrap_or(true)
    };
    let addr = SocketAddr::from((host, port));

    // Bound before the databases open: a second server started to show a
    // page (the desktop launcher) uses the one already there.
    let listener = match TcpListener::bind(addr).await {
        Ok(listener) => listener,
        Err(err) if err.kind() == ErrorKind::AddrInUse && auto_open => {
            let Some(url) = running::page_on_running(addr, args.file.as_deref()).await else {
                return Err(err).with_context(|| format!("Cannot listen on {addr}"));
            };
            tracing::info!("a guitar-io server already listens on {addr}: opening {url}");
            open_browser(&url);
            return Ok(());
        }
        Err(err) => return Err(err).with_context(|| format!("Cannot listen on {addr}")),
    };

    let overrides = Overrides {
        root: args.root,
        audio_roots: args.audio_root,
        soundfont: args.soundfont,
        index: args.index,
        no_index: args.no_index,
        favorites: args.favorites,
        musicbrainz: args.musicbrainz,
        no_musicbrainz: args.no_musicbrainz,
        allow_edit: args.allow_edit,
        watch: watch_flag(args.watch, args.no_watch),
    };
    let state = launch::build_state(overrides, &file_config)?;
    state.spawn_sweep();

    let preloaded_id = match args.file.as_deref() {
        Some(path) => Some(launch::preload_file(&state, path).await?),
        None => None,
    };

    let library = std::sync::Arc::clone(&state.library);
    let router = frontend::router(state, port);
    tracing::info!("Listening on http://{}", addr);

    if auto_open {
        open_browser(&running::page_url(port, preloaded_id));
    }

    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown_signal(library))
        .await?;

    Ok(())
}

/// Detached: `open::that` waits for the opener (xdg-open, a fresh browser)
/// to exit, and nothing is served until it does.
fn open_browser(url: &str) {
    if let Err(e) = open::that_detached(url) {
        tracing::warn!("Failed to open browser: {e}");
    }
}

/// Ctrl+C: the open pages' library event streams end, so the server
/// doesn't wait for them.
async fn shutdown_signal(library: std::sync::Arc<web_server::service::LibraryService>) {
    if let Err(e) = tokio::signal::ctrl_c().await {
        tracing::error!("failed to install Ctrl+C handler: {e}");
        return;
    }
    tracing::info!("Shutting down");
    library.close_events();
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_LOG, watch_flag};

    #[test]
    fn no_watch_wins_and_neither_leaves_it_to_the_config() {
        assert_eq!(watch_flag(false, false), None);
        assert_eq!(watch_flag(true, false), Some(true));
        assert_eq!(watch_flag(false, true), Some(false));
        assert_eq!(watch_flag(true, true), Some(false));
    }

    #[test]
    fn without_rust_log_the_server_says_where_it_listens() {
        assert!(DEFAULT_LOG.contains("score_server=info"));
        // The filter accepts it.
        assert!(tracing_subscriber::EnvFilter::try_new(DEFAULT_LOG).is_ok());
    }
}
