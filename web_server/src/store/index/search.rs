//! Searching the index: free text through FTS5, exact filters on the rest,
//! artist and album also by text anywhere in them (with suggestions).
//! Only readable files under the current root are found.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::functions::FunctionFlags;
use rusqlite::types::Value;
use rusqlite::{Connection, params, params_from_iter};
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use super::melody::{NotePattern, bar_marks_from_blob};
use super::record::TrackRecord;
use super::store::style_from_row;
use super::{IndexError, root_range};

pub const DEFAULT_LIMIT: u32 = 50;
pub const MAX_LIMIT: u32 = 200;
pub const DEFAULT_SUGGEST_LIMIT: u32 = 20;
pub const MAX_SUGGEST_LIMIT: u32 = 50;
/// Marks around a matched word in a snippet (STX / ETX): plain text can't
/// contain them, so the client can highlight without parsing HTML.
pub const MATCH_START: char = '\u{2}';
pub const MATCH_END: char = '\u{3}';

/// What to search for; every given filter must match.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SearchParams {
    /// Free text: each word matches the start of a word in the title,
    /// artist, album, author, track names or instruments.
    pub q: Option<String>,
    /// This artist exactly (a picked suggestion).
    pub artist: Option<String>,
    pub album: Option<String>,
    /// Text anywhere in the artist, case and accents ignored.
    pub artist_contains: Option<String>,
    pub album_contains: Option<String>,
    /// A track with this tuning name.
    pub tuning: Option<String>,
    /// A track of this instrument family.
    pub family: Option<String>,
    /// `true`: a track has lyrics; `false`: none has.
    pub has_lyrics: Option<bool>,
    /// Only the user's favorites.
    pub only_favorites: bool,
    /// Consecutive notes of a track's melody line.
    pub notes: Option<NotePattern>,
    /// Sorted by group first (relevance inside), with the groups' counts.
    pub group: Option<GroupBy>,
    pub limit: u32,
    pub offset: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SearchHit {
    pub path: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub year: Option<u16>,
    pub format: String,
    pub measure_count: Option<u16>,
    pub tracks: Vec<TrackRecord>,
    /// The matched text, words between [`MATCH_START`] and [`MATCH_END`];
    /// `None` without free text.
    pub snippet: Option<String>,
    /// One of the user's favorites.
    pub favorite: bool,
    /// The tracks whose melody has the searched notes, in track order;
    /// empty without a note search.
    pub note_matches: Vec<NoteMatch>,
    /// The album whose cover the row shows (MusicBrainz), set by the HTTP
    /// layer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
}

/// Where a track first plays the searched notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct NoteMatch {
    /// Track index.
    pub track: u8,
    /// 1-based bar number.
    pub bar: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SearchResults {
    /// Matches in all, beyond this page.
    pub total: u64,
    pub results: Vec<SearchHit>,
    /// With a grouping: how many matches each group of this page has in
    /// all (beyond the page); empty without one.
    pub groups: Vec<GroupCount>,
}

/// How results are grouped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupBy {
    Artist,
    /// Artist, then album.
    Album,
    /// Newest first.
    Year,
}

impl GroupBy {
    /// The group of a file, as SQL: `""` for none (an album's key is
    /// "artist␟album", U+001F between).
    fn key_sql(self) -> &'static str {
        match self {
            Self::Artist => "coalesce(f.artist, '')",
            Self::Album => "coalesce(f.artist, '') || char(31) || coalesce(f.album, '')",
            Self::Year => "coalesce(CAST(f.year AS TEXT), '')",
        }
    }

    /// The same key for a hit.
    pub fn key(self, hit: &SearchHit) -> String {
        let artist = hit.artist.as_deref().unwrap_or("");
        match self {
            Self::Artist => artist.to_owned(),
            Self::Album => format!("{artist}\u{1f}{}", hit.album.as_deref().unwrap_or("")),
            Self::Year => hit.year.map(|year| year.to_string()).unwrap_or_default(),
        }
    }

    /// The order of the groups (those without a value last).
    fn order_sql(self) -> &'static str {
        match self {
            Self::Artist => "f.artist IS NULL, f.artist COLLATE NOCASE, f.artist",
            Self::Album => {
                "f.artist IS NULL, f.artist COLLATE NOCASE, f.artist, \
                 f.album IS NULL, f.album COLLATE NOCASE, f.album"
            }
            Self::Year => "f.year IS NULL, f.year DESC",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GroupCount {
    /// As [`GroupBy::key`].
    pub key: String,
    pub count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FacetCount {
    pub value: String,
    /// Files with this value.
    pub count: u64,
}

/// The small filter lists; artists and albums are too many to list, they
/// come as [`suggest`]ions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Facets {
    pub tunings: Vec<FacetCount>,
    pub families: Vec<FacetCount>,
}

/// A column suggested as the user types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggestField {
    Artist,
    Album,
}

impl SuggestField {
    fn column(self) -> &'static str {
        match self {
            Self::Artist => "artist",
            Self::Album => "album",
        }
    }
}

