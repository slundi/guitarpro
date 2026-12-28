//! The HTTP layer: routes, extraction and response shapes. Each handler
//! calls one service method (`crate::service`) and maps its errors once
//! (`From<ServiceError> for ApiError`).

use std::any::Any;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::DefaultBodyLimit;
use axum::http::{StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post, put};
use tower_http::catch_panic::CatchPanicLayer;

use crate::http::error::ApiError;
use crate::running::ServerInfo;
use crate::service::score_file::{MAX_MSCZ_FILE_SIZE, panic_message};
use crate::state::AppState;

mod analysis;
pub mod audio;
mod bands;
mod chord_edit;
pub mod error;
mod extract;
mod files;
mod gear;
mod gigs;
mod library;
mod lyrics_edit;
mod merge;
mod metadata;
mod musicbrainz;
mod note_edit;
mod open;
mod organize;
mod presets;
mod score;
mod setups;
mod soundfont;
mod sse;
mod tags;
mod track_edit;
mod track_order;
mod upload;
mod userdata;

pub use soundfont::SOUNDFONT_URL;

/// Replace characters that would make an invalid or misleading
/// `Content-Disposition` header value. Control bytes (`< 0x20`, `0x7f`) are
/// rejected by the `http` crate and would otherwise turn `Response::builder`
/// into a panic; `"` and `\` would break out of the quoted `filename="…"`
/// parameter. Non-ASCII (UTF-8) is left intact — `http` accepts it as obs-text.
pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || c == '"' || c == '\\' {
                '_'
            } else {
                c
            }
        })
        .collect();
    if cleaned.trim().is_empty() {
        "download".to_string()
    } else {
        cleaned
    }
}

/// Formats that are already compressed (ZIP for .gp/.mscz, PDF streams, BCFZ
/// for .gpx): gzipping them again costs CPU for nothing.
const COMPRESSED_FORMATS: &[&str] = &["gp", "gpx", "mscz", "pdf"];

fn is_compressed_format(filename: &str) -> bool {
    std::path::Path::new(filename)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| COMPRESSED_FORMATS.contains(&ext.to_lowercase().as_str()))
}

/// Build an `application/octet-stream` attachment response with a safe
/// `Content-Disposition` filename. Shared by the raw/download/extract handlers.
/// An already compressed format is sent with `Content-Encoding: identity`,
/// which keeps `CompressionLayer` off it.
pub fn attachment(bytes: impl Into<Bytes>, filename: &str) -> Result<Response, ApiError> {
    let safe = sanitize_filename(filename);
    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{safe}\""),
        );
    if is_compressed_format(filename) {
        builder = builder.header(header::CONTENT_ENCODING, "identity");
    }
    builder
        .body(Body::from(bytes.into()))
        .map_err(|e| ApiError::internal(e.to_string()))
}

/// `GET /api/server`: `{ name: "guitar-io", version }`, so a second
/// `score_server` on a taken port knows it can open the browser on this one
/// (`crate::running`).
async fn server_info() -> axum::Json<ServerInfo> {
    axum::Json(ServerInfo::current())
}

