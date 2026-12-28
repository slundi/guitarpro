//! LilyPond (`.ly`) export: the notes themselves, to be engraved or edited
//! there. One way only: LilyPond files aren't read.
//!
//! Every track gets the staves its file shows: a standard staff, a tab (its
//! strings, tuning and frets), or both from the same notes; a drum kit gets
//! a drum staff. What LilyPond has no simple writing for is counted in the
//! [`LossReport`].

mod bars;
mod length;
mod marks;
mod music;
mod syntax;
mod voices;

use crate::analysis::chord_track::detect_chords;
use crate::analysis::credits::Credits;
use crate::analysis::scale_track::{ScaleId, detect_scales};
use crate::analysis::staves::file_staves;
use crate::analysis::texts::lyrics;
use crate::convert::loss::LossReport;
use crate::model::optimized::global::{InstrumentKind, Score};
use crate::model::optimized::track::Track;
use marks::VoiceMarks;
use syntax::{letters, quoted};
use voices::{Times, Voice};

/// The oldest LilyPond the file is for.
const VERSION: &str = "2.24.0";
/// About how wide a letter of a track's name is.
const NAME_LETTER_MM: usize = 2;

/// A score written for LilyPond.
#[derive(Debug)]
pub struct LilyPond {
    pub text: String,
    /// What it doesn't hold.
    pub losses: LossReport,
}

/// A track to write.
struct Part<'score> {
    /// Its index in the score.
    index: usize,
    track: &'score Track,
    /// The start of its variables' names.
    name: String,
    voices: Vec<Voice<'score>>,
    drums: bool,
    notation: bool,
    tab: bool,
}

/// Writes `tracks` of `score` (by index, in their order; every track when
/// empty) for LilyPond. Indices past the last track are left out.
pub fn score_to_lilypond(score: &Score, tracks: &[usize]) -> LilyPond {
    score_to_lilypond_with(score, tracks, &LilyPondOptions::default())
}

/// What's added to, or replaces, what the file says.
#[derive(Copy, Clone, Debug, Default)]
pub struct LilyPondOptions {
    /// The chords the notes make, instead of the file's ones.
    pub detect_chords: bool,
    /// The name of each scale, over the beat it starts at.
    pub scales: Option<ScaleNames>,
}

/// Which scales are named.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ScaleNames {
    /// Those the notes make, passage by passage.
    Detected,
    /// This one, once, on every track.
    Forced(ScaleId),
}

/// [`score_to_lilypond`] with what `options` ask for.
pub fn score_to_lilypond_with(
    score: &Score,
    tracks: &[usize],
    options: &LilyPondOptions,
) -> LilyPond {
    let mut losses = LossReport::new();
    let every: Vec<usize> = (0..score.tracks.len()).collect();
    let shown = if tracks.is_empty() { &every } else { tracks };
    let parts: Vec<Part> = shown
        .iter()
        .enumerate()
        .filter_map(|(place, &index)| part(score, place, index, &mut losses))
        .collect();
    let mut times = Times::default();
    for part in &parts {
        times.add(&part.voices);
    }
    let mut text = String::new();
    let bars = {
        let voices: Vec<&[Voice]> = parts.iter().map(|part| part.voices.as_slice()).collect();
        bars::bars(score, &voices)
    };
    let variable =
        |name: &str, kind: &str, music: &str| format!("{name} = {kind}{{\n{music}}}\n\n");
    let meter = bars::meter(score, &bars);
    if meter.contains("\\barLength") {
        text.push_str(bars::BAR_LENGTH);
    }
    text.push_str("% Times and keys, for every staff\n");
    text.push_str(&variable("meter", "", &meter));
    text.push_str("% Tempos, sections and repeats, for the first staff\n");
    let structure = bars::structure(score, &bars, &times, &mut losses);
    text.push_str(&variable("structure", "", &structure));
    let mut staves = String::new();
    for (place, part) in parts.iter().enumerate() {
        let title = part.track.name.trim().replace(['\n', '\r'], " ");
        text.push_str(&format!("% Track {}: {title}\n", part.index + 1));
        if part.notation && !part.drums {
            let clefs = music::clefs(score, part.index, &bars);
            text.push_str(&variable(&format!("{}Clefs", part.name), "", &clefs));
        }
        let names = options.detect_chords.then(|| detected_names(score, part));
        let mut marks = marks::track_marks(
            part.track,
            &score.timeline,
            &part.voices,
            names.as_ref(),
            &mut losses,
        );
        if let Some(scales) = options.scales {
            name_scales(score, part, scales, &mut marks);
        }
        let kind = if part.drums { "\\drummode " } else { "" };
        for (index, marks) in marks.iter().enumerate() {
            let music = music::voice(&part.voices, index, marks, &bars);
            text.push_str(&variable(&part.voice(index), kind, &music));
        }
        if part.voices.is_empty() {
            let rests = music::voice(&[Voice::default()], 0, &Default::default(), &bars);
            text.push_str(&variable(&part.voice(0), kind, &rests));
        }
        let verses = lyrics(score, part.index, 0, score.timeline.len());
        for (index, row) in verses.iter().enumerate() {
            let verse = music::verse(row, score, &bars, &times);
            text.push_str(&variable(&part.verse(index), "\\lyricmode ", &verse));
        }
        staves.push_str(&part.staves(score, verses.len(), place == 0));
    }
    text.push_str(&format!(
        "\\score {{\n  <<\n{staves}  >>\n  \\layout {{\n    indent = {}\\mm\n    \\context {{ \\Voice \\omit StringNumber }}\n  }}\n}}\n",
        indent(&parts)
    ));
    let text = format!("{}{text}", heading(score, &losses));
    LilyPond { text, losses }
}

