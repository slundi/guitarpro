//! Library index endpoints (Roadmap-web 10.3): index runs, their status,
//! search and facets.

use axum::Json;
use axum::extract::{Query, State};
use axum::response::IntoResponse;
use serde::Deserialize;

use super::sse;
use crate::http::error::ApiError;
use crate::service::index::{
    DEFAULT_LIMIT, Facets, IndexStatus, NotePattern, SearchParams, SearchResults, clean,
};
use crate::state::AppState;

#[derive(Deserialize, Default)]
pub struct RebuildRequest {
    /// Parse every file again, not only new and changed ones.
    #[serde(default)]
    full: bool,
}

/// `POST /api/index/rebuild`: index the root, streaming progress as SSE.
/// 409 while another run is going.
pub async fn rebuild(
    State(state): State<AppState>,
    Json(req): Json<RebuildRequest>,
) -> Result<impl IntoResponse, ApiError> {
    Ok(sse::stream(state.library.rebuild(req.full)?))
}

/// `GET /api/index/status`.
pub async fn status(State(state): State<AppState>) -> Result<Json<IndexStatus>, ApiError> {
    Ok(Json(state.library.status().await?))
}

#[derive(Deserialize, Default)]
pub struct SearchQuery {
    q: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    tuning: Option<String>,
    family: Option<String>,
    /// `true` / `false`; empty means either.
    has_lyrics: Option<String>,
    /// `true`: only favorites; empty or `false`: all.
    favorite: Option<String>,
    /// Consecutive notes ("C E G", "F# A C#", "Bb D F").
    notes: Option<String>,
    /// `true`: `notes` in any key (the interval pattern).
    any_key: Option<String>,
    limit: Option<u32>,
    offset: Option<u32>,
}

/// An optional `true` / `false` parameter.
fn parse_flag(name: &str, value: Option<String>) -> Result<Option<bool>, ApiError> {
    match clean(value).as_deref() {
        None => Ok(None),
        Some("true") => Ok(Some(true)),
        Some("false") => Ok(Some(false)),
        Some(other) => Err(ApiError::bad_request(
            format!("Invalid {name}"),
            format!("expected true or false, got '{other}'"),
        )),
    }
}

impl SearchQuery {
    fn into_params(self) -> Result<SearchParams, ApiError> {
        let any_key = parse_flag("any_key", self.any_key)?.unwrap_or(false);
        let notes = clean(self.notes)
            .map(|notes| NotePattern::parse(&notes, any_key))
            .transpose()
            .map_err(|err| ApiError::bad_request("Invalid notes", err.to_string()))?;
        Ok(SearchParams {
            notes,
            q: clean(self.q),
            artist: clean(self.artist),
            album: clean(self.album),
            tuning: clean(self.tuning),
            family: clean(self.family),
            has_lyrics: parse_flag("has_lyrics", self.has_lyrics)?,
            only_favorites: parse_flag("favorite", self.favorite)?.unwrap_or(false),
            limit: self.limit.unwrap_or(DEFAULT_LIMIT),
            offset: self.offset.unwrap_or(0),
        })
    }
}

/// `GET /api/search?q=&artist=&album=&tuning=&family=&has_lyrics=&favorite=&notes=&any_key=&limit=&offset=`.
pub async fn search(
    State(state): State<AppState>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<SearchResults>, ApiError> {
    let params = query.into_params()?;
    Ok(Json(state.library.search(params).await?))
}

/// `GET /api/search/facets`.
pub async fn facets(State(state): State<AppState>) -> Result<Json<Facets>, ApiError> {
    Ok(Json(state.library.facets().await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_query_is_cleaned() {
        let query = SearchQuery {
            q: Some("  metal ".into()),
            artist: Some(String::new()),
            has_lyrics: Some("true".into()),
            limit: Some(10),
            ..SearchQuery::default()
        };
        let params = query.into_params().unwrap_or_default();
        assert_eq!(params.q.as_deref(), Some("metal"));
        assert_eq!(params.artist, None);
        assert_eq!(params.has_lyrics, Some(true));
        assert_eq!((params.limit, params.offset), (10, 0));
    }

    #[test]
    fn has_lyrics_must_be_a_boolean() {
        for (raw, expected) in [("", None), ("false", Some(false))] {
            let query = SearchQuery {
                has_lyrics: Some(raw.into()),
                ..SearchQuery::default()
            };
            assert_eq!(
                query.into_params().ok().map(|params| params.has_lyrics),
                Some(expected)
            );
        }
        let bad = SearchQuery {
            has_lyrics: Some("yes".into()),
            ..SearchQuery::default()
        };
        assert!(bad.into_params().is_err());
    }

    #[test]
    fn notes_are_parsed_in_the_asked_mode() {
        let query = |notes: &str, any_key: Option<&str>| SearchQuery {
            notes: Some(notes.into()),
            any_key: any_key.map(Into::into),
            ..SearchQuery::default()
        };
        let exact = query(" C E G ", None).into_params().ok();
        assert_eq!(
            exact
                .and_then(|params| params.notes)
                .map(|notes| notes.any_key),
            Some(false)
        );
        let any_key = query("CEG", Some("true")).into_params().ok();
        assert_eq!(
            any_key
                .and_then(|params| params.notes)
                .map(|notes| notes.any_key),
            Some(true)
        );
        let blank = query("  ", Some("true")).into_params().ok();
        assert_eq!(blank.map(|params| params.notes), Some(None));
        assert!(query("C", None).into_params().is_err());
        assert!(query("C X", None).into_params().is_err());
        assert!(query("CEG", Some("maybe")).into_params().is_err());
    }

    #[test]
    fn default_limit_applies() {
        let params = SearchQuery::default().into_params().unwrap_or_default();
        assert_eq!(params.limit, DEFAULT_LIMIT);
    }
}