/// What to suggest: values of `field` with `text` anywhere in them.
#[derive(Debug, Clone, PartialEq)]
pub struct SuggestParams {
    pub field: SuggestField,
    /// Empty: the most used values.
    pub text: String,
    /// Albums of this artist only (exactly, or by text in it); ignored
    /// when suggesting artists.
    pub artist: Option<String>,
    pub artist_contains: Option<String>,
    pub limit: u32,
}

/// Lower case without accents or ligatures ("Beyoncé" → "beyonce",
/// "ﬁre" → "fire"), to find typed text anywhere in a name.
pub fn fold(text: &str) -> String {
    text.nfkd()
        .filter(|character| !is_combining_mark(*character))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Make [`fold`] callable from SQL as `fold(text)` (NULL stays NULL).
pub fn register_functions(conn: &Connection) -> Result<(), IndexError> {
    conn.create_scalar_function(
        "fold",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |context| Ok(context.get::<Option<String>>(0)?.map(|text| fold(&text))),
    )?;
    Ok(())
}

/// The FTS5 query for typed text: every word with a letter or digit, as a
/// quoted prefix term (so quotes and operators are just text), all
/// required. `None` when nothing is left to search for.
pub fn fts_query(text: &str) -> Option<String> {
    let terms: Vec<String> = text
        .split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .map(|word| format!("\"{}\"*", word.replace('"', "\"\"")))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}

/// A trimmed, non-empty filter value.
pub fn clean(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// `f.{column}` has the (folded) text anywhere: each distinct value is
/// folded once (its index lists them), not each file's.
fn contains_clause(column: &str) -> String {
    format!(
        "f.{column} IN (SELECT value FROM (SELECT DISTINCT {column} AS value FROM files
         WHERE {column} IS NOT NULL) WHERE instr(fold(value), ?) > 0)"
    )
}

const TRACK_EXISTS: &str = "EXISTS (SELECT 1 FROM tracks t WHERE t.file_id = f.id AND";

/// Search the index; `favorites` (the user's favorite paths) marks the hits
/// and, with `only_favorites`, limits them.
pub fn search(
    conn: &Connection,
    root: &Path,
    params: &SearchParams,
    favorites: &HashSet<String>,
) -> Result<SearchResults, IndexError> {
    let mut values: Vec<Value> = Vec::new();
    let text = params.q.as_deref().and_then(fts_query);
    let from = if let Some(text) = &text {
        values.push(Value::Text(text.clone()));
        "files f JOIN files_fts ON files_fts.rowid = f.id AND files_fts MATCH ?"
    } else {
        "files f"
    };
    let mut clauses = vec![
        "f.error IS NULL".to_owned(),
        "f.path >= ? AND f.path < ?".to_owned(),
    ];
    let (lower, upper) = root_range(root);
    values.push(Value::Text(lower));
    values.push(Value::Text(upper));
    let mut filter = |clause: String, value: &Option<String>| {
        if let Some(value) = value {
            clauses.push(clause);
            values.push(Value::Text(value.clone()));
        }
    };
    filter("f.artist = ?".to_owned(), &params.artist);
    filter("f.album = ?".to_owned(), &params.album);
    let folded = |value: &Option<String>| value.as_deref().map(fold);
    filter(contains_clause("artist"), &folded(&params.artist_contains));
    filter(contains_clause("album"), &folded(&params.album_contains));
    filter(format!("{TRACK_EXISTS} t.tuning_name = ?)"), &params.tuning);
    filter(format!("{TRACK_EXISTS} t.family = ?)"), &params.family);
    match params.has_lyrics {
        Some(true) => clauses.push(format!("{TRACK_EXISTS} t.has_lyrics = 1)")),
        Some(false) => clauses.push(format!("NOT {TRACK_EXISTS} t.has_lyrics = 1)")),
        None => {}
    }
    if let Some(pattern) = &params.notes {
        // The column name is one of two constants, never user text.
        clauses.push(format!(
            "{TRACK_EXISTS} instr(t.{}, ?) > 0)",
            pattern.column()
        ));
        values.push(Value::Text(pattern.needle.clone()));
    }
    if params.only_favorites {
        // One parameter whatever the number of favorites: a JSON array.
        let list: Vec<&String> = favorites.iter().collect();
        clauses.push("f.path IN (SELECT value FROM json_each(?))".to_owned());
        values.push(Value::Text(
            serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_owned()),
        ));
    }
    let condition = clauses.join(" AND ");

    let total: i64 = conn.query_row(
        &format!("SELECT count(*) FROM {from} WHERE {condition}"),
        params_from_iter(values.iter()),
        |row| row.get(0),
    )?;

    let (snippet, relevance) = if text.is_some() {
        (
            format!("snippet(files_fts, -1, '{MATCH_START}', '{MATCH_END}', '…', 10)"),
            "bm25(files_fts), f.path",
        )
    } else {
        (
            "NULL".to_owned(),
            "lower(coalesce(f.artist, '')), lower(coalesce(f.album, '')), lower(f.title), f.path",
        )
    };
    let order = match params.group {
        Some(group) => format!("{}, {relevance}", group.order_sql()),
        None => relevance.to_owned(),
    };
    // The filters' values, again for the groups' counts.
    let condition_values = values.clone();
    let limit = params.limit.clamp(1, MAX_LIMIT);
    values.push(Value::Integer(i64::from(limit)));
    values.push(Value::Integer(i64::from(params.offset)));
    let mut statement = conn.prepare(&format!(
        "SELECT f.id, f.path, f.title, f.artist, f.album, f.format, f.measure_count, {snippet}, f.year
         FROM {from} WHERE {condition} ORDER BY {order} LIMIT ? OFFSET ?"
    ))?;
    let rows = statement.query_map(params_from_iter(values.iter()), |row| {
        Ok((
            row.get::<_, i64>(0)?,
            SearchHit {
                path: row.get(1)?,
                title: row.get(2)?,
                artist: row.get(3)?,
                album: row.get(4)?,
                year: row.get(8)?,
                format: row.get(5)?,
                measure_count: row.get(6)?,
                tracks: Vec::new(),
                snippet: row.get(7)?,
                favorite: false,
                note_matches: Vec::new(),
                cover: None,
            },
        ))
    })?;
    let hits: Vec<(i64, SearchHit)> = rows.collect::<Result<_, _>>()?;
    let ids: Vec<i64> = hits.iter().map(|(id, _)| *id).collect();
    let mut tracks = tracks_of(conn, &ids)?;
    let mut note_matches = match &params.notes {
        Some(pattern) => note_matches_of(conn, &ids, pattern)?,
        None => HashMap::new(),
    };
    let results: Vec<SearchHit> = hits
        .into_iter()
        .map(|(id, mut hit)| {
            hit.tracks = tracks.remove(&id).unwrap_or_default();
            hit.favorite = favorites.contains(&hit.path);
            hit.note_matches = note_matches.remove(&id).unwrap_or_default();
            hit
        })
        .collect();
    let groups = match params.group {
        Some(group) => group_counts(conn, group, &results, from, &condition, condition_values)?,
        None => Vec::new(),
    };
    Ok(SearchResults {
        total: u64::try_from(total).unwrap_or(0),
        results,
        groups,
    })
}

