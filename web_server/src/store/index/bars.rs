//! Searching by exact bars (Roadmap-web 20.5): the tracks sharing the
//! longest run of consecutive bars with a score's selected bars, each bar
//! the same notes and rhythm (`guitarpro::analysis::bars`).
//!
//! Stored twice: each track's bars in order (`tracks.bars`, 5 bytes a bar:
//! the shape, then the base pitch), and the distinct shapes of each track
//! (`bar_index`), to find the tracks worth reading. A run of at least
//! `shortest` bars starts on a bar with notes and holds the `shortest`
//! selected bars from there, so a track must have all their shapes: only
//! those tracks are read, then compared bar by bar.
//!
//! In the written key a bar matches the same shape on the same base pitch;
//! in any key the same shape, every bar of a run moved by as much.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

use guitarpro::analysis::bars::{BAR_HASH_VERSION, BarShape};
use rusqlite::{Connection, OptionalExtension, params};

use super::passage::{PassageError, RunHit, SourceBars};
use super::{IndexError, root_range};

/// Bounds of the shortest run counted (bars).
pub const MIN_RUN_BARS: u8 = 1;
pub const MAX_RUN_BARS: u8 = 16;
pub const DEFAULT_MIN_BARS: u8 = 1;
/// The most bars of a passage.
pub const MAX_PASSAGE_BARS: usize = 256;

/// Bytes per bar in `tracks.bars`.
const BAR_BYTES: usize = 5;

/// The `tracks.bars` blob of a track's bars.
pub fn bars_to_blob(bars: &[BarShape]) -> Vec<u8> {
    let mut blob = Vec::with_capacity(bars.len() * BAR_BYTES);
    for bar in bars {
        blob.extend_from_slice(&bar.shape.to_le_bytes());
        blob.push(bar.base);
    }
    blob
}

/// The bars of a `tracks.bars` blob (a cut-off last bar is dropped).
pub fn bars_from_blob(blob: &[u8]) -> Vec<BarShape> {
    blob.chunks_exact(BAR_BYTES)
        .map(|chunk| BarShape {
            shape: u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]),
            base: chunk[4],
        })
        .collect()
}

/// Add a track's distinct shapes to `bar_index` (in the caller's
/// transaction; the file's old rows already gone).
pub fn write_bar_index(
    conn: &Connection,
    file_id: i64,
    track: u8,
    bars: &[BarShape],
) -> Result<(), IndexError> {
    let shapes: BTreeSet<u32> = bars
        .iter()
        .filter(|bar| !bar.is_empty())
        .map(|bar| bar.shape)
        .collect();
    let mut insert = conn.prepare_cached(
        "INSERT OR IGNORE INTO bar_index (shape, file_id, idx) VALUES (?1, ?2, ?3)",
    )?;
    for shape in shapes {
        insert.execute(params![i64::from(shape), file_id, track])?;
    }
    Ok(())
}

/// The readable files under `root` whose bars aren't stored yet (or were
/// made by another [`BAR_HASH_VERSION`]): the next index run reads them
/// again. (One opened from elsewhere stays as it is: no run reads it.)
pub fn bars_pending(conn: &Connection, root: &Path) -> Result<u64, IndexError> {
    let (lower, upper) = root_range(root);
    let count: i64 = conn.query_row(
        "SELECT count(*) FROM files f LEFT JOIN notation n ON n.file_id = f.id
         WHERE f.path >= ?2 AND f.path < ?3
           AND f.error IS NULL AND coalesce(n.bars_version, -1) != ?1",
        params![BAR_HASH_VERSION, lower, upper],
        |row| row.get(0),
    )?;
    Ok(u64::try_from(count).unwrap_or(0))
}

/// What an exact-bars search looks for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BarSearch {
    /// The selected bars, from the first with notes to the last.
    bars: Vec<BarShape>,
    /// Bars moved by the same interval match too.
    pub any_key: bool,
    /// The fewest bars in a row a hit shares ([`Self::shortest`]).
    pub min_bars: u8,
    pub source: Option<SourceBars>,
}

impl BarSearch {
    /// A search for `bars` (the empty ones at either end dropped);
    /// `min_bars` kept in its bounds.
    pub fn new(
        bars: Vec<BarShape>,
        any_key: bool,
        min_bars: u8,
        source: Option<SourceBars>,
    ) -> Result<Self, PassageError> {
        if bars.len() > MAX_PASSAGE_BARS {
            return Err(PassageError::TooManyBars);
        }
        let first = bars.iter().position(|bar| !bar.is_empty());
        let last = bars.iter().rposition(|bar| !bar.is_empty());
        let (Some(first), Some(last)) = (first, last) else {
            return Err(PassageError::NoNotes);
        };
        Ok(Self {
            bars: bars[first..=last].to_vec(),
            any_key,
            min_bars: min_bars.clamp(MIN_RUN_BARS, MAX_RUN_BARS),
            source,
        })
    }

