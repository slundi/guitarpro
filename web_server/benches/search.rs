//! Search speed per keystroke (Roadmap-web 17.1).
//!
//! Builds a synthetic library the size of a real one (179k files, 673k
//! tracks; MusicBrainz: 30k artists, 703k albums, 119k sure matches), then
//! types a few searches one character at a time, as Library › Search sends
//! them, plain, as ≡ Songs and grouped by artist, and the artist
//! suggestions. Each keystroke's time is the median of a few runs, against
//! the 150 ms target, with its slowest statement (the steps the server
//! logs, see `store::index::timing`).
//!
//! ```text
//! cargo bench -p web_server --bench search
//! ```
//!
//! Environment:
//! - `SEARCH_BENCH_DIR`: keep the synthetic databases there and reuse them
//!   on the next run (default: a temporary folder, built each time)
//! - `SEARCH_BENCH_FILES`: library size (default 179000)
//! - `SEARCH_BENCH_RUNS`: runs per keystroke (default 3; one when a run
//!   takes over a second)
//! - `SEARCH_BENCH_INDEX`, `SEARCH_BENCH_MUSICBRAINZ`, `SEARCH_BENCH_ROOT`:
//!   measure real databases instead: a copy of the index in the bench
//!   folder (the real one is never written), its text index built there on
//!   the first run (timed); root default `/`
//! - `SEARCH_BENCH_QUERIES`: the searches to type, comma separated
//! - `RUST_LOG`: also print the server's log lines (e.g.
//!   `web_server=info,web_server::store::index::timing=debug`)

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, params};
use tracing::field::{Field, Visit};
use tracing_subscriber::layer::{Context as LayerContext, Layer, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, fmt};

use web_server::store::index::search::{
    self, GroupBy, SearchParams, SuggestField, SuggestParams, album_group_key, artist_group_key,
    song_group_key,
};
use web_server::store::index::text::{NamesOf, file_name_text};
use web_server::store::index::{IndexError, LibraryIndex};
use web_server::store::musicbrainz::MusicBrainzDb;
use web_server::store::musicbrainz::keys::{artist_key, title_key};

/// What one keystroke should take at most.
const TARGET: Duration = Duration::from_millis(150);
/// The client's page size (`PAGE_SIZE` in `search.ts`).
const PAGE_SIZE: u32 = 50;

const REAL_FILES: usize = 179_000;
const TRACKS_PER_FILE: f64 = 3.76;
const MATCHED_SHARE: f64 = 0.665;
const MB_ARTISTS: usize = 30_000;
const MB_ALIASES: usize = 10_000;
const MB_ALBUMS: usize = 703_000;
/// Distinct artist names of the files without a match.
const UNMATCHED_ARTISTS: usize = 6_000;
/// One file in this many couldn't be read.
const FAILED_EVERY: usize = 100;

