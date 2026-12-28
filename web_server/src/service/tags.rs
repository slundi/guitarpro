//! The user's tags (Roadmap-web Part 14): words on score files, plain
//! (`to learn`) or in a namespace (`ambiance:calm`), to filter and group
//! the search by.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::blocking;
use super::favorites::{Candidate, find_candidates, path_text};
use super::moved_files::infos_of;
use super::names::clean_name;
use super::paths::RootedPath;
use super::tune_path;
use crate::service::error::ServiceError;
use crate::store::index::LibraryIndex;
use crate::store::index::search::{GroupBy, SearchParams, TaggedPaths, fold};
use crate::store::index::store::fingerprints_under;
use crate::store::userdata::favorites::FavoriteInfo;
use crate::store::userdata::known_files::{KnownFile, TAGGED};
use crate::store::userdata::tags::{
    self, COLORS, NamespaceChange, NamespaceUpdate, Renamed, TagName,
};
use crate::store::userdata::{UserLibrary, unix_millis};

const UNAVAILABLE: &str = "Tags are unavailable (the user database couldn't be opened)";

/// Files one request can tag or ask the tags of (as a batch edit).
pub const MAX_FILES: usize = 2000;
/// Tags one request can put on or take off.
const MAX_TAGS: usize = 100;
/// The word that finds a tag by its name alone (`tag:calm`, in the client):
/// no namespace's name.
const ANY_WORD: &str = "tag";

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct NamespaceView {
    pub id: i64,
    pub name: String,
    /// A file has one of its tags at most: a new one replaces the other.
    pub one_value: bool,
    /// One of [`COLORS`].
    pub color: String,
    /// Files with several of its tags though it's one-value (tagged
    /// before).
    pub several: u64,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct TagView {
    pub id: i64,
    /// `None` for a plain tag.
    pub namespace: Option<i64>,
    pub name: String,
    /// Files under the root with it.
    pub files: u64,
}

/// Every namespace (by name) and tag (the plain ones, then by namespace).
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct TagCatalog {
    pub namespaces: Vec<NamespaceView>,
    pub tags: Vec<TagView>,
}

/// What [`TagService::apply`] answers: the catalog now, and the files'
/// tags.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    #[serde(flatten)]
    pub catalog: TagCatalog,
    /// The ids of each tagged file's tags; an empty list for none.
    pub files: HashMap<String, Vec<i64>>,
    /// Files no longer there, left out.
    pub skipped: usize,
}

/// A tagged file no longer where it was.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct MissingFile {
    pub path: String,
    pub title: String,
    pub artist: Option<String>,
    pub tags: Vec<i64>,
    /// Find can look for it: it has a fingerprint and the server an index.
    pub can_find: bool,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct NamespaceEdit {
    pub id: i64,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub one_value: Option<bool>,
    #[serde(default)]
    pub color: Option<String>,
}

fn invalid(detail: impl Into<String>) -> ServiceError {
    ServiceError::invalid("Invalid tag", detail)
}

fn checked_name(text: &str, what: &str) -> Result<String, ServiceError> {
    clean_name(text, what).map_err(invalid)
}

/// A namespace's name: one word, that a search can start a word with
/// (`ambiance:calm`, `-band:proposal`).
fn checked_namespace(text: &str) -> Result<String, ServiceError> {
    let name = checked_name(text, "A namespace")?;
    if name.contains([' ', ':']) || name.starts_with('-') {
        return Err(invalid(
            "A namespace is one word, without ':' or a '-' before it",
        ));
    }
    if fold(&name) == ANY_WORD {
        return Err(invalid(format!(
            "'{ANY_WORD}' can't be a namespace: {ANY_WORD}:… searches the tags of all of them"
        )));
    }
    Ok(name)
}

/// A tag as typed: `namespace:name`, or a plain name without a `:`.
pub fn parse_tag(text: &str) -> Result<TagName, ServiceError> {
    Ok(match text.split_once(':') {
        Some((namespace, name)) => TagName {
            namespace: Some(checked_namespace(namespace)?),
            name: checked_name(name, "A tag")?,
        },
        None => TagName {
            namespace: None,
            name: checked_name(text, "A tag")?,
        },
    })
}

