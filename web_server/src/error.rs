use std::path::PathBuf;

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

use crate::library::IndexError;
use crate::userdata::UserDataError;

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

impl From<ServiceError> for ApiError {
    fn from(err: ServiceError) -> Self {
        // The error titles are the ones the frontend has always shown.
        match err {
            ServiceError::InvalidPath(_) => Self::bad_request("Invalid path", err.to_string()),
            ServiceError::OutsideRoot => {
                Self::forbidden("Path is outside the allowed root directory")
            }
            ServiceError::NotADirectory => Self::bad_request("Not a directory", err.to_string()),
            ServiceError::NotAScore(_) => Self::bad_request("Not a score", err.to_string()),
            ServiceError::UnsupportedFormat(_) => {
                Self::bad_request("Unsupported format", err.to_string())
            }
            ServiceError::TooLarge { .. } => Self::bad_request("File too large", err.to_string()),
            // The client knows which path it sent: only the cause.
            ServiceError::Read { source, .. } => {
                Self::bad_request("Read error", source.to_string())
            }
            ServiceError::Parse(_) => Self::bad_request("Parse error", err.to_string()),
            ServiceError::ScoreTooLarge(_) => Self::bad_request("Score too large", err.to_string()),
            ServiceError::NotFound(detail) => Self::not_found(detail),
            ServiceError::Conflict(detail) => Self::conflict(detail),
            ServiceError::Unavailable(detail) => Self::unavailable(detail),
            ServiceError::Invalid { title, detail } => Self::bad_request(title, detail),
            ServiceError::Encode(_)
            | ServiceError::Index(_)
            | ServiceError::UserData(_)
            | ServiceError::Internal(_) => Self::internal(err.to_string()),
        }
    }
}

impl From<IndexError> for ApiError {
    fn from(err: IndexError) -> Self {
        ServiceError::from(err).into()
    }
}

impl From<UserDataError> for ApiError {
    fn from(err: UserDataError) -> Self {
        ServiceError::from(err).into()
    }
}

#[derive(Serialize, Debug)]
struct ErrorBody {
    error: String,
    detail: String,
}

#[derive(Debug)]
pub struct ApiError(StatusCode, ErrorBody);

impl ApiError {
    pub fn bad_request(error: impl Into<String>, detail: impl Into<String>) -> Self {
        Self(
            StatusCode::BAD_REQUEST,
            ErrorBody {
                error: error.into(),
                detail: detail.into(),
            },
        )
    }

    pub fn not_found(detail: impl Into<String>) -> Self {
        Self(
            StatusCode::NOT_FOUND,
            ErrorBody {
                error: "Not found".into(),
                detail: detail.into(),
            },
        )
    }

    pub fn forbidden(detail: impl Into<String>) -> Self {
        Self(
            StatusCode::FORBIDDEN,
            ErrorBody {
                error: "Forbidden".into(),
                detail: detail.into(),
            },
        )
    }

    pub fn internal(detail: impl Into<String>) -> Self {
        Self(
            StatusCode::INTERNAL_SERVER_ERROR,
            ErrorBody {
                error: "Internal error".into(),
                detail: detail.into(),
            },
        )
    }

    /// The request clashes with work in progress (e.g. a second index run).
    pub fn conflict(detail: impl Into<String>) -> Self {
        Self(
            StatusCode::CONFLICT,
            ErrorBody {
                error: "Conflict".into(),
                detail: detail.into(),
            },
        )
    }

    /// A feature turned off on this server (e.g. `--no-index`).
    pub fn unavailable(detail: impl Into<String>) -> Self {
        Self(
            StatusCode::SERVICE_UNAVAILABLE,
            ErrorBody {
                error: "Unavailable".into(),
                detail: detail.into(),
            },
        )
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(self.1)).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use axum::response::IntoResponse;

