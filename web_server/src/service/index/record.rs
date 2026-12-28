//! Reading a file into what the index keeps of it (the types are
//! `store::index::record`): a failure is kept as the entry's error.

use guitarpro::analysis::bars::track_bars;
use guitarpro::analysis::mood::{MOOD_SLICES, score_mood};
use guitarpro::model::optimized::global::Score;
use guitarpro::model::optimized::track::Track;

use super::family::{instrument_family, instrument_name};
use super::melody;
use crate::service::fingerprint::Fingerprint;
use crate::service::notation::file_notation;
use crate::service::score_file::{
    LoadedFile, catch_parser_panic, load_file_from_disk, session_from_bytes, session_name,
};
use crate::service::tune_path;
use crate::service::{track_info, track_style};
use crate::store::index::effort::{self, TrackEffort};
pub use crate::store::index::record::{Candidate, FileRecord, IndexEntry, TrackRecord};

/// Read a file and gather what the index keeps; a failure is kept as the
/// entry's error, never returned.
pub fn build_entry(candidate: Candidate) -> IndexEntry {
    let format = tune_path::split(&candidate.path)
        .0
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();
    // A parser or converter panic is kept as this file's error: never
    // recorded otherwise, the file would break every later run.
    let outcome = catch_parser_panic(|| {
        let loaded = match &candidate.tune_text {
            Some(text) => session_from_bytes(text.clone(), session_name(&candidate.path)),
            None => load_file_from_disk(&candidate.path),
        };
        loaded.map(|loaded| record_from_loaded(&loaded, &candidate))
    })
    .map_err(|err| format!("{err:#}"));
    IndexEntry {
        candidate,
        format,
        outcome,
    }
}

