//! What every staff shares: the bars with their lengths, times and keys;
//! and what goes over the first one: tempos, sections, repeats and jumps.

use std::collections::BTreeMap;

use super::length::Length;
use super::syntax::{self, quoted};
use super::voices::{Times, Voice};
use crate::analysis::texts::{directions, jump_text};
use crate::convert::loss::LossReport;
use crate::model::optimized::global::Score;
use crate::model::optimized::metadata::TimeSignature;
use crate::model::optimized::timeline::{BarlineStyle, JumpKind, ending_spans};

const COMMON_TIME: TimeSignature = TimeSignature {
    numerator: 4,
    denominator: 4,
};

/// A bar as every staff has it.
#[derive(Debug)]
pub(super) struct Bar {
    pub length: Length,
    /// The time signature's.
    nominal: Length,
    /// Its time signature, when it shows one.
    time: Option<TimeSignature>,
    /// The grace notes at its start: every staff leaves room for them, else
    /// LilyPond puts barlines, keys and clefs askew.
    pub lead: Length,
    /// A first bar shorter than its time signature.
    pub pickup: bool,
}

fn nominal(time: TimeSignature) -> Length {
    Length::new(
        u64::from(time.numerator.max(1)),
        u64::from(time.denominator.max(1)),
    )
}

/// The bars of the score holding `tracks`' voices: as long as their time
/// signature, or longer if a voice is; a first bar shorter in every voice
/// is a pickup.
pub(super) fn bars(score: &Score, tracks: &[&[Voice]]) -> Vec<Bar> {
    let mut time = COMMON_TIME;
    let voices = || tracks.iter().copied().flatten();
    score
        .timeline
        .iter()
        .enumerate()
        .map(|(index, measure)| {
            let new = measure.time_signature.filter(|new| *new != time);
            time = new.unwrap_or(time);
            let nominal = nominal(time);
            let beats =
                || voices().filter_map(|voice| voice.beats.get(voice.bars.get(index)?.clone()));
            let longest = beats()
                .filter_map(|beats| beats.last().map(|last| last.end()))
                .max()
                .unwrap_or(Length::ZERO)
                .bar_length();
            // A file may say itself that a bar is shorter.
            let said = Length::of_ticks(measure.duration_ticks, measure.quarter()).bar_length();
            // A lone rest may be written shorter than the bar it fills.
            let sounds = beats().any(|beats| beats.iter().any(|beat| !beat.whole_rest));
            let pickup = index == 0 && sounds && longest < nominal;
            let length = if pickup {
                longest
            } else if !said.is_zero() && said < nominal {
                said.max(longest)
            } else {
                nominal.max(longest)
            };
            let lead = beats()
                .filter_map(|beats| beats.first())
                .filter(|first| first.at.is_zero())
                .map(|first| {
                    let graces = first.graces.iter().filter(|grace| !grace.after);
                    graces.fold(Length::ZERO, |sum, grace| sum.plus(grace.length()))
                })
                .max()
                .unwrap_or(Length::ZERO);
            Bar {
                length,
                nominal,
                time: (new.is_some() || index == 0).then_some(time),
                lead,
                pickup,
            }
        })
        .collect()
}

/// Lines of music, one per bar; bars that are one same token in a row are
/// one line.
#[derive(Debug, Default)]
pub(super) struct Lines {
    text: String,
    /// The token held back: what it is, its first bar, and how many bars.
    held: Option<(String, usize, usize)>,
}

impl Lines {
    pub(super) fn bar(&mut self, bar: usize, music: &str) {
        self.flush();
        self.text.push_str(&format!("  {music} | % {}\n", bar + 1));
    }

    /// A bar of a lone `token` that can be repeated with `*`.
    pub(super) fn plain(&mut self, bar: usize, token: &str) {
        match &mut self.held {
            Some((held, _, count)) if held == token => *count += 1,
            _ => {
                self.flush();
                self.held = Some((token.to_string(), bar, 1));
            }
        }
    }

    pub(super) fn end(mut self, tail: &str) -> String {
        self.flush();
        if !tail.is_empty() {
            self.text.push_str(&format!("  {tail}\n"));
        }
        self.text
    }

