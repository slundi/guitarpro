//! Searching by a passage (Roadmap-web 20.5): the tracks sharing the
//! longest run of consecutive melody notes with it, starting anywhere in
//! it. The melodies are the 10.4 ones (`melody.rs`); a passage is a few
//! melody lines (one per voice), from a score's selected bars or typed.
//!
//! A run of at least `shortest` notes holds one of the passage's
//! `shortest`-note pieces ("seeds"): every melody line is scanned for them
//! at once (Aho-Corasick), then each seed found grows both ways as long as
//! the notes agree. In any key, intervals are compared: a run of `n` notes
//! is `n − 1` intervals.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use aho_corasick::AhoCorasick;
use rusqlite::{Connection, params};
use thiserror::Error;

use super::IndexError;
use super::bars::{BarSearch, bar_hits};
use super::melody::{BarMark, SEPARATOR, bar_at, bar_marks_from_blob, letter};

/// Bounds of the shortest run counted (notes): fewer finds thousands.
pub const MIN_RUN_NOTES: u8 = 3;
pub const MAX_RUN_NOTES: u8 = 32;
pub const DEFAULT_MIN_RUN: u8 = 6;
/// The most notes of a passage, all its voices.
pub const MAX_PASSAGE_NOTES: usize = 2048;

#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum PassageError {
    #[error("'{0}' isn't a pitch letter (a to l) or a voice end (|)")]
    Unknown(char),
    #[error("at most {MAX_PASSAGE_NOTES} notes")]
    TooMany,
    #[error("a voice of at least 2 notes is needed")]
    TooFew,
    #[error("'{0}' isn't a bar (8 + 2 hex digits)")]
    BadBar(String),
    #[error("at most {} bars", super::bars::MAX_PASSAGE_BARS)]
    TooManyBars,
    #[error("a bar with a note is needed")]
    NoNotes,
}

/// Where a passage comes from: those bars of that track aren't a hit; the
/// rest of its file is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SourceBars {
    pub path: String,
    pub track: u8,
    /// 0-based measure indexes, `first_bar <= last_bar`.
    pub first_bar: u16,
    pub last_bar: u16,
}

/// What a passage search looks for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RunSearch {
    /// The pitch classes (0 = C … 11 = B) of each melody line, each of 2
    /// notes or more.
    lines: Vec<Vec<u8>>,
    /// Intervals compared: the same run in any key.
    pub any_key: bool,
    /// The fewest notes in a row a hit shares ([`Self::shortest`]).
    pub min_run: u8,
    pub source: Option<SourceBars>,
}

impl RunSearch {
    /// A search for `lines` (pitch classes, any value read mod 12); lines
    /// of fewer than 2 notes are dropped; `min_run` kept in its bounds.
    pub fn new(
        lines: Vec<Vec<u8>>,
        any_key: bool,
        min_run: u8,
        source: Option<SourceBars>,
    ) -> Result<Self, PassageError> {
        if lines.iter().map(Vec::len).sum::<usize>() > MAX_PASSAGE_NOTES {
            return Err(PassageError::TooMany);
        }
        let lines: Vec<Vec<u8>> = lines
            .into_iter()
            .filter(|line| line.len() >= 2)
            .map(|line| line.into_iter().map(|note| note % 12).collect())
            .collect();
        if lines.is_empty() {
            return Err(PassageError::TooFew);
        }
        Ok(Self {
            lines,
            any_key,
            min_run: min_run.clamp(MIN_RUN_NOTES, MAX_RUN_NOTES),
            source,
        })
    }

    /// The lines of a stored-form passage: pitch letters (`a` = C … `l` =
    /// B), `|` between voices.
    pub fn parse_lines(text: &str) -> Result<Vec<Vec<u8>>, PassageError> {
        let mut lines = vec![Vec::new()];
        for symbol in text.chars() {
            match symbol {
                SEPARATOR => lines.push(Vec::new()),
                'a'..='l' => {
                    let pitch = u8::try_from(u32::from(symbol) - u32::from('a')).unwrap_or(0);
                    if let Some(line) = lines.last_mut() {
                        line.push(pitch);
                    }
                }
                other => return Err(PassageError::Unknown(other)),
            }
        }
        lines.retain(|line| !line.is_empty());
        Ok(lines)
    }

    pub fn lines(&self) -> &[Vec<u8>] {
        &self.lines
    }

    /// The shortest run counted, in notes: `min_run`, or every note of the
    /// longest line when none has that many.
    pub fn shortest(&self) -> usize {
        let longest = self.lines.iter().map(Vec::len).max().unwrap_or(0);
        usize::from(self.min_run).min(longest)
    }

