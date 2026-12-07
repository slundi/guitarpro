//! Organizing the library into a folder layout (Roadmap-web Part 16): where
//! each score of a folder (or of the whole library) goes —
//! `{letter}/{artist}/{title}` by default, an artist's only file in the
//! orphan folder under its letter — and the other files of its folder
//! (lyrics, notes about effects) with it. A plan moves nothing; the scores
//! the user keeps ticked are then moved in the background ([`apply`]).
//!
//! Names come from the sure MusicBrainz match, else the file, else a guess
//! from the file or folder name ([`names`]). Artists' files are counted
//! over the whole library (the index), so an artist with one file in a
//! pack but others elsewhere gets a folder; an orphan outside the folder
//! organized whose artist gains a file leaves the orphan folder too.
//!
//! Off unless the server runs with `--allow-edit`, like metadata editing.

pub mod apply;
pub mod layout;
pub mod names;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

pub use self::apply::{
    ApplyRequest, ApplyResult, ApplyStatus, MAX_MOVES, MoveRequest, MovedFile, NotMoved,
    NotMovedKind,
};
use self::apply::{Job, move_score, remove_emptied};
use self::layout::{Layout, LayoutValues, Placement};
use self::names::{Guessing, Known, Names, Sources, resolve};
use super::blocking;
use super::error::ServiceError;
use super::index::walk::Candidate;
use super::metadata::rename::{clean, free_path_in};
use super::metadata::{EDITING_OFF, MetadataField, MetadataService, file_values, stamp_of};
use super::paths::RootedPath;
use super::score_file::is_score_file;
use super::settings::{OrganizeSettings, SettingsService};
use crate::store::index::search::{artist_group_key, fold};
use crate::store::index::{IndexError, LibraryIndex, root_range};
use crate::store::musicbrainz::data::{MatchDetails, match_details};
use crate::store::musicbrainz::{MusicBrainzDb, MusicBrainzError};

/// Longer paths are flagged: Windows refuses them unless told otherwise.
const MAX_PATH_CHARS: usize = 250;
/// Files a system leaves in folders: never moved.
const SYSTEM_FILES: [&str; 3] = [".ds_store", "thumbs.db", "desktop.ini"];

/// What to organize.
#[derive(Deserialize, Debug, Default, Clone)]
#[serde(deny_unknown_fields)]
pub struct PlanRequest {
    /// A folder under the root; the whole library when left out.
    #[serde(default)]
    pub path: Option<String>,
}

/// What happens to a score that doesn't stay where it is.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PlanStatus {
    Move,
    /// Moves, but its name was taken there: it gets ` (2)`…
    Clash,
    /// No artist: it stays (fix its info first).
    CannotPlace,
}

/// A companion file moving with a score.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CompanionMove {
    pub path: String,
    pub new_path: String,
}

/// One score of the plan (scores already in place are only counted).
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct PlanItem {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_path: Option<String>,
    pub status: PlanStatus,
    pub names: Names,
    pub sources: Sources,
    /// Goes to the orphan folder (its artist's only file).
    pub orphan: bool,
    /// Out of the folder organized: an orphan whose artist gained a file.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub outside_scope: bool,
    /// Its new path is longer than Windows accepts.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub long_path: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub companions: Vec<CompanionMove>,
    /// What the file was when planned: a file changed since isn't moved.
    pub stamp: String,
}

#[derive(Serialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlanCounts {
    pub moves: usize,
    pub clashes: usize,
    pub in_place: usize,
    pub cannot_place: usize,
    /// Scores listed whose artist or title is a guess.
    pub guessed: usize,
    /// Scores going to the orphan folder.
    pub orphans: usize,
    pub companions: usize,
    pub left_behind: usize,
    pub long_paths: usize,
}

/// Where the files of a folder (or of the library) go.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct OrganizePlan {
    /// The library root (new paths are under it).
    pub root: String,
    /// The folder organized.
    pub scope: String,
    pub layout: String,
    pub orphan_folder: String,
    pub move_companions: bool,
    /// The scores that move or can't be placed, by path.
    pub items: Vec<PlanItem>,
    /// Companion files that stay: their folder's scores go to different
    /// places and none has their name.
    pub left_behind: Vec<String>,
    pub counts: PlanCounts,
    /// Artists' files were counted over the whole library (the index is
    /// on); else only over the folder organized.
    pub library_counted: bool,
}