/// How many matches the groups of `hits` have in all, in page order: one
/// query, the keys as a JSON array.
fn group_counts(
    conn: &Connection,
    group: GroupBy,
    hits: &[SearchHit],
    from: &str,
    condition: &str,
    mut values: Vec<Value>,
) -> Result<Vec<GroupCount>, IndexError> {
    let mut keys: Vec<String> = Vec::new();
    for hit in hits {
        let key = group.key(hit);
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    let key_sql = group.key_sql();
    values.push(Value::Text(
        serde_json::to_string(&keys).unwrap_or_else(|_| "[]".to_owned()),
    ));
    let mut statement = conn.prepare(&format!(
        "SELECT {key_sql}, count(*) FROM {from}
         WHERE {condition} AND {key_sql} IN (SELECT value FROM json_each(?))
         GROUP BY 1"
    ))?;
    let rows = statement.query_map(params_from_iter(values.iter()), |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
    })?;
    let counts: HashMap<String, i64> = rows.collect::<Result<_, _>>()?;
    Ok(keys
        .into_iter()
        .map(|key| GroupCount {
            count: counts
                .get(&key)
                .and_then(|count| u64::try_from(*count).ok())
                .unwrap_or(0),
            key,
        })
        .collect())
}

/// The tracks of the files `file_ids`, by file id, in track order: one
/// query for a whole result page (the ids go in as one JSON array).
fn tracks_of(
    conn: &Connection,
    file_ids: &[i64],
) -> Result<HashMap<i64, Vec<TrackRecord>>, IndexError> {
    let mut by_file: HashMap<i64, Vec<TrackRecord>> = HashMap::new();
    if file_ids.is_empty() {
        return Ok(by_file);
    }
    let ids = serde_json::to_string(file_ids).unwrap_or_else(|_| "[]".to_owned());
    let mut statement = conn.prepare_cached(
        "SELECT file_id, idx, name, instrument, family, tuning_name, string_count, capo,
                is_percussion, has_tab, has_lyrics, has_chords, fill_ratio,
                single_ratio, chord_ratio, arpeggio_ratio, thumb_bass_ratio
         FROM tracks WHERE file_id IN (SELECT value FROM json_each(?1))
         ORDER BY file_id, idx",
    )?;
    let rows = statement.query_map([ids], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            TrackRecord {
                index: row.get(1)?,
                name: row.get(2)?,
                instrument: row.get(3)?,
                family: row.get(4)?,
                tuning_name: row.get(5)?,
                string_count: row.get(6)?,
                capo: row.get(7)?,
                is_percussion: row.get(8)?,
                has_tab: row.get(9)?,
                has_lyrics: row.get(10)?,
                has_chords: row.get(11)?,
                fill_ratio: row.get::<_, f64>(12)? as f32,
                style: style_from_row(row, 13)?,
                melody: None,
            },
        ))
    })?;
    for row in rows {
        let (file_id, track) = row?;
        by_file.entry(file_id).or_default().push(track);
    }
    Ok(by_file)
}

