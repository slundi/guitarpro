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
use crate::store::index::effort::EffortLevel;
use crate::store::userdata::artists::ArtistId;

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
    /// Consecutive notes ("C E G", "F# A C#", "Bb D F").
    notes: Option<String>,
    /// `true`: `notes` in any key (the interval pattern).
    any_key: Option<String>,
    /// `artist`, `album` (artist then album) or `year`; empty for none.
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
        Some(other) => Err(ApiError::bad_request(
            "Invalid group",
            format!("expected artist, album or year, got '{other}'"),
        )),
    }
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
        Some(other) => Err(ApiError::bad_request(
            "Invalid sort",
            format!(
                "expected title, most_versions, fewest_versions, easiest or added, got '{other}'"
            ),
        )),
    }
}

impl SearchQuery {
    fn into_params(self) -> Result<SearchParams, ApiError> {
        let any_key = parse_flag("any_key", self.any_key)?.unwrap_or(false);
        let notes = clean(self.notes)
            .map(|notes| NotePattern::parse(&notes, any_key))
            .transpose()
            .map_err(|err| ApiError::bad_request("Invalid notes", err.to_string()))?;
        Ok(SearchParams {
            notes,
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
