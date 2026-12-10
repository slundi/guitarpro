use std::collections::HashMap;

use anyhow::Context;
use bpaf::Bpaf;
use serde::Serialize;

use guitarpro::{
    analysis::fingering::{FingerAssignment, FingerRole, suggest_fingering, voice_onsets},
    convert::optimized::legacy::legacy_song_to_loaded_score,
    model::optimized::{
        global::{InstrumentKind, MeasureIndex, Score},
        note::Finger,
        timeline::MeasureDef,
        track::{MeasureData, Track},
    },
};

use crate::loader::load_song;

/// Compute and display left-hand guitar fingering for tab tracks
#[derive(Bpaf, Debug)]
#[bpaf(command("fingering"))]
pub struct FingeringArgs {
    /// Input Guitar Pro file (.gp3/.gp4/.gp5/.gp/.gpx)
    #[bpaf(short, long, argument("PATH"))]
    pub input: String,

    /// Filter by track name (case-insensitive substring match)
    #[bpaf(long, argument("NAME"))]
    pub track: Option<String>,

    /// Output JSON instead of human-readable text
    #[bpaf(long, switch)]
    pub json: bool,

    /// Persist finger assignments into the optimized model and write to this path (.score JSON)
    #[bpaf(long, argument("PATH"))]
    pub annotate: Option<String>,

    /// Force starting hand position (fret number; not yet implemented in the underlying algorithm)
    // parsed for forward-compat; not yet wired into the fingering algorithm
    #[bpaf(long, argument("FRET"))]
    #[allow(dead_code)]
    pub position: Option<u8>,
}

// ─── JSON output types ──────────────────────────────────────────────────────

#[derive(Serialize)]
struct JsonOutput {
    file: String,
    tracks: Vec<JsonTrack>,
}

#[derive(Serialize)]
struct JsonTrack {
    name: String,
    measures: Vec<JsonMeasure>,
}

#[derive(Serialize)]
struct JsonMeasure {
    measure: u16, // 1-based
    assignments: Vec<JsonAssignment>,
}

#[derive(Serialize)]
struct JsonAssignment {
    /// Ticks from the bar start, 960 per quarter.
    onset: u32,
    /// As the file numbers its strings.
    string: i8,
    fret: i16,
    finger: u8,
    role: &'static str,
    position_shift: bool,
}

// ─── Entry point ────────────────────────────────────────────────────────────

pub fn run(args: &FingeringArgs) -> anyhow::Result<()> {
    let (song, _fmt) = load_song(&args.input)?;
    let loaded = legacy_song_to_loaded_score(&song);

    let filter = args.track.as_deref().map(|s| s.to_lowercase());

    let matching_indices: Vec<usize> = loaded
        .score
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| {
            filter
                .as_deref()
                .is_none_or(|f| t.name.to_lowercase().contains(f))
        })
        .map(|(i, _)| i)
        .collect();

    if matching_indices.is_empty() {
        anyhow::bail!("No tracks match the filter");
    }

    if args.json {
        let mut out = JsonOutput {
            file: args.input.clone(),
            tracks: Vec::new(),
        };
        for &idx in &matching_indices {
            let track = &loaded.score.tracks[idx];
            let all_assignments = fingering_of(&loaded.score, track);
            out.tracks.push(build_json_track(
                &track.name,
                &track.measures,
                &all_assignments,
            ));
        }
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }

    // ── Human-readable output ────────────────────────────────────────────────
    for &idx in &matching_indices {
        let track = &loaded.score.tracks[idx];
        let all_assignments = fingering_of(&loaded.score, track);

        println!("Track: {}", track.name);
        for (mdata, measure_assignments) in track.measures.values().zip(all_assignments.iter()) {
            if measure_assignments.is_empty() {
                continue;
            }
            print_measure(mdata.measure_index.0 + 1, measure_assignments);
        }
        println!();
    }

    // ── --annotate: persist assignments and write .score JSON ────────────────
    if let Some(out_path) = &args.annotate {
        // Re-convert so we can mutate freely
        let mut loaded_mut = legacy_song_to_loaded_score(&song);

        for &idx in &matching_indices {
            let track = &loaded_mut.score.tracks[idx];
            // Collect assignments with immutable borrow first
            let all_assignments = fingering_of(&loaded_mut.score, track);
            // Build lookup per measure_index
            let assignment_map: HashMap<MeasureIndex, &[FingerAssignment]> = track
                .measures
                .keys()
                .copied()
                .zip(all_assignments.iter().map(|v| v.as_slice()))
                .collect();

            // Now mutate
            let score = &mut loaded_mut.score;
            let timeline = &score.timeline;
            for (midx, mdata) in score.tracks[idx].measures.iter_mut() {
                if let Some(assignments) = assignment_map.get(midx) {
                    apply_fingers(mdata, assignments, timeline);
                }
            }
        }

        let json = serde_json::to_string_pretty(&loaded_mut.score)
            .context("Failed to serialize annotated score")?;
        std::fs::write(out_path, json).with_context(|| format!("Failed to write '{out_path}'"))?;
        eprintln!("Wrote annotated score to '{out_path}'");
    }

    Ok(())
}

