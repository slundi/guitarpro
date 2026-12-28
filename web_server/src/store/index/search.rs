//! Searching the index: free text through FTS5, exact filters on the rest,
//! artist and album also by text anywhere in them (with suggestions).
//! Only readable files under the current root are found.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use rusqlite::functions::FunctionFlags;
use rusqlite::types::Value;
use rusqlite::{Connection, params, params_from_iter};
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use super::effort::{self, EffortLevel};
use super::melody::{NotePattern, bar_marks_from_blob};
use super::passage::{PassageSearch, RunHit};
use super::record::{TrackNotation, TrackRecord};
use super::store::{EFFORT_COLUMNS, effort_from_row, moods_of, style_from_row};
use super::text;
use super::timing::{log_total, timed};
use super::{IndexError, root_range};
use crate::store::musicbrainz::data::{match_details, sure_match_sql};
use crate::store::musicbrainz::keys::{artist_key, strip_track_number};
use crate::store::userdata::artists::{ArtistId, ArtistRef};
use crate::store::userdata::bands::BandQuery;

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
    /// The files of this (pinned) artist: see [`artist_condition`].
    pub artist_id: Option<ArtistId>,
    /// A track with one of these tuning names (none: any tuning).
    pub tunings: Vec<String>,
    /// The starting tempo at least / at most this (BPM); a file without a
    /// known tempo is left out once either is set.
    pub tempo_min: Option<f64>,
    pub tempo_max: Option<f64>,
    /// A track of this instrument family. The family, tunings, strings and
    /// range all hold for one same track.
    pub family: Option<String>,
    /// A track on at most this many neighbouring strings (those its notes
    /// use: a 7-string part never on its low string needs 6).
    pub max_strings: Option<u8>,
    /// A track whose notes fit this range.
    pub range: NoteRange,
    /// A guitar or bass track at most this hard (one with a level: see
    /// `effort::MIN_RATED_BARS`).
    pub max_effort: Option<EffortLevel>,
    /// `true`: a track has lyrics; `false`: none has.
    pub has_lyrics: Option<bool>,
    /// Only the user's favorites.
    pub only_favorites: bool,
    /// Only the files with one tag (by id) of each list, and none of
    /// `without_tags`.
    pub tags: Vec<Vec<i64>>,
    pub without_tags: Vec<i64>,
    /// What's asked of the bands' songs (band, status, player).
    pub bands: BandQuery,
    /// What the user library knows of those tags, of the bands' songs and
    /// of a grouping by tag, filled in by the services: what's read here.
    pub tagged: Option<Arc<TaggedPaths>>,
    /// A genre of the file's sure MusicBrainz match: its song's, else its
    /// album's, else its artist's (a picked suggestion).
    pub genre: Option<String>,
    /// Text anywhere in one of those genres, case and accents ignored.
    pub genre_contains: Option<String>,
    /// The matched artist's type (Person, Group…) and country (ISO code).
    pub artist_type: Option<String>,
    pub country: Option<String>,
    /// Consecutive notes of a track's melody line.
    pub notes: Option<NotePattern>,
    /// The longest run of notes (or exact bars) a track shares with a
    /// passage (or typed notes), at least its shortest; the matched track
    /// of `family` only.
    pub run: Option<PassageSearch>,
    /// `run`'s hits when already found (the service keeps the last ones);
    /// else they're found here.
    pub run_hits: Option<Arc<Vec<RunHit>>>,
    /// Sorted by group first (relevance inside), with the groups' counts.
    pub group: Option<GroupBy>,
    /// A row per song (the same artist and title, within its group): a
    /// song found in several files is one line ([`SearchResults::rows`]).
    pub songs: bool,
    /// Only the versions of this song ([`SongRow::key`], with the same
    /// grouping).
    pub song: Option<String>,
    /// Only the files of this group ([`GroupCount::key`] of `group`): a
    /// batch edit of a whole group.
    pub group_key: Option<String>,
    /// The order inside the groups.
    pub sort: SortBy,
    pub limit: u32,
    pub offset: u32,
}

/// The files a search's tags and band words stand for (the user library
/// isn't attached to the index).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaggedPaths {
    /// The files [`SearchParams::tags`] and [`SearchParams::bands`] keep;
    /// `None` without any.
    pub only: Option<Vec<String>>,
    /// The files with a tag of [`SearchParams::without_tags`], or played by
    /// a band it leaves out.
    pub without: Vec<String>,
    /// With [`GroupBy::Tag`]: the files with a tag of its namespace, once
    /// per tag (path, the tag's id, its name).
    pub groups: Vec<(String, i64, String)>,
}

/// The order of the results (inside each group when grouped).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SortBy {
    /// Relevance with free text, else artist, album, title.
    #[default]
    Default,
    /// The title, its leading track number and accents left out, then the
    /// artist.
    Title,
    /// With [`SearchParams::songs`]: the songs with the most versions the
    /// search found first (else as `Default`).
    MostVersions,
    /// With [`SearchParams::songs`]: the fewest first.
    FewestVersions,
    /// The files the index saw last first (songs by their newest version).
    Added,
    /// The files by their easiest track the instrument filters accept
    /// (those without one last), songs by their easiest version.
    Easiest,
    /// With [`SearchParams::run`]: the longest shared run first (else as
    /// `Default`).
    LongestMatch,
}

/// Files by title (with [`SortBy::Title`]).
const TITLE_ORDER: &str =
    "coalesce(f.song_key, lower(f.title)), lower(coalesce(f.artist, '')), f.path";

/// The notes an instrument can play (MIDI), either bound or both: a
/// keyboard's lowest and highest keys.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NoteRange {
    pub low: Option<u8>,
    pub high: Option<u8>,
    /// A track fits once moved by whole octaves (played an octave up or
    /// down), not only as written.
    pub octave_shift: bool,
}

impl NoteRange {
    /// The range as an SQL condition on the track `t`, with its values;
    /// `None` without a bound.
    fn condition(self) -> Option<(&'static str, Vec<Value>)> {
        let midi = |note: u8| Value::Integer(i64::from(note));
        match (self.low, self.high, self.octave_shift) {
            (None, None, _) => None,
            // Some multiple of 12 lies between `low − pitch_low` and
            // `high − pitch_high`: the largest one not above the latter
            // (rounded down, kept positive for SQLite's division) reaches
            // the former.
            (low, high, true) => Some((
                "((? - t.pitch_high + 1200) / 12 - 100) * 12 >= ? - t.pitch_low",
                vec![midi(high.unwrap_or(127)), midi(low.unwrap_or(0))],
            )),
            (Some(low), Some(high), false) => Some((
                "t.pitch_low >= ? AND t.pitch_high <= ?",
                vec![midi(low), midi(high)],
            )),
            (Some(low), None, false) => Some(("t.pitch_low >= ?", vec![midi(low)])),
            (None, Some(high), false) => Some(("t.pitch_high <= ?", vec![midi(high)])),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SearchHit {
    pub path: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// The song's first release year, from its sure MusicBrainz match;
    /// `None` without one.
    pub year: Option<u16>,
    /// The matched song's length.
    pub length_ms: Option<i64>,
    /// The matched artist's name and album's title: the groups' names.
    pub mb_artist: Option<String>,
    pub mb_album: Option<String>,
    /// Who the artist is, to pin: the sure match's artist, else the one
    /// the file's artist names (see [`resolve_text_keys`]); `None` without
    /// an artist.
    pub artist_ref: Option<ArtistRef>,
    pub format: String,
    pub measure_count: Option<u16>,
    /// When the index first saw the file (seconds since the Unix epoch).
    pub added_at: Option<i64>,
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
    /// With a grouping: the group's key ([`GroupCount::key`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// A song's version only: its moodbar, (energy, register) pairs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mood: Option<Vec<u8>>,
}

/// Where a track first plays the searched notes, or its longest run
/// shared with a passage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct NoteMatch {
    /// Track index.
    pub track: u8,
    /// 1-based bar numbers of the first and last notes.
    pub bar: u16,
    pub last_bar: u16,
    /// A passage search: the notes of the run, and of the passage's line
    /// it's from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub of: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SearchResults {
    /// Matches in all, beyond this page: files (grouped by tag, a file with
    /// two counts twice: it's listed under both), or with
    /// [`SearchParams::songs`] rows (songs).
    pub total: u64,
    /// The page's files; empty with [`SearchParams::songs`].
    pub results: Vec<SearchHit>,
    /// With [`SearchParams::songs`]: the page's rows.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<SearchRow>,
    /// With a grouping: how many matches each group of this page has in
    /// all (beyond the page); empty without one.
    pub groups: Vec<GroupCount>,
    /// With an exact-bars search: the readable files whose bars aren't
    /// stored yet (the next index run reads them), not searched.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bars_pending: Option<u64>,
    /// With the effort filter or the easiest-first sort: the readable files
    /// whose efforts are of an older model (the next index run reads them),
    /// sorted and filtered by their old effort.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort_pending: Option<u64>,
}

/// A row of a search by song: a song found in one file is that file's
/// row, one found in several a song line.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SearchRow {
    File(Box<SearchHit>),
    Song(SongRow),
}

/// A song found in several files (versions, tab writers): opened, it
/// lists them (`song=` its key).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SongRow {
    /// Which song ([`SearchParams::song`]).
    pub key: String,
    /// Its sure MusicBrainz song's title, else the most written one
    /// (without a track number).
    pub title: String,
    /// The most written artist name.
    pub artist: Option<String>,
    /// Its MusicBrainz song's first release year and length, else the
    /// earliest year of the files' own (no length).
    pub year: Option<u16>,
    pub length_ms: Option<i64>,
    /// The versions the search found, and all its versions.
    pub versions: u64,
    pub total_versions: u64,
    /// With a grouping: the group's key ([`GroupCount::key`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The album whose cover the line shows (MusicBrainz), set by the HTTP
    /// layer from [`SongRow::sample_path`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    /// A version standing for the song: its cover's.
    #[serde(skip)]
    pub sample_path: String,
}

/// How results are grouped: by the sure MusicBrainz match's artist, album
/// and year, else (artist, album) the file's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupBy {
    Artist,
    /// Artist, then album.
    Album,
    /// The song's first release year (MusicBrainz only), newest first.
    Year,
    /// The file's tags of this namespace (its id), under each of them
    /// ([`TaggedPaths::groups`]).
    Tag(i64),
}

/// The name a file groups under (with [`mb_joins`]).
const GROUP_ARTIST: &str = "coalesce(ma.name, f.artist)";
const GROUP_ALBUM: &str = "coalesce(mal.title, f.album)";
/// The key it groups under: every spelling of a name meets (`''`: none).
pub(crate) const GROUP_ARTIST_KEY: &str = "coalesce(nullif(ma.name_key, ''), f.artist_key, '')";
const GROUP_ALBUM_KEY: &str = "coalesce(album_group_key(mal.title), f.album_key, '')";

impl GroupBy {
    /// The group of a file, as SQL: `""` for none (an album's key is
    /// "artist␟album", U+001F between). Keys, not names: "Iron Maiden" and
    /// "iron maiden" are one group.
    fn key_sql(self) -> String {
        match self {
            Self::Artist => GROUP_ARTIST_KEY.to_owned(),
            Self::Album => format!("{GROUP_ARTIST_KEY} || char(31) || {GROUP_ALBUM_KEY}"),
            Self::Year => "coalesce(CAST(ms.year AS TEXT), '')".to_owned(),
            Self::Tag(_) => "coalesce(st.tag, '')".to_owned(),
        }
    }

    /// What a file's group is called, as SQL: the artist's name (the year)
    /// and, for an album, its title — the group shows the most used of
    /// each.
    fn name_sql(self) -> (String, Option<String>) {
        let artist = format!("coalesce({GROUP_ARTIST}, '')");
        match self {
            Self::Artist => (artist, None),
            Self::Album => (artist, Some(format!("coalesce({GROUP_ALBUM}, '')"))),
            Self::Year => (self.key_sql(), None),
            Self::Tag(_) => ("coalesce(st.name, '')".to_owned(), None),
        }
    }

    /// The order of the groups (those without a value last).
    fn order_sql(self) -> String {
        let by_key = |key: &str| format!("{key} = '', {key}");
        match self {
            Self::Artist => by_key(GROUP_ARTIST_KEY),
            Self::Album => format!("{}, {}", by_key(GROUP_ARTIST_KEY), by_key(GROUP_ALBUM_KEY)),
            Self::Year => "ms.year IS NULL, ms.year DESC".to_owned(),
            Self::Tag(_) => "st.tag IS NULL, st.name_key, st.tag".to_owned(),
        }
    }

    /// What a query grouping joins to `f`, beside [`mb_joins`]: a file
    /// with two tags of the namespace is there twice.
    fn joins_sql(group: Option<Self>) -> &'static str {
        match group {
            Some(Self::Tag(_)) => " LEFT JOIN temp.search_tags st ON st.path = f.path",
            _ => "",
        }
    }
}