/// `params` with the files its tags (and its grouping by tag) stand for.
pub fn with_tagged(
    userdata: Option<&UserLibrary>,
    mut params: SearchParams,
) -> Result<SearchParams, ServiceError> {
    let namespace = match params.group {
        Some(GroupBy::Tag(namespace)) => Some(namespace),
        _ => None,
    };
    if params.tags.is_empty() && params.without_tags.is_empty() && namespace.is_none() {
        return Ok(params);
    }
    let conn = userdata
        .ok_or_else(|| ServiceError::Unavailable(UNAVAILABLE.to_owned()))?
        .connect()?;
    let mut only: Option<HashSet<String>> = None;
    for clause in &params.tags {
        let found = tags::paths_with(&conn, clause)?;
        only = Some(match only {
            None => found.into_iter().collect(),
            Some(before) => found
                .into_iter()
                .filter(|path| before.contains(path))
                .collect(),
        });
    }
    params.tagged = Some(Arc::new(TaggedPaths {
        only: only.map(|paths| paths.into_iter().collect()),
        without: if params.without_tags.is_empty() {
            Vec::new()
        } else {
            tags::paths_with(&conn, &params.without_tags)?
        },
        groups: match namespace {
            Some(namespace) => tags::of_namespace(&conn, namespace)?,
            None => Vec::new(),
        },
    }));
    Ok(params)
}

fn catalog_of(conn: &rusqlite::Connection, root: &Path) -> Result<TagCatalog, ServiceError> {
    let counts = tags::file_counts(conn, root)?;
    let several = tags::several_values(conn, root)?;
    let count = |found: &HashMap<i64, u64>, id: i64| found.get(&id).copied().unwrap_or(0);
    Ok(TagCatalog {
        namespaces: tags::namespaces(conn)?
            .into_iter()
            .map(|space| NamespaceView {
                several: count(&several, space.id),
                id: space.id,
                name: space.name,
                one_value: space.one_value,
                color: space.color,
            })
            .collect(),
        tags: tags::all(conn)?
            .into_iter()
            .map(|tag| TagView {
                files: count(&counts, tag.id),
                id: tag.id,
                namespace: tag.namespace,
                name: tag.name,
            })
            .collect(),
    })
}

fn no_such_tag() -> ServiceError {
    ServiceError::NotFound("This tag is gone".to_owned())
}

fn not_tagged() -> ServiceError {
    ServiceError::NotFound("No tags for this file".to_owned())
}

pub struct TagService {
    userdata: Option<Arc<UserLibrary>>,
    index: Option<Arc<LibraryIndex>>,
    root: PathBuf,
}

impl TagService {
    pub fn new(
        userdata: Option<Arc<UserLibrary>>,
        index: Option<Arc<LibraryIndex>>,
        root: PathBuf,
    ) -> Self {
        Self {
            userdata,
            index,
            root,
        }
    }

    fn userdata(&self) -> Result<Arc<UserLibrary>, ServiceError> {
        self.userdata
            .clone()
            .ok_or_else(|| ServiceError::Unavailable(UNAVAILABLE.to_owned()))
    }

    /// Run `work` on the user database, and answer the catalog after it.
    async fn then_catalog(
        &self,
        work: impl FnOnce(&mut rusqlite::Connection) -> Result<(), ServiceError> + Send + 'static,
    ) -> Result<TagCatalog, ServiceError> {
        let userdata = self.userdata()?;
        let root = self.root.clone();
        blocking(move || {
            let mut conn = userdata.connect()?;
            work(&mut conn)?;
            catalog_of(&conn, &root)
        })
        .await
    }

    pub async fn catalog(&self) -> Result<TagCatalog, ServiceError> {
        self.then_catalog(|_| Ok(())).await
    }

    /// The tags of each file of `paths`, those without any left out.
    pub async fn of_files(
        &self,
        paths: Vec<String>,
    ) -> Result<HashMap<String, Vec<i64>>, ServiceError> {
        let userdata = self.userdata()?;
        check_count(paths.len())?;
        blocking(move || Ok(tags::of_files(&userdata.connect()?, &paths)?)).await
    }

