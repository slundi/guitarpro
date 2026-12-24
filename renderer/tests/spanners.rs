//! Slurs, octave lines, hairpins, dynamics, volta brackets, let ring,
//! palm mute, vibrato and trill lines.
#![cfg(feature = "bravura")]

mod common;

use common::{TestResult, base, musicxml, parse_musicxml, score};
use guitarpro::model::optimized::LoadedScore;
use renderer::scene::{Item, StaffKind, SystemScene, TextStyle};
use renderer::{BBox, Glyph, RenderOptions, Scene, SmuflFont, StaffChoice, layout_scene};

fn scene(score: &LoadedScore, staves: StaffChoice, per_system: u16) -> TestResult<Scene> {
    let options = RenderOptions {
        bars_per_system: Some(per_system),
        staves,
        ..base()
    };
    Ok(layout_scene(score, &SmuflFont::bravura()?, &options)?)
}

fn items(system: &SystemScene) -> impl Iterator<Item = &Item> {
    system.bars.iter().flat_map(|bar| &bar.items)
}

/// The boxes of a system's curves (slurs and ties: outlines that aren't
/// beams).
fn curves(system: &SystemScene) -> TestResult<Vec<BBox>> {
    let font = SmuflFont::bravura()?;
    Ok(items(system)
        .filter(|item| match item {
            Item::Shape { path } => path
                .commands()
                .iter()
                .any(|command| matches!(command, renderer::PathCommand::CurveTo { .. })),
            _ => false,
        })
        .map(|item| item.bounds(&font))
        .collect())
}

/// Each of a glyph's places in a system.
fn glyphs(system: &SystemScene, wanted: Glyph) -> Vec<(f32, f32)> {
    items(system)
        .filter_map(|item| match item {
            Item::Glyph { glyph, at } if *glyph == wanted => Some((at.x, at.y)),
            _ => None,
        })
        .collect()
}

/// The words (not fret numbers or tempo marks) of a system, with their
/// places.
fn words(system: &SystemScene) -> Vec<(String, f32, f32)> {
    items(system)
        .filter_map(|item| match item {
            Item::Text {
                text, at, style, ..
            } if *style != TextStyle::Digits && !text.starts_with("= ") => {
                Some((text.clone(), at.x, at.y))
            }
            _ => None,
        })
        .collect()
}

/// The lines leaning as a hairpin's sides do, as (left y, right y).
fn slanted(system: &SystemScene) -> Vec<(f32, f32)> {
    items(system)
        .filter_map(|item| match item {
            Item::Line { from, to, .. }
                if (from.y - to.y).abs() > 0.01 && (from.x - to.x).abs() > 0.5 =>
            {
                Some((from.y, to.y))
            }
            _ => None,
        })
        .collect()
}

fn staff_top(system: &SystemScene, kind: StaffKind) -> Option<f32> {
    system
        .staves
        .iter()
        .find(|staff| staff.kind == kind)
        .map(|staff| staff.top)
}

/// A part of quarter-note bars in 4/4: each bar's `<note>`s and marks.
fn part(bars: &[&str]) -> TestResult<LoadedScore> {
    let mut xml = String::from(
        "<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\">\
         <part-name>P</part-name></score-part></part-list><part id=\"P1\">",
    );
    for (index, bar) in bars.iter().enumerate() {
        xml.push_str(&format!("<measure number=\"{}\">", index + 1));
        if index == 0 {
            xml.push_str(
                "<attributes><divisions>1</divisions><key><fifths>0</fifths></key>\
                 <time><beats>4</beats><beat-type>4</beat-type></time>\
                 <clef><sign>G</sign><line>2</line></clef></attributes>",
            );
        }
        xml.push_str(bar);
        xml.push_str("</measure>");
    }
    xml.push_str("</part></score-partwise>");
    parse_musicxml(&xml)
}

fn note(step: char, octave: u8, notations: &str) -> String {
    format!(
        "<note><pitch><step>{step}</step><octave>{octave}</octave></pitch>\
         <duration>1</duration><type>quarter</type><notations>{notations}</notations></note>"
    )
}

fn four(notes: [(char, u8, &str); 4]) -> String {
    notes
        .iter()
        .map(|(step, octave, notations)| note(*step, *octave, notations))
        .collect()
}

const SLUR_ON: &str = "<slur type=\"start\" number=\"1\"/>";
const SLUR_OFF: &str = "<slur type=\"stop\" number=\"1\"/>";