    /// The `tracks` column searched.
    pub fn column(&self) -> &'static str {
        if self.any_key {
            "melody_intervals"
        } else {
            "melody_pitches"
        }
    }

    /// Letters per note before the first compared one: an interval
    /// stands for the note it leads to.
    fn lead(&self) -> usize {
        usize::from(self.any_key)
    }

    /// Each line as its column writes it (one letter fewer in any key).
    fn needles(&self) -> Vec<Vec<u8>> {
        self.lines
            .iter()
            .map(|line| {
                let letters: String = if self.any_key {
                    line.windows(2)
                        .map(|pair| letter(pair[1] + 12 - pair[0]))
                        .collect()
                } else {
                    line.iter().map(|note| letter(*note)).collect()
                };
                letters.into_bytes()
            })
            .collect()
    }
}

/// A passage search: by melody, or by exact bars.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PassageSearch {
    Melody(RunSearch),
    Bars(BarSearch),
}

impl PassageSearch {
    /// The tracks (of `family` only, when given) sharing a run with the
    /// passage, each with its longest, in file and track order.
    pub fn hits(&self, conn: &Connection, family: Option<&str>) -> Result<Vec<RunHit>, IndexError> {
        match self {
            Self::Melody(search) => run_hits(conn, search, family),
            Self::Bars(search) => bar_hits(conn, search, family),
        }
    }
}

/// A track sharing a run with the passage: its longest one (the first of
/// those as long).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunHit {
    pub file_id: i64,
    pub track: u8,
    /// The bars (0-based) of the run's first and last notes.
    pub first_bar: u16,
    pub last_bar: u16,
    /// Notes in the run, and in the passage's line it's from (by exact
    /// bars: bars in the run, and selected).
    pub run: u16,
    pub of: u16,
}

/// A run in a melody text: where its first compared letter is, how many
/// letters, and the passage line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Run {
    start: usize,
    letters: usize,
    line: usize,
}

/// The passage's seeds, found at once in a text.
struct Seeds {
    matcher: AhoCorasick,
    /// Per seed (pattern id): where it starts in which needle.
    places: Vec<Vec<(usize, usize)>>,
    needles: Vec<Vec<u8>>,
}

impl Seeds {
    fn new(search: &RunSearch) -> Result<Option<Self>, IndexError> {
        let needles = search.needles();
        let seed = search.shortest() - search.lead();
        if seed == 0 {
            return Ok(None);
        }
        let mut ids: HashMap<&[u8], usize> = HashMap::new();
        let mut places: Vec<Vec<(usize, usize)>> = Vec::new();
        for (line, needle) in needles.iter().enumerate() {
            for (start, piece) in needle.windows(seed).enumerate() {
                let id = *ids.entry(piece).or_insert_with(|| {
                    places.push(Vec::new());
                    places.len() - 1
                });
                places[id].push((line, start));
            }
        }
        if places.is_empty() {
            return Ok(None);
        }
        let mut patterns: Vec<(&[u8], usize)> = ids.into_iter().collect();
        patterns.sort_unstable_by_key(|(_, id)| *id);
        let matcher = AhoCorasick::new(patterns.iter().map(|(piece, _)| *piece))?;
        let needles = needles.clone();
        Ok(Some(Self {
            matcher,
            places,
            needles,
        }))
    }

    /// Every maximal run `text` shares with a needle, longest first (then
    /// in text order).
    fn runs(&self, text: &[u8]) -> Vec<Run> {
        let mut found: HashSet<Run> = HashSet::new();
        for hit in self.matcher.find_overlapping_iter(text) {
            for &(line, place) in &self.places[hit.pattern().as_usize()] {
                let needle = &self.needles[line];
                let (mut before, mut after) = (0, hit.end() - hit.start());
                while before < hit.start()
                    && before < place
                    && text[hit.start() - before - 1] == needle[place - before - 1]
                {
                    before += 1;
                }
                while hit.start() + after < text.len()
                    && place + after < needle.len()
                    && text[hit.start() + after] == needle[place + after]
                {
                    after += 1;
                }
                found.insert(Run {
                    start: hit.start() - before,
                    letters: before + after,
                    line,
                });
            }
        }
        let mut runs: Vec<Run> = found.into_iter().collect();
        runs.sort_unstable_by_key(|run| (std::cmp::Reverse(run.letters), run.start, run.line));
        runs
    }
}

