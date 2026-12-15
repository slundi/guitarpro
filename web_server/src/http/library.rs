//! Library index endpoints (Roadmap-web 10.3): index runs, their status,
//! search, facets and artist / album suggestions.

use axum::Json;
use axum::extract::{Query, State};
use axum::response::IntoResponse;
use axum::response::sse::KeepAlive;
use serde::{Deserialize, Serialize};

use super::sse;
use crate::http::error::ApiError;
use crate::http::musicbrainz::{queue_in_background, row_covers};
use crate::service::index::artists::PinnedArtistView;
use crate::service::index::{
    DEFAULT_LIMIT, DEFAULT_SUGGEST_LIMIT, FacetCount, Facets, GroupBy, IndexStatus, NotePattern,
    NoteRange, SearchParams, SearchResults, SearchRow, SortBy, SuggestField, SuggestParams, clean,
};
use crate::service::library_duplicates::{
    DEFAULT_LIMIT as DUPLICATES_DEFAULT_LIMIT, DuplicateQuery, LibraryDuplicates,
};
use crate::service::musicbrainz::{FileToLookUp, PRIORITY_SEARCH};
use crate::state::AppState;
use crate::store::index::bars::{BarSearch, DEFAULT_MIN_BARS, MAX_RUN_BARS, MIN_RUN_BARS};
use crate::store::index::effort::EffortLevel;
use crate::store::index::melody::{MAX_RUN_PATTERN_NOTES, parse_notes_up_to};
use crate::store::index::passage::{
    DEFAULT_MIN_RUN, MAX_RUN_NOTES, MIN_RUN_NOTES, PassageSearch, RunSearch, SourceBars,
};
use crate::store::userdata::artists::ArtistId;
use crate::store::userdata::bands::{BandQuery, SongStatus};

#[derive(Deserialize, Default)]
pub struct RebuildRequest {
    /// Parse every file again, not only new and changed ones.
    #[serde(default)]
    full: bool,
}

/// `POST /api/index/rebuild`: index the root, streaming progress as SSE.
/// 409 while another run is going.
pub async fn rebuild(
    State(state): State<AppState>,
    Json(req): Json<RebuildRequest>,
) -> Result<impl IntoResponse, ApiError> {
    Ok(sse::stream(state.library.rebuild(req.full)?))
}

/// `POST /api/library/events`: what the library watcher changes, as SSE,
/// until the page leaves (a comment every 15 s keeps the stream open).
pub async fn events(State(state): State<AppState>) -> impl IntoResponse {
    sse::stream(state.library.events()).keep_alive(KeepAlive::default())
}

/// `GET /api/index/status`.
pub async fn status(State(state): State<AppState>) -> Result<Json<IndexStatus>, ApiError> {
    Ok(Json(state.library.status().await?))
}

#[derive(Deserialize, Default)]
pub struct SearchQuery {
    q: Option<String>,
    /// Exactly this artist / album.
    artist: Option<String>,
    album: Option<String>,
    /// Text anywhere in the artist / album (case and accents ignored).
    artist_contains: Option<String>,
    album_contains: Option<String>,
    /// A pinned artist's key (`mb:<mbid>` / `text:<key>`): their files.
    artist_ref: Option<String>,
    /// Tuning names, one per line: a track with any of them.
    tuning: Option<String>,
    /// The starting tempo's bounds (BPM), either or both.
    tempo_min: Option<String>,
    tempo_max: Option<String>,
    family: Option<String>,
    /// A track on at most this many strings (those its notes use).
    strings: Option<String>,
    /// A track whose notes fit these bounds (MIDI note numbers, 60 =
    /// middle C), either or both…
    range_low: Option<String>,
    range_high: Option<String>,
    /// …as written, or (`true`) once moved by whole octaves.
    octave_shift: Option<String>,
    /// A guitar or bass track at most this hard: `easy`, `medium`, `hard`
    /// or `very_hard` (any track with a level).
    effort: Option<String>,
    /// `true` / `false`; empty means either.
    has_lyrics: Option<String>,
    /// `true`: only favorites; empty or `false`: all.
    favorite: Option<String>,
    /// Tag ids, one clause per line, commas inside one: a file with a tag of
    /// each line (an unknown id is on no file).
    tags: Option<String>,
    /// Tag ids (commas between): a file with none of them.
    without_tags: Option<String>,
    /// `true`: one same band's song of the file is of one of `bands`
    /// (band ids), has one of `statuses`, one of `players` (person ids)
    /// plays in it and none of `without_players`; empty lists: any.
    band_song: Option<String>,
    bands: Option<String>,
    statuses: Option<String>,
    players: Option<String>,
    without_players: Option<String>,
    /// Band ids: none of them plays the file.
    without_bands: Option<String>,
    /// Consecutive notes ("C E G", "F# A C#", "Bb D F").
    notes: Option<String>,
    /// `true`: `notes` (or `passage`) in any key (the interval pattern).
    any_key: Option<String>,
    /// `true`: the tracks sharing the longest run of `notes` with them, not
    /// all of them (Roadmap-web 20.5).
    run: Option<String>,
    /// A passage's melody lines (pitch letters `a` = C … `l` = B, `|`
    /// between voices): the tracks sharing the longest run with it, `notes`
    /// ignored.
    passage: Option<String>,
    /// Where the passage is from (its own bars aren't a hit): the file, the
    /// track index and the 1-based bars.
    passage_path: Option<String>,
    passage_track: Option<u8>,
    passage_first: Option<u16>,
    passage_last: Option<u16>,
    /// The fewest notes a shared run has (3–32, default 6).
    min_run: Option<String>,
    /// A passage's exact bars (per bar 8 hex digits of its shape and 2 of
    /// its base pitch, `.` between bars): the tracks sharing the longest
    /// run of bars with it, `passage` and `notes` ignored. Its source is
    /// `passage_path` & co.
    bars: Option<String>,
    /// The fewest bars a shared run has (1–16, default 1).
    min_bars: Option<String>,
    /// `artist`, `album` (artist then album), `year` or `tag:<id>` (the
    /// tags of that namespace); empty for none.
    group: Option<String>,
    /// `true`: a row per song, a song found in several files as one line.
    songs: Option<String>,
    /// Only the versions of this song (a song line's `key`).
    song: Option<String>,
    /// Only the files of this group of `group` (a group's `key`; empty is
    /// the group of files without a name, so kept as sent).
    group_key: Option<String>,
    /// `title`, `most_versions` or `fewest_versions` (with `songs`), or
    /// `easiest` (the easiest track first), or `added` (the files the index
    /// saw last first); empty for relevance (with
    /// `q`), else artist, album, title.
    sort: Option<String>,
    /// Of the file's sure MusicBrainz match: a genre (the song's, else the
    /// album's, else the artist's), the artist's type and country.
    genre: Option<String>,
    /// Text anywhere in one of those genres (case and accents ignored).
    genre_contains: Option<String>,
    artist_type: Option<String>,
    country: Option<String>,
    limit: Option<u32>,
    offset: Option<u32>,
}

