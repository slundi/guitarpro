//! A voice's notes, a staff's clefs and a verse's words, as LilyPond music.

use super::bars::{Bar, Lines, grace_room};
use super::length::Length;
use super::marks::{BeatMarks, VoiceMarks};
use super::syntax;
use super::voices::{GraceChord, GraceHead, GraceJoin, Placed, Times, Voice};
use crate::analysis::staves::{clef_rule, staff_clef};
use crate::analysis::texts::Syllable;
use crate::model::optimized::beat::Duration;
use crate::model::optimized::global::Score;

const VOICE_STYLES: [&str; 4] = ["\\voiceOne", "\\voiceTwo", "\\voiceThree", "\\voiceFour"];

/// The finest note LilyPond draws.
const FINEST: u32 = 1024;

/// The voice at `index` of a track's `voices`.
pub(super) fn voice(voices: &[Voice], index: usize, marks: &VoiceMarks, bars: &[Bar]) -> String {
    let Some(voice) = voices.get(index) else {
        return String::new();
    };
    let mut lines = Lines::default();
    let mut style = "\\oneVoice";
    for (bar_index, bar) in bars.iter().enumerate() {
        let range = voice.bars.get(bar_index).cloned().unwrap_or_default();
        let beats = voice.beats.get(range.clone()).unwrap_or_default();
        // The voices with something here, and this one's place in them.
        let busy = |voice: &Voice| voice.bars.get(bar_index).is_some_and(|bar| !bar.is_empty());
        let others = voices.iter().filter(|voice| busy(voice)).count();
        let room = grace_room(bar.lead);
        if beats.is_empty() {
            // The first voice rests when there's none.
            let rest = if others == 0 && index == 0 {
                silence(bar)
            } else {
                format!("s{}", bar.length)
            };
            if room.is_empty() {
                lines.plain(bar_index, &rest);
            } else {
                lines.bar(bar_index, &format!("{room}{rest}"));
            }
            continue;
        }
        let mut before = String::new();
        let place = voices.iter().take(index).filter(|voice| busy(voice));
        let new = match others {
            0 | 1 => "\\oneVoice",
            _ => VOICE_STYLES[place.count().min(VOICE_STYLES.len() - 1)],
        };
        if new != style {
            before = format!("{new} ");
            style = new;
        }
        let marks = marks.beats.get(range).unwrap_or_default();
        if let ([rest], [marks]) = (beats, marks)
            && rest.whole_rest
        {
            let music = whole_rest(bar, marks);
            if before.is_empty() && room.is_empty() && !music.contains(' ') {
                lines.plain(bar_index, &music);
            } else {
                lines.bar(bar_index, &format!("{room}{before}{music}"));
            }
            continue;
        }
        before.push_str(&bar_music(beats, marks, bar));
        lines.bar(bar_index, before.trim_end());
    }
    lines.end(&marks.tail.join(" "))
}

/// A silent bar. LilyPond has no whole-bar rest in a pickup.
fn silence(bar: &Bar) -> String {
    let length = bar.length.to_string();
    if !bar.pickup {
        format!("R{length}")
    } else if length.contains('*') {
        format!("s{length}")
    } else {
        format!("r{length}")
    }
}

fn whole_rest(bar: &Bar, marks: &BeatMarks) -> String {
    let mut words: Vec<String> = marks.ending.iter().chain(&marks.before).cloned().collect();
    if !marks.after.is_empty() {
        words.push(format!("<>{}", marks.after.concat()));
    }
    let fermata = if marks.fermata { "\\fermata" } else { "" };
    words.push(format!("{}{fermata}", silence(bar)));
    let text = words.join(" ");
    // A fermata can't be followed by a count of bars.
    if marks.fermata {
        format!("{text} ")
    } else {
        text
    }
}