    /// Take the tags `remove` (ids) off the files and put `add` (as typed,
    /// created when new) on them. Files no longer there are skipped, unless
    /// none is left.
    pub async fn apply(
        &self,
        paths: Vec<String>,
        add: Vec<String>,
        remove: Vec<i64>,
    ) -> Result<Applied, ServiceError> {
        let userdata = self.userdata()?;
        check_count(paths.len())?;
        if add.len() > MAX_TAGS || remove.len() > MAX_TAGS {
            return Err(invalid(format!("At most {MAX_TAGS} tags at once")));
        }
        let add = add
            .iter()
            .map(|text| parse_tag(text))
            .collect::<Result<Vec<_>, _>>()?;
        let index = self.index.clone();
        let root = self.root.clone();
        blocking(move || {
            let mut there: Vec<String> = Vec::with_capacity(paths.len());
            let mut refused = None;
            for raw in &paths {
                match RootedPath::score_file(&root, raw)
                    .and_then(|path| Ok(path_text(&path)?.to_owned()))
                {
                    Ok(path) => there.push(path),
                    Err(err) => refused = Some(err),
                }
            }
            if let (true, Some(err)) = (there.is_empty(), refused) {
                return Err(err);
            }
            let skipped = paths.len() - there.len();
            let mut conn = userdata.connect()?;
            // Taking tags off needs nothing known of the files.
            let files = if add.is_empty() {
                let nothing = FavoriteInfo {
                    title: String::new(),
                    artist: None,
                    fingerprint: None,
                };
                there
                    .iter()
                    .map(|path| (path.clone(), nothing.clone()))
                    .collect()
            } else {
                infos_of(index.as_deref(), there.clone())
            };
            tags::apply(&mut conn, &files, &add, &remove, unix_millis())?;
            let mut now = tags::of_files(&conn, &there)?;
            for path in there {
                now.entry(path).or_default();
            }
            Ok(Applied {
                catalog: catalog_of(&conn, &root)?,
                files: now,
                skipped,
            })
        })
        .await
    }

    /// Rename the tag `id` as typed, maybe into another namespace; onto
    /// another tag's name, the two become one.
    pub async fn rename(&self, id: i64, text: &str) -> Result<TagCatalog, ServiceError> {
        let name = parse_tag(text)?;
        self.then_catalog(move |conn| match tags::rename(conn, id, &name)? {
            Renamed::NotFound => Err(no_such_tag()),
            Renamed::Renamed | Renamed::Merged(_) => Ok(()),
        })
        .await
    }

    /// Remove the tag `id`, from every file.
    pub async fn remove(&self, id: i64) -> Result<TagCatalog, ServiceError> {
        self.then_catalog(move |conn| match tags::remove(conn, id)? {
            Some(_) => Ok(()),
            None => Err(no_such_tag()),
        })
        .await
    }

    pub async fn update_namespace(&self, edit: NamespaceEdit) -> Result<TagCatalog, ServiceError> {
        let change = NamespaceChange {
            name: edit.name.as_deref().map(checked_namespace).transpose()?,
            one_value: edit.one_value,
            color: edit.color,
        };
        if let Some(color) = &change.color
            && !COLORS.contains(&color.as_str())
        {
            return Err(invalid(format!("'{color}' isn't a tag color")));
        }
        self.then_catalog(
            move |conn| match tags::update_namespace(conn, edit.id, &change)? {
                NamespaceUpdate::Done => Ok(()),
                NamespaceUpdate::NotFound => {
                    Err(ServiceError::NotFound("This namespace is gone".to_owned()))
                }
                NamespaceUpdate::NameTaken => Err(ServiceError::Conflict(
                    "Another namespace has that name".to_owned(),
                )),
            },
        )
        .await
    }

    /// The tagged files under the root that are no longer there.
    pub async fn missing(&self) -> Result<Vec<MissingFile>, ServiceError> {
        let userdata = self.userdata()?;
        let has_index = self.index.is_some();
        let root = self.root.clone();
        blocking(move || {
            let conn = userdata.connect()?;
            let gone: Vec<KnownFile> = TAGGED
                .under(&conn, &root)?
                .into_iter()
                .filter(|file| !tune_path::exists(&file.path))
                .collect();
            let paths: Vec<String> = gone.iter().map(|file| file.path.clone()).collect();
            let mut of_files = tags::of_files(&conn, &paths)?;
            Ok(gone
                .into_iter()
                .map(|file| MissingFile {
                    tags: of_files.remove(&file.path).unwrap_or_default(),
                    can_find: has_index && file.fingerprint.is_some(),
                    path: file.path,
                    title: file.title,
                    artist: file.artist,
                })
                .collect())
        })
        .await
    }