/// Writes each passage's scale over its first beat; nothing for drums.
fn name_scales(score: &Score, part: &Part, scales: ScaleNames, marks: &mut [VoiceMarks]) {
    if part.drums {
        return;
    }
    let names: Vec<(u16, String)> = match scales {
        ScaleNames::Forced(scale) => {
            // Spelled as the first key signature does.
            let flats = score
                .timeline
                .first()
                .and_then(|bar| bar.key_signature)
                .is_some_and(|key| key.fifths() < 0);
            vec![(0, scale.name(flats))]
        }
        ScaleNames::Detected => detect_scales(score, part.index)
            .into_iter()
            .filter_map(|passage| Some((passage.first, passage.scale?.name(passage.key_flats))))
            .collect(),
    };
    for (first, name) in names {
        // The earliest beat from that bar on, whichever voice holds it.
        let start = part
            .voices
            .iter()
            .enumerate()
            .filter_map(|(voice, content)| {
                let index = content
                    .beats
                    .iter()
                    .position(|placed| placed.bar >= usize::from(first))?;
                let placed = &content.beats[index];
                Some(((placed.bar, placed.tick), voice, index))
            })
            .min();
        if let Some((_, voice, index)) = start
            && let Some(beat) = marks
                .get_mut(voice)
                .and_then(|voice| voice.beats.get_mut(index))
        {
            let name = quoted(&name);
            beat.after.push(format!("^\\markup \\italic {name}"));
        }
    }
}

/// The detected chords of a part, by the beat each is over.
fn detected_names(score: &Score, part: &Part) -> marks::DetectedNames {
    detect_chords(score, part.index)
        .into_iter()
        .filter_map(|found| {
            let data = part.track.measures.get(&found.at.measure)?;
            let beat = data.voices.get(&found.at.voice)?.beats.get(found.at.beat)?;
            Some((std::ptr::from_ref(beat), found.name))
        })
        .collect()
}

/// Room for the longest track name before the first line, in millimetres.
fn indent(parts: &[Part]) -> usize {
    let names = parts
        .iter()
        .map(|part| part.track.name.trim().chars().count());
    let longest = names.max().unwrap_or(0);
    (longest * NAME_LETTER_MM + 6).clamp(15, 50)
}

