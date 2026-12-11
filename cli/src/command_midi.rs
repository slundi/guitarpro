use std::path::Path;

use anyhow::Context;
use bpaf::Bpaf;

use guitarpro::{
    audio::midi_export::{MidiExportOptions, score_to_midi},
    convert::optimized::legacy::legacy_song_to_loaded_score,
    model::optimized::global::Score,
};

use crate::loader::load_song_and_score;

/// Export a score as a Standard MIDI File (.mid), as it plays: repeats
/// and jumps unrolled, one MIDI track per score track
#[derive(Bpaf, Debug)]
#[bpaf(command("export-midi"))]
pub struct ExportMidiArgs {
    /// Input score file (.gp3/.gp4/.gp5/.gp/.gpx/.mscz)
    #[bpaf(short, long, argument("PATH"))]
    pub input: String,

    /// Output .mid file (default: the input's name with .mid)
    #[bpaf(short, long, argument("PATH"))]
    pub output: Option<String>,

    /// Tracks by 0-based index, in the order to write them (e.g. "2,0")
    #[bpaf(long("track-index"), argument("INDICES"))]
    pub track_index: Option<String>,

    /// Tracks by name (comma-separated, case-insensitive substring match),
    /// after those given by index
    #[bpaf(long, argument("NAMES"))]
    pub tracks: Option<String>,

    /// Write the lyrics of the tracks that sing them (lyric events)
    #[bpaf(long, switch)]
    pub lyrics: bool,

    /// Move every pitched note by this many semitones (drums stay); a
    /// negative one as --transpose=-3
    #[bpaf(long, argument("SEMITONES"), fallback(0))]
    pub transpose: i8,
}

pub fn run(args: &ExportMidiArgs) -> anyhow::Result<()> {
    let (song, _format, loaded) = load_song_and_score(&args.input)?;
    let score = match loaded {
        Some(loaded) => loaded.score,
        None => legacy_song_to_loaded_score(&song).score,
    };
    let tracks = picked_tracks(&score, args.track_index.as_deref(), args.tracks.as_deref())?;
    let options = MidiExportOptions {
        tracks,
        lyrics: args.lyrics,
        transpose: args.transpose,
        ..MidiExportOptions::default()
    };
    let bytes = score_to_midi(&score, &options)?;
    let output = args
        .output
        .clone()
        .unwrap_or_else(|| default_output(&args.input));
    std::fs::write(&output, &bytes).with_context(|| format!("cannot write '{output}'"))?;
    eprintln!("Written: {output}");
    Ok(())
}

/// `input` with the `.mid` extension.
fn default_output(input: &str) -> String {
    Path::new(input)
        .with_extension("mid")
        .to_string_lossy()
        .into_owned()
}

/// The tracks to write: those by index in the order given, then those
/// matching a name, in the score's order, each once. Empty (all tracks)
/// when neither is given.
fn picked_tracks(
    score: &Score,
    indices: Option<&str>,
    names: Option<&str>,
) -> anyhow::Result<Vec<usize>> {
    let count = score.tracks.len();
    let mut picked: Vec<usize> = Vec::new();
    for part in indices.into_iter().flat_map(|list| list.split(',')) {
        let part = part.trim();
        let index: usize = part
            .parse()
            .with_context(|| format!("invalid track index '{part}': must be a number"))?;
        if index >= count {
            anyhow::bail!("track index {index} out of range (the file has {count} track(s))");
        }
        if !picked.contains(&index) {
            picked.push(index);
        }
    }
    if let Some(names) = names {
        let needles: Vec<String> = names
            .split(',')
            .map(|name| name.trim().to_lowercase())
            .filter(|name| !name.is_empty())
            .collect();
        let before = picked.len();
        for (index, track) in score.tracks.iter().enumerate() {
            let name = track.name.to_lowercase();
            if needles.iter().any(|needle| name.contains(needle)) && !picked.contains(&index) {
                picked.push(index);
            }
        }
        if picked.len() == before && indices.is_none() {
            anyhow::bail!("no track matches '{names}'");
        }
    }
    Ok(picked)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_output_takes_the_input_name() {
        assert_eq!(default_output("dir/song.gp5"), "dir/song.mid");
        assert_eq!(default_output("song"), "song.mid");
    }
}
