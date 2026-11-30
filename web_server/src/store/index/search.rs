//! Searching the index: free text through FTS5, exact filters on the rest.
//! Only readable files under the current root are found.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::types::Value;
use rusqlite::{Connection, params_from_iter};
use serde::Serialize;

use super::record::TrackRecord;
use super::{IndexError, root_range};

pub const DEFAULT_LIMIT: u32 = 50;
pub const MAX_LIMIT: u32 = 200;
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
    pub artist: Option<String>,
    pub album: Option<String>,
    /// A track with this tuning name.
    pub tuning: Option<String>,
    /// A track of this instrument family.
    pub family: Option<String>,
    /// `true`: a track has lyrics; `false`: none has.
    pub has_lyrics: Option<bool>,
    /// Only the user's favorites.
    pub only_favorites: bool,
    pub limit: u32,
    pub offset: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SearchHit {
    pub path: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub format: String,
    pub measure_count: Option<u16>,
    pub tracks: Vec<TrackRecord>,
    /// The matched text, words between [`MATCH_START`] and [`MATCH_END`];
    /// `None` without free text.
    pub snippet: Option<String>,
    /// One of the user's favorites.
    pub favorite: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SearchResults {
    /// Matches in all, beyond this page.
    pub total: u64,
    pub results: Vec<SearchHit>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FacetCount {
    pub value: String,
    /// Files with this value.
    pub count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Facets {
    pub artists: Vec<FacetCount>,
    pub albums: Vec<FacetCount>,
    pub tunings: Vec<FacetCount>,
    pub families: Vec<FacetCount>,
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
    filter(format!("{TRACK_EXISTS} t.tuning_name = ?)"), &params.tuning);
    filter(format!("{TRACK_EXISTS} t.family = ?)"), &params.family);
    match params.has_lyrics {
        Some(true) => clauses.push(format!("{TRACK_EXISTS} t.has_lyrics = 1)")),
        Some(false) => clauses.push(format!("NOT {TRACK_EXISTS} t.has_lyrics = 1)")),
        None => {}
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

    let (snippet, order) = if text.is_some() {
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
    let limit = params.limit.clamp(1, MAX_LIMIT);
    values.push(Value::Integer(i64::from(limit)));
    values.push(Value::Integer(i64::from(params.offset)));
    let mut statement = conn.prepare(&format!(
        "SELECT f.id, f.path, f.title, f.artist, f.album, f.format, f.measure_count, {snippet}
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
                format: row.get(5)?,
                measure_count: row.get(6)?,
                tracks: Vec::new(),
                snippet: row.get(7)?,
                favorite: false,
            },
        ))
    })?;
    let hits: Vec<(i64, SearchHit)> = rows.collect::<Result<_, _>>()?;
    let ids: Vec<i64> = hits.iter().map(|(id, _)| *id).collect();
    let mut tracks = tracks_of(conn, &ids)?;
    let results = hits
        .into_iter()
        .map(|(id, mut hit)| {
            hit.tracks = tracks.remove(&id).unwrap_or_default();
            hit.favorite = favorites.contains(&hit.path);
            hit
        })
        .collect();
    Ok(SearchResults {
        total: u64::try_from(total).unwrap_or(0),
        results,
    })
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
                is_percussion, has_tab, has_lyrics, has_chords, fill_ratio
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
            },
        ))
    })?;
    for row in rows {
        let (file_id, track) = row?;
        by_file.entry(file_id).or_default().push(track);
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

/// The distinct filter values under the root, with how many files have
/// each, sorted by value.
pub fn facets(conn: &Connection, root: &Path) -> Result<Facets, IndexError> {
    let (lower, upper) = root_range(root);
    let range = (lower.as_str(), upper.as_str());
    let file_facet = |column: &str| {
        facet(
            conn,
            &format!(
                "SELECT f.{column}, count(*) FROM files f
                 WHERE {UNDER_ROOT} AND f.{column} IS NOT NULL AND f.{column} != ''
                 GROUP BY f.{column} ORDER BY f.{column} COLLATE NOCASE"
            ),
            range,
        )
    };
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
        artists: file_facet("artist")?,
        albums: file_facet("album")?,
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
            pairs(&facets.artists),
            [("Beyoncé".to_owned(), 1), ("Metallica".to_owned(), 2)]
        );
        assert_eq!(facets.albums.len(), 2);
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