/// Fill the table a grouping by tag joins (dropped with the connection).
fn write_tag_groups(conn: &Connection, params: &SearchParams) -> Result<(), IndexError> {
    if !matches!(params.group, Some(GroupBy::Tag(_))) {
        return Ok(());
    }
    let rows: Vec<(&str, String, &str, String)> = params
        .tagged
        .iter()
        .flat_map(|tagged| &tagged.groups)
        .map(|(path, tag, name)| (path.as_str(), tag.to_string(), name.as_str(), fold(name)))
        .collect();
    conn.execute_batch(
        "DROP TABLE IF EXISTS temp.search_tags;
         CREATE TEMP TABLE search_tags (path TEXT NOT NULL, tag TEXT NOT NULL, name TEXT NOT NULL,
             name_key TEXT NOT NULL, PRIMARY KEY (path, tag)) WITHOUT ROWID;",
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO temp.search_tags (path, tag, name, name_key)
         SELECT json_extract(value, '$[0]'), json_extract(value, '$[1]'),
                json_extract(value, '$[2]'), json_extract(value, '$[3]') FROM json_each(?1)",
        [serde_json::to_string(&rows).unwrap_or_else(|_| "[]".to_owned())],
    )?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GroupCount {
    /// The group's key ([`SearchHit::group`]): its artist key; "artist
    /// key␟album key"; its year; its tag's id; `""` for none.
    pub key: String,
    pub count: u64,
    /// What the group is called: the name most of its matches write (an
    /// album's "artist␟album"); `""` for none.
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FacetCount {
    pub value: String,
    /// Files with this value.
    pub count: u64,
}

/// The small filter lists; artists and albums are too many to list, they
/// come as [`suggest`]ions.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Facets {
    pub tunings: Vec<FacetCount>,
    pub families: Vec<FacetCount>,
    /// From the files' sure MusicBrainz matches (empty without any).
    pub genres: Vec<FacetCount>,
    pub artist_types: Vec<FacetCount>,
    /// ISO 3166-1 codes.
    pub countries: Vec<FacetCount>,
    /// The slowest and fastest known starting tempo (BPM); `None` without
    /// any.
    pub tempo: Option<TempoRange>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct TempoRange {
    pub min: f64,
    pub max: f64,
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

    /// The column its spellings group under.
    fn key_column(self) -> &'static str {
        match self {
            Self::Artist => "artist_key",
            Self::Album => "album_key",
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
    /// Albums of this (pinned) artist only; ignored for artists.
    pub artist_id: Option<ArtistId>,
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

/// [`fold`]ed words, one space apart: anything but a letter or a digit
/// splits ("AC/DC" → "ac dc", "Guns N' Roses" → "guns n roses"), as the
/// full text index splits words.
pub fn fold_words(text: &str) -> String {
    fold(text)
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The key an artist name groups under (`files.artist_key`): its
/// [`artist_key`] ("Iron Maiden", "iron maiden" and "The Iron Maiden"
/// meet), or the folded name when that leaves nothing ("!!!"); `None` for
/// no name.
pub fn artist_group_key(name: &str) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let key = artist_key(trimmed);
    Some(if key.is_empty() { fold(trimmed) } else { key })
}

/// The key an album title groups under (`files.album_key`): [`fold`]ed,
/// spaces collapsed ("Master of Puppets", "MASTER OF  PUPPETS" meet; "Alive"
/// and "Alive (Live)" don't); `None` for no title.
pub fn album_group_key(title: &str) -> Option<String> {
    let key = fold(title).split_whitespace().collect::<Vec<_>>().join(" ");
    (!key.is_empty()).then_some(key)
}

/// A song's title as the song line shows it: without a leading track
/// number ("01 - Enter Sandman" → "Enter Sandman"), trimmed.
pub fn song_title(title: &str) -> &str {
    strip_track_number(title.trim()).trim()
}

/// The key a title groups versions of a song under (`files.song_key`):
/// [`song_title`] [`fold`]ed, spaces collapsed ("01 - Enter Sandman" and
/// "enter  sandman" meet; "Enter Sandman (Live)" doesn't); `None` for no
/// title.
pub fn song_group_key(title: &str) -> Option<String> {
    album_group_key(song_title(title))
}

/// Make [`fold`], [`fold_words`], [`artist_key`], [`artist_group_key`],
/// [`album_group_key`] (NULL stays NULL) and [`text::file_name_text`]
/// callable from SQL.
pub fn register_functions(conn: &Connection) -> Result<(), IndexError> {
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    conn.create_scalar_function("artist_group_key", 1, flags, |context| {
        Ok(context
            .get::<Option<String>>(0)?
            .and_then(|text| artist_group_key(&text)))
    })?;
    conn.create_scalar_function("album_group_key", 1, flags, |context| {
        Ok(context
            .get::<Option<String>>(0)?
            .and_then(|text| album_group_key(&text)))
    })?;
    conn.create_scalar_function("artist_key", 1, flags, |context| {
        Ok(context
            .get::<Option<String>>(0)?
            .map(|text| artist_key(&text)))
    })?;
    conn.create_scalar_function("fold", 1, flags, |context| {
        Ok(context.get::<Option<String>>(0)?.map(|text| fold(&text)))
    })?;
    conn.create_scalar_function("fold_words", 1, flags, |context| {
        Ok(context
            .get::<Option<String>>(0)?
            .map(|text| fold_words(&text)))
    })?;
    conn.create_scalar_function("file_name_text", 2, flags, |context| {
        let path = context.get::<Option<String>>(0)?.unwrap_or_default();
        let title = context.get::<Option<String>>(1)?.unwrap_or_default();
        Ok(text::file_name_text(&path, &title))
    })?;
    Ok(())
}

/// The MusicBrainz tables and columns a search reads, empty: what a server
/// without MusicBrainz searches.
const EMPTY_MUSICBRAINZ: &str = "
CREATE TABLE mb.file_match (path TEXT PRIMARY KEY, artist_mbid TEXT, album_mbid TEXT,
    song_mbid TEXT, confidence INTEGER NOT NULL, chosen_by TEXT NOT NULL,
    matched_at INTEGER NOT NULL DEFAULT 0);
CREATE TABLE mb.mb_artist (mbid TEXT PRIMARY KEY, name TEXT NOT NULL, name_key TEXT NOT NULL,
    type TEXT, country TEXT, genres TEXT NOT NULL DEFAULT '[]');
CREATE TABLE mb.mb_artist_alias (artist_mbid TEXT NOT NULL, alias_key TEXT NOT NULL);
CREATE TABLE mb.mb_album (mbid TEXT PRIMARY KEY, title TEXT NOT NULL,
    genres TEXT NOT NULL DEFAULT '[]');
CREATE TABLE mb.mb_song (mbid TEXT PRIMARY KEY, title TEXT, length_ms INTEGER, year INTEGER,
    genres TEXT NOT NULL DEFAULT '[]');
";

/// Attach the MusicBrainz database as `mb`, which [`search`], [`suggest`]
/// and [`facets`] read (the files' matches). Without one, or when it can't
/// be attached, empty tables in memory: no file has a match.
pub fn attach_musicbrainz(conn: &Connection, db_path: Option<&Path>) -> Result<(), IndexError> {
    if let Some(path) = db_path {
        match conn.execute(
            "ATTACH DATABASE ?1 AS mb",
            [path.to_string_lossy().into_owned()],
        ) {
            Ok(_) => return Ok(()),
            Err(err) => tracing::warn!(
                "searching without MusicBrainz: attaching {} failed: {err}",
                path.display()
            ),
        }
    }
    conn.execute("ATTACH DATABASE ':memory:' AS mb", [])?;
    conn.execute_batch(EMPTY_MUSICBRAINZ)?;
    Ok(())
}

/// The files' sure MusicBrainz matches `fm`, their artist `ma`, album `mal`
/// and song `ms` (all NULL for a file without one).
pub(crate) fn mb_joins() -> String {
    format!(
        " LEFT JOIN mb.file_match fm ON fm.path = f.path AND {}
          LEFT JOIN mb.mb_artist ma ON ma.mbid = fm.artist_mbid
          LEFT JOIN mb.mb_album mal ON mal.mbid = fm.album_mbid
          LEFT JOIN mb.mb_song ms ON ms.mbid = fm.song_mbid",
        sure_match_sql("fm")
    )
}

/// A matched file's genres (with [`mb_joins`]): its song's, else its
/// album's, else its artist's (a JSON list).
const GENRES_SQL: &str = "CASE WHEN coalesce(ms.genres, '[]') != '[]' THEN ms.genres
     WHEN coalesce(mal.genres, '[]') != '[]' THEN mal.genres
     ELSE coalesce(ma.genres, '[]') END";

/// An artist key never stored (keys are letters and digits): what an empty
/// key is replaced with, so it matches nothing.
const NO_KEY: &str = "\u{1}";

fn key_or_none(key: String) -> String {
    if key.is_empty() {
        NO_KEY.to_owned()
    } else {
        key
    }
}

/// A picked artist's `files.artist_key` ([`NO_KEY`] for a blank name).
fn key_of_artist(name: &str) -> String {
    artist_group_key(name).unwrap_or_else(|| NO_KEY.to_owned())
}

/// A picked album's `files.album_key` ([`NO_KEY`] for a blank title).
fn key_of_album(title: &str) -> String {
    album_group_key(title).unwrap_or_else(|| NO_KEY.to_owned())
}

/// SQL: the MusicBrainz artists with the folded text (placeholder `typed`)
/// in their name, or the key `key` in an alias.
fn artists_containing(typed: &str, key: &str) -> String {
    format!(
        "SELECT mbid FROM mb.mb_artist WHERE instr(fold(name), {typed}) > 0
         UNION SELECT artist_mbid FROM mb.mb_artist_alias WHERE instr(alias_key, {key}) > 0"
    )
}

/// SQL: the MusicBrainz albums with the folded text in their title.
fn albums_containing(typed: &str) -> String {
    format!("SELECT mbid FROM mb.mb_album WHERE instr(fold(title), {typed}) > 0")
}

/// SQL: the ids of the files whose sure match has its `column`
/// (`artist_mbid` / `album_mbid`) among `mbids` (a subquery).
fn matched_files(column: &str, mbids: &str) -> String {
    format!(
        "SELECT f2.id FROM mb.file_match fm2 JOIN files f2 ON f2.path = fm2.path
         WHERE {} AND fm2.{column} IN ({mbids})",
        sure_match_sql("fm2")
    )
}

/// Whether the subquery has a row.
fn exists(conn: &Connection, subquery: &str, values: &[Value]) -> Result<bool, IndexError> {
    Ok(conn.query_row(
        &format!("SELECT EXISTS ({subquery})"),
        params_from_iter(values.iter()),
        |row| row.get(0),
    )?)
}

/// "Artist (or album) with this text anywhere": the file's own, or its
/// matched MusicBrainz artist's name or alias (album's title).
fn contains_filter(
    conn: &Connection,
    field: SuggestField,
    text: &str,
) -> Result<(String, Vec<Value>), IndexError> {
    let typed = fold(text);
    let (column, mbids, mb_values) = match field {
        SuggestField::Artist => (
            "artist_mbid",
            artists_containing("?", "?"),
            vec![
                Value::Text(typed.clone()),
                Value::Text(key_or_none(artist_key(text))),
            ],
        ),
        SuggestField::Album => (
            "album_mbid",
            albums_containing("?"),
            vec![Value::Text(typed.clone())],
        ),
    };
    let own = contains_clause(field.column());
    if !timed("name contains", || exists(conn, &mbids, &mb_values))? {
        return Ok((own, vec![Value::Text(typed)]));
    }
    let mut values = vec![Value::Text(typed)];
    values.extend(mb_values);
    Ok((
        format!("({own} OR f.id IN ({}))", matched_files(column, &mbids)),
        values,
    ))
}

/// `f.artist`'s [`artist_key`] is among `keys` (SQL listing keys): the
/// stored key, through its index.
fn artist_key_in(keys: &str) -> String {
    format!("f.artist_key IN ({keys})")
}

/// The files of the artist `id`, as SQL with its values. A MusicBrainz
/// artist: the files whose sure match is that artist, and those without a
/// sure match whose artist has its name's or an alias's key (a cover
/// matched to another artist isn't theirs). A name: the files whose artist
/// has its key.
fn artist_condition(id: &ArtistId) -> (String, Vec<Value>) {
    match id {
        ArtistId::Text(key) => (artist_key_in("?"), vec![Value::Text(key.clone())]),
        ArtistId::MusicBrainz(mbid) => (
            format!(
                "(f.id IN ({}) OR (NOT EXISTS (SELECT 1 FROM mb.file_match fm3
                  WHERE fm3.path = f.path AND {}) AND {}))",
                matched_files("artist_mbid", "?"),
                sure_match_sql("fm3"),
                artist_key_in(
                    "SELECT name_key FROM mb.mb_artist WHERE mbid = ?
                     UNION SELECT alias_key FROM mb.mb_artist_alias WHERE artist_mbid = ?"
                ),
            ),
            vec![Value::Text(mbid.clone()); 3],
        ),
    }
}

/// The MusicBrainz artist each artist key of `keys` stands for under
/// `root`: of the files whose artist has that key and that have a sure
/// match, the artist most are matched to, among those whose name or an
/// alias has the key. Keys without one are left out. MusicBrainz must be
/// attached ([`attach_musicbrainz`]).
pub fn resolve_text_keys(
    conn: &Connection,
    root: &Path,
    keys: &[String],
) -> Result<HashMap<String, ArtistRef>, IndexError> {
    if keys.is_empty() {
        return Ok(HashMap::new());
    }
    let (lower, upper) = root_range(root);
    let mut statement = conn.prepare(&format!(
        "WITH wanted(key) AS (SELECT value FROM json_each(?1)),
         matched AS (SELECT f.artist_key AS key, fm.artist_mbid AS mbid, count(*) AS files
                     FROM files f
                     JOIN mb.file_match fm ON fm.path = f.path AND {}
                     WHERE f.artist_key IN (SELECT key FROM wanted)
                       AND f.error IS NULL AND f.path >= ?2 AND f.path < ?3
                       AND fm.artist_mbid IS NOT NULL
                     GROUP BY 1, 2)
         SELECT matched.key, matched.mbid, ma.name FROM matched
         JOIN mb.mb_artist ma ON ma.mbid = matched.mbid
         WHERE ma.name_key = matched.key
            OR EXISTS (SELECT 1 FROM mb.mb_artist_alias al
                       WHERE al.artist_mbid = matched.mbid AND al.alias_key = matched.key)
         ORDER BY matched.key, matched.files DESC, matched.mbid",
        sure_match_sql("fm")
    ))?;
    let list = serde_json::to_string(keys).unwrap_or_else(|_| "[]".to_owned());
    let rows = statement.query_map(params![list, lower, upper], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    let mut found = HashMap::new();
    for row in rows {
        let (key, mbid, name) = row?;
        // The most matched first.
        found
            .entry(key)
            .or_insert_with(|| ArtistRef::musicbrainz(&mbid, &name));
    }
    Ok(found)
}

/// How many readable files under `root` each artist of `ids` has (as
/// [`artist_condition`]), by [`ArtistId::key`].
pub fn artist_file_counts(
    conn: &Connection,
    root: &Path,
    ids: &[ArtistId],
) -> Result<HashMap<String, u64>, IndexError> {
    let (lower, upper) = root_range(root);
    let mut counts = HashMap::with_capacity(ids.len());
    for id in ids {
        let (condition, condition_values) = artist_condition(id);
        let mut values = vec![Value::Text(lower.clone()), Value::Text(upper.clone())];
        values.extend(condition_values);
        let count: i64 = conn.query_row(
            &format!(
                "SELECT count(*) FROM files f
                 WHERE f.error IS NULL AND f.path >= ? AND f.path < ? AND {condition}"
            ),
            params_from_iter(values.iter()),
            |row| row.get(0),
        )?;
        counts.insert(id.key(), u64::try_from(count).unwrap_or(0));
    }
    Ok(counts)
}

/// Each hit's [`SearchHit::artist_ref`] that its sure match didn't give:
/// the one its artist names, the MusicBrainz artist when that name is
/// known to stand for one.
fn fill_text_artists(
    conn: &Connection,
    root: &Path,
    hits: &mut [SearchHit],
) -> Result<(), IndexError> {
    let mut keys: Vec<String> = Vec::new();
    for hit in hits.iter_mut().filter(|hit| hit.artist_ref.is_none()) {
        hit.artist_ref = hit.artist.as_deref().and_then(ArtistRef::text);
        if let Some(ArtistId::Text(key)) = hit.artist_ref.as_ref().and_then(ArtistRef::id)
            && !keys.contains(&key)
        {
            keys.push(key);
        }
    }
    let resolved = resolve_text_keys(conn, root, &keys)?;
    for hit in hits {
        if let Some(ArtistId::Text(key)) = hit.artist_ref.as_ref().and_then(ArtistRef::id)
            && let Some(artist) = resolved.get(&key)
        {
            hit.artist_ref = Some(artist.clone());
        }
    }
    Ok(())
}

/// The text index query ([`text`]) for typed text: every word with a
/// letter or digit required, each as a quoted prefix term (so quotes and
/// operators are just text) starting a word of the file's own text or of
/// its match's names, or as its artist key, the whole of the matched
/// artist's name key or an alias key ("gnr", "acdc"). `None` when nothing
/// is left to search for.
pub fn match_query(text: &str) -> Option<String> {
    let terms: Vec<String> = text
        .split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .map(|word| {
            let prefix = format!(
                "{{{}}} : \"{}\"*",
                text::WORD_COLUMNS,
                word.replace('"', "\"\"")
            );
            // A key is letters and digits only, else (`!!!`) no key term.
            let key = artist_key(word);
            if !key.is_empty() && key.chars().all(char::is_alphanumeric) {
                format!("({prefix} OR mb_keys : \"{key}\")")
            } else {
                format!("({prefix})")
            }
        })
        .collect();
    (!terms.is_empty()).then(|| terms.join(" AND "))
}

/// SQL: the snippets of a text index row's own columns, separated by
/// U+001E ([`best_snippet`] picks one).
fn own_snippets_sql() -> String {
    (0..text::OWN_COLUMNS)
        .map(|column| {
            format!("snippet(files_text, {column}, '{MATCH_START}', '{MATCH_END}', '…', 10)")
        })
        .collect::<Vec<_>>()
        .join(" || char(30) || ")
}

/// Of a row's own snippets ([`own_snippets_sql`]), the one with the most
/// matched words (the first on a tie); `None` when the file's own text has
/// none (found by its match's names only).
fn best_snippet(snippets: Option<String>) -> Option<String> {
    let snippets = snippets?;
    let marks = |snippet: &str| snippet.matches(MATCH_START).count();
    let mut best: Option<&str> = None;
    for snippet in snippets.split('\u{1e}') {
        if marks(snippet) > best.map_or(0, marks) {
            best = Some(snippet);
        }
    }
    best.map(str::to_owned)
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

/// "A track of this family, in one of these tunings, on at most this many
/// strings, fitting this range, at most this hard": the conditions on one
/// same track `t`, with their values.
fn track_conditions(params: &SearchParams) -> (Vec<String>, Vec<Value>) {
    let mut conditions: Vec<String> = Vec::new();
    let mut values = Vec::new();
    if let Some(family) = &params.family {
        conditions.push("t.family = ?".to_owned());
        values.push(Value::Text(family.clone()));
    }
    if !params.tunings.is_empty() {
        // One parameter whatever the number of tunings: a JSON array.
        conditions.push("t.tuning_name IN (SELECT value FROM json_each(?))".to_owned());
        values.push(Value::Text(
            serde_json::to_string(&params.tunings).unwrap_or_else(|_| "[]".to_owned()),
        ));
    }
    if let Some(strings) = params.max_strings {
        conditions.push("t.strings_used <= ?".to_owned());
        values.push(Value::Integer(i64::from(strings)));
    }
    if let Some((condition, range_values)) = params.range.condition() {
        conditions.push(condition.to_owned());
        values.extend(range_values);
    }
    if let Some(level) = params.max_effort {
        conditions.push(effort::at_most_sql(level));
    }
    (conditions, values)
}

/// [`track_conditions`] as one `EXISTS`: every given one on one same
/// track; `None` when none is given.
fn instrument_condition(params: &SearchParams) -> Option<(String, Vec<Value>)> {
    let (conditions, values) = track_conditions(params);
    (!conditions.is_empty()).then(|| {
        (
            format!("{TRACK_EXISTS} {})", conditions.join(" AND ")),
            values,
        )
    })
}

/// With [`SortBy::Easiest`]: each file's easiest track the instrument
/// filters accept, as `easiest.position` (see `effort::position_sql`;
/// NULL without a rated one), joined to `f`; with its values.
fn easiest_join(params: &SearchParams) -> (String, Vec<Value>) {
    let (mut conditions, values) = track_conditions(params);
    conditions.push(effort::RATED_SQL.to_owned());
    (
        format!(
            " LEFT JOIN (SELECT t.file_id AS file_id, min({}) AS position FROM tracks t
             WHERE {} GROUP BY t.file_id) easiest ON easiest.file_id = f.id",
            effort::position_sql(),
            conditions.join(" AND ")
        ),
        values,
    )
}

/// Search the index; `favorites` (the user's favorite paths) marks the hits
/// and, with `only_favorites`, limits them. MusicBrainz must be attached
/// ([`attach_musicbrainz`]).
///
/// Free text: each word starts a word of the file's text, or of its sure
/// match's artist name (or is a whole alias key, "gnr") or album title.
pub fn search(
    conn: &Connection,
    root: &Path,
    params: &SearchParams,
    favorites: &HashSet<String>,
) -> Result<SearchResults, IndexError> {
    let start = Instant::now();
    let _span = search_span("search", params).entered();
    write_tag_groups(conn, params)?;
    let filter = filter_of(conn, root, params, favorites)?;
    let results = search_filtered(conn, root, params, favorites, filter);
    log_total("search", start, &results);
    results
}

/// The span a search request's timings are logged in: what it looks for.
fn search_span(what: &'static str, params: &SearchParams) -> tracing::Span {
    tracing::info_span!(
        "search",
        what,
        q = params.q.as_deref().unwrap_or_default(),
        songs = params.songs,
        group = ?params.group,
        offset = params.offset,
    )
}

/// What a search keeps: the text index query (if any), the condition (with
/// [`mb_joins`]) and its values.
struct Filter {
    full_text: Option<String>,
    condition: String,
    values: Vec<Value>,
    /// A passage search's hits (the condition keeps their files).
    runs: Option<Arc<Vec<RunHit>>>,
}

/// The files a text index query finds, joined to `files f` (one value: the
/// query).
const TEXT_JOIN: &str = "files f JOIN files_text ON files_text.rowid = f.id AND files_text MATCH ?";

/// The paths of every file `params` finds (its paging and songs ignored),
/// sorted, at most `cap`; and how many it finds. For a batch edit of a
/// search or of one of its groups ([`SearchParams::group_key`]).
pub fn search_paths(
    conn: &Connection,
    root: &Path,
    params: &SearchParams,
    favorites: &HashSet<String>,
    cap: u32,
) -> Result<(Vec<String>, u64), IndexError> {
    let start = Instant::now();
    let _span = search_span("paths", params).entered();
    let paths = paths_of(conn, root, params, favorites, cap);
    log_total("paths", start, &paths);
    paths
}

/// [`search_paths`], untimed.
fn paths_of(
    conn: &Connection,
    root: &Path,
    params: &SearchParams,
    favorites: &HashSet<String>,
    cap: u32,
) -> Result<(Vec<String>, u64), IndexError> {
    write_tag_groups(conn, params)?;
    let Filter {
        full_text,
        condition,
        values: filter_values,
        ..
    } = filter_of(conn, root, params, favorites)?;
    let (from, mut values) = match full_text {
        Some(text) => (TEXT_JOIN, vec![Value::Text(text)]),
        None => ("files f", Vec::new()),
    };
    values.extend(filter_values);
    let from = format!("{from}{}{}", mb_joins(), GroupBy::joins_sql(params.group));
    // Distinct: grouped by tag, a file may be there several times.
    let total: i64 = timed("paths count", || {
        conn.query_row(
            &format!("SELECT count(DISTINCT f.id) FROM {from} WHERE {condition}"),
            params_from_iter(values.iter()),
            |row| row.get(0),
        )
    })?;
    values.push(Value::Integer(i64::from(cap)));
    let paths = timed("paths", || -> Result<Vec<String>, IndexError> {
        let mut statement = conn.prepare(&format!(
            "SELECT DISTINCT f.path FROM {from} WHERE {condition} ORDER BY f.path LIMIT ?"
        ))?;
        let paths = statement
            .query_map(params_from_iter(values.iter()), |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(paths)
    })?;
    Ok((paths, u64::try_from(total).unwrap_or(0)))
}

/// The condition every file `params` finds meets.
fn filter_of(
    conn: &Connection,
    root: &Path,
    params: &SearchParams,
    favorites: &HashSet<String>,
) -> Result<Filter, IndexError> {
    // The words are in the text index join, not the condition.
    let full_text = params.q.as_deref().and_then(match_query);
    let (lower, upper) = root_range(root);
    let mut clauses = vec![
        "f.error IS NULL".to_owned(),
        "f.path >= ? AND f.path < ?".to_owned(),
    ];
    let mut values = vec![Value::Text(lower), Value::Text(upper)];
    let mut filter = |clause: String, value: &Option<String>| {
        if let Some(value) = value {
            clauses.push(clause);
            values.push(Value::Text(value.clone()));
        }
    };
    // A picked name finds every spelling of it (its key).
    filter(
        "f.artist_key = ?".to_owned(),
        &params.artist.as_deref().map(key_of_artist),
    );
    filter(
        "f.album_key = ?".to_owned(),
        &params.album.as_deref().map(key_of_album),
    );
    filter(
        format!("EXISTS (SELECT 1 FROM json_each({GENRES_SQL}) WHERE value = ?)"),
        &params.genre,
    );
    filter(
        format!("EXISTS (SELECT 1 FROM json_each({GENRES_SQL}) WHERE instr(fold(value), ?) > 0)"),
        &params.genre_contains.as_deref().map(fold),
    );
    filter("ma.type = ?".to_owned(), &params.artist_type);
    filter("ma.country = ?".to_owned(), &params.country);
    for (field, text) in [
        (SuggestField::Artist, &params.artist_contains),
        (SuggestField::Album, &params.album_contains),
    ] {
        if let Some(text) = text {
            let (clause, filter_values) = contains_filter(conn, field, text)?;
            clauses.push(clause);
            values.extend(filter_values);
        }
    }
    for (bound, clause) in [
        (params.tempo_min, "f.tempo >= ?"),
        (params.tempo_max, "f.tempo <= ?"),
    ] {
        if let Some(bound) = bound {
            clauses.push(format!("f.tempo > 0 AND {clause}"));
            values.push(Value::Real(bound));
        }
    }
    if let Some(id) = &params.artist_id {
        let (clause, artist_values) = artist_condition(id);
        clauses.push(clause);
        values.extend(artist_values);
    }
    if let Some((clause, track_values)) = instrument_condition(params) {
        clauses.push(clause);
        values.extend(track_values);
    }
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
    // A passage: the files of its hits (found once for all the filters).
    let runs = match &params.run {
        Some(search) => Some(match &params.run_hits {
            Some(hits) => Arc::clone(hits),
            None => Arc::new(timed("passage", || {
                search.hits(conn, params.family.as_deref())
            })?),
        }),
        None => None,
    };
    if let Some(hits) = &runs {
        let mut ids: Vec<i64> = hits.iter().map(|hit| hit.file_id).collect();
        ids.dedup();
        clauses.push("f.id IN (SELECT value FROM json_each(?))".to_owned());
        values.push(Value::Text(
            serde_json::to_string(&ids).unwrap_or_else(|_| "[]".to_owned()),
        ));
    }
    if params.only_favorites {
        // One parameter whatever the number of favorites: a JSON array.
        let list: Vec<&String> = favorites.iter().collect();
        clauses.push("f.path IN (SELECT value FROM json_each(?))".to_owned());
        values.push(Value::Text(
            serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_owned()),
        ));
    }
    if let Some(tagged) = &params.tagged {
        let mut listed = |clause: &str, paths: &[String]| {
            clauses.push(format!("f.path {clause} (SELECT value FROM json_each(?))"));
            values.push(Value::Text(
                serde_json::to_string(paths).unwrap_or_else(|_| "[]".to_owned()),
            ));
        };
        if let Some(only) = &tagged.only {
            listed("IN", only);
        }
        if !tagged.without.is_empty() {
            listed("NOT IN", &tagged.without);
        }
    }
    if let Some(song) = &params.song {
        clauses.push(format!("{} = ?", song_identity_sql(params.group)));
        values.push(Value::Text(song.clone()));
    }
    if let (Some(group), Some(key)) = (params.group, &params.group_key) {
        clauses.push(format!("{} = ?", group.key_sql()));
        values.push(Value::Text(key.clone()));
    }
    Ok(Filter {
        full_text,
        condition: clauses.join(" AND "),
        values,
        runs,
    })
}

/// [`search`] once its filter is known.
fn search_filtered(
    conn: &Connection,
    root: &Path,
    params: &SearchParams,
    favorites: &HashSet<String>,
    filter: Filter,
) -> Result<SearchResults, IndexError> {
    let Filter {
        full_text,
        condition,
        values,
        runs,
    } = filter;

    // The matches are joined only when a filter, the grouping or the songs
    // read them; the total only needs them for a filter or the songs.
    let filtered_by_match = params.genre.is_some()
        || params.genre_contains.is_some()
        || params.artist_type.is_some()
        || params.country.is_some()
        || params.songs
        || params.song.is_some()
        || (params.group.is_some() && params.group_key.is_some());
    let joins_when = |needed: bool| if needed { mb_joins() } else { String::new() };
    let tag_join = GroupBy::joins_sql(params.group);
    let count_joins = format!("{}{tag_join}", joins_when(filtered_by_match));
    let page_joins = format!(
        "{}{tag_join}",
        joins_when(filtered_by_match || params.group.is_some())
    );
    // (FROM of the count, before the joins, and of the page, their values;
    // the snippets; the order by relevance.) The text index ranks a file
    // found by its own text before one found by its match's names only.
    let (count_base, from_values, snippets, relevance) = match full_text.clone() {
        Some(text) => (
            TEXT_JOIN,
            vec![Value::Text(text)],
            own_snippets_sql(),
            format!("{}, f.path", text::RANK),
        ),
        None => (
            "files f",
            Vec::new(),
            "NULL".to_owned(),
            "lower(coalesce(f.artist, '')), lower(coalesce(f.album, '')), lower(f.title), f.path"
                .to_owned(),
        ),
    };
    // Easiest first reads each file's easiest track: joined to the page only.
    let (easiest, easiest_values) = if params.sort == SortBy::Easiest {
        easiest_join(params)
    } else {
        (String::new(), Vec::new())
    };
    // Longest match first reads each file's longest run: the page only.
    let longest = match (params.sort, &runs) {
        (SortBy::LongestMatch, Some(hits)) => Some(longest_runs_json(hits)),
        _ => None,
    };
    // An inner join (each hit file is there once, the filter keeps only
    // them): SQLite then walks the list and finds each file by id. A left
    // join scanned the whole list again for each file: 5 s for 3,400 hits.
    let best_run = if longest.is_some() {
        " JOIN (SELECT json_extract(value, '$[0]') AS file_id,
                            json_extract(value, '$[1]') AS notes FROM json_each(?)) best_run
          ON best_run.file_id = f.id"
    } else {
        ""
    };
    let page_from = format!("{count_base}{page_joins}{easiest}{best_run}");
    let count_from = format!("{count_base}{count_joins}");
    let mut count_values = from_values.clone();
    count_values.extend(values.iter().cloned());

    // Songs count their own way (below).
    let total: i64 = if params.songs {
        0
    } else {
        timed("count", || {
            conn.query_row(
                &format!("SELECT count(*) FROM {count_from} WHERE {condition}"),
                params_from_iter(count_values.iter()),
                |row| row.get(0),
            )
        })?
    };

    let inner = match params.sort {
        SortBy::Title => TITLE_ORDER.to_owned(),
        SortBy::Added => format!("f.added_at IS NULL, f.added_at DESC, {relevance}"),
        SortBy::Easiest => format!("easiest.position IS NULL, easiest.position, {relevance}"),
        SortBy::LongestMatch if longest.is_some() => {
            format!("best_run.notes DESC, {relevance}")
        }
        _ => relevance,
    };
    let (order, group_key) = match params.group {
        Some(group) => (format!("{}, {inner}", group.order_sql()), group.key_sql()),
        None => (inner.to_owned(), "NULL".to_owned()),
    };
    // Songs by their versions: inside their group, in the groups' order (a
    // group comes where its first song does). Computed on the songs: next
    // to `rank`, a second window would stop bm25() working.
    let songs_order = match params.sort {
        SortBy::MostVersions => "min(rank) OVER (PARTITION BY grp), versions DESC, rank",
        SortBy::FewestVersions => "min(rank) OVER (PARTITION BY grp), versions, rank",
        SortBy::Default
        | SortBy::Title
        | SortBy::Easiest
        | SortBy::Added
        | SortBy::LongestMatch => "rank",
    };
    let limit = params.limit.clamp(1, MAX_LIMIT);
    let mut page_values = from_values;
    page_values.extend(easiest_values);
    page_values.extend(longest.map(Value::Text));
    page_values.extend(values);
    page_values.push(Value::Integer(i64::from(limit)));
    page_values.push(Value::Integer(i64::from(params.offset)));
    let page = HitsPage {
        full_text: full_text.as_deref(),
        // The page rows carry their snippets.
        snippets_in_rows: true,
        favorites,
        runs: runs.as_deref().map(Vec::as_slice),
    };
    let (total, results, rows, keys) = if params.songs {
        let identity = song_identity_sql(params.group);
        let songs: i64 = timed("songs count", || {
            conn.query_row(
                &format!("SELECT count(DISTINCT {identity}) FROM {count_from} WHERE {condition}"),
                params_from_iter(count_values.iter()),
                |row| row.get(0),
            )
        })?;
        let (rows, keys) = song_rows(
            conn,
            root,
            params,
            &page,
            &format!(
                "WITH ranked AS MATERIALIZED (
                     SELECT f.id AS id, f.song_key AS song_key, {identity} AS song,
                            {group_key} AS grp, row_number() OVER (ORDER BY {order}) AS rank
                     FROM {page_from} WHERE {condition}),
                 songs AS (
                     SELECT song, min(rank) AS rank, count(*) AS versions, min(id) AS one_id,
                            min(song_key) AS song_key, min(grp) AS grp
                     FROM ranked GROUP BY song)
                 SELECT song, versions, one_id, song_key, grp FROM songs
                 ORDER BY {songs_order} LIMIT ? OFFSET ?"
            ),
            &page_values,
        )?;
        (songs, Vec::new(), rows, keys)
    } else {
        let hits = timed("page", || -> Result<Vec<PageHit>, IndexError> {
            let mut statement = conn.prepare(&format!(
                "SELECT f.id, f.path, f.title, f.artist, f.album, f.format, f.measure_count,
                        {snippets}, {group_key}, f.added_at
                 FROM {page_from} WHERE {condition} ORDER BY {order} LIMIT ? OFFSET ?"
            ))?;
            let rows = statement.query_map(params_from_iter(page_values.iter()), hit_from_row)?;
            Ok(rows.collect::<Result<_, _>>()?)
        })?;
        let (results, keys) = complete_hits(conn, root, params, &page, hits)?;
        (total, results, Vec::new(), keys)
    };
    let groups = match params.group {
        Some(group) => timed("groups", || {
            group_counts(
                conn,
                group,
                keys,
                &format!("{count_base}{page_joins}"),
                &condition,
                count_values,
            )
        })?,
        None => Vec::new(),
    };
    Ok(SearchResults {
        total: u64::try_from(total).unwrap_or(0),
        results,
        rows,
        groups,
        bars_pending: None,
        effort_pending: None,
    })
}

