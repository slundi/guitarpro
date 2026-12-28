use std::io::IsTerminal;

use bpaf::Bpaf;
use guitarpro::analysis::mood::{Busy, Mood, mood_color, score_mood};
use guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score;

use crate::loader::load_song_and_score;

/// The widest a track's name is printed.
const NAME_WIDTH: usize = 20;
/// The most columns a strip is printed on.
const MAX_WIDTH: usize = 1000;

/// Print where each track plays over the song, or its mood
#[derive(Bpaf, Debug)]
#[bpaf(command("timeline"))]
pub struct TimelineArgs {
    /// Print the moodbar: energy as brightness, register as hue
    #[bpaf(long, switch)]
    pub mood: bool,

    /// Columns the song is cut into
    #[bpaf(long, argument("N"), fallback(64), display_fallback)]
    pub width: usize,

    /// No colours: the moodbar shows the energy as block heights
    #[bpaf(long("no-color"), switch)]
    pub no_color: bool,

    /// Input score file
    #[bpaf(positional("PATH"))]
    pub input: String,
}

pub fn run(args: &TimelineArgs) -> anyhow::Result<()> {
    if !(1..=MAX_WIDTH).contains(&args.width) {
        anyhow::bail!("--width must be between 1 and {MAX_WIDTH}");
    }
    let (song, _format, score) = load_song_and_score(&args.input)?;
    let loaded = score.unwrap_or_else(|| legacy_song_to_loaded_score(&song));
    let mood = score_mood(&loaded.score, args.width);
    if mood.slices.is_empty() {
        println!("Nothing plays.");
        return Ok(());
    }
    if args.mood {
        let color = !args.no_color
            && std::env::var_os("NO_COLOR").is_none()
            && std::io::stdout().is_terminal();
        println!("{}", mood_line(&mood, color));
    } else {
        let names: Vec<&str> = loaded
            .score
            .tracks
            .iter()
            .map(|track| track.name.as_str())
            .collect();
        for line in presence_lines(&names, &mood) {
            println!("{line}");
        }
    }
    Ok(())
}

/// One row per track: its name, then how busy it is in each column.
fn presence_lines(names: &[&str], mood: &Mood) -> Vec<String> {
    let names: Vec<String> = names
        .iter()
        .map(|name| name.chars().take(NAME_WIDTH).collect())
        .collect();
    let width = names
        .iter()
        .map(|name| name.chars().count())
        .max()
        .unwrap_or(0);
    names
        .iter()
        .zip(&mood.tracks)
        .map(|(name, levels)| {
            let cells: String = levels
                .iter()
                .map(|level| match level {
                    Busy::Silent => '·',
                    Busy::Low => '▂',
                    Busy::Medium => '▄',
                    Busy::High => '▆',
                    Busy::Full => '█',
                })
                .collect();
            format!("{name:<width$}  {cells}")
        })
        .collect()
}

/// The moodbar: coloured full blocks, or heights by energy.
fn mood_line(mood: &Mood, color: bool) -> String {
    const HEIGHTS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let cells: String = mood
        .slices
        .iter()
        .map(|slice| {
            if slice.energy == 0 {
                " ".to_owned()
            } else if color {
                let [red, green, blue] = mood_color(slice.energy, slice.register);
                format!("\x1b[38;2;{red};{green};{blue}m█")
            } else {
                HEIGHTS[usize::from(slice.energy - 1) * HEIGHTS.len() / 255].to_string()
            }
        })
        .collect();
    if color {
        format!("{cells}\x1b[0m")
    } else {
        cells
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use guitarpro::analysis::mood::MoodSlice;

    fn mood() -> Mood {
        let slice = |energy| MoodSlice {
            energy,
            register: 1,
            ..MoodSlice::default()
        };
        Mood {
            slices: vec![slice(0), slice(1), slice(255)],
            tracks: vec![
                vec![Busy::Silent, Busy::Low, Busy::Full],
                vec![Busy::Medium, Busy::High, Busy::Silent],
            ],
            seconds: 3.0,
        }
    }

    #[test]
    fn a_row_per_track_aligned() {
        assert_eq!(
            presence_lines(&["Lead", "A very long bass track name"], &mood()),
            ["Lead                  ·▂█", "A very long bass tra  ▄▆·"]
        );
    }

    #[test]
    fn the_moodbar_with_and_without_colours() {
        assert_eq!(mood_line(&mood(), false), " ▁█");
        assert_eq!(
            mood_line(&mood(), true),
            " \x1b[38;2;33;21;58m█\x1b[38;2;110;70;190m█\x1b[0m"
        );
    }
}