/// The bars of a run's first and last notes.
fn run_bars(run: Run, lead: usize, marks: &[BarMark]) -> Option<(u16, u16)> {
    let first_note = run.start.checked_sub(lead)?;
    let last_note = run.start + run.letters - 1;
    Some((bar_at(marks, first_note)?, bar_at(marks, last_note)?))
}

/// The tracks (of `family` only, when given) sharing a run of at least
/// [`RunSearch::shortest`] notes with the passage, each with its longest,
/// in file and track order; the passage's own bars left out.
pub fn run_hits(
    conn: &Connection,
    search: &RunSearch,
    family: Option<&str>,
) -> Result<Vec<RunHit>, IndexError> {
    let Some(seeds) = Seeds::new(search)? else {
        return Ok(Vec::new());
    };
    let lead = search.lead();
    // The source's file and track, and its bars.
    let source = match &search.source {
        Some(source) => {
            let id: Option<i64> = conn
                .query_row(
                    "SELECT id FROM files WHERE path = ?1",
                    [&source.path],
                    |row| row.get(0),
                )
                .map(Some)
                .or_else(|err| match err {
                    rusqlite::Error::QueryReturnedNoRows => Ok(None),
                    other => Err(other),
                })?;
            id.map(|id| (id, source.track, source.first_bar, source.last_bar))
        }
        None => None,
    };
    let column = search.column();
    // The column is one of two constants, never user text.
    let mut statement = conn.prepare(&format!(
        "SELECT file_id, idx, {column}, melody_bars FROM tracks
         WHERE {column} IS NOT NULL AND (?1 IS NULL OR family = ?1)"
    ))?;
    let mut rows = statement.query(params![family])?;
    let mut hits = Vec::new();
    while let Some(row) = rows.next()? {
        let text = row.get_ref(2)?.as_bytes().map_err(rusqlite::Error::from)?;
        let runs = seeds.runs(text);
        if runs.is_empty() {
            continue;
        }
        let file_id: i64 = row.get(0)?;
        let track: u8 = row.get(1)?;
        let marks = bar_marks_from_blob(
            row.get_ref(3)?
                .as_blob_or_null()
                .map_err(rusqlite::Error::from)?
                .unwrap_or_default(),
        );
        let own =
            source.filter(|(id, source_track, _, _)| *id == file_id && *source_track == track);
        let best = runs.into_iter().find_map(|run| {
            let (first_bar, last_bar) = run_bars(run, lead, &marks)?;
            if let Some((_, _, first, last)) = own
                && first_bar <= last
                && last_bar >= first
            {
                return None;
            }
            Some((run, first_bar, last_bar))
        });
        if let Some((run, first_bar, last_bar)) = best {
            let notes = run.letters + lead;
            hits.push(RunHit {
                file_id,
                track,
                first_bar,
                last_bar,
                run: u16::try_from(notes).unwrap_or(u16::MAX),
                of: u16::try_from(search.lines[run.line].len()).unwrap_or(u16::MAX),
            });
        }
    }
    hits.sort_unstable_by_key(|hit| (hit.file_id, hit.track));
    Ok(hits)
}

/// What the files are now: a search is found again only while it holds.
fn files_signature(conn: &Connection) -> Result<[i64; 3], IndexError> {
    Ok(conn.query_row(
        "SELECT count(*), coalesce(max(indexed_at), 0), CAST(total(id) AS INTEGER) FROM files",
        [],
        |row| Ok([row.get(0)?, row.get(1)?, row.get(2)?]),
    )?)
}

type CacheKey = (PassageSearch, Option<String>, [i64; 3]);

/// The last passage search's hits: its pages, other filters and sorts
/// don't scan every melody again (a second or so on a big library).
#[derive(Debug, Default)]
pub struct RunCache {
    last: Mutex<Option<(CacheKey, Arc<Vec<RunHit>>)>>,
}

