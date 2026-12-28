//! What `GET /api/score/:id/info` tells about an open score: its metadata,
//! markers, audio and, per track, the 10.1 content indicators.

use serde::Serialize;

use guitarpro::model::optimized::global::Score;
use guitarpro::model::optimized::track::Track;

use super::index::family::instrument_family;
use super::index::record::analysed_effort;
use super::score_file::LoadedFile;
use super::track_info;
use super::track_style::{PlayingStyle, track_style};
use crate::store::index::effort::{self, EffortLevel, TrackEffort};
use crate::store::userdata::favorite_tracks::FavoriteTrack;
use guitarpro::analysis::mood::{MOOD_SLICES, score_mood};

#[derive(Serialize)]
pub struct ScoreInfo {
    /// The session's file name (as uploaded or opened), e.g. for keeping
    /// per-file preferences in the browser.
    file_name: String,
    /// Where the file was opened from on disk; `null` for an upload.
    pub path: Option<String>,
    /// The file is one of the user's favorites.
    pub favorite: bool,
    /// Its tracks starred in the score tab, in track order: a fresh open
    /// shows the first.
    pub favorite_tracks: Vec<FavoriteTrack>,
    title: String,
    artist: Option<String>,
    album: Option<String>,
    tempo: f32,
    time_signature: TimeSigInfo,
    tracks: Vec<TrackInfo>,
    markers: Vec<MarkerInfo>,
    /// The moodbar over the song as played; empty when nothing plays.
    mood: Vec<MoodSliceInfo>,
    /// Whether the score bundles a backing-track audio file (GP8 feature).
    has_audio: bool,
    /// SyncPoint anchors (bar → audio frame offset), when present.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    sync_points: Vec<SyncPointInfo>,
}

/// One slice of the moodbar (see `guitarpro::analysis::mood`).
#[derive(Serialize)]
pub struct MoodSliceInfo {
    energy: u8,
    register: u8,
    /// The bar (1-based) and repeat pass playing there, to jump to.
    bar: u32,
    pass: u8,
}

fn mood_slices(score: &Score) -> Vec<MoodSliceInfo> {
    score_mood(score, MOOD_SLICES)
        .slices
        .into_iter()
        .map(|slice| MoodSliceInfo {
            energy: slice.energy,
            register: slice.register,
            bar: u32::from(slice.bar) + 1,
            pass: slice.pass,
        })
        .collect()
}

#[derive(Serialize)]
pub struct SyncPointInfo {
    bar: i32,
    bar_occurrence: i32,
    frame_offset: Option<i64>,
    modified_tempo: Option<f64>,
}

#[derive(Serialize)]
pub struct MarkerInfo {
    measure: u16,
    title: String,
}

#[derive(Serialize)]
pub struct TimeSigInfo {
    numerator: u8,
    denominator: u8,
}

#[derive(Serialize, Debug)]
pub struct TrackInfo {
    index: u8,
    name: String,
    string_count: u8,
    /// MIDI note numbers, low string first (e.g. [40,45,50,55,59,64] for standard guitar)
    tuning: Vec<i16>,
    /// The tuning's name ("Standard", "Drop D", …); `null` when not a known one.
    tuning_name: Option<&'static str>,
    /// Capo fret, 0 for none.
    capo: u8,
    is_percussion: bool,
    /// Stringed, so shown as tablature too.
    has_tab: bool,
    /// `null` when the format's lyrics aren't read (MuseScore).
    has_lyrics: Option<bool>,
    /// A chord symbol or diagram on some beat. `null` when the format's
    /// chords aren't read (none today).
    has_chords: Option<bool>,
    /// Measures the track sounds in (a note that isn't a rest, a tied-over
    /// note, or a `%` measure repeat).
    filled_measures: u16,
    /// `filled_measures` over the song's measures (0–1).
    fill_ratio: f32,
    /// The filled measures as inclusive 1-based ranges, e.g. `[[1, 32], [57, 64]]`.
    occupancy: Vec<[u16; 2]>,
    /// How the track is played (shares); `null` for drums and silent tracks.
    style: Option<PlayingStyle>,
    /// The fretting-hand effort (19.3); `null` but for a guitar or bass tab
    /// track with a note.
    effort: Option<TrackEffort>,
    /// Each bar it's played on, with its effort: the timeline's shading
    /// (computed at open, not indexed). Empty without an effort.
    effort_bars: Vec<BarEffortInfo>,
}