/// How a page's hits are completed: the full text (for snippets), whether
/// the rows carry their snippets already, the user's favorites.
struct HitsPage<'a> {
    full_text: Option<&'a str>,
    snippets_in_rows: bool,
    favorites: &'a HashSet<String>,
    /// A passage search's hits: the tracks' runs.
    runs: Option<&'a [RunHit]>,
}

/// A hit of a page with its file id and group key.
type PageHit = (i64, Option<String>, SearchHit);

/// A hit from a row `id, path, title, artist, album, format,
/// measure_count, snippet, group key, added_at`, with its id and group key.
fn hit_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<PageHit> {
    Ok((
        row.get::<_, i64>(0)?,
        row.get::<_, Option<String>>(8)?,
        SearchHit {
            path: row.get(1)?,
            title: row.get(2)?,
            artist: row.get(3)?,
            album: row.get(4)?,
            year: None,
            length_ms: None,
            mb_artist: None,
            mb_album: None,
            artist_ref: None,
            format: row.get(5)?,
            measure_count: row.get(6)?,
            added_at: row.get(9)?,
            tracks: Vec::new(),
            snippet: best_snippet(row.get(7)?),
            favorite: false,
            note_matches: Vec::new(),
            cover: None,
            group: None,
            mood: None,
        },
    ))
}

/// The hits with their matches, snippets, tracks, notes and favorites, and
/// their groups' keys in order.
fn complete_hits(
    conn: &Connection,
    root: &Path,
    params: &SearchParams,
    page: &HitsPage<'_>,
    hits: Vec<PageHit>,
) -> Result<(Vec<SearchHit>, Vec<String>), IndexError> {
    let ids: Vec<i64> = hits.iter().map(|(id, _, _)| *id).collect();
    let paths: Vec<&str> = hits.iter().map(|(_, _, hit)| hit.path.as_str()).collect();
    let details = timed("completion: matches", || match_details(conn, "mb", &paths))?;
    let snippets = match (page.full_text, page.snippets_in_rows) {
        (Some(text), false) => timed("completion: snippets", || snippets_of(conn, &ids, text))?,
        _ => HashMap::new(),
    };
    let tracks = timed("completion: tracks", || tracks_of(conn, &ids))?;
    // Only a song's versions show their moodbar.
    let moods = match params.song {
        Some(_) => timed("completion: moods", || moods_of(conn, &ids))?,
        None => HashMap::new(),
    };
    let note_matches = match (&params.notes, page.runs) {
        (Some(pattern), _) => timed("completion: notes", || note_matches_of(conn, &ids, pattern))?,
        (None, Some(hits)) => run_matches_of(hits, &ids),
        (None, None) => HashMap::new(),
    };
    let mut keys: Vec<String> = Vec::new();
    let mut results = Vec::with_capacity(hits.len());
    for (id, key, mut hit) in hits {
        if let Some(key) = &key
            && !keys.contains(key)
        {
            keys.push(key.clone());
        }
        hit.group = key;
        hit.mood = moods.get(&id).cloned();
        // Read, not taken: grouped by tag, a file may be there twice.
        if let Some(found) = details.get(&hit.path).cloned() {
            hit.year = found.year;
            hit.length_ms = found.length_ms;
            hit.artist_ref = found
                .artist_mbid
                .as_deref()
                .zip(found.artist.as_deref())
                .map(|(mbid, name)| ArtistRef::musicbrainz(mbid, name));
            hit.mb_artist = found.artist;
            hit.mb_album = found.album;
        }
        if let Some(snippet) = snippets.get(&id) {
            hit.snippet = Some(snippet.clone());
        }
        hit.tracks = tracks.get(&id).cloned().unwrap_or_default();
        hit.favorite = page.favorites.contains(&hit.path);
        hit.note_matches = note_matches.get(&id).cloned().unwrap_or_default();
        results.push(hit);
    }
    timed("completion: artists", || {
        fill_text_artists(conn, root, &mut results)
    })?;
    Ok((results, keys))
}

/// SQL: which song a file is a version of (with [`mb_joins`]) — its
/// artist's key (the matched artist's, as grouping) and its title's
/// (`files.song_key`), within its group when grouped (a song's versions on
/// two albums are two lines, one under each). A file without an artist or a
/// title is a song of its own.
fn song_identity_sql(group: Option<GroupBy>) -> String {
    let song = format!(
        "CASE WHEN {GROUP_ARTIST_KEY} = '' OR f.song_key IS NULL THEN 'file:' || f.id
              ELSE {GROUP_ARTIST_KEY} || char(31) || f.song_key END"
    );
    match group {
        Some(group) => format!("{} || char(30) || {song}", group.key_sql()),
        None => song,
    }
}

/// A song of the page, as `song_rows`' query lists it.
struct PageSong {
    identity: String,
    versions: u64,
    one_id: i64,
    song_key: Option<String>,
    group: Option<String>,
}