pub struct OrganizeService {
    allow_edit: bool,
    root: PathBuf,
    index: Option<Arc<LibraryIndex>>,
    musicbrainz_db: Option<Arc<MusicBrainzDb>>,
    settings: Arc<SettingsService>,
    /// Moves wait for its saves (and it for them); what the server knows
    /// of a moved file follows through it.
    metadata: Arc<MetadataService>,
    job: Arc<Job>,
}

/// The shared resources an [`OrganizeService`] works with.
pub struct OrganizeResources {
    pub allow_edit: bool,
    pub root: PathBuf,
    pub index: Option<Arc<LibraryIndex>>,
    pub musicbrainz_db: Option<Arc<MusicBrainzDb>>,
    pub settings: Arc<SettingsService>,
    pub metadata: Arc<MetadataService>,
}

impl OrganizeService {
    pub fn new(resources: OrganizeResources) -> Self {
        Self {
            allow_edit: resources.allow_edit,
            root: resources.root,
            index: resources.index,
            musicbrainz_db: resources.musicbrainz_db,
            settings: resources.settings,
            metadata: resources.metadata,
            job: Arc::new(Job::default()),
        }
    }

    fn check_editing(&self) -> Result<(), ServiceError> {
        if self.allow_edit {
            Ok(())
        } else {
            Err(ServiceError::Forbidden(EDITING_OFF.to_owned()))
        }
    }

    /// `raw` as a folder under the root; the root when left out.
    fn scope_of(&self, raw: Option<&str>) -> Result<PathBuf, ServiceError> {
        match raw.map(str::trim) {
            Some(raw) if !raw.is_empty() => {
                Ok(RootedPath::directory(&self.root, raw)?.into_path_buf())
            }
            _ => Ok(self.root.clone()),
        }
    }

    /// Start moving the scores of `request` in the background; its status
    /// (`running`). 409 while a run goes on.
    pub async fn apply(&self, request: ApplyRequest) -> Result<ApplyStatus, ServiceError> {
        self.check_editing()?;
        let refuse = |detail: String| ServiceError::Invalid {
            title: "Nothing to move".to_owned(),
            detail,
        };
        if request.moves.is_empty() {
            return Err(refuse("No file was chosen.".to_owned()));
        }
        if request.moves.len() > MAX_MOVES {
            return Err(refuse(format!("At most {MAX_MOVES} files move at once.")));
        }
        let scope = self.scope_of(request.path.as_deref())?;
        if !self.job.try_start(request.moves.len()) {
            return Err(ServiceError::Conflict(
                "Files are being moved: wait for the end, or cancel.".to_owned(),
            ));
        }
        let run = Run {
            root: self.root.clone(),
            scope,
            metadata: Arc::clone(&self.metadata),
            job: Arc::clone(&self.job),
        };
        tokio::spawn(run.go(request.moves));
        Ok(self.job.snapshot())
    }

    /// Where the run is at, or what the last one did.
    pub fn status(&self) -> Result<ApplyStatus, ServiceError> {
        self.check_editing()?;
        Ok(self.job.snapshot())
    }

    /// Stop the run after the file it is moving.
    pub fn cancel(&self) -> Result<ApplyStatus, ServiceError> {
        self.check_editing()?;
        self.job.cancel();
        Ok(self.job.snapshot())
    }

    /// Where every score of `request.path` (or of the library) would go.
    pub async fn plan(&self, request: PlanRequest) -> Result<OrganizePlan, ServiceError> {
        self.check_editing()?;
        let root = self.root.clone();
        let scope = self.scope_of(request.path.as_deref())?;
        let settings = self.settings.organize().await;
        let index = self.index.clone();
        let musicbrainz_db = self.musicbrainz_db.clone();
        blocking(move || {
            let lookups = Lookups {
                index: index.as_deref(),
                musicbrainz: musicbrainz_db.as_deref(),
            };
            build_plan(&root, &scope, &settings, &lookups)
        })
        .await
    }
}

/// One run of moves, in the background.
struct Run {
    root: PathBuf,
    scope: PathBuf,
    metadata: Arc<MetadataService>,
    job: Arc<Job>,
}