pub fn api_routes() -> Router<AppState> {
    Router::new()
        .route("/api/server", get(server_info))
        .route("/api/files", get(files::list))
        .route("/api/files/thumbnail", get(files::thumbnail))
        .route("/api/duplicates", post(files::duplicates))
        .route("/api/capabilities", get(metadata::capabilities))
        .route("/api/files/metadata", post(metadata::save))
        .route("/api/files/metadata/read", post(metadata::read))
        .route("/api/organize/plan", post(organize::plan))
        // A run of tens of thousands of moves passes the 2 MB default.
        .route(
            "/api/organize/apply",
            post(organize::apply).layer(DefaultBodyLimit::max(organize::MAX_APPLY_BODY)),
        )
        .route("/api/organize/status", get(organize::status))
        .route("/api/organize/cancel", post(organize::cancel))
        // axum's `Multipart` extractor caps the request body at 2 MB by
        // default; GP files routinely exceed that (MAX_MSCZ_FILE_SIZE covers
        // the largest supported input, .mscz). Per-extension caps are still
        // enforced by `score_file::session_from_bytes`.
        .route(
            "/api/score/upload",
            post(upload::handler).layer(DefaultBodyLimit::max(MAX_MSCZ_FILE_SIZE)),
        )
        .route("/api/score/open", post(open::handler))
        .route(SOUNDFONT_URL, get(soundfont::file))
        .route("/api/soundfont/info", get(soundfont::info))
        .route("/api/score/{id}/abc", get(score::abc))
        .route("/api/score/{id}/extract", post(score::extract))
        .route("/api/score/{id}/merge", post(merge::save))
        .route("/api/score/{id}/merge/check", post(merge::check))
        .route("/api/score/{id}/merge/preview", post(merge::preview))
        .route("/api/score/{id}/chords", post(chord_edit::save))
        .route("/api/score/{id}/chords/check", post(chord_edit::check))
        .route("/api/score/{id}/notes", post(note_edit::save))
        .route("/api/score/{id}/notes/check", post(note_edit::check))
        .route(
            "/api/score/{id}/lyrics/project",
            post(lyrics_edit::save_project),
        )
        .route(
            "/api/score/{id}/lyrics/project/check",
            post(lyrics_edit::check_project),
        )
        .route(
            "/api/score/{id}/lyrics/clear",
            post(lyrics_edit::save_clear),
        )
        .route(
            "/api/score/{id}/lyrics/clear/check",
            post(lyrics_edit::check_clear),
        )
        .route("/api/score/{id}/tracks/order", post(track_edit::save))
        .route(
            "/api/score/{id}/tracks/remove",
            post(track_edit::save_remove),
        )
        .route(
            "/api/score/{id}/tracks/remove/check",
            post(track_edit::check_remove),
        )
        .route(
            "/api/score/{id}/tracks/order/check",
            post(track_edit::check),
        )
        .route("/api/score/{id}/raw", get(score::raw))
        .route("/api/score/{id}/download", get(score::download))
        .route("/api/score/{id}/info", get(score::info))
        .route("/api/score/{id}/audio", get(score::audio))
        .route("/api/score/{id}/thumbnail", get(score::thumbnail))
        .route("/api/score/{id}/analysis/repeats", get(analysis::repeats))
        .route(
            "/api/score/{id}/passage/melody",
            get(analysis::passage_melody),
        )
        .route("/api/score/{id}/passage/bars", get(analysis::passage_bars))
        .route("/api/score/{id}/analysis/form", get(analysis::form))
        .route(
            "/api/score/{id}/analysis/fingering",
            get(analysis::fingering),
        )
        .route(
            "/api/chords/alternatives",
            post(analysis::chord_alternatives),
        )
        .route("/api/passage/positions", post(analysis::passage_positions))
        .route("/api/audio/index", get(audio::status).post(audio::rebuild))
        .route("/api/audio/search", get(audio::search))
        .route("/api/audio/candidates", get(audio::candidates))
        .route(
            "/api/audio/links",
            get(audio::links).put(audio::link).delete(audio::unlink),
        )
        .route("/api/audio/links/sync", put(audio::set_sync))
        .route("/api/audio/file/{id}", get(audio::file))
        .route("/api/index/rebuild", post(library::rebuild))
        .route("/api/index/status", get(library::status))
        .route("/api/library/events", post(library::events))
        .route("/api/duplicates/library", get(library::library_duplicates))
        .route("/api/search", get(library::search))
        .route("/api/search/facets", get(library::facets))
        .route("/api/search/suggest", get(library::suggest))
        .route("/api/search/paths", get(library::search_paths))
        .route("/api/artists", get(library::pinned_artists))
        .route("/api/artists/pin", post(library::pin_artist))
        .route("/api/artists/unpin", post(library::unpin_artist))
        .route("/api/musicbrainz/status", get(musicbrainz::status))
        .route("/api/musicbrainz/crawl", post(musicbrainz::crawl))
        .route("/api/musicbrainz/import", post(musicbrainz::import))
        .route("/api/musicbrainz/candidates", get(musicbrainz::candidates))
        .route("/api/musicbrainz/albums", get(musicbrainz::artist_albums))
        .route("/api/musicbrainz/choose", post(musicbrainz::choose))
        .route("/api/musicbrainz/unsure", get(musicbrainz::unsure))
        .route(
            "/api/musicbrainz/cover/{album_mbid}",
            get(musicbrainz::cover),
        )
        .route(
            "/api/score/{id}/musicbrainz",
            get(musicbrainz::score_details),
        )
        .route("/api/favorites", get(userdata::list_favorites))
        .route("/api/favorites/add", post(userdata::add_favorite))
        .route("/api/favorites/remove", post(userdata::remove_favorite))
        .route("/api/favorites/find", get(userdata::find_favorite))
        .route("/api/favorites/move", post(userdata::move_favorite))
        .route(
            "/api/favorites/tracks/add",
            post(userdata::add_favorite_track),
        )
        .route(
            "/api/favorites/tracks/remove",
            post(userdata::remove_favorite_track),
        )
        .route("/api/bands", get(bands::catalog))
        .route("/api/bands/person", post(bands::save_person))
        .route("/api/bands/person/remove", post(bands::remove_person))
        .route("/api/bands/band", post(bands::save_band))
        .route("/api/bands/band/remove", post(bands::remove_band))
        .route("/api/bands/songs", get(bands::songs))
        .route("/api/bands/songs/remove", post(bands::remove_song))
        .route("/api/bands/players", post(bands::set_players))
        .route("/api/bands/status", post(bands::set_status))
        .route("/api/bands/length", post(bands::set_length))
        .route("/api/gigs", get(gigs::gigs))
        .route("/api/gigs/save", post(gigs::save))
        .route("/api/gigs/remove", post(gigs::remove))
        .route("/api/bands/convert-tags", post(bands::convert_tags))
        .route("/api/bands/find", get(bands::find))
        .route("/api/bands/move", post(bands::relocate))
        .route("/api/bands/forget", post(bands::forget))
        .route("/api/tags", get(tags::catalog))
        .route("/api/tags/files", post(tags::of_files))
        .route("/api/tags/apply", post(tags::apply))
        .route("/api/tags/rename", post(tags::rename))
        .route("/api/tags/remove", post(tags::remove))
        .route("/api/tags/namespace", post(tags::update_namespace))
        .route("/api/tags/missing", get(tags::missing))
        .route("/api/tags/find", get(tags::find))
        .route("/api/tags/move", post(tags::relocate))
        .route("/api/tags/forget", post(tags::forget))
        .route("/api/recents", get(userdata::list_recents))
        .route("/api/recents/remove", post(userdata::remove_recent))
        .route("/api/recents/clear", post(userdata::clear_recents))
        .route("/api/licks", get(userdata::list_licks))
        .route("/api/licks/add", post(userdata::add_lick))
        .route("/api/licks/remove", post(userdata::remove_lick))
        .route("/api/licks/find", get(userdata::find_lick))
        .route("/api/licks/abc", get(userdata::lick_abc))
        .route("/api/licks/move", post(userdata::move_licks))
        .route(
            "/api/settings",
            get(userdata::get_settings).post(userdata::update_settings),
        )
        .route("/api/gear", get(gear::list))
        .route("/api/gear/add", post(gear::add))
        .route("/api/gear/update", post(gear::update))
        .route("/api/gear/remove", post(gear::remove))
        .route("/api/gear/duplicate", post(gear::duplicate))
        .route("/api/presets", get(presets::list))
        .route("/api/presets/add", post(presets::add))
        .route("/api/presets/update", post(presets::update))
        .route("/api/presets/remove", post(presets::remove))
        .route("/api/presets/duplicate", post(presets::duplicate))
        .route("/api/setups", get(setups::of_file))
        .route("/api/setups/files", get(setups::files))
        .route("/api/setups/add", post(setups::add))
        .route("/api/setups/update", post(setups::update))
        .route("/api/setups/remove", post(setups::remove))
        .route("/api/setups/default", post(setups::set_default))
        .route("/api/setups/find", get(setups::find))
        .route("/api/setups/move", post(setups::relocate))
        .route("/api/setups/forget", post(setups::forget))
        .route("/api/setups/export", get(setups::export))
        .route("/api/setups/import", post(setups::import))
        .route("/api/setups/copy", post(setups::copy))
        .route(
            "/api/track-order",
            get(track_order::get).post(track_order::set),
        )
        .route("/api/track-order/reset", post(track_order::reset))
        // Without it, a mistyped API URL falls through to the SPA fallback
        // and gets `index.html` with a 200, which `res.json()` can't parse.
        .route("/api/{*rest}", any(unknown_api_route))
        .layer(CatchPanicLayer::custom(panic_response))
}

