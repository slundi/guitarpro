//! Library-facing entry points for `web_server`, exposed so integration
//! tests under `tests/` can spin up the API router directly.
//!
//! Layers, each only calling the next: `http` (routes, extraction, response
//! shapes) → `service` (what the server does, off the async workers, typed
//! errors) → `store` (SQL functions on a `&Connection`, and the data they
//! keep).

pub mod app_dirs;
pub mod config;
pub mod http;
pub mod service;
pub mod state;
pub mod store;
