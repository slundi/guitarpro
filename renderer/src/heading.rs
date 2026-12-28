//! What the pages say around the music: title, credits, track names and
//! tunings, bar numbers and page numbers.

use guitarpro::analysis::credits::Credits;
use guitarpro::analysis::tuning::{low_to_high, tuning_name};
use guitarpro::model::optimized::global::{InstrumentKind, Score};
use guitarpro::model::optimized::note::{Pitch, PitchStep};

use crate::layout::PageFrame;
use crate::options::{LayoutMode, RenderOptions};
use crate::scene::{Item, Page, SystemScene, TextAnchor, TextStyle, text_width};
use crate::smufl::{Point, SmuflFont};

/// Font sizes, in staff spaces.
const TITLE_SIZE: f32 = 4.5;
const SUBTITLE_SIZE: f32 = 2.8;
const SMALL_SIZE: f32 = 1.9;
const NAME_SIZE: f32 = 2.2;
const NUMBER_SIZE: f32 = 1.6;
/// From a line of text to the next, per unit of its size.
const LINE_HEIGHT: f32 = 1.35;
/// Space between the heading and the first system.
const HEADING_GAP: f32 = 2.5;
/// Space between a track's name and its system.
const NAME_GAP: f32 = 1.5;
/// The most of the line the names before the first system may take.
const NAMES_SHARE: f32 = 0.25;
/// Space between a bar number and what's under it.
const BAR_NUMBER_GAP: f32 = 0.4;
/// The least room under the music for a page number or a copyright.
const FOOTER_ROOM: f32 = 2.5;

/// The texts to put around the music; all empty in a continuous layout.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Headings {
    pub(crate) credits: Credits,
    /// The only shown track's name and tuning, or the tunings worth telling
    /// of several tracks.
    pub(crate) tracks: Vec<String>,
    /// Several tracks' names, before each one's staves on the first system.
    names: Vec<String>,
    bar_numbers: bool,
    page_numbers: bool,
}

impl Headings {
    pub(crate) fn new(score: &Score, tracks: &[usize], options: &RenderOptions) -> Self {
        let mut headings = Headings::default();
        if options.layout != LayoutMode::Pages {
            return headings;
        }
        headings.bar_numbers = options.bar_numbers;
        headings.page_numbers = options.page_numbers;
        if options.title {
            headings.credits = Credits::of(&score.metadata);
        }
        if options.track_names {
            let name = |track: &usize| {
                let name = score.tracks.get(*track).map(|track| track.name.trim());
                name.unwrap_or_default().to_string()
            };
            if let [track] = tracks {
                let parts = [name(track), tuning(score, *track, true).unwrap_or_default()];
                let parts: Vec<String> =
                    parts.into_iter().filter(|part| !part.is_empty()).collect();
                if !parts.is_empty() {
                    headings.tracks = vec![parts.join(" – ")];
                }
            } else {
                headings.names = tracks.iter().map(name).collect();
                headings.tracks = tracks
                    .iter()
                    .filter_map(|track| {
                        Some(format!(
                            "{}: {}",
                            name(track),
                            tuning(score, *track, false)?
                        ))
                    })
                    .collect();
            }
        }
        headings
    }

    /// The first system's room for the track names, out of a line of
    /// `width`.
    pub(crate) fn indent(&self, width: f32) -> f32 {
        let widest = self.names.iter().map(|name| name_width(name));
        let widest = widest.fold(0.0, f32::max);
        if widest == 0.0 {
            return 0.0;
        }
        (widest + NAME_GAP).min(width * NAMES_SHARE)
    }

    /// Writes each track's name before its staves, in a room of `indent`.
    pub(crate) fn name_tracks(&self, system: &mut SystemScene, tracks: &[usize], indent: f32) {
        for (name, track) in self.names.iter().zip(tracks) {
            let staves = || system.staves.iter().filter(|staff| staff.track == *track);
            let (Some(first), Some(last)) = (staves().next(), staves().next_back()) else {
                continue;
            };
            if name.is_empty() {
                continue;
            }
            let middle = (first.top + last.bottom()) / 2.0;
            let item = Item::Text {
                text: shortened(name, indent - NAME_GAP),
                at: Point::new(-NAME_GAP, middle + NAME_SIZE * 0.35),
                size: NAME_SIZE,
                style: TextStyle::Upright,
                anchor: TextAnchor::End,
            };
            system.items.push(item);
        }
    }

