//! Exact lengths, in whole notes.

use std::cmp::Ordering;
use std::fmt;

use crate::model::optimized::beat::Duration;

/// A length of music, as a fraction of a whole note.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Length {
    parts: u64,
    /// Never 0.
    unit: u64,
}

/// Past this denominator a sum is rounded to [`GRID`]ths: only odd tuplets
/// piled up in one bar get there.
const FINEST: u128 = 1 << 32;
const GRID: u128 = 1 << 20;
/// The finest note a bar's length is rounded up to.
const BAR_GRID: u64 = 128;

fn common_divisor(first: u128, second: u128) -> u128 {
    if second == 0 {
        first
    } else {
        common_divisor(second, first % second)
    }
}

impl Length {
    pub(super) const ZERO: Length = Length { parts: 0, unit: 1 };

    pub(super) fn new(parts: u64, unit: u64) -> Self {
        Self::reduced(u128::from(parts), u128::from(unit.max(1)))
    }

    fn reduced(parts: u128, unit: u128) -> Self {
        let divisor = common_divisor(parts, unit).max(1);
        let (mut parts, mut unit) = (parts / divisor, unit / divisor);
        if unit > FINEST {
            parts = (parts * GRID + unit / 2) / unit;
            unit = GRID;
        }
        Length {
            parts: u64::try_from(parts).unwrap_or(u64::MAX),
            unit: u64::try_from(unit).unwrap_or(1),
        }
    }

    /// `ticks` at `quarter` per quarter note.
    pub(super) fn of_ticks(ticks: u32, quarter: u32) -> Self {
        Self::new(u64::from(ticks), 4 * u64::from(quarter))
    }

    /// The length written: value and dots, without the tuplet.
    pub(super) fn written(duration: &Duration) -> Self {
        let dots = u32::from(duration.dots.min(8));
        Self::new(
            (1 << (dots + 1)) - 1,
            u64::from(duration.base.denominator()) << dots,
        )
    }

    /// The length played.
    pub(super) fn of(duration: &Duration) -> Self {
        let written = Self::written(duration);
        match duration.tuplet {
            Some(tuplet) if tuplet.actual > 0 && tuplet.normal > 0 => {
                written.scaled(u64::from(tuplet.normal), u64::from(tuplet.actual))
            }
            _ => written,
        }
    }

    pub(super) fn scaled(self, times: u64, over: u64) -> Self {
        Self::reduced(
            u128::from(self.parts) * u128::from(times),
            u128::from(self.unit) * u128::from(over.max(1)),
        )
    }

    pub(super) fn plus(self, other: Length) -> Self {
        let (unit, other_unit) = (u128::from(self.unit), u128::from(other.unit));
        Self::reduced(
            u128::from(self.parts) * other_unit + u128::from(other.parts) * unit,
            unit * other_unit,
        )
    }

    /// The rest after `other`; zero if it's longer.
    pub(super) fn minus(self, other: Length) -> Self {
        let (unit, other_unit) = (u128::from(self.unit), u128::from(other.unit));
        let parts = u128::from(self.parts) * other_unit;
        Self::reduced(
            parts.saturating_sub(u128::from(other.parts) * unit),
            unit * other_unit,
        )
    }

    pub(super) fn is_zero(self) -> bool {
        self.parts == 0
    }

    /// Whether it's a whole number of times `other`.
    pub(super) fn is_multiple_of(self, other: Length) -> bool {
        let left = u128::from(self.parts) * u128::from(other.unit);
        let right = u128::from(self.unit) * u128::from(other.parts);
        right != 0 && left % right == 0
    }

    /// The next length a bar can have: a number of 128ths.
    pub(super) fn bar_length(self) -> Self {
        if BAR_GRID.is_multiple_of(self.unit) {
            return self;
        }
        let parts = u128::from(self.parts) * u128::from(BAR_GRID);
        Self::reduced(parts.div_ceil(u128::from(self.unit)), u128::from(BAR_GRID))
    }

    pub(super) fn parts(self) -> u64 {
        self.parts
    }

    pub(super) fn unit(self) -> u64 {
        self.unit
    }
}

impl PartialOrd for Length {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Length {
    fn cmp(&self, other: &Self) -> Ordering {
        let left = u128::from(self.parts) * u128::from(other.unit);
        left.cmp(&(u128::from(other.parts) * u128::from(self.unit)))
    }
}

/// As LilyPond writes a duration: `4`, `2.`, or `1*5/16`.
impl fmt::Display for Length {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Length { parts, unit } = *self;
        if unit.is_power_of_two() && unit <= BAR_GRID {
            match parts {
                1 => return write!(formatter, "{unit}"),
                3 if unit > 1 => return write!(formatter, "{}.", unit / 2),
                _ => {}
            }
        }
        if unit == 1 {
            write!(formatter, "1*{parts}")
        } else {
            write!(formatter, "1*{parts}/{unit}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::optimized::beat::Tuplet;
    use crate::model::optimized::note::NoteValue;

    #[test]
    fn lengths_add_up() {
        let triplet = Duration {
            base: NoteValue::Eighth,
            dots: 0,
            tuplet: Some(Tuplet {
                actual: 3,
                normal: 2,
            }),
        };
        let third = Length::of(&triplet);
        assert_eq!(third, Length::new(1, 12));
        let quarter = third.plus(third).plus(third);
        assert_eq!(quarter, Length::new(1, 4));
        assert!(quarter.is_multiple_of(third));
        assert!(!third.is_multiple_of(quarter));
        assert_eq!(quarter.minus(third), Length::new(1, 6));
        assert!(third.minus(quarter).is_zero());
        assert!(third < quarter);
        assert_eq!(Length::of_ticks(1440, 960), Length::new(3, 8));
    }

    #[test]
    fn lengths_read_as_durations() {
        let dotted = Duration {
            base: NoteValue::Half,
            dots: 1,
            tuplet: None,
        };
        assert_eq!(Length::of(&dotted).to_string(), "2.");
        assert_eq!(Length::new(1, 4).to_string(), "4");
        assert_eq!(Length::new(1, 1).to_string(), "1");
        assert_eq!(Length::new(3, 1).to_string(), "1*3");
        assert_eq!(Length::new(5, 4).to_string(), "1*5/4");
    }

    #[test]
    fn bars_end_on_a_note_value() {
        assert_eq!(Length::new(5, 4).bar_length(), Length::new(5, 4));
        assert_eq!(Length::new(13, 12).bar_length(), Length::new(139, 128));
    }

    #[test]
    fn long_sums_stay_close() {
        let mut total = Length::ZERO;
        for unit in [7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47] {
            total = total.plus(Length::new(1, unit));
        }
        assert!(total > Length::new(5, 8) && total < Length::new(3, 4));
    }
}