/// The tracks of the files `file_ids` playing `pattern`, with the bar of
/// their first match, by file id, in track order.
fn note_matches_of(
    conn: &Connection,
    file_ids: &[i64],
    pattern: &NotePattern,
) -> Result<HashMap<i64, Vec<NoteMatch>>, IndexError> {
    let mut by_file: HashMap<i64, Vec<NoteMatch>> = HashMap::new();
    if file_ids.is_empty() {
        return Ok(by_file);
    }
    let ids = serde_json::to_string(file_ids).unwrap_or_else(|_| "[]".to_owned());
    let column = pattern.column();
    let mut statement = conn.prepare_cached(&format!(
        "SELECT file_id, idx, {column}, melody_bars FROM tracks
         WHERE file_id IN (SELECT value FROM json_each(?1)) AND instr({column}, ?2) > 0
         ORDER BY file_id, idx"
    ))?;
    let rows = statement.query_map(params![ids, pattern.needle], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, u8>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, Option<Vec<u8>>>(3)?,
        ))
    })?;
    for row in rows {
        let (file_id, track, text, bars) = row?;
        let marks = bar_marks_from_blob(bars.as_deref().unwrap_or_default());
        if let Some(bar) = pattern.first_bar(&text, &marks) {
            by_file.entry(file_id).or_default().push(NoteMatch {
                track,
                bar: bar.saturating_add(1),
            });
        }
    }
    Ok(by_file)
}

