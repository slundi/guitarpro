//! A track's instrument for search: its General MIDI program name, and a
//! coarse family used as the filter.

use guitarpro::audio::midi::CHANNEL_DEFAULT_NAMES;

/// The instrument families, in the order the GM program table runs.
pub const FAMILIES: &[&str] = &[
    "Guitar",
    "Bass",
    "Drums",
    "Keys",
    "Strings",
    "Brass",
    "Reed/Pipe",
    "Synth",
    "Vocals",
    "Other",
];

/// The GM program's name ("Distortion Guitar"); "Drums" for a percussion
/// track, whatever its program.
pub fn instrument_name(program: u8, percussion: bool) -> &'static str {
    if percussion {
        return "Drums";
    }
    CHANNEL_DEFAULT_NAMES
        .get(usize::from(program))
        .copied()
        .unwrap_or("Other")
}

/// The family of a GM program (0–127):
/// piano, chromatic percussion and organ are Keys; string ensembles count
/// as Strings; choir, voice and the voice lead (52–54, 85) are Vocals;
/// ethnic, percussive and sound effects are Other.
pub fn instrument_family(program: u8, percussion: bool) -> &'static str {
    if percussion {
        return "Drums";
    }
    match program {
        0..=23 => "Keys",
        24..=31 => "Guitar",
        32..=39 => "Bass",
        40..=51 => "Strings",
        52..=54 | 85 => "Vocals",
        56..=63 => "Brass",
        64..=79 => "Reed/Pipe",
        80..=103 => "Synth",
        _ => "Other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_come_from_the_gm_table() {
        assert_eq!(instrument_name(0, false), "Piano");
        assert_eq!(instrument_name(30, false), "Distortion Guitar");
        assert_eq!(instrument_name(30, true), "Drums");
        assert_eq!(instrument_name(200, false), "Other");
    }

    #[test]
    fn families_follow_the_gm_ranges() {
        let cases = [
            (0, "Keys"),
            (19, "Keys"),
            (24, "Guitar"),
            (31, "Guitar"),
            (33, "Bass"),
            (40, "Strings"),
            (48, "Strings"),
            (52, "Vocals"),
            (54, "Vocals"),
            (55, "Other"),
            (56, "Brass"),
            (65, "Reed/Pipe"),
            (73, "Reed/Pipe"),
            (81, "Synth"),
            (85, "Vocals"),
            (90, "Synth"),
            (105, "Other"),
            (127, "Other"),
        ];
        for (program, family) in cases {
            assert_eq!(
                instrument_family(program, false),
                family,
                "program {program}"
            );
        }
        assert_eq!(instrument_family(25, true), "Drums");
    }

    #[test]
    fn every_family_is_listed() {
        for program in 0..=127u8 {
            assert!(FAMILIES.contains(&instrument_family(program, false)));
        }
        assert!(FAMILIES.contains(&instrument_family(0, true)));
    }
}
