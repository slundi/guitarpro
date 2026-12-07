//! Moving the files of a plan (Roadmap-web 16.3), in the background, one
//! file at a time (between metadata saves: one change to files at a time),
//! cancellable between files.
//!
//! Each score: under the root and as planned (its stamp: a file changed
//! since is skipped) → its new folder made → moved (a rename; across disks,
//! a copy checked then the original removed) under the planned name, or the
//! next free one (` (2)`) when a file appeared there meanwhile → its `.bak`
//! and companions follow → what the server knows of it follows (index row,
//! favorites, recents, licks, setups, MusicBrainz match, open sessions).
//! Then the folders the run emptied are removed (not the folder organized,
//! never the root); a folder left with only system files stays (listed).

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use super::{CompanionMove, SYSTEM_FILES, extension_of, stem_of};
use crate::service::index::walk::Candidate;
use crate::service::metadata::rename::{free_path_in, same_file};
use crate::service::metadata::stamp_of;
use crate::service::metadata::write::backup_path;
use crate::service::paths::RootedPath;
use crate::service::score_file::is_score_file;

/// Most scores one run moves.
pub const MAX_MOVES: usize = 50_000;

/// The scores to move (from a plan, as the user left them ticked).
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct ApplyRequest {
    /// The folder organized (emptied folders are removed up to it); the
    /// library when left out.
    #[serde(default)]
    pub path: Option<String>,
    pub moves: Vec<MoveRequest>,
}

/// One score of the plan: where it goes, what it was, its companions.
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MoveRequest {
    pub path: String,
    pub new_path: String,
    /// The plan's stamp: a file changed since isn't moved.
    pub stamp: String,
    #[serde(default)]
    pub companions: Vec<CompanionMove>,
}

/// A score moved.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct MovedFile {
    pub path: String,
    pub new_path: String,
    /// Its planned name was taken meanwhile: it got the next free one.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub renamed: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub companions: Vec<CompanionMove>,
    /// Moved, but something didn't follow (a companion, the index…).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// Why a score wasn't moved.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NotMovedKind {
    /// Changed on disk since the plan (skipped).
    Changed,
    /// Gone, or not a score under the root.
    Missing,
    /// A new path the server refuses (outside the root, another
    /// extension…).
    Invalid,
    /// The disk refused.
    Io,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct NotMoved {
    pub path: String,
    pub kind: NotMovedKind,
    pub detail: String,
}

/// What a run did.
#[derive(Serialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ApplyResult {
    pub moved: Vec<MovedFile>,
    pub not_moved: Vec<NotMoved>,
    /// Folders the run emptied, removed.
    pub removed_folders: Vec<String>,
    /// Folders left with only system files (`.DS_Store`…): kept.
    pub kept_folders: Vec<String>,
    /// Stopped before the end.
    pub cancelled: bool,
}

/// Where the run is at; its result once it ended (until the next run).
#[derive(Serialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ApplyStatus {
    pub running: bool,
    /// Scores handled so far.
    pub done: usize,
    pub total: usize,
    pub moved: usize,
    pub not_moved: usize,
    /// The score being moved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<ApplyResult>,
}

/// The one run of the server: its status, and whether it was asked to stop.
#[derive(Default)]
pub struct Job {
    status: Mutex<ApplyStatus>,
    cancel: AtomicBool,
}

impl Job {
    fn with<T>(&self, change: impl FnOnce(&mut ApplyStatus) -> T) -> T {
        let mut status = self.status.lock().unwrap_or_else(PoisonError::into_inner);
        change(&mut status)
    }

    /// Start a run of `total` scores; `false` when one is going.
    pub fn try_start(&self, total: usize) -> bool {
        self.with(|status| {
            if status.running {
                return false;
            }
            *status = ApplyStatus {
                running: true,
                total,
                ..ApplyStatus::default()
            };
            self.cancel.store(false, Ordering::SeqCst);
            true
        })
    }

    pub fn snapshot(&self) -> ApplyStatus {
        self.with(|status| status.clone())
    }