fn facet(
    conn: &Connection,
    sql: &str,
    (lower, upper): (&str, &str),
) -> Result<Vec<FacetCount>, IndexError> {
    let mut statement = conn.prepare(sql)?;
    let rows = statement.query_map([lower, upper], |row| {
        Ok(FacetCount {
            value: row.get(0)?,
            count: u64::try_from(row.get::<_, i64>(1)?).unwrap_or(0),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

const UNDER_ROOT: &str = "f.error IS NULL AND f.path >= ?1 AND f.path < ?2";

/// Up to `limit` values of the field with the text anywhere in them (case
/// and accents ignored), with their file counts: those starting with it
/// first, then the most used.
pub fn suggest(
    conn: &Connection,
    root: &Path,
    params: &SuggestParams,
) -> Result<Vec<FacetCount>, IndexError> {
    let (lower, upper) = root_range(root);
    let typed = fold(params.text.trim());
    let mut values = vec![
        Value::Text(lower),
        Value::Text(upper),
        Value::Text(typed.clone()),
    ];
    let mut clauses = String::new();
    if params.field == SuggestField::Album {
        if let Some(artist) = &params.artist {
            values.push(Value::Text(artist.clone()));
            clauses.push_str(&format!(" AND f.artist = ?{}", values.len()));
        }
        if let Some(artist) = &params.artist_contains {
            values.push(Value::Text(fold(artist)));
            clauses.push_str(&format!(
                " AND {}",
                contains_clause("artist").replace(" ?)", &format!(" ?{})", values.len()))
            ));
        }
    }
    values.push(Value::Integer(i64::from(
        params.limit.clamp(1, MAX_SUGGEST_LIMIT),
    )));
    let limit = values.len();
    // Grouped first, then each distinct value folded once (materialized, so
    // the position isn't computed again for the order); nothing to fold
    // when nothing is typed.
    let column = params.field.column();
    let position = if typed.is_empty() {
        "1 + 0 * length(?3)"
    } else {
        "instr(fold(value), ?3)"
    };
    let sql = format!(
        "WITH grouped AS (
             SELECT f.{column} AS value, count(*) AS files FROM files f
             WHERE {UNDER_ROOT} AND f.{column} IS NOT NULL AND f.{column} != ''{clauses}
             GROUP BY f.{column}),
         matched AS MATERIALIZED (SELECT value, files, {position} AS position FROM grouped)
         SELECT value, files FROM matched WHERE position > 0
         ORDER BY position = 1 DESC, files DESC, value COLLATE NOCASE
         LIMIT ?{limit}"
    );
    let mut statement = conn.prepare(&sql)?;
    let rows = statement.query_map(params_from_iter(values.iter()), |row| {
        Ok(FacetCount {
            value: row.get(0)?,
            count: u64::try_from(row.get::<_, i64>(1)?).unwrap_or(0),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The tunings and instrument families under the root, with how many files have
/// each, sorted by value.
pub fn facets(conn: &Connection, root: &Path) -> Result<Facets, IndexError> {
    let (lower, upper) = root_range(root);
    let range = (lower.as_str(), upper.as_str());
    let track_facet = |column: &str| {
        facet(
            conn,
            &format!(
                "SELECT t.{column}, count(DISTINCT f.id) FROM tracks t JOIN files f ON f.id = t.file_id
                 WHERE {UNDER_ROOT} AND t.{column} IS NOT NULL
                 GROUP BY t.{column} ORDER BY t.{column} COLLATE NOCASE"
            ),
            range,
        )
    };
    Ok(Facets {
        tunings: track_facet("tuning_name")?,
        families: track_facet("family")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::index::store::tests::{entry, failed, memory_db, track};
    use crate::store::index::store::write_entry;

    fn library() -> Connection {
        let conn = memory_db();
        let mut vocal = track(1, "Vocals", "Vocals");
        vocal.has_lyrics = Some(true);
        vocal.tuning_name = None;
        let mut drop_d = track(0, "Rhythm", "Guitar");
        drop_d.tuning_name = Some("Drop D".to_owned());
        let rows = [
            entry(
                "/music/metallica/master.gp5",
                "Master of Puppets",
                "Metallica",
                vec![track(0, "Lead", "Guitar"), vocal],
            ),
            entry("/music/metallica/one.gp5", "One", "Metallica", vec![drop_d]),
            entry(
                "/music/beyonce/halo.gp",
                "Halo",
                "Beyoncé",
                vec![track(0, "Keys", "Keys")],
            ),
            entry(
                "/elsewhere/other.gp5",
                "Master Plan",
                "Oasis",
                vec![track(0, "Lead", "Guitar")],
            ),
            failed("/music/broken.gp5"),
        ];
        for row in &rows {
            write_entry(&conn, row, 1).expect("write");
        }
        conn
    }

    fn find(conn: &Connection, params: SearchParams) -> Vec<String> {
        let params = SearchParams {
            limit: DEFAULT_LIMIT,
            ..params
        };
        search(conn, Path::new("/music"), &params, &HashSet::new())
            .expect("search")
            .results
            .into_iter()
            .map(|hit| hit.title)
            .collect()
    }

    fn text(q: &str) -> SearchParams {
        SearchParams {
            q: Some(q.to_owned()),
            ..SearchParams::default()
        }
    }

    fn suggested(conn: &Connection, params: SuggestParams) -> Vec<(String, u64)> {
        suggest(conn, Path::new("/music"), &params)
            .expect("suggest")
            .into_iter()
            .map(|facet| (facet.value, facet.count))
            .collect()
    }

    fn artists(typed: &str) -> SuggestParams {
        SuggestParams {
            field: SuggestField::Artist,
            text: typed.to_owned(),
            artist: None,
            artist_contains: None,
            limit: DEFAULT_SUGGEST_LIMIT,
        }
    }

    fn grouped(conn: &Connection, group: GroupBy, limit: u32) -> SearchResults {
        let params = SearchParams {
            group: Some(group),
            limit,
            ..SearchParams::default()
        };
        search(conn, Path::new("/music"), &params, &HashSet::new()).expect("search")
    }

    fn counts(results: &SearchResults) -> Vec<(String, u64)> {
        results
            .groups
            .iter()
            .map(|group| (group.key.clone(), group.count))
            .collect()
    }

    #[test]
    fn grouped_results_come_by_group_with_their_counts() {
        let conn = library();
        let by_artist = grouped(&conn, GroupBy::Artist, DEFAULT_LIMIT);
        let titles: Vec<&str> = by_artist
            .results
            .iter()
            .map(|hit| hit.title.as_str())
            .collect();
        assert_eq!(titles, ["Halo", "Master of Puppets", "One"]);
        assert_eq!(
            counts(&by_artist),
            [("Beyoncé".to_owned(), 1), ("Metallica".to_owned(), 2)]
        );
        // A page counts its groups in all: Metallica's second file is
        // beyond it.
        let first_page = grouped(&conn, GroupBy::Artist, 2);
        assert_eq!(counts(&first_page)[1], ("Metallica".to_owned(), 2));
        let by_album = grouped(&conn, GroupBy::Album, DEFAULT_LIMIT);
        assert_eq!(by_album.groups[0].key, "Beyoncé\u{1f}Beyoncé album");
        assert!(grouped_none_has_no_counts(&conn));
    }

    fn grouped_none_has_no_counts(conn: &Connection) -> bool {
        find(conn, SearchParams::default()).len() == 3
            && search(
                conn,
                Path::new("/music"),
                &SearchParams {
                    limit: DEFAULT_LIMIT,
                    ..SearchParams::default()
                },
                &HashSet::new(),
            )
            .is_ok_and(|results| results.groups.is_empty())
    }

    #[test]
    fn grouped_by_year_newest_first_unknown_last() {
        let conn = library();
        conn.execute_batch(
            "UPDATE files SET year = 1986 WHERE title = 'Master of Puppets';
             UPDATE files SET year = 2008 WHERE title = 'Halo';",
        )
        .expect("years");
        let by_year = grouped(&conn, GroupBy::Year, DEFAULT_LIMIT);
        let titles: Vec<&str> = by_year
            .results
            .iter()
            .map(|hit| hit.title.as_str())
            .collect();
        assert_eq!(titles, ["Halo", "Master of Puppets", "One"]);
        assert_eq!(by_year.results[0].year, Some(2008));
        assert_eq!(
            counts(&by_year),
            [
                ("2008".to_owned(), 1),
                ("1986".to_owned(), 1),
                (String::new(), 1)
            ]
        );
    }

    #[test]
    fn fold_drops_case_accents_and_ligatures() {
        assert_eq!(fold("Beyoncé"), "beyonce");
        assert_eq!(fold("MÖTLEY CRÜE"), "motley crue");
        assert_eq!(fold("ﬁre"), "fire");
        assert_eq!(fold("Ελλάδα"), "ελλαδα");
        assert_eq!(fold(""), "");
    }

    #[test]
    fn artist_and_album_match_text_anywhere() {
        let conn = library();
        let contains = |artist: Option<&str>, album: Option<&str>| SearchParams {
            artist_contains: artist.map(str::to_owned),
            album_contains: album.map(str::to_owned),
            ..SearchParams::default()
        };
        assert_eq!(find(&conn, contains(Some("ALLIC"), None)).len(), 2);
        assert_eq!(find(&conn, contains(Some("yonce"), None)), ["Halo"]);
        assert_eq!(find(&conn, contains(None, Some("cé alb"))), ["Halo"]);
        assert!(
            find(&conn, contains(Some("oasis"), None)).is_empty(),
            "outside the root"
        );
        assert!(find(&conn, contains(Some("allica"), Some("yonc"))).is_empty());
    }

    #[test]
    fn suggestions_start_with_the_text_then_the_most_used() {
        let conn = library();
        // Empty: the most used first.
        assert_eq!(
            suggested(&conn, artists("")),
            [("Metallica".to_owned(), 2), ("Beyoncé".to_owned(), 1)]
        );
        assert_eq!(
            suggested(&conn, artists("YONC")),
            [("Beyoncé".to_owned(), 1)]
        );
        // Both have an "e"; "e…" would start one, here neither does.
        assert_eq!(suggested(&conn, artists("e")).len(), 2);
        assert_eq!(
            suggested(&conn, artists("b"))[0],
            ("Beyoncé".to_owned(), 1),
            "starts with it, ahead of the more used"
        );
        assert!(
            suggested(&conn, artists("oasis")).is_empty(),
            "outside the root"
        );
        let one = SuggestParams {
            limit: 1,
            ..artists("")
        };
        assert_eq!(suggested(&conn, one).len(), 1);
    }

    #[test]
    fn album_suggestions_follow_the_artist() {
        let conn = library();
        let albums = |artist: Option<&str>, artist_contains: Option<&str>| SuggestParams {
            field: SuggestField::Album,
            text: "album".to_owned(),
            artist: artist.map(str::to_owned),
            artist_contains: artist_contains.map(str::to_owned),
            limit: DEFAULT_SUGGEST_LIMIT,
        };
        assert_eq!(suggested(&conn, albums(None, None)).len(), 2);
        assert_eq!(
            suggested(&conn, albums(Some("Metallica"), None)),
            [("Metallica album".to_owned(), 2)]
        );
        assert_eq!(
            suggested(&conn, albums(None, Some("beyonce"))),
            [("Beyoncé album".to_owned(), 1)]
        );
        // Artist suggestions ignore the artist filter.
        let artists_filtered = SuggestParams {
            artist: Some("Metallica".to_owned()),
            ..artists("")
        };
        assert_eq!(suggested(&conn, artists_filtered).len(), 2);
    }

    #[test]
    fn fts_queries_are_quoted_prefixes() {
        assert_eq!(
            fts_query("metal mast").as_deref(),
            Some("\"metal\"* \"mast\"*")
        );
        assert_eq!(
            fts_query("say \"hi\"").as_deref(),
            Some("\"say\"* \"\"\"hi\"\"\"*")
        );
        assert_eq!(
            fts_query("AND OR NOT").as_deref(),
            Some("\"AND\"* \"OR\"* \"NOT\"*")
        );
        assert_eq!(fts_query("  - & ! "), None);
        assert_eq!(fts_query(""), None);
    }

    #[test]
    fn clean_drops_blank_values() {
        assert_eq!(clean(Some("  ".to_owned())), None);
        assert_eq!(
            clean(Some(" Metallica ".to_owned())).as_deref(),
            Some("Metallica")
        );
        assert_eq!(clean(None), None);
    }

    #[test]
    fn without_criteria_lists_readable_files_under_the_root_by_artist() {
        let conn = library();
        // Not the failed file, not the one outside the root.
        assert_eq!(
            find(&conn, SearchParams::default()),
            ["Halo", "Master of Puppets", "One"]
        );
    }

    #[test]
    fn text_matches_word_prefixes_everywhere() {
        let conn = library();
        assert_eq!(find(&conn, text("metal mast")), ["Master of Puppets"]);
        assert_eq!(find(&conn, text("beyonce")), ["Halo"]);
        // Track names and instruments are searched too.
        assert_eq!(find(&conn, text("vocals")), ["Master of Puppets"]);
        assert_eq!(find(&conn, text("keys instrument")), ["Halo"]);
        // Operators and stray quotes are just text.
        assert!(find(&conn, text("\"unclosed OR")).is_empty());
        // Nothing searchable means no text criterion.
        assert_eq!(find(&conn, text("&&")).len(), 3);
    }

    #[test]
    fn text_results_carry_a_marked_snippet() -> Result<(), IndexError> {
        let conn = library();
        let params = SearchParams {
            limit: 10,
            ..text("puppets")
        };
        let results = search(&conn, Path::new("/music"), &params, &HashSet::new())?;
        let snippet = results.results[0].snippet.clone().unwrap_or_default();
        assert!(
            snippet.contains(&format!("{MATCH_START}Puppets{MATCH_END}")),
            "{snippet}"
        );
        Ok(())
    }

    #[test]
    fn filters_combine() {
        let conn = library();
        let artist = |name: &str| SearchParams {
            artist: Some(name.to_owned()),
            ..SearchParams::default()
        };
        assert_eq!(
            find(&conn, artist("Metallica")),
            ["Master of Puppets", "One"]
        );
        assert_eq!(
            find(
                &conn,
                SearchParams {
                    tuning: Some("Drop D".to_owned()),
                    ..artist("Metallica")
                }
            ),
            ["One"]
        );
        let family = SearchParams {
            family: Some("Keys".to_owned()),
            ..SearchParams::default()
        };
        assert_eq!(find(&conn, family), ["Halo"]);
        let album = SearchParams {
            album: Some("Beyoncé album".to_owned()),
            ..SearchParams::default()
        };
        assert_eq!(find(&conn, album), ["Halo"]);
    }

    #[test]
    fn has_lyrics_filters_both_ways() {
        let conn = library();
        let lyrics = |wanted| SearchParams {
            has_lyrics: Some(wanted),
            ..SearchParams::default()
        };
        assert_eq!(find(&conn, lyrics(true)), ["Master of Puppets"]);
        assert_eq!(find(&conn, lyrics(false)), ["Halo", "One"]);
    }

    #[test]
    fn pages_and_total() -> Result<(), IndexError> {
        let conn = library();
        let page = |offset| SearchParams {
            limit: 2,
            offset,
            ..SearchParams::default()
        };
        let first = search(&conn, Path::new("/music"), &page(0), &HashSet::new())?;
        assert_eq!(first.total, 3);
        assert_eq!(first.results.len(), 2);
        let second = search(&conn, Path::new("/music"), &page(2), &HashSet::new())?;
        assert_eq!(second.results.len(), 1);
        assert_eq!(second.results[0].title, "One");
        // A zero limit is raised to one.
        let zero = SearchParams::default();
        assert_eq!(
            search(&conn, Path::new("/music"), &zero, &HashSet::new())?
                .results
                .len(),
            1
        );
        Ok(())
    }

    #[test]
    fn hits_carry_their_tracks() -> Result<(), IndexError> {
        let conn = library();
        let params = SearchParams {
            limit: 10,
            ..text("master")
        };
        let hit = &search(&conn, Path::new("/music"), &params, &HashSet::new())?.results[0];
        let names: Vec<&str> = hit.tracks.iter().map(|track| track.name.as_str()).collect();
        assert_eq!(names, ["Lead", "Vocals"]);
        assert_eq!(hit.tracks[1].has_lyrics, Some(true));
        assert_eq!(hit.path, "/music/metallica/master.gp5");
        assert_eq!(hit.format, "gp5");
        Ok(())
    }

    #[test]
    fn favorites_are_marked_and_can_be_the_only_results() -> Result<(), IndexError> {
        let conn = library();
        let favorites = HashSet::from([
            "/music/metallica/one.gp5".to_owned(),
            // A favorite outside the root never shows.
            "/elsewhere/other.gp5".to_owned(),
        ]);
        let all = search(
            &conn,
            Path::new("/music"),
            &SearchParams {
                limit: 10,
                ..SearchParams::default()
            },
            &favorites,
        )?;
        let marked: Vec<(&str, bool)> = all
            .results
            .iter()
            .map(|hit| (hit.title.as_str(), hit.favorite))
            .collect();
        assert_eq!(
            marked,
            [("Halo", false), ("Master of Puppets", false), ("One", true)]
        );

        let only = SearchParams {
            only_favorites: true,
            limit: 10,
            ..SearchParams::default()
        };
        let found = search(&conn, Path::new("/music"), &only, &favorites)?;
        assert_eq!(found.total, 1);
        assert_eq!(found.results[0].title, "One");
        // With text too, and with no favorites at all.
        let with_text = SearchParams {
            q: Some("one".to_owned()),
            ..only.clone()
        };
        assert_eq!(
            search(&conn, Path::new("/music"), &with_text, &favorites)?.total,
            1
        );
        assert_eq!(
            search(&conn, Path::new("/music"), &only, &HashSet::new())?.total,
            0
        );
        Ok(())
    }

    /// Two files: a C major arpeggio (lead, bars 1–3, after a B) and its
    /// bass a tone up (D F# A in bars 2–4); one F minor riff.
    fn melodies() -> Connection {
        use crate::store::index::store::tests::melodic;
        let conn = memory_db();
        let rows = [
            entry(
                "/music/arpeggio.gp5",
                "Arpeggio",
                "Band",
                vec![
                    melodic(0, "Lead", &[59, 60, 64, 67]),
                    track(1, "Drums", "Drums"),
                    melodic(2, "Bass", &[38, 38, 42, 45]),
                ],
            ),
            entry(
                "/music/riff.gp5",
                "Riff",
                "Band",
                vec![melodic(0, "Guitar", &[53, 56, 60])],
            ),
        ];
        for row in &rows {
            write_entry(&conn, row, 1).expect("write");
        }
        conn
    }

    fn by_notes(conn: &Connection, notes: &str, any_key: bool) -> Vec<(String, Vec<NoteMatch>)> {
        let params = SearchParams {
            notes: Some(NotePattern::parse(notes, any_key).expect("valid notes")),
            limit: DEFAULT_LIMIT,
            ..SearchParams::default()
        };
        search(conn, Path::new("/music"), &params, &HashSet::new())
            .expect("search")
            .results
            .into_iter()
            .map(|hit| (hit.title, hit.note_matches))
            .collect()
    }

    #[test]
    fn notes_find_the_track_and_bar() {
        let conn = melodies();
        assert_eq!(
            by_notes(&conn, "CEG", false),
            [("Arpeggio".to_owned(), vec![NoteMatch { track: 0, bar: 2 }])]
        );
        // Any octave: the bass's D F# A is a tone up, found in its own key.
        assert_eq!(
            by_notes(&conn, "D F# A", false),
            [("Arpeggio".to_owned(), vec![NoteMatch { track: 2, bar: 2 }])]
        );
        assert!(by_notes(&conn, "C D E", false).is_empty());
    }

    #[test]
    fn any_key_finds_the_same_shape_elsewhere() {
        let conn = melodies();
        // +4 +3: the lead (from C, bar 2) and the bass (from D, bar 2).
        assert_eq!(
            by_notes(&conn, "CEG", true),
            [(
                "Arpeggio".to_owned(),
                vec![
                    NoteMatch { track: 0, bar: 2 },
                    NoteMatch { track: 2, bar: 2 }
                ]
            )]
        );
        // +3 +4: the minor riff (F Ab C) only.
        let minor = by_notes(&conn, "A C E", true);
        assert_eq!(minor.len(), 1);
        assert_eq!(minor[0].0, "Riff");
        assert_eq!(minor[0].1, [NoteMatch { track: 0, bar: 1 }]);
    }

    #[test]
    fn notes_combine_with_text_and_count_the_total() -> Result<(), IndexError> {
        let conn = melodies();
        let params = SearchParams {
            notes: Some(NotePattern::parse("C E", false).expect("valid notes")),
            q: Some("riff".to_owned()),
            limit: 10,
            ..SearchParams::default()
        };
        let results = search(&conn, Path::new("/music"), &params, &HashSet::new())?;
        // Only the arpeggio plays C E, and its title isn't "riff".
        assert_eq!(results.total, 0);
        let without_text = SearchParams { q: None, ..params };
        let results = search(&conn, Path::new("/music"), &without_text, &HashSet::new())?;
        assert_eq!(results.total, 1);
        Ok(())
    }

    #[test]
    fn without_a_note_search_hits_have_no_matches() -> Result<(), IndexError> {
        let conn = melodies();
        let params = SearchParams {
            limit: 10,
            ..SearchParams::default()
        };
        let results = search(&conn, Path::new("/music"), &params, &HashSet::new())?;
        assert!(
            results
                .results
                .iter()
                .all(|hit| hit.note_matches.is_empty())
        );
        // The stored melody never comes back with the tracks.
        assert!(
            results
                .results
                .iter()
                .flat_map(|hit| &hit.tracks)
                .all(|track| track.melody.is_none())
        );
        Ok(())
    }

    #[test]
    fn facets_count_files_under_the_root() -> Result<(), IndexError> {
        let conn = library();
        let facets = facets(&conn, Path::new("/music"))?;
        let pairs = |list: &[FacetCount]| -> Vec<(String, u64)> {
            list.iter()
                .map(|facet| (facet.value.clone(), facet.count))
                .collect()
        };
        assert_eq!(
            pairs(&facets.tunings),
            [("Drop D".to_owned(), 1), ("Standard".to_owned(), 2)]
        );
        assert_eq!(
            pairs(&facets.families),
            [
                ("Guitar".to_owned(), 2),
                ("Keys".to_owned(), 1),
                ("Vocals".to_owned(), 1)
            ]
        );
        Ok(())
    }
}
