//! The user's tags (Roadmap-web Part 14): words on files, in namespaces or
//! plain (`ambiance:calm`, `to learn`). A tag stays until it's removed,
//! even on no file; a namespace goes with its last tag.

use std::collections::HashMap;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};

use super::UserDataError;
use super::favorites::{FavoriteInfo, fingerprint_columns, fingerprint_from_columns};
use crate::store::fingerprint::Fingerprint;
use crate::store::index::root_range;
use crate::store::index::search::fold;

/// The colors a namespace can have (the client's palette), in the order new
/// ones take them.
pub const COLORS: &[&str] = &[
    "blue", "green", "orange", "purple", "teal", "pink", "yellow", "red",
];

/// The `namespace_id` of plain tags.
const PLAIN: i64 = 0;

/// A tag as written, already checked (`service::tags`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagName {
    pub namespace: Option<String>,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Namespace {
    pub id: i64,
    pub name: String,
    /// A file has one of its tags at most.
    pub one_value: bool,
    pub color: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    pub id: i64,
    /// `None` for a plain tag.
    pub namespace: Option<i64>,
    pub name: String,
}

/// A file with tags.
#[derive(Debug, Clone, PartialEq)]
pub struct TaggedFile {
    pub path: String,
    pub title: String,
    pub artist: Option<String>,
    /// `None` when the file couldn't be read when tagged.
    pub fingerprint: Option<Fingerprint>,
}

/// What [`rename`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Renamed {
    NotFound,
    /// The same tag, under its new name.
    Renamed,
    /// Another tag had that name: its files joined this one, whose id it is.
    Merged(i64),
}

/// What [`update_namespace`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamespaceUpdate {
    Done,
    NotFound,
    /// Another namespace has that name.
    NameTaken,
}

/// New values for a namespace; `None` keeps one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NamespaceChange {
    pub name: Option<String>,
    pub one_value: Option<bool>,
    pub color: Option<String>,
}

fn json_list<T: serde::Serialize>(items: &[T]) -> String {
    serde_json::to_string(items).unwrap_or_else(|_| "[]".to_owned())
}

// ── The catalog ──────────────────────────────────────────────────────────────