/// A bar's fretting-hand effort: its beats' mean, and the level it would
/// give a track.
#[derive(Serialize, Debug, Clone, Copy, PartialEq)]
pub struct BarEffortInfo {
    /// 1-based.
    bar: u16,
    effort: f32,
    level: EffortLevel,
}

/// The effort of a track of `family` and of each of its bars.
fn efforts(
    score: &Score,
    track: &Track,
    family: &str,
    has_tab: bool,
) -> (Option<TrackEffort>, Vec<BarEffortInfo>) {
    let Some(analysed) = analysed_effort(score, track, family, has_tab) else {
        return (None, Vec::new());
    };
    let bars = analysed
        .bars
        .iter()
        .filter_map(|bar| {
            Some(BarEffortInfo {
                bar: bar.bar.0.saturating_add(1),
                effort: bar.mean,
                level: effort::level(family, bar.mean)?,
            })
        })
        .collect();
    (TrackEffort::from_analysis(family, &analysed), bars)
}

/// The `/info` track list of a session.
pub(crate) fn track_infos(loaded: &LoadedFile) -> Vec<TrackInfo> {
    let score = &loaded.score.score;
    let measure_count = u16::try_from(score.timeline.len()).unwrap_or(u16::MAX);
    let lyrics_detected = track_info::lyrics_detected(&loaded.ext);
    score
        .tracks
        .iter()
        .enumerate()
        .map(|(index, track)| {
            let facts = track_info::instrument_facts(score, track);
            let occupancy = track_info::occupancy(track, measure_count);
            let program = score
                .instruments
                .get(usize::from(track.instrument.0))
                .map_or(0, |instrument| instrument.midi_program);
            let family = instrument_family(program, facts.is_percussion);
            let (effort, effort_bars) = efforts(score, track, family, facts.has_tab);
            TrackInfo {
                index: u8::try_from(index).unwrap_or(u8::MAX),
                name: track.name.clone(),
                string_count: facts.string_count,
                tuning: facts.tuning,
                tuning_name: facts.tuning_name,
                capo: facts.capo,
                is_percussion: facts.is_percussion,
                has_tab: facts.has_tab,
                has_lyrics: lyrics_detected.then(|| track_info::track_has_lyrics(score, index)),
                has_chords: Some(track_info::track_has_chords(track)),
                filled_measures: occupancy.filled_measures,
                fill_ratio: occupancy.fill_ratio,
                occupancy: occupancy.ranges,
                style: track_style(score, track),
                effort,
                effort_bars,
            }
        })
        .collect()
}