    /// Where the moved tagged file `path` may be now, among the indexed
    /// files under the root.
    pub async fn find(&self, path: String) -> Result<Vec<Candidate>, ServiceError> {
        let userdata = self.userdata()?;
        let index = self.index.clone().ok_or_else(|| {
            ServiceError::Unavailable(
                "Find needs the library index, which is disabled (--no-index)".to_owned(),
            )
        })?;
        let root = self.root.clone();
        blocking(move || {
            let file = TAGGED
                .get(&userdata.connect()?, &path)?
                .ok_or_else(not_tagged)?;
            let target = file.fingerprint.ok_or_else(|| {
                ServiceError::invalid(
                    "Can't find this file",
                    "It couldn't be read when tagged, so there's nothing to compare",
                )
            })?;
            let indexed = fingerprints_under(&index.connect()?, &root)?;
            Ok(find_candidates(&target, &file.path, indexed))
        })
        .await
    }

    /// Make the tags of the file once at `from` follow it to `raw_to`
    /// (under the root), beside its own; how many.
    pub async fn relocate(&self, from: String, raw_to: &str) -> Result<usize, ServiceError> {
        let userdata = self.userdata()?;
        let to = RootedPath::score_file(&self.root, raw_to)?.into_path_buf();
        let index = self.index.clone();
        blocking(move || {
            let mut conn = userdata.connect()?;
            TAGGED.get(&conn, &from)?.ok_or_else(not_tagged)?;
            let mut moved = 0;
            for (path, info) in infos_of(index.as_deref(), vec![path_text(&to)?.to_owned()]) {
                moved = tags::relocate(&mut conn, &from, &path, &info)?;
            }
            Ok(moved)
        })
        .await
    }

    /// Forget the tags of the file once at `path`; how many.
    pub async fn forget(&self, path: String) -> Result<usize, ServiceError> {
        let userdata = self.userdata()?;
        blocking(move || Ok(tags::forget_file(&mut userdata.connect()?, &path)?)).await
    }
}