fn heading(score: &Score, losses: &LossReport) -> String {
    let credits = Credits::of(&score.metadata);
    let mut fields: Vec<(&str, String)> = Vec::new();
    let mut add = |name: &'static str, text: &str| {
        if !text.is_empty() {
            fields.push((name, quoted(text)));
        }
    };
    add("title", &credits.title);
    for (name, text) in ["subtitle", "subsubtitle", "instrument"]
        .into_iter()
        .zip(&credits.under)
    {
        add(name, text);
    }
    add("poet", credits.words.as_deref().unwrap_or_default());
    add("composer", credits.music.as_deref().unwrap_or_default());
    add(
        "copyright",
        credits.copyright.as_deref().unwrap_or_default(),
    );
    fields.push(("tagline", "##f".to_string()));
    let fields: Vec<String> = fields
        .into_iter()
        .map(|(name, text)| format!("  {name} = {text}\n"))
        .collect();
    let lost: Vec<String> = losses
        .iter()
        .map(|(what, count)| format!("% Left out: {what} ({count})\n"))
        .collect();
    format!(
        "\\version \"{VERSION}\"\n{}\n\\header {{\n{}}}\n\n",
        lost.concat(),
        fields.concat()
    )
}

fn part<'score>(
    score: &'score Score,
    place: usize,
    index: usize,
    losses: &mut LossReport,
) -> Option<Part<'score>> {
    let track = score.tracks.get(index)?;
    let drums = voices::is_drums(score, track);
    let (notation, tab) = file_staves(score, index, track);
    let tab = tab && !drums && !voices::open_strings(score, track).is_empty();
    Some(Part {
        index,
        track,
        name: format!("track{}", letters(place)),
        voices: voices::voices(score, track, losses),
        drums,
        notation: notation || !tab,
        tab,
    })
}

impl Part<'_> {
    fn voice(&self, index: usize) -> String {
        format!("{}Voice{}", self.name, letters(index))
    }

    fn verse(&self, index: usize) -> String {
        format!("{}Verse{}", self.name, letters(index))
    }

    /// The track's staves in the score.
    fn staves(&self, score: &Score, verses: usize, first: bool) -> String {
        let shared = |first: bool| {
            if first {
                "\\meter \\structure"
            } else {
                "\\meter"
            }
        };
        let voice_count = self.voices.len().max(1);
        let voices = |context: &str, named: bool| {
            let voices: Vec<String> = (0..voice_count)
                .map(|index| {
                    let voice = self.voice(index);
                    let name = if named {
                        format!(" = \"{voice}\"")
                    } else {
                        String::new()
                    };
                    format!("\\new {context}{name} \\{voice}")
                })
                .collect();
            voices.join(" ")
        };
        let mut staves: Vec<String> = Vec::new();
        if self.drums {
            staves.push(format!(
                "\\new DrumStaff << {} {} >>",
                shared(first),
                voices("DrumVoice", true)
            ));
        } else if self.notation {
            staves.push(format!(
                "\\new Staff << {} \\{}Clefs {} >>",
                shared(first),
                self.name,
                voices("Voice", true)
            ));
        }
        let mut words: Vec<String> = (0..verses)
            .map(|index| {
                // A line held under a voice's notes ends with them.
                let with = if self.notation && !self.drums {
                    format!(" \\with {{ associatedVoice = \"{}\" }}", self.voice(0))
                } else {
                    String::new()
                };
                format!("\\new Lyrics{with} \\{}", self.verse(index))
            })
            .collect();
        staves.append(&mut words);
        if self.tab {
            let open = voices::open_strings(score, self.track);
            let open: Vec<String> = open.into_iter().map(syntax::pitch).collect();
            // Alone, the tab shows the rhythm.
            let full = if self.notation {
                ""
            } else {
                "\\tabFullNotation "
            };
            staves.push(format!(
                "\\new TabStaff \\with {{ stringTunings = \\stringTuning <{}> }} << {full}{} {} >>",
                open.join(" "),
                shared(first && !self.notation),
                voices("TabVoice", false)
            ));
        }
        let staves: Vec<String> = staves
            .into_iter()
            .map(|staff| format!("      {staff}\n"))
            .collect();
        format!(
            "    \\new StaffGroup \\with {{ instrumentName = {} }} <<\n{}    >>\n",
            self.label(score),
            staves.concat()
        )
    }

    /// The track's name, over its capo.
    fn label(&self, score: &Score) -> String {
        let name = quoted(&self.track.name);
        let instrument = score.instruments.get(usize::from(self.track.instrument.0));
        match instrument.map(|instrument| &instrument.kind) {
            Some(InstrumentKind::Stringed { capo, .. }) if *capo > 0 => {
                format!("\\markup \\center-column {{ {name} \\small \"capo {capo}\" }}")
            }
            _ => name,
        }
    }
}