    fn flush(&mut self) {
        let Some((token, first, count)) = self.held.take() else {
            return;
        };
        if count == 1 {
            self.text
                .push_str(&format!("  {token} | % {}\n", first + 1));
        } else {
            self.text.push_str(&format!(
                "  {token}*{count} | % {}-{}\n",
                first + 1,
                first + count
            ));
        }
    }
}

/// The room for the grace notes others have at a bar's start.
pub(super) fn grace_room(lead: Length) -> String {
    if lead.is_zero() {
        String::new()
    } else {
        format!("\\grace s{lead} ")
    }
}

/// Sets how long bars are from here on without showing a time signature: as
/// a fraction or, up to LilyPond 2.24, a moment.
pub(super) const BAR_LENGTH: &str = "barLength = #(define-music-function (length) (rational?)\n  #{ \\set Timing.measureLength = #(let ((moment (ly:make-moment length)))\n    (if ((object-property 'measureLength 'translation-type?) moment) moment length)) #})\n\n";

/// Times and keys, for every staff.
pub(super) fn meter(score: &Score, bars: &[Bar]) -> String {
    let mut lines = Lines::default();
    let mut key = None;
    // The length bars have as far as LilyPond knows.
    let mut current = Length::ZERO;
    for (index, (bar, measure)) in bars.iter().zip(&score.timeline).enumerate() {
        let mut before = String::new();
        if index == 0 {
            // 4/4 in digits, as Guitar Pro has it.
            before.push_str("\\numericTimeSignature ");
        }
        if let Some(time) = bar.time {
            before.push_str(&format!(
                "\\time {}/{} ",
                time.numerator.max(1),
                time.denominator.max(1)
            ));
            current = bar.nominal;
        }
        if bar.pickup {
            before.push_str(&format!("\\partial {} ", bar.length));
        } else if bar.length != current {
            before.push_str(&format!(
                "\\barLength #{}/{} ",
                bar.length.parts(),
                bar.length.unit()
            ));
            current = bar.length;
        }
        if let Some(new) = &measure.key_signature {
            let new = syntax::key(new);
            if key.as_ref() != Some(&new) {
                before.push_str(&format!("{new} "));
                key = Some(new);
            }
        }
        let skip = format!("s{}", bar.length);
        if before.is_empty() && bar.lead.is_zero() {
            lines.plain(index, &skip);
        } else {
            lines.bar(index, &format!("{before}{}{skip}", grace_room(bar.lead)));
        }
    }
    lines.end("")
}

/// What stands on the line between two bars.
#[derive(Clone, Debug, Default)]
struct Line {
    volta_off: bool,
    end_repeat: bool,
    start_repeat: bool,
    volta: Option<String>,
    bar: Option<&'static str>,
    /// Under the bar that ends: "D.C.", "3x".
    jumps: Vec<String>,
    signs: Vec<&'static str>,
}

impl Line {
    fn sign(&mut self, name: &'static str) {
        if !self.signs.contains(&name) {
            self.signs.push(name);
        }
    }

    fn text(&self) -> String {
        let mut repeats: Vec<String> = Vec::new();
        if self.volta_off {
            repeats.push("(volta #f)".to_string());
        }
        if self.end_repeat {
            repeats.push("end-repeat".to_string());
        }
        if self.start_repeat {
            repeats.push("start-repeat".to_string());
        }
        if let Some(volta) = &self.volta {
            repeats.push(format!("(volta {})", quoted(volta)));
        }
        let mut text = String::new();
        if !repeats.is_empty() {
            let repeats = repeats.join(" ");
            text.push_str(&format!("\\set Score.repeatCommands = #'({repeats}) "));
        }
        if let Some(bar) = self.bar.filter(|_| !self.end_repeat && !self.start_repeat) {
            text.push_str(&format!("\\bar \"{bar}\" "));
        }
        if !self.jumps.is_empty() {
            text.push_str(&format!("\\jump {} ", quoted(&self.jumps.join(" – "))));
        }
        for (index, sign) in self.signs.iter().enumerate() {
            // LilyPond takes one of these marks at a time.
            text.push_str(&match index {
                0 => format!("\\{sign}Mark \\default "),
                _ => format!("\\textMark \\markup \\musicglyph \"scripts.{sign}\" "),
            });
        }
        text
    }
}