// ─── Helpers ────────────────────────────────────────────────────────────────

/// The suggested fingering of each bar of `track`; nothing for a track
/// without tab (drums, keys…).
fn fingering_of(score: &Score, track: &Track) -> Vec<Vec<FingerAssignment>> {
    let measures: Vec<&MeasureData> = track.measures.values().collect();
    match score
        .instruments
        .get(usize::from(track.instrument.0))
        .map(|instrument| &instrument.kind)
    {
        Some(kind @ InstrumentKind::Stringed { string_count, .. }) if *string_count > 0 => {
            suggest_fingering(&measures, &score.timeline, kind.string_order())
        }
        _ => vec![Vec::new(); measures.len()],
    }
}

fn build_json_track(
    name: &str,
    measure_map: &std::collections::BTreeMap<MeasureIndex, MeasureData>,
    all_assignments: &[Vec<FingerAssignment>],
) -> JsonTrack {
    let mut measures = Vec::new();
    for (mdata, measure_assignments) in measure_map.values().zip(all_assignments.iter()) {
        if measure_assignments.is_empty() {
            continue;
        }
        measures.push(JsonMeasure {
            measure: mdata.measure_index.0 + 1,
            assignments: measure_assignments
                .iter()
                .map(|a| JsonAssignment {
                    onset: a.onset,
                    string: a.string,
                    fret: a.fret,
                    finger: a.finger,
                    role: role_str(a.role),
                    position_shift: a.position_shift,
                })
                .collect(),
        });
    }
    JsonTrack {
        name: name.to_owned(),
        measures,
    }
}

fn role_str(role: FingerRole) -> &'static str {
    match role {
        FingerRole::Single => "single",
        FingerRole::BarreAnchor => "barre_anchor",
        FingerRole::BarreMember => "barre_member",
    }
}

fn print_measure(measure_number: u16, assignments: &[FingerAssignment]) {
    let has_shift = assignments.iter().any(|a| a.position_shift);
    let suffix = if has_shift { "  [position shift]" } else { "" };
    println!("  Measure {measure_number}:{suffix}");

    // Collect all strings present, sorted
    let mut strings: Vec<i8> = assignments.iter().map(|a| a.string).collect();
    strings.sort_unstable();
    strings.dedup();

    for s in strings {
        let notes: Vec<_> = assignments.iter().filter(|a| a.string == s).collect();
        let pairs: Vec<String> = notes
            .iter()
            .map(|a| {
                let role_tag = match a.role {
                    FingerRole::BarreAnchor => " (barre)",
                    FingerRole::BarreMember => " (barre)",
                    FingerRole::Single => "",
                };
                format!("fret {:2} → {}{}", a.fret, finger_name(a.finger), role_tag)
            })
            .collect();
        println!("    str {s}: {}", pairs.join("  |  "));
    }
}

fn finger_name(f: u8) -> &'static str {
    match f {
        1 => "index",
        2 => "middle",
        3 => "ring",
        4 => "pinky",
        _ => "?",
    }
}