impl RunCache {
    /// [`PassageSearch::hits`], the last ones again when nothing changed.
    pub fn hits(
        &self,
        conn: &Connection,
        search: &PassageSearch,
        family: Option<&str>,
    ) -> Result<Arc<Vec<RunHit>>, IndexError> {
        let key = (
            search.clone(),
            family.map(str::to_owned),
            files_signature(conn)?,
        );
        {
            let last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some((last_key, hits)) = last.as_ref()
                && *last_key == key
            {
                return Ok(Arc::clone(hits));
            }
        }
        let hits = Arc::new(search.hits(conn, family)?);
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = Some((key, Arc::clone(&hits)));
        Ok(hits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn search(lines: Vec<Vec<u8>>, any_key: bool, min_run: u8) -> RunSearch {
        RunSearch::new(lines, any_key, min_run, None).unwrap_or_else(|err| panic!("{err}"))
    }

    fn runs(search: &RunSearch, text: &str) -> Vec<(usize, usize, usize)> {
        Seeds::new(search)
            .unwrap_or_else(|err| panic!("{err}"))
            .map(|seeds| seeds.runs(text.as_bytes()))
            .unwrap_or_default()
            .into_iter()
            .map(|run| (run.start, run.letters, run.line))
            .collect()
    }

    #[test]
    fn a_passage_reads_one_line_per_voice() {
        assert_eq!(
            RunSearch::parse_lines("aeh|cf"),
            Ok(vec![vec![0, 4, 7], vec![2, 5]])
        );
        assert_eq!(RunSearch::parse_lines("aeh||"), Ok(vec![vec![0, 4, 7]]));
        assert_eq!(RunSearch::parse_lines(""), Ok(Vec::new()));
        assert_eq!(
            RunSearch::parse_lines("aem"),
            Err(PassageError::Unknown('m'))
        );
        assert_eq!(
            RunSearch::parse_lines("a e"),
            Err(PassageError::Unknown(' '))
        );
    }

    #[test]
    fn lines_of_one_note_are_dropped_and_bounds_kept() {
        let kept = search(vec![vec![0], vec![12, 16, 19]], false, 1);
        assert_eq!(kept.lines(), [vec![0, 4, 7]]);
        assert_eq!(kept.min_run, MIN_RUN_NOTES);
        assert_eq!(search(vec![vec![0, 4]], false, 99).min_run, MAX_RUN_NOTES);
        assert_eq!(
            RunSearch::new(vec![vec![0], vec![]], false, 6, None),
            Err(PassageError::TooFew)
        );
        assert_eq!(
            RunSearch::new(vec![vec![0; MAX_PASSAGE_NOTES + 1]], false, 6, None),
            Err(PassageError::TooMany)
        );
    }

    #[test]
    fn a_short_passage_needs_all_of_its_longest_line() {
        assert_eq!(
            search(vec![vec![0, 2, 4, 5, 7, 9, 11]], false, 6).shortest(),
            6
        );
        assert_eq!(
            search(vec![vec![0, 2, 4], vec![0, 2, 4, 5]], false, 6).shortest(),
            4
        );
    }

    #[test]
    fn runs_grow_from_their_seeds_longest_first() {
        // C D E F G A B C, at least 3 notes.
        let passage = search(vec![vec![0, 2, 4, 5, 7, 9, 11, 0]], false, 3);
        // "acef|hjl" holds C D E F (4) then G A B (3); "ac" is too short.
        assert_eq!(runs(&passage, "kacefk|hjlk|ac|"), [(1, 4, 0), (7, 3, 0)]);
        // A run never crosses a voice's end.
        assert_eq!(runs(&passage, "acef|hjl"), [(0, 4, 0), (5, 3, 0)]);
        assert!(runs(&passage, "ab|cd").is_empty());
    }

    #[test]
    fn the_same_run_from_several_seeds_is_one() {
        let passage = search(vec![vec![0, 2, 4, 5, 7, 9]], false, 3);
        // Seeds ace, cef, efh, fhj all lie in it.
        assert_eq!(runs(&passage, "acefhj"), [(0, 6, 0)]);
    }

    #[test]
    fn several_voices_are_searched_each() {
        let passage = search(vec![vec![0, 2, 4], vec![7, 9, 11, 0]], false, 3);
        assert_eq!(runs(&passage, "hjla|ace|"), [(0, 4, 1), (5, 3, 0)]);
    }

    #[test]
    fn any_key_compares_intervals() {
        // C D E F: +2 +2 +1 ("ccb"), at least 3 notes (2 intervals).
        let passage = search(vec![vec![0, 2, 4, 5]], true, 3);
        // D E F# G as stored: a voice starts with "|".
        assert_eq!(runs(&passage, "|ccb|"), [(1, 3, 0)]);
        assert_eq!(passage.column(), "melody_intervals");
        assert_eq!(passage.lead(), 1);
    }

    #[test]
    fn a_run_tells_the_bars_of_its_notes() {
        let marks = [BarMark { offset: 0, bar: 4 }, BarMark { offset: 3, bar: 5 }];
        let run = Run {
            start: 1,
            letters: 3,
            line: 0,
        };
        assert_eq!(run_bars(run, 0, &marks), Some((4, 5)));
        // In intervals the first note is the one before.
        assert_eq!(run_bars(Run { start: 3, ..run }, 1, &marks), Some((4, 5)));
        assert_eq!(run_bars(Run { start: 0, ..run }, 1, &marks), None);
    }
}