/// An optional `true` / `false` parameter.
fn parse_flag(name: &str, value: Option<String>) -> Result<Option<bool>, ApiError> {
    match clean(value).as_deref() {
        None => Ok(None),
        Some("true") => Ok(Some(true)),
        Some("false") => Ok(Some(false)),
        Some(other) => Err(ApiError::bad_request(
            format!("Invalid {name}"),
            format!("expected true or false, got '{other}'"),
        )),
    }
}

/// An optional tempo bound (BPM, a positive number).
fn parse_tempo(name: &str, value: Option<String>) -> Result<Option<f64>, ApiError> {
    match clean(value) {
        None => Ok(None),
        Some(text) => match text.parse::<f64>() {
            Ok(tempo) if tempo.is_finite() && tempo > 0.0 => Ok(Some(tempo)),
            _ => Err(ApiError::bad_request(
                format!("Invalid {name}"),
                format!("expected a tempo in BPM, got '{text}'"),
            )),
        },
    }
}

/// An optional whole number in `bounds`, `what` saying what it is.
fn parse_number(
    name: &str,
    value: Option<String>,
    bounds: std::ops::RangeInclusive<u8>,
    what: &str,
) -> Result<Option<u8>, ApiError> {
    match clean(value) {
        None => Ok(None),
        Some(text) => match text.parse::<u8>() {
            Ok(number) if bounds.contains(&number) => Ok(Some(number)),
            _ => Err(ApiError::bad_request(
                format!("Invalid {name}"),
                format!(
                    "expected {what} from {} to {}, got '{text}'",
                    bounds.start(),
                    bounds.end()
                ),
            )),
        },
    }
}

/// The range filter: either bound or both (MIDI), the low one not above
/// the high one.
fn parse_range(
    low: Option<String>,
    high: Option<String>,
    octave_shift: Option<String>,
) -> Result<NoteRange, ApiError> {
    let range = NoteRange {
        low: parse_number("range_low", low, 0..=127, "a MIDI note")?,
        high: parse_number("range_high", high, 0..=127, "a MIDI note")?,
        octave_shift: parse_flag("octave_shift", octave_shift)?.unwrap_or(false),
    };
    if let (Some(low), Some(high)) = (range.low, range.high)
        && low > high
    {
        return Err(ApiError::bad_request(
            "Invalid range",
            format!("the low note ({low}) is above the high one ({high})"),
        ));
    }
    Ok(range)
}

/// An artist key (`mb:<mbid>` / `text:<key>`); `None` when empty.
fn parse_artist_ref(value: Option<String>) -> Result<Option<ArtistId>, ApiError> {
    clean(value)
        .map(|key| {
            ArtistId::parse(&key).ok_or_else(|| {
                ApiError::bad_request(
                    "Invalid artist_ref",
                    format!("expected mb:<id> or text:<name key>, got '{key}'"),
                )
            })
        })
        .transpose()
}

