//! Library-facing entry points for `web_server`, exposed so integration
//! tests under `tests/` can spin up the API router directly.

pub mod api;
pub mod app_dirs;
pub mod config;
pub mod error;
pub mod fingerprint;
pub mod library;
pub mod soundfont;
pub mod state;
pub mod userdata;
