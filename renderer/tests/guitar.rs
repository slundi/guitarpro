//! Guitar notation: bends, slides, hammer-ons, harmonics, strokes, chords,
//! fingerings, and the words over and under the staves.
#![cfg(feature = "bravura")]

mod common;

use common::{TestResult, base, musicxml, parse_musicxml, render_with, score};
use guitarpro::model::optimized::LoadedScore;
use renderer::scene::{Item, StaffKind, SystemScene, TextStyle};
use renderer::{ChordDisplay, Glyph, RenderOptions, SmuflFont, StaffChoice, layout_scene};

/// The first bars on one line.
fn options(staves: StaffChoice) -> RenderOptions {
    RenderOptions {
        bars_per_system: Some(20),
        bar_count: Some(20),
        staves,
        ..base()
    }
}

fn line(score: &LoadedScore, options: &RenderOptions) -> TestResult<SystemScene> {
    let scene = layout_scene(score, &SmuflFont::bravura()?, options)?;
    Ok(scene.systems.into_iter().next().ok_or("no system")?)
}

fn both(name: &str) -> TestResult<SystemScene> {
    line(&score(name)?, &options(StaffChoice::Both))
}

fn items(system: &SystemScene) -> impl Iterator<Item = &Item> {
    system.bars.iter().flat_map(|bar| &bar.items)
}

/// Each text of a system with its place: the fret numbers, or the words.
fn texts(system: &SystemScene, numbers: bool) -> Vec<(String, f32, f32)> {
    items(system)
        .filter_map(|item| match item {
            Item::Text {
                text, at, style, ..
            } if (*style == TextStyle::Digits) == numbers => Some((text.clone(), at.x, at.y)),
            _ => None,
        })
        .collect()
}

fn count(system: &SystemScene, wanted: &str) -> usize {
    texts(system, false)
        .iter()
        .filter(|(text, ..)| text == wanted)
        .count()
}

fn has_number(system: &SystemScene, wanted: &str) -> bool {
    texts(system, true).iter().any(|(text, ..)| text == wanted)
}

/// Each of a glyph's places, at any size.
fn glyphs(system: &SystemScene, wanted: Glyph) -> Vec<(f32, f32)> {
    items(system)
        .filter_map(|item| match item {
            Item::Glyph { glyph, at } | Item::Scaled { glyph, at, .. } if *glyph == wanted => {
                Some((at.x, at.y))
            }
            _ => None,
        })
        .collect()
}

/// The slanted lines, as (left y, right y): slides.
fn slanted(system: &SystemScene) -> Vec<(f32, f32)> {
    items(system)
        .filter_map(|item| match item {
            Item::Line { from, to, .. }
                if (from.y - to.y).abs() > 0.01 && (from.x - to.x).abs() > 0.4 =>
            {
                Some((from.y, to.y))
            }
            _ => None,
        })
        .collect()
}

fn tab_top(system: &SystemScene) -> TestResult<f32> {
    Ok(system
        .staves
        .iter()
        .find(|staff| staff.kind == StaffKind::Tab)
        .ok_or("no tab")?
        .top)
}

/// The fret numbers with their distance from the tab's top.
fn frets(system: &SystemScene) -> TestResult<Vec<(String, i32)>> {
    let top = tab_top(system)?;
    Ok(texts(system, true)
        .into_iter()
        .map(|(text, _, y)| (text, ((y - top) * 10.0).round() as i32))
        .collect())
}

#[test]
fn newer_files_have_the_low_string_at_the_bottom_too() -> TestResult {
    // Guitar Pro 6–7 number the strings from the lowest, 3–5 from the
    // highest.
    for name in ["vibrato", "legato-slide", "slide-out-down"] {
        let old = frets(&both(&format!("{name}.gp5"))?)?;
        assert!(!old.is_empty());
        assert_eq!(old, frets(&both(&format!("{name}.gpx"))?)?, "{name}");
        assert_eq!(old, frets(&both(&format!("{name}.gp"))?)?, "{name}");
    }
    Ok(())
}

#[test]
fn bends_go_over_the_tab_with_their_height() -> TestResult {
    let system = both("bend.gp")?;
    let top = tab_top(&system)?;
    let heights: Vec<_> = texts(&system, false)
        .into_iter()
        .filter(|(text, ..)| text == "full")
        .collect();
    assert_eq!(heights.len(), 6);
    assert!(heights.iter().all(|(_, _, y)| *y < top && *y > 4.0));

    // The staff alone has them.
    let alone = line(&score("bend.gp")?, &options(StaffChoice::Score))?;
    assert_eq!(count(&alone, "full"), 6);
    Ok(())
}

