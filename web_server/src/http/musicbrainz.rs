//! MusicBrainz metadata endpoints (docs/Roadmap-musicbrainz.md), and the
//! crawler's triggers the other handlers call.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::header;
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};

use crate::http::error::ApiError;
use crate::http::extract::Session;
use crate::service::index::clean;
use crate::service::musicbrainz::correct::{
    Candidates, Choice, DEFAULT_REVIEW_LIMIT, FileRef, UnsurePage,
};
use crate::service::musicbrainz::{FileDetails, FileToLookUp, MusicBrainzStatus};
use crate::state::AppState;
use crate::store::musicbrainz::data::AlbumBrief;
use crate::store::userdata::artists::ArtistRef;

#[derive(Deserialize)]
pub struct CandidatesQuery {
    path: String,
    artist: Option<String>,
    title: Option<String>,
    album: Option<String>,
    /// What to look for instead of the file's artist and title.
    search_artist: Option<String>,
    search_title: Option<String>,
    /// `true`: ask MusicBrainz too.
    remote: Option<bool>,
}

/// `GET /api/musicbrainz/candidates?path=&artist=&title=&album=&search_artist=&search_title=&remote=`:
/// what a file could be (the database's songs, MusicBrainz's with `remote`).
pub async fn candidates(
    State(state): State<AppState>,
    Query(query): Query<CandidatesQuery>,
) -> Result<Json<Candidates>, ApiError> {
    let search = match (clean(query.search_artist), clean(query.search_title)) {
        (None, None) => None,
        (artist, title) => Some((artist.unwrap_or_default(), title.unwrap_or_default())),
    };
    let file = FileRef {
        path: query.path,
        artist: clean(query.artist),
        title: clean(query.title),
        album: clean(query.album),
    };
    Ok(Json(
        state
            .musicbrainz
            .candidates(file, search, query.remote.unwrap_or(false))
            .await?,
    ))
}

#[derive(Deserialize)]
pub struct AlbumsQuery {
    artist: String,
}

/// `GET /api/musicbrainz/albums?artist=<mbid>`: the artist's albums known.
pub async fn artist_albums(
    State(state): State<AppState>,
    Query(query): Query<AlbumsQuery>,
) -> Result<Json<Vec<AlbumBrief>>, ApiError> {
    Ok(Json(state.musicbrainz.artist_albums(query.artist).await?))
}

#[derive(Deserialize)]
pub struct ChooseRequest {
    file: FileRef,
    choice: Choice,
}

#[derive(Serialize)]
pub struct Chosen {
    /// The files it was written for (the file and those with its artist
    /// and title).
    files: usize,
}

/// `POST /api/musicbrainz/choose { file: { path, artist, title, album },
/// choice: { kind: "song", song, album? } | { kind: "artist", artist } |
/// { kind: "none" } | { kind: "confirm" } }`: a match chosen by hand.
pub async fn choose(
    State(state): State<AppState>,
    Json(req): Json<ChooseRequest>,
) -> Result<Json<Chosen>, ApiError> {
    let files = state.musicbrainz.choose(req.file, req.choice).await?;
    Ok(Json(Chosen { files }))
}

#[derive(Deserialize)]
pub struct UnsureQuery {
    offset: Option<u32>,
    limit: Option<u32>,
}

/// `GET /api/musicbrainz/unsure?offset=&limit=`: unsure matches to review,
/// least sure first, with their covers.
pub async fn unsure(
    State(state): State<AppState>,
    Query(query): Query<UnsureQuery>,
) -> Result<Json<UnsurePage>, ApiError> {
    let mut page = state
        .musicbrainz
        .unsure(
            query.offset.unwrap_or(0),
            query.limit.unwrap_or(DEFAULT_REVIEW_LIMIT),
        )
        .await?;
    let covers = row_covers(
        &state,
        page.rows.iter().map(|row| row.file.path.clone()).collect(),
    )
    .await;
    for row in &mut page.rows {
        row.cover = covers.get(&row.file.path).cloned();
    }
    Ok(Json(page))
}