impl Run {
    async fn go(self, moves: Vec<MoveRequest>) {
        let mut result = ApplyResult::default();
        let mut left = BTreeSet::new();
        for request in moves {
            if self.job.cancelled() {
                result.cancelled = true;
                break;
            }
            self.job.moving(&request.path);
            let lock = self.metadata.edit_lock().await;
            let (root, asked) = (self.root.clone(), request.clone());
            let mut moved = blocking(move || Ok(move_score(&root, &asked)))
                .await
                .unwrap_or_else(|err| {
                    Err(NotMoved {
                        path: request.path.clone(),
                        kind: NotMovedKind::Io,
                        detail: err.to_string(),
                    })
                });
            if let Ok(file) = &mut moved
                && file.path != file.new_path
            {
                let (old, new) = (PathBuf::from(&file.path), PathBuf::from(&file.new_path));
                let warnings = self.metadata.follow_move(old, new).await;
                file.warnings.extend(warnings);
            }
            drop(lock);
            match moved {
                Ok(file) => {
                    let folders = std::iter::once(&file.path)
                        .chain(file.companions.iter().map(|companion| &companion.path));
                    for path in folders {
                        if let Some(folder) = Path::new(path).parent() {
                            left.insert(folder.to_path_buf());
                        }
                    }
                    result.moved.push(file);
                }
                Err(not_moved) => result.not_moved.push(not_moved),
            }
            self.job.progress(&result);
        }
        let (scope, root) = (self.scope.clone(), self.root.clone());
        let cleaned = blocking(move || Ok(remove_emptied(&left, &scope, &root))).await;
        if let Ok((removed, kept)) = cleaned {
            result.removed_folders = removed;
            result.kept_folders = kept;
        }
        self.job.finish(result);
    }
}

/// Where names and counts come from.
struct Lookups<'a> {
    index: Option<&'a LibraryIndex>,
    musicbrainz: Option<&'a MusicBrainzDb>,
}

/// The files of one folder of the scope.
#[derive(Default)]
struct FolderFiles {
    scores: Vec<Candidate>,
    /// Everything else (companion files), hidden files left out.
    others: Vec<PathBuf>,
}

/// A score of the library as the index knows it.
struct IndexedFile {
    size: i64,
    mtime: i64,
    known: Known,
}

/// A score and the names it is sorted by.
struct Score {
    candidate: Candidate,
    names: Names,
    sources: Sources,
    outside_scope: bool,
}

/// Where a score goes.
struct Placed {
    score: Score,
    /// `None`: it can't be placed (it stays).
    target: Option<PathBuf>,
    /// Its name was taken there.
    numbered: bool,
    orphan: bool,
    companions: Vec<CompanionMove>,
}

impl Placed {
    fn path(&self) -> &Path {
        &self.score.candidate.path
    }

    fn moves(&self) -> bool {
        self.target
            .as_deref()
            .is_some_and(|target| target != self.path())
    }

    /// The folder it ends in, and its artist when that is the orphan
    /// folder (two orphans share a folder, not a destination).
    fn destination(&self) -> (PathBuf, Option<String>) {
        let end = self.target.as_deref().unwrap_or(self.path());
        let folder = end.parent().map(Path::to_path_buf).unwrap_or_default();
        let artist = self
            .orphan
            .then(|| {
                self.score
                    .names
                    .artist
                    .as_deref()
                    .and_then(artist_group_key)
            })
            .flatten();
        (folder, artist)
    }
}

fn build_plan(
    root: &Path,
    scope: &Path,
    settings: &OrganizeSettings,
    lookups: &Lookups<'_>,
) -> Result<OrganizePlan, ServiceError> {
    let layout = Layout::parse(&settings.layout).unwrap_or_else(|_| Layout::default_layout());
    let folders = scan(scope)?;
    let organized = folders
        .values()
        .flat_map(|files| files.scores.iter().cloned())
        .map(|candidate| (candidate, None))
        .collect();
    let (mut placed, mut planner) = place_all(root, settings, &layout, lookups, organized)?;
    let left_behind = if settings.move_companions {
        planner.companions(&folders, &mut placed)
    } else {
        Vec::new()
    };
    Ok(summarize(
        root,
        scope,
        settings,
        placed,
        left_behind,
        lookups.index.is_some(),
    ))
}

