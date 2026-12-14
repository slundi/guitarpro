//! Track effort in the index (Roadmap-web 19.3): the fretting-hand effort
//! of a guitar or bass track (`guitarpro::analysis::effort`) as stored, and
//! the level (easy … very hard) its score falls in.
//!
//! The score is stored, the level derived: the thresholds below can be
//! retuned without a re-index. They were calibrated on 3,000 library files
//! and songs known easy and hard (guitar: about 42% easy, 37% medium, 15%
//! hard, 5% very hard), and retuned to keep those shares when string
//! skips joined the model. A bass's scores run about half a guitar's.
//!
//! The levels of different families compare through a *position*: 0–1
//! easy, 1–2 medium, 2–3 hard, 3 and up very hard, linear inside each
//! level. The easiest-first sort orders by it, the "effort up to" filter
//! bounds it; [`position_sql`] is the same in SQL.

use guitarpro::analysis::effort::EFFORT_VERSION;
use std::path::Path;

use rusqlite::{Connection, params};
use serde::Serialize;

use super::{IndexError, root_range};

/// How hard a track is for the fretting hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EffortLevel {
    Easy,
    Medium,
    Hard,
    VeryHard,
}

impl EffortLevel {
    pub const ALL: [EffortLevel; 4] = [
        EffortLevel::Easy,
        EffortLevel::Medium,
        EffortLevel::Hard,
        EffortLevel::VeryHard,
    ];

    /// `easy`, `medium`, `hard`, `very_hard`.
    pub fn parse(text: &str) -> Option<EffortLevel> {
        match text {
            "easy" => Some(EffortLevel::Easy),
            "medium" => Some(EffortLevel::Medium),
            "hard" => Some(EffortLevel::Hard),
            "very_hard" => Some(EffortLevel::VeryHard),
            _ => None,
        }
    }

    /// 0 for easy … 3 for very hard.
    fn rank(self) -> u8 {
        self as u8
    }

    /// The level of a [position](self).
    fn of_position(position: f32) -> EffortLevel {
        match position {
            position if position < 1.0 => EffortLevel::Easy,
            position if position < 2.0 => EffortLevel::Medium,
            position if position < 3.0 => EffortLevel::Hard,
            _ => EffortLevel::VeryHard,
        }
    }
}

/// The families with an effort, and where medium, hard and very hard
/// start. Other tabs (keys, strings, vocals in GP files) aren't fretted.
const THRESHOLDS: [(&str, [f32; 3]); 2] =
    [("Guitar", [2.6, 4.1, 6.0]), ("Bass", [1.25, 2.05, 3.1])];

/// A track played on fewer bars gets no level: its score is one or two
/// bars, often a few grace notes far apart.
pub const MIN_RATED_BARS: u16 = 8;

fn thresholds(family: &str) -> Option<[f32; 3]> {
    THRESHOLDS
        .iter()
        .find(|(name, _)| *name == family)
        .map(|(_, bounds)| *bounds)
}

/// Whether tracks of `family` get an effort.
pub fn has_effort(family: &str) -> bool {
    thresholds(family).is_some()
}

/// Where `score` falls on the levels of `bounds` (see the module doc).
fn position_in(bounds: [f32; 3], score: f32) -> f32 {
    let [medium, hard, very_hard] = bounds;
    if score < medium {
        score / medium
    } else if score < hard {
        1.0 + (score - medium) / (hard - medium)
    } else if score < very_hard {
        2.0 + (score - hard) / (very_hard - hard)
    } else {
        3.0 + (score - very_hard) / very_hard
    }
}

/// The [position](self) of `score` for a track of `family`; `None` for a
/// family without an effort.
pub fn position(family: &str, score: f32) -> Option<f32> {
    thresholds(family).map(|bounds| position_in(bounds, score))
}

/// The level of `score` (a track's, or a bar's mean: the same scale) for
/// a track of `family`; `None` for a family without an effort.
pub fn level(family: &str, score: f32) -> Option<EffortLevel> {
    position(family, score).map(EffortLevel::of_position)
}

/// A decimal SQL literal.
fn literal(value: f32) -> String {
    format!("{:?}", f64::from(value))
}

/// [`position`] in SQL, of the columns `t.family` and `t.effort_score`
/// (NULL for another family).
pub fn position_sql() -> String {
    let score = "t.effort_score";
    let cases: Vec<String> = THRESHOLDS
        .iter()
        .map(|(family, [medium, hard, very_hard])| {
            let (medium, hard, very_hard) = (literal(*medium), literal(*hard), literal(*very_hard));
            format!(
                "WHEN '{family}' THEN CASE \
                 WHEN {score} < {medium} THEN {score} / {medium} \
                 WHEN {score} < {hard} THEN 1.0 + ({score} - {medium}) / ({hard} - {medium}) \
                 WHEN {score} < {very_hard} THEN 2.0 + ({score} - {hard}) / ({very_hard} - {hard}) \
                 ELSE 3.0 + ({score} - {very_hard}) / {very_hard} END"
            )
        })
        .collect();
    format!("(CASE t.family {} END)", cases.join(" "))
}

