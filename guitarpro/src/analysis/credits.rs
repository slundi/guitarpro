//! Who made the music, as written over a score.

use crate::model::optimized::metadata::Metadata;

/// The lines at the top (and bottom) of a score's first page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Credits {
    pub title: String,
    /// Subtitle, artist, album: under the title.
    pub under: Vec<String>,
    /// "Words by …", unless one name made both.
    pub words: Option<String>,
    /// "Music by …" or "Words and music by …".
    pub music: Option<String>,
    /// With its ©.
    pub copyright: Option<String>,
}

impl Credits {
    pub fn of(metadata: &Metadata) -> Self {
        let mut credits = Credits::default();
        let filled = |text: Option<&str>| {
            let text = text.map(str::trim).filter(|text| !text.is_empty());
            text.map(str::to_string)
        };
        let misc = |key: &str| {
            let fields = &metadata.identification.as_ref()?.miscellaneous;
            let (_, value) = fields.iter().find(|(name, _)| name == key)?;
            filled(Some(value))
        };
        credits.title = metadata.title.trim().to_string();
        credits.under = [
            misc("gp.subtitle"),
            filled(metadata.artist.as_deref()),
            filled(metadata.album.as_deref()),
        ]
        .into_iter()
        .flatten()
        .filter(|text| *text != credits.title)
        .collect();
        credits.under.dedup();
        let words = filled(metadata.lyricist.as_deref()).or_else(|| misc("gp.words"));
        let music = filled(metadata.composer.as_deref());
        if words.is_some() && words == music {
            credits.music = music.map(|name| format!("Words and music by {name}"));
        } else {
            credits.words = words.map(|name| format!("Words by {name}"));
            credits.music = music.map(|name| format!("Music by {name}"));
        }
        credits.copyright = filled(metadata.copyright.as_deref()).map(|text| {
            let marked = ["©", "(c)", "copyright"]
                .iter()
                .any(|mark| text.to_lowercase().contains(mark));
            if marked { text } else { format!("© {text}") }
        });
        credits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credits_say_who_did_what() {
        let mut metadata = Metadata {
            title: "Song".into(),
            artist: Some("Band".into()),
            composer: Some("A".into()),
            lyricist: Some("B".into()),
            copyright: Some("2020 Band".into()),
            ..blank()
        };
        let credits = Credits::of(&metadata);
        assert_eq!(credits.under, ["Band"]);
        assert_eq!(credits.words.as_deref(), Some("Words by B"));
        assert_eq!(credits.music.as_deref(), Some("Music by A"));
        assert_eq!(credits.copyright.as_deref(), Some("© 2020 Band"));
        metadata.lyricist = Some("A".into());
        metadata.copyright = Some("Copyright Band".into());
        let credits = Credits::of(&metadata);
        assert_eq!(credits.words, None);
        assert_eq!(credits.music.as_deref(), Some("Words and music by A"));
        assert_eq!(credits.copyright.as_deref(), Some("Copyright Band"));
    }

    fn blank() -> Metadata {
        let song = crate::model::legacy::song::Song::default();
        crate::convert::optimized::legacy::legacy_song_to_loaded_score(&song)
            .score
            .metadata
    }
}