fn bar_music(beats: &[Placed], marks: &[BeatMarks], bar: &Bar) -> String {
    let groups = tuplets(beats);
    let mut words: Vec<String> = Vec::new();
    let mut cursor = Length::ZERO;
    let mut room = bar.lead;
    for (index, (placed, marks)) in beats.iter().zip(marks).enumerate() {
        if placed.at > cursor {
            words.push(format!("{}s{}", grace_room(room), placed.at.minus(cursor)));
            room = Length::ZERO;
        }
        cursor = placed.end();
        words.extend(marks.ending.iter().cloned());
        words.extend(marks.before.iter().cloned());
        let (after, graces): (Vec<&GraceChord>, Vec<&GraceChord>) =
            placed.graces.iter().partition(|grace| grace.after);
        let taken = graces
            .iter()
            .fold(Length::ZERO, |sum, grace| sum.plus(grace.length()));
        let joined = graces.last().and_then(|grace| grace.join);
        if !graces.is_empty() {
            words.push(grace_notes(&graces, room.minus(taken), joined));
        } else if !room.is_zero() {
            words.push(grace_room(room).trim_end().to_string());
        }
        room = Length::ZERO;
        if let Some(group) = groups.iter().find(|group| group.first == index) {
            words.push(format!("\\tuplet {}/{} {{", group.actual, group.normal));
        }
        let mut note = beat(placed, marks);
        if joined == Some(GraceJoin::Slur) && !graces.is_empty() {
            note.push_str("\\=9)");
        }
        if after.is_empty() {
            words.push(note);
        } else {
            let after: Vec<String> = after.iter().map(|grace| grace_chord(grace)).collect();
            words.push(format!("\\afterGrace {note} {{ {} }}", after.join(" ")));
        }
        if groups.iter().any(|group| group.last == index) {
            words.push("}".to_string());
        }
    }
    let rest = bar.length.minus(cursor);
    if !rest.is_zero() {
        words.push(format!("s{rest}"));
    }
    words.join(" ")
}

fn grace_notes(graces: &[&GraceChord], room: Length, joined: Option<GraceJoin>) -> String {
    let slashed = graces.len() == 1 && graces.iter().all(|grace| grace.slash);
    let kind = if slashed { "\\slashedGrace" } else { "\\grace" };
    let mut notes: Vec<String> = Vec::new();
    if !room.is_zero() {
        notes.push(format!("s{room}"));
    }
    notes.extend(graces.iter().map(|grace| grace_chord(grace)));
    if let Some(last) = notes.last_mut() {
        match joined {
            Some(GraceJoin::Slur) => last.push_str("\\=9("),
            Some(GraceJoin::Slide) => last.push_str("\\glissando"),
            None => {}
        }
    }
    format!("{kind} {{ {} }}", notes.join(" "))
}

fn grace_chord(grace: &GraceChord) -> String {
    let head = |head: &GraceHead| {
        let dead = if head.dead { "\\deadNote " } else { "" };
        (
            format!("{dead}{}", head.sound.text()),
            head.string
                .map(|string| format!("\\{string}"))
                .unwrap_or_default(),
        )
    };
    let value = grace.value.denominator().min(FINEST).next_power_of_two();
    notes(
        &grace.heads.iter().map(head).collect::<Vec<_>>(),
        &value.to_string(),
    )
}

/// One note, or a chord, of `length`.
fn notes(heads: &[(String, String)], length: &str) -> String {
    match heads {
        [(note, after)] => format!("{note}{length}{after}"),
        heads => {
            let heads: Vec<String> = heads
                .iter()
                .map(|(note, after)| format!("{note}{after}"))
                .collect();
            format!("<{}>{length}", heads.join(" "))
        }
    }
}

fn beat(placed: &Placed, marks: &BeatMarks) -> String {
    let mut length = value(&placed.beat.duration);
    if let Some(strokes) = marks.tremolo {
        length.push_str(&format!(":{strokes}"));
    }
    let mut text = if placed.heads.is_empty() {
        format!("r{length}")
    } else {
        let heads: Vec<(String, String)> = placed
            .heads
            .iter()
            .zip(&marks.heads)
            .map(|(head, (before, after))| {
                (format!("{before}{}", head.sound.text()), after.clone())
            })
            .collect();
        notes(&heads, &length)
    };
    text.push_str(&marks.after.concat());
    if marks.fermata {
        text.push_str("\\fermata");
    }
    text
}

/// A written length: `8.`; one that isn't a note value as the longer one
/// cut short.
fn value(duration: &Duration) -> String {
    let unit = duration.base.denominator();
    let dots = ".".repeat(usize::from(duration.dots));
    let shown = if unit.is_power_of_two() {
        unit.min(FINEST)
    } else {
        (unit.min(FINEST).next_power_of_two() / 2).max(1)
    };
    if shown == unit {
        format!("{unit}{dots}")
    } else {
        format!("{shown}{dots}*{shown}/{unit}")
    }
}