/// Write computed finger assignments into `Note.left_finger` for the note
/// with the same onset, string and fret (a note played again in the bar may
/// get another finger).
fn apply_fingers(
    measure: &mut MeasureData,
    assignments: &[FingerAssignment],
    timeline: &[MeasureDef],
) {
    // Build (onset, string, fret) → Finger lookup
    let lookup: HashMap<(u32, i8, i16), Finger> = assignments
        .iter()
        .map(|a| ((a.onset, a.string, a.fret), finger_from_u8(a.finger)))
        .collect();

    let measure_index = measure.measure_index;
    for voice in measure.voices.values_mut() {
        let onsets = voice_onsets(voice, measure_index, timeline);
        for (beat, onset) in voice.beats.iter_mut().zip(onsets) {
            for note in &mut beat.notes {
                if let (Some(string), Some(fret)) = (note.string, note.fret) {
                    let key = (onset, string as i8, i16::from(fret));
                    if let Some(&finger) = lookup.get(&key) {
                        note.left_finger = Some(finger);
                    }
                }
            }
        }
    }
}

fn finger_from_u8(f: u8) -> Finger {
    match f {
        1 => Finger::Index,
        2 => Finger::Middle,
        3 => Finger::Ring,
        4 => Finger::Pinky,
        _ => Finger::Open,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_path(name: &str) -> String {
        format!("{}/../test/{name}", env!("CARGO_MANIFEST_DIR"))
    }

    fn loaded(name: &str) -> anyhow::Result<guitarpro::model::optimized::LoadedScore> {
        let (song, _) = load_song(&test_path(name))?;
        Ok(legacy_song_to_loaded_score(&song))
    }

    #[test]
    fn a_track_without_tab_gets_no_fingering() -> anyhow::Result<()> {
        let loaded = loaded("all-percussion.gp5")?;
        let track = &loaded.score.tracks[0];
        let fingering = fingering_of(&loaded.score, track);
        assert_eq!(fingering.len(), track.measures.len());
        assert!(fingering.iter().all(Vec::is_empty));
        Ok(())
    }

    #[test]
    fn annotate_writes_each_finger_on_the_note_at_its_onset() -> anyhow::Result<()> {
        let mut loaded = loaded("fingering.gp5")?;
        let fingering = fingering_of(&loaded.score, &loaded.score.tracks[0]);
        let first_bar = fingering.first().cloned().unwrap_or_default();
        assert!(!first_bar.is_empty());
        let score = &mut loaded.score;
        let timeline = &score.timeline;
        let Some(measure) = score.tracks[0].measures.values_mut().next() else {
            anyhow::bail!("no bar");
        };
        apply_fingers(measure, &first_bar, timeline);
        // Each assignment landed on the note of its beat: the beats are
        // quarters, so the onset tells which.
        let Some(voice) = measure.voices.get(&0) else {
            anyhow::bail!("no voice");
        };
        for assignment in &first_bar {
            let beat = &voice.beats[(assignment.onset / 960) as usize];
            let note = beat.notes.iter().find(|note| {
                note.string.map(i8::try_from) == Some(Ok(assignment.string))
                    && note.fret.map(i16::from) == Some(assignment.fret)
            });
            assert_eq!(
                note.and_then(|note| note.left_finger),
                Some(finger_from_u8(assignment.finger)),
                "{assignment:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn run_prints_and_annotates() -> anyhow::Result<()> {
        let annotated = std::env::temp_dir().join(format!(
            "guitar-io-fingering-{}.score.json",
            std::process::id()
        ));
        let args = |json: bool| FingeringArgs {
            input: test_path("fingering.gp5"),
            track: Some("track".to_owned()),
            json,
            annotate: (!json).then(|| annotated.to_string_lossy().into_owned()),
            position: None,
        };
        run(&args(true))?;
        run(&args(false))?;
        let written = std::fs::read_to_string(&annotated)?;
        std::fs::remove_file(&annotated)?;
        assert!(written.contains("\"left_finger\": \"Index\""));
        let mut no_match = args(true);
        no_match.track = Some("no such track".to_owned());
        assert!(run(&no_match).is_err());
        Ok(())
    }
}
