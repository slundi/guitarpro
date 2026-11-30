use std::collections::HashMap;

use bpaf::Bpaf;
use guitarpro::analysis::section_form::{SectionFormOptions, TrackForm, section_form};
use serde::Serialize;

use crate::loader::load_song;

// ---------------------------------------------------------------------------
// CLI args
// ---------------------------------------------------------------------------

/// Detect musical form (verse/chorus/bridge/…) by section similarity
#[derive(Bpaf, Debug)]
#[bpaf(command("form"))]
pub struct FormArgs {
    /// Input score file
    #[bpaf(short, long, argument("PATH"))]
    pub input: String,

    /// Print results as JSON
    #[bpaf(long, switch)]
    pub json: bool,

    /// Restrict analysis to tracks whose name contains this substring (case-insensitive)
    #[bpaf(long, argument("NAME"))]
    pub track: Option<String>,

    /// Similarity threshold for coarse clustering, 0.0–1.0 (default: 0.75)
    #[bpaf(long, argument("NUM"), fallback(0.75), display_fallback)]
    pub threshold: f64,

    /// Similarity threshold above which a section is treated as an exact (non-variant)
    /// repetition of its cluster exemplar, 0.0–1.0 (default: 0.90)
    #[bpaf(long, argument("NUM"), fallback(0.90), display_fallback)]
    pub variant_threshold: f64,

    /// Minimum bars per auto-detected section (default: 2)
    #[bpaf(long, argument("N"), fallback(2), display_fallback)]
    pub min_section: usize,

    /// Fixed-window size for fallback segmentation when no markers or repeats are
    /// present (default: 0 = auto)
    #[bpaf(long, argument("N"), fallback(0), display_fallback)]
    pub window: usize,
}

// ---------------------------------------------------------------------------
// Entry point — the analysis is `guitarpro::analysis::section_form`, shared
// with the web viewer's form overlay.
// ---------------------------------------------------------------------------

pub fn run(args: &FormArgs) -> anyhow::Result<()> {
    let (song, _fmt) = load_song(&args.input)?;
    if song.measure_headers.is_empty() {
        println!("No measures found.");
        return Ok(());
    }

    let options = SectionFormOptions {
        threshold: args.threshold,
        variant_threshold: args.variant_threshold,
        min_section: args.min_section,
        window: args.window,
    };
    let track_forms = section_form(&song, &options, args.track.as_deref());

    if track_forms.is_empty() {
        println!("No matching tracks found.");
        return Ok(());
    }

    if args.json {
        print_json(&args.input, track_forms)?;
    } else {
        print_text(&args.input, &track_forms, song.measure_headers.len());
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Text output
// ---------------------------------------------------------------------------

fn print_text(path: &str, track_forms: &[TrackForm], total_bars: usize) {
    println!("=== Form Detection: {} ===\n", path);

    for track_form in track_forms {
        println!("Track: {}  ({} bars)", track_form.name, total_bars);
        println!("Form:  {}", track_form.form_line("  "));
        println!();

        // Section table: the occurrences of each label, in order of first
        // appearance.
        let mut label_info: Vec<(String, Vec<(usize, usize)>)> = Vec::new();
        let mut label_index: HashMap<String, usize> = HashMap::new();
        for section in &track_form.sections {
            let range = (section.bar_start, section.bar_end);
            if let Some(&index) = label_index.get(&section.label) {
                label_info[index].1.push(range);
            } else {
                label_index.insert(section.label.clone(), label_info.len());
                label_info.push((section.label.clone(), vec![range]));
            }
        }

        let label_width = label_info
            .iter()
            .map(|(label, _)| label.len())
            .max()
            .unwrap_or(1);
        let bar_digits = format!("{}", total_bars).len();

        for (label, ranges) in &label_info {
            let ranges_str: Vec<String> = ranges
                .iter()
                .map(|(first, last)| {
                    if first == last {
                        format!("bar {:>width$}", first, width = bar_digits)
                    } else {
                        format!(
                            "bars {:>width$}–{:<width$}",
                            first,
                            last,
                            width = bar_digits
                        )
                    }
                })
                .collect();
            println!(
                "  {:<width$}  {}",
                label,
                ranges_str.join(",  "),
                width = label_width
            );
        }
        println!();
    }
}

// ---------------------------------------------------------------------------
// JSON output
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct JsonOutput {
    file: String,
    tracks: Vec<TrackForm>,
}

fn print_json(path: &str, tracks: Vec<TrackForm>) -> anyhow::Result<()> {
    let out = JsonOutput {
        file: path.to_owned(),
        tracks,
    };
    println!("{}", serde_json::to_string_pretty(&out)?);
    Ok(())
}