/// The JSON 404 of an `/api/*` path no route matches.
async fn unknown_api_route(uri: Uri) -> ApiError {
    ApiError::not_found(format!("No API route for {}", uri.path()))
}

/// A handler panic, answered as the usual JSON 500 instead of a dropped
/// connection. The panic message goes to the log, not to the client.
fn panic_response(payload: Box<dyn Any + Send + 'static>) -> Response {
    tracing::error!(
        "request handler panicked: {}",
        panic_message(payload.as_ref())
    );
    ApiError::internal("The server hit an unexpected error").into_response()
}

#[cfg(test)]
mod tests {
    use super::{CatchPanicLayer, StatusCode, header, sanitize_filename};

    #[test]
    fn strips_control_chars_and_quotes() {
        assert_eq!(sanitize_filename("foo\nbar.gp5"), "foo_bar.gp5");
        assert_eq!(sanitize_filename("a\"b\\c.gp5"), "a_b_c.gp5");
        assert_eq!(sanitize_filename("tab\there.gp5"), "tab_here.gp5");
    }

    #[test]
    fn keeps_unicode_and_normal_names() {
        assert_eq!(sanitize_filename("Été_solo.gp5"), "Été_solo.gp5");
        assert_eq!(sanitize_filename("song.gp5"), "song.gp5");
    }