#[test]
fn effects_of_a_guitar_pro_5_file() -> TestResult {
    let system = both("Effects.gp5")?;
    let shown = ["x", "(2)", "<5>", "<6>", "24"];
    assert!(shown.iter().all(|text| has_number(&system, text)));
    for word in ["N.H.", "A.H.", "T", "S", "P", "full", "−1", "loltext", "H"] {
        assert_eq!(count(&system, word), 1, "{word}");
    }
    for (glyph, times) in [
        (Glyph::NoteheadDiamondBlack, 3),
        (Glyph::Tremolo1, 1),
        (Glyph::Tremolo2, 1),
        (Glyph::StringsDownBow, 1),
        (Glyph::StringsUpBow, 1),
        (Glyph::NoteheadParenthesisLeft, 1),
    ] {
        assert_eq!(glyphs(&system, glyph).len(), times, "{glyph:?}");
    }
    // Slides on both staves.
    let top = tab_top(&system)?;
    let (on_tab, on_staff): (Vec<_>, Vec<_>) =
        slanted(&system).into_iter().partition(|(y, _)| *y > top);
    assert!(on_tab.len() >= 7 && on_staff.len() >= 6);
    Ok(())
}

#[test]
fn hammer_letters_can_be_off() -> TestResult {
    let file = score("slur_hammer_slur.gp")?;
    let with = line(&file, &options(StaffChoice::Both))?;
    let letters = |system: &SystemScene| count(system, "H") + count(system, "P");
    assert!(letters(&with) > 0);
    let without = RenderOptions {
        hammer_letters: false,
        ..options(StaffChoice::Both)
    };
    assert_eq!(letters(&line(&file, &without)?), 0);
    // On the tab only.
    assert_eq!(
        letters(&line(&file, &options(StaffChoice::Score))?),
        0,
        "score"
    );
    Ok(())
}

#[test]
fn chords_as_names_or_diagrams() -> TestResult {
    let file = score("Chords.gp5")?;
    let show = |chords| -> TestResult<SystemScene> {
        let options = RenderOptions {
            chords,
            ..options(StaffChoice::Both)
        };
        line(&file, &options)
    };
    let dots = |system: &SystemScene| glyphs(system, Glyph::FretboardFilledCircle).len();
    let off = show(ChordDisplay::Off)?;
    assert_eq!((count(&off, "Cadd9"), dots(&off)), (0, 0));
    let names = show(ChordDisplay::Names)?;
    assert_eq!((count(&names, "Cadd9"), dots(&names)), (1, 0));
    let diagrams = show(ChordDisplay::Diagrams)?;
    assert_eq!(count(&diagrams, "Cadd9"), 1);
    assert!(dots(&diagrams) > 20);

    // The names are apart from each other.
    let mut placed: Vec<_> = texts(&names, false)
        .into_iter()
        .filter(|(text, ..)| text.starts_with('C'))
        .collect();
    placed.sort_by(|left, right| left.1.total_cmp(&right.1));
    assert!(
        placed
            .windows(2)
            .all(|pair| { pair[1].1 - pair[0].1 > pair[0].0.chars().count() as f32 * 0.6 })
    );
    Ok(())
}

#[test]
fn verses_are_under_the_staff() -> TestResult {
    let file = musicxml("61b-MultipleLyrics.xml")?;
    let system = line(&file, &options(StaffChoice::Score))?;
    let words = texts(&system, false);
    let row = |wanted: &str| {
        words
            .iter()
            .find(|(text, ..)| text == wanted)
            .map(|(_, _, y)| *y)
            .ok_or(format!("no {wanted}"))
    };
    let (first, second, third) = (row("1.Tra")?, row("RA...")?, row("2.-4./5. tra")?);
    assert!(4.0 < first && first < second && second < third);
    // Hyphens between the syllables.
    let hyphens = items(&system)
        .filter(|item| {
            matches!(item, Item::Line { from, to, .. }
            if from.y == to.y && from.y > 4.0 && to.x - from.x < 1.0)
        })
        .count();
    assert!(hyphens >= 9, "{hyphens}");

    // A chord's and a grace note's syllables stay with their beat.
    let graces = line(
        &musicxml("61f-Lyrics-GracedNotes.xml")?,
        &options(StaffChoice::Score),
    )?;
    for word in ["Ly", "rics", "on", "notes", "with", "graces"] {
        assert_eq!(count(&graces, word), 1, "{word}");
    }
    Ok(())
}