    /// The bars of their text form: per bar 8 hex digits of the shape and
    /// 2 of the base, `.` between bars.
    pub fn parse_bars(text: &str) -> Result<Vec<BarShape>, PassageError> {
        text.split('.')
            .map(|bar| {
                let bad = || PassageError::BadBar(bar.chars().take(16).collect());
                if bar.len() != 10 || !bar.is_ascii() {
                    return Err(bad());
                }
                let shape = u32::from_str_radix(&bar[..8], 16).map_err(|_| bad())?;
                let base = u8::from_str_radix(&bar[8..], 16).map_err(|_| bad())?;
                Ok(BarShape { shape, base })
            })
            .collect()
    }

    /// [`Self::parse_bars`]' text of `bars`.
    pub fn bars_text(bars: &[BarShape]) -> String {
        bars.iter()
            .map(|bar| format!("{:08x}{:02x}", bar.shape, bar.base))
            .collect::<Vec<_>>()
            .join(".")
    }

    pub fn bars(&self) -> &[BarShape] {
        &self.bars
    }

    /// The shortest run counted, in bars: `min_bars`, or every bar when
    /// fewer are selected.
    pub fn shortest(&self) -> usize {
        usize::from(self.min_bars).min(self.bars.len())
    }
}

/// A run of bars shared with the selection: where it starts in each, and
/// how many bars.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BarRun {
    selected: usize,
    start: usize,
    bars: usize,
}

/// Whether a track's bar matches a selected one, its base moved by
/// `offset`: both empty, or the same shape on the moved base.
fn bar_matches(selected: BarShape, bar: BarShape, offset: i16) -> bool {
    if selected.is_empty() || bar.is_empty() {
        return selected.is_empty() && bar.is_empty();
    }
    selected.shape == bar.shape && i16::from(bar.base) - i16::from(selected.base) == offset
}

/// The maximal runs `track` shares with `search`'s bars, of at least
/// [`BarSearch::shortest`] bars, longest first (then in track order).
fn bar_runs(
    search: &BarSearch,
    places: &HashMap<u32, Vec<usize>>,
    track: &[BarShape],
) -> Vec<BarRun> {
    let selection = &search.bars;
    let mut runs = Vec::new();
    for (start, bar) in track.iter().enumerate() {
        let Some(at) = places.get(&bar.shape) else {
            continue;
        };
        for &selected in at {
            let offset = i16::from(bar.base) - i16::from(selection[selected].base);
            if !search.any_key && offset != 0 {
                continue;
            }
            // Not the start of a run: the bar with notes before (past empty
            // bars in both) matches too.
            let mut back = 1;
            while back <= selected
                && back <= start
                && selection[selected - back].is_empty()
                && track[start - back].is_empty()
            {
                back += 1;
            }
            if back <= selected
                && back <= start
                && bar_matches(selection[selected - back], track[start - back], offset)
            {
                continue;
            }
            let mut length = 1;
            while selected + length < selection.len()
                && start + length < track.len()
                && bar_matches(selection[selected + length], track[start + length], offset)
            {
                length += 1;
            }
            // A run ends on a bar with notes.
            while length > 1 && track[start + length - 1].is_empty() {
                length -= 1;
            }
            if length >= search.shortest() {
                runs.push(BarRun {
                    selected,
                    start,
                    bars: length,
                });
            }
        }
    }
    runs.sort_by_key(|run| (std::cmp::Reverse(run.bars), run.start, run.selected));
    runs
}

/// The tracks holding every shape of `shapes` (in file and track order).
fn tracks_with_all(shapes: &[u32], tracks_of: &HashMap<u32, Vec<(i64, u8)>>) -> Vec<(i64, u8)> {
    let mut lists: Vec<&Vec<(i64, u8)>> = shapes
        .iter()
        .map(|shape| tracks_of.get(shape).unwrap_or(&EMPTY_TRACKS))
        .collect();
    lists.sort_by_key(|list| list.len());
    let Some((smallest, others)) = lists.split_first() else {
        return Vec::new();
    };
    let others: Vec<HashSet<(i64, u8)>> = others
        .iter()
        .map(|list| list.iter().copied().collect())
        .collect();
    smallest
        .iter()
        .copied()
        .filter(|track| others.iter().all(|set| set.contains(track)))
        .collect()
}

