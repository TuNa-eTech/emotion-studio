//! Months and days, as far as a month view needs them.

use std::time::UNIX_EPOCH;

const DAY: i64 = 86_400;
const NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Month {
    pub year: i64,
    /// 1 to 12.
    pub number: i64,
}

impl Month {
    pub fn name(self) -> String {
        format!("{} {}", NAMES[self.number as usize - 1], self.year)
    }

    pub fn later(self, by: i64) -> Self {
        let months = self.year * 12 + self.number - 1 + by;
        Self {
            year: months.div_euclid(12),
            number: months.rem_euclid(12) + 1,
        }
    }

    pub fn days(self) -> i64 {
        first(self.later(1)) - first(self)
    }

    /// The weekday it starts on; 0 is Monday.
    pub fn starts_on(self) -> i64 {
        // 1 January 1970 was a Thursday.
        (first(self) + 3).rem_euclid(7)
    }
}

/// Today where this computer is: the month and the day in it.
pub fn today() -> (Month, i64) {
    let now = UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs() as i64);
    on(now + offset())
}

fn on(seconds: i64) -> (Month, i64) {
    let day = seconds.div_euclid(DAY);
    let start = Month {
        year: 1970,
        number: 1,
    };
    // A guess that is never too late, then the few months that are missing.
    let mut month = start.later(day.div_euclid(31));
    while first(month.later(1)) <= day {
        month = month.later(1);
    }
    (month, day - first(month) + 1)
}

/// Days from 1 January 1970 to the first day of a month.
fn first(month: Month) -> i64 {
    // Counts years from March, so that a leap day is the last of its year.
    let (year, number) = match month.number {
        1 | 2 => (month.year - 1, month.number + 9),
        _ => (month.year, month.number - 3),
    };
    let leap = year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400);
    year * 365 + leap + (153 * number + 2) / 5 - 719_468
}

/// How far the clock on the wall is ahead of UTC, in seconds.
#[cfg(target_os = "macos")]
fn offset() -> i64 {
    objc2_foundation::NSTimeZone::localTimeZone().secondsFromGMT() as i64
}

#[cfg(not(target_os = "macos"))]
fn offset() -> i64 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_are_as_long_as_they_are() {
        let month = |year, number| Month { year, number };
        assert_eq!(month(2026, 2).days(), 28);
        assert_eq!(month(2028, 2).days(), 29);
        assert_eq!(month(2100, 2).days(), 28);
        assert_eq!(month(2026, 12).later(1), month(2027, 1));
        assert_eq!(month(2026, 1).later(-1), month(2025, 12));
        // 1 December 2026 is a Tuesday.
        assert_eq!(month(2026, 12).starts_on(), 1);
    }

    #[test]
    fn a_moment_has_a_day() {
        let day = |seconds| {
            let (month, day) = on(seconds);
            (month.year, month.number, day)
        };
        assert_eq!(day(0), (1970, 1, 1));
        assert_eq!(day(951_782_400), (2000, 2, 29));
        assert_eq!(day(1_797_724_799), (2026, 12, 19));
        assert_eq!(day(1_797_724_800), (2026, 12, 20));
    }
}