    /// The frontend's toast layer parses `{ error, detail }` — freeze the
    /// contract so a rename here can't silently break every error toast.
    async fn body_json(err: ApiError) -> (StatusCode, serde_json::Value) {
        let resp = err.into_response();
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), 4096).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        (status, json)
    }

    #[tokio::test]
    async fn bad_request_body_has_error_and_detail() {
        let (status, json) = body_json(ApiError::bad_request("Parse error", "bad header")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["error"], "Parse error");
        assert_eq!(json["detail"], "bad header");
    }

    #[tokio::test]
    async fn not_found_body_uses_fixed_error_label() {
        let (status, json) = body_json(ApiError::not_found("Score session not found")).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(json["error"], "Not found");
        assert_eq!(json["detail"], "Score session not found");
    }

    #[tokio::test]
    async fn forbidden_and_internal_carry_the_right_status() {
        let (status, json) = body_json(ApiError::forbidden("outside root")).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(json["error"], "Forbidden");
        assert_eq!(json["detail"], "outside root");

        let (status, json) = body_json(ApiError::internal("kaboom")).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(json["error"], "Internal error");
        assert_eq!(json["detail"], "kaboom");
    }

    #[tokio::test]
    async fn conflict_and_unavailable_carry_the_right_status() {
        let (status, json) = body_json(ApiError::conflict("already running")).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(json["error"], "Conflict");
        assert_eq!(json["detail"], "already running");

        let (status, json) = body_json(ApiError::unavailable("index disabled")).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(json["error"], "Unavailable");
        assert_eq!(json["detail"], "index disabled");
    }

    /// One status and title per service error, in one place.
    #[tokio::test]
    async fn service_errors_map_to_their_status_and_title() {
        let io = || std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied");
        let cases: Vec<(ServiceError, StatusCode, &str)> = vec![
            (
                ServiceError::InvalidPath("/x".into()),
                StatusCode::BAD_REQUEST,
                "Invalid path",
            ),
            (
                ServiceError::OutsideRoot,
                StatusCode::FORBIDDEN,
                "Forbidden",
            ),
            (
                ServiceError::NotADirectory,
                StatusCode::BAD_REQUEST,
                "Not a directory",
            ),
            (
                ServiceError::NotAScore("a.txt".into()),
                StatusCode::BAD_REQUEST,
                "Not a score",
            ),
            (
                ServiceError::UnsupportedFormat("txt".into()),
                StatusCode::BAD_REQUEST,
                "Unsupported format",
            ),
            (
                ServiceError::TooLarge {
                    ext: "gp5".into(),
                    size: 2,
                    max: 1,
                },
                StatusCode::BAD_REQUEST,
                "File too large",
            ),
            (
                ServiceError::Read {
                    path: "/secret/a.gp5".into(),
                    source: io(),
                },
                StatusCode::BAD_REQUEST,
                "Read error",
            ),
            (
                ServiceError::Parse("bad header".into()),
                StatusCode::BAD_REQUEST,
                "Parse error",
            ),
            (
                ServiceError::ScoreTooLarge("256 tracks".into()),
                StatusCode::BAD_REQUEST,
                "Score too large",
            ),
            (
                ServiceError::Encode("boom".into()),
                StatusCode::INTERNAL_SERVER_ERROR,
                "Internal error",
            ),
            (
                ServiceError::Index(IndexError::Io(io())),
                StatusCode::INTERNAL_SERVER_ERROR,
                "Internal error",
            ),
            (
                ServiceError::UserData(UserDataError::TooNew { found: 9, known: 1 }),
                StatusCode::INTERNAL_SERVER_ERROR,
                "Internal error",
            ),
        ];
        for (err, expected_status, expected_title) in cases {
            let message = err.to_string();
            let (status, json) = body_json(err.into()).await;
            assert_eq!(status, expected_status, "{message}");
            assert_eq!(json["error"], expected_title, "{message}");
        }
    }

    #[tokio::test]
    async fn a_read_error_tells_the_cause_not_the_path() {
        let err = ServiceError::Read {
            path: "/secret/a.gp5".into(),
            source: std::io::Error::new(std::io::ErrorKind::NotFound, "no such file"),
        };
        assert!(
            err.to_string().contains("/secret/a.gp5"),
            "logs keep the path"
        );
        let (_, json) = body_json(err.into()).await;
        assert_eq!(json["detail"], "no such file");
    }

    #[tokio::test]
    async fn index_and_userdata_errors_convert_directly() {
        let io = std::io::Error::other("disk");
        let (status, _) = body_json(IndexError::Io(io).into()).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        let (status, _) = body_json(UserDataError::TooNew { found: 2, known: 1 }.into()).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    }
}