/// Where Edit info's "Move to its place in the layout" puts a file (16.4).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PlacedFile {
    /// `None`: it can't be placed (no artist): it stays.
    pub target: Option<PathBuf>,
    /// Files next to it named like it (`One.pdf` by `One.gp5`): they follow.
    pub companions: Vec<CompanionMove>,
    /// Its artist's file waiting in the orphan folder: it leaves it too.
    pub siblings: Vec<MoveRequest>,
}

/// Where each of `files` (with the names it will hold) goes in the layout,
/// placed as the organizer does (MusicBrainz names first, the library
/// counted): its same-name companions and its artist's orphans follow.
pub(crate) fn place_files(
    root: &Path,
    settings: &OrganizeSettings,
    index: Option<&LibraryIndex>,
    musicbrainz: Option<&MusicBrainzDb>,
    files: Vec<(PathBuf, Known)>,
) -> Result<HashMap<PathBuf, PlacedFile>, ServiceError> {
    let layout = Layout::parse(&settings.layout).unwrap_or_else(|_| Layout::default_layout());
    let lookups = Lookups { index, musicbrainz };
    let organized = files
        .into_iter()
        .filter_map(|(path, own)| Some((Candidate::stat(&path).ok()?, Some(own))))
        .collect();
    let (placed, mut planner) = place_all(root, settings, &layout, &lookups, organized)?;
    let artist_of = |entry: &Placed| {
        entry
            .score
            .names
            .artist
            .as_deref()
            .and_then(artist_group_key)
    };

    let mut result: HashMap<PathBuf, PlacedFile> = HashMap::new();
    let mut by_artist: HashMap<String, PathBuf> = HashMap::new();
    let mut leaving = Vec::new();
    for entry in placed {
        if entry.score.outside_scope {
            leaving.push(entry);
            continue;
        }
        let path = entry.path().to_path_buf();
        if let Some(key) = artist_of(&entry) {
            by_artist.entry(key).or_insert_with(|| path.clone());
        }
        let companions = planner.same_name_companions(&entry);
        let file = PlacedFile {
            target: entry.target,
            companions,
            siblings: Vec::new(),
        };
        result.insert(path, file);
    }
    for entry in leaving {
        let (Some(target), Some(owner)) = (
            entry.target.clone(),
            artist_of(&entry).and_then(|key| by_artist.get(&key)),
        ) else {
            continue;
        };
        if !entry.moves() {
            continue;
        }
        let sibling = MoveRequest {
            path: entry.path().to_string_lossy().into_owned(),
            new_path: target.to_string_lossy().into_owned(),
            stamp: stamp_of(&entry.score.candidate),
            companions: planner.same_name_companions(&entry),
        };
        if let Some(file) = result.get_mut(owner) {
            file.siblings.push(sibling);
        }
    }
    Ok(result)
}