    /// Ask the run to stop after the score it is moving.
    pub fn cancel(&self) {
        if self.with(|status| status.running) {
            self.cancel.store(true, Ordering::SeqCst);
        }
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    pub fn moving(&self, path: &str) {
        self.with(|status| status.current = Some(path.to_owned()));
    }

    pub fn progress(&self, result: &ApplyResult) {
        self.with(|status| {
            status.done = result.moved.len() + result.not_moved.len();
            status.moved = result.moved.len();
            status.not_moved = result.not_moved.len();
        });
    }

    pub fn finish(&self, result: ApplyResult) {
        self.with(|status| {
            status.running = false;
            status.current = None;
            status.done = result.moved.len() + result.not_moved.len();
            status.moved = result.moved.len();
            status.not_moved = result.not_moved.len();
            status.result = Some(result);
        });
    }
}

/// Move one score (and its backup and companions) as `request` says.
pub fn move_score(root: &Path, request: &MoveRequest) -> Result<MovedFile, NotMoved> {
    let refuse = |kind, detail: String| NotMoved {
        path: request.path.clone(),
        kind,
        detail,
    };
    let source = RootedPath::score_file(root, &request.path)
        .map_err(|err| refuse(NotMovedKind::Missing, err.to_string()))?
        .into_path_buf();
    let candidate =
        Candidate::stat(&source).map_err(|err| refuse(NotMovedKind::Io, err.to_string()))?;
    if stamp_of(&candidate) != request.stamp {
        return Err(refuse(
            NotMovedKind::Changed,
            "changed on disk since the plan: plan again".to_owned(),
        ));
    }
    let planned = checked_target(root, &source, &request.new_path)
        .map_err(|detail| refuse(NotMovedKind::Invalid, detail))?;
    make_folder(root, &planned).map_err(|detail| refuse(NotMovedKind::Io, detail))?;
    let target = free_target(&source, &planned);
    if target != source {
        move_file(&source, &target).map_err(|err| refuse(NotMovedKind::Io, err.to_string()))?;
    }

    let mut warnings = Vec::new();
    let (old_backup, new_backup) = (backup_path(&source), backup_path(&target));
    if target != source
        && old_backup.is_file()
        && !new_backup.exists()
        && let Err(err) = move_file(&old_backup, &new_backup)
    {
        warnings.push(format!("Its backup didn't follow: {err}"));
    }
    let mut companions = Vec::new();
    for companion in &request.companions {
        let companion = &renamed_with(companion, &planned, &target);
        match move_companion(root, companion) {
            Ok(moved) => companions.push(moved),
            Err(detail) => warnings.push(format!("{} didn't follow: {detail}", companion.path)),
        }
    }
    Ok(MovedFile {
        path: request.path.clone(),
        new_path: target.to_string_lossy().into_owned(),
        renamed: target != planned,
        companions,
        warnings,
    })
}

/// A companion planned under its score's name (`One.pdf` by `One.gp5`)
/// keeps matching it when the score got another name (`One (2).pdf`).
fn renamed_with(companion: &CompanionMove, planned: &Path, target: &Path) -> CompanionMove {
    let wanted = Path::new(&companion.new_path);
    if target == planned
        || wanted.parent() != planned.parent()
        || stem_of(wanted) != stem_of(planned)
    {
        return companion.clone();
    }
    let name = format!("{}{}", stem_of(target), extension_of(wanted));
    CompanionMove {
        path: companion.path.clone(),
        new_path: wanted.with_file_name(name).to_string_lossy().into_owned(),
    }
}

pub(crate) fn move_companion(
    root: &Path,
    companion: &CompanionMove,
) -> Result<CompanionMove, String> {
    let source = RootedPath::resolve(root, &companion.path)
        .map_err(|err| err.to_string())?
        .into_path_buf();
    if !source.is_file() || is_score_file(&source) {
        return Err("not a companion file".to_owned());
    }
    let planned = checked_target(root, &source, &companion.new_path)?;
    make_folder(root, &planned)?;
    let target = free_target(&source, &planned);
    if target != source {
        move_file(&source, &target).map_err(|err| err.to_string())?;
    }
    Ok(CompanionMove {
        path: companion.path.clone(),
        new_path: target.to_string_lossy().into_owned(),
    })
}

/// `raw` as a new path for `source`: absolute, under the root (not the root
/// itself), no `.` or `..`, not hidden, with `source`'s extension.
fn checked_target(root: &Path, source: &Path, raw: &str) -> Result<PathBuf, String> {
    let path = Path::new(raw);
    let plain = path
        .components()
        .all(|component| !matches!(component, Component::ParentDir | Component::CurDir));
    if !path.is_absolute() || !plain || !path.starts_with(root) || path == root {
        return Err(format!("{raw} isn't a path under the library"));
    }
    let hidden = path
        .file_name()
        .is_none_or(|name| name.to_string_lossy().starts_with('.'));
    if hidden {
        return Err(format!("{raw} isn't a file name it can take"));
    }
    if !extension_of(path).eq_ignore_ascii_case(&extension_of(source)) {
        return Err(format!("{raw} has another extension"));
    }
    Ok(path.to_path_buf())
}

/// Make the folder `target` goes in, and check it is under the root once
/// made (a symlinked folder could lead elsewhere).
pub(crate) fn make_folder(root: &Path, target: &Path) -> Result<(), String> {
    let folder = target.parent().ok_or("no folder")?;
    fs::create_dir_all(folder).map_err(|err| format!("{}: {err}", folder.display()))?;
    let real = folder
        .canonicalize()
        .map_err(|err| format!("{}: {err}", folder.display()))?;
    if !real.starts_with(root) {
        return Err(format!("{} leads out of the library", folder.display()));
    }
    Ok(())
}

/// `planned`, or the next free name there when another file took it.
fn free_target(source: &Path, planned: &Path) -> PathBuf {
    if !planned.exists() || same_file(source, planned) {
        return planned.to_path_buf();
    }
    let folder = planned.parent().unwrap_or(planned);
    let stem = stem_of(planned);
    free_path_in(
        folder,
        without_number(&stem),
        &extension_of(planned),
        source,
        &HashSet::new(),
    )
}

/// "One (2)" → "One": the free name is counted again from the plain one.
fn without_number(stem: &str) -> &str {
    if let Some(open) = stem.rfind(" (")
        && let Some(number) = stem[open + 2..].strip_suffix(')')
        && !number.is_empty()
        && number.bytes().all(|byte| byte.is_ascii_digit())
    {
        return &stem[..open];
    }
    stem
}

/// Move `from` to `to`, never over another file: a rename, or (across
/// disks) a copy checked, then the original removed.
pub fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    if to.exists() && !same_file(from, to) {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} exists", to.display()),
        ));
    }
    match fs::rename(from, to) {
        Err(err) if err.kind() == io::ErrorKind::CrossesDevices => copy_then_remove(from, to),
        other => other,
    }
}