static EMPTY_TRACKS: Vec<(i64, u8)> = Vec::new();

/// The tracks (of `family` only, when given) sharing a run of at least
/// [`BarSearch::shortest`] bars with the selection, each with its longest,
/// in file and track order; the selected bars themselves left out.
pub fn bar_hits(
    conn: &Connection,
    search: &BarSearch,
    family: Option<&str>,
) -> Result<Vec<RunHit>, IndexError> {
    let selection = &search.bars;
    let shortest = search.shortest();
    if shortest == 0 {
        return Ok(Vec::new());
    }
    // Where each shape is in the selection, and the tracks having it.
    let mut places: HashMap<u32, Vec<usize>> = HashMap::new();
    for (at, bar) in selection.iter().enumerate() {
        if !bar.is_empty() {
            places.entry(bar.shape).or_default().push(at);
        }
    }
    let mut tracks_of: HashMap<u32, Vec<(i64, u8)>> = HashMap::new();
    {
        let mut find =
            conn.prepare_cached("SELECT file_id, idx FROM bar_index WHERE shape = ?1")?;
        for shape in places.keys() {
            let rows = find.query_map([i64::from(*shape)], |row| Ok((row.get(0)?, row.get(1)?)))?;
            tracks_of.insert(*shape, rows.collect::<Result<_, _>>()?);
        }
    }
    // Every run starts on a bar with notes and holds the `shortest` bars
    // from there.
    let mut candidates: BTreeSet<(i64, u8)> = BTreeSet::new();
    for start in (0..=selection.len() - shortest).filter(|at| !selection[*at].is_empty()) {
        let mut shapes: Vec<u32> = selection[start..start + shortest]
            .iter()
            .filter(|bar| !bar.is_empty())
            .map(|bar| bar.shape)
            .collect();
        shapes.sort_unstable();
        shapes.dedup();
        candidates.extend(tracks_with_all(&shapes, &tracks_of));
    }

    let source = match &search.source {
        Some(source) => conn
            .query_row(
                "SELECT id FROM files WHERE path = ?1",
                [&source.path],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
            .map(|id| (id, source.track, source.first_bar, source.last_bar)),
        None => None,
    };
    let mut read = conn.prepare_cached(
        "SELECT bars FROM tracks WHERE file_id = ?1 AND idx = ?2 AND bars IS NOT NULL
         AND (?3 IS NULL OR family = ?3)",
    )?;
    let of = u16::try_from(selection.len()).unwrap_or(u16::MAX);
    let mut hits = Vec::new();
    for (file_id, track) in candidates {
        let blob: Option<Vec<u8>> = read
            .query_row(params![file_id, track, family], |row| row.get(0))
            .optional()?;
        let Some(blob) = blob else { continue };
        let bars = bars_from_blob(&blob);
        let own =
            source.filter(|(id, source_track, _, _)| *id == file_id && *source_track == track);
        let best = bar_runs(search, &places, &bars).into_iter().find(|run| {
            let first = run.start;
            let last = run.start + run.bars - 1;
            !own.is_some_and(|(_, _, source_first, source_last)| {
                first <= usize::from(source_last) && last >= usize::from(source_first)
            })
        });
        if let Some(run) = best {
            hits.push(RunHit {
                file_id,
                track,
                first_bar: u16::try_from(run.start).unwrap_or(u16::MAX),
                last_bar: u16::try_from(run.start + run.bars - 1).unwrap_or(u16::MAX),
                run: u16::try_from(run.bars).unwrap_or(u16::MAX),
                of,
            });
        }
    }
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(shape: u32, base: u8) -> BarShape {
        BarShape { shape, base }
    }

    const EMPTY: BarShape = BarShape { shape: 0, base: 0 };

    fn search(bars: Vec<BarShape>, any_key: bool, min_bars: u8) -> BarSearch {
        BarSearch::new(bars, any_key, min_bars, None).unwrap_or_else(|err| panic!("{err}"))
    }

    fn runs(search: &BarSearch, track: &[BarShape]) -> Vec<(usize, usize, usize)> {
        let mut places: HashMap<u32, Vec<usize>> = HashMap::new();
        for (at, bar) in search.bars().iter().enumerate() {
            if !bar.is_empty() {
                places.entry(bar.shape).or_default().push(at);
            }
        }
        bar_runs(search, &places, track)
            .into_iter()
            .map(|run| (run.selected, run.start, run.bars))
            .collect()
    }

    #[test]
    fn bars_go_to_a_blob_and_back() {
        let bars = vec![bar(0xdead_beef, 64), EMPTY, bar(7, 40)];
        let blob = bars_to_blob(&bars);
        assert_eq!(blob.len(), 15);
        assert_eq!(bars_from_blob(&blob), bars);
        assert_eq!(
            bars_from_blob(&blob[..14]).len(),
            2,
            "a cut-off bar dropped"
        );
    }

    #[test]
    fn bars_read_and_write_as_text() {
        let bars = vec![bar(0xdead_beef, 64), EMPTY];
        let text = BarSearch::bars_text(&bars);
        assert_eq!(text, "deadbeef40.0000000000");
        assert_eq!(BarSearch::parse_bars(&text), Ok(bars));
        for bad in [
            "deadbeef4",
            "deadbeefzz",
            "deadbeef40.",
            "é".repeat(5).as_str(),
        ] {
            assert!(
                matches!(BarSearch::parse_bars(bad), Err(PassageError::BadBar(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn empty_bars_at_the_ends_are_dropped_and_bounds_kept() {
        let kept = search(vec![EMPTY, bar(1, 60), EMPTY, bar(2, 60), EMPTY], false, 0);
        assert_eq!(kept.bars(), [bar(1, 60), EMPTY, bar(2, 60)]);
        assert_eq!(kept.min_bars, MIN_RUN_BARS);
        assert_eq!(search(vec![bar(1, 60)], false, 99).min_bars, MAX_RUN_BARS);
        assert_eq!(search(vec![bar(1, 60), bar(2, 60)], false, 4).shortest(), 2);
        assert_eq!(
            BarSearch::new(vec![EMPTY, EMPTY], false, 1, None),
            Err(PassageError::NoNotes)
        );
        assert_eq!(
            BarSearch::new(vec![bar(1, 60); MAX_PASSAGE_BARS + 1], false, 1, None),
            Err(PassageError::TooManyBars)
        );
    }

    #[test]
    fn the_longest_run_comes_first_wherever_it_starts() {
        let selection = search(
            vec![bar(1, 60), bar(2, 60), bar(3, 60), bar(4, 60)],
            false,
            2,
        );
        // Bars 2 3 4 at 5–7, then 1 2 at 0–1; a lone 3 is too short.
        let track = [
            bar(1, 60),
            bar(2, 60),
            bar(9, 60),
            bar(3, 60),
            EMPTY,
            bar(2, 60),
            bar(3, 60),
            bar(4, 60),
        ];
        assert_eq!(runs(&selection, &track), [(1, 5, 3), (0, 0, 2)]);
    }

    #[test]
    fn the_written_key_needs_the_same_base_any_key_the_same_move() {
        let bars = vec![bar(1, 60), bar(2, 64)];
        let moved = [bar(1, 62), bar(2, 66)];
        let uneven = [bar(1, 62), bar(2, 65)];
        assert!(runs(&search(bars.clone(), false, 1), &moved).is_empty());
        assert_eq!(runs(&search(bars.clone(), true, 1), &moved), [(0, 0, 2)]);
        // Each bar moved by its own amount: two runs of one bar.
        assert_eq!(
            runs(&search(bars.clone(), true, 1), &uneven),
            [(0, 0, 1), (1, 1, 1)]
        );
        assert!(runs(&search(bars, true, 2), &uneven).is_empty());
    }

    #[test]
    fn empty_bars_match_inside_a_run_but_never_end_one() {
        let selection = search(vec![bar(1, 60), EMPTY, bar(2, 60), bar(3, 60)], false, 1);
        assert_eq!(
            runs(&selection, &[bar(1, 60), EMPTY, bar(2, 60), bar(8, 60)]),
            [(0, 0, 3)]
        );
        // The empty bar then a different one: the run is the first bar.
        assert_eq!(
            runs(&selection, &[bar(1, 60), EMPTY, bar(8, 60)]),
            [(0, 0, 1)]
        );
    }

    #[test]
    fn tracks_with_all_shapes_are_the_candidates() {
        let tracks_of: HashMap<u32, Vec<(i64, u8)>> =
            HashMap::from([(1, vec![(1, 0), (2, 0), (3, 1)]), (2, vec![(2, 0), (3, 1)])]);
        assert_eq!(tracks_with_all(&[1, 2], &tracks_of), [(2, 0), (3, 1)]);
        assert_eq!(tracks_with_all(&[1], &tracks_of), [(1, 0), (2, 0), (3, 1)]);
        assert!(tracks_with_all(&[1, 5], &tracks_of).is_empty());
        assert!(tracks_with_all(&[], &tracks_of).is_empty());
    }
}