/// Beats under one tuplet bracket, by index.
#[derive(Debug, PartialEq, Eq)]
struct Tuplet {
    first: usize,
    last: usize,
    actual: u8,
    normal: u8,
}

/// The tuplets of a bar's beats: beats of one ratio, up to where they fill
/// the time of `normal` of their shortest.
fn tuplets(beats: &[Placed]) -> Vec<Tuplet> {
    let ratio = |placed: &Placed| {
        let tuplet = placed.beat.duration.tuplet?;
        let real = tuplet.actual > 0 && tuplet.normal > 0 && tuplet.actual != tuplet.normal;
        real.then_some((tuplet.actual, tuplet.normal))
    };
    let mut groups: Vec<Tuplet> = Vec::new();
    // The open group's written length so far, and its shortest beat's.
    let mut open: Option<(Length, Length)> = None;
    for (index, placed) in beats.iter().enumerate() {
        let Some((actual, normal)) = ratio(placed) else {
            open = None;
            continue;
        };
        let written = Length::written(&placed.beat.duration);
        let (total, shortest) = match (open, groups.last_mut()) {
            (Some((total, shortest)), Some(group))
                if (group.actual, group.normal) == (actual, normal)
                    && beats[index - 1].end() == placed.at =>
            {
                group.last = index;
                (total.plus(written), shortest.min(written))
            }
            _ => {
                groups.push(Tuplet {
                    first: index,
                    last: index,
                    actual,
                    normal,
                });
                (written, written)
            }
        };
        let full = shortest.scaled(u64::from(actual), 1);
        open = (!total.is_multiple_of(full)).then_some((total, shortest));
    }
    groups
}

/// A track's clefs, one per change.
pub(super) fn clefs(score: &Score, track_index: usize, bars: &[Bar]) -> String {
    let Some(track) = score.tracks.get(track_index) else {
        return String::new();
    };
    let rule = clef_rule(score, track_index, track);
    let mut clef = rule.apply(staff_clef(score, track));
    let mut lines = Lines::default();
    for (index, (bar, measure)) in bars.iter().zip(&score.timeline).enumerate() {
        let given = track
            .measures
            .get(&measure.index)
            .and_then(|data| data.clef);
        let new = given.map_or(clef, |given| rule.apply(given));
        let skip = format!("{}s{}", grace_room(bar.lead), bar.length);
        if new != clef || index == 0 {
            clef = new;
            lines.bar(index, &format!("\\clef \"{}\" {skip}", syntax::clef(clef)));
        } else if bar.lead.is_zero() {
            lines.plain(index, &skip);
        } else {
            lines.bar(index, &skip);
        }
    }
    lines.end("")
}

/// A verse: each syllable from its beat to the next one's.
pub(super) fn verse(row: &[Syllable], score: &Score, bars: &[Bar], times: &Times) -> String {
    let mut lines = Lines::default();
    let mut left = row.iter().peekable();
    for (index, (bar, measure)) in bars.iter().zip(&score.timeline).enumerate() {
        let mut syllables: Vec<(Length, &Syllable)> = Vec::new();
        while let Some(syllable) = left.next_if(|syllable| syllable.at.bar <= index) {
            let at = times.at(index, syllable.at.tick, measure.quarter());
            if at < bar.length && syllables.last().is_none_or(|(last, _)| *last < at) {
                syllables.push((at, syllable));
            }
        }
        let Some((first, _)) = syllables.first() else {
            lines.plain(index, &format!("\\skip {}", bar.length));
            continue;
        };
        let mut words: Vec<String> = Vec::new();
        if !first.is_zero() {
            words.push(format!("\\skip {first}"));
        }
        let ends = syllables.iter().skip(1).map(|(at, _)| *at);
        for ((at, syllable), end) in syllables.iter().zip(ends.chain([bar.length])) {
            let mut word = format!("{}{}", syntax::quoted(&syllable.text), end.minus(*at));
            if syllable.hyphen {
                word.push_str(" --");
            } else if syllable.extend {
                word.push_str(" __");
            }
            words.push(word);
        }
        lines.bar(index, &words.join(" "));
    }
    lines.end("")
}