/// The `/info` of a session (`favorite` left `false`).
pub fn score_info(loaded: &LoadedFile) -> ScoreInfo {
    let meta = &loaded.score.score.metadata;
    let tracks = track_infos(loaded);

    let markers: Vec<MarkerInfo> = loaded
        .score
        .score
        .timeline
        .iter()
        .filter_map(|md| {
            md.marker.as_ref().map(|m| MarkerInfo {
                measure: md.index.0 + 1, // 1-based
                title: m.label.clone(),
            })
        })
        .collect();

    ScoreInfo {
        file_name: loaded.file_name.clone(),
        path: loaded
            .source_path
            .as_deref()
            .and_then(|path| path.to_str())
            .map(str::to_owned),
        favorite: false,
        favorite_tracks: Vec::new(),
        title: meta.title.clone(),
        artist: meta.artist.clone(),
        album: meta.album.clone(),
        tempo: meta.master_tempo,
        time_signature: TimeSigInfo {
            numerator: meta.time_signature.numerator,
            denominator: meta.time_signature.denominator,
        },
        tracks,
        markers,
        mood: mood_slices(&loaded.score.score),
        has_audio: loaded.song.backing_track_audio.is_some(),
        sync_points: loaded
            .song
            .sync_points
            .iter()
            .map(|sp| SyncPointInfo {
                bar: sp.bar_index,
                bar_occurrence: sp.bar_occurrence,
                frame_offset: sp.frame_offset,
                modified_tempo: sp.modified_tempo,
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::score_file::load_file_from_disk;
    use guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score;

    fn fixture(name: &str) -> LoadedFile {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test")
            .join(name);
        load_file_from_disk(&path).unwrap_or_else(|err| panic!("{name}: {err:#}"))
    }

    fn infos(name: &str) -> Vec<TrackInfo> {
        track_infos(&fixture(name))
    }

    #[test]
    fn demo_tracks_report_their_content() {
        let tracks = infos("Demo v5.gp5");
        assert_eq!(tracks.len(), 5);
        let (rhythm, melody, bass, drums) = (&tracks[0], &tracks[2], &tracks[3], &tracks[4]);

        assert_eq!(rhythm.has_chords, Some(true));
        assert_eq!(rhythm.has_lyrics, Some(false));
        assert_eq!(
            rhythm.tuning,
            vec![40, 45, 50, 55, 59, 64],
            "low string first"
        );
        assert_eq!(rhythm.tuning_name, Some("Standard"));
        assert!(rhythm.has_tab && !rhythm.is_percussion);

        // GP5 lyrics bound to track 3 (1-based).
        assert_eq!(melody.has_lyrics, Some(true));
        assert_eq!(melody.has_chords, Some(false));

        assert_eq!(bass.tuning, vec![28, 33, 38, 43]);
        assert_eq!(bass.tuning_name, Some("Standard"));
        assert_eq!(bass.string_count, 4);

        assert!(drums.is_percussion && !drums.has_tab);
        assert_eq!(drums.string_count, 0);
        assert!(drums.tuning.is_empty());
        assert_eq!(drums.tuning_name, None);
    }

    #[test]
    fn guitar_and_bass_tracks_get_an_effort_and_their_bars_one() {
        let tracks = infos("Demo v5.gp5");
        let (rhythm, melody, bass, drums) = (&tracks[0], &tracks[2], &tracks[3], &tracks[4]);
        let effort = rhythm.effort.expect("the rhythm guitar's effort");
        assert!(effort.score > 0.0 && effort.level.is_some(), "{effort:?}");
        assert_eq!(usize::from(effort.bars), rhythm.effort_bars.len());
        // Bars are 1-based, in order; the hardest one is among them.
        assert!(
            rhythm
                .effort_bars
                .windows(2)
                .all(|pair| pair[0].bar < pair[1].bar)
        );
        assert!(rhythm.effort_bars.iter().all(|bar| bar.bar >= 1));
        let hardest = effort.hardest_bar.map(|bar| bar + 1);
        let found = rhythm
            .effort_bars
            .iter()
            .find(|bar| Some(bar.bar) == hardest);
        assert!(found.is_some_and(|bar| (bar.effort - effort.hardest).abs() < 1e-5));
        assert!(bass.effort.is_some_and(|effort| effort.level.is_some()));
        // The melody is a tab for a choir: not fretted, no effort.
        assert!(melody.has_tab);
        assert_eq!((melody.effort, melody.effort_bars.len()), (None, 0));
        assert_eq!((drums.effort, drums.effort_bars.len()), (None, 0));
    }

    #[test]
    fn a_solo_part_fills_few_measures() {
        let tracks = infos("Demo v5.gp5");
        let melody = &tracks[2];
        assert_eq!(melody.filled_measures, 3);
        assert!((melody.fill_ratio - 3.0 / 49.0).abs() < 1e-6);
        let covered: u16 = melody
            .occupancy
            .iter()
            .map(|[first, last]| last - first + 1)
            .sum();
        assert_eq!(covered, melody.filled_measures);
        assert!(
            melody
                .occupancy
                .windows(2)
                .all(|pair| pair[0][1] + 1 < pair[1][0]),
            "ranges are ordered and apart: {:?}",
            melody.occupancy
        );
        // The rhythm guitar plays much more of the song.
        assert!(tracks[0].filled_measures > melody.filled_measures);
    }

    #[test]
    fn gp7_tunings_are_named() {
        let bass = &infos("slur-notes-effect-mask.gp")[0];
        assert_eq!((bass.string_count, bass.tuning_name), (4, Some("Standard")));
        assert_eq!(
            infos("beams-stems-ledger-lines.gp")[0].tuning_name,
            Some("DADGAD")
        );
        assert_eq!(infos("fret-diagram.gp")[0].tuning_name, Some("Standard"));
        assert_eq!(infos("fret-diagram.gp")[0].string_count, 7);
        assert_eq!(infos("high-pitch.gp")[0].tuning_name, None);
    }

    #[test]
    fn gp7_chords_and_lyrics_are_detected() {
        assert_eq!(infos("fret-diagram.gp")[0].has_chords, Some(true));
        assert_eq!(infos("test.gp")[0].has_lyrics, Some(true));
        let plain = &infos("let-ring.gp")[0];
        assert_eq!(
            (plain.has_lyrics, plain.has_chords),
            (Some(false), Some(false))
        );
        assert_eq!(plain.fill_ratio, 1.0);
        assert_eq!(plain.occupancy, vec![[1, 1]]);
    }

    #[test]
    fn mscz_sessions_cannot_tell_lyrics() {
        let mut loaded = fixture("test.gp");
        loaded.ext = "mscz".to_string();
        let tracks = track_infos(&loaded);
        assert_eq!(tracks[0].has_lyrics, None);
        assert_eq!(tracks[0].has_chords, Some(false));
    }

    #[test]
    fn capo_comes_from_the_track() {
        let source = fixture("let-ring.gp");
        let mut song = source.song.clone();
        song.tracks[0].offset = 3;
        let score = legacy_song_to_loaded_score(&song);
        let loaded = LoadedFile::new(
            source.bytes.clone(),
            song,
            score,
            source.file_name.clone(),
            source.ext.clone(),
            Some((7, 0, 0)),
        );
        assert_eq!(track_infos(&loaded)[0].capo, 3);
        assert_eq!(infos("let-ring.gp")[0].capo, 0);
    }

    #[test]
    fn track_info_json_shape() {
        let json = serde_json::to_value(&infos("Demo v5.gp5")[4]).expect("serialize");
        for key in [
            "index",
            "name",
            "string_count",
            "tuning",
            "tuning_name",
            "capo",
            "is_percussion",
            "has_tab",
            "has_lyrics",
            "has_chords",
            "filled_measures",
            "fill_ratio",
            "occupancy",
            "style",
            "effort",
            "effort_bars",
        ] {
            assert!(json.get(key).is_some(), "missing {key}: {json}");
        }
        assert!(json["tuning_name"].is_null());
        assert!(json["occupancy"].is_array());
        // Track 4 is the drums: no style.
        assert!(json["style"].is_null());
        let rhythm = serde_json::to_value(&infos("Demo v5.gp5")[0]).expect("serialize");
        for key in ["single", "chords", "arpeggios", "thumb_bass"] {
            assert!(rhythm["style"][key].is_number(), "{key}: {rhythm}");
        }
        for key in [
            "score",
            "level",
            "bars",
            "hardest_bar",
            "hardest",
            "drivers",
        ] {
            assert!(rhythm["effort"].get(key).is_some(), "{key}: {rhythm}");
        }
        let bar = &rhythm["effort_bars"][0];
        assert!(bar["bar"].is_number() && bar["effort"].is_number() && bar["level"].is_string());
    }
}