/// The grouping asked for; `None` when empty.
fn parse_group(value: Option<String>) -> Result<Option<GroupBy>, ApiError> {
    match clean(value).as_deref() {
        None => Ok(None),
        Some("artist") => Ok(Some(GroupBy::Artist)),
        Some("album") => Ok(Some(GroupBy::Album)),
        Some("year") => Ok(Some(GroupBy::Year)),
        Some(other) => match other.strip_prefix("tag:").map(str::parse) {
            Some(Ok(namespace)) => Ok(Some(GroupBy::Tag(namespace))),
            _ => Err(ApiError::bad_request(
                "Invalid group",
                format!("expected artist, album, year or tag:<namespace id>, got '{other}'"),
            )),
        },
    }
}

/// Tag ids, commas between.
fn parse_tag_ids(name: &str, text: &str) -> Result<Vec<i64>, ApiError> {
    text.split(',')
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(|id| {
            id.parse().map_err(|_| {
                ApiError::bad_request(
                    format!("Invalid {name}"),
                    format!("expected tag ids, got '{id}'"),
                )
            })
        })
        .collect()
}

/// What's asked of the bands' songs: ids and statuses, commas between.
fn parse_bands(query: &mut SearchQuery) -> Result<BandQuery, ApiError> {
    let ids = |name: &str, value: Option<String>| -> Result<Vec<i64>, ApiError> {
        value
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(|id| {
                id.parse().map_err(|_| {
                    ApiError::bad_request(
                        format!("Invalid {name}"),
                        format!("expected ids, got '{id}'"),
                    )
                })
            })
            .collect()
    };
    let statuses = query
        .statuses
        .take()
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|status| !status.is_empty())
        .map(|status| {
            SongStatus::parse(status).ok_or_else(|| {
                ApiError::bad_request(
                    "Invalid statuses",
                    format!(
                        "expected proposal, testing, approved, rejected or dropped, got '{status}'"
                    ),
                )
            })
        })
        .collect::<Result<_, _>>()?;
    Ok(BandQuery {
        song: parse_flag("band_song", query.band_song.take())?.unwrap_or(false),
        bands: ids("bands", query.bands.take())?,
        statuses,
        players: ids("players", query.players.take())?,
        without_players: ids("without_players", query.without_players.take())?,
        without_bands: ids("without_bands", query.without_bands.take())?,
    })
}

/// The tags asked for: a list of ids per line.
fn parse_tags(value: Option<String>) -> Result<Vec<Vec<i64>>, ApiError> {
    let clauses = value
        .unwrap_or_default()
        .lines()
        .map(|line| parse_tag_ids("tags", line))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(clauses.into_iter().filter(|ids| !ids.is_empty()).collect())
}

/// The effort level asked for; `None` when empty.
fn parse_effort(value: Option<String>) -> Result<Option<EffortLevel>, ApiError> {
    clean(value)
        .map(|text| {
            EffortLevel::parse(&text).ok_or_else(|| {
                ApiError::bad_request(
                    "Invalid effort",
                    format!("expected easy, medium, hard or very_hard, got '{text}'"),
                )
            })
        })
        .transpose()
}

/// The order asked for; the default when empty.
fn parse_sort(value: Option<String>) -> Result<SortBy, ApiError> {
    match clean(value).as_deref() {
        None => Ok(SortBy::Default),
        Some("title") => Ok(SortBy::Title),
        Some("most_versions") => Ok(SortBy::MostVersions),
        Some("fewest_versions") => Ok(SortBy::FewestVersions),
        Some("easiest") => Ok(SortBy::Easiest),
        Some("added") => Ok(SortBy::Added),
        Some("match") => Ok(SortBy::LongestMatch),
        Some(other) => Err(ApiError::bad_request(
            "Invalid sort",
            format!(
                "expected title, most_versions, fewest_versions, easiest, added or match, got '{other}'"
            ),
        )),
    }
}

/// The search by notes asked for, before the key is known.
struct NotesQuery {
    notes: Option<String>,
    /// Typed notes searched for their longest shared run.
    run: bool,
    passage: Option<String>,
    source: Option<SourceBars>,
    min_run: u8,
    bars: Option<String>,
    min_bars: u8,
}

/// The bars a passage comes from: all four given, the bars 1-based (the
/// first not after the last); `None` without a path.
fn passage_source(
    path: Option<String>,
    track: Option<u8>,
    first: Option<u16>,
    last: Option<u16>,
) -> Result<Option<SourceBars>, ApiError> {
    let Some(path) = path else {
        return Ok(None);
    };
    match (track, first, last) {
        (Some(track), Some(first), Some(last)) if first >= 1 && first <= last => {
            Ok(Some(SourceBars {
                path,
                track,
                first_bar: first - 1,
                last_bar: last - 1,
            }))
        }
        _ => Err(ApiError::bad_request(
            "Invalid passage source",
            "expected passage_track, passage_first and passage_last (1-based bars, first ≤ last)",
        )),
    }
}