/// The track `t` has a level: an effort, on enough bars.
pub const RATED_SQL: &str = "t.effort_score IS NOT NULL AND t.effort_bars >= 8";

/// "The track `t` is at most `level`", in SQL.
pub fn at_most_sql(level: EffortLevel) -> String {
    match level {
        EffortLevel::VeryHard => RATED_SQL.to_owned(),
        _ => format!(
            "{RATED_SQL} AND {} < {}.0",
            position_sql(),
            level.rank() + 1
        ),
    }
}

/// Of a file `f` and its `notation` row `n`: its efforts are of another
/// model ([`EFFORT_VERSION`]) while one of its tracks has an effort. A file
/// without one has none to change, so a new model reads only the files
/// with a guitar or bass track again. (The `CASE` keeps SQLite from
/// looking up the tracks of every file first: 0.3 s on 175,000 files.)
pub fn effort_stale_sql() -> String {
    format!(
        "(CASE WHEN coalesce(n.effort_version, -1) != {EFFORT_VERSION}
           THEN EXISTS (SELECT 1 FROM tracks t WHERE t.file_id = f.id AND t.effort_score IS NOT NULL)
           ELSE 0 END)"
    )
}

/// The readable files under `root` whose efforts are of another model:
/// the next index run reads them again. (One opened from elsewhere stays
/// as it is: no run reads it.)
pub fn effort_pending(conn: &Connection, root: &Path) -> Result<u64, IndexError> {
    let (lower, upper) = root_range(root);
    let count: i64 = conn.query_row(
        &format!(
            "SELECT count(*) FROM files f LEFT JOIN notation n ON n.file_id = f.id
             WHERE f.path >= ?1 AND f.path < ?2 AND f.error IS NULL AND {}",
            effort_stale_sql()
        ),
        params![lower, upper],
        |row| row.get(0),
    )?;
    Ok(u64::try_from(count).unwrap_or(0))
}

/// What makes a track hard (see `guitarpro::analysis::effort::EffortDrivers`).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
pub struct EffortDrivers {
    pub widest_span_mm: f32,
    pub widest_span_frets: u8,
    pub shifts_per_minute: f32,
    /// Jumps over strings to the next picked notes, and double stops with
    /// strings between, per minute.
    pub skips_per_minute: f32,
    /// Of the fretted shapes, the share with a barre (0–1).
    pub barre_share: f32,
    pub peak_notes_per_second: f32,
    pub impossible_shapes: u32,
}

/// A guitar or bass track's effort, as indexed and as search results and
/// `/info` return it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct TrackEffort {
    /// The effort its hardest tenth of bars reach.
    pub score: f32,
    /// Derived from `score`; `None` under [`MIN_RATED_BARS`].
    pub level: Option<EffortLevel>,
    /// The bars it's played on.
    pub bars: u16,
    /// Its hardest bar (0-based) and that bar's effort.
    pub hardest_bar: Option<u16>,
    pub hardest: f32,
    pub drivers: EffortDrivers,
}

impl TrackEffort {
    /// The effort of a track of `family`, its level derived; `None` for a
    /// family without an effort.
    pub fn new(
        family: &str,
        score: f32,
        bars: u16,
        hardest_bar: Option<u16>,
        hardest: f32,
        drivers: EffortDrivers,
    ) -> Option<TrackEffort> {
        let level = level(family, score)?;
        Some(TrackEffort {
            score,
            level: (bars >= MIN_RATED_BARS).then_some(level),
            bars,
            hardest_bar,
            hardest,
            drivers,
        })
    }

