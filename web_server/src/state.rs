//! Server state: the services every handler calls, and the resources they
//! share (the open sessions, the optional SoundFont, index, favorites and
//! MusicBrainz metadata).

use std::path::PathBuf;
use std::sync::Arc;

use crate::service::audio::AudioService;
use crate::service::metadata::MetadataResources;
use crate::service::musicbrainz::MusicBrainzConfig;
use crate::service::musicbrainz::client::ClientConfig;
use crate::service::musicbrainz::covers::CoverConfig;
use crate::service::musicbrainz::dump::import::DumpConfig;
use crate::service::organize::OrganizeResources;
use crate::service::soundfont::SoundFont;
use crate::service::{
    AnalysisService, BandService, FavoritesService, FileService, GearService, GigService,
    LibraryService, MetadataService, MusicBrainzService, OrganizeService, PresetService,
    ScoreService, SessionStore, SettingsService, SetupService, TagService, TrackOrderService,
    TransferService,
};
use crate::store::index::LibraryIndex;
use crate::store::musicbrainz::MusicBrainzDb;
use crate::store::userdata::UserLibrary;

#[derive(Clone)]
pub struct AppState {
    /// The folder clients can open files from (canonical).
    pub root: PathBuf,
    pub sessions: Arc<SessionStore>,
    /// SoundFont served at `/api/soundfont`; `None` → frontend uses its
    /// bundled fallback.
    pub soundfont: Option<Arc<SoundFont>>,
    /// The library index (10.3); `None` when disabled (`--no-index`).
    pub index: Option<Arc<LibraryIndex>>,
    /// Favorites and recent files; `None` when their database couldn't be
    /// opened.
    pub userdata: Option<Arc<UserLibrary>>,
    /// MusicBrainz metadata; `None` when disabled (`--no-musicbrainz`) or
    /// its database couldn't be opened.
    pub musicbrainz_db: Option<Arc<MusicBrainzDb>>,
    /// Where and how MusicBrainz, covers and dumps are reached.
    pub musicbrainz_config: MusicBrainzConfig,
    /// The audio folders (canonical when they were there at startup).
    pub audio_roots: Vec<PathBuf>,
    pub audio: Arc<AudioService>,
    pub scores: Arc<ScoreService>,
    pub analysis: AnalysisService,
    pub files: Arc<FileService>,
    pub library: Arc<LibraryService>,
    pub favorites: Arc<FavoritesService>,
    pub settings: Arc<SettingsService>,
    pub gear: Arc<GearService>,
    pub presets: Arc<PresetService>,
    pub setups: Arc<SetupService>,
    pub transfer: Arc<TransferService>,
    pub track_order: Arc<TrackOrderService>,
    pub tags: Arc<TagService>,
    pub bands: Arc<BandService>,
    pub gigs: Arc<GigService>,
    pub musicbrainz: Arc<MusicBrainzService>,
    /// Whether score files may be edited (`--allow-edit`).
    pub allow_edit: bool,
    /// Whether the library watcher runs (`--watch`).
    pub watch: bool,
    pub metadata: Arc<MetadataService>,
    pub organize: Arc<OrganizeService>,
}

/// The organizer over the state's resources.
fn organize_service(state: &AppState) -> Arc<OrganizeService> {
    Arc::new(OrganizeService::new(OrganizeResources {
        allow_edit: state.allow_edit,
        root: state.root.clone(),
        index: state.index.clone(),
        musicbrainz_db: state.musicbrainz_db.clone(),
        settings: Arc::clone(&state.settings),
        metadata: Arc::clone(&state.metadata),
    }))
}

/// The metadata editor over the state's resources.
fn metadata_service(state: &AppState) -> Arc<MetadataService> {
    Arc::new(MetadataService::new(MetadataResources {
        allow_edit: state.allow_edit,
        root: state.root.clone(),
        sessions: Arc::clone(&state.sessions),
        index: state.index.clone(),
        userdata: state.userdata.clone(),
        musicbrainz_db: state.musicbrainz_db.clone(),
        musicbrainz: Arc::clone(&state.musicbrainz),
        settings: Arc::clone(&state.settings),
    }))
}