#[test]
fn sections_tempos_and_jumps_are_over_the_staff() -> TestResult {
    let system = both("Demo v5.gp5")?;
    for word in ["Intro", "= 165"] {
        let words = texts(&system, false);
        let (_, _, y) = words
            .iter()
            .find(|(text, ..)| text.trim_matches(|letter: char| !letter.is_ascii_graphic()) == word)
            .ok_or(format!("no {word}"))?;
        assert!(*y < 0.0);
    }
    let system = both("directions.gp")?;
    for jump in ["Fine", "D.C.", "D.C. al Coda", "D.S. al Coda"] {
        assert_eq!(count(&system, jump), 1, "{jump}");
    }
    Ok(())
}

#[test]
fn marks_of_beats() -> TestResult {
    let fermatas = both("fermata.gp")?;
    assert!(!glyphs(&fermatas, Glyph::FermataAbove).is_empty());
    let accents = both("accent.gp")?;
    let marks = [Glyph::ArticAccentAbove, Glyph::ArticAccentBelow];
    assert!(marks.iter().any(|mark| !glyphs(&accents, *mark).is_empty()));
    let taps = both("tap-slap-pop.gp")?;
    assert!(["T", "S", "P"].iter().all(|word| count(&taps, word) > 0));
    let fingers = both("fingering.gp")?;
    let letters = texts(&fingers, false);
    assert!(letters.iter().any(|(text, ..)| text == "i"));
    assert!(letters.iter().any(|(text, ..)| text == "3"));
    Ok(())
}

#[test]
fn rolled_chords_have_an_arrow() -> TestResult {
    let shapes = |system: &SystemScene| {
        items(system)
            .filter(|item| matches!(item, Item::Shape { .. }))
            .count()
    };
    for name in ["arpeggio.gp", "arpeggio.gpx", "brush.gp"] {
        let mut file = score(name)?;
        let with = shapes(&line(&file, &options(StaffChoice::Both))?);
        for track in &mut file.score.tracks {
            for measure in track.measures.values_mut() {
                let beats = measure
                    .voices
                    .values_mut()
                    .flat_map(|voice| &mut voice.beats);
                for beat in beats {
                    beat.gp_stroke = None;
                    for note in &mut beat.notes {
                        note.arpeggiate = None;
                    }
                }
            }
        }
        let without = shapes(&line(&file, &options(StaffChoice::Both))?);
        assert!(with > without, "{name}: {with} {without}");
    }
    Ok(())
}

fn joined(notations: [&str; 2]) -> TestResult<LoadedScore> {
    let note = |octave: u8, notations: &str| {
        format!(
            "<note><pitch><step>C</step><octave>{octave}</octave></pitch><duration>2</duration>\
             <type>half</type><notations>{notations}</notations></note>"
        )
    };
    parse_musicxml(&format!(
        "<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>P</part-name>\
         </score-part></part-list><part id=\"P1\"><measure number=\"1\"><attributes>\
         <divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time>\
         </attributes>{}{}</measure></part></score-partwise>",
        note(4, notations[0]),
        note(5, notations[1])
    ))
}

#[test]
fn musicxml_joins_are_drawn_once() -> TestResult {
    // One line, and none out of the second note.
    let slide = joined(["<slide type=\"start\"/>", "<slide type=\"stop\"/>"])?;
    let system = line(&slide, &options(StaffChoice::Score))?;
    let lines = slanted(&system);
    assert_eq!(lines.len(), 1);
    assert!(lines[0].0 > lines[0].1, "{lines:?}");

    let hammer = joined([
        "<technical><hammer-on type=\"start\">H</hammer-on></technical>",
        "<technical><hammer-on type=\"stop\"/></technical>",
    ])?;
    let system = line(&hammer, &options(StaffChoice::Score))?;
    let curves = items(&system)
        .filter(|item| matches!(item, Item::Shape { .. }))
        .count();
    assert_eq!(curves, 1);
    Ok(())
}

#[test]
fn control_characters_stay_out_of_the_svg() -> TestResult {
    let mut file = score("text.gp")?;
    let beats = file
        .score
        .tracks
        .iter_mut()
        .flat_map(|track| track.measures.values_mut())
        .flat_map(|measure| measure.voices.values_mut())
        .flat_map(|voice| &mut voice.beats);
    for beat in beats {
        if !beat.gp_text.is_empty() {
            beat.gp_text = "be\u{5}fore & <after>".to_string();
        }
    }
    let svg = render_with(&file, &options(StaffChoice::Both))?;
    assert!(svg.contains("before &amp; &lt;after&gt;"));
    Ok(())
}