#[test]
fn a_slur_runs_across_bars_and_systems() -> TestResult {
    let file = score("slur_over_3_measures.gp")?;
    let joined = scene(&file, StaffChoice::Both, 4)?;
    // One on the score, one on the tab.
    let whole = curves(&joined.systems[0])?;
    assert_eq!(whole.len(), 2, "{whole:?}");
    let score_top = staff_top(&joined.systems[0], StaffKind::Score).unwrap_or_default();
    // Clear of the G on the staff's top.
    assert!(whole[0].south_west.y < score_top - 0.5, "{whole:?}");

    let split = scene(&file, StaffChoice::Score, 1)?;
    assert_eq!(split.systems.len(), 3);
    for (index, system) in split.systems.iter().enumerate() {
        let pieces = curves(system)?;
        assert_eq!(pieces.len(), 1, "system {index}");
        let piece = pieces[0];
        if index < 2 {
            // To the system's end.
            assert!(piece.north_east.x > system.width - 0.5, "{piece:?}");
        }
        if index > 0 {
            assert!(piece.south_west.x <= system.music_start + 0.1, "{piece:?}");
        }
    }
    Ok(())
}

#[test]
fn slurs_go_opposite_the_stems() -> TestResult {
    let slurred = |step, octave| {
        four([
            (step, octave, SLUR_ON),
            (step, octave, ""),
            (step, octave, SLUR_OFF),
            (step, octave, ""),
        ])
    };
    let (low, high) = (slurred('E', 4), slurred('E', 5));
    let drawn = scene(&part(&[&low, &high])?, StaffChoice::Score, 4)?;
    let slurs = curves(&drawn.systems[0])?;
    assert_eq!(slurs.len(), 2);
    // E4 is on the bottom line (y = 4), E5 in the top space.
    assert!(slurs[0].south_west.y > 4.0, "{slurs:?}");
    assert!(slurs[1].north_east.y < 0.6, "{slurs:?}");
    Ok(())
}

#[test]
fn a_slur_goes_over_what_it_covers() -> TestResult {
    let bar = four([
        ('C', 5, SLUR_ON),
        ('C', 7, ""),
        ('C', 5, ""),
        ('C', 5, SLUR_OFF),
    ]);
    let drawn = scene(&part(&[&bar])?, StaffChoice::Score, 4)?;
    let slurs = curves(&drawn.systems[0])?;
    // C7 is 7 steps above A5, the first ledger line: y = −5.5.
    assert_eq!(slurs.len(), 1);
    assert!(slurs[0].south_west.y < -6.0, "{slurs:?}");
    Ok(())
}

#[test]
fn a_slur_never_ended_is_short() -> TestResult {
    let bar = four([('C', 5, SLUR_ON), ('C', 5, ""), ('C', 5, ""), ('C', 5, "")]);
    let drawn = scene(&part(&[&bar])?, StaffChoice::Score, 4)?;
    let slurs = curves(&drawn.systems[0])?;
    assert_eq!(slurs.len(), 1);
    assert!((slurs[0].width() - 2.5).abs() < 0.1, "{slurs:?}");
    Ok(())
}

fn ending(number: u8, start: bool, repeat: bool) -> String {
    let (location, kind) = if start {
        ("left", "start")
    } else {
        ("right", "stop")
    };
    let repeat = if repeat {
        "<repeat direction=\"backward\"/>"
    } else {
        ""
    };
    format!(
        "<barline location=\"{location}\"><ending number=\"{number}\" type=\"{kind}\"/>\
         {repeat}</barline>"
    )
}

#[test]
fn ties_and_slurs_into_a_second_ending_are_open() -> TestResult {
    let tie = |kind: &str| format!("<tied type=\"{kind}\"/>");
    let tied = |step: char, kinds: &[&str], notations: &str| {
        let ties: String = kinds
            .iter()
            .map(|kind| format!("<tie type=\"{kind}\"/>"))
            .collect();
        let marks: String = kinds.iter().map(|kind| tie(kind)).collect();
        format!(
            "<note><pitch><step>{step}</step><octave>5</octave></pitch><duration>4</duration>\
             {ties}<type>whole</type><notations>{marks}{notations}</notations></note>"
        )
    };
    let bars = [
        tied('C', &["start"], ""),
        format!(
            "{}{}{}",
            ending(1, true, false),
            tied('C', &["stop"], SLUR_ON),
            ending(1, false, true)
        ),
        format!(
            "{}{}{}",
            ending(2, true, false),
            tied('C', &["stop"], SLUR_OFF),
            ending(2, false, false)
        ),
    ];
    let bars: Vec<&str> = bars.iter().map(String::as_str).collect();
    let drawn = scene(&part(&bars)?, StaffChoice::Score, 4)?;
    let system = &drawn.systems[0];
    // The second bracket's number is 0.5 after its bar's start.
    let second = words(system)[1].1 - 0.5;
    let arcs = curves(system)?;
    // The tie; the second ending's incoming tie; the slur's two stubs.
    assert_eq!(arcs.len(), 4, "{arcs:?}");
    // Nothing runs from the first ending into the second one.
    assert!(
        arcs.iter()
            .all(|arc| arc.north_east.x < second || arc.south_west.x > second),
        "{second} {arcs:?}"
    );
    Ok(())
}