/// The lines before each bar and after the last one.
fn lines_between(score: &Score, losses: &mut LossReport) -> Vec<Line> {
    let count = score.timeline.len();
    let mut lines = vec![Line::default(); count + 1];
    for (index, measure) in score.timeline.iter().enumerate() {
        for event in &measure.navigation {
            match event.kind {
                JumpKind::RepeatOpen => lines[index].start_repeat = true,
                JumpKind::RepeatClose => {
                    lines[index + 1].end_repeat = true;
                    if let Some(times) = event.repeat_count.filter(|times| *times > 2) {
                        lines[index + 1].jumps.push(format!("{times}x"));
                    }
                }
                JumpKind::Segno => lines[index].sign("segno"),
                JumpKind::Coda => lines[index].sign("coda"),
                kind => {
                    let text = jump_text(kind).map(str::to_string);
                    lines[index + 1].jumps.extend(text);
                }
            }
        }
        let style = measure.barline_right.as_ref().map(|line| line.style);
        lines[index + 1].bar = style.and_then(syntax::barline);
        if index + 1 == count && matches!(style, None | Some(BarlineStyle::Regular)) {
            lines[count].bar = Some("|.");
        }
    }
    for span in ending_spans(&score.timeline) {
        let numbers = || {
            let numbers: Vec<String> = span
                .numbers
                .iter()
                .map(|number| format!("{number}."))
                .collect();
            numbers.join(", ")
        };
        let text = span.text.map(str::trim).filter(|text| !text.is_empty());
        lines[span.first].volta = Some(text.map_or_else(numbers, str::to_string));
        lines[span.last + 1].volta_off = true;
        losses.note_n("Open end of a volta", usize::from(!span.closed));
    }
    lines
}

/// Tempos, sections, repeats and jumps, for the first staff.
pub(super) fn structure(
    score: &Score,
    bars: &[Bar],
    times: &Times,
    losses: &mut LossReport,
) -> String {
    let directions = directions(score, 0, score.timeline.len());
    let between = lines_between(score, losses);
    // Per bar: the commands at each time in it.
    let mut inside: BTreeMap<usize, BTreeMap<Length, String>> = BTreeMap::new();
    let mut add = |bar: usize, tick: u32, command: String| {
        let quarter = score.timeline.get(bar).map_or(960, |bar| bar.quarter());
        let at = times.at(bar, tick, quarter);
        let commands = inside.entry(bar).or_default().entry(at).or_default();
        commands.push_str(&command);
        commands.push(' ');
    };
    for tempo in &directions.tempos {
        let value = tempo.unit.denominator();
        let dots = ".".repeat(usize::from(tempo.dots));
        let bpm = tempo.bpm.round().max(1.0);
        add(
            tempo.at.bar,
            tempo.at.tick,
            format!("\\tempo {value}{dots} = {bpm}"),
        );
    }
    let mut sections: BTreeMap<_, Vec<&str>> = BTreeMap::new();
    for (at, label) in &directions.sections {
        sections.entry(*at).or_default().push(label.trim());
    }
    for (at, labels) in sections {
        let label = quoted(&labels.join(" – "));
        // A section label and a segno or coda can't share a line.
        let signed = at.tick == 0
            && between
                .get(at.bar)
                .is_some_and(|line| !line.signs.is_empty());
        let mark = if signed { "textMark" } else { "sectionLabel" };
        add(at.bar, at.tick, format!("\\{mark} {label}"));
    }
    let mut lines = Lines::default();
    for (index, bar) in bars.iter().enumerate() {
        let start = between.get(index).map(Line::text).unwrap_or_default();
        let mut commands = inside.remove(&index).unwrap_or_default();
        // Past the bar's end is the next one's business: at its end here.
        commands.retain(|at, _| *at < bar.length);
        let first = commands.remove(&Length::ZERO).unwrap_or_default();
        let room = grace_room(bar.lead);
        if start.is_empty() && first.is_empty() && commands.is_empty() && room.is_empty() {
            lines.plain(index, &format!("s{}", bar.length));
            continue;
        }
        let mut music = format!("{start}{first}{room}");
        let mut cursor = Length::ZERO;
        for (at, command) in commands {
            music.push_str(&format!("s{} {command}", at.minus(cursor)));
            cursor = at;
        }
        music.push_str(&format!("s{}", bar.length.minus(cursor)));
        lines.bar(index, &music);
    }
    let end = between.last().map(Line::text).unwrap_or_default();
    lines.end(end.trim_end())
}