/// The exact notes search (10.4), or the longest-run one: of a passage's
/// bars, of its melody, or of typed notes with `run`.
fn notes_search(
    query: NotesQuery,
    any_key: bool,
) -> Result<(Option<NotePattern>, Option<PassageSearch>), ApiError> {
    let invalid = |what: &str, err: &dyn std::fmt::Display| {
        ApiError::bad_request(format!("Invalid {what}"), err.to_string())
    };
    if let Some(bars) = query.bars {
        let shapes = BarSearch::parse_bars(&bars).map_err(|err| invalid("bars", &err))?;
        let run = BarSearch::new(shapes, any_key, query.min_bars, query.source)
            .map_err(|err| invalid("bars", &err))?;
        return Ok((None, Some(PassageSearch::Bars(run))));
    }
    if let Some(passage) = query.passage {
        let lines = RunSearch::parse_lines(&passage).map_err(|err| invalid("passage", &err))?;
        let run = RunSearch::new(lines, any_key, query.min_run, query.source)
            .map_err(|err| invalid("passage", &err))?;
        return Ok((None, Some(PassageSearch::Melody(run))));
    }
    let Some(notes) = query.notes else {
        return Ok((None, None));
    };
    if query.run {
        let typed = parse_notes_up_to(&notes, MAX_RUN_PATTERN_NOTES)
            .map_err(|err| invalid("notes", &err))?;
        let run = RunSearch::new(vec![typed], any_key, query.min_run, None)
            .map_err(|err| invalid("notes", &err))?;
        return Ok((None, Some(PassageSearch::Melody(run))));
    }
    let pattern = NotePattern::parse(&notes, any_key).map_err(|err| invalid("notes", &err))?;
    Ok((Some(pattern), None))
}

impl SearchQuery {
    fn into_params(mut self) -> Result<SearchParams, ApiError> {
        let bands = parse_bands(&mut self)?;
        let any_key = parse_flag("any_key", self.any_key)?.unwrap_or(false);
        let (notes, run) = notes_search(
            NotesQuery {
                notes: clean(self.notes),
                run: parse_flag("run", self.run)?.unwrap_or(false),
                passage: clean(self.passage),
                source: passage_source(
                    clean(self.passage_path),
                    self.passage_track,
                    self.passage_first,
                    self.passage_last,
                )?,
                min_run: parse_number(
                    "min_run",
                    self.min_run,
                    MIN_RUN_NOTES..=MAX_RUN_NOTES,
                    "a note count",
                )?
                .unwrap_or(DEFAULT_MIN_RUN),
                bars: clean(self.bars),
                min_bars: parse_number(
                    "min_bars",
                    self.min_bars,
                    MIN_RUN_BARS..=MAX_RUN_BARS,
                    "a bar count",
                )?
                .unwrap_or(DEFAULT_MIN_BARS),
            },
            any_key,
        )?;
        Ok(SearchParams {
            notes,
            run,
            run_hits: None,
            q: clean(self.q),
            artist: clean(self.artist),
            album: clean(self.album),
            artist_contains: clean(self.artist_contains),
            album_contains: clean(self.album_contains),
            artist_id: parse_artist_ref(self.artist_ref)?,
            tunings: self
                .tuning
                .as_deref()
                .unwrap_or_default()
                .split('\n')
                .map(str::trim)
                .filter(|tuning| !tuning.is_empty())
                .map(str::to_owned)
                .collect(),
            tempo_min: parse_tempo("tempo_min", self.tempo_min)?,
            tempo_max: parse_tempo("tempo_max", self.tempo_max)?,
            family: clean(self.family),
            max_strings: parse_number("strings", self.strings, 1..=12, "a string count")?,
            range: parse_range(self.range_low, self.range_high, self.octave_shift)?,
            max_effort: parse_effort(self.effort)?,
            group: parse_group(self.group)?,
            songs: parse_flag("songs", self.songs)?.unwrap_or(false),
            song: clean(self.song),
            group_key: self.group_key,
            sort: parse_sort(self.sort)?,
            has_lyrics: parse_flag("has_lyrics", self.has_lyrics)?,
            only_favorites: parse_flag("favorite", self.favorite)?.unwrap_or(false),
            tags: parse_tags(self.tags)?,
            without_tags: parse_tag_ids(
                "without_tags",
                self.without_tags.as_deref().unwrap_or_default(),
            )?,
            bands,
            tagged: None,
            genre: clean(self.genre),
            genre_contains: clean(self.genre_contains),
            artist_type: clean(self.artist_type),
            country: clean(self.country),
            limit: self.limit.unwrap_or(DEFAULT_LIMIT),
            offset: self.offset.unwrap_or(0),
        })
    }
}