#[test]
fn volta_brackets() -> TestResult {
    let drawn = scene(&score("volta.gp")?, StaffChoice::Both, 4)?;
    let system = &drawn.systems[0];
    let numbers = words(system);
    let texts: Vec<&str> = numbers.iter().map(|(text, ..)| text.as_str()).collect();
    assert_eq!(texts, vec!["1., 2.", "3."]);
    // On one height, above the score only.
    assert_eq!(numbers[0].2, numbers[1].2);
    assert!(numbers[0].2 < staff_top(system, StaffKind::Score).unwrap_or_default());

    let five = scene(
        &musicxml("45d-Repeats-MultipleEndings.xml")?,
        StaffChoice::Score,
        20,
    )?;
    assert_eq!(words(&five.systems[0]).len(), 5);
    // A bracket going on in the next system: no number again.
    let split = scene(
        &musicxml("45d-Repeats-MultipleEndings.xml")?,
        StaffChoice::Score,
        3,
    )?;
    let counts: Vec<usize> = split
        .systems
        .iter()
        .map(|system| words(system).len())
        .collect();
    assert_eq!(counts.iter().sum::<usize>(), 5, "{counts:?}");
    Ok(())
}

#[test]
fn octave_lines_move_the_notes() -> TestResult {
    let drawn = scene(&score("ottava1.gp")?, StaffChoice::Score, 8)?;
    let system = &drawn.systems[0];
    let count = |glyph| glyphs(system, glyph).len();
    assert_eq!(count(Glyph::OttavaAlta), 2);
    assert_eq!(count(Glyph::OttavaBassaVb), 1);
    assert_eq!(count(Glyph::QuindicesimaAlta), 1);
    assert_eq!(count(Glyph::QuindicesimaBassaMb), 1);
    // 8va above the staff, 8vb below it.
    assert!(glyphs(system, Glyph::OttavaAlta)[0].1 < 0.0);
    assert!(glyphs(system, Glyph::OttavaBassaVb)[0].1 > 4.0);

    let octave = "<direction><direction-type><octave-shift type=\"down\" size=\"8\"/>\
                  </direction-type></direction>";
    let stop = "<direction><direction-type><octave-shift type=\"stop\" size=\"8\"/>\
                </direction-type></direction>";
    let bar = format!(
        "{}{octave}{}{}{stop}{}",
        note('C', 6, ""),
        note('C', 6, ""),
        note('C', 6, ""),
        note('C', 6, "")
    );
    let drawn = scene(&part(&[&bar])?, StaffChoice::Score, 4)?;
    let heads = glyphs(&drawn.systems[0], Glyph::NoteheadBlack);
    let ys: Vec<f32> = heads.iter().map(|(_, y)| *y).collect();
    // An octave is 3.5 spaces.
    assert_eq!(ys, vec![-2.0, 1.5, 1.5, -2.0]);
    // Across a system break, the 8va again.
    let four = format!("{octave}{}", four([('C', 6, ""); 4]));
    let more = format!("{}{stop}", self::four([('C', 6, ""); 4]));
    let split = scene(&part(&[&four, &more])?, StaffChoice::Score, 1)?;
    for system in &split.systems {
        assert_eq!(glyphs(system, Glyph::OttavaAlta).len(), 1);
    }
    Ok(())
}

#[test]
fn hairpins_open_and_close() -> TestResult {
    let file = score("crescendo-diminuendo.gp")?;
    let drawn = scene(&file, StaffChoice::Score, 4)?;
    let sides = slanted(&drawn.systems[0]);
    assert_eq!(sides.len(), 4, "{sides:?}");
    // The crescendo opens to the right, the diminuendo closes.
    assert!(sides[0].0 > sides[0].1 && sides[1].0 < sides[1].1);
    assert_eq!(sides[0].0, sides[1].0);
    assert_eq!(sides[2].1, sides[3].1);
    // Under the score, above the tab.
    let both = scene(&file, StaffChoice::Both, 4)?;
    let system = &both.systems[0];
    let tab = staff_top(system, StaffKind::Tab).unwrap_or_default();
    for (left, right) in slanted(system) {
        assert!(left > 4.0 && right > 4.0 && left < tab && right < tab);
    }
    Ok(())
}