/// Name and place the scores `organized` (with their own names when the
/// caller knows them, else read) over the library: an artist's files are
/// counted with the index's other rows, an orphan elsewhere whose artist
/// gains a file is placed too (`outside_scope`).
fn place_all<'a>(
    root: &'a Path,
    settings: &'a OrganizeSettings,
    layout: &'a Layout,
    lookups: &Lookups<'_>,
    organized: Vec<(Candidate, Option<Known>)>,
) -> Result<(Vec<Placed>, Planner<'a>), ServiceError> {
    let indexed = match lookups.index {
        Some(index) => indexed_files(index, root)?,
        None => HashMap::new(),
    };
    let in_scope: HashSet<&Path> = organized
        .iter()
        .map(|(candidate, _)| candidate.path.as_path())
        .collect();
    let mut asked: Vec<&str> = indexed.keys().map(String::as_str).collect();
    asked.extend(in_scope.iter().filter_map(|path| path.to_str()));
    let matches = match lookups.musicbrainz {
        Some(db) => sure_matches(db, &asked)?,
        None => HashMap::new(),
    };
    let musicbrainz_of = |path: &Path| {
        path.to_str()
            .and_then(|key| matches.get(key))
            .map(|details| {
                let known = Known::new(
                    details.artist.clone(),
                    details.album.clone(),
                    details.title.clone(),
                );
                (known, details.year)
            })
    };

    // The scores organized, with the names they go by.
    let guessing = Guessing {
        root,
        orphan_folder: &settings.orphan_folder,
    };
    let mut scores = Vec::new();
    for (candidate, own) in &organized {
        let own = own.clone().unwrap_or_else(|| {
            own_names(
                candidate,
                candidate.path.to_str().and_then(|key| indexed.get(key)),
            )
        });
        let musicbrainz = musicbrainz_of(&candidate.path);
        let (names, sources) = resolve(
            &candidate.path,
            musicbrainz.as_ref().map(|(known, year)| (known, *year)),
            &own,
            Some(&guessing),
        );
        scores.push(Score {
            candidate: candidate.clone(),
            names,
            sources,
            outside_scope: false,
        });
    }
    // The rest of the library, as the index and MusicBrainz name it.
    let outside: Vec<(PathBuf, Names)> = indexed
        .iter()
        .map(|(path, file)| (PathBuf::from(path), file))
        .filter(|(path, _)| !in_scope.contains(path.as_path()))
        .map(|(path, file)| {
            let musicbrainz = musicbrainz_of(&path);
            let (names, _) = resolve(
                &path,
                musicbrainz.as_ref().map(|(known, year)| (known, *year)),
                &file.known,
                None,
            );
            (path, names)
        })
        .collect();

    // Files per artist, over the library.
    let mut per_artist: HashMap<String, usize> = HashMap::new();
    let artists = scores
        .iter()
        .map(|score| &score.names)
        .chain(outside.iter().map(|(_, names)| names));
    for names in artists {
        if let Some(key) = names.artist.as_deref().and_then(artist_group_key) {
            *per_artist.entry(key).or_default() += 1;
        }
    }
    let is_orphan = |names: &Names| {
        layout.has_orphans()
            && names
                .artist
                .as_deref()
                .and_then(artist_group_key)
                .is_some_and(|key| per_artist.get(&key) == Some(&1))
    };

    let mut planner = Planner {
        root,
        layout,
        orphan_folder: &settings.orphan_folder,
        folders: Folders::default(),
        taken: HashSet::new(),
    };
    let mut placed: Vec<Placed> = Vec::with_capacity(scores.len());
    let mut gaining: HashSet<String> = HashSet::new();
    for score in scores {
        // Its artist's folder holding other scores already (not all in the
        // index): not an orphan.
        let orphan = is_orphan(&score.names) && !planner.artist_folder_has_others(&score);
        if !orphan && let Some(key) = score.names.artist.as_deref().and_then(artist_group_key) {
            gaining.insert(key);
        }
        placed.push(planner.place(score, orphan));
    }
    // Orphans elsewhere whose artist has files here now: out of the orphan
    // folder too.
    if layout.has_orphans() {
        let orphan_key = fold(&settings.orphan_folder);
        let mut leaving: Vec<(PathBuf, Names)> = outside
            .into_iter()
            .filter(|(path, names)| {
                let in_orphan_folder = path
                    .parent()
                    .and_then(Path::file_name)
                    .is_some_and(|name| fold(&name.to_string_lossy()) == orphan_key);
                in_orphan_folder
                    && names
                        .artist
                        .as_deref()
                        .and_then(artist_group_key)
                        .is_some_and(|key| gaining.contains(&key))
            })
            .collect();
        leaving.sort_by(|left, right| left.0.cmp(&right.0));
        for (path, names) in leaving {
            let Ok(candidate) = Candidate::stat(&path) else {
                continue;
            };
            let score = Score {
                candidate,
                names,
                sources: Sources::default(),
                outside_scope: true,
            };
            placed.push(planner.place(score, false));
        }
    }
    Ok((placed, planner))
}

