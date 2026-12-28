//! The service layer: what the server does, independent of HTTP.
//!
//! Each service is a plain struct built once at startup and held in
//! `AppState`. Its methods are `async`, run their file system, parsing,
//! encoding and database work off the async workers themselves, and
//! return [`ServiceError`]; a handler only extracts the request, calls one
//! method and shapes the response.

pub mod error;

pub use error::ServiceError;

pub mod abc;
pub mod analysis;
pub mod audio;
pub mod bands;
pub mod chord_edit;
pub mod duplicates;
#[cfg(test)]
pub(crate) mod edit_fixtures;
pub mod favorites;
pub mod file_edit;
pub mod files;
pub mod fingerprint;
pub mod gear;
pub mod gigs;
pub mod index;
pub mod library_duplicates;
pub mod licks;
pub mod lyrics_edit;
pub mod lyrics_export;
pub mod merge;
pub mod metadata;
pub mod moved_files;
pub mod musicbrainz;
pub mod names;
pub mod notation;
pub mod note_edit;
pub mod organize;
pub mod paths;
pub mod presets;
pub mod score_file;
pub mod score_info;

pub mod scores;
pub mod sessions;
pub mod settings;
pub mod setups;
pub mod soundfont;
pub mod tags;
pub mod track_edit;
pub mod track_info;
pub mod track_order;
pub mod track_style;
pub mod transfer;
pub mod tune_path;

pub use analysis::AnalysisService;
pub use bands::BandService;
pub use favorites::FavoritesService;
pub use files::FileService;
pub use gear::GearService;
pub use gigs::GigService;
pub use index::LibraryService;
pub use metadata::MetadataService;
pub use musicbrainz::MusicBrainzService;
pub use organize::OrganizeService;
pub use presets::PresetService;
pub use scores::ScoreService;
pub use sessions::SessionStore;
pub use settings::SettingsService;
pub use setups::SetupService;
pub use tags::TagService;
pub use track_order::TrackOrderService;
pub use transfer::TransferService;

/// Run parsing, encoding, analysis, file system or database work off the
/// async workers, so it doesn't stall other requests.
pub(crate) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ServiceError> + Send + 'static,
) -> Result<T, ServiceError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|err| ServiceError::Internal(format!("background task failed: {err}")))?
}