fn wedge(kind: &str) -> String {
    format!("<direction><direction-type><wedge type=\"{kind}\"/></direction-type></direction>")
}

fn dynamic(level: &str) -> String {
    format!(
        "<direction><direction-type><dynamics><{level}/></dynamics></direction-type></direction>"
    )
}

#[test]
fn a_hairpin_split_by_a_system_break_goes_on_opening() -> TestResult {
    let plain = four([('C', 5, ""); 4]);
    let first = format!("{}{plain}", wedge("crescendo"));
    let last = format!("{plain}{}", wedge("stop"));
    let drawn = scene(&part(&[&first, &last])?, StaffChoice::Score, 1)?;
    let opening = |system: &SystemScene| -> Vec<f32> {
        let sides = slanted(system);
        vec![
            (sides[0].0 - sides[1].0).abs(),
            (sides[0].1 - sides[1].1).abs(),
        ]
    };
    let (start, end) = (opening(&drawn.systems[0]), opening(&drawn.systems[1]));
    assert_eq!(start[0], 0.0);
    assert!((start[1] - end[0]).abs() < 0.01, "{start:?} {end:?}");
    assert!((end[1] - 1.2).abs() < 0.01, "{end:?}");
    Ok(())
}

#[test]
fn dynamics_line_up_with_hairpins() -> TestResult {
    let plain = four([('C', 5, ""); 4]);
    let bars = [
        format!(
            "{}{}{plain}{}",
            dynamic("p"),
            wedge("crescendo"),
            wedge("stop")
        ),
        format!("{}{plain}", dynamic("ff")),
    ];
    let drawn = scene(&part(&[&bars[0], &bars[1]])?, StaffChoice::Score, 4)?;
    let system = &drawn.systems[0];
    let (soft, loud) = (
        glyphs(system, Glyph::DynamicPiano),
        glyphs(system, Glyph::DynamicFF),
    );
    assert_eq!((soft.len(), loud.len()), (1, 1));
    assert_eq!(soft[0].1, loud[0].1);
    let font = SmuflFont::bravura()?;
    let right_of_p = soft[0].0
        + font
            .bbox(Glyph::DynamicPiano)
            .map_or(0.0, |bounds| bounds.north_east.x);
    for item in items(system) {
        if let Item::Line { from, to, .. } = item
            && (from.y - to.y).abs() > 0.01
            && (from.x - to.x).abs() > 0.5
        {
            assert!(from.x > right_of_p && to.x < loud[0].0);
        }
    }
    Ok(())
}

#[test]
fn neighbouring_dynamics_do_not_touch() -> TestResult {
    let drawn = scene(&score("dynamic.gp")?, StaffChoice::Both, 4)?;
    let font = SmuflFont::bravura()?;
    let marks = [
        Glyph::DynamicPPP,
        Glyph::DynamicPP,
        Glyph::DynamicPiano,
        Glyph::DynamicMP,
        Glyph::DynamicMF,
        Glyph::DynamicForte,
        Glyph::DynamicFF,
        Glyph::DynamicFFF,
    ];
    let mut reach = 0.0;
    for glyph in marks {
        let places = glyphs(&drawn.systems[0], glyph);
        assert_eq!(places.len(), 1, "{glyph:?}");
        let bounds = font.bbox(glyph).unwrap_or_default();
        assert!(places[0].0 + bounds.south_west.x > reach, "{glyph:?}");
        reach = places[0].0 + bounds.north_east.x;
    }
    Ok(())
}