/// The plan as sent: the scores that move or can't be placed, and counts.
fn summarize(
    root: &Path,
    scope: &Path,
    settings: &OrganizeSettings,
    mut placed: Vec<Placed>,
    left_behind: Vec<PathBuf>,
    library_counted: bool,
) -> OrganizePlan {
    placed.sort_by(|left, right| left.path().cmp(right.path()));
    let mut counts = PlanCounts {
        left_behind: left_behind.len(),
        ..PlanCounts::default()
    };
    let mut items = Vec::new();
    for entry in placed {
        let status = match &entry.target {
            None => PlanStatus::CannotPlace,
            Some(target) if target == entry.path() => {
                counts.in_place += 1;
                continue;
            }
            Some(_) if entry.numbered => PlanStatus::Clash,
            Some(_) => PlanStatus::Move,
        };
        let new_path = entry
            .target
            .as_ref()
            .map(|target| target.to_string_lossy().into_owned());
        let long_path = new_path
            .as_ref()
            .is_some_and(|path| path.chars().count() > MAX_PATH_CHARS);
        match status {
            PlanStatus::Move => counts.moves += 1,
            PlanStatus::Clash => counts.clashes += 1,
            PlanStatus::CannotPlace => counts.cannot_place += 1,
        }
        counts.guessed += usize::from(entry.score.sources.guessed());
        counts.orphans += usize::from(entry.orphan && status != PlanStatus::CannotPlace);
        counts.companions += entry.companions.len();
        counts.long_paths += usize::from(long_path);
        items.push(PlanItem {
            path: entry.path().to_string_lossy().into_owned(),
            new_path,
            status,
            names: entry.score.names,
            sources: entry.score.sources,
            orphan: entry.orphan,
            outside_scope: entry.score.outside_scope,
            long_path,
            companions: entry.companions,
            stamp: stamp_of(&entry.score.candidate),
        });
    }
    OrganizePlan {
        root: root.to_string_lossy().into_owned(),
        scope: scope.to_string_lossy().into_owned(),
        layout: settings.layout.clone(),
        orphan_folder: settings.orphan_folder.clone(),
        move_companions: settings.move_companions,
        items,
        left_behind: left_behind
            .into_iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect(),
        counts,
        library_counted,
    }
}

/// Every folder under `scope` holding scores, with its files (hidden
/// entries skipped, symlinked folders not entered, like the index walk).
fn scan(scope: &Path) -> Result<BTreeMap<PathBuf, FolderFiles>, ServiceError> {
    let mut found: BTreeMap<PathBuf, FolderFiles> = BTreeMap::new();
    let mut stack = vec![scope.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(source) if dir == scope => {
                return Err(ServiceError::Read { path: dir, source });
            }
            Err(_) => continue,
        };
        let mut files = FolderFiles::default();
        for entry in entries.flatten() {
            let path = entry.path();
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            if hidden || path.to_str().is_none() {
                continue;
            }
            if path.is_dir() {
                if !path.is_symlink() {
                    stack.push(path);
                }
            } else if is_score_file(&path) {
                if let Ok(candidate) = Candidate::stat(&path) {
                    files.scores.push(candidate);
                }
            } else if path.is_file() {
                files.others.push(path);
            }
        }
        if !files.scores.is_empty() {
            files
                .scores
                .sort_by(|left, right| left.path.cmp(&right.path));
            files.others.sort();
            found.insert(dir, files);
        }
    }
    Ok(found)
}