impl AppState {
    pub fn new(root: PathBuf) -> Self {
        let sessions = Arc::new(SessionStore::default());
        let settings = Arc::new(SettingsService::new(None));
        let musicbrainz = Arc::new(MusicBrainzService::new(
            None,
            None,
            None,
            root.clone(),
            MusicBrainzConfig::default(),
        ));
        let metadata = Arc::new(MetadataService::new(MetadataResources {
            allow_edit: false,
            root: root.clone(),
            sessions: Arc::clone(&sessions),
            index: None,
            userdata: None,
            musicbrainz_db: None,
            musicbrainz: Arc::clone(&musicbrainz),
            settings: Arc::clone(&settings),
        }));
        let organize = Arc::new(OrganizeService::new(OrganizeResources {
            allow_edit: false,
            root: root.clone(),
            index: None,
            musicbrainz_db: None,
            settings: Arc::clone(&settings),
            metadata: Arc::clone(&metadata),
        }));
        Self {
            audio_roots: Vec::new(),
            audio: Arc::new(AudioService::new(None, Vec::new())),
            scores: Arc::new(ScoreService::new(Arc::clone(&sessions), root.clone(), None)),
            analysis: AnalysisService,
            files: Arc::new(FileService::new(root.clone(), None)),
            library: Arc::new(LibraryService::new(None, None, root.clone())),
            favorites: Arc::new(FavoritesService::new(None, None, root.clone())),
            settings,
            gear: Arc::new(GearService::new(None)),
            presets: Arc::new(PresetService::new(None)),
            setups: Arc::new(SetupService::new(None, None, root.clone())),
            transfer: Arc::new(TransferService::new(None, root.clone())),
            track_order: Arc::new(TrackOrderService::new(None, root.clone())),
            tags: Arc::new(TagService::new(None, None, root.clone())),
            bands: Arc::new(BandService::new(None, None, root.clone())),
            gigs: Arc::new(GigService::new(None)),
            musicbrainz,
            allow_edit: false,
            metadata,
            watch: false,
            organize,
            root,
            sessions,
            soundfont: None,
            index: None,
            userdata: None,
            musicbrainz_db: None,
            musicbrainz_config: MusicBrainzConfig::default(),
        }
    }

    /// Build the services again from the shared resources (startup only:
    /// a service holds its own handles to them).
    fn rewire(mut self) -> Self {
        let root = self.root.clone();
        // The index's connections attach MusicBrainz (its text index's names,
        // the search).
        if let Some(index) = &self.index {
            index.set_musicbrainz(self.musicbrainz_db.as_deref().map(MusicBrainzDb::db_path));
        }
        self.audio = Arc::new(
            AudioService::new(self.index.clone(), self.audio_roots.clone())
                .with_watch(self.watch)
                .with_links(
                    root.clone(),
                    self.userdata.clone(),
                    self.musicbrainz_db.clone(),
                ),
        );
        self.scores = Arc::new(ScoreService::new(
            Arc::clone(&self.sessions),
            root.clone(),
            self.userdata.clone(),
        ));
        self.files = Arc::new(FileService::new(root.clone(), self.index.clone()));
        self.library = Arc::new(
            LibraryService::new(self.index.clone(), self.userdata.clone(), root.clone())
                .with_watch(self.watch),
        );
        self.favorites = Arc::new(FavoritesService::new(
            self.userdata.clone(),
            self.index.clone(),
            root.clone(),
        ));
        self.settings = Arc::new(SettingsService::new(self.userdata.clone()));
        self.gear = Arc::new(GearService::new(self.userdata.clone()));
        self.presets = Arc::new(PresetService::new(self.userdata.clone()));
        self.setups = Arc::new(SetupService::new(
            self.userdata.clone(),
            self.index.clone(),
            root.clone(),
        ));
        self.transfer = Arc::new(TransferService::new(self.userdata.clone(), root.clone()));
        self.track_order = Arc::new(TrackOrderService::new(self.userdata.clone(), root.clone()));
        self.tags = Arc::new(TagService::new(
            self.userdata.clone(),
            self.index.clone(),
            root.clone(),
        ));
        self.bands = Arc::new(
            BandService::new(self.userdata.clone(), self.index.clone(), root.clone())
                .with_musicbrainz(self.musicbrainz_db.clone()),
        );
        self.gigs = Arc::new(GigService::new(self.userdata.clone()));
        self.musicbrainz = Arc::new(MusicBrainzService::new(
            self.musicbrainz_db.clone(),
            self.index.clone(),
            self.userdata.clone(),
            root,
            self.musicbrainz_config.clone(),
        ));
        self.metadata = metadata_service(&self);
        self.organize = organize_service(&self);
        self
    }

