//! Library-facing entry points for `web_server`, used by `score_server`, by
//! the desktop app (`desktop/`), and by the integration tests under
//! `tests/` to spin up the API router directly.
//!
//! Layers, each only calling the next: `http` (routes, extraction, response
//! shapes) → `service` (what the server does, off the async workers, typed
//! errors) → `store` (SQL functions on a `&Connection`, and the data they
//! keep). `launch` (startup) and `frontend` (the full router) sit on top;
//! `running` finds a guitar-io server already on the port.

pub mod app_dirs;
pub mod config;
pub mod frontend;
pub mod http;
pub mod launch;
pub mod running;
pub mod service;
pub mod state;
pub mod store;