/// `GET /api/search?group=&sort=&q=&artist=&album=&artist_contains=&album_contains=&artist_ref=&tuning=&family=&has_lyrics=&favorite=&notes=&any_key=&genre=&genre_contains=&artist_type=&country=&limit=&offset=`.
pub async fn search(
    State(state): State<AppState>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<SearchResults>, ApiError> {
    let params = query.into_params()?;
    let mut results = state.library.search(params).await?;
    // The files shown (a song line by one of its versions) get covers.
    let mut paths: Vec<String> = results.results.iter().map(|hit| hit.path.clone()).collect();
    for row in &results.rows {
        paths.push(match row {
            SearchRow::File(hit) => hit.path.clone(),
            SearchRow::Song(song) => song.sample_path.clone(),
        });
    }
    let covers = row_covers(&state, paths).await;
    for hit in &mut results.results {
        hit.cover = covers.get(&hit.path).cloned();
    }
    for row in &mut results.rows {
        match row {
            SearchRow::File(hit) => hit.cover = covers.get(&hit.path).cloned(),
            SearchRow::Song(song) => song.cover = covers.get(&song.sample_path).cloned(),
        }
    }
    // The hits shown get looked up (unmatched ones; the crawler is told).
    let file_rows = results.rows.iter().filter_map(|row| match row {
        SearchRow::File(hit) => Some(hit.as_ref()),
        SearchRow::Song(_) => None,
    });
    let shown = results
        .results
        .iter()
        .chain(file_rows)
        .map(|hit| FileToLookUp {
            path: std::path::PathBuf::from(&hit.path),
            artist: hit.artist.clone(),
            album: hit.album.clone(),
            title: Some(hit.title.clone()),
        })
        .collect();
    queue_in_background(&state, PRIORITY_SEARCH, shown);
    Ok(Json(results))
}

#[derive(Deserialize, Default)]
pub struct SuggestQuery {
    /// `artist` or `album`.
    field: Option<String>,
    /// Typed text; empty for the most used values.
    q: Option<String>,
    /// Albums: of this artist only (exactly / by text in it).
    artist: Option<String>,
    artist_contains: Option<String>,
    /// Albums: of this pinned artist only (its key).
    artist_ref: Option<String>,
    limit: Option<u32>,
}

impl SuggestQuery {
    fn into_params(self) -> Result<SuggestParams, ApiError> {
        let field = match clean(self.field).as_deref() {
            Some("artist") => SuggestField::Artist,
            Some("album") => SuggestField::Album,
            other => {
                return Err(ApiError::bad_request(
                    "Invalid field",
                    format!("expected artist or album, got '{}'", other.unwrap_or("")),
                ));
            }
        };
        Ok(SuggestParams {
            field,
            text: clean(self.q).unwrap_or_default(),
            artist: clean(self.artist),
            artist_contains: clean(self.artist_contains),
            artist_id: parse_artist_ref(self.artist_ref)?,
            limit: self.limit.unwrap_or(DEFAULT_SUGGEST_LIMIT),
        })
    }
}

/// Every path a search finds, for a batch edit.
#[derive(Serialize, Debug)]
pub struct SearchPaths {
    /// Sorted; at most [`crate::service::metadata::MAX_FILES`].
    paths: Vec<String>,
    /// How many files the search finds (more than `paths` when capped).
    total: u64,
}

/// `GET /api/search/paths?<the search's parameters>&group_key=`: every file
/// the search finds (paging and `songs` ignored), or those of one of its
/// groups. `{ paths, total }`.
pub async fn search_paths(
    State(state): State<AppState>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<SearchPaths>, ApiError> {
    let params = query.into_params()?;
    let cap = u32::try_from(crate::service::metadata::MAX_FILES).unwrap_or(u32::MAX);
    let (paths, total) = state.library.search_paths(params, cap).await?;
    Ok(Json(SearchPaths { paths, total }))
}

/// `GET /api/search/suggest?field=artist|album&q=&artist=&artist_contains=&artist_ref=&limit=`.
pub async fn suggest(
    State(state): State<AppState>,
    Query(query): Query<SuggestQuery>,
) -> Result<Json<Vec<FacetCount>>, ApiError> {
    let params = query.into_params()?;
    Ok(Json(state.library.suggest(params).await?))
}

/// `GET /api/search/facets`.
pub async fn facets(State(state): State<AppState>) -> Result<Json<Facets>, ApiError> {
    Ok(Json(state.library.facets().await?))
}

/// `GET /api/artists`: the pinned artists by name, with their files under
/// the root (`files: null` without an index).
pub async fn pinned_artists(
    State(state): State<AppState>,
) -> Result<Json<Vec<PinnedArtistView>>, ApiError> {
    Ok(Json(state.library.pinned_artists().await?))
}

#[derive(Deserialize)]
pub struct PinRequest {
    name: String,
    /// The MusicBrainz artist, when known.
    #[serde(default)]
    mbid: Option<String>,
}

/// `POST /api/artists/pin { name, mbid? }`: pin an artist (a name standing
/// for a MusicBrainz artist pins that artist).
pub async fn pin_artist(
    State(state): State<AppState>,
    Json(req): Json<PinRequest>,
) -> Result<Json<PinnedArtistView>, ApiError> {
    Ok(Json(state.library.pin_artist(req.name, req.mbid).await?))
}

#[derive(Deserialize)]
pub struct UnpinRequest {
    key: String,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct Unpinned {
    removed: bool,
}

/// `POST /api/artists/unpin { key }`.
pub async fn unpin_artist(
    State(state): State<AppState>,
    Json(req): Json<UnpinRequest>,
) -> Result<Json<Unpinned>, ApiError> {
    let removed = state.library.unpin_artist(req.key).await?;
    Ok(Json(Unpinned { removed }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_query_is_cleaned() {
        let query = SearchQuery {
            q: Some("  metal ".into()),
            artist: Some(String::new()),
            genre_contains: Some(" rock ".into()),
            has_lyrics: Some("true".into()),
            limit: Some(10),
            ..SearchQuery::default()
        };
        let params = query.into_params().unwrap_or_default();
        assert_eq!(params.q.as_deref(), Some("metal"));
        assert_eq!(params.artist, None);
        assert_eq!(params.genre_contains.as_deref(), Some("rock"));
        assert_eq!(params.has_lyrics, Some(true));
        assert_eq!((params.limit, params.offset), (10, 0));
    }

    #[test]
    fn a_passage_is_a_run_search_from_its_bars() {
        let query = SearchQuery {
            passage: Some("aceh|cf".into()),
            passage_path: Some("/music/song.gp5".into()),
            passage_track: Some(2),
            passage_first: Some(5),
            passage_last: Some(8),
            notes: Some("C E G".into()),
            any_key: Some("true".into()),
            min_run: Some("4".into()),
            sort: Some("match".into()),
            ..SearchQuery::default()
        };
        let params = query.into_params().unwrap_or_default();
        assert_eq!(params.notes, None, "the passage wins over typed notes");
        assert_eq!(params.sort, SortBy::LongestMatch);
        let Some(PassageSearch::Melody(run)) = params.run else {
            panic!("a melody run search")
        };
        assert_eq!(run.lines(), [vec![0, 2, 4, 7], vec![2, 5]]);
        assert!(run.any_key);
        assert_eq!(run.min_run, 4);
        assert_eq!(
            run.source,
            Some(SourceBars {
                path: "/music/song.gp5".into(),
                track: 2,
                first_bar: 4,
                last_bar: 7
            })
        );
    }

    #[test]
    fn typed_notes_with_run_are_a_run_search() {
        let many = "C D ".repeat(40);
        let query = SearchQuery {
            notes: Some(many.clone()),
            run: Some("true".into()),
            ..SearchQuery::default()
        };
        let params = query.into_params().unwrap_or_default();
        let Some(PassageSearch::Melody(run)) = params.run else {
            panic!("a melody run search")
        };
        assert_eq!(
            run.lines()[0].len(),
            80,
            "more than the 32 of an exact search"
        );
        assert_eq!(run.min_run, DEFAULT_MIN_RUN);
        assert_eq!(run.source, None);
        // Without `run`, the same notes are too many for an exact search.
        let exact = SearchQuery {
            notes: Some(many),
            ..SearchQuery::default()
        };
        assert!(exact.into_params().is_err());
    }

    #[test]
    fn bad_passages_are_refused() {
        let bad_queries = [
            SearchQuery {
                passage: Some("ace|x".into()),
                ..SearchQuery::default()
            },
            SearchQuery {
                passage: Some("a|c".into()),
                ..SearchQuery::default()
            },
            SearchQuery {
                passage: Some("aceh".into()),
                min_run: Some("2".into()),
                ..SearchQuery::default()
            },
            SearchQuery {
                passage: Some("aceh".into()),
                passage_path: Some("/music/song.gp5".into()),
                passage_first: Some(3),
                passage_last: Some(2),
                passage_track: Some(0),
                ..SearchQuery::default()
            },
            SearchQuery {
                passage: Some("aceh".into()),
                passage_path: Some("/music/song.gp5".into()),
                ..SearchQuery::default()
            },
        ];
        for (index, query) in bad_queries.into_iter().enumerate() {
            assert!(query.into_params().is_err(), "query {index}");
        }
    }

    #[test]
    fn bars_are_an_exact_bars_search_winning_over_the_melody() {
        let query = SearchQuery {
            bars: Some("0000000000.deadbeef40.0000000a3c".into()),
            passage: Some("aceh".into()),
            passage_path: Some("/music/song.gp5".into()),
            passage_track: Some(1),
            passage_first: Some(3),
            passage_last: Some(5),
            min_bars: Some("2".into()),
            any_key: Some("true".into()),
            ..SearchQuery::default()
        };
        let params = query.into_params().unwrap_or_default();
        let Some(PassageSearch::Bars(run)) = params.run else {
            panic!("an exact-bars search")
        };
        assert_eq!(run.bars().len(), 2, "the empty first bar dropped");
        assert_eq!((run.min_bars, run.any_key), (2, true));
        assert_eq!(run.source.map(|source| source.first_bar), Some(2));
        let defaults = SearchQuery {
            bars: Some("deadbeef40".into()),
            ..SearchQuery::default()
        };
        let Some(PassageSearch::Bars(run)) = defaults.into_params().unwrap_or_default().run else {
            panic!("an exact-bars search")
        };
        assert_eq!(run.min_bars, DEFAULT_MIN_BARS);
        for bad in [
            ("0000000000", None),
            ("deadbeef4", None),
            ("deadbeef40", Some("17")),
        ] {
            let query = SearchQuery {
                bars: Some(bad.0.into()),
                min_bars: bad.1.map(str::to_owned),
                ..SearchQuery::default()
            };
            assert!(query.into_params().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn tunings_come_one_per_line_and_tempos_as_numbers() {
        let query = SearchQuery {
            tuning: Some("Drop D\n Open G \n\n".into()),
            tempo_min: Some("80".into()),
            tempo_max: Some(" 140.5 ".into()),
            ..SearchQuery::default()
        };
        let params = query.into_params().unwrap_or_default();
        assert_eq!(params.tunings, ["Drop D", "Open G"]);
        assert_eq!(
            (params.tempo_min, params.tempo_max),
            (Some(80.0), Some(140.5))
        );
        for bad in ["fast", "0", "-5", "NaN", "inf"] {
            let query = SearchQuery {
                tempo_min: Some(bad.into()),
                ..SearchQuery::default()
            };
            assert!(query.into_params().is_err(), "{bad}");
        }
    }

    #[test]
    fn strings_and_range_are_numbers_in_bounds() {
        let query = SearchQuery {
            strings: Some(" 6 ".into()),
            range_low: Some("53".into()),
            range_high: Some("101".into()),
            octave_shift: Some("true".into()),
            ..SearchQuery::default()
        };
        let params = query.into_params().unwrap_or_default();
        assert_eq!(params.max_strings, Some(6));
        assert_eq!(
            params.range,
            NoteRange {
                low: Some(53),
                high: Some(101),
                octave_shift: true
            }
        );
        let only_high = SearchQuery {
            range_high: Some("72".into()),
            ..SearchQuery::default()
        };
        assert_eq!(
            only_high.into_params().map(|params| params.range).ok(),
            Some(NoteRange {
                low: None,
                high: Some(72),
                octave_shift: false
            })
        );
        let bad_queries = [
            ("strings", "0"),
            ("strings", "13"),
            ("strings", "six"),
            ("range_low", "128"),
            ("range_low", "-1"),
            ("octave_shift", "yes"),
        ];
        for (name, bad) in bad_queries {
            let value = Some(bad.to_owned());
            let query = match name {
                "strings" => SearchQuery {
                    strings: value,
                    ..SearchQuery::default()
                },
                "range_low" => SearchQuery {
                    range_low: value,
                    ..SearchQuery::default()
                },
                _ => SearchQuery {
                    octave_shift: value,
                    ..SearchQuery::default()
                },
            };
            assert!(query.into_params().is_err(), "{name}={bad}");
        }
        let upside_down = SearchQuery {
            range_low: Some("80".into()),
            range_high: Some("60".into()),
            ..SearchQuery::default()
        };
        assert!(upside_down.into_params().is_err());
    }

    #[test]
    fn has_lyrics_must_be_a_boolean() {
        for (raw, expected) in [("", None), ("false", Some(false))] {
            let query = SearchQuery {
                has_lyrics: Some(raw.into()),
                ..SearchQuery::default()
            };
            assert_eq!(
                query.into_params().ok().map(|params| params.has_lyrics),
                Some(expected)
            );
        }
        let bad = SearchQuery {
            has_lyrics: Some("yes".into()),
            ..SearchQuery::default()
        };
        assert!(bad.into_params().is_err());
    }

    #[test]
    fn group_must_be_known() {
        let query = |group: &str| SearchQuery {
            group: Some(group.into()),
            ..SearchQuery::default()
        };
        assert_eq!(
            query("year")
                .into_params()
                .ok()
                .and_then(|params| params.group),
            Some(GroupBy::Year)
        );
        assert_eq!(
            query("album")
                .into_params()
                .ok()
                .and_then(|params| params.group),
            Some(GroupBy::Album)
        );
        assert_eq!(
            query(" ").into_params().ok().map(|params| params.group),
            Some(None)
        );
        assert!(query("decade").into_params().is_err());
        assert_eq!(
            query("tag:12")
                .into_params()
                .ok()
                .and_then(|params| params.group),
            Some(GroupBy::Tag(12))
        );
        assert!(query("tag:mood").into_params().is_err());
    }

    #[test]
    fn band_words_are_ids_and_statuses() {
        let query = |song: &str, statuses: &str, bands: &str| {
            SearchQuery {
                band_song: Some(song.into()),
                statuses: Some(statuses.into()),
                bands: Some(bands.into()),
                players: Some("4".into()),
                without_players: Some(" ".into()),
                without_bands: Some("7, 8".into()),
                ..SearchQuery::default()
            }
            .into_params()
            .ok()
            .map(|params| params.bands)
        };
        assert_eq!(
            query("true", "approved, dropped", "1,2"),
            Some(BandQuery {
                song: true,
                bands: vec![1, 2],
                statuses: vec![SongStatus::Approved, SongStatus::Dropped],
                players: vec![4],
                without_players: vec![],
                without_bands: vec![7, 8],
            })
        );
        assert_eq!(query("", "", "").map(|bands| bands.song), Some(false));
        assert_eq!(query("true", "someday", ""), None);
        assert_eq!(query("true", "", "Foxes"), None);
        assert_eq!(query("yes", "", ""), None);
    }

    #[test]
    fn tags_are_lines_of_ids() {
        let query = |tags: &str, without: &str| {
            SearchQuery {
                tags: Some(tags.into()),
                without_tags: Some(without.into()),
                ..SearchQuery::default()
            }
            .into_params()
            .ok()
            .map(|params| (params.tags, params.without_tags))
        };
        assert_eq!(
            query("1,2\n\n7", "3, 4"),
            Some((vec![vec![1, 2], vec![7]], vec![3, 4]))
        );
        assert_eq!(query("", ""), Some((vec![], vec![])));
        assert_eq!(query("calm", ""), None);
        assert_eq!(query("", "1\n2"), None);
    }

    #[test]
    fn suggest_query_needs_a_field() {
        let query = |field: Option<&str>| SuggestQuery {
            field: field.map(Into::into),
            q: Some("  metal ".into()),
            artist_contains: Some(" ".into()),
            ..SuggestQuery::default()
        };
        let params = query(Some("album")).into_params().ok();
        assert_eq!(
            params.as_ref().map(|params| params.field),
            Some(SuggestField::Album)
        );
        assert_eq!(
            params.as_ref().map(|params| params.text.as_str()),
            Some("metal")
        );
        assert_eq!(
            params
                .as_ref()
                .and_then(|params| params.artist_contains.clone()),
            None
        );
        assert_eq!(
            params.map(|params| params.limit),
            Some(DEFAULT_SUGGEST_LIMIT)
        );
        assert!(query(Some("title")).into_params().is_err());
        assert!(query(None).into_params().is_err());
    }

    #[test]
    fn notes_are_parsed_in_the_asked_mode() {
        let query = |notes: &str, any_key: Option<&str>| SearchQuery {
            notes: Some(notes.into()),
            any_key: any_key.map(Into::into),
            ..SearchQuery::default()
        };
        let exact = query(" C E G ", None).into_params().ok();
        assert_eq!(
            exact
                .and_then(|params| params.notes)
                .map(|notes| notes.any_key),
            Some(false)
        );
        let any_key = query("CEG", Some("true")).into_params().ok();
        assert_eq!(
            any_key
                .and_then(|params| params.notes)
                .map(|notes| notes.any_key),
            Some(true)
        );
        let blank = query("  ", Some("true")).into_params().ok();
        assert_eq!(blank.map(|params| params.notes), Some(None));
        assert!(query("C", None).into_params().is_err());
        assert!(query("C X", None).into_params().is_err());
        assert!(query("CEG", Some("maybe")).into_params().is_err());
    }

    #[test]
    fn default_limit_applies() {
        let params = SearchQuery::default().into_params().unwrap_or_default();
        assert_eq!(params.limit, DEFAULT_LIMIT);
    }

    #[test]
    fn effort_and_easiest_first_parse() {
        let query = SearchQuery {
            effort: Some(" medium ".into()),
            sort: Some("easiest".into()),
            ..SearchQuery::default()
        };
        let params = query.into_params().unwrap_or_default();
        assert_eq!(params.max_effort, Some(EffortLevel::Medium));
        assert_eq!(params.sort, SortBy::Easiest);
        let very_hard = SearchQuery {
            effort: Some("very_hard".into()),
            ..SearchQuery::default()
        };
        assert_eq!(
            very_hard.into_params().map(|params| params.max_effort).ok(),
            Some(Some(EffortLevel::VeryHard))
        );
        let none = SearchQuery::default().into_params().unwrap_or_default();
        assert_eq!(none.max_effort, None);
        let bad = SearchQuery {
            effort: Some("insane".into()),
            ..SearchQuery::default()
        };
        assert!(bad.into_params().is_err());
    }
}

#[derive(Deserialize, Default)]
pub struct DuplicatesQuery {
    q: Option<String>,
    threshold: Option<f64>,
    offset: Option<usize>,
    limit: Option<usize>,
}

/// The similarity two notations of a song sharing no track need when the
/// request doesn't say (the folder scan's default).
const DEFAULT_SIMILARITY: f64 = 0.85;

/// `GET /api/duplicates/library?q=&threshold=&offset=&limit=`: the scores
/// of the whole library with the same notation as another, grouped by
/// song, and how the notations of a song relate.
pub async fn library_duplicates(
    State(state): State<AppState>,
    Query(query): Query<DuplicatesQuery>,
) -> Result<Json<LibraryDuplicates>, ApiError> {
    let query = DuplicateQuery {
        text: clean(query.q),
        threshold: query
            .threshold
            .filter(|threshold| threshold.is_finite())
            .unwrap_or(DEFAULT_SIMILARITY)
            .clamp(0.0, 1.0),
        offset: query.offset.unwrap_or(0),
        limit: query.limit.unwrap_or(DUPLICATES_DEFAULT_LIMIT),
    };
    Ok(Json(state.library.duplicates(query).await?))
}