/// The index's scores under `root`, by path.
fn indexed_files(
    index: &LibraryIndex,
    root: &Path,
) -> Result<HashMap<String, IndexedFile>, IndexError> {
    let conn = index.connect()?;
    let (lower, upper) = root_range(root);
    let mut statement = conn.prepare(
        "SELECT path, size, mtime, title, artist, album FROM files
         WHERE path >= ?1 AND path < ?2",
    )?;
    let rows = statement.query_map([&lower, &upper], |row| {
        Ok((
            row.get::<_, String>(0)?,
            IndexedFile {
                size: row.get(1)?,
                mtime: row.get(2)?,
                known: Known::new(row.get(4)?, row.get(5)?, row.get(3)?),
            },
        ))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The sure MusicBrainz matches of `paths`.
fn sure_matches(
    db: &MusicBrainzDb,
    paths: &[&str],
) -> Result<HashMap<String, MatchDetails>, MusicBrainzError> {
    let conn = db.connect()?;
    Ok(match_details(&conn, "main", paths)?)
}

/// A score's own names: the index's when the file is as indexed, else read
/// from the file (formats the patchers know).
fn own_names(candidate: &Candidate, indexed: Option<&IndexedFile>) -> Known {
    if let Some(file) = indexed
        && i64::try_from(candidate.size).ok() == Some(file.size)
        && file.mtime == candidate.mtime
    {
        return file.known.clone();
    }
    file_values(&candidate.path)
        .map(|values| {
            let get = |field| values.get(&field).cloned();
            Known::new(
                get(MetadataField::Artist),
                get(MetadataField::Album),
                get(MetadataField::Title),
            )
        })
        .unwrap_or_default()
}

/// Folder names chosen so far, under each parent: an existing folder whose
/// name differs only in case or accents (as artist names, for the artist
/// folder: "The Beatles" and "Beatles") is reused, and so is the first
/// spelling planned.
#[derive(Default)]
struct Folders {
    /// (parent, artist level, key) → name.
    chosen: HashMap<(PathBuf, bool, String), String>,
    listed: HashSet<(PathBuf, bool)>,
}

impl Folders {
    fn resolve(&mut self, root: &Path, placement: &Placement) -> PathBuf {
        let mut path = root.to_path_buf();
        for (level, name) in placement.folders.iter().enumerate() {
            let artist = placement.artist_level == Some(level);
            self.list(&path, artist);
            let key = folder_key(name, artist);
            let chosen = self
                .chosen
                .entry((path.clone(), artist, key))
                .or_insert_with(|| name.clone())
                .clone();
            path.push(chosen);
        }
        path
    }

    fn list(&mut self, parent: &Path, artist: bool) {
        if !self.listed.insert((parent.to_path_buf(), artist)) {
            return;
        }
        let Ok(entries) = std::fs::read_dir(parent) else {
            return;
        };
        let mut names: Vec<String> = entries
            .flatten()
            .filter(|entry| entry.path().is_dir())
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| !name.starts_with('.'))
            .collect();
        names.sort();
        for name in names {
            let key = folder_key(&name, artist);
            self.chosen
                .entry((parent.to_path_buf(), artist, key))
                .or_insert(name);
        }
    }
}

fn folder_key(name: &str, artist: bool) -> String {
    let plain = fold(name).split_whitespace().collect::<Vec<_>>().join(" ");
    if artist {
        artist_group_key(name).unwrap_or(plain)
    } else {
        plain
    }
}

fn extension_of(path: &Path) -> String {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| format!(".{extension}"))
        .unwrap_or_default()
}

fn stem_of(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Places scores one after the other: the names given are taken.
struct Planner<'a> {
    root: &'a Path,
    layout: &'a Layout,
    orphan_folder: &'a str,
    folders: Folders,
    /// New paths given so far.
    taken: HashSet<PathBuf>,
}

impl Planner<'_> {
    /// Where the layout puts `score` (in the orphan folder or not).
    fn placement(&self, score: &Score, orphan: bool) -> Option<Placement> {
        let path = &score.candidate.path;
        let format = extension_of(path).trim_start_matches('.').to_lowercase();
        let stem = stem_of(path);
        let values = LayoutValues {
            artist: score.names.artist.as_deref(),
            album: score.names.album.as_deref(),
            title: score.names.title.as_deref(),
            year: score.names.year,
            format: &format,
            stem: &stem,
        };
        self.layout
            .place(&values, orphan.then_some(self.orphan_folder))
    }

    /// The folder the layout gives `score`'s artist holds another score.
    fn artist_folder_has_others(&mut self, score: &Score) -> bool {
        let Some(placement) = self.placement(score, false) else {
            return false;
        };
        let folder = self.folders.resolve(self.root, &placement);
        let Ok(entries) = std::fs::read_dir(&folder) else {
            return false;
        };
        entries.flatten().any(|entry| {
            let path = entry.path();
            path != score.candidate.path && is_score_file(&path) && path.is_file()
        })
    }

    fn place(&mut self, score: Score, orphan: bool) -> Placed {
        let path = score.candidate.path.clone();
        let extension = extension_of(&path);
        let Some(placement) = self.placement(&score, orphan) else {
            return Placed {
                score,
                target: None,
                numbered: false,
                orphan,
                companions: Vec::new(),
            };
        };
        let folder = self.folders.resolve(self.root, &placement);
        let target = free_path_in(&folder, &placement.stem, &extension, &path, &self.taken);
        let wanted = format!("{}{extension}", placement.stem);
        let numbered = target
            .file_name()
            .is_some_and(|name| name.to_string_lossy() != wanted);
        if target != path {
            self.taken.insert(target.clone());
        }
        Placed {
            score,
            target: Some(target),
            numbered,
            orphan,
            companions: Vec::new(),
        }
    }

    /// The companion files of each folder: one named like a score follows
    /// it (renamed like it); the others go where all the folder's scores go
    /// (an orphan's with its artist in front) — or stay, listed, when the
    /// scores go to different places. Returns those left behind.
    fn companions(
        &mut self,
        folders: &BTreeMap<PathBuf, FolderFiles>,
        placed: &mut [Placed],
    ) -> Vec<PathBuf> {
        let by_path: HashMap<PathBuf, usize> = placed
            .iter()
            .enumerate()
            .map(|(at, entry)| (entry.path().to_path_buf(), at))
            .collect();
        let mut left_behind = Vec::new();
        for (folder, files) in folders {
            let members: Vec<usize> = files
                .scores
                .iter()
                .filter_map(|score| by_path.get(&score.path).copied())
                .collect();
            let score_names: HashSet<String> = files
                .scores
                .iter()
                .filter_map(|score| score.path.file_name())
                .map(|name| name.to_string_lossy().into_owned())
                .collect();
            let by_stem: HashMap<String, usize> = members
                .iter()
                .map(|&at| (fold(&stem_of(placed[at].path())), at))
                .collect();
            let destinations: HashSet<(PathBuf, Option<String>)> =
                members.iter().map(|&at| placed[at].destination()).collect();
            let first_mover = members.iter().copied().find(|&at| placed[at].moves());

            for other in &files.others {
                let name = other
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let backup_of_score = name
                    .strip_suffix(".bak")
                    .is_some_and(|score| score_names.contains(score));
                if backup_of_score || SYSTEM_FILES.contains(&name.to_lowercase().as_str()) {
                    continue;
                }
                let extension = extension_of(other);
                // Named like a score: it follows that score.
                if let Some(&at) = by_stem.get(&fold(&stem_of(other))) {
                    if placed[at].moves()
                        && let Some(target) = placed[at].target.clone()
                    {
                        let into = target.parent().map(Path::to_path_buf).unwrap_or_default();
                        let new =
                            free_path_in(&into, &stem_of(&target), &extension, other, &self.taken);
                        self.add_companion(&mut placed[at], other, new);
                    }
                    continue;
                }
                if destinations.len() > 1 {
                    left_behind.push(other.clone());
                    continue;
                }
                let (Some(at), Some((into, orphan_artist))) =
                    (first_mover, destinations.iter().next())
                else {
                    continue;
                };
                if into == folder {
                    continue;
                }
                let mut stem = stem_of(other);
                if orphan_artist.is_some()
                    && let Some(artist) = placed[at].score.names.artist.as_deref()
                {
                    let prefix = format!("{artist} - ");
                    if !fold(&stem).starts_with(&fold(&prefix)) {
                        stem = clean(&format!("{prefix}{stem}"));
                    }
                }
                let new = free_path_in(into, &stem, &extension, other, &self.taken);
                self.add_companion(&mut placed[at], other, new);
            }
        }
        left_behind
    }

    /// The files next to a score that moves named like it (`One.pdf`,
    /// `one.txt` by `One.gp5`), each to its new folder renamed like it.
    fn same_name_companions(&mut self, score: &Placed) -> Vec<CompanionMove> {
        let (Some(target), Some(folder)) = (score.target.as_deref(), score.path().parent()) else {
            return Vec::new();
        };
        if !score.moves() {
            return Vec::new();
        }
        let wanted = fold(&stem_of(score.path()));
        let Ok(entries) = std::fs::read_dir(folder) else {
            return Vec::new();
        };
        let mut others: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                !name.starts_with('.')
                    && !SYSTEM_FILES.contains(&name.as_str())
                    && path.is_file()
                    && !is_score_file(path)
                    && fold(&stem_of(path)) == wanted
            })
            .collect();
        others.sort();
        let into = target.parent().map(Path::to_path_buf).unwrap_or_default();
        let mut moves = Vec::new();
        for other in others {
            let new = free_path_in(
                &into,
                &stem_of(target),
                &extension_of(&other),
                &other,
                &self.taken,
            );
            if new == other {
                continue;
            }
            self.taken.insert(new.clone());
            moves.push(CompanionMove {
                path: other.to_string_lossy().into_owned(),
                new_path: new.to_string_lossy().into_owned(),
            });
        }
        moves
    }

    fn add_companion(&mut self, score: &mut Placed, from: &Path, to: PathBuf) {
        if to == from {
            return;
        }
        self.taken.insert(to.clone());
        score.companions.push(CompanionMove {
            path: from.to_string_lossy().into_owned(),
            new_path: to.to_string_lossy().into_owned(),
        });
    }
}

#[cfg(test)]
mod tests;