/// The page of songs `page_sql` lists (with `page_values`): a song found
/// in one file as that file's row, one found in several as a song line;
/// and the groups' keys in order.
fn song_rows(
    conn: &Connection,
    root: &Path,
    params: &SearchParams,
    page: &HitsPage<'_>,
    page_sql: &str,
    page_values: &[Value],
) -> Result<(Vec<SearchRow>, Vec<String>), IndexError> {
    let songs = timed("song page", || -> Result<Vec<PageSong>, IndexError> {
        let mut statement = conn.prepare(page_sql)?;
        let rows = statement.query_map(params_from_iter(page_values.iter()), |row| {
            Ok(PageSong {
                identity: row.get(0)?,
                versions: u64::try_from(row.get::<_, i64>(1)?).unwrap_or(0),
                one_id: row.get(2)?,
                song_key: row.get(3)?,
                group: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    })?;
    let mut keys: Vec<String> = Vec::new();
    for song in &songs {
        if let Some(group) = &song.group
            && !keys.contains(group)
        {
            keys.push(group.clone());
        }
    }

    // The songs found in one file: those files' rows.
    let single_ids: Vec<i64> = songs
        .iter()
        .filter(|song| song.versions == 1)
        .map(|song| song.one_id)
        .collect();
    let group_key = params
        .group
        .map_or_else(|| "NULL".to_owned(), GroupBy::key_sql);
    let hits = timed("song files", || -> Result<Vec<PageHit>, IndexError> {
        let mut statement = conn.prepare(&format!(
            "SELECT f.id, f.path, f.title, f.artist, f.album, f.format, f.measure_count, NULL,
                    {group_key}, f.added_at
             FROM files f{}{} WHERE f.id IN (SELECT value FROM json_each(?))",
            mb_joins(),
            GroupBy::joins_sql(params.group)
        ))?;
        let ids_json = serde_json::to_string(&single_ids).unwrap_or_else(|_| "[]".to_owned());
        let rows = statement.query_map([ids_json], hit_from_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    })?;
    let page_ids: Vec<i64> = hits.iter().map(|(id, _, _)| *id).collect();
    let (hits, _) = complete_hits(
        conn,
        root,
        params,
        &HitsPage {
            snippets_in_rows: false,
            ..*page
        },
        hits,
    )?;
    // By group too: a song of one file is there once per tag of it.
    let mut by_id: HashMap<(i64, Option<String>), SearchHit> = page_ids
        .into_iter()
        .zip(hits)
        .map(|(id, hit)| ((id, hit.group.clone()), hit))
        .collect();

    // The songs found in several: their lines, from all their versions.
    let several: Vec<&PageSong> = songs.iter().filter(|song| song.versions > 1).collect();
    let mut lines = timed("song lines", || {
        song_lines(conn, root, params.group, &several)
    })?;
    let rows = songs
        .iter()
        .filter_map(|song| {
            if song.versions == 1 {
                by_id
                    .remove(&(song.one_id, song.group.clone()))
                    .map(|hit| SearchRow::File(Box::new(hit)))
            } else {
                lines.remove(&song.identity).map(SearchRow::Song)
            }
        })
        .collect();
    Ok((rows, keys))
}

/// One version of a song, as `song_lines` reads it.
struct Version {
    title: String,
    artist: Option<String>,
    year: Option<i64>,
    song_mbid: Option<String>,
    mb_title: Option<String>,
    mb_year: Option<i64>,
    length_ms: Option<i64>,
    path: String,
}

/// The song lines of `songs` (by identity), from all their versions under
/// `root` (not only those the search found).
fn song_lines(
    conn: &Connection,
    root: &Path,
    group: Option<GroupBy>,
    songs: &[&PageSong],
) -> Result<HashMap<String, SongRow>, IndexError> {
    if songs.is_empty() {
        return Ok(HashMap::new());
    }
    let (lower, upper) = root_range(root);
    let song_keys: Vec<&str> = songs
        .iter()
        .filter_map(|song| song.song_key.as_deref())
        .collect();
    let mut statement = conn.prepare(&format!(
        "SELECT {}, f.title, coalesce(ma.name, f.artist), f.year, fm.song_mbid, ms.title, ms.year,
                ms.length_ms, f.path
         FROM files f{}{}
         WHERE f.error IS NULL AND f.path >= ?1 AND f.path < ?2
           AND f.song_key IN (SELECT value FROM json_each(?3))",
        song_identity_sql(group),
        mb_joins(),
        GroupBy::joins_sql(group)
    ))?;
    let keys_json = serde_json::to_string(&song_keys).unwrap_or_else(|_| "[]".to_owned());
    let rows = statement.query_map(params![lower, upper, keys_json], |row| {
        Ok((
            row.get::<_, String>(0)?,
            Version {
                title: row.get(1)?,
                artist: row.get(2)?,
                year: row.get(3)?,
                song_mbid: row.get(4)?,
                mb_title: row.get(5)?,
                mb_year: row.get(6)?,
                length_ms: row.get(7)?,
                path: row.get(8)?,
            },
        ))
    })?;
    let mut versions: HashMap<String, Vec<Version>> = HashMap::new();
    for row in rows {
        let (identity, version) = row?;
        versions.entry(identity).or_default().push(version);
    }
    Ok(songs
        .iter()
        .filter_map(|song| {
            let found = versions.remove(&song.identity)?;
            Some((song.identity.clone(), song_line(song, &found)))
        })
        .collect())
}

/// A song's line from its versions: its sure MusicBrainz song's title,
/// year and length (the song most versions are matched to, the earliest
/// on a tie), else the most written title and the earliest year of the
/// files' own; the most written artist.
fn song_line(song: &PageSong, versions: &[Version]) -> SongRow {
    let mut matched: HashMap<&str, (usize, &Version)> = HashMap::new();
    for version in versions {
        if let Some(mbid) = version.song_mbid.as_deref() {
            matched.entry(mbid).or_insert((0, version)).0 += 1;
        }
    }
    let chosen = matched
        .into_iter()
        .max_by(
            |(left_mbid, (left_count, left)), (right_mbid, (right_count, right))| {
                left_count
                    .cmp(right_count)
                    // Earlier first (a year beats none), then the mbid.
                    .then_with(|| {
                        right
                            .mb_year
                            .unwrap_or(i64::MAX)
                            .cmp(&left.mb_year.unwrap_or(i64::MAX))
                    })
                    .then_with(|| right_mbid.cmp(left_mbid))
            },
        )
        .map(|(_, (_, version))| version);
    let written_title =
        most_written(versions.iter().map(|version| song_title(&version.title))).unwrap_or_default();
    let artist = most_written(
        versions
            .iter()
            .filter_map(|version| version.artist.as_deref()),
    );
    let (title, year, length_ms, sample) = match chosen {
        Some(version) => (
            version
                .mb_title
                .clone()
                .filter(|title| !title.trim().is_empty())
                .unwrap_or(written_title),
            version.mb_year,
            version.length_ms,
            version.path.clone(),
        ),
        None => (
            written_title,
            versions.iter().filter_map(|version| version.year).min(),
            None,
            versions
                .iter()
                .map(|version| version.path.clone())
                .min()
                .unwrap_or_default(),
        ),
    };
    SongRow {
        key: song.identity.clone(),
        title,
        artist,
        year: year.and_then(|year| u16::try_from(year).ok()),
        length_ms,
        versions: song.versions,
        total_versions: u64::try_from(versions.len()).unwrap_or(0),
        group: song.group.clone(),
        cover: None,
        sample_path: sample,
    }
}

/// The most written of `names` (blank ones left out): mixed case before
/// all lower or upper case on a tie, then the first in byte order.
fn most_written<'a>(names: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for name in names.filter(|name| !name.trim().is_empty()) {
        *counts.entry(name).or_default() += 1;
    }
    let flat = |name: &str| name == name.to_lowercase() || name == name.to_uppercase();
    counts
        .into_iter()
        .min_by(|(left, left_count), (right, right_count)| {
            right_count
                .cmp(left_count)
                .then_with(|| flat(left).cmp(&flat(right)))
                .then_with(|| left.cmp(right))
        })
        .map(|(name, _)| name.to_owned())
}

/// How many matches the groups `keys` (a page's, in order) have in all:
/// one query, the keys as a JSON array.
fn group_counts(
    conn: &Connection,
    group: GroupBy,
    keys: Vec<String>,
    from: &str,
    condition: &str,
    mut values: Vec<Value>,
) -> Result<Vec<GroupCount>, IndexError> {
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    let key_sql = group.key_sql();
    let (first_sql, second_sql) = group.name_sql();
    let has_second = second_sql.is_some();
    let second_sql = second_sql.unwrap_or_else(|| "''".to_owned());
    values.push(Value::Text(
        serde_json::to_string(&keys).unwrap_or_else(|_| "[]".to_owned()),
    ));
    // The most written of a name part per group (mixed case before all
    // lower or upper case on a tie).
    let most_written = |part: &str| {
        format!(
            "SELECT key, {part} AS name, row_number() OVER (PARTITION BY key
                 ORDER BY count(*) DESC, {part} = lower({part}) OR {part} = upper({part}), {part})
                 AS rank
             FROM found GROUP BY key, {part}"
        )
    };
    let (firsts, seconds) = (most_written("first"), most_written("second"));
    // Per group: its matches, and its most written names.
    let mut statement = conn.prepare(&format!(
        "WITH found AS MATERIALIZED (
             SELECT {key_sql} AS key, {first_sql} AS first, {second_sql} AS second FROM {from}
             WHERE {condition} AND {key_sql} IN (SELECT value FROM json_each(?))),
         firsts AS ({firsts}),
         seconds AS ({seconds})
         SELECT found.key, count(*), firsts.name, seconds.name FROM found
         JOIN firsts ON firsts.key = found.key AND firsts.rank = 1
         JOIN seconds ON seconds.key = found.key AND seconds.rank = 1
         GROUP BY found.key"
    ))?;
    let rows = statement.query_map(params_from_iter(values.iter()), |row| {
        let (first, second) = (row.get::<_, String>(2)?, row.get::<_, String>(3)?);
        let name = if has_second {
            format!("{first}\u{1f}{second}")
        } else {
            first
        };
        Ok((row.get::<_, String>(0)?, (row.get::<_, i64>(1)?, name)))
    })?;
    let mut found: HashMap<String, (i64, String)> = rows.collect::<Result<_, _>>()?;
    Ok(keys
        .into_iter()
        .map(|key| {
            let (count, name) = found.remove(&key).unwrap_or_default();
            GroupCount {
                count: u64::try_from(count).unwrap_or(0),
                name,
                key,
            }
        })
        .collect())
}

/// The snippets of the files `file_ids` that the text index query `text`
/// finds in their own text, by file id.
///
/// One pass over the query's matches, the snippets made only for the
/// page's files (their ids as `,1,2,3,`). FTS5 refuses `snippet()` beside
/// an `IN (…)` on the rowid, and one `MATCH … AND rowid = ?` per file
/// costs as much as a whole pass each.
fn snippets_of(
    conn: &Connection,
    file_ids: &[i64],
    text: &str,
) -> Result<HashMap<i64, String>, IndexError> {
    if file_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut statement = conn.prepare_cached(&format!(
        "SELECT rowid, CASE WHEN instr(?2, ',' || rowid || ',') > 0 THEN {} END AS own \
         FROM files_text WHERE files_text MATCH ?1 AND own IS NOT NULL",
        own_snippets_sql()
    ))?;
    let ids = file_ids
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let rows = statement.query_map(params![text, format!(",{ids},")], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(1)?))
    })?;
    let mut found = HashMap::with_capacity(file_ids.len());
    for row in rows {
        let (id, snippets) = row?;
        if let Some(snippet) = best_snippet(snippets) {
            found.insert(id, snippet);
        }
    }
    Ok(found)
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
    let mut statement = conn.prepare_cached(&format!(
        "SELECT file_id, idx, name, instrument, family, tuning_name, string_count, capo,
                is_percussion, has_tab, has_lyrics, has_chords, fill_ratio,
                single_ratio, chord_ratio, arpeggio_ratio, thumb_bass_ratio,
                strings_used, pitch_low, pitch_high, {EFFORT_COLUMNS}
         FROM tracks WHERE file_id IN (SELECT value FROM json_each(?1))
         ORDER BY file_id, idx"
    ))?;
    let rows = statement.query_map([ids], |row| {
        let family: String = row.get(4)?;
        Ok((
            row.get::<_, i64>(0)?,
            TrackRecord {
                index: row.get(1)?,
                name: row.get(2)?,
                instrument: row.get(3)?,
                effort: effort_from_row(row, 20, &family)?,
                family,
                tuning_name: row.get(5)?,
                string_count: row.get(6)?,
                capo: row.get(7)?,
                is_percussion: row.get(8)?,
                has_tab: row.get(9)?,
                has_lyrics: row.get(10)?,
                has_chords: row.get(11)?,
                fill_ratio: row.get::<_, f64>(12)? as f32,
                strings_used: row.get(17)?,
                pitch_low: row.get(18)?,
                pitch_high: row.get(19)?,
                style: style_from_row(row, 13)?,
                melody: None,
                notation: TrackNotation::default(),
                bars: Vec::new(),
            },
        ))
    })?;
    for row in rows {
        let (file_id, track) = row?;
        by_file.entry(file_id).or_default().push(track);
    }
    Ok(by_file)
}

/// `[[file id, its longest run], …]` of a passage search's hits.
fn longest_runs_json(hits: &[RunHit]) -> String {
    let mut longest: Vec<(i64, u16)> = Vec::new();
    for hit in hits {
        match longest.last_mut() {
            Some((file_id, notes)) if *file_id == hit.file_id => *notes = (*notes).max(hit.run),
            _ => longest.push((hit.file_id, hit.run)),
        }
    }
    serde_json::to_string(&longest).unwrap_or_else(|_| "[]".to_owned())
}

/// The runs of the files `file_ids` among a passage search's `hits` (in
/// file and track order), by file id.
fn run_matches_of(hits: &[RunHit], file_ids: &[i64]) -> HashMap<i64, Vec<NoteMatch>> {
    let wanted: HashSet<i64> = file_ids.iter().copied().collect();
    let mut by_file: HashMap<i64, Vec<NoteMatch>> = HashMap::new();
    for hit in hits.iter().filter(|hit| wanted.contains(&hit.file_id)) {
        by_file.entry(hit.file_id).or_default().push(NoteMatch {
            track: hit.track,
            bar: hit.first_bar.saturating_add(1),
            last_bar: hit.last_bar.saturating_add(1),
            run: Some(hit.run),
            of: Some(hit.of),
        });
    }
    by_file
}