    /// The effort the library model computed for a track of `family`;
    /// `None` for a family without an effort or a track without a note.
    pub fn from_analysis(
        family: &str,
        effort: &guitarpro::analysis::effort::TrackEffort,
    ) -> Option<TrackEffort> {
        if effort.bars.is_empty() {
            return None;
        }
        let drivers = &effort.drivers;
        TrackEffort::new(
            family,
            effort.score,
            u16::try_from(effort.bars.len()).unwrap_or(u16::MAX),
            effort.hardest_bar.map(|bar| bar.0),
            effort.hardest,
            EffortDrivers {
                widest_span_mm: drivers.widest_span_mm,
                widest_span_frets: drivers.widest_span_frets,
                shifts_per_minute: drivers.shifts_per_minute,
                skips_per_minute: drivers.skips_per_minute,
                barre_share: drivers.barre_share,
                peak_notes_per_second: drivers.peak_notes_per_second,
                impossible_shapes: drivers.impossible_shapes,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use super::*;

    #[test]
    fn levels_follow_each_familys_thresholds() {
        assert_eq!(level("Guitar", 0.0), Some(EffortLevel::Easy));
        assert_eq!(level("Guitar", 2.59), Some(EffortLevel::Easy));
        assert_eq!(level("Guitar", 2.6), Some(EffortLevel::Medium));
        assert_eq!(level("Guitar", 4.1), Some(EffortLevel::Hard));
        assert_eq!(level("Guitar", 5.99), Some(EffortLevel::Hard));
        assert_eq!(level("Guitar", 6.0), Some(EffortLevel::VeryHard));
        assert_eq!(level("Guitar", 500.0), Some(EffortLevel::VeryHard));
        // A bass's scores run about half a guitar's.
        assert_eq!(level("Bass", 1.3), Some(EffortLevel::Medium));
        assert_eq!(level("Bass", 3.5), Some(EffortLevel::VeryHard));
        assert_eq!(level("Keys", 1.0), None);
        assert!(has_effort("Bass") && !has_effort("Drums"));
    }

    #[test]
    fn positions_compare_families_and_grow_with_the_score() {
        assert_eq!(position("Guitar", 2.6), Some(1.0));
        assert_eq!(position("Bass", 1.25), Some(1.0));
        assert_eq!(position("Guitar", 6.0), position("Bass", 3.1));
        assert_eq!(position("Guitar", 12.0), Some(4.0));
        let mut last = -1.0;
        for step in 0..200 {
            let score = step as f32 * 0.05;
            let here = position("Guitar", score).unwrap_or_default();
            assert!(here > last, "{score}: {here} after {last}");
            last = here;
        }
    }

    #[test]
    fn levels_parse_and_order() {
        for level in EffortLevel::ALL {
            let text = serde_json::to_value(level).unwrap_or_default();
            assert_eq!(
                EffortLevel::parse(text.as_str().unwrap_or_default()),
                Some(level)
            );
        }
        assert_eq!(EffortLevel::parse("insane"), None);
        assert!(EffortLevel::Easy < EffortLevel::VeryHard);
    }

    #[test]
    fn short_tracks_keep_their_score_without_a_level() {
        let drivers = EffortDrivers::default();
        let short = TrackEffort::new("Guitar", 3.0, MIN_RATED_BARS - 1, None, 3.0, drivers);
        assert_eq!(
            short.map(|effort| (effort.score, effort.level)),
            Some((3.0, None))
        );
        let rated = TrackEffort::new("Guitar", 3.0, MIN_RATED_BARS, Some(2), 4.0, drivers);
        assert_eq!(
            rated.and_then(|effort| effort.level),
            Some(EffortLevel::Medium)
        );
        assert_eq!(
            TrackEffort::new("Vocals", 3.0, 20, None, 3.0, drivers),
            None
        );
    }

    #[test]
    fn the_sql_agrees_with_the_code() {
        assert!(RATED_SQL.ends_with(&MIN_RATED_BARS.to_string()));
        let conn = Connection::open_in_memory().unwrap();
        let samples = [
            ("Guitar", 0.4),
            ("Guitar", 2.5),
            ("Guitar", 3.9),
            ("Guitar", 4.2),
            ("Guitar", 7.5),
            ("Bass", 1.1),
            ("Bass", 1.9),
            ("Bass", 2.4),
            ("Bass", 9.0),
        ];
        for (family, score) in samples {
            let sql = format!(
                "SELECT {} FROM (SELECT ?1 AS family, ?2 AS effort_score) t",
                position_sql()
            );
            let found: f64 = conn
                .query_row(&sql, rusqlite::params![family, score], |row| row.get(0))
                .unwrap();
            let expected = position(family, score).unwrap_or_default();
            assert!(
                (found as f32 - expected).abs() < 1e-5,
                "{family} {score}: {found} vs {expected}"
            );
            for level in EffortLevel::ALL {
                let sql = format!(
                    "SELECT {} FROM (SELECT ?1 AS family, ?2 AS effort_score, 8 AS effort_bars) t",
                    at_most_sql(level)
                );
                let within: bool = conn
                    .query_row(&sql, rusqlite::params![family, score], |row| row.get(0))
                    .unwrap();
                let expected = super::level(family, score).is_some_and(|found| found <= level);
                assert_eq!(within, expected, "{family} {score} at most {level:?}");
            }
        }
        // Too few bars: in no level.
        let sql = format!(
            "SELECT {} FROM (SELECT 'Guitar' AS family, 1.0 AS effort_score, 7 AS effort_bars) t",
            at_most_sql(EffortLevel::VeryHard)
        );
        let within: bool = conn.query_row(&sql, [], |row| row.get(0)).unwrap();
        assert!(!within);
    }
}