/// The copy for a move across disks: written to a hidden file next to `to`,
/// flushed, its size checked, renamed to `to`; then `from` is removed (or,
/// when it can't be, the copy is, so the file isn't left twice).
fn copy_then_remove(from: &Path, to: &Path) -> io::Result<()> {
    let folder = to.parent().unwrap_or_else(|| Path::new("."));
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let temporary = folder.join(format!(".{name}.{}.tmp", uuid::Uuid::new_v4().simple()));
    let copied = (|| {
        let size = fs::copy(from, &temporary)?;
        fs::File::open(&temporary)?.sync_all()?;
        if size != fs::metadata(from)?.len() {
            return Err(io::Error::other("the copy's size differs"));
        }
        fs::rename(&temporary, to)
    })();
    if let Err(err) = copied {
        let _ = fs::remove_file(&temporary);
        return Err(err);
    }
    if let Err(err) = fs::remove_file(from) {
        let _ = fs::remove_file(to);
        return Err(err);
    }
    Ok(())
}

/// What a folder holds.
#[derive(Debug, PartialEq, Eq)]
enum Holds {
    Nothing,
    OnlySystemFiles,
    Files,
}

fn holds(folder: &Path) -> io::Result<Holds> {
    let mut found = Holds::Nothing;
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if entry.path().is_file() && SYSTEM_FILES.contains(&name.as_str()) {
            found = Holds::OnlySystemFiles;
        } else {
            return Ok(Holds::Files);
        }
    }
    Ok(found)
}