pub fn namespaces(conn: &Connection) -> Result<Vec<Namespace>, UserDataError> {
    let mut statement =
        conn.prepare("SELECT id, name, one_value, color FROM tag_namespaces ORDER BY name_key")?;
    let rows = statement.query_map([], |row| {
        Ok(Namespace {
            id: row.get(0)?,
            name: row.get(1)?,
            one_value: row.get(2)?,
            color: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Every tag: the plain ones, then by namespace, by name.
pub fn all(conn: &Connection) -> Result<Vec<Tag>, UserDataError> {
    let mut statement = conn.prepare(
        "SELECT t.id, t.namespace_id, t.name FROM tags t
         LEFT JOIN tag_namespaces n ON n.id = t.namespace_id
         ORDER BY t.namespace_id != 0, n.name_key, t.name_key",
    )?;
    let rows = statement.query_map([], |row| {
        let namespace: i64 = row.get(1)?;
        Ok(Tag {
            id: row.get(0)?,
            namespace: (namespace != PLAIN).then_some(namespace),
            name: row.get(2)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// How many files under `root` each tag is on (those on none left out).
pub fn file_counts(conn: &Connection, root: &Path) -> Result<HashMap<i64, u64>, UserDataError> {
    let (lower, upper) = root_range(root);
    let mut statement = conn.prepare(
        "SELECT tag_id, count(*) FROM file_tags WHERE path >= ?1 AND path < ?2 GROUP BY tag_id",
    )?;
    let rows = statement.query_map([lower, upper], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            u64::try_from(row.get::<_, i64>(1)?).unwrap_or(0),
        ))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// How many files under `root` have several tags of a one-value namespace
/// (tagged before it was one), by namespace; those with none left out.
pub fn several_values(conn: &Connection, root: &Path) -> Result<HashMap<i64, u64>, UserDataError> {
    let (lower, upper) = root_range(root);
    let mut statement = conn.prepare(
        "SELECT namespace_id, count(*) FROM (
             SELECT t.namespace_id AS namespace_id FROM file_tags ft
             JOIN tags t ON t.id = ft.tag_id
             JOIN tag_namespaces n ON n.id = t.namespace_id AND n.one_value = 1
             WHERE ft.path >= ?1 AND ft.path < ?2
             GROUP BY ft.path, t.namespace_id HAVING count(*) > 1)
         GROUP BY namespace_id",
    )?;
    let rows = statement.query_map([lower, upper], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            u64::try_from(row.get::<_, i64>(1)?).unwrap_or(0),
        ))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The color the next namespace gets: the first of [`COLORS`] the fewest
/// have.
fn next_color(conn: &Connection) -> Result<&'static str, UserDataError> {
    let mut statement = conn.prepare("SELECT color FROM tag_namespaces")?;
    let used: Vec<String> = statement
        .query_map([], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    let uses = |color: &str| used.iter().filter(|other| *other == color).count();
    // `min_by_key` keeps the first of equals.
    Ok(COLORS
        .iter()
        .copied()
        .min_by_key(|color| uses(color))
        .unwrap_or("blue"))
}

/// The namespace called `name`, created when new; [`PLAIN`] for none.
fn ensure_namespace(conn: &Connection, name: Option<&str>) -> Result<i64, UserDataError> {
    let Some(name) = name else {
        return Ok(PLAIN);
    };
    let key = fold(name);
    let found: Option<i64> = conn
        .query_row(
            "SELECT id FROM tag_namespaces WHERE name_key = ?1",
            [&key],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = found {
        return Ok(id);
    }
    conn.execute(
        "INSERT INTO tag_namespaces (name, name_key, color) VALUES (?1, ?2, ?3)",
        params![name, key, next_color(conn)?],
    )?;
    Ok(conn.last_insert_rowid())
}

/// The tag (and its namespace) called `name`, created when new.
fn ensure_tag(conn: &Connection, name: &TagName, now: i64) -> Result<(i64, i64), UserDataError> {
    let namespace = ensure_namespace(conn, name.namespace.as_deref())?;
    conn.execute(
        "INSERT INTO tags (namespace_id, name, name_key, added_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (namespace_id, name_key) DO NOTHING",
        params![namespace, name.name, fold(&name.name), now],
    )?;
    let id = conn.query_row(
        "SELECT id FROM tags WHERE namespace_id = ?1 AND name_key = ?2",
        params![namespace, fold(&name.name)],
        |row| row.get(0),
    )?;
    Ok((id, namespace))
}

fn drop_empty_namespaces(conn: &Connection) -> Result<(), UserDataError> {
    conn.execute(
        "DELETE FROM tag_namespaces WHERE id NOT IN (SELECT namespace_id FROM tags)",
        [],
    )?;
    Ok(())
}

fn drop_untagged_files(conn: &Connection) -> Result<(), UserDataError> {
    conn.execute(
        "DELETE FROM tagged_files WHERE path NOT IN (SELECT path FROM file_tags)",
        [],
    )?;
    Ok(())
}

/// Rename the tag `id`, maybe into another namespace; onto another tag's
/// name, the two become that one.
pub fn rename(conn: &mut Connection, id: i64, name: &TagName) -> Result<Renamed, UserDataError> {
    let tx = conn.transaction()?;
    let exists: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM tags WHERE id = ?1)",
        [id],
        |row| row.get(0),
    )?;
    if !exists {
        return Ok(Renamed::NotFound);
    }
    let namespace = ensure_namespace(&tx, name.namespace.as_deref())?;
    let key = fold(&name.name);
    let other: Option<i64> = tx
        .query_row(
            "SELECT id FROM tags WHERE namespace_id = ?1 AND name_key = ?2 AND id != ?3",
            params![namespace, key, id],
            |row| row.get(0),
        )
        .optional()?;
    let outcome = if let Some(other) = other {
        tx.execute(
            "INSERT OR IGNORE INTO file_tags (path, tag_id, added_at)
             SELECT path, ?2, added_at FROM file_tags WHERE tag_id = ?1",
            params![id, other],
        )?;
        tx.execute("DELETE FROM file_tags WHERE tag_id = ?1", [id])?;
        tx.execute("DELETE FROM tags WHERE id = ?1", [id])?;
        Renamed::Merged(other)
    } else {
        tx.execute(
            "UPDATE tags SET namespace_id = ?2, name = ?3, name_key = ?4 WHERE id = ?1",
            params![id, namespace, name.name, key],
        )?;
        Renamed::Renamed
    };
    drop_empty_namespaces(&tx)?;
    tx.commit()?;
    Ok(outcome)
}

/// Remove the tag `id` from every file and the catalog; how many files had
/// it, `None` when there's no such tag.
pub fn remove(conn: &mut Connection, id: i64) -> Result<Option<usize>, UserDataError> {
    let tx = conn.transaction()?;
    if tx.execute("DELETE FROM tags WHERE id = ?1", [id])? == 0 {
        return Ok(None);
    }
    let files = tx.execute("DELETE FROM file_tags WHERE tag_id = ?1", [id])?;
    drop_empty_namespaces(&tx)?;
    drop_untagged_files(&tx)?;
    tx.commit()?;
    Ok(Some(files))
}

/// Change the namespace `id`. Made one-value, the files with several of its
/// tags keep them (see [`several_values`]) until tagged again.
pub fn update_namespace(
    conn: &mut Connection,
    id: i64,
    change: &NamespaceChange,
) -> Result<NamespaceUpdate, UserDataError> {
    let tx = conn.transaction()?;
    let key = change.name.as_deref().map(fold);
    if let Some(key) = &key {
        let taken: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM tag_namespaces WHERE name_key = ?1 AND id != ?2)",
            params![key, id],
            |row| row.get(0),
        )?;
        if taken {
            return Ok(NamespaceUpdate::NameTaken);
        }
    }
    let changed = tx.execute(
        "UPDATE tag_namespaces SET name = coalesce(?2, name), name_key = coalesce(?3, name_key),
                one_value = coalesce(?4, one_value), color = coalesce(?5, color)
         WHERE id = ?1",
        params![id, change.name, key, change.one_value, change.color],
    )?;
    tx.commit()?;
    Ok(if changed == 0 {
        NamespaceUpdate::NotFound
    } else {
        NamespaceUpdate::Done
    })
}

// ── Files' tags ──────────────────────────────────────────────────────────────

/// Put a tag on a file; in a one-value namespace, instead of its others.
fn put(
    conn: &Connection,
    path: &str,
    tag: i64,
    namespace: i64,
    now: i64,
) -> Result<(), UserDataError> {
    conn.execute(
        "DELETE FROM file_tags WHERE path = ?1 AND tag_id IN (
             SELECT t.id FROM tags t JOIN tag_namespaces n ON n.id = t.namespace_id
             WHERE n.id = ?2 AND n.one_value = 1 AND t.id != ?3)",
        params![path, namespace, tag],
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO file_tags (path, tag_id, added_at) VALUES (?1, ?2, ?3)",
        params![path, tag, now],
    )?;
    Ok(())
}

/// Take the tags `remove` off the files, then put `add` on (created when
/// new).
pub fn apply(
    conn: &mut Connection,
    files: &[(String, FavoriteInfo)],
    add: &[TagName],
    remove: &[i64],
    now: i64,
) -> Result<(), UserDataError> {
    let tx = conn.transaction()?;
    let added = add
        .iter()
        .map(|name| ensure_tag(&tx, name, now))
        .collect::<Result<Vec<_>, _>>()?;
    let removed = json_list(remove);
    for (path, info) in files {
        tx.execute(
            "DELETE FROM file_tags WHERE path = ?1
                AND tag_id IN (SELECT value FROM json_each(?2))",
            params![path, removed],
        )?;
        for (tag, namespace) in &added {
            put(&tx, path, *tag, *namespace, now)?;
        }
        if !added.is_empty() {
            upsert_file(&tx, path, info)?;
        }
    }
    drop_untagged_files(&tx)?;
    tx.commit()?;
    Ok(())
}

/// The tags of each file of `paths` (those without any left out), in the
/// order of [`all`].
pub fn of_files(
    conn: &Connection,
    paths: &[String],
) -> Result<HashMap<String, Vec<i64>>, UserDataError> {
    let mut statement = conn.prepare(
        "SELECT ft.path, t.id FROM file_tags ft JOIN tags t ON t.id = ft.tag_id
         LEFT JOIN tag_namespaces n ON n.id = t.namespace_id
         WHERE ft.path IN (SELECT value FROM json_each(?1))
         ORDER BY t.namespace_id != 0, n.name_key, t.name_key",
    )?;
    let rows = statement.query_map([json_list(paths)], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
    })?;
    let mut found: HashMap<String, Vec<i64>> = HashMap::new();
    for row in rows {
        let (path, tag) = row?;
        found.entry(path).or_default().push(tag);
    }
    Ok(found)
}

/// The files with any of the tags `ids`, under whatever root.
pub fn paths_with(conn: &Connection, ids: &[i64]) -> Result<Vec<String>, UserDataError> {
    let mut statement = conn.prepare(
        "SELECT DISTINCT path FROM file_tags WHERE tag_id IN (SELECT value FROM json_each(?1))",
    )?;
    let rows = statement.query_map([json_list(ids)], |row| row.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Each file with a tag of the namespace `id`, once per tag of it: its
/// path, the tag's id and name.
pub fn of_namespace(
    conn: &Connection,
    id: i64,
) -> Result<Vec<(String, i64, String)>, UserDataError> {
    let mut statement = conn.prepare(
        "SELECT ft.path, t.id, t.name FROM file_tags ft JOIN tags t ON t.id = ft.tag_id
         WHERE t.namespace_id = ?1",
    )?;
    let rows = statement.query_map([id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

// ── Tagged files ─────────────────────────────────────────────────────────────

const FILE_COLUMNS: &str =
    "path, title, artist, content_hash, note_hist, measure_count, title_norm,
     artist_norm";

fn read_file(row: &rusqlite::Row<'_>) -> rusqlite::Result<TaggedFile> {
    let path: String = row.get(0)?;
    let note_hist: Option<Vec<u8>> = row.get(4)?;
    Ok(TaggedFile {
        fingerprint: fingerprint_from_columns(
            &path,
            row.get(3)?,
            note_hist.as_deref(),
            row.get(5)?,
            row.get(6)?,
            row.get(7)?,
        ),
        title: row.get(1)?,
        artist: row.get(2)?,
        path,
    })
}

/// Record what's known of a tagged file.
pub fn upsert_file(
    conn: &Connection,
    path: &str,
    info: &FavoriteInfo,
) -> Result<(), UserDataError> {
    let (hash, note_hist, measure_count, title_norm, artist_norm) =
        fingerprint_columns(info.fingerprint.as_ref());
    conn.execute(
        "INSERT INTO tagged_files (path, title, artist, content_hash, note_hist, measure_count,
                                   title_norm, artist_norm)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(path) DO UPDATE SET
            title = excluded.title, artist = excluded.artist,
            content_hash = excluded.content_hash, note_hist = excluded.note_hist,
            measure_count = excluded.measure_count, title_norm = excluded.title_norm,
            artist_norm = excluded.artist_norm",
        params![
            path,
            info.title,
            info.artist,
            hash,
            note_hist,
            measure_count,
            title_norm,
            artist_norm
        ],
    )?;
    Ok(())
}

pub fn file(conn: &Connection, path: &str) -> Result<Option<TaggedFile>, UserDataError> {
    Ok(conn
        .query_row(
            &format!("SELECT {FILE_COLUMNS} FROM tagged_files WHERE path = ?1"),
            [path],
            read_file,
        )
        .optional()?)
}

/// Every file with tags under `root`, by path.
pub fn files_under(conn: &Connection, root: &Path) -> Result<Vec<TaggedFile>, UserDataError> {
    let (lower, upper) = root_range(root);
    let mut statement = conn.prepare(&format!(
        "SELECT {FILE_COLUMNS} FROM tagged_files WHERE path >= ?1 AND path < ?2 ORDER BY path"
    ))?;
    let rows = statement.query_map([lower, upper], read_file)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Take every tag off the file `path` (gone for good); how many it had.
pub fn forget_file(conn: &mut Connection, path: &str) -> Result<usize, UserDataError> {
    let tx = conn.transaction()?;
    let removed = tx.execute("DELETE FROM file_tags WHERE path = ?1", [path])?;
    tx.execute("DELETE FROM tagged_files WHERE path = ?1", [path])?;
    tx.commit()?;
    Ok(removed)
}

/// Make the tags of the file `from` follow it to `to`, beside those `to`
/// has (which keeps its own in a one-value namespace), with what's known
/// of it now; how many `from` had.
pub fn relocate(
    conn: &mut Connection,
    from: &str,
    to: &str,
    info: &FavoriteInfo,
) -> Result<usize, UserDataError> {
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT OR IGNORE INTO file_tags (path, tag_id, added_at)
         SELECT ?2, ft.tag_id, ft.added_at FROM file_tags ft JOIN tags t ON t.id = ft.tag_id
         WHERE ft.path = ?1 AND NOT EXISTS (
             SELECT 1 FROM file_tags own JOIN tags ot ON ot.id = own.tag_id
             JOIN tag_namespaces n ON n.id = ot.namespace_id AND n.one_value = 1
             WHERE own.path = ?2 AND ot.namespace_id = t.namespace_id)",
        params![from, to],
    )?;
    let moved = if from == to {
        tx.query_row(
            "SELECT count(*) FROM file_tags WHERE path = ?1",
            [from],
            |row| row.get::<_, i64>(0),
        )
        .map(|count| usize::try_from(count).unwrap_or(0))?
    } else {
        tx.execute("DELETE FROM tagged_files WHERE path = ?1", [from])?;
        tx.execute("DELETE FROM file_tags WHERE path = ?1", [from])?
    };
    upsert_file(&tx, to, info)?;
    tx.commit()?;
    Ok(moved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::userdata::tests::memory_db;

    fn info(title: &str) -> FavoriteInfo {
        FavoriteInfo {
            title: title.to_owned(),
            artist: None,
            fingerprint: None,
        }
    }

    fn name(text: &str) -> TagName {
        match text.split_once(':') {
            Some((namespace, name)) => TagName {
                namespace: Some(namespace.to_owned()),
                name: name.to_owned(),
            },
            None => TagName {
                namespace: None,
                name: text.to_owned(),
            },
        }
    }

    fn tag(conn: &mut Connection, path: &str, names: &[&str]) -> Result<(), UserDataError> {
        let names: Vec<TagName> = names.iter().map(|text| name(text)).collect();
        apply(conn, &[(path.to_owned(), info("A"))], &names, &[], 1)
    }

    /// The file's tags as written.
    fn written(conn: &Connection, path: &str) -> Result<Vec<String>, UserDataError> {
        let spaces = namespaces(conn)?;
        let tags = all(conn)?;
        let ids = of_files(conn, &[path.to_owned()])?
            .remove(path)
            .unwrap_or_default();
        Ok(ids
            .iter()
            .filter_map(|id| tags.iter().find(|tag| tag.id == *id))
            .map(|tag| {
                let space = spaces.iter().find(|space| Some(space.id) == tag.namespace);
                space.map_or(tag.name.clone(), |space| {
                    format!("{}:{}", space.name, tag.name)
                })
            })
            .collect())
    }

    fn id_of(conn: &Connection, name: &str) -> Result<i64, UserDataError> {
        Ok(all(conn)?
            .into_iter()
            .find(|tag| tag.name == name)
            .map_or(-1, |tag| tag.id))
    }

    fn namespace_of(conn: &Connection, name: &str) -> Result<i64, UserDataError> {
        Ok(namespaces(conn)?
            .into_iter()
            .find(|space| space.name == name)
            .map_or(-1, |space| space.id))
    }

    const ONE_VALUE: NamespaceChange = NamespaceChange {
        name: None,
        one_value: Some(true),
        color: None,
    };

    #[test]
    fn tags_are_created_once_whatever_the_case() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        tag(&mut conn, "/m/a.gp5", &["ambiance:Calm", "to learn"])?;
        tag(&mut conn, "/m/b.gp5", &["Ambiance:calm", "Été"])?;
        tag(&mut conn, "/m/c.gp5", &["ete"])?;
        assert_eq!(
            written(&conn, "/m/a.gp5")?,
            ["to learn", "ambiance:Calm"],
            "plain tags first"
        );
        assert_eq!(written(&conn, "/m/b.gp5")?, ["Été", "ambiance:Calm"]);
        assert_eq!(written(&conn, "/m/c.gp5")?, ["Été"]);
        assert_eq!(all(&conn)?.len(), 3);
        assert_eq!(namespaces(&conn)?.len(), 1);
        let counts = file_counts(&conn, Path::new("/m"))?;
        assert_eq!(counts.get(&id_of(&conn, "Calm")?), Some(&2));
        assert!(file_counts(&conn, Path::new("/other"))?.is_empty());
        Ok(())
    }

    #[test]
    fn new_namespaces_take_the_colors_in_turn() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        for index in 0..=COLORS.len() {
            tag(&mut conn, "/m/a.gp5", &[&format!("space{index:02}:x")])?;
        }
        let colors: Vec<String> = namespaces(&conn)?
            .into_iter()
            .map(|space| space.color)
            .collect();
        assert_eq!(colors[..COLORS.len()], *COLORS);
        assert_eq!(colors[COLORS.len()], COLORS[0], "then from the start");
        Ok(())
    }

    #[test]
    fn a_tag_taken_off_stays_in_the_catalog() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        tag(&mut conn, "/m/a.gp5", &["ambiance:calm"])?;
        let calm = id_of(&conn, "calm")?;
        apply(
            &mut conn,
            &[("/m/a.gp5".to_owned(), info("A"))],
            &[],
            &[calm],
            2,
        )?;
        assert!(written(&conn, "/m/a.gp5")?.is_empty());
        assert_eq!(file(&conn, "/m/a.gp5")?, None, "no tags, not tracked");
        assert_eq!(all(&conn)?.len(), 1);
        assert_eq!(remove(&mut conn, calm)?, Some(0));
        assert!(namespaces(&conn)?.is_empty(), "the namespace went with it");
        assert_eq!(remove(&mut conn, calm)?, None);
        Ok(())
    }

    #[test]
    fn a_one_value_namespace_replaces_its_tag() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        tag(&mut conn, "/m/a.gp5", &["band:testing", "band:live", "x"])?;
        let band = namespace_of(&conn, "band")?;
        assert!(several_values(&conn, Path::new("/m"))?.is_empty());
        assert_eq!(
            update_namespace(&mut conn, band, &ONE_VALUE)?,
            NamespaceUpdate::Done
        );
        assert_eq!(
            written(&conn, "/m/a.gp5")?.len(),
            3,
            "turning it on removes nothing"
        );
        assert_eq!(
            several_values(&conn, Path::new("/m"))?,
            HashMap::from([(band, 1)])
        );
        tag(&mut conn, "/m/a.gp5", &["band:approved"])?;
        assert_eq!(written(&conn, "/m/a.gp5")?, ["x", "band:approved"]);
        assert!(several_values(&conn, Path::new("/m"))?.is_empty());
        Ok(())
    }

    #[test]
    fn renaming_onto_a_tag_merges_the_two() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        tag(&mut conn, "/m/a.gp5", &["mood:quiet"])?;
        tag(&mut conn, "/m/b.gp5", &["mood:quiet", "ambiance:calm"])?;
        let quiet = id_of(&conn, "quiet")?;
        let calm = id_of(&conn, "calm")?;
        assert_eq!(
            rename(&mut conn, quiet, &name("ambiance:CALM"))?,
            Renamed::Merged(calm)
        );
        assert_eq!(written(&conn, "/m/a.gp5")?, ["ambiance:calm"]);
        assert_eq!(written(&conn, "/m/b.gp5")?, ["ambiance:calm"]);
        assert_eq!(namespaces(&conn)?.len(), 1, "mood is gone");
        assert_eq!(
            rename(&mut conn, quiet, &name("z"))?,
            Renamed::NotFound,
            "the merged tag's id is gone"
        );
        Ok(())
    }

    #[test]
    fn renaming_changes_case_and_namespace() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        tag(&mut conn, "/m/a.gp5", &["calm"])?;
        let calm = id_of(&conn, "calm")?;
        assert_eq!(
            rename(&mut conn, calm, &name("Calm"))?,
            Renamed::Renamed,
            "its own name in another case"
        );
        rename(&mut conn, calm, &name("ambiance:Calm"))?;
        assert_eq!(written(&conn, "/m/a.gp5")?, ["ambiance:Calm"]);
        Ok(())
    }

    #[test]
    fn a_namespace_keeps_a_name_of_its_own() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        tag(&mut conn, "/m/a.gp5", &["band:x", "mood:y"])?;
        let band = namespace_of(&conn, "band")?;
        let renamed = |name: &str| NamespaceChange {
            name: Some(name.to_owned()),
            color: Some("red".to_owned()),
            one_value: None,
        };
        assert_eq!(
            update_namespace(&mut conn, band, &renamed("MOOD"))?,
            NamespaceUpdate::NameTaken
        );
        assert_eq!(
            update_namespace(&mut conn, band, &renamed("Group"))?,
            NamespaceUpdate::Done
        );
        assert_eq!(
            update_namespace(&mut conn, 99, &ONE_VALUE)?,
            NamespaceUpdate::NotFound
        );
        let spaces = namespaces(&conn)?;
        assert_eq!(
            spaces[0],
            Namespace {
                id: band,
                name: "Group".to_owned(),
                one_value: false,
                color: "red".to_owned()
            }
        );
        Ok(())
    }

    #[test]
    fn a_moved_file_takes_its_tags_along() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        tag(&mut conn, "/m/a.gp5", &["x", "band:testing", "mood:calm"])?;
        tag(&mut conn, "/m/b.gp5", &["x", "band:approved", "mood:sad"])?;
        let band = namespace_of(&conn, "band")?;
        update_namespace(&mut conn, band, &ONE_VALUE)?;
        assert_eq!(relocate(&mut conn, "/m/a.gp5", "/m/b.gp5", &info("B"))?, 3);
        assert_eq!(
            written(&conn, "/m/b.gp5")?,
            ["x", "band:approved", "mood:calm", "mood:sad"],
            "its own one value stays"
        );
        let files = files_under(&conn, Path::new("/m"))?;
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].title, "B");
        assert_eq!(
            relocate(&mut conn, "/m/b.gp5", "/m/b.gp5", &info("B2"))?,
            4,
            "where it already is: nothing lost"
        );
        assert_eq!(written(&conn, "/m/b.gp5")?.len(), 4);
        assert_eq!(forget_file(&mut conn, "/m/b.gp5")?, 4);
        assert!(files_under(&conn, Path::new("/m"))?.is_empty());
        Ok(())
    }

    #[test]
    fn files_are_found_by_tag_and_namespace() -> Result<(), UserDataError> {
        let mut conn = memory_db();
        tag(&mut conn, "/m/a.gp5", &["mood:calm", "mood:sad"])?;
        tag(&mut conn, "/m/b.gp5", &["mood:sad", "x"])?;
        let mut paths = paths_with(&conn, &[id_of(&conn, "calm")?, id_of(&conn, "sad")?])?;
        paths.sort();
        assert_eq!(paths, ["/m/a.gp5", "/m/b.gp5"]);
        assert!(paths_with(&conn, &[0])?.is_empty());
        assert_eq!(of_namespace(&conn, namespace_of(&conn, "mood")?)?.len(), 3);
        Ok(())
    }
}