fn main() -> Result<()> {
    let steps = Steps::default();
    let log = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("off"));
    tracing_subscriber::registry()
        .with(steps.clone())
        .with(fmt::layer().with_filter(log))
        .init();

    let runs = env_number("SEARCH_BENCH_RUNS", 3).max(1);
    let (dir, _temporary) = bench_dir()?;
    let (conn, root, default_queries) = match std::env::var_os("SEARCH_BENCH_INDEX") {
        Some(index) => {
            let (conn, root) = real_databases(Path::new(&index), &dir)?;
            (conn, root, real_queries())
        }
        None => {
            let conn = synthetic_databases(&dir)?;
            let queries = synthetic_queries(&conn)?;
            (conn, PathBuf::from("/library"), queries)
        }
    };
    let queries = std::env::var("SEARCH_BENCH_QUERIES")
        .ok()
        .map(|list| {
            list.split(',')
                .map(|query| query.trim().to_owned())
                .filter(|query| !query.is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|list| !list.is_empty())
        .unwrap_or(default_queries);

    println!(
        "target: {} ms per keystroke, median of {runs} run(s) (1 past a second)\n",
        TARGET.as_millis()
    );
    let typed_texts = keystrokes(&queries);
    let favorites = HashSet::new();
    let mut report = Report::default();
    for (mode, params_of) in modes() {
        for typed in &typed_texts {
            let params = params_of(typed);
            let measure = measure(&steps, runs, || {
                search::search(&conn, &root, &params, &favorites).map(|_| ())
            })?;
            report.add(mode, typed, &measure);
        }
    }
    for typed in &typed_texts {
        let params = SuggestParams {
            field: SuggestField::Artist,
            text: typed.clone(),
            artist: None,
            artist_contains: None,
            artist_id: None,
            limit: search::DEFAULT_SUGGEST_LIMIT,
        };
        let measure = measure(&steps, runs, || {
            search::suggest(&conn, &root, &params).map(|_| ())
        })?;
        report.add("suggest", typed, &measure);
    }
    report.summary();
    Ok(())
}

/// A search mode and the request it sends for typed text.
type Mode = (&'static str, fn(&str) -> SearchParams);

fn modes() -> [Mode; 3] {
    fn plain(typed: &str) -> SearchParams {
        SearchParams {
            q: Some(typed.to_owned()),
            limit: PAGE_SIZE,
            ..SearchParams::default()
        }
    }
    fn songs(typed: &str) -> SearchParams {
        SearchParams {
            songs: true,
            ..plain(typed)
        }
    }
    fn grouped(typed: &str) -> SearchParams {
        SearchParams {
            group: Some(GroupBy::Artist),
            ..plain(typed)
        }
    }
    [("plain", plain), ("songs", songs), ("grouped", grouped)]
}

/// What a search sends while each query is typed: each longer prefix (one
/// ending in a space is the same search as the one before), each once.
fn keystrokes(queries: &[String]) -> Vec<String> {
    let mut sent: Vec<String> = Vec::new();
    for query in queries {
        let mut typed = String::new();
        for character in query.chars() {
            typed.push(character);
            if !character.is_whitespace() && !sent.contains(&typed) {
                sent.push(typed.clone());
            }
        }
    }
    sent
}

/// A run past this is slow whatever the others give: it isn't run again.
const ONE_RUN_ENOUGH: Duration = Duration::from_secs(1);

/// The timed statements of a request, as the server logs them.
#[derive(Clone, Default)]
struct Steps(Arc<Mutex<Vec<(String, f64)>>>);

impl Steps {
    fn take(&self) -> Vec<(String, f64)> {
        self.0
            .lock()
            .map(|mut steps| std::mem::take(&mut *steps))
            .unwrap_or_default()
    }
}

#[derive(Default)]
struct StepFields {
    step: Option<String>,
    ms: Option<f64>,
}

impl Visit for StepFields {
    fn record_f64(&mut self, field: &Field, value: f64) {
        if field.name() == "ms" {
            self.ms = Some(value);
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "step" {
            self.step = Some(value.to_owned());
        }
    }

    fn record_debug(&mut self, _field: &Field, _value: &dyn std::fmt::Debug) {}
}

impl<S: tracing::Subscriber> Layer<S> for Steps {
    fn on_event(&self, event: &tracing::Event<'_>, _context: LayerContext<'_, S>) {
        let mut fields = StepFields::default();
        event.record(&mut fields);
        if let (Some(step), Some(ms), Ok(mut steps)) = (fields.step, fields.ms, self.0.lock()) {
            steps.push((step, ms));
        }
    }
}

/// A keystroke's median time and the slowest statement of that run.
struct Measure {
    median: Duration,
    slowest: Option<(String, f64)>,
}

fn measure(
    steps: &Steps,
    runs: usize,
    mut request: impl FnMut() -> Result<(), IndexError>,
) -> Result<Measure> {
    let mut timings: Vec<(Duration, Option<(String, f64)>)> = Vec::with_capacity(runs);
    for _ in 0..runs {
        steps.take();
        let start = Instant::now();
        request().context("search failed")?;
        let elapsed = start.elapsed();
        let slowest = steps
            .take()
            .into_iter()
            .max_by(|left, right| left.1.total_cmp(&right.1));
        timings.push((elapsed, slowest));
        if elapsed > ONE_RUN_ENOUGH {
            break;
        }
    }
    timings.sort_by_key(|(elapsed, _)| *elapsed);
    let (median, slowest) = timings.swap_remove(timings.len() / 2);
    Ok(Measure { median, slowest })
}

#[derive(Default)]
struct Report {
    measures: Vec<(&'static str, String, Duration)>,
}

impl Report {
    fn add(&mut self, mode: &'static str, typed: &str, measure: &Measure) {
        let millis = measure.median.as_secs_f64() * 1000.0;
        let verdict = if measure.median > TARGET {
            "SLOW"
        } else {
            "ok"
        };
        let slowest = measure
            .slowest
            .as_ref()
            .map(|(step, ms)| format!("  slowest: {step} {ms:.1} ms"))
            .unwrap_or_default();
        println!(
            "{mode:<8} {:<28} {millis:>9.1} ms  {verdict:<4}{slowest}",
            format!("{typed:?}")
        );
        self.measures.push((mode, typed.to_owned(), measure.median));
    }

    fn summary(&self) {
        println!();
        let modes: Vec<&str> = {
            let mut seen = Vec::new();
            for (mode, _, _) in &self.measures {
                if !seen.contains(mode) {
                    seen.push(*mode);
                }
            }
            seen
        };
        for mode in modes {
            let mut times: Vec<Duration> = self
                .measures
                .iter()
                .filter(|(of, _, _)| *of == mode)
                .map(|(_, _, time)| *time)
                .collect();
            times.sort();
            let slow = times.iter().filter(|time| **time > TARGET).count();
            let median = times.get(times.len() / 2).copied().unwrap_or_default();
            let worst = self
                .measures
                .iter()
                .filter(|(of, _, _)| *of == mode)
                .max_by_key(|(_, _, time)| *time);
            let worst = worst
                .map(|(_, typed, time)| {
                    format!("{:.1} ms ({typed:?})", time.as_secs_f64() * 1000.0)
                })
                .unwrap_or_default();
            println!(
                "{mode:<8} {} keystrokes, {slow} over {} ms; median {:.1} ms; worst {worst}",
                times.len(),
                TARGET.as_millis(),
                median.as_secs_f64() * 1000.0,
            );
        }
    }
}

fn env_number(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(default)
}

/// A copy of the real index in `dir` (the real one is never written),
/// opened as the server opens it: on the first run its text index is built
/// in place (timed), MusicBrainz attached.
fn real_databases(index: &Path, dir: &Path) -> Result<(Connection, PathBuf)> {
    let copy = dir.join("real-index.db");
    if copy.exists() {
        println!("reusing the copy of the real index {}", copy.display());
    } else {
        let start = Instant::now();
        std::fs::copy(index, &copy).with_context(|| format!("copying {}", index.display()))?;
        println!(
            "copied {} in {:.1} s",
            index.display(),
            start.elapsed().as_secs_f64()
        );
    }
    let musicbrainz = std::env::var_os("SEARCH_BENCH_MUSICBRAINZ").map(PathBuf::from);
    let start = Instant::now();
    let library = LibraryIndex::open_with_musicbrainz(&copy, musicbrainz.as_deref())?;
    println!(
        "opened (text index built in place if missing) in {:.1} s",
        start.elapsed().as_secs_f64()
    );
    check_names(&library)?;
    let root =
        std::env::var_os("SEARCH_BENCH_ROOT").map_or_else(|| PathBuf::from("/"), PathBuf::from);
    let conn = library.connect()?;
    let files: i64 = conn.query_row("SELECT count(*) FROM files", [], |row| row.get(0))?;
    println!("real index: {files} files, root {}", root.display());
    Ok((conn, root))
}

/// The startup check of the names ([`LibraryIndex::refresh_names`] of
/// every file), timed: how many rows it wrote.
fn check_names(library: &LibraryIndex) -> Result<()> {
    let start = Instant::now();
    let changed = library.refresh_names(NamesOf::All)?;
    println!(
        "names checked in {:.1} s ({changed} rows written)",
        start.elapsed().as_secs_f64()
    );
    Ok(())
}

fn real_queries() -> Vec<String> {
    ["metallica", "master of puppets", "love", "the", "qzxw"]
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// Where the bench keeps its databases: `SEARCH_BENCH_DIR`, else a
/// temporary folder (kept until the end).
fn bench_dir() -> Result<(PathBuf, Option<tempfile::TempDir>)> {
    Ok(match std::env::var_os("SEARCH_BENCH_DIR") {
        Some(dir) => {
            std::fs::create_dir_all(&dir)?;
            (PathBuf::from(dir), None)
        }
        None => {
            let temporary = tempfile::tempdir()?;
            (temporary.path().to_path_buf(), Some(temporary))
        }
    })
}

/// The synthetic databases in `dir` (built, or reused), connected as a
/// search connects.
fn synthetic_databases(dir: &Path) -> Result<Connection> {
    let index_path = dir.join("index.db");
    let musicbrainz_path = dir.join("musicbrainz.db");
    let files = env_number("SEARCH_BENCH_FILES", REAL_FILES);
    if index_path.exists() && musicbrainz_path.exists() {
        println!("reusing the synthetic library in {}", dir.display());
    } else {
        for path in [&index_path, &musicbrainz_path] {
            if path.exists() {
                std::fs::remove_file(path)?;
            }
        }
        let start = Instant::now();
        build(&index_path, &musicbrainz_path, files)?;
        println!(
            "built a synthetic library in {:.1} s ({})",
            start.elapsed().as_secs_f64(),
            dir.display()
        );
    }
    let musicbrainz = MusicBrainzDb::open(&musicbrainz_path)?;
    let start = Instant::now();
    let index = LibraryIndex::open_with_musicbrainz(&index_path, Some(musicbrainz.db_path()))?;
    println!(
        "opened (text index built in place if missing) in {:.1} s",
        start.elapsed().as_secs_f64()
    );
    // Built: every name to write (as after a dump import); then as at
    // startup, nothing changed.
    check_names(&index)?;
    check_names(&index)?;
    let conn = index.connect()?;
    let count = |table: &str| -> Result<i64> {
        Ok(
            conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })?,
        )
    };
    println!(
        "{} files, {} tracks; MusicBrainz {} artists, {} albums, {} matches",
        count("files")?,
        count("tracks")?,
        count("mb.mb_artist")?,
        count("mb.mb_album")?,
        count("mb.file_match")?,
    );
    Ok(conn)
}

/// Searches to type on the synthetic library: the most matched artist's
/// name, the most used title word, two words of that artist's most used
/// album, and a word nothing has.
fn synthetic_queries(conn: &Connection) -> Result<Vec<String>> {
    let artist: String = conn.query_row(
        "SELECT ma.name FROM mb.file_match fm JOIN mb.mb_artist ma ON ma.mbid = fm.artist_mbid
         GROUP BY ma.mbid ORDER BY count(*) DESC LIMIT 1",
        [],
        |row| row.get(0),
    )?;
    let album: String = conn.query_row(
        "SELECT mal.title FROM mb.file_match fm
         JOIN mb.mb_album mal ON mal.mbid = fm.album_mbid
         JOIN mb.mb_artist ma ON ma.mbid = fm.artist_mbid
         WHERE ma.name = ?1 AND instr(mal.title, ' ') > 0
         GROUP BY mal.mbid ORDER BY count(*) DESC LIMIT 1",
        [&artist],
        |row| row.get(0),
    )?;
    let two_words = album
        .split_whitespace()
        .take(2)
        .collect::<Vec<_>>()
        .join(" ");
    Ok(vec![
        artist.to_lowercase(),
        COMMON_WORDS[0].to_owned(),
        two_words.to_lowercase(),
        "qzxw".to_owned(),
    ])
}

/// Words of titles and names, the most used first.
const COMMON_WORDS: &[&str] = &[
    "love", "the", "night", "heart", "blues", "time", "song", "black", "fire", "dream", "rock",
    "life", "world", "dance", "rain", "home", "light", "road", "soul", "blue", "man", "girl",
    "day", "sky", "star", "king", "moon", "city", "wild", "free", "gold", "angel", "devil",
    "river", "summer", "winter", "master", "shadow", "storm", "ghost", "iron", "stone", "red",
    "sweet", "lost", "forever", "highway", "thunder", "paradise", "machine", "electric",
];

const ONSETS: &[&str] = &[
    "b", "c", "d", "f", "g", "h", "j", "k", "l", "m", "n", "p", "r", "s", "t", "v", "w", "z", "br",
    "cr", "dr", "gr", "st", "tr", "ch", "sh",
];
const VOWELS: &[&str] = &["a", "e", "i", "o", "u", "ai", "ea", "ou", "y"];
/// Made-up words after the common ones.
const MADE_UP_WORDS: usize = 8_000;

/// A seeded xorshift: the same library on every run.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        let mut state = self.0;
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        self.0 = state;
        state
    }

    fn below(&mut self, bound: usize) -> usize {
        usize::try_from(self.next() % u64::try_from(bound.max(1)).unwrap_or(1)).unwrap_or(0)
    }

    /// `low` plus a number below `count` (an SQL integer).
    fn between(&mut self, low: i64, count: usize) -> i64 {
        low + i64::try_from(self.below(count)).unwrap_or(0)
    }

    fn unit(&mut self) -> f64 {
        // 53 random bits as a fraction.
        (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }

    /// An index below `bound`, the first ones much more often (a few
    /// popular artists, words, albums).
    fn skewed(&mut self, bound: usize) -> usize {
        let index = (bound as f64 * self.unit().powi(3)) as usize;
        index.min(bound.saturating_sub(1))
    }

    fn chance(&mut self, share: f64) -> bool {
        self.unit() < share
    }
}

struct Vocabulary(Vec<String>);

impl Vocabulary {
    fn new(random: &mut Random) -> Self {
        let mut words: Vec<String> = COMMON_WORDS.iter().map(|word| (*word).to_owned()).collect();
        for _ in 0..MADE_UP_WORDS {
            let syllables = 2 + random.below(2);
            let mut word = String::new();
            for _ in 0..syllables {
                word.push_str(ONSETS[random.below(ONSETS.len())]);
                word.push_str(VOWELS[random.below(VOWELS.len())]);
            }
            words.push(word);
        }
        Self(words)
    }

    /// `min..=max` words, capitalized.
    fn phrase(&self, random: &mut Random, min: usize, max: usize) -> String {
        let count = min + random.below(max - min + 1);
        (0..count)
            .map(|_| capitalized(&self.0[random.skewed(self.0.len())]))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn capitalized(word: &str) -> String {
    let mut characters = word.chars();
    characters
        .next()
        .map(|first| first.to_uppercase().chain(characters).collect())
        .unwrap_or_default()
}

/// A track template: name, General MIDI instrument, family, strings.
const TRACKS: &[(&str, &str, &str, i64)] = &[
    ("Lead Guitar", "Distortion Guitar", "Guitar", 6),
    ("Rhythm Guitar", "Overdriven Guitar", "Guitar", 6),
    ("Bass", "Electric Bass (finger)", "Bass", 4),
    ("Drums", "Drums", "Drums", 0),
    ("Vocals", "Voice Oohs", "Vocals", 0),
    ("Piano", "Acoustic Grand Piano", "Keys", 0),
    ("Acoustic Guitar", "Acoustic Guitar (steel)", "Guitar", 6),
    ("Strings", "String Ensemble 1", "Strings", 0),
];

const COUNTRIES: &[&str] = &["US", "GB", "FR", "DE", "SE", "CA", "JP", "BR"];
const GENRES: &[&str] = &[
    "[\"rock\"]",
    "[\"metal\", \"heavy metal\"]",
    "[\"pop\"]",
    "[\"blues\"]",
    "[\"jazz\"]",
    "[]",
];

struct MbAlbum {
    artist: usize,
    title: String,
}

/// Fill both databases.
fn build(index_path: &Path, musicbrainz_path: &Path, files: usize) -> Result<()> {
    if files == 0 {
        bail!("SEARCH_BENCH_FILES must be above 0");
    }
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    let vocabulary = Vocabulary::new(&mut random);

    // MusicBrainz.
    drop(MusicBrainzDb::open(musicbrainz_path)?);
    let mut mb = Connection::open(musicbrainz_path)?;
    mb.execute_batch("PRAGMA synchronous = OFF;")?;
    let transaction = mb.transaction()?;
    let mut artist_names = Vec::with_capacity(MB_ARTISTS);
    {
        let mut insert = transaction.prepare(
            "INSERT INTO mb_artist (mbid, name, name_key, type, country, genres, source,
                                    fetched_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'dump', 0)",
        )?;
        for index in 0..MB_ARTISTS {
            let mut name = vocabulary.phrase(&mut random, 1, 3);
            if random.chance(0.1) {
                name = format!("The {name}");
            }
            let kind = if random.chance(0.6) {
                "Group"
            } else {
                "Person"
            };
            insert.execute(params![
                format!("a{index:06}"),
                name,
                artist_key(&name),
                kind,
                COUNTRIES[random.below(COUNTRIES.len())],
                GENRES[random.below(GENRES.len())],
            ])?;
            artist_names.push(name);
        }
        let mut alias = transaction.prepare(
            "INSERT OR IGNORE INTO mb_artist_alias (artist_mbid, alias_key) VALUES (?1, ?2)",
        )?;
        for _ in 0..MB_ALIASES {
            let artist = random.below(MB_ARTISTS);
            alias.execute(params![
                format!("a{artist:06}"),
                artist_key(&vocabulary.phrase(&mut random, 1, 2))
            ])?;
        }
    }
    let mut albums = Vec::with_capacity(MB_ALBUMS);
    {
        let mut insert = transaction.prepare(
            "INSERT INTO mb_album (mbid, artist_mbid, title, title_key, primary_type, year,
                                   genres, source, fetched_at)
             VALUES (?1, ?2, ?3, ?4, 'Album', ?5, ?6, 'dump', 0)",
        )?;
        for index in 0..MB_ALBUMS {
            let artist = random.skewed(MB_ARTISTS);
            let title = vocabulary.phrase(&mut random, 1, 4);
            insert.execute(params![
                format!("r{index:07}"),
                format!("a{artist:06}"),
                title,
                title_key(&title),
                random.between(1960, 64),
                GENRES[random.below(GENRES.len())],
            ])?;
            albums.push(MbAlbum { artist, title });
        }
    }
    transaction.commit()?;

    // The library and its matches.
    drop(LibraryIndex::open(index_path)?);
    let mut index = Connection::open(index_path)?;
    index.execute_batch("PRAGMA synchronous = OFF;")?;
    let unmatched_artists: Vec<String> = (0..UNMATCHED_ARTISTS)
        .map(|_| vocabulary.phrase(&mut random, 1, 3))
        .collect();
    let library = index.transaction()?;
    let music = mb.transaction()?;
    {
        let mut insert_file = library.prepare(
            "INSERT INTO files (id, path, size, mtime, title, artist, album, author, tempo,
                                measure_count, year, artist_key, album_key, song_key, format,
                                indexed_at, error)
             VALUES (?1, ?2, ?3, 0, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, 0, ?15)",
        )?;
        let mut insert_track = library.prepare(
            "INSERT INTO tracks (file_id, idx, name, instrument, family, tuning_name,
                                 string_count, capo, is_percussion, has_tab, has_lyrics,
                                 has_chords, fill_ratio, strings_used, pitch_low, pitch_high)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8, ?9, ?10, 0, ?11, ?12, ?13, ?14)",
        )?;
        let mut insert_text = library.prepare(
            "INSERT INTO files_text (rowid, title, artist, album, author, tracks, file_name)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        let mut insert_song = music.prepare(
            "INSERT INTO mb_song (mbid, artist_mbid, title, title_key, length_ms, year,
                                  album_mbid, source, fetched_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'dump', 0)",
        )?;
        let mut insert_match = music.prepare(
            "INSERT INTO file_match (path, artist_mbid, album_mbid, song_mbid, confidence,
                                     chosen_by, matched_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'auto', 0)",
        )?;
        let formats = ["gp5", "gp4", "gp", "gpx", "gp3", "mscz"];
        let tracks_extra = TRACKS_PER_FILE - 1.0;
        for index in 0..files {
            let id = i64::try_from(index + 1)?;
            let title = vocabulary.phrase(&mut random, 1, 4);
            let matched = random.chance(MATCHED_SHARE);
            let (artist, album, album_index) = if matched {
                let album_index = random.skewed(MB_ALBUMS);
                let album = &albums[album_index];
                (
                    artist_names[album.artist].clone(),
                    Some(album.title.clone()),
                    Some(album_index),
                )
            } else {
                let album = random
                    .chance(0.7)
                    .then(|| vocabulary.phrase(&mut random, 1, 3));
                (
                    unmatched_artists[random.skewed(UNMATCHED_ARTISTS)].clone(),
                    album,
                    None,
                )
            };
            let format = formats[random.below(formats.len())];
            let letter = artist.chars().next().unwrap_or('_');
            let path = format!("/library/{letter}/{artist}/{title} {index}.{format}");
            let failed = index % FAILED_EVERY == 0;
            let author = random.chance(0.5).then(|| artist.clone());
            insert_file.execute(params![
                id,
                path,
                random.between(20_000, 200_000),
                if failed { String::new() } else { title.clone() },
                (!failed).then(|| artist.clone()),
                if failed { None } else { album.clone() },
                if failed { None } else { author.clone() },
                (!failed).then(|| random.between(60, 140) as f64),
                (!failed).then(|| random.between(20, 200)),
                (!failed && random.chance(0.4)).then(|| random.between(1960, 64)),
                (!failed).then(|| artist_group_key(&artist)).flatten(),
                if failed {
                    None
                } else {
                    album.as_deref().and_then(album_group_key)
                },
                (!failed).then(|| song_group_key(&title)).flatten(),
                format,
                failed.then_some("unreadable"),
            ])?;
            if failed {
                continue;
            }
            // 1 + about 2.76 more tracks.
            let count = 1 + (0..4).filter(|_| random.chance(tracks_extra / 4.0)).count();
            let mut track_text = Vec::with_capacity(count);
            for track_index in 0..count {
                let (name, instrument, family, strings) = TRACKS[random.below(TRACKS.len())];
                let percussion = family == "Drums";
                let tab = strings > 0;
                insert_track.execute(params![
                    id,
                    i64::try_from(track_index)?,
                    name,
                    instrument,
                    family,
                    tab.then_some("Standard"),
                    strings,
                    percussion,
                    tab,
                    family == "Vocals",
                    random.unit(),
                    tab.then_some(strings),
                    (!percussion).then_some(40),
                    (!percussion).then_some(84),
                ])?;
                track_text.push(format!("{name} {instrument}"));
            }
            insert_text.execute(params![
                id,
                title,
                artist,
                album.as_deref().unwrap_or(""),
                author.as_deref().unwrap_or(""),
                track_text.join(" \n "),
                file_name_text(&path, &title),
            ])?;
            if let Some(album_index) = album_index {
                let album = &albums[album_index];
                let song_mbid = format!("s{index:07}");
                insert_song.execute(params![
                    song_mbid,
                    format!("a{:06}", album.artist),
                    title,
                    title_key(&title),
                    random.between(120_000, 300_000),
                    random.between(1960, 64),
                    format!("r{album_index:07}"),
                ])?;
                insert_match.execute(params![
                    path,
                    format!("a{:06}", album.artist),
                    format!("r{album_index:07}"),
                    song_mbid,
                    // Some unsure matches, which search leaves out.
                    if random.chance(0.05) { 40 } else { 90 },
                ])?;
            }
        }
    }
    library.commit()?;
    music.commit()?;
    Ok(())
}