/// A non-empty, trimmed text.
fn non_empty(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// The song's year from its metadata: its year field, else the first year
/// (1900 to this year) in its date or copyright text; `None` without one.
pub fn song_year(year_field: Option<u16>, texts: &[&str]) -> Option<u16> {
    let latest = this_year();
    let plausible = |year: &u16| (1900..=latest).contains(year);
    year_field.filter(plausible).or_else(|| {
        texts.iter().find_map(|text| {
            text.split(|character: char| !character.is_ascii_digit())
                .filter(|run| run.len() == 4)
                .filter_map(|run| run.parse::<u16>().ok())
                .find(plausible)
        })
    })
}

/// The current year (UTC, near enough for a bound).
fn this_year() -> u16 {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    // 365.2425 days a year.
    u16::try_from(1970 + seconds / 31_556_952).unwrap_or(u16::MAX)
}

/// The library's effort analysis of a guitar or bass tab track; `None`
/// for another (19.3: other tabs aren't fretted).
pub fn analysed_effort(
    score: &Score,
    track: &Track,
    family: &str,
    has_tab: bool,
) -> Option<guitarpro::analysis::effort::TrackEffort> {
    if !has_tab || !effort::has_effort(family) {
        return None;
    }
    guitarpro::analysis::effort::track_effort(score, track)
}

/// The fretting-hand effort of a guitar or bass tab track with a note.
pub fn track_effort(
    score: &Score,
    track: &Track,
    family: &str,
    has_tab: bool,
) -> Option<TrackEffort> {
    let analysed = analysed_effort(score, track, family, has_tab)?;
    TrackEffort::from_analysis(family, &analysed)
}

/// The record of a parsed file.
pub fn record_from_loaded(loaded: &LoadedFile, candidate: &Candidate) -> FileRecord {
    let score = &loaded.score.score;
    let meta = &score.metadata;
    let measure_count = u16::try_from(score.timeline.len()).unwrap_or(u16::MAX);
    let lyrics_detected = track_info::lyrics_detected(&loaded.ext);
    let (notation, track_notations) = file_notation(loaded);
    let tracks = score
        .tracks
        .iter()
        .enumerate()
        .map(|(index, track)| {
            let facts = track_info::instrument_facts(score, track);
            let program = score
                .instruments
                .get(usize::from(track.instrument.0))
                .map_or(0, |instrument| instrument.midi_program);
            let span = track_info::note_span(track, &facts);
            let family = instrument_family(program, facts.is_percussion);
            TrackRecord {
                index: u8::try_from(index).unwrap_or(u8::MAX),
                name: track.name.clone(),
                instrument: instrument_name(program, facts.is_percussion).to_owned(),
                family: family.to_owned(),
                tuning_name: facts.tuning_name.map(str::to_owned),
                string_count: facts.string_count,
                capo: facts.capo,
                is_percussion: facts.is_percussion,
                has_tab: facts.has_tab,
                has_lyrics: lyrics_detected.then(|| track_info::track_has_lyrics(score, index)),
                has_chords: Some(track_info::track_has_chords(track)),
                fill_ratio: track_info::occupancy(track, measure_count).fill_ratio,
                strings_used: span.strings_used,
                pitch_low: span.lowest,
                pitch_high: span.highest,
                style: track_style::track_style(score, track),
                effort: track_effort(score, track, family, facts.has_tab),
                melody: melody::track_melody(track, facts.is_percussion),
                notation: track_notations.get(index).copied().unwrap_or_default(),
                bars: if facts.is_percussion {
                    Vec::new()
                } else {
                    track_bars(track)
                },
            }
        })
        .collect();
    FileRecord {
        title: meta.title.trim().to_owned(),
        artist: non_empty(meta.artist.as_deref()),
        album: non_empty(meta.album.as_deref()),
        author: non_empty(meta.composer.as_deref()),
        year: song_year(
            meta.year,
            &[
                loaded.song.date.as_str(),
                meta.copyright.as_deref().unwrap_or(""),
                loaded.song.copyright.as_str(),
            ],
        ),
        tempo: meta.master_tempo,
        measure_count,
        tracks,
        fingerprint: Fingerprint::from_song(&candidate.path, &loaded.song),
        notation,
        mood: score_mood(score, MOOD_SLICES).to_bytes(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn fixture(name: &str) -> Candidate {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test")
            .join(name);
        Candidate::stat(&path).unwrap_or_else(|err| panic!("{name}: {err}"))
    }

    #[test]
    fn the_year_comes_from_the_field_else_the_date_or_copyright() {
        assert_eq!(song_year(Some(1986), &["© 1991"]), Some(1986));
        assert_eq!(
            song_year(None, &["", "c 1991 Queen Music Ltd."]),
            Some(1991)
        );
        assert_eq!(song_year(None, &["2001-05-04"]), Some(2001));
        assert_eq!(
            song_year(None, &["© 1988 EMI", "1975"]),
            Some(1988),
            "first text first"
        );
        // Not a year: too long, too old, in the future; then the next one.
        assert_eq!(
            song_year(None, &["ISBN 978123", "1850", "2999 1999"]),
            Some(1999)
        );
        assert_eq!(song_year(Some(12), &["no year"]), None);
        assert_eq!(song_year(None, &[]), None);
    }

    #[test]
    fn an_abc_tune_gives_its_metadata_and_melody() {
        let entry = build_entry(fixture("../guitarpro/tests/fixtures/abc/waltz.abc"));
        assert_eq!(entry.format, "abc");
        let record = entry.outcome.expect("readable");
        assert_eq!(record.title, "Amazing Grace");
        assert_eq!(record.author.as_deref(), Some("Trad."));
        assert_eq!(record.tracks.len(), 1);
    }

    #[test]
    fn a_copyright_year_is_read_from_a_real_file() {
        let record = build_entry(fixture("dotted-gliss.gp3"))
            .outcome
            .expect("readable");
        assert_eq!(record.album.as_deref(), Some("Innuendo"));
        assert_eq!(record.year, Some(1991));
    }

    #[test]
    fn a_gp5_file_gives_its_metadata_and_tracks() {
        let entry = build_entry(fixture("Demo v5.gp5"));
        assert_eq!(entry.format, "gp5");
        let record = entry.outcome.expect("readable");
        assert!(!record.title.is_empty());
        assert!(record.measure_count > 0);
        assert_eq!(record.tracks.len(), 5);
        let melody = &record.tracks[2];
        assert_eq!(melody.name, "Melody");
        assert_eq!(melody.has_lyrics, Some(true));
        let drums = &record.tracks[4];
        assert!(drums.is_percussion);
        assert_eq!(
            (drums.instrument.as_str(), drums.family.as_str()),
            ("Drums", "Drums")
        );
        let rhythm = &record.tracks[0];
        assert!(rhythm.has_tab);
        assert_eq!(rhythm.family, "Guitar");
        assert_eq!(rhythm.tuning_name.as_deref(), Some("Standard"));
        assert_eq!(record.tracks[3].family, "Bass");
        // What the tracks need of an instrument: within its strings and
        // the guitar's range; the drums nothing.
        assert!(
            rhythm
                .strings_used
                .is_some_and(|used| (1..=rhythm.string_count).contains(&used)),
            "{rhythm:?}"
        );
        let (Some(low), Some(high)) = (rhythm.pitch_low, rhythm.pitch_high) else {
            panic!("a range: {rhythm:?}");
        };
        assert!((40..=high).contains(&low) && high <= 100, "{low}–{high}");
        assert_eq!(
            (drums.strings_used, drums.pitch_low, drums.pitch_high),
            (None, None, None)
        );
        assert!(record.fingerprint.note_hist.iter().any(|count| *count > 0));
        // Pitched tracks get a melody line, the drums none.
        assert!(
            melody
                .melody
                .as_ref()
                .is_some_and(|line| !line.pitches.is_empty())
        );
        assert_eq!(drums.melody, None);
        // Every pitched track has a style, the drums none.
        assert_eq!(drums.style, None);
        let melody_style = melody.style.expect("a style");
        assert!(melody_style.single > 0.5, "{melody_style:?}");
        // Guitar and bass tracks get an effort (19.3), the drums none.
        let rhythm = &record.tracks[0];
        assert!(
            rhythm
                .effort
                .is_some_and(|effort| effort.score > 0.0 && effort.level.is_some())
        );
        assert!(record.tracks[3].effort.is_some());
        assert_eq!(drums.effort, None);
        // Pitched tracks get their bars (20.5), the drums none.
        assert!(record.tracks[0].bars.len() > 4);
        assert!(drums.bars.is_empty());
    }

    #[test]
    fn the_same_song_has_the_same_bars_in_every_format() {
        let bars_of = |name: &str| -> Vec<Vec<guitarpro::analysis::bars::BarShape>> {
            build_entry(fixture(name))
                .outcome
                .unwrap_or_else(|err| panic!("{name}: {err}"))
                .tracks
                .into_iter()
                .map(|track| track.bars)
                .collect()
        };
        for (first, second) in [
            ("Chords.gp4", "Chords.gp5"),
            ("arpeggio.gp", "arpeggio.gpx"),
            ("barre.gp", "barre.gpx"),
        ] {
            let bars = bars_of(first);
            assert!(bars.iter().any(|track| !track.is_empty()), "{first}");
            assert_eq!(bars, bars_of(second), "{first} / {second}");
        }
    }

    #[test]
    fn an_unreadable_file_keeps_its_error() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("broken.gp5");
        std::fs::write(&path, b"not a guitar pro file")?;
        let entry = build_entry(Candidate::stat(&path)?);
        assert_eq!(entry.format, "gp5");
        // The parser's own message (the path is the row's key).
        let error = entry.outcome.expect_err("unreadable");
        assert!(error.contains("EOF"), "{error}");
        Ok(())
    }

    #[test]
    fn a_file_over_the_track_limit_keeps_its_error() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("wide.gp5");
        let mut song =
            crate::service::score_file::load_file_from_disk(&fixture("Demo v5.gp5").path)?.song;
        let track = song.tracks[0].clone();
        song.tracks = vec![track; 256];
        std::fs::write(&path, song.write((5, 1, 0), None)?)?;
        let error = build_entry(Candidate::stat(&path)?)
            .outcome
            .expect_err("too many tracks");
        assert!(error.contains("256 tracks"), "{error}");
        Ok(())
    }

    #[test]
    fn empty_texts_become_none() {
        assert_eq!(non_empty(Some("  ")), None);
        assert_eq!(non_empty(None), None);
        assert_eq!(non_empty(Some(" Queen ")), Some("Queen".to_owned()));
    }
}