/// The tracks of the files `file_ids` playing `pattern`, with the bars of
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
        if let Some((first, last)) = pattern.first_bars(&text, &marks) {
            by_file.entry(file_id).or_default().push(NoteMatch {
                track,
                bar: first.saturating_add(1),
                last_bar: last.saturating_add(1),
                run: None,
                of: None,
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
/// first, then the most used. A value whose files' sure MusicBrainz artist
/// (album) has the text in its name or an alias (title) is suggested too,
/// after those starting with it ("GNR" for "guns n").
pub fn suggest(
    conn: &Connection,
    root: &Path,
    params: &SuggestParams,
) -> Result<Vec<FacetCount>, IndexError> {
    let start = Instant::now();
    let _span = tracing::info_span!(
        "suggest",
        field = ?params.field,
        text = params.text.as_str(),
    )
    .entered();
    let suggestions = suggestions(conn, root, params);
    log_total("suggest", start, &suggestions);
    suggestions
}

/// [`suggest`]'s statements.
fn suggestions(
    conn: &Connection,
    root: &Path,
    params: &SuggestParams,
) -> Result<Vec<FacetCount>, IndexError> {
    let (lower, upper) = root_range(root);
    let typed = fold(params.text.trim());
    let column = params.field.column();
    // The values go in the order of their `?` in the SQL.
    let mut values: Vec<Value> = Vec::new();

    let (mbids, mbid_column, mb_values) = match params.field {
        SuggestField::Artist => (
            artists_containing("?", "?"),
            "artist_mbid",
            vec![
                Value::Text(typed.clone()),
                Value::Text(key_or_none(artist_key(params.text.trim()))),
            ],
        ),
        SuggestField::Album => (
            albums_containing("?"),
            "album_mbid",
            vec![Value::Text(typed.clone())],
        ),
    };
    let by_name = !typed.is_empty() && timed("suggest names", || exists(conn, &mbids, &mb_values))?;
    let (named, join, by_name_sql) = if by_name {
        values.extend(mb_values);
        (
            format!("named AS ({mbids}),"),
            format!(
                " LEFT JOIN mb.file_match fm ON fm.path = f.path AND {}",
                sure_match_sql("fm")
            ),
            format!("max(fm.{mbid_column} IN (SELECT mbid FROM named))"),
        )
    } else {
        (String::new(), String::new(), "0".to_owned())
    };

    values.push(Value::Text(lower));
    values.push(Value::Text(upper));
    let mut clauses = String::new();
    if params.field == SuggestField::Album {
        if let Some(artist) = &params.artist {
            values.push(Value::Text(key_of_artist(artist)));
            clauses.push_str(" AND f.artist_key = ?");
        }
        if let Some(artist) = &params.artist_contains {
            let (clause, filter_values) = contains_filter(conn, SuggestField::Artist, artist)?;
            values.extend(filter_values);
            clauses.push_str(&format!(" AND {clause}"));
        }
        if let Some(id) = &params.artist_id {
            let (clause, filter_values) = artist_condition(id);
            values.extend(filter_values);
            clauses.push_str(&format!(" AND {clause}"));
        }
    }
    // Each distinct spelling folded once (materialized, so the score isn't
    // computed again): 2 starting with the text, 1 containing it (or by a
    // MusicBrainz name), 0 neither; nothing to fold when nothing is typed.
    let score = if typed.is_empty() {
        "1".to_owned()
    } else {
        values.push(Value::Text(typed.clone()));
        values.push(Value::Text(typed));
        "CASE WHEN instr(fold(value), ?) = 1 THEN 2
              WHEN instr(fold(value), ?) > 0 OR by_name THEN 1 ELSE 0 END"
            .to_owned()
    };
    values.push(Value::Integer(i64::from(
        params.limit.clamp(1, MAX_SUGGEST_LIMIT),
    )));
    let key_column = params.field.key_column();
    // One suggestion per key ("Iron Maiden", "iron maiden"…): its most
    // used spelling (mixed case before all lower or upper case on a tie),
    // with the files of every spelling, scored by its best spelling.
    let sql = format!(
        "WITH {named}
         spellings AS (
             SELECT f.{key_column} AS key, f.{column} AS value, count(*) AS files,
                    {by_name_sql} AS by_name
             FROM files f{join}
             WHERE f.error IS NULL AND f.path >= ? AND f.path < ?
               AND f.{key_column} IS NOT NULL{clauses}
             GROUP BY f.{key_column}, f.{column}),
         scored AS MATERIALIZED (
             SELECT key, value, files, {score} AS score FROM spellings),
         ranked AS (
             SELECT value,
                    sum(files) OVER (PARTITION BY key) AS total,
                    max(score) OVER (PARTITION BY key) AS best,
                    row_number() OVER (PARTITION BY key ORDER BY files DESC,
                        value = lower(value) OR value = upper(value), value) AS rank
             FROM scored)
         SELECT value, total FROM ranked WHERE rank = 1 AND best > 0
         ORDER BY best DESC, total DESC, value COLLATE NOCASE
         LIMIT ?"
    );
    timed("suggest", || -> Result<Vec<FacetCount>, IndexError> {
        let mut statement = conn.prepare(&sql)?;
        let rows = statement.query_map(params_from_iter(values.iter()), |row| {
            Ok(FacetCount {
                value: row.get(0)?,
                count: u64::try_from(row.get::<_, i64>(1)?).unwrap_or(0),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    })
}

/// The tunings and instrument families under the root, and the genres,
/// artist types and countries of the files' sure MusicBrainz matches, with
/// how many files have each, sorted by value.
pub fn facets(conn: &Connection, root: &Path) -> Result<Facets, IndexError> {
    timed("facets", || facet_lists(conn, root))
}

/// [`facets`]' statements.
fn facet_lists(conn: &Connection, root: &Path) -> Result<Facets, IndexError> {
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
    let matched = format!(
        "files f JOIN mb.file_match fm ON fm.path = f.path AND {}",
        sure_match_sql("fm")
    );
    let artist_facet = |column: &str| {
        facet(
            conn,
            &format!(
                "SELECT ma.{column}, count(*) FROM {matched}
                 JOIN mb.mb_artist ma ON ma.mbid = fm.artist_mbid
                 WHERE {UNDER_ROOT} AND ma.{column} IS NOT NULL AND ma.{column} != ''
                 GROUP BY ma.{column} ORDER BY ma.{column} COLLATE NOCASE"
            ),
            range,
        )
    };
    let genres = facet(
        conn,
        &format!(
            "SELECT genre.value, count(*) FROM {matched}
             LEFT JOIN mb.mb_artist ma ON ma.mbid = fm.artist_mbid
             LEFT JOIN mb.mb_album mal ON mal.mbid = fm.album_mbid
             LEFT JOIN mb.mb_song ms ON ms.mbid = fm.song_mbid
             JOIN json_each({GENRES_SQL}) genre
             WHERE {UNDER_ROOT}
             GROUP BY genre.value ORDER BY genre.value COLLATE NOCASE"
        ),
        range,
    )?;
    let tempo = conn
        .query_row(
            &format!(
                "SELECT min(f.tempo), max(f.tempo) FROM files f WHERE {UNDER_ROOT} AND f.tempo > 0"
            ),
            [&lower, &upper],
            |row| Ok((row.get::<_, Option<f64>>(0)?, row.get::<_, Option<f64>>(1)?)),
        )
        .map(|bounds| match bounds {
            (Some(min), Some(max)) => Some(TempoRange { min, max }),
            _ => None,
        })?;
    Ok(Facets {
        tunings: track_facet("tuning_name")?,
        families: track_facet("family")?,
        tempo,
        genres,
        artist_types: artist_facet("type")?,
        countries: artist_facet("country")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::index::passage::{RunSearch, SourceBars};
    use crate::store::index::store::tests::{entry, failed, memory_db, track};
    use crate::store::index::store::write_entry;
    use crate::store::index::text::{NamesOf, refresh_names};

    /// An empty index with (empty) MusicBrainz tables attached.
    fn searchable_db() -> Connection {
        let conn = memory_db();
        attach_musicbrainz(&conn, None).expect("attach");
        conn
    }

    fn library() -> Connection {
        let conn = searchable_db();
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
            artist_id: None,
            limit: DEFAULT_SUGGEST_LIMIT,
        }
    }

    /// Iron Maiden written three ways (most often "Iron Maiden"), an album
    /// two ways.
    fn spelled_library() -> Connection {
        let conn = searchable_db();
        let rows = [
            entry("/music/im/1.gp5", "Aces High", "Iron Maiden", vec![]),
            entry("/music/im/2.gp5", "Wasted Years", "Iron Maiden", vec![]),
            entry("/music/im/3.gp5", "The Trooper", "iron maiden", vec![]),
            entry("/music/im/4.gp5", "Flight of Icarus", "Iron maiden", vec![]),
            entry("/music/beatles/1.gp5", "Help", "The Beatles", vec![]),
            entry("/music/beatles/2.gp5", "Yesterday", "Beatles", vec![]),
            entry("/music/beatles/3.gp5", "Let It Be", "BEATLES", vec![]),
        ];
        for row in &rows {
            write_entry(&conn, row, 1).expect("write");
        }
        conn.execute_batch(
            "UPDATE files SET album = 'Piece Of Mind', album_key = 'piece of mind'
                 WHERE path IN ('/music/im/3.gp5', '/music/im/4.gp5');
             UPDATE files SET album = 'piece of  mind', album_key = 'piece of mind'
                 WHERE path = '/music/im/1.gp5';",
        )
        .expect("albums");
        conn
    }

    #[test]
    fn every_spelling_of_a_name_is_one_suggestion_named_by_the_most_used() {
        let conn = spelled_library();
        assert_eq!(
            suggested(&conn, artists("iron")),
            [("Iron Maiden".to_owned(), 4)]
        );
        // "The Beatles", "Beatles" and "BEATLES" meet; on a tie the mixed
        // case wins; "the b" finds them by one spelling.
        assert_eq!(
            suggested(&conn, artists("beat")),
            [("Beatles".to_owned(), 3)]
        );
        assert_eq!(
            suggested(&conn, artists("the b")),
            [("Beatles".to_owned(), 3)]
        );
        let albums = SuggestParams {
            field: SuggestField::Album,
            text: "piece".to_owned(),
            artist: Some("IRON MAIDEN".to_owned()),
            artist_contains: None,
            artist_id: None,
            limit: DEFAULT_SUGGEST_LIMIT,
        };
        assert_eq!(suggested(&conn, albums), [("Piece Of Mind".to_owned(), 3)]);
    }

    #[test]
    fn a_picked_name_finds_every_spelling_and_groups_as_one() {
        let conn = spelled_library();
        let picked = |artist: &str, album: Option<&str>| {
            find(
                &conn,
                SearchParams {
                    artist: Some(artist.to_owned()),
                    album: album.map(str::to_owned),
                    ..SearchParams::default()
                },
            )
            .len()
        };
        assert_eq!(picked("iron maiden", None), 4);
        assert_eq!(picked("Beatles, The", None), 3);
        assert_eq!(picked("Iron Maiden", Some("PIECE OF MIND")), 3);
        assert_eq!(picked("  ", None), 0);
        let by_artist = grouped(&conn, GroupBy::Artist, DEFAULT_LIMIT);
        assert_eq!(
            counts(&by_artist),
            [("Beatles".to_owned(), 3), ("Iron Maiden".to_owned(), 4)]
        );
        let keys: Vec<Option<&str>> = by_artist
            .results
            .iter()
            .map(|hit| hit.group.as_deref())
            .collect();
        assert_eq!(keys[..3], [Some("beatles"); 3]);
        assert_eq!(keys[3..], [Some("ironmaiden"); 4]);
        let by_album = grouped(&conn, GroupBy::Album, DEFAULT_LIMIT);
        // The artist's and the album's most written spellings, each on
        // its own ("Iron Maiden" on a three-way tie, "Piece Of Mind" twice).
        let piece = by_album
            .groups
            .iter()
            .find(|group| group.key == "ironmaiden\u{1f}piece of mind")
            .expect("one album group");
        assert_eq!(
            (piece.count, piece.name.as_str()),
            (3, "Iron Maiden\u{1f}Piece Of Mind")
        );
    }

    /// `spelled_library` with Aces High in three files (one numbered) and
    /// two "Intro"s without an artist.
    fn versions_library() -> Connection {
        let conn = spelled_library();
        let rows = [
            entry("/music/im/5.gp5", "01 - Aces High", "iron maiden", vec![]),
            entry("/music/im/6.gp5", "aces  high", "Iron Maiden", vec![]),
            entry("/music/none/1.gp5", "Intro", " ", vec![]),
            entry("/music/none/2.gp5", "Intro", " ", vec![]),
        ];
        for row in &rows {
            write_entry(&conn, row, 1).expect("write");
        }
        conn
    }

    fn by_song(
        conn: &Connection,
        params: SearchParams,
        favorites: &HashSet<String>,
    ) -> SearchResults {
        let params = SearchParams {
            songs: true,
            limit: DEFAULT_LIMIT,
            ..params
        };
        search(conn, Path::new("/music"), &params, favorites).expect("search")
    }

    /// Each row as ("song" | "file", title, versions found / all).
    fn row_summary(results: &SearchResults) -> Vec<(&'static str, String, String)> {
        results
            .rows
            .iter()
            .map(|row| match row {
                SearchRow::File(hit) => ("file", hit.title.clone(), String::new()),
                SearchRow::Song(song) => (
                    "song",
                    song.title.clone(),
                    format!("{}/{}", song.versions, song.total_versions),
                ),
            })
            .collect()
    }

    #[test]
    fn results_sort_by_the_date_added_newest_first() -> Result<(), IndexError> {
        let conn = library();
        conn.execute_batch(
            "UPDATE files SET added_at = 7 WHERE title = 'One';
             UPDATE files SET added_at = 9 WHERE title = 'Master of Puppets';
             UPDATE files SET added_at = NULL WHERE title = 'Halo';",
        )?;
        let params = SearchParams {
            sort: SortBy::Added,
            limit: DEFAULT_LIMIT,
            ..SearchParams::default()
        };
        let hits = search(&conn, Path::new("/music"), &params, &HashSet::new())?.results;
        let found: Vec<(&str, Option<i64>)> = hits
            .iter()
            .map(|hit| (hit.title.as_str(), hit.added_at))
            .collect();
        assert_eq!(
            found,
            [
                ("Master of Puppets", Some(9)),
                ("One", Some(7)),
                ("Halo", None)
            ],
            "undated last"
        );
        Ok(())
    }

    #[test]
    fn results_sort_by_title_or_by_versions_inside_their_groups() {
        let conn = versions_library();
        // By title: the track number and case left out, across artists.
        let titles = find(
            &conn,
            SearchParams {
                sort: SortBy::Title,
                ..SearchParams::default()
            },
        );
        assert_eq!(
            titles[..3],
            ["Aces High", "01 - Aces High", "aces  high"],
            "{titles:?}"
        );
        assert_eq!(titles[titles.len() - 2..], ["Wasted Years", "Yesterday"]);
        assert!(
            titles.iter().position(|title| title == "Help")
                < titles.iter().position(|title| title == "Let It Be")
        );

        // Songs by the versions found: most, then fewest first.
        let sorted = |sort, group| {
            let results = by_song(
                &conn,
                SearchParams {
                    sort,
                    group,
                    ..SearchParams::default()
                },
                &HashSet::new(),
            );
            let groups: Vec<Option<String>> = results
                .rows
                .iter()
                .map(|row| match row {
                    SearchRow::File(hit) => hit.group.clone(),
                    SearchRow::Song(song) => song.group.clone(),
                })
                .collect();
            (row_summary(&results), groups)
        };
        let (most, _) = sorted(SortBy::MostVersions, None);
        assert_eq!(most[0], ("song", "Aces High".to_owned(), "3/3".to_owned()));
        let (fewest, _) = sorted(SortBy::FewestVersions, None);
        assert_eq!(
            fewest.last(),
            Some(&("song", "Aces High".to_owned(), "3/3".to_owned()))
        );
        assert_eq!(fewest.len(), most.len());

        // Grouped: the groups keep their order, the songs sort inside.
        let (rows, groups) = sorted(SortBy::MostVersions, Some(GroupBy::Artist));
        let first_maiden = groups
            .iter()
            .position(|group| group.as_deref() == Some("ironmaiden"))
            .expect("an Iron Maiden group");
        assert!(
            groups[..first_maiden]
                .iter()
                .all(|group| group.as_deref() == Some("beatles"))
        );
        assert_eq!(rows[first_maiden].1, "Aces High");
        assert_eq!(groups.last(), Some(&Some(String::new())), "no artist: last");

        // With typed text (ranked by bm25), grouped or not.
        for group in [None, Some(GroupBy::Artist)] {
            let found = by_song(
                &conn,
                SearchParams {
                    q: Some("high".to_owned()),
                    sort: SortBy::FewestVersions,
                    group,
                    ..SearchParams::default()
                },
                &HashSet::new(),
            );
            assert_eq!(
                row_summary(&found),
                [("song", "Aces High".to_owned(), "3/3".to_owned())],
                "{group:?}"
            );
        }
    }

    fn tagged(paths: TaggedPaths) -> SearchParams {
        SearchParams {
            tagged: Some(Arc::new(paths)),
            limit: DEFAULT_LIMIT,
            ..SearchParams::default()
        }
    }

    #[test]
    fn tags_keep_or_leave_out_their_files() -> Result<(), IndexError> {
        let conn = versions_library();
        let listed = |paths: &[&str]| paths.iter().map(|&path| path.to_owned()).collect();
        let total = |paths: TaggedPaths| {
            search(&conn, Path::new("/music"), &tagged(paths), &HashSet::new())
                .map(|found| found.total)
        };
        let only: Vec<String> = listed(&["/music/im/5.gp5", "/music/im/6.gp5", "/gone.gp5"]);
        let kept = TaggedPaths {
            only: Some(only.clone()),
            ..TaggedPaths::default()
        };
        assert_eq!(total(kept)?, 2);
        let none = TaggedPaths {
            only: Some(Vec::new()),
            ..TaggedPaths::default()
        };
        assert_eq!(total(none)?, 0, "a tag on no file");
        let without = TaggedPaths {
            without: listed(&["/music/im/5.gp5"]),
            ..TaggedPaths::default()
        };
        assert_eq!(total(without)?, 10);
        let both = TaggedPaths {
            only: Some(only),
            without: listed(&["/music/im/5.gp5"]),
            ..TaggedPaths::default()
        };
        assert_eq!(total(both)?, 1);
        Ok(())
    }

    /// `versions_library` grouped by a namespace: 5.gp5 is calm and sad,
    /// 6.gp5 calm, the rest neither.
    fn by_mood() -> SearchParams {
        let mood = |path: &str, tag: i64, name: &str| (path.to_owned(), tag, name.to_owned());
        SearchParams {
            group: Some(GroupBy::Tag(3)),
            ..tagged(TaggedPaths {
                groups: vec![
                    mood("/music/im/5.gp5", 12, "Sad"),
                    mood("/music/im/5.gp5", 7, "calm"),
                    mood("/music/im/6.gp5", 7, "calm"),
                ],
                ..TaggedPaths::default()
            })
        }
    }

    #[test]
    fn a_file_is_grouped_under_each_of_its_tags() -> Result<(), IndexError> {
        let conn = versions_library();
        let root = Path::new("/music");
        let found = search(&conn, root, &by_mood(), &HashSet::new())?;
        assert_eq!(found.total, 12, "5.gp5 twice, of 11 files");
        let first: Vec<(&str, Option<&str>)> = found.results[..4]
            .iter()
            .map(|hit| (hit.path.as_str(), hit.group.as_deref()))
            .collect();
        assert_eq!(
            first,
            [
                ("/music/im/5.gp5", Some("7")),
                ("/music/im/6.gp5", Some("7")),
                ("/music/im/5.gp5", Some("12")),
                (found.results[3].path.as_str(), Some("")),
            ],
            "by the tags' names, the files without one last"
        );
        let groups: Vec<(&str, u64, &str)> = found
            .groups
            .iter()
            .map(|group| (group.key.as_str(), group.count, group.name.as_str()))
            .collect();
        assert_eq!(groups, [("7", 2, "calm"), ("12", 1, "Sad"), ("", 9, "")]);
        assert_eq!(
            found.results[0].tracks, found.results[2].tracks,
            "complete both times"
        );
        assert_eq!(
            found.results[0].artist_ref, found.results[2].artist_ref,
            "complete both times"
        );

        // Page by page, the same rows.
        let mut paged = Vec::new();
        for offset in 0..12 {
            let page = SearchParams {
                limit: 1,
                offset,
                ..by_mood()
            };
            paged.extend(search(&conn, root, &page, &HashSet::new())?.results);
        }
        assert_eq!(paged, found.results);

        // With typed text (its rank and snippets).
        let words = SearchParams {
            q: Some("aces".to_owned()),
            ..by_mood()
        };
        let found = search(&conn, root, &words, &HashSet::new())?;
        assert_eq!(found.total, 4);
        assert!(found.results.iter().all(|hit| hit.snippet.is_some()));
        Ok(())
    }

    #[test]
    fn songs_group_under_their_files_tags() -> Result<(), IndexError> {
        let conn = versions_library();
        let found = by_song(&conn, by_mood(), &HashSet::new());
        let rows: Vec<(&str, String, Option<&str>)> = found
            .rows
            .iter()
            .take(3)
            .zip(row_summary(&found))
            .map(|(row, (kind, title, _))| match row {
                SearchRow::File(hit) => (kind, title, hit.group.as_deref()),
                SearchRow::Song(song) => (kind, title, song.group.as_deref()),
            })
            .collect();
        assert_eq!(rows[0], ("song", "Aces High".to_owned(), Some("7")));
        assert_eq!(rows[1], ("file", "01 - Aces High".to_owned(), Some("12")));
        assert_eq!(rows[2].2, Some(""));
        // Opened, the song's versions of that group only.
        let Some(SearchRow::Song(aces)) = found.rows.first() else {
            panic!("a song line")
        };
        let versions = SearchParams {
            song: Some(aces.key.clone()),
            ..by_mood()
        };
        let versions = search(&conn, Path::new("/music"), &versions, &HashSet::new())?;
        assert_eq!(versions.total, 2);

        // A file alone under its two tags is a row under each.
        let twice = SearchParams {
            q: Some("01".to_owned()),
            ..by_mood()
        };
        let found = by_song(&conn, twice, &HashSet::new());
        assert_eq!(found.rows.len(), 2, "{:?}", row_summary(&found));
        Ok(())
    }

    #[test]
    fn a_tag_group_s_paths_are_listed_once() -> Result<(), IndexError> {
        let conn = versions_library();
        let paths = |params: SearchParams| {
            search_paths(&conn, Path::new("/music"), &params, &HashSet::new(), 100)
        };
        let (all, total) = paths(by_mood())?;
        assert_eq!((all.len(), total), (11, 11));
        let calm = SearchParams {
            group_key: Some("7".to_owned()),
            ..by_mood()
        };
        assert_eq!(paths(calm)?.0, ["/music/im/5.gp5", "/music/im/6.gp5"]);
        let untagged = SearchParams {
            group_key: Some(String::new()),
            ..by_mood()
        };
        assert_eq!(paths(untagged)?.1, 9);
        Ok(())
    }

    #[test]
    fn songs_found_in_several_files_are_one_line() {
        let conn = versions_library();
        let all = by_song(&conn, SearchParams::default(), &HashSet::new());
        let rows = row_summary(&all);
        // 7 songs + 2 lone Intros (no artist) = 9 rows, of 11 files.
        assert_eq!(all.total, 9);
        assert!(all.results.is_empty());
        assert!(rows.contains(&("song", "Aces High".to_owned(), "3/3".to_owned())));
        assert_eq!(rows.iter().filter(|row| row.1 == "Intro").count(), 2);
        assert_eq!(rows.iter().filter(|row| row.0 == "song").count(), 1);
        let Some(SearchRow::Song(aces)) = all
            .rows
            .iter()
            .find(|row| matches!(row, SearchRow::Song(_)))
        else {
            panic!("a song line")
        };
        assert_eq!(aces.artist.as_deref(), Some("Iron Maiden"));
        assert_eq!((aces.year, aces.length_ms), (None, None));

        // Filters pick versions: the song shows what they found of all.
        let favorites: HashSet<String> = ["/music/im/1.gp5", "/music/im/5.gp5", "/music/im/2.gp5"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let starred = by_song(
            &conn,
            SearchParams {
                only_favorites: true,
                ..SearchParams::default()
            },
            &favorites,
        );
        assert_eq!(
            row_summary(&starred),
            [
                ("song", "Aces High".to_owned(), "2/3".to_owned()),
                ("file", "Wasted Years".to_owned(), String::new()),
            ]
        );

        // Opened: the song's versions the search finds.
        let versions = find(
            &conn,
            SearchParams {
                song: Some(aces.key.clone()),
                ..SearchParams::default()
            },
        );
        assert_eq!(versions, ["01 - Aces High", "aces  high", "Aces High"]);

        // A version carries its moodbar; a plain result doesn't.
        let moods = |song: Option<String>| {
            let params = SearchParams {
                song,
                limit: DEFAULT_LIMIT,
                ..SearchParams::default()
            };
            let found = search(&conn, Path::new("/music"), &params, &HashSet::new());
            let found = found.expect("search").results;
            found.into_iter().map(|hit| hit.mood).collect::<Vec<_>>()
        };
        assert!(
            moods(Some(aces.key.clone()))
                .iter()
                .all(|mood| mood.as_deref() == Some(&[200, 100, 0, 0]))
        );
        assert!(moods(None).iter().all(Option::is_none));
    }

    #[test]
    fn songs_stay_within_their_group() {
        let conn = versions_library();
        let by_album = by_song(
            &conn,
            SearchParams {
                group: Some(GroupBy::Album),
                ..SearchParams::default()
            },
            &HashSet::new(),
        );
        // Aces High: one version on Piece of Mind (a file row), two on the
        // default album (a line).
        let aces: Vec<(&'static str, String, String)> = row_summary(&by_album)
            .into_iter()
            .filter(|row| row.1.to_lowercase().contains("aces"))
            .collect();
        assert_eq!(
            aces,
            [
                ("song", "Aces High".to_owned(), "2/2".to_owned()),
                ("file", "Aces High".to_owned(), String::new()),
            ]
        );
        assert!(by_album.groups.iter().all(|group| group.count > 0));
        let Some(SearchRow::Song(line)) = by_album
            .rows
            .iter()
            .find(|row| matches!(row, SearchRow::Song(_)))
        else {
            panic!("a song line")
        };
        assert_eq!(
            line.group.as_deref(),
            Some("ironmaiden\u{1f}iron maiden album")
        );
        let opened = find(
            &conn,
            SearchParams {
                group: Some(GroupBy::Album),
                song: Some(line.key.clone()),
                ..SearchParams::default()
            },
        );
        assert_eq!(opened, ["01 - Aces High", "aces  high"]);
    }

    #[test]
    fn a_song_line_reads_its_musicbrainz_song_else_the_files() {
        let version =
            |title: &str, year: Option<i64>, mbid: Option<&str>, mb_year: Option<i64>| Version {
                title: title.to_owned(),
                artist: Some("Queen".to_owned()),
                year,
                song_mbid: mbid.map(str::to_owned),
                mb_title: mbid.map(|mbid| format!("Song {mbid}")),
                mb_year,
                length_ms: mbid.map(|_| 200_000),
                path: format!("/music/{title}"),
            };
        let song = PageSong {
            identity: "queen\u{1f}x".to_owned(),
            versions: 3,
            one_id: 1,
            song_key: Some("x".to_owned()),
            group: None,
        };
        // Two versions matched to "b" (1980), one to "a" (1975): "b" wins.
        let line = song_line(
            &song,
            &[
                version("1", None, Some("a"), Some(1975)),
                version("2", None, Some("b"), Some(1980)),
                version("3", None, Some("b"), Some(1980)),
            ],
        );
        assert_eq!(
            (
                line.title.as_str(),
                line.year,
                line.length_ms,
                line.sample_path.as_str()
            ),
            ("Song b", Some(1980), Some(200_000), "/music/2")
        );
        // A tie: the earlier one.
        let tie = song_line(
            &song,
            &[
                version("1", None, Some("a"), Some(1975)),
                version("2", None, Some("b"), Some(1980)),
            ],
        );
        assert_eq!(tie.title, "Song a");
        // No match: the most written title, the earliest year, no length.
        let unmatched = song_line(
            &song,
            &[
                version("02 - Bohemian Rhapsody", Some(1977), None, None),
                version("Bohemian Rhapsody", None, None, None),
                version("bohemian rhapsody", Some(1975), None, None),
            ],
        );
        assert_eq!(
            (
                unmatched.title.as_str(),
                unmatched.year,
                unmatched.length_ms
            ),
            ("Bohemian Rhapsody", Some(1975), None)
        );
        assert_eq!(most_written(["", " "].into_iter()), None);
        assert_eq!(song_title(" 07) Intro "), "Intro");
        assert_eq!(song_group_key("1979").as_deref(), Some("1979"));
    }

    #[test]
    fn group_keys_ignore_case_accents_spaces_and_the() {
        assert_eq!(
            artist_group_key("The Iron Maiden").as_deref(),
            Some("ironmaiden")
        );
        assert_eq!(
            artist_group_key("Mötley Crüe").as_deref(),
            Some("motleycrue")
        );
        assert_eq!(artist_group_key("!!!").as_deref(), Some("!!!"));
        assert_eq!(artist_group_key("   "), None);
        assert_eq!(
            album_group_key(" Piece  Of\tMind ").as_deref(),
            Some("piece of mind")
        );
        assert_eq!(
            album_group_key("Alive (Live)").as_deref(),
            Some("alive (live)")
        );
        assert_eq!(album_group_key(""), None);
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
            .map(|group| (group.name.clone(), group.count))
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
        assert_eq!(by_album.groups[0].name, "Beyoncé\u{1f}Beyoncé album");
        assert_eq!(by_album.groups[0].key, "beyonce\u{1f}beyonce album");
        assert_eq!(by_artist.results[1].group.as_deref(), Some("metallica"));
        assert!(grouped_none_has_no_counts(&conn));
    }

    #[test]
    fn every_path_of_a_search_or_of_one_group() -> Result<(), IndexError> {
        let conn = library();
        let paths = |params: SearchParams, cap: u32| {
            search_paths(&conn, Path::new("/music"), &params, &HashSet::new(), cap)
        };
        let (all, total) = paths(SearchParams::default(), 100)?;
        assert_eq!(
            all,
            [
                "/music/beyonce/halo.gp",
                "/music/metallica/master.gp5",
                "/music/metallica/one.gp5"
            ]
        );
        assert_eq!(total, 3);
        // Capped: the total tells there are more.
        let (capped, total) = paths(SearchParams::default(), 2)?;
        assert_eq!((capped.len(), total), (2, 3));
        // One group of a grouped search, its key as the groups give it.
        let metallica = SearchParams {
            group: Some(GroupBy::Artist),
            group_key: Some("metallica".to_owned()),
            ..SearchParams::default()
        };
        assert_eq!(paths(metallica.clone(), 100)?.1, 2);
        let found = search(&conn, Path::new("/music"), &metallica, &HashSet::new())?;
        assert_eq!(found.total, 2, "the search filters by it too");
        // With a word only the full text index finds.
        let (master, _) = paths(text("master"), 100)?;
        assert_eq!(master, ["/music/metallica/master.gp5"]);
        // A key without a grouping filters nothing.
        let ungrouped = SearchParams {
            group_key: Some("metallica".to_owned()),
            ..SearchParams::default()
        };
        assert_eq!(paths(ungrouped, 100)?.1, 3);
        Ok(())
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

    /// Files and their MusicBrainz matches: "Halo" is filed under "B"
    /// (matched to Beyoncé, alias "Queen B"), "One" is an unsure match
    /// (treated as none), "Nothing" has no match.
    fn matched_library() -> Connection {
        let conn = searchable_db();
        let rows = [
            entry(
                "/music/metallica/master.gp5",
                "Master of Puppets",
                "Metallica",
                vec![track(0, "Lead", "Guitar")],
            ),
            entry(
                "/music/metallica/one.gp5",
                "One",
                "Metallica",
                vec![track(0, "Lead", "Guitar")],
            ),
            entry(
                "/music/b/halo.gp",
                "Halo",
                "B",
                vec![track(0, "Keys", "Keys")],
            ),
            entry(
                "/music/x/nothing.gp5",
                "Nothing",
                "Unknown band",
                vec![track(0, "Lead", "Guitar")],
            ),
        ];
        for row in &rows {
            write_entry(&conn, row, 1).expect("write");
        }
        conn.execute_batch(
            "INSERT INTO mb.mb_artist (mbid, name, name_key, type, country, genres) VALUES
                 ('a-metallica', 'Metallica', 'metallica', 'Group', 'US', '[\"metal\"]'),
                 ('a-beyonce', 'Beyoncé', 'beyonce', 'Person', 'US', '[\"pop\"]');
             INSERT INTO mb.mb_artist_alias (artist_mbid, alias_key) VALUES ('a-beyonce', 'queenb');
             INSERT INTO mb.mb_album (mbid, title, genres) VALUES
                 ('r-master', 'Master of Puppets', '[\"thrash metal\", \"heavy metal\"]'),
                 ('r-fierce', 'I Am… Sasha Fierce', '[\"pop\"]');
             INSERT INTO mb.mb_song (mbid, length_ms, year, genres) VALUES
                 ('s-master', 515000, 1986, '[]'),
                 ('s-halo', 261000, 2008, '[\"ballad\"]'),
                 ('s-one', 446000, 1988, '[]');
             INSERT INTO mb.file_match (path, artist_mbid, album_mbid, song_mbid, confidence,
                                        chosen_by) VALUES
                 ('/music/metallica/master.gp5', 'a-metallica', 'r-master', 's-master', 90, 'auto'),
                 ('/music/b/halo.gp', 'a-beyonce', 'r-fierce', 's-halo', 100, 'auto'),
                 ('/music/metallica/one.gp5', 'a-metallica', NULL, 's-one', 55, 'auto');
             UPDATE files SET year = 1999 WHERE title = 'One';",
        )
        .expect("musicbrainz rows");
        refresh_names(&conn, NamesOf::All).expect("names");
        conn
    }

    /// [`matched_library`] with a cover: a file naming Metallica, surely
    /// matched to Beyoncé.
    fn library_with_cover() -> Connection {
        let conn = matched_library();
        write_entry(
            &conn,
            &entry(
                "/music/covers/halo-metal.gp5",
                "Halo (metal)",
                "Metallica",
                vec![track(0, "Lead", "Guitar")],
            ),
            1,
        )
        .expect("write");
        conn.execute_batch(
            "INSERT INTO mb.file_match (path, artist_mbid, album_mbid, song_mbid, confidence,
                                        chosen_by)
             VALUES ('/music/covers/halo-metal.gp5', 'a-beyonce', NULL, 's-halo', 95, 'auto');",
        )
        .expect("match");
        conn
    }

    fn by_artist(key: &str) -> SearchParams {
        SearchParams {
            artist_id: ArtistId::parse(key),
            ..SearchParams::default()
        }
    }

    #[test]
    fn a_musicbrainz_artist_has_its_matches_and_the_unmatched_files_naming_it() {
        let conn = library_with_cover();
        // "One" is only an unsure match, but names Metallica; the cover
        // names it too but is surely Beyoncé's.
        assert_eq!(
            find(&conn, by_artist("mb:a-metallica")),
            ["Master of Puppets", "One"]
        );
        // Halo names "B": its match makes it Beyoncé's, with the cover.
        assert_eq!(
            find(&conn, by_artist("mb:a-beyonce")),
            ["Halo", "Halo (metal)"]
        );
        assert_eq!(find(&conn, by_artist("text:unknownband")), ["Nothing"]);
        // A name's key: case, spaces and "the" don't matter.
        assert_eq!(
            find(
                &conn,
                by_artist(&ArtistRef::text("The UNKNOWN band").expect("a name").key)
            ),
            ["Nothing"]
        );
        // With the other filters.
        let with_text = SearchParams {
            q: Some("one".to_owned()),
            ..by_artist("mb:a-metallica")
        };
        assert_eq!(find(&conn, with_text), ["One"]);
    }

    #[test]
    fn each_hit_says_who_its_artist_is() {
        let conn = library_with_cover();
        let results = search(
            &conn,
            Path::new("/music"),
            &SearchParams {
                limit: DEFAULT_LIMIT,
                ..SearchParams::default()
            },
            &HashSet::new(),
        )
        .expect("search");
        let refs: Vec<(&str, Option<&str>)> = results
            .results
            .iter()
            .map(|hit| {
                (
                    hit.title.as_str(),
                    hit.artist_ref.as_ref().map(|artist| artist.key.as_str()),
                )
            })
            .collect();
        assert_eq!(
            refs,
            [
                ("Halo", Some("mb:a-beyonce")),
                ("Halo (metal)", Some("mb:a-beyonce")),
                ("Master of Puppets", Some("mb:a-metallica")),
                // Unsure, but "Metallica" stands for the Metallica the other
                // file is surely matched to.
                ("One", Some("mb:a-metallica")),
                ("Nothing", Some("text:unknownband")),
            ]
        );
        let halo = &results.results[0];
        assert_eq!(
            halo.artist_ref.as_ref().map(|artist| artist.name.as_str()),
            Some("Beyoncé")
        );
    }

    #[test]
    fn a_name_stands_for_the_musicbrainz_artist_it_is_matched_to_and_named() {
        let conn = library_with_cover();
        let keys = ["metallica", "b", "unknownband"].map(str::to_owned);
        let resolved = resolve_text_keys(&conn, Path::new("/music"), &keys).expect("resolve");
        // "Metallica": matched to Metallica (master) and Beyoncé (the
        // cover), only Metallica has the name. "B": matched to Beyoncé,
        // but neither her name nor an alias is "b".
        assert_eq!(
            resolved.get("metallica").map(|artist| artist.key.as_str()),
            Some("mb:a-metallica")
        );
        assert_eq!(resolved.len(), 1);
        // Outside the root, nothing.
        assert!(
            resolve_text_keys(&conn, Path::new("/elsewhere"), &keys)
                .expect("resolve")
                .is_empty()
        );
        assert!(
            resolve_text_keys(&conn, Path::new("/music"), &[])
                .expect("resolve")
                .is_empty()
        );
    }

    #[test]
    fn artists_count_their_files() {
        let conn = library_with_cover();
        let ids = [
            "mb:a-metallica",
            "mb:a-beyonce",
            "text:unknownband",
            "text:nobody",
        ]
        .map(|key| ArtistId::parse(key).expect("a key"));
        let counts = artist_file_counts(&conn, Path::new("/music"), &ids).expect("counts");
        let count = |key: &str| counts.get(key).copied();
        assert_eq!(count("mb:a-metallica"), Some(2));
        assert_eq!(count("mb:a-beyonce"), Some(2));
        assert_eq!(count("text:unknownband"), Some(1));
        assert_eq!(count("text:nobody"), Some(0));
    }

    #[test]
    fn album_suggestions_follow_a_pinned_artist() {
        let conn = library_with_cover();
        let albums = SuggestParams {
            field: SuggestField::Album,
            text: String::new(),
            artist: None,
            artist_contains: None,
            artist_id: ArtistId::parse("mb:a-metallica"),
            limit: DEFAULT_SUGGEST_LIMIT,
        };
        assert_eq!(
            suggested(&conn, albums),
            [("Metallica album".to_owned(), 2)]
        );
    }

    fn titles(results: &SearchResults) -> Vec<&str> {
        results
            .results
            .iter()
            .map(|hit| hit.title.as_str())
            .collect()
    }

    #[test]
    fn grouped_by_the_musicbrainz_year_newest_first_unknown_last() {
        let conn = matched_library();
        let by_year = grouped(&conn, GroupBy::Year, DEFAULT_LIMIT);
        // "One": an unsure match and a year in its own metadata, both
        // ignored (inside a group, by the files' own artist).
        assert_eq!(
            titles(&by_year),
            ["Halo", "Master of Puppets", "One", "Nothing"]
        );
        assert_eq!(
            counts(&by_year),
            [
                ("2008".to_owned(), 1),
                ("1986".to_owned(), 1),
                (String::new(), 2)
            ]
        );
        let halo = &by_year.results[0];
        assert_eq!(
            (
                halo.year,
                halo.length_ms,
                halo.mb_artist.as_deref(),
                halo.mb_album.as_deref()
            ),
            (
                Some(2008),
                Some(261_000),
                Some("Beyoncé"),
                Some("I Am… Sasha Fierce")
            )
        );
        let one = &by_year.results[2];
        assert_eq!((one.year, one.mb_artist.as_deref()), (None, None));
    }

    #[test]
    fn a_match_chosen_by_hand_counts_whatever_its_confidence() {
        let conn = matched_library();
        conn.execute(
            "UPDATE mb.file_match SET chosen_by = 'user' WHERE path LIKE '%one.gp5'",
            [],
        )
        .expect("chosen");
        let by_year = grouped(&conn, GroupBy::Year, DEFAULT_LIMIT);
        assert_eq!(
            counts(&by_year),
            [
                ("2008".to_owned(), 1),
                ("1988".to_owned(), 1),
                ("1986".to_owned(), 1),
                (String::new(), 1)
            ]
        );
    }

    #[test]
    fn grouped_by_the_musicbrainz_names_when_matched() {
        let conn = matched_library();
        let by_artist = grouped(&conn, GroupBy::Artist, DEFAULT_LIMIT);
        // "B" groups as Beyoncé; the unsure "One" by its own "Metallica".
        assert_eq!(
            counts(&by_artist),
            [
                ("Beyoncé".to_owned(), 1),
                ("Metallica".to_owned(), 2),
                ("Unknown band".to_owned(), 1)
            ]
        );
        let by_album = grouped(&conn, GroupBy::Album, DEFAULT_LIMIT);
        let keys: Vec<String> = counts(&by_album).into_iter().map(|(key, _)| key).collect();
        assert_eq!(
            keys,
            [
                "Beyoncé\u{1f}I Am… Sasha Fierce",
                "Metallica\u{1f}Master of Puppets",
                "Metallica\u{1f}Metallica album",
                "Unknown band\u{1f}Unknown band album"
            ]
        );
    }

    #[test]
    fn free_text_words_also_match_the_musicbrainz_names() {
        let conn = matched_library();
        let search_for = |q: &str| find(&conn, text(q));
        // A word of the artist's name, its alias's key, a word of the album
        // title, mixed with the file's own text.
        assert_eq!(search_for("beyonce"), ["Halo"]);
        assert_eq!(search_for("queenb"), ["Halo"]);
        assert_eq!(search_for("sasha halo"), ["Halo"]);
        assert!(search_for("beyonce puppets").is_empty());
        // A key matches whole: "queen" isn't "queenb", but starts "Queen…".
        assert!(search_for("queen").is_empty());
        // A name found by its matched song's title too.
        conn.execute_batch("UPDATE mb.mb_song SET title = 'Halo (single)' WHERE mbid = 's-halo'")
            .expect("song title");
        refresh_names(&conn, NamesOf::All).expect("names");
        assert_eq!(search_for("single"), ["Halo"]);
        // A file found by its own text before one found by a name only,
        // and only the first has a snippet.
        write_entry(&conn, &entry("/music/x/f.gp5", "Fierce", "X", vec![]), 1).expect("write");
        let params = SearchParams {
            limit: DEFAULT_LIMIT,
            ..text("fierce")
        };
        let fierce = search(&conn, Path::new("/music"), &params, &HashSet::new()).expect("search");
        let found: Vec<(&str, bool)> = fierce
            .results
            .iter()
            .map(|hit| (hit.title.as_str(), hit.snippet.is_some()))
            .collect();
        assert_eq!(found, [("Fierce", true), ("Halo", false)]);
        // Found in its own text first (with a snippet), then by a name.
        let params = SearchParams {
            q: Some("metallica".to_owned()),
            limit: DEFAULT_LIMIT,
            ..SearchParams::default()
        };
        let results = search(&conn, Path::new("/music"), &params, &HashSet::new()).expect("search");
        assert_eq!(results.total, 2);
        assert!(results.results.iter().all(|hit| hit.snippet.is_some()));
        // The unsure match's names don't find it.
        conn.execute_batch(
            "INSERT INTO mb.mb_album (mbid, title) VALUES ('r-justice', 'And Justice for All');
             UPDATE mb.file_match SET album_mbid = 'r-justice' WHERE path LIKE '%one.gp5';",
        )
        .expect("album");
        refresh_names(&conn, NamesOf::All).expect("names");
        assert!(search_for("justice").is_empty());
        // Chosen by hand, they do.
        conn.execute_batch(
            "UPDATE mb.file_match SET chosen_by = 'user' WHERE path LIKE '%one.gp5'",
        )
        .expect("chosen");
        let one = ["/music/metallica/one.gp5".to_owned()];
        assert_eq!(
            refresh_names(&conn, NamesOf::Paths(&one)).expect("names"),
            1
        );
        assert_eq!(search_for("justice"), ["One"]);
    }

    #[test]
    fn artist_and_album_text_also_match_the_musicbrainz_names() {
        let conn = matched_library();
        let contains = |artist: Option<&str>, album: Option<&str>| SearchParams {
            artist_contains: artist.map(str::to_owned),
            album_contains: album.map(str::to_owned),
            ..SearchParams::default()
        };
        assert_eq!(find(&conn, contains(Some("yonc"), None)), ["Halo"]);
        assert_eq!(find(&conn, contains(Some("Queen"), None)), ["Halo"]);
        assert_eq!(find(&conn, contains(None, Some("fierce"))), ["Halo"]);
        assert_eq!(
            find(&conn, contains(Some("metal"), None)),
            ["Master of Puppets", "One"]
        );
    }

    #[test]
    fn suggestions_offer_the_spellings_of_a_musicbrainz_name() {
        let conn = matched_library();
        // "B" is Beyoncé's spelling here; those starting with the text first.
        assert_eq!(suggested(&conn, artists("bey")), [("B".to_owned(), 1)]);
        assert_eq!(suggested(&conn, artists("queen")), [("B".to_owned(), 1)]);
        let albums = SuggestParams {
            field: SuggestField::Album,
            text: "sasha".to_owned(),
            artist: None,
            artist_contains: Some("beyon".to_owned()),
            artist_id: None,
            limit: DEFAULT_SUGGEST_LIMIT,
        };
        assert_eq!(suggested(&conn, albums), [("B album".to_owned(), 1)]);
        conn.execute_batch(
            "INSERT INTO mb.mb_artist (mbid, name, name_key, genres) VALUES
                 ('a-bb', 'Bobby Brown', 'bobbybrown', '[]');
             INSERT INTO files (path, title, artist, format, size, mtime, indexed_at, artist_key)
                 SELECT '/music/b/b2.gp', 'Two', 'Bobby', format, size, mtime, indexed_at, 'bobby'
                 FROM files WHERE title = 'Halo';
             INSERT INTO mb.file_match (path, artist_mbid, confidence, chosen_by)
                 VALUES ('/music/b/b2.gp', 'a-bb', 90, 'auto');",
        )
        .expect("another b");
        assert_eq!(
            suggested(&conn, artists("b")),
            [
                ("B".to_owned(), 1),
                ("Bobby".to_owned(), 1),
                ("Unknown band".to_owned(), 1)
            ],
            "starting with it first, then by name, then containing it"
        );
    }

    #[test]
    fn musicbrainz_facets_and_filters() {
        let conn = matched_library();
        let facets = facets(&conn, Path::new("/music")).expect("facets");
        let values = |list: &[FacetCount]| -> Vec<(String, u64)> {
            list.iter()
                .map(|facet| (facet.value.clone(), facet.count))
                .collect()
        };
        // Halo: its song's genre; Master: its album's (its song has none).
        assert_eq!(
            values(&facets.genres),
            [
                ("ballad".to_owned(), 1),
                ("heavy metal".to_owned(), 1),
                ("thrash metal".to_owned(), 1)
            ]
        );
        assert_eq!(
            values(&facets.artist_types),
            [("Group".to_owned(), 1), ("Person".to_owned(), 1)]
        );
        assert_eq!(values(&facets.countries), [("US".to_owned(), 2)]);

        let with = |genre: Option<&str>, artist_type: Option<&str>, country: Option<&str>| {
            find(
                &conn,
                SearchParams {
                    genre: genre.map(str::to_owned),
                    artist_type: artist_type.map(str::to_owned),
                    country: country.map(str::to_owned),
                    ..SearchParams::default()
                },
            )
        };
        assert_eq!(with(Some("heavy metal"), None, None), ["Master of Puppets"]);
        assert!(
            with(Some("pop"), None, None).is_empty(),
            "Halo's song genre comes first"
        );
        assert_eq!(with(None, Some("Person"), None), ["Halo"]);
        assert_eq!(with(None, None, Some("US")), ["Halo", "Master of Puppets"]);

        // Typed, not picked: text anywhere in a genre, case ignored.
        let containing = |text: &str| {
            find(
                &conn,
                SearchParams {
                    genre_contains: Some(text.to_owned()),
                    ..SearchParams::default()
                },
            )
        };
        assert_eq!(containing("METAL"), ["Master of Puppets"]);
        assert_eq!(containing("al"), ["Halo", "Master of Puppets"]);
        assert!(
            containing("pop").is_empty(),
            "only the genres the file goes by (Halo's song's)"
        );
        let count = search(
            &conn,
            Path::new("/music"),
            &SearchParams {
                genre_contains: Some("ballad".to_owned()),
                ..SearchParams::default()
            },
            &HashSet::new(),
        )
        .expect("search");
        assert_eq!(count.total, 1, "the count joins the matches too");
    }

    #[test]
    fn fold_words_splits_on_anything_but_letters_and_digits() {
        assert_eq!(fold_words("AC/DC"), "ac dc");
        assert_eq!(fold_words("Guns N' Roses"), "guns n roses");
        assert_eq!(fold_words("  Beyoncé — Halo! "), "beyonce halo");
        assert_eq!(fold_words("..."), "");
    }

    #[test]
    fn musicbrainz_off_searches_without_matches() {
        let conn = memory_db();
        attach_musicbrainz(&conn, Some(Path::new("/nonexistent/dir/musicbrainz.db")))
            .expect("falls back to empty tables");
        assert!(
            facets(&conn, Path::new("/music"))
                .expect("facets")
                .genres
                .is_empty()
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
            artist_id: None,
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
    fn text_queries_are_quoted_prefixes_or_whole_keys() {
        let words = format!("{{{}}}", text::WORD_COLUMNS);
        assert_eq!(
            match_query("metal AC/DC").unwrap_or_default(),
            format!(
                "({words} : \"metal\"* OR mb_keys : \"metal\") AND \
                 ({words} : \"AC/DC\"* OR mb_keys : \"acdc\")"
            )
        );
        assert_eq!(
            match_query("say \"hi\"").unwrap_or_default(),
            format!(
                "({words} : \"say\"* OR mb_keys : \"say\") AND \
                 ({words} : \"\"\"hi\"\"\"* OR mb_keys : \"hi\")"
            )
        );
        // Operators are only text; a word without a key has no key term.
        assert_eq!(
            match_query("NOT").unwrap_or_default(),
            format!("({words} : \"NOT\"* OR mb_keys : \"not\")")
        );
        assert_eq!(
            match_query("!!!a").unwrap_or_default(),
            format!("({words} : \"!!!a\"* OR mb_keys : \"a\")")
        );
        assert_eq!(match_query("  - & ! "), None);
        assert_eq!(match_query(""), None);
    }

    #[test]
    fn the_best_snippet_has_the_most_matched_words() {
        let marked = |word: &str| format!("{MATCH_START}{word}{MATCH_END}");
        let joined = format!(
            "Title\u{1e}{} {}\u{1e}{}",
            marked("a"),
            marked("b"),
            marked("c")
        );
        assert_eq!(
            best_snippet(Some(joined)),
            Some(format!("{} {}", marked("a"), marked("b")))
        );
        assert_eq!(best_snippet(Some("Title\u{1e}Band".to_owned())), None);
        assert_eq!(best_snippet(None), None);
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
    fn tempo_bounds_filter_and_the_facets_give_the_range() {
        let conn = library();
        conn.execute_batch(
            "UPDATE files SET tempo = 212 WHERE title = 'Master of Puppets';
             UPDATE files SET tempo = 0 WHERE title = 'One';
             UPDATE files SET tempo = 80 WHERE title = 'Halo';",
        )
        .expect("tempos");
        let tempo = |min: Option<f64>, max: Option<f64>| {
            find(
                &conn,
                SearchParams {
                    tempo_min: min,
                    tempo_max: max,
                    ..SearchParams::default()
                },
            )
        };
        assert_eq!(tempo(Some(100.0), None), ["Master of Puppets"]);
        assert_eq!(
            tempo(None, Some(100.0)),
            ["Halo"],
            "an unknown tempo is left out"
        );
        assert_eq!(
            tempo(Some(80.0), Some(212.0)),
            ["Halo", "Master of Puppets"]
        );
        assert_eq!(tempo(None, None).len(), 3);
        let range = facets(&conn, Path::new("/music")).expect("facets").tempo;
        assert_eq!(
            range,
            Some(TempoRange {
                min: 80.0,
                max: 212.0
            })
        );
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
                    tunings: vec!["Drop D".to_owned(), "Open G".to_owned()],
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

    /// A library of instruments: a 7-string part off its low string, one
    /// on it, a 5-string bass part without the low B, a vocal-and-guitar
    /// song whose Drop D guitar plays 6 strings, a keyboard part.
    fn instruments() -> Connection {
        let conn = searchable_db();
        let stringed = |name: &str, family: &str, tuning: &str, strings: u8, used: u8| {
            let mut record = track(0, name, family);
            record.tuning_name = Some(tuning.to_owned());
            record.string_count = strings;
            record.strings_used = Some(used);
            record
        };
        let keys = |low: u8, high: u8| {
            let mut record = track(0, "Piano", "Keys");
            (record.tuning_name, record.string_count, record.has_tab) = (None, 0, false);
            (record.strings_used, record.pitch_low, record.pitch_high) =
                (None, Some(low), Some(high));
            record
        };
        let mut lead = stringed("Lead", "Guitar", "Standard", 6, 6);
        lead.index = 1;
        let mut bass_drop_d = stringed("Bass", "Bass", "Drop D", 4, 4);
        bass_drop_d.index = 2;
        let rows = [
            entry(
                "/music/a/off-low.gp",
                "Off low B",
                "A",
                vec![stringed("Seven", "Guitar", "Standard", 7, 6)],
            ),
            entry(
                "/music/a/on-low.gp",
                "On low B",
                "A",
                vec![stringed("Seven", "Guitar", "Standard", 7, 7)],
            ),
            entry(
                "/music/b/five.gp",
                "Five-string bass",
                "B",
                vec![stringed("Bass", "Bass", "Standard", 5, 4)],
            ),
            entry(
                "/music/b/mixed.gp",
                "Mixed",
                "B",
                vec![
                    stringed("Rhythm", "Guitar", "Drop D", 6, 5),
                    lead,
                    bass_drop_d,
                ],
            ),
            // C3–C6 as written: fits a C3–C7 keyboard, or a C2–C5 one an
            // octave down.
            entry("/music/c/ballad.gp", "Ballad", "C", vec![keys(48, 84)]),
            // A0–C8: a full piano.
            entry("/music/c/etude.gp", "Etude", "C", vec![keys(21, 108)]),
        ];
        for row in &rows {
            write_entry(&conn, row, 1).expect("write");
        }
        conn
    }

    #[test]
    fn strings_count_those_the_notes_use() {
        let conn = instruments();
        let strings = |count: u8, family: &str| SearchParams {
            max_strings: Some(count),
            family: Some(family.to_owned()),
            ..SearchParams::default()
        };
        assert_eq!(
            find(&conn, strings(6, "Guitar")),
            ["Off low B", "Mixed"],
            "a 7-string part never on its low B fits a 6-string"
        );
        assert_eq!(
            find(&conn, strings(4, "Bass")),
            ["Five-string bass", "Mixed"]
        );
        assert_eq!(
            find(&conn, strings(5, "Guitar")),
            ["Mixed"],
            "its Drop D rhythm part uses 5"
        );
        // Without a family, keyboard tracks (no strings) never match.
        let any_family = SearchParams {
            max_strings: Some(12),
            ..SearchParams::default()
        };
        assert!(!find(&conn, any_family).contains(&"Ballad".to_owned()));
    }

    #[test]
    fn family_tuning_and_strings_hold_for_one_track() {
        let conn = instruments();
        // "Mixed" has a Drop D track (the rhythm guitar, the bass) and a
        // 6-string guitar (the lead, in Standard), never a Drop D bass on
        // 3 strings nor a Standard guitar on 5.
        let guitar_drop_d = SearchParams {
            family: Some("Guitar".to_owned()),
            tunings: vec!["Drop D".to_owned()],
            ..SearchParams::default()
        };
        assert_eq!(find(&conn, guitar_drop_d), ["Mixed"]);
        let bass_drop_d_on_three = SearchParams {
            family: Some("Bass".to_owned()),
            tunings: vec!["Drop D".to_owned()],
            max_strings: Some(3),
            ..SearchParams::default()
        };
        assert!(find(&conn, bass_drop_d_on_three).is_empty());
        let standard_on_five = SearchParams {
            family: Some("Guitar".to_owned()),
            tunings: vec!["Standard".to_owned()],
            max_strings: Some(5),
            ..SearchParams::default()
        };
        assert!(find(&conn, standard_on_five).is_empty());
    }

    #[test]
    fn a_range_fits_as_written_or_moved_by_octaves() {
        let conn = instruments();
        let range = |low: Option<u8>, high: Option<u8>, octave_shift: bool| SearchParams {
            range: NoteRange {
                low,
                high,
                octave_shift,
            },
            family: Some("Keys".to_owned()),
            ..SearchParams::default()
        };
        // A 49-key keyboard, C3–C7.
        assert_eq!(find(&conn, range(Some(48), Some(96), false)), ["Ballad"]);
        // C2–C5: the ballad (C3–C6) only an octave down.
        assert!(find(&conn, range(Some(36), Some(72), false)).is_empty());
        assert_eq!(find(&conn, range(Some(36), Some(72), true)), ["Ballad"]);
        // Wide enough but not by whole octaves: C#3–C#6 needs a shift by
        // one semitone.
        assert!(find(&conn, range(Some(49), Some(85), true)).is_empty());
        // One bound: as written, the other side open.
        assert_eq!(
            find(&conn, range(Some(21), None, false)),
            ["Ballad", "Etude"]
        );
        assert_eq!(find(&conn, range(None, Some(100), false)), ["Ballad"]);
        // The full piano fits only a full piano.
        assert_eq!(
            find(&conn, range(Some(21), Some(108), true)),
            ["Ballad", "Etude"]
        );
        // Guitars have a range too (the helper's E2–E5).
        let guitar = SearchParams {
            family: Some("Guitar".to_owned()),
            ..range(Some(40), Some(76), false)
        };
        assert_eq!(find(&conn, guitar).len(), 3);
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
        let conn = searchable_db();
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

    /// A 10.4 match: no run.
    fn exact(track: u8, bar: u16, last_bar: u16) -> NoteMatch {
        NoteMatch {
            track,
            bar,
            last_bar,
            run: None,
            of: None,
        }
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

    /// Three files around the passage C D E F G A (one note per bar):
    /// all of it, its middle four, and the source (it, then C D E F again).
    fn passages() -> Connection {
        use crate::store::index::store::tests::melodic;
        let conn = searchable_db();
        let rows = [
            entry(
                "/music/full.gp5",
                "Full",
                "Band",
                vec![melodic(0, "Lead", &[60, 62, 64, 65, 67, 69])],
            ),
            entry(
                "/music/part.gp5",
                "Part",
                "Band",
                vec![melodic(0, "Lead", &[50, 62, 64, 65, 67, 40])],
            ),
            entry(
                "/music/source.gp5",
                "Source",
                "Band",
                vec![
                    melodic(0, "Lead", &[60, 62, 64, 65, 67, 69, 60, 62, 64, 65]),
                    melodic(1, "Double", &[60, 62, 64]),
                ],
            ),
            entry(
                "/music/other.gp5",
                "Other",
                "Band",
                vec![melodic(0, "Lead", &[60, 61, 60, 61])],
            ),
        ];
        for row in &rows {
            write_entry(&conn, row, 1).expect("write");
        }
        conn
    }

    fn passage_search(min_run: u8) -> SearchParams {
        let source = SourceBars {
            path: "/music/source.gp5".to_owned(),
            track: 0,
            first_bar: 0,
            last_bar: 5,
        };
        SearchParams {
            run: RunSearch::new(vec![vec![0, 2, 4, 5, 7, 9]], false, min_run, Some(source))
                .ok()
                .map(PassageSearch::Melody),
            sort: SortBy::LongestMatch,
            limit: DEFAULT_LIMIT,
            ..SearchParams::default()
        }
    }

    fn run_match(track: u8, bar: u16, last_bar: u16, run: u16) -> NoteMatch {
        NoteMatch {
            track,
            bar,
            last_bar,
            run: Some(run),
            of: Some(6),
        }
    }

    fn by_passage(conn: &Connection, params: &SearchParams) -> Vec<(String, Vec<NoteMatch>)> {
        search(conn, Path::new("/music"), params, &HashSet::new())
            .expect("search")
            .results
            .into_iter()
            .map(|hit| (hit.title, hit.note_matches))
            .collect()
    }

    #[test]
    fn a_passage_finds_the_longest_runs_first() {
        let conn = passages();
        assert_eq!(
            by_passage(&conn, &passage_search(3)),
            [
                ("Full".to_owned(), vec![run_match(0, 1, 6, 6)]),
                ("Part".to_owned(), vec![run_match(0, 2, 5, 4)]),
                // Its own bars aren't a hit: the C D E F after them is, and
                // the other track at the same bars.
                (
                    "Source".to_owned(),
                    vec![run_match(0, 7, 10, 4), run_match(1, 1, 3, 3)]
                ),
            ]
        );
        // Four notes at least: the doubling's three no longer count.
        assert_eq!(
            by_passage(&conn, &passage_search(4))[2],
            ("Source".to_owned(), vec![run_match(0, 7, 10, 4)])
        );
        // Five: the four-note runs are gone.
        assert_eq!(
            by_passage(&conn, &passage_search(5))
                .into_iter()
                .map(|(title, _)| title)
                .collect::<Vec<_>>(),
            ["Full"]
        );
    }

    #[test]
    fn the_passage_hits_follow_the_other_filters_and_sorts() -> Result<(), IndexError> {
        let conn = passages();
        // By title (not the run): Full, Part, Source.
        let by_title = SearchParams {
            sort: SortBy::Title,
            ..passage_search(3)
        };
        let titles: Vec<String> = by_passage(&conn, &by_title)
            .into_iter()
            .map(|(title, _)| title)
            .collect();
        assert_eq!(titles, ["Full", "Part", "Source"]);
        // The matched track's family: every track here is a guitar.
        let bass = SearchParams {
            family: Some("Bass".to_owned()),
            ..passage_search(3)
        };
        assert!(by_passage(&conn, &bass).is_empty());
        // Hits found before (the service's cache) are used as they are.
        let given = SearchParams {
            run_hits: Some(Arc::new(vec![RunHit {
                file_id: 2,
                track: 0,
                first_bar: 1,
                last_bar: 2,
                run: 3,
                of: 6,
            }])),
            ..passage_search(3)
        };
        let found = search(&conn, Path::new("/music"), &given, &HashSet::new())?;
        assert_eq!(found.total, 1);
        assert_eq!(found.results[0].title, "Part");
        assert_eq!(found.results[0].note_matches, [run_match(0, 2, 3, 3)]);
        // The batch edit's paths too.
        let (paths, total) = search_paths(
            &conn,
            Path::new("/music"),
            &passage_search(3),
            &HashSet::new(),
            10,
        )?;
        assert_eq!(total, 3);
        assert_eq!(paths.len(), 3);
        Ok(())
    }

    /// Files around four bars (shapes 1 2 3 4 on C): all of them, them a
    /// tone up, the middle two on a bass, and the source (them, a rest
    /// bar, the first two again).
    fn bar_files() -> Connection {
        use crate::store::index::store::tests::barred;
        let conn = searchable_db();
        let four = [(1, 60), (2, 60), (3, 60), (4, 60)];
        let rows = [
            entry(
                "/music/full.gp5",
                "Full",
                "Band",
                vec![barred(0, "Lead", "Guitar", &four)],
            ),
            entry(
                "/music/moved.gp5",
                "Moved",
                "Band",
                vec![barred(
                    0,
                    "Lead",
                    "Guitar",
                    &[(9, 40), (1, 62), (2, 62), (3, 62), (4, 62)],
                )],
            ),
            entry(
                "/music/part.gp5",
                "Part",
                "Band",
                vec![barred(0, "Bass", "Bass", &[(2, 60), (3, 60)])],
            ),
            entry(
                "/music/source.gp5",
                "Source",
                "Band",
                vec![barred(
                    0,
                    "Lead",
                    "Guitar",
                    &[(1, 60), (2, 60), (3, 60), (4, 60), (0, 0), (1, 60), (2, 60)],
                )],
            ),
        ];
        for row in &rows {
            write_entry(&conn, row, 1).expect("write");
        }
        conn
    }

    fn bar_search(any_key: bool, min_bars: u8) -> SearchParams {
        use crate::store::index::bars::BarSearch;
        use guitarpro::analysis::bars::BarShape;
        let source = SourceBars {
            path: "/music/source.gp5".to_owned(),
            track: 0,
            first_bar: 0,
            last_bar: 3,
        };
        let bars = (1..=4).map(|shape| BarShape { shape, base: 60 }).collect();
        SearchParams {
            run: BarSearch::new(bars, any_key, min_bars, Some(source))
                .ok()
                .map(PassageSearch::Bars),
            sort: SortBy::LongestMatch,
            limit: DEFAULT_LIMIT,
            ..SearchParams::default()
        }
    }

    fn bars_match(bar: u16, last_bar: u16, run: u16) -> NoteMatch {
        NoteMatch {
            track: 0,
            bar,
            last_bar,
            run: Some(run),
            of: Some(4),
        }
    }

    #[test]
    fn exact_bars_find_the_longest_run_of_bars() {
        let conn = bar_files();
        assert_eq!(
            by_passage(&conn, &bar_search(false, 1)),
            [
                ("Full".to_owned(), vec![bars_match(1, 4, 4)]),
                ("Part".to_owned(), vec![bars_match(1, 2, 2)]),
                // Its own bars aren't a hit, the first two again are.
                ("Source".to_owned(), vec![bars_match(6, 7, 2)]),
            ],
            "a tone up isn't the written key"
        );
        assert_eq!(
            by_passage(&conn, &bar_search(false, 3)),
            [("Full".to_owned(), vec![bars_match(1, 4, 4)])]
        );
        // In any key the bars a tone up count, all moved by as much.
        let any_key: Vec<(String, Vec<NoteMatch>)> = by_passage(&conn, &bar_search(true, 3));
        assert_eq!(
            any_key,
            [
                ("Full".to_owned(), vec![bars_match(1, 4, 4)]),
                ("Moved".to_owned(), vec![bars_match(2, 5, 4)]),
            ]
        );
        // The matched track's family.
        let bass = SearchParams {
            family: Some("Bass".to_owned()),
            ..bar_search(false, 1)
        };
        assert_eq!(
            by_passage(&conn, &bass),
            [("Part".to_owned(), vec![bars_match(1, 2, 2)])]
        );
    }

    #[test]
    fn typed_notes_in_any_key_find_a_transposed_run() {
        let conn = passages();
        // D E F# G A B: C D E F G A a tone up, in any key.
        let params = SearchParams {
            run: RunSearch::new(vec![vec![2, 4, 6, 7, 9, 11]], true, 6, None)
                .ok()
                .map(PassageSearch::Melody),
            sort: SortBy::LongestMatch,
            limit: DEFAULT_LIMIT,
            ..SearchParams::default()
        };
        let found = by_passage(&conn, &params);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0], ("Full".to_owned(), vec![run_match(0, 1, 6, 6)]));
        // Not excluded without a source: the source's own bars count.
        assert_eq!(found[1].0, "Source");
        assert_eq!(found[1].1[0].bar, 1);
    }

    #[test]
    fn notes_find_the_track_and_bar() {
        let conn = melodies();
        assert_eq!(
            by_notes(&conn, "CEG", false),
            [("Arpeggio".to_owned(), vec![exact(0, 2, 4)])]
        );
        // Any octave: the bass's D F# A is a tone up, found in its own key.
        assert_eq!(
            by_notes(&conn, "D F# A", false),
            [("Arpeggio".to_owned(), vec![exact(2, 2, 4)])]
        );
        assert!(by_notes(&conn, "C D E", false).is_empty());
    }

    #[test]
    fn any_key_finds_the_same_shape_elsewhere() {
        let conn = melodies();
        // +4 +3: the lead (from C, bar 2) and the bass (from D, bar 2).
        assert_eq!(
            by_notes(&conn, "CEG", true),
            [("Arpeggio".to_owned(), vec![exact(0, 2, 4), exact(2, 2, 4)])]
        );
        // +3 +4: the minor riff (F Ab C) only.
        let minor = by_notes(&conn, "A C E", true);
        assert_eq!(minor.len(), 1);
        assert_eq!(minor[0].0, "Riff");
        assert_eq!(minor[0].1, [exact(0, 1, 3)]);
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

    #[test]
    fn each_statement_of_a_request_is_timed() -> Result<(), IndexError> {
        use crate::store::index::timing::steps_of;

        let conn = matched_library();
        let root = Path::new("/music");
        let favorites = HashSet::new();
        // A MusicBrainz album word: one text index query, the snippets in the
        // page rows.
        let params = SearchParams {
            q: Some("fierce".to_owned()),
            group: Some(GroupBy::Artist),
            limit: DEFAULT_LIMIT,
            ..SearchParams::default()
        };
        let (found, steps) = steps_of(|| search(&conn, root, &params, &favorites));
        assert_eq!(found?.total, 1);
        assert_eq!(
            steps,
            [
                "count",
                "page",
                "completion: matches",
                "completion: tracks",
                "completion: artists",
                "groups",
            ]
        );

        let songs = SearchParams {
            songs: true,
            ..params.clone()
        };
        let (found, steps) = steps_of(|| search(&conn, root, &songs, &favorites));
        found?;
        assert_eq!(
            steps,
            [
                "songs count",
                "song page",
                "song files",
                "completion: matches",
                "completion: snippets",
                "completion: tracks",
                "completion: artists",
                "song lines",
                "groups",
            ]
        );

        let (found, steps) = steps_of(|| search_paths(&conn, root, &params, &favorites, 10));
        assert_eq!(found?.1, 1);
        assert_eq!(steps, ["paths count", "paths"]);

        let suggestion = SuggestParams {
            field: SuggestField::Artist,
            text: "queen".to_owned(),
            artist: None,
            artist_contains: None,
            artist_id: None,
            limit: DEFAULT_SUGGEST_LIMIT,
        };
        let (found, steps) = steps_of(|| suggest(&conn, root, &suggestion));
        found?;
        assert_eq!(steps, ["suggest names", "suggest"]);

        let (found, steps) = steps_of(|| facets(&conn, root));
        found?;
        assert_eq!(steps, ["facets"]);
        Ok(())
    }

    mod effort {
        use super::*;
        use crate::store::index::store::tests::effortful;

        /// Guitar positions: 2.6, 4.1, 6 start medium, hard, very hard (a
        /// bass's about halved). "Mixed": a very hard guitar, an easy bass.
        fn efforts() -> Connection {
            let conn = searchable_db();
            let rows = [
                entry(
                    "/music/a/easy.gp5",
                    "Easy Song",
                    "A",
                    vec![effortful(0, "Guitar", 1.5, 20)],
                ),
                entry(
                    "/music/a/hard.gp5",
                    "Hard Song",
                    "A",
                    vec![effortful(0, "Guitar", 5.0, 20)],
                ),
                entry(
                    "/music/b/mixed.gp5",
                    "Mixed",
                    "B",
                    vec![
                        effortful(0, "Guitar", 7.0, 20),
                        effortful(1, "Bass", 1.0, 20),
                    ],
                ),
                // Too few bars for a level.
                entry(
                    "/music/b/short.gp5",
                    "Short",
                    "B",
                    vec![effortful(0, "Guitar", 0.5, 4)],
                ),
                entry(
                    "/music/c/keys.gp5",
                    "Keys",
                    "C",
                    vec![track(0, "Keys", "Keys")],
                ),
                entry(
                    "/music/d/riff1.gp5",
                    "Riff",
                    "D",
                    vec![effortful(0, "Guitar", 3.0, 20)],
                ),
                entry(
                    "/music/d/riff2.gp5",
                    "Riff",
                    "D",
                    vec![effortful(0, "Guitar", 2.1, 20)],
                ),
            ];
            for row in &rows {
                write_entry(&conn, row, 1).expect("write");
            }
            conn
        }

        fn paths(conn: &Connection, params: SearchParams) -> Vec<String> {
            let params = SearchParams {
                limit: DEFAULT_LIMIT,
                ..params
            };
            search(conn, Path::new("/music"), &params, &HashSet::new())
                .expect("search")
                .results
                .into_iter()
                .map(|hit| hit.path.trim_start_matches("/music/").to_owned())
                .collect()
        }

        fn up_to(level: EffortLevel, family: Option<&str>) -> SearchParams {
            SearchParams {
                max_effort: Some(level),
                family: family.map(str::to_owned),
                ..SearchParams::default()
            }
        }

        #[test]
        fn effort_up_to_a_level_holds_on_the_instrument_track() {
            let conn = efforts();
            assert_eq!(
                paths(&conn, up_to(EffortLevel::Easy, None)),
                ["a/easy.gp5", "b/mixed.gp5", "d/riff2.gp5"],
                "Mixed by its bass"
            );
            assert_eq!(
                paths(&conn, up_to(EffortLevel::Easy, Some("Guitar"))),
                ["a/easy.gp5", "d/riff2.gp5"],
                "Mixed's easy track isn't its guitar"
            );
            assert_eq!(
                paths(&conn, up_to(EffortLevel::Medium, Some("Guitar"))),
                ["a/easy.gp5", "d/riff1.gp5", "d/riff2.gp5"]
            );
            // Very hard: every track with a level; never the short one nor
            // the keys.
            assert_eq!(
                paths(&conn, up_to(EffortLevel::VeryHard, None)),
                [
                    "a/easy.gp5",
                    "a/hard.gp5",
                    "b/mixed.gp5",
                    "d/riff1.gp5",
                    "d/riff2.gp5"
                ]
            );
            assert_eq!(
                paths(&conn, up_to(EffortLevel::Hard, Some("Keys"))),
                Vec::<String>::new()
            );
        }

        #[test]
        fn easiest_first_by_the_easiest_track_the_filters_accept() {
            let conn = efforts();
            let easiest = |family: Option<&str>| SearchParams {
                sort: SortBy::Easiest,
                family: family.map(str::to_owned),
                ..SearchParams::default()
            };
            // Mixed's bass (0.8) ties the second riff: then by artist. The
            // files without a level last.
            assert_eq!(
                paths(&conn, easiest(None)),
                [
                    "a/easy.gp5",
                    "b/mixed.gp5",
                    "d/riff2.gp5",
                    "d/riff1.gp5",
                    "a/hard.gp5",
                    "b/short.gp5",
                    "c/keys.gp5"
                ]
            );
            // On guitar, Mixed is very hard.
            assert_eq!(
                paths(&conn, easiest(Some("Guitar"))),
                [
                    "a/easy.gp5",
                    "d/riff2.gp5",
                    "d/riff1.gp5",
                    "a/hard.gp5",
                    "b/mixed.gp5",
                    "b/short.gp5"
                ]
            );
            // With the effort filter and free text (bm25 next to the join).
            let filtered = SearchParams {
                max_effort: Some(EffortLevel::Hard),
                q: Some("song".to_owned()),
                ..easiest(Some("Guitar"))
            };
            assert_eq!(paths(&conn, filtered), ["a/easy.gp5", "a/hard.gp5"]);
        }

        #[test]
        fn songs_come_by_their_easiest_version() {
            let conn = efforts();
            let params = SearchParams {
                songs: true,
                sort: SortBy::Easiest,
                limit: DEFAULT_LIMIT,
                ..SearchParams::default()
            };
            let results =
                search(&conn, Path::new("/music"), &params, &HashSet::new()).expect("search");
            let lines: Vec<String> = results
                .rows
                .iter()
                .map(|row| match row {
                    SearchRow::File(hit) => hit.title.clone(),
                    SearchRow::Song(song) => format!("{} ×{}", song.title, song.versions),
                })
                .collect();
            assert_eq!(
                lines,
                [
                    "Easy Song",
                    "Mixed",
                    "Riff ×2",
                    "Hard Song",
                    "Short",
                    "Keys"
                ]
            );
            // A song's versions: the easiest first.
            let Some(SearchRow::Song(riff)) = results.rows.get(2) else {
                panic!("a song line: {lines:?}");
            };
            let versions = SearchParams {
                song: Some(riff.key.clone()),
                sort: SortBy::Easiest,
                ..SearchParams::default()
            };
            assert_eq!(paths(&conn, versions), ["d/riff2.gp5", "d/riff1.gp5"]);
        }

        #[test]
        fn results_carry_each_tracks_effort_and_level() {
            let conn = efforts();
            let hits = search(
                &conn,
                Path::new("/music"),
                &SearchParams {
                    q: Some("mixed short keys".to_owned()),
                    limit: DEFAULT_LIMIT,
                    ..SearchParams::default()
                },
                &HashSet::new(),
            )
            .expect("search");
            assert!(hits.results.is_empty(), "every word in one file");
            let all = search(
                &conn,
                Path::new("/music"),
                &SearchParams {
                    limit: DEFAULT_LIMIT,
                    ..SearchParams::default()
                },
                &HashSet::new(),
            )
            .expect("search");
            let tracks_of = |path: &str| {
                all.results
                    .iter()
                    .find(|hit| hit.path == path)
                    .map(|hit| hit.tracks.clone())
                    .unwrap_or_default()
            };
            let mixed = tracks_of("/music/b/mixed.gp5");
            let levels: Vec<Option<EffortLevel>> = mixed
                .iter()
                .map(|track| track.effort.and_then(|effort| effort.level))
                .collect();
            assert_eq!(
                levels,
                [Some(EffortLevel::VeryHard), Some(EffortLevel::Easy)]
            );
            let guitar = mixed[0].effort.expect("an effort");
            assert_eq!(
                (guitar.score, guitar.bars, guitar.hardest_bar),
                (7.0, 20, Some(2))
            );
            assert!((guitar.hardest - 10.5).abs() < 1e-5);
            assert_eq!(guitar.drivers.widest_span_frets, 4);
            assert_eq!(guitar.drivers.impossible_shapes, 1);
            assert!((guitar.drivers.barre_share - 0.25).abs() < 1e-6);
            // The short track keeps its score, without a level.
            let short = tracks_of("/music/b/short.gp5")[0]
                .effort
                .expect("an effort");
            assert_eq!((short.score, short.level), (0.5, None));
            assert_eq!(tracks_of("/music/c/keys.gp5")[0].effort, None);
            let json = serde_json::to_value(&mixed[1]).expect("json");
            assert_eq!(json["effort"]["level"], "easy");
            assert_eq!(json["effort"]["drivers"]["widest_span_frets"], 4);
        }
    }
}