fn check_count(files: usize) -> Result<(), ServiceError> {
    if files > MAX_FILES {
        return Err(ServiceError::invalid(
            "Too many files",
            format!("At most {MAX_FILES} files at once, got {files}"),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::index::run::run_index;
    use crate::service::moved_files::follow_moved_files;
    use crate::service::names::MAX_NAME_CHARS;

    fn parsed(text: &str) -> Option<(Option<String>, String)> {
        parse_tag(text).ok().map(|tag| (tag.namespace, tag.name))
    }

    #[test]
    fn tags_are_read_as_typed() {
        let plain = |name: &str| Some((None, name.to_owned()));
        let spaced = |space: &str, name: &str| Some((Some(space.to_owned()), name.to_owned()));
        assert_eq!(parsed("  to   learn "), plain("to learn"));
        assert_eq!(
            parsed("ambiance : Very  calm"),
            spaced("ambiance", "Very calm")
        );
        assert_eq!(parsed("set:8:30 pm"), spaced("set", "8:30 pm"));
        assert_eq!(parsed("-odd"), plain("-odd"));
        for refused in [
            "",
            "  ",
            "ambiance:",
            ":calm",
            "two words:x",
            "-band:x",
            "Tag:x",
            "say \"x\"",
            "a\u{7}",
            "\u{301}",
        ] {
            assert_eq!(parsed(refused), None, "{refused:?}");
        }
        assert!(parsed(&"x".repeat(MAX_NAME_CHARS)).is_some());
        assert!(parsed(&"x".repeat(MAX_NAME_CHARS + 1)).is_none());
    }

    struct Library {
        _dir: tempfile::TempDir,
        root: PathBuf,
        userdata: Arc<UserLibrary>,
        index: Arc<LibraryIndex>,
        tags: TagService,
    }

    impl Library {
        fn new() -> Result<Self, Box<dyn std::error::Error>> {
            let dir = tempfile::tempdir()?;
            let base = dir.path().canonicalize()?;
            let root = base.join("scores");
            std::fs::create_dir_all(root.join("sub"))?;
            let userdata = Arc::new(UserLibrary::open(&base.join("library.db"))?);
            let index = Arc::new(LibraryIndex::open(&base.join("index.db"))?);
            let tags = TagService::new(
                Some(Arc::clone(&userdata)),
                Some(Arc::clone(&index)),
                root.clone(),
            );
            Ok(Self {
                _dir: dir,
                root,
                userdata,
                index,
                tags,
            })
        }

        fn copy(&self, fixture: &str, to: &str) -> Result<String, Box<dyn std::error::Error>> {
            let from = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../test")
                .join(fixture);
            let path = self.root.join(to);
            std::fs::copy(from, &path)?;
            Ok(path.to_string_lossy().into_owned())
        }

        fn run(&self) -> Result<(), Box<dyn std::error::Error>> {
            run_index(&mut self.index.connect()?, &self.root, false, |_, _, _| {})?;
            follow_moved_files(Some(&self.userdata), &self.index, &self.root);
            Ok(())
        }

        async fn count(&self, path: &str) -> Result<usize, ServiceError> {
            let found = self.tags.of_files(vec![path.to_owned()]).await?;
            Ok(found.get(path).map_or(0, Vec::len))
        }
    }

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[tokio::test]
    async fn tags_follow_a_file_moved_outside_the_app() -> TestResult {
        let library = Library::new()?;
        let old = library.copy("Demo v5.gp5", "demo.gp5")?;
        library.copy("let-ring.gp", "other.gp")?;
        // Tagged before any run: read from the file.
        library
            .tags
            .apply(
                vec![old.clone()],
                vec!["calm".into(), "band:live".into()],
                vec![],
            )
            .await?;
        library.run()?;
        assert_eq!(library.count(&old).await?, 2, "still there");

        let new = library.root.join("sub/renamed.gp5");
        std::fs::rename(&old, &new)?;
        let new = new.to_string_lossy().into_owned();
        library.run()?;
        assert_eq!(library.count(&new).await?, 2);
        assert_eq!(library.count(&old).await?, 0);
        assert!(library.tags.missing().await?.is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn an_ambiguous_move_waits_for_the_user() -> TestResult {
        let library = Library::new()?;
        let old = library.copy("Demo v5.gp5", "demo.gp5")?;
        library.run()?;
        library
            .tags
            .apply(vec![old.clone()], vec!["calm".into()], vec![])
            .await?;
        std::fs::remove_file(&old)?;
        let first = library.copy("Demo v5.gp5", "sub/first.gp5")?;
        library.copy("Demo v5.gp5", "sub/second.gp5")?;
        library.run()?;
        let missing = library.tags.missing().await?;
        assert_eq!(missing.len(), 1);
        assert_eq!((missing[0].tags.len(), missing[0].can_find), (1, true));

        let candidates = library.tags.find(old.clone()).await?;
        assert_eq!(candidates.len(), 2);
        assert_eq!(library.tags.relocate(old.clone(), &first).await?, 1);
        assert_eq!(library.count(&first).await?, 1);
        assert!(matches!(
            library.tags.relocate(old, &first).await,
            Err(ServiceError::NotFound(_))
        ));
        assert_eq!(library.tags.forget(first).await?, 1);
        Ok(())
    }

    #[tokio::test]
    async fn a_batch_skips_the_files_gone() -> TestResult {
        let library = Library::new()?;
        let there = library.copy("Demo v5.gp5", "demo.gp5")?;
        let gone = library.root.join("gone.gp5").to_string_lossy().into_owned();
        let applied = library
            .tags
            .apply(vec![there.clone(), gone.clone()], vec!["x".into()], vec![])
            .await?;
        assert_eq!((applied.skipped, applied.files.len()), (1, 1));
        assert_eq!(applied.catalog.tags[0].files, 1);
        let id = applied.catalog.tags[0].id;
        assert!(
            library
                .tags
                .apply(vec![gone], vec!["x".into()], vec![])
                .await
                .is_err(),
            "nothing left to tag"
        );
        let applied = library
            .tags
            .apply(vec![there.clone()], vec![], vec![id])
            .await?;
        assert_eq!(applied.files.get(&there), Some(&Vec::new()));
        Ok(())
    }

    #[tokio::test]
    async fn bad_requests_are_refused() -> TestResult {
        let library = Library::new()?;
        let too_many = vec!["/x.gp5".to_owned(); MAX_FILES + 1];
        assert!(library.tags.of_files(too_many).await.is_err());
        let edit = NamespaceEdit {
            id: 1,
            color: Some("mauve".into()),
            ..NamespaceEdit::default()
        };
        assert!(matches!(
            library.tags.update_namespace(edit).await,
            Err(ServiceError::Invalid { .. })
        ));
        assert!(matches!(
            library.tags.remove(5).await,
            Err(ServiceError::NotFound(_))
        ));
        let none = TagService::new(None, None, library.root.clone());
        assert!(matches!(
            none.catalog().await,
            Err(ServiceError::Unavailable(_))
        ));
        let filtered = SearchParams {
            tags: vec![vec![1]],
            ..SearchParams::default()
        };
        assert!(with_tagged(None, filtered).is_err());
        assert!(with_tagged(None, SearchParams::default()).is_ok());
        Ok(())
    }
}