    /// Writes the first bar's number over the start of `system`, unless it
    /// is the score's first bar.
    pub(crate) fn number_bars(&self, system: &mut SystemScene, font: &SmuflFont) {
        let Some(index) = system.bars.first().map(|bar| bar.index) else {
            return;
        };
        if !self.bar_numbers || index == 0 {
            return;
        }
        let text = (index + 1).to_string();
        let right = text_width(&text, NUMBER_SIZE, TextStyle::Italic);
        let first_line = system.staves.first().map_or(0.0, |staff| staff.top);
        let top = system
            .items
            .iter()
            .chain(system.bars.iter().flat_map(|bar| &bar.items))
            .map(|item| item.bounds(font))
            .filter(|bounds| bounds.south_west.x < right && bounds.north_east.x > 0.0)
            .map(|bounds| bounds.south_west.y)
            .fold(first_line, f32::min);
        system.items.push(Item::Text {
            text,
            at: Point::new(0.0, top - BAR_NUMBER_GAP),
            size: NUMBER_SIZE,
            style: TextStyle::Italic,
            anchor: TextAnchor::Start,
        });
    }

    /// The first page's heading, and where the music starts under it.
    pub(crate) fn top(&self, page: &PageFrame) -> (Vec<Item>, f32) {
        let (left, right) = (page.left, page.width - page.right);
        let centre = (left + right) / 2.0;
        let mut items = Vec::new();
        let mut y = page.top;
        let mut line = |text: &str, size: f32, x: f32, anchor: TextAnchor, y: f32| {
            // Too long for the line: smaller.
            let width = text_width(text, size, TextStyle::Upright);
            let size = size * ((right - left) / width.max(0.01)).min(1.0);
            items.push(Item::Text {
                text: text.to_string(),
                at: Point::new(x, y + size),
                size,
                style: TextStyle::Upright,
                anchor,
            });
        };
        if !self.credits.title.is_empty() {
            line(
                &self.credits.title,
                TITLE_SIZE,
                centre,
                TextAnchor::Middle,
                y,
            );
            y += TITLE_SIZE * LINE_HEIGHT;
        }
        for text in &self.credits.under {
            line(text, SUBTITLE_SIZE, centre, TextAnchor::Middle, y);
            y += SUBTITLE_SIZE * LINE_HEIGHT;
        }
        // Words on the left, music on the right, on one line if they fit.
        let words = self.credits.words.as_deref().unwrap_or_default();
        let music = self.credits.music.as_deref().unwrap_or_default();
        let both = format!("{words}    {music}");
        let one_line = text_width(&both, SMALL_SIZE, TextStyle::Upright) <= right - left;
        if !words.is_empty() {
            line(words, SMALL_SIZE, left, TextAnchor::Start, y);
            if music.is_empty() || !one_line {
                y += SMALL_SIZE * LINE_HEIGHT;
            }
        }
        if !music.is_empty() {
            line(music, SMALL_SIZE, right, TextAnchor::End, y);
            y += SMALL_SIZE * LINE_HEIGHT;
        }
        for text in &self.tracks {
            line(text, SMALL_SIZE, left, TextAnchor::Start, y);
            y += SMALL_SIZE * LINE_HEIGHT;
        }
        if y > page.top {
            y += HEADING_GAP;
        }
        (items, y)
    }

    /// The lowest the music may go on `page`: room is kept for a footer
    /// when its margin has none.
    pub(crate) fn limit(&self, page: &PageFrame) -> f32 {
        let footer = self.page_numbers || self.credits.copyright.is_some();
        let bottom = if footer {
            page.bottom.max(FOOTER_ROOM)
        } else {
            page.bottom
        };
        page.height - bottom
    }

