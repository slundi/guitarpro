//! Test fixtures for the edits written into a file (`file_edit`): a score
//! copied into a temporary library root, with a user database and editing
//! on.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::file_edit::encode_as;
use super::metadata::{MetadataResources, MetadataService};
use super::musicbrainz::{MusicBrainzConfig, MusicBrainzService};
use super::score_file::{LoadedFile, load_file_from_disk};
use super::sessions::SessionStore;
use super::settings::SettingsService;
use crate::store::userdata::UserLibrary;

pub(crate) type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

pub(crate) fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../test")
        .join(name)
}

/// A copy of a score in a temporary root, with a user database.
pub(crate) struct Setup {
    _dir: tempfile::TempDir,
    pub(crate) root: PathBuf,
    pub(crate) path: PathBuf,
    pub(crate) file: Arc<LoadedFile>,
    pub(crate) userdata: Arc<UserLibrary>,
    pub(crate) metadata: MetadataService,
}

/// The fixture `name` (under `test/`), copied.
pub(crate) fn setup(name: &str) -> TestResult<Setup> {
    let file_name = Path::new(name)
        .file_name()
        .and_then(|file_name| file_name.to_str())
        .unwrap_or(name);
    setup_with(file_name, &std::fs::read(fixture(name))?)
}

/// Demo v5.gp5 (five tracks, lyrics on the third) written as a file of
/// extension `ext`.
pub(crate) fn setup_written(ext: &str) -> TestResult<Setup> {
    let mut song = load_file_from_disk(&fixture("Demo v5.gp5"))?.song;
    match ext {
        "gp3" => song.version.number = (3, 0, 0),
        "gp4" => song.version.number = (4, 0, 0),
        _ => {}
    }
    setup_with(&format!("demo.{ext}"), &encode_as(&song, ext)?)
}

/// `bytes` as the file `name`.
pub(crate) fn setup_with(name: &str, bytes: &[u8]) -> TestResult<Setup> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let path = root.join(name);
    std::fs::write(&path, bytes)?;
    let file = Arc::new(load_file_from_disk(&path)?.with_source_path(path.clone()));
    let userdata = Arc::new(UserLibrary::open(&root.join("user.db"))?);
    let metadata = MetadataService::new(MetadataResources {
        allow_edit: true,
        root: root.clone(),
        sessions: Arc::new(SessionStore::default()),
        index: None,
        userdata: Some(Arc::clone(&userdata)),
        musicbrainz_db: None,
        musicbrainz: Arc::new(MusicBrainzService::new(
            None,
            None,
            None,
            root.clone(),
            MusicBrainzConfig::default(),
        )),
        settings: Arc::new(SettingsService::new(None)),
    });
    Ok(Setup {
        _dir: dir,
        root,
        path,
        file,
        userdata,
        metadata,
    })
}