/// Remove the folders `left` (those files were moved out of) that are empty
/// now, and their parents that become empty, up to `scope` (kept) for those
/// under it, else up to the root (kept). Returns the folders removed and
/// those kept for holding only system files.
pub fn remove_emptied(
    left: &BTreeSet<PathBuf>,
    scope: &Path,
    root: &Path,
) -> (Vec<String>, Vec<String>) {
    let mut removed = Vec::new();
    let mut kept = BTreeSet::new();
    // Deepest first: a parent is looked at once its children are gone.
    let mut folders: Vec<&PathBuf> = left.iter().collect();
    folders.sort_by_key(|folder| std::cmp::Reverse(folder.components().count()));
    for folder in folders {
        let boundary = if folder.starts_with(scope) {
            scope
        } else {
            root
        };
        let mut current = folder.clone();
        while current.starts_with(boundary) && current != boundary && current.starts_with(root) {
            match holds(&current) {
                Ok(Holds::Nothing) if fs::remove_dir(&current).is_ok() => {
                    removed.push(current.to_string_lossy().into_owned());
                }
                Ok(Holds::OnlySystemFiles) => {
                    kept.insert(current.to_string_lossy().into_owned());
                    break;
                }
                _ => break,
            }
            let Some(parent) = current.parent() else {
                break;
            };
            current = parent.to_path_buf();
        }
    }
    (removed, kept.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, bytes)
    }

    fn request(source: &Path, target: &Path) -> io::Result<MoveRequest> {
        Ok(MoveRequest {
            path: source.to_string_lossy().into_owned(),
            new_path: target.to_string_lossy().into_owned(),
            stamp: stamp_of(&Candidate::stat(source)?),
            companions: Vec::new(),
        })
    }

    fn root() -> io::Result<(tempfile::TempDir, PathBuf)> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        Ok((dir, root))
    }

    #[test]
    fn a_score_moves_with_its_backup_and_companions() -> Result<(), Box<dyn std::error::Error>> {
        let (_dir, root) = root()?;
        let source = root.join("pack/a.gp5");
        write(&source, b"score")?;
        write(&root.join("pack/a.gp5.bak"), b"backup")?;
        write(&root.join("pack/a.pdf"), b"lyrics")?;
        let target = root.join("M/Metallica/One.gp5");
        let mut asked = request(&source, &target)?;
        asked.companions.push(CompanionMove {
            path: root.join("pack/a.pdf").to_string_lossy().into_owned(),
            new_path: root
                .join("M/Metallica/One.pdf")
                .to_string_lossy()
                .into_owned(),
        });
        asked.companions.push(CompanionMove {
            path: root.join("pack/gone.txt").to_string_lossy().into_owned(),
            new_path: root
                .join("M/Metallica/gone.txt")
                .to_string_lossy()
                .into_owned(),
        });
        let moved = move_score(&root, &asked).map_err(|not| not.detail)?;
        assert_eq!(moved.new_path, target.to_string_lossy());
        assert!(!moved.renamed);
        assert_eq!(fs::read(&target)?, b"score");
        assert_eq!(fs::read(root.join("M/Metallica/One.gp5.bak"))?, b"backup");
        assert_eq!(fs::read(root.join("M/Metallica/One.pdf"))?, b"lyrics");
        assert!(!source.exists() && !root.join("pack/a.pdf").exists());
        assert_eq!(moved.companions.len(), 1);
        assert_eq!(
            moved.warnings.len(),
            1,
            "the missing companion: {:?}",
            moved.warnings
        );
        Ok(())
    }

    #[test]
    fn a_name_taken_meanwhile_gets_the_next_free_one() -> Result<(), Box<dyn std::error::Error>> {
        let (_dir, root) = root()?;
        let source = root.join("pack/a.gp5");
        write(&source, b"new")?;
        write(&root.join("M/One (2).gp5"), b"appeared")?;
        write(&root.join("M/One.gp5"), b"there")?;
        let moved = move_score(&root, &request(&source, &root.join("M/One (2).gp5"))?)
            .map_err(|not| not.detail)?;
        assert!(moved.renamed);
        assert_eq!(moved.new_path, root.join("M/One (3).gp5").to_string_lossy());
        assert_eq!(
            fs::read(root.join("M/One (2).gp5"))?,
            b"appeared",
            "never overwritten"
        );
        Ok(())
    }

    #[test]
    fn a_changed_or_wrong_move_is_refused() -> Result<(), Box<dyn std::error::Error>> {
        let (_dir, root) = root()?;
        let source = root.join("a.gp5");
        write(&source, b"score")?;
        let mut changed = request(&source, &root.join("M/a.gp5"))?;
        changed.stamp = "0:0".to_owned();
        assert_eq!(
            move_score(&root, &changed).map_err(|not| not.kind),
            Err(NotMovedKind::Changed)
        );

        let outside = std::env::temp_dir().join("elsewhere.gp5");
        let refused = [
            outside.to_string_lossy().into_owned(),
            root.join("M/../../x.gp5").to_string_lossy().into_owned(),
            root.join("M/a.exe").to_string_lossy().into_owned(),
            root.join("M/.hidden.gp5").to_string_lossy().into_owned(),
            "relative/a.gp5".to_owned(),
        ];
        for new_path in refused {
            let asked = MoveRequest {
                new_path: new_path.clone(),
                ..request(&source, &root.join("x.gp5"))?
            };
            assert_eq!(
                move_score(&root, &asked).map_err(|not| not.kind),
                Err(NotMovedKind::Invalid),
                "{new_path}"
            );
        }
        let gone = MoveRequest {
            path: root.join("gone.gp5").to_string_lossy().into_owned(),
            ..request(&source, &root.join("x.gp5"))?
        };
        assert_eq!(
            move_score(&root, &gone).map_err(|not| not.kind),
            Err(NotMovedKind::Missing)
        );
        assert!(source.exists(), "nothing moved");
        Ok(())
    }

    #[test]
    fn a_copy_across_disks_replaces_the_original() -> io::Result<()> {
        let (_dir, root) = root()?;
        let (from, to) = (root.join("a.gp5"), root.join("b/a.gp5"));
        write(&from, b"score")?;
        fs::create_dir_all(root.join("b"))?;
        copy_then_remove(&from, &to)?;
        assert_eq!(fs::read(&to)?, b"score");
        assert!(!from.exists());
        let leftovers = fs::read_dir(root.join("b"))?.count();
        assert_eq!(leftovers, 1, "no temporary file left");
        // Never over another file.
        write(&from, b"again")?;
        assert_eq!(
            move_file(&from, &to).map_err(|err| err.kind()),
            Err(io::ErrorKind::AlreadyExists)
        );
        Ok(())
    }

    #[test]
    fn emptied_folders_go_up_to_the_scope() -> io::Result<()> {
        let (_dir, root) = root()?;
        let scope = root.join("Downloads");
        for folder in ["pack/deep", "with-files", "system"] {
            fs::create_dir_all(scope.join(folder))?;
        }
        write(&scope.join("with-files/readme.txt"), b"stays")?;
        write(&scope.join("system/Thumbs.db"), b"system")?;
        fs::create_dir_all(root.join("M/_Orphan-tracks"))?;
        let left: BTreeSet<PathBuf> = [
            scope.join("pack/deep"),
            scope.join("with-files"),
            scope.join("system"),
            root.join("M/_Orphan-tracks"),
        ]
        .into_iter()
        .collect();
        let (removed, kept) = remove_emptied(&left, &scope, &root);
        assert!(!scope.join("pack").exists(), "emptied, with its parent");
        assert!(scope.exists(), "the folder organized stays");
        assert!(scope.join("with-files").exists());
        assert!(scope.join("system").exists(), "system files keep a folder");
        assert_eq!(kept, [scope.join("system").to_string_lossy()]);
        assert!(
            !root.join("M").exists(),
            "outside the scope: up to the root"
        );
        assert!(root.exists());
        assert_eq!(removed.len(), 4, "{removed:?}");
        Ok(())
    }

    #[test]
    fn numbers_come_off_a_name() {
        assert_eq!(without_number("One (2)"), "One");
        assert_eq!(without_number("One (live)"), "One (live)");
        assert_eq!(without_number("One ()"), "One ()");
        assert_eq!(without_number("One"), "One");
    }

    #[test]
    fn one_run_at_a_time() {
        let job = Job::default();
        assert!(job.try_start(3));
        assert!(!job.try_start(1));
        job.cancel();
        assert!(job.cancelled());
        job.moving("/a.gp5");
        assert_eq!(job.snapshot().current.as_deref(), Some("/a.gp5"));
        job.finish(ApplyResult {
            cancelled: true,
            ..ApplyResult::default()
        });
        let status = job.snapshot();
        assert!(!status.running && status.current.is_none());
        assert!(status.result.is_some_and(|result| result.cancelled));
        assert!(job.try_start(1), "a new run");
        assert!(!job.cancelled(), "its stop is cleared");
        assert!(job.snapshot().result.is_none());
    }
}