    /// Writes the copyright under the first page and, when there are
    /// several, the number of each.
    pub(crate) fn bottom(&self, pages: &mut [Page], frame: &PageFrame) {
        let count = pages.len();
        let y = frame.height - frame.bottom.max(FOOTER_ROOM) / 2.0 + NUMBER_SIZE / 3.0;
        let (left, right) = (frame.left, frame.width - frame.right);
        for (index, page) in pages.iter_mut().enumerate() {
            let mut line = |text: String, x: f32, anchor: TextAnchor| {
                page.items.push(Item::Text {
                    text,
                    at: Point::new(x, y),
                    size: NUMBER_SIZE,
                    style: TextStyle::Upright,
                    anchor,
                });
            };
            if let Some(copyright) = self.credits.copyright.as_ref().filter(|_| index == 0) {
                line(copyright.clone(), (left + right) / 2.0, TextAnchor::Middle);
            }
            if self.page_numbers && count > 1 {
                line(format!("{} / {count}", index + 1), right, TextAnchor::End);
            }
        }
    }
}

fn name_width(name: &str) -> f32 {
    text_width(name, NAME_SIZE, TextStyle::Upright)
}

/// `name`, cut with an ellipsis if it's wider than `room`.
fn shortened(name: &str, room: f32) -> String {
    // Widths are estimates: don't cut for a rounding error.
    if name_width(name) <= room + 0.01 {
        return name.to_string();
    }
    let mut kept: String = name.to_string();
    while kept.pop().is_some() {
        let cut = format!("{}…", kept.trim_end());
        if name_width(&cut) <= room {
            return cut;
        }
    }
    String::new()
}

/// A fretted track's tuning, from its lowest string, and its capo; `None`
/// for another instrument, or a standard tuning without capo unless
/// `standard` ones are wanted.
fn tuning(score: &Score, track: usize, standard: bool) -> Option<String> {
    let instrument = score.tracks.get(track)?.instrument;
    let InstrumentKind::Stringed { tuning, capo, .. } =
        &score.instruments.get(usize::from(instrument.0))?.kind
    else {
        return None;
    };
    if tuning.is_empty() {
        return None;
    }
    let pitches = low_to_high(tuning.iter().map(|pitch| pitch.midi() as i16).collect());
    let known = tuning_name(&pitches);
    let mut strings: Vec<&Pitch> = tuning.iter().collect();
    if tuning.first().map(|pitch| pitch.midi()) > tuning.last().map(|pitch| pitch.midi()) {
        strings.reverse();
    }
    let letters: Vec<String> = strings.into_iter().map(pitch_name).collect();
    let mut text = match known {
        Some("Standard") => "Standard tuning".to_string(),
        Some(name) => format!("{name} ({})", letters.join(" ")),
        None => format!("Tuning {}", letters.join(" ")),
    };
    if *capo > 0 {
        text.push_str(&format!(", capo {capo}"));
    } else if known == Some("Standard") && !standard {
        return None;
    }
    Some(text)
}

fn pitch_name(pitch: &Pitch) -> String {
    let letter = match pitch.step {
        PitchStep::C => 'C',
        PitchStep::D => 'D',
        PitchStep::E => 'E',
        PitchStep::F => 'F',
        PitchStep::G => 'G',
        PitchStep::A => 'A',
        PitchStep::B => 'B',
    };
    let sign = if pitch.alter < 0 { "b" } else { "#" };
    format!(
        "{letter}{}",
        sign.repeat(usize::from(pitch.alter.unsigned_abs()))
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_names_are_cut() {
        let room = name_width("Rhythm Gu…");
        let cut = shortened("Rhythm Guitar (left)", room);
        assert!(cut.ends_with('…') && cut.starts_with("Rhythm"), "{cut}");
        assert!(name_width(&cut) <= room);
        assert_eq!(shortened("Bass", name_width("Bass")), "Bass");
        assert_eq!(shortened("Bass", 0.0), "");
    }
}