    #[test]
    fn falls_back_when_empty() {
        assert_eq!(sanitize_filename(""), "download");
        assert_eq!(sanitize_filename("   "), "download");
    }

    async fn json_of(response: axum::response::Response) -> serde_json::Value {
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 16)
            .await
            .unwrap_or_default();
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    async fn get(router: axum::Router, uri: &str) -> axum::response::Response {
        use tower::ServiceExt;
        let request = axum::http::Request::get(uri)
            .body(axum::body::Body::empty())
            .unwrap_or_default();
        router
            .oneshot(request)
            .await
            .unwrap_or_else(|never| match never {})
    }

    #[tokio::test]
    async fn an_unknown_api_route_is_a_json_404() {
        let router = super::api_routes().with_state(crate::state::AppState::new("/".into()));
        let response = get(router.clone(), "/api/score/typo/nope").await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let json = json_of(response).await;
        assert_eq!(json["error"], "Not found");
        assert_eq!(json["detail"], "No API route for /api/score/typo/nope");
        // Known routes still win over the catch-all.
        let response = get(router, "/api/soundfont/info").await;
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn a_handler_panic_is_a_json_500() {
        let router = axum::Router::new()
            .route(
                "/boom",
                axum::routing::get(|| async {
                    if true {
                        panic!("kaboom");
                    }
                }),
            )
            .layer(CatchPanicLayer::custom(super::panic_response));
        let response = get(router, "/boom").await;
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let json = json_of(response).await;
        assert_eq!(json["error"], "Internal error");
        // The panic text stays in the log.
        assert!(!json["detail"].to_string().contains("kaboom"));
    }

    #[test]
    fn compressed_formats_are_not_gzipped_again() -> Result<(), crate::http::error::ApiError> {
        let encoding = |name: &str| -> Result<Option<String>, crate::http::error::ApiError> {
            let response = super::attachment(vec![1u8, 2, 3], name)?;
            Ok(response
                .headers()
                .get(header::CONTENT_ENCODING)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned))
        };
        for name in ["a.gp", "a.GPX", "a.mscz"] {
            assert_eq!(encoding(name)?.as_deref(), Some("identity"), "{name}");
        }
        for name in ["a.gp5", "a.gp3", "noext"] {
            assert_eq!(encoding(name)?, None, "{name}");
        }
        let response = super::attachment(Vec::new(), "x\"y.gp5")?;
        assert_eq!(
            response.headers().get(header::CONTENT_DISPOSITION),
            Some(&axum::http::HeaderValue::from_static(
                "attachment; filename=\"x_y.gp5\""
            ))
        );
        Ok(())
    }

    #[test]
    fn produces_a_valid_header_value_for_control_chars() {
        // The whole point: a control char in the name must not panic the builder.
        let safe = sanitize_filename("x\r\n.gp5");
        let value = format!("attachment; filename=\"{safe}\"");
        assert!(axum::http::HeaderValue::try_from(value).is_ok());
    }
}