#[test]
fn every_dynamic_is_drawn() -> TestResult {
    let levels = [
        "pppppp", "ppppp", "pppp", "ffff", "fffff", "ffffff", "fp", "pf", "sf", "sfp", "sfpp",
        "sfz", "sffz", "sfzp", "rf", "rfz", "fz", "n",
    ];
    for level in levels {
        let bar = format!("{}{}", dynamic(level), four([('C', 5, ""); 4]));
        let drawn = scene(&part(&[&bar])?, StaffChoice::Score, 4)?;
        let below = items(&drawn.systems[0])
            .filter(|item| matches!(item, Item::Glyph { at, .. } if at.y > 5.0))
            .count();
        assert_eq!(below, 1, "{level}");
    }
    let other = "<direction><direction-type><dynamics><other-dynamics>poco f</other-dynamics>\
                 </dynamics></direction-type></direction>";
    let bar = format!("{other}{}", four([('C', 5, ""); 4]));
    let drawn = scene(&part(&[&bar])?, StaffChoice::Score, 4)?;
    let texts: Vec<String> = words(&drawn.systems[0])
        .into_iter()
        .map(|(text, ..)| text)
        .collect();
    assert_eq!(texts, vec!["poco f"]);
    Ok(())
}

#[test]
fn let_ring_and_palm_mute_go_over_the_tab() -> TestResult {
    for (file, text) in [("let-ring.gp", "let ring"), ("palm-mute.gp5", "P.M.")] {
        let file = score(file)?;
        for (staves, kind) in [
            (StaffChoice::Both, StaffKind::Tab),
            (StaffChoice::Tab, StaffKind::Tab),
            (StaffChoice::Score, StaffKind::Score),
        ] {
            let drawn = scene(&file, staves, 4)?;
            let system = &drawn.systems[0];
            let found = words(system);
            assert!(!found.is_empty(), "{text}");
            let top = staff_top(system, kind).unwrap_or_default();
            for (word, _, y) in &found {
                assert_eq!(word, text);
                assert!(*y < top && *y > top - 6.0, "{text} {y} {top}");
            }
            if staves == StaffChoice::Both {
                assert!(found.iter().all(|(_, _, y)| *y > 4.0));
            }
        }
    }
    Ok(())
}

#[test]
fn words_stay_in_their_bar_and_dashes_end_in_a_hook() -> TestResult {
    let demo = score("Demo v5.gp5")?;
    let options = RenderOptions {
        bar_count: Some(4),
        staves: StaffChoice::Both,
        ..base()
    };
    let font = SmuflFont::bravura()?;
    let drawn = layout_scene(&demo, &font, &options)?;
    let system = &drawn.systems[0];
    let tab = staff_top(system, StaffKind::Tab).unwrap_or_default();
    for bar in &system.bars {
        // Its right barline: the longest upright line.
        let barline = bar
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Line { from, to, .. } if from.x == to.x && to.y > tab && from.y < tab => {
                    Some(from.x)
                }
                _ => None,
            })
            .fold(0.0_f32, f32::max);
        for item in &bar.items {
            if matches!(item, Item::Text { text, .. } if text == "P.M.") {
                assert!(item.bounds(&font).north_east.x < barline);
            }
        }
    }
    Ok(())
}

#[test]
fn vibrato_and_trills_are_wavy() -> TestResult {
    let file = score("vibrato.gp")?;
    let drawn = scene(&file, StaffChoice::Both, 4)?;
    let system = &drawn.systems[0];
    let waves = glyphs(system, Glyph::GuitarVibratoStroke);
    let tab = staff_top(system, StaffKind::Tab).unwrap_or_default();
    assert!(waves.len() > 4);
    assert!(waves.iter().all(|(_, y)| *y < tab && *y > 4.0));

    let drawn = scene(&score("trill.gp")?, StaffChoice::Both, 4)?;
    let system = &drawn.systems[0];
    let signs = glyphs(system, Glyph::OrnamentTrill);
    assert_eq!(signs.len(), 1);
    assert!(signs[0].1 < 0.0);
    assert!(glyphs(system, Glyph::WiggleTrill).len() >= 2);

    // A trill with its line across a system break: "tr" once.
    let on = "<ornaments><trill-mark/><wavy-line type=\"start\"/></ornaments>";
    let off = "<ornaments><wavy-line type=\"stop\"/></ornaments>";
    let first = four([('C', 5, on), ('C', 5, ""), ('C', 5, ""), ('C', 5, "")]);
    let last = four([('C', 5, ""), ('C', 5, off), ('C', 5, ""), ('C', 5, "")]);
    let split = scene(&part(&[&first, &last])?, StaffChoice::Score, 1)?;
    let signs: Vec<usize> = split
        .systems
        .iter()
        .map(|system| glyphs(system, Glyph::OrnamentTrill).len())
        .collect();
    assert_eq!(signs, vec![1, 0]);
    assert!(
        split
            .systems
            .iter()
            .all(|system| glyphs(system, Glyph::WiggleTrill).len() > 2)
    );
    Ok(())
}
