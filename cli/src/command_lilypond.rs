//! `export-lilypond`.

use bpaf::Bpaf;

use guitarpro::convert::lilypond::{score_to_lilypond, score_to_lilypond_detecting_chords};
use guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score;

use crate::drawing::{default_output, track_list, write};
use crate::loader::load_song_and_score;

/// Write tracks for LilyPond (.ly): notes, tabs, drums and lyrics to
/// engrave or edit there. What it leaves out is listed
#[derive(Bpaf, Debug)]
#[bpaf(command("export-lilypond"))]
pub struct ExportLilypondArgs {
    /// Input score file (.gp3/.gp4/.gp5/.gp/.gpx/.mscz)
    #[bpaf(short, long, argument("PATH"))]
    pub input: String,

    /// Output .ly file (default: the input's name with .ly)
    #[bpaf(short, long, argument("PATH"))]
    pub output: Option<String>,

    /// The tracks, by 0-based index, comma-separated (e.g. 0,2), or 'all'
    #[bpaf(
        long("track-index"),
        argument("INDICES"),
        fallback("all".to_string()),
        display_fallback
    )]
    pub track_index: String,

    /// Write the chords the notes make, instead of the file's ones
    #[bpaf(long("detect-chords"))]
    pub detect_chords: bool,
}

pub fn run(args: &ExportLilypondArgs) -> anyhow::Result<()> {
    let (song, _format, loaded) = load_song_and_score(&args.input)?;
    let score = match loaded {
        Some(loaded) => loaded.score,
        None => legacy_song_to_loaded_score(&song).score,
    };
    let tracks = track_list(Some(&args.track_index), score.tracks.len())?;
    let count = score.tracks.len();
    if let Some(index) = tracks.iter().find(|index| **index >= count) {
        anyhow::bail!("there is no track {index}: the score has {count} (from 0)");
    }
    let lilypond = if args.detect_chords {
        score_to_lilypond_detecting_chords(&score, &tracks)
    } else {
        score_to_lilypond(&score, &tracks)
    };
    for (feature, count) in lilypond.losses.iter() {
        eprintln!("Not in the LilyPond file: {feature} ({count})");
    }
    let output = args.output.clone();
    let output = output.unwrap_or_else(|| default_output(&args.input, "ly"));
    write(&output, lilypond.text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn export(tracks: &str) -> anyhow::Result<String> {
        let dir = tempfile::tempdir()?;
        let output = dir.path().join("out.ly");
        run(&ExportLilypondArgs {
            input: "../test/Demo v5.gp5".to_string(),
            output: Some(output.to_string_lossy().into_owned()),
            track_index: tracks.to_string(),
            detect_chords: false,
        })?;
        Ok(std::fs::read_to_string(output)?)
    }

    #[test]
    fn writes_the_asked_tracks() -> anyhow::Result<()> {
        let every = export("all")?;
        assert!(every.starts_with("\\version"));
        assert!(every.contains("trackBVoiceA"));
        let one = export("1")?;
        assert!(one.contains("% Track 2:") && !one.contains("trackB"));
        assert!(export("99").is_err());
        Ok(())
    }
}
