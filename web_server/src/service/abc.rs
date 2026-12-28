//! ABC text of an open score or a saved lick (Roadmap-abc phase 4): the
//! melody, and what of the score the tune doesn't have.

use guitarpro::convert::abc::{AbcOptions, loaded_score_to_abc};
use guitarpro::model::optimized::LoadedScore;
use guitarpro::model::optimized::global::InstrumentKind;
use serde::Serialize;

use super::error::ServiceError;

/// One kind of thing left out, and how often.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct AbcLoss {
    pub name: String,
    pub count: u32,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct AbcText {
    pub text: String,
    pub losses: Vec<AbcLoss>,
}

/// `score` as ABC, refusing a track it doesn't have and a tune without any.
pub fn abc_text(score: &LoadedScore, options: &AbcOptions) -> Result<AbcText, ServiceError> {
    let tracks = &score.score.tracks;
    let pitched = |index: usize| {
        tracks.get(index).is_some_and(|track| {
            !score
                .score
                .instruments
                .get(usize::from(track.instrument.0))
                .is_some_and(|found| matches!(found.kind, InstrumentKind::Percussion))
        })
    };
    if let Some(track) = options.track
        && track >= tracks.len()
    {
        return Err(ServiceError::invalid(
            "No such track",
            format!("Track {} of {}", track + 1, tracks.len()),
        ));
    }
    let writable = match options.track {
        Some(track) => pitched(track),
        None => (0..tracks.len()).any(pitched),
    };
    if !writable {
        return Err(ServiceError::invalid(
            "Nothing to write as ABC",
            "Drums have no melody".to_owned(),
        ));
    }
    let (text, losses) = loaded_score_to_abc(score, options);
    let losses = losses
        .iter()
        .map(|(name, count)| AbcLoss {
            name: name.to_owned(),
            count,
        })
        .collect();
    Ok(AbcText { text, losses })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::score_file::load_file_from_disk;
    use std::path::Path;

    fn demo() -> Result<LoadedScore, ServiceError> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/Demo v5.gp5");
        Ok(load_file_from_disk(&path)?.score)
    }

    fn options(track: Option<usize>) -> AbcOptions {
        AbcOptions {
            track,
            ..AbcOptions::default()
        }
    }

    #[test]
    fn a_tune_comes_with_what_it_lacks() -> Result<(), ServiceError> {
        let written = abc_text(&demo()?, &options(None))?;
        assert!(written.text.starts_with("X:1\n"), "{}", written.text);
        assert!(written.losses.iter().any(|loss| loss.name == "tab"));
        Ok(())
    }

    #[test]
    fn missing_and_percussion_tracks_are_refused() -> Result<(), ServiceError> {
        let score = demo()?;
        let drums = (0..score.score.tracks.len())
            .find(|&index| abc_text(&score, &options(Some(index))).is_err());
        assert!(drums.is_some(), "the demo has drums");
        assert!(matches!(
            abc_text(&score, &options(Some(99))),
            Err(ServiceError::Invalid { .. })
        ));
        Ok(())
    }
}
