//! Library-facing entry points for `web_server`, exposed so integration
//! tests under `tests/` can spin up the API router directly.
//!
//! Layers: `api` (HTTP: extraction, response shapes) calls `service`
//! (business logic, off the async workers, typed errors), which calls the
//! SQL functions of `library` and `userdata`.

pub mod api;
pub mod app_dirs;
pub mod config;
pub mod error;
pub mod library;
pub mod service;
pub mod state;
pub mod userdata;
