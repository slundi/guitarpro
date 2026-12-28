//! Names of string tunings.

/// A tuning (MIDI pitches) with its lowest string first: the GP3–5 and GP7
/// imports list the highest first, GP6's the lowest.
pub fn low_to_high(mut tuning: Vec<i16>) -> Vec<i16> {
    if tuning.first() > tuning.last() {
        tuning.reverse();
    }
    tuning
}

/// Named tunings (MIDI pitches, lowest string first).
const TUNINGS: &[(&str, &[i16])] = &[
    ("Standard", &[40, 45, 50, 55, 59, 64]),
    ("Drop D", &[38, 45, 50, 55, 59, 64]),
    ("Eb Standard", &[39, 44, 49, 54, 58, 63]),
    ("D Standard", &[38, 43, 48, 53, 57, 62]),
    ("Drop C", &[36, 43, 48, 53, 57, 62]),
    ("DADGAD", &[38, 45, 50, 55, 57, 62]),
    ("Open G", &[38, 43, 50, 55, 59, 62]),
    ("Open D", &[38, 45, 50, 54, 57, 62]),
    ("Open E", &[40, 47, 52, 56, 59, 64]),
    // 7-string guitar.
    ("Standard", &[35, 40, 45, 50, 55, 59, 64]),
    // 4- and 5-string bass.
    ("Standard", &[28, 33, 38, 43]),
    ("Standard", &[23, 28, 33, 38, 43]),
];

/// The name of a tuning given lowest string first, if it's a known one.
pub fn tuning_name(low_to_high: &[i16]) -> Option<&'static str> {
    TUNINGS
        .iter()
        .find(|(_, pitches)| *pitches == low_to_high)
        .map(|(name, _)| *name)
}