    /// Let clients edit the metadata of score files (`--allow-edit`).
    #[must_use]
    pub fn with_allow_edit(mut self, allow_edit: bool) -> Self {
        self.allow_edit = allow_edit;
        self.rewire()
    }

    /// Attach the favorites / recents database opened at startup.
    #[must_use]
    pub fn with_userdata(mut self, userdata: Option<UserLibrary>) -> Self {
        self.userdata = userdata.map(Arc::new);
        self.rewire()
    }

    /// Watch the library for changes (`--watch`): started by
    /// [`Self::spawn_sweep`].
    #[must_use]
    pub fn with_watch(mut self, watch: bool) -> Self {
        self.watch = watch;
        self.rewire()
    }

    /// The folders of the recordings to play along the scores.
    #[must_use]
    pub fn with_audio_roots(mut self, roots: Vec<PathBuf>) -> Self {
        self.audio_roots = roots;
        self.rewire()
    }

    /// Attach the MusicBrainz database opened at startup.
    #[must_use]
    pub fn with_musicbrainz(mut self, db: Option<MusicBrainzDb>) -> Self {
        self.musicbrainz_db = db.map(Arc::new);
        self.rewire()
    }

    /// Ask another MusicBrainz server, or at another pace (tests).
    #[must_use]
    pub fn with_musicbrainz_api(mut self, api: ClientConfig) -> Self {
        self.musicbrainz_config.api = api;
        self.rewire()
    }

    /// Keep covers elsewhere, more or fewer of them, or from another server.
    #[must_use]
    pub fn with_covers(mut self, covers: CoverConfig) -> Self {
        self.musicbrainz_config.covers = covers;
        self.rewire()
    }

    /// Import dumps from another server, or with other limits (tests).
    #[must_use]
    pub fn with_dump(mut self, dump: DumpConfig) -> Self {
        self.musicbrainz_config.dump = dump;
        self.rewire()
    }

    /// Attach the library index opened at startup.
    #[must_use]
    pub fn with_index(mut self, index: Option<LibraryIndex>) -> Self {
        self.index = index.map(Arc::new);
        self.rewire()
    }

    /// Attach the SoundFont resolved at startup.
    #[must_use]
    pub fn with_soundfont(mut self, soundfont: Option<SoundFont>) -> Self {
        self.soundfont = soundfont.map(Arc::new);
        self
    }

    /// Sweep idle sessions, run the MusicBrainz crawler, bring the search
    /// index's MusicBrainz names up to date and watch the library (with
    /// `--watch`), in the background.
    pub fn spawn_sweep(&self) {
        self.sessions.spawn_sweep();
        self.musicbrainz.spawn_crawler();
        self.library.spawn_names_check();
        self.library.spawn_watcher();
        self.audio.spawn_watcher();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_services_share_the_sessions_and_see_the_features()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let index = LibraryIndex::open(&dir.path().join("index.db"))?;
        let userdata = UserLibrary::open(&dir.path().join("library.db"))?;
        let state = AppState::new(dir.path().to_path_buf())
            .with_index(Some(index))
            .with_userdata(Some(userdata));
        // Wired after both were attached: the library has its index, the
        // favorites their database.
        assert!(state.library.status().await?.enabled);
        assert!(state.favorites.list().await?.is_empty());

        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/let-ring.gp");
        let summary = state.scores.preload(&path).await?;
        assert!(
            state.sessions.get(summary.id).await.is_some(),
            "one session store"
        );
        assert!(!state.metadata.allow_edit(), "editing is off by default");
        let state = state.with_allow_edit(true);
        assert!(state.allow_edit && state.metadata.allow_edit());
        Ok(())
    }
}