/// `GET /api/score/{id}/musicbrainz`: what the open score is (artist,
/// album, song), or where its lookup is.
pub async fn score_details(
    State(state): State<AppState>,
    session: Session,
) -> Result<Json<FileDetails>, ApiError> {
    let file = session.into_inner();
    let mut details = state
        .musicbrainz
        .details(file.source_path.as_deref())
        .await?;
    let meta = &file.score.score.metadata;
    details.file = file
        .source_path
        .as_deref()
        .and_then(std::path::Path::to_str)
        .map(|path| FileRef {
            path: path.to_owned(),
            artist: meta
                .artist
                .clone()
                .filter(|artist| !artist.trim().is_empty()),
            title: Some(meta.title.clone()).filter(|title| !title.trim().is_empty()),
            album: meta.album.clone().filter(|album| !album.trim().is_empty()),
        });
    // The artist shown, else the one the file names (as pinning stores it).
    details.artist_ref = match &details.artist {
        Some(artist) => Some(ArtistRef::musicbrainz(&artist.mbid, &artist.name)),
        None => match meta.artist.as_deref().and_then(ArtistRef::text) {
            Some(named) => Some(state.library.resolve_artist(named).await),
            None => None,
        },
    };
    Ok(Json(details))
}

/// `GET /api/musicbrainz/cover/{album_mbid}`: an album's 250 px cover,
/// fetched from the Cover Art Archive on first ask; 404 when it has none.
pub async fn cover(
    State(state): State<AppState>,
    Path(album_mbid): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let image = state.musicbrainz.cover(&album_mbid).await?;
    Ok((
        [
            (header::CONTENT_TYPE, image.content_type),
            // An album's cover rarely changes.
            (header::CACHE_CONTROL, "public, max-age=2592000"),
        ],
        image.bytes,
    ))
}

/// `POST /api/musicbrainz/import`: import the newest dump in the background
/// (202); its progress is in the status. 409 while one runs.
pub async fn import(State(state): State<AppState>) -> Result<impl IntoResponse, ApiError> {
    state.musicbrainz.start_import()?;
    Ok((
        axum::http::StatusCode::ACCEPTED,
        Json(serde_json::json!({ "started": true })),
    ))
}

/// The albums (covers) of rows, by path.
pub async fn row_covers(
    state: &AppState,
    paths: Vec<String>,
) -> std::collections::HashMap<String, String> {
    state.musicbrainz.cover_albums(paths).await
}

/// The sure matches' names, year and length of rows, by path.
pub async fn row_matches(
    state: &AppState,
    paths: Vec<String>,
) -> std::collections::HashMap<String, crate::store::musicbrainz::data::MatchDetails> {
    state.musicbrainz.match_details(paths).await
}

/// `GET /api/musicbrainz/status`: what the database holds and what the
/// crawler does; `enabled: false` when it's off.
pub async fn status(State(state): State<AppState>) -> Result<Json<MusicBrainzStatus>, ApiError> {
    Ok(Json(state.musicbrainz.status().await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CrawlAction {
    Start,
    Stop,
}

#[derive(Deserialize)]
pub struct CrawlRequest {
    action: CrawlAction,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct CrawlAnswer {
    /// Files queued (start) or taken off the queue (stop).
    files: usize,
}

/// `POST /api/musicbrainz/crawl { action: "start" | "stop" }`: look up the
/// whole library (indexed files not matched yet), or stop doing so.
pub async fn crawl(
    State(state): State<AppState>,
    Json(req): Json<CrawlRequest>,
) -> Result<Json<CrawlAnswer>, ApiError> {
    let files = match req.action {
        CrawlAction::Start => state.musicbrainz.start_library_run().await?,
        CrawlAction::Stop => state.musicbrainz.stop_library_run().await?,
    };
    Ok(Json(CrawlAnswer { files }))
}

/// Queue files for the crawler without holding up the request that found
/// them (a failure is only logged: looking up is a bonus).
pub fn queue_in_background(state: &AppState, priority: i64, files: Vec<FileToLookUp>) {
    if files.is_empty() {
        return;
    }
    let service = std::sync::Arc::clone(&state.musicbrainz);
    tokio::spawn(async move {
        if let Err(err) = service.enqueue(priority, files).await {
            tracing::warn!("queuing MusicBrainz lookups failed: {err}");
        }
    });
}
