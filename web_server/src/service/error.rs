//! What the services fail with, independent of HTTP (the HTTP layer maps
//! it to a status once, in `http::error`).

use std::path::PathBuf;

use crate::store::index::IndexError;
use crate::store::musicbrainz::MusicBrainzError;
use crate::store::userdata::UserDataError;

/// What the domain code (score loading and export, client paths, scans)
/// fails with. Converted to an HTTP error in one place
/// (`From<ServiceError> for ApiError`), which owns the status codes.
#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    /// A client path that doesn't resolve.
    #[error("path not found or not accessible: {0}")]
    InvalidPath(String),
    #[error("path is outside the allowed root directory")]
    OutsideRoot,
    #[error("path is not a directory")]
    NotADirectory,
    /// A path that isn't a score file (wrong extension, or not a file).
    #[error("'{0}' isn't a score file")]
    NotAScore(String),
    #[error("'.{0}' is not supported; use gp3, gp4, gp5, gp, gpx, or mscz")]
    UnsupportedFormat(String),
    #[error("{size} bytes exceeds the {max}-byte limit for .{ext}")]
    TooLarge {
        ext: String,
        size: usize,
        max: usize,
    },
    #[error("failed to read '{}': {source}", path.display())]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    /// The parser rejected the file (or panicked on it).
    #[error("{0}")]
    Parse(String),
    /// More tracks or measures than a session can describe.
    #[error("score too large: {0}")]
    ScoreTooLarge(String),
    /// A parsed song couldn't be written back out: the server's fault.
    #[error("encode failed: {0}")]
    Encode(String),
    #[error(transparent)]
    Index(#[from] IndexError),
    #[error(transparent)]
    UserData(#[from] UserDataError),
    #[error(transparent)]
    MusicBrainz(#[from] MusicBrainzError),
    /// What was asked for doesn't exist (a session, a favorite, a thumbnail).
    #[error("{0}")]
    NotFound(String),
    /// Work of this kind is already going (an index run, a duplicate scan).
    #[error("{0}")]
    Conflict(String),
    /// A feature turned off on this server (`--no-index`, no favorites
    /// database).
    #[error("{0}")]
    Unavailable(String),
    /// Something this server doesn't allow (editing files without
    /// `--allow-edit`).
    #[error("{0}")]
    Forbidden(String),
    /// A request the service can't do as asked, with the title the client
    /// shows (e.g. "No tracks selected").
    #[error("{detail}")]
    Invalid { title: String, detail: String },
    /// The server's own fault (a blocking task that died, a write that
    /// didn't stick).
    #[error("{0}")]
    Internal(String),
}

impl ServiceError {
    pub fn invalid(title: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::Invalid {
            title: title.into(),
            detail: detail.into(),
        }
    }
}
