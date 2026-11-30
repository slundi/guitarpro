//! Library-facing entry points for `web_server`, exposed so integration
//! tests under `tests/` can spin up the API router directly.

pub mod api;
pub mod app_dirs;
pub mod config;
pub mod duplicates;
pub mod error;
pub mod fingerprint;
pub mod library;
pub mod paths;
pub mod scores;
pub mod soundfont;
pub mod state;
pub mod track_info;
pub mod userdata;
