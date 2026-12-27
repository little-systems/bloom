//! Pure calendar, clock and date arithmetic. No Windows code, unit-tested.

/// Local wall-clock fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    /// 1..=12
    pub month: u32,
    pub day: u32,
    /// 0 = Sunday .. 6 = Saturday
    pub weekday: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub millis: u32,
}

impl LocalTime {
    /// Builds local time fields and derives the weekday (0 = Sunday).
    pub fn from_ymd_hms(
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        second: u32,
    ) -> Self {
        Self {
            year,
            month,
            day,
            weekday: (first_weekday_sunday(year, month) + (day.saturating_sub(1)) % 7) % 7,
            hour,
            minute,
            second,
            millis: 0,
        }
    }

    /// Day of year, 1-based.
    pub fn day_of_year(&self) -> u32 {
        let mut total = 0;
        for month in 1..self.month {
            total += days_in_month(self.year, month);
        }
        total + self.day
    }
}

// Keep `from_ymd_hms` struct update syntax compiling without a recursive Default.
impl Default for LocalTime {
    fn default() -> Self {
        Self {
            year: 1970,
            month: 1,
            day: 1,
            weekday: 4,
            hour: 0,
            minute: 0,
            second: 0,
            millis: 0,
        }
    }
}

pub const MONTHS: [&str; 12] = [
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

/// Short month names for compact square cards.
pub const MONTHS_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// English short weekday names, Sunday first.
pub const WEEKDAYS_SHORT_SUN0: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/// English long weekday names, Sunday first.
pub const WEEKDAYS_LONG_SUN0: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 30,
    }
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = year as i64 - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// 0 = Sunday .. 6 = Saturday for the first day of `year`/`month`.
pub fn first_weekday_sunday(year: i32, month: u32) -> u32 {
    // 1970-01-01 was a Thursday (4 with Sunday = 0).
    (days_from_civil(year, month, 1) + 4).rem_euclid(7) as u32
}

/// Empty cells before day 1 in a Sunday-first or Monday-first grid.
pub fn calendar_offset(year: i32, month: u32, monday_first: bool) -> usize {
    let first = first_weekday_sunday(year, month);
    ((first + if monday_first { 6 } else { 0 }) % 7) as usize
}

/// Week rows needed for the month, matching Bloom's `calendarRows`.
pub fn calendar_rows(year: i32, month: u32, monday_first: bool) -> usize {
    (calendar_offset(year, month, monday_first) + days_in_month(year, month) as usize).div_ceil(7)
}

/// Advance the viewed month by `delta` months.
pub fn move_month(year: i32, month: u32, delta: i32) -> (i32, u32) {
    let total = year * 12 + (month as i32 - 1) + delta;
    (total.div_euclid(12), (total.rem_euclid(12) + 1) as u32)
}

/// `HH:MM` (24-hour) or `H:MM AM/PM` (12-hour), matching Bloom's clock.
pub fn format_clock(hour: u32, minute: u32, time24h: bool) -> String {
    if time24h {
        format!("{hour:02}:{minute:02}")
    } else {
        let (h12, suffix) = match hour % 24 {
            0 => (12, "AM"),
            1..=11 => (hour % 24, "AM"),
            12 => (12, "PM"),
            h => (h - 12, "PM"),
        };
        format!("{h12}:{minute:02} {suffix}")
    }
}

/// Full date line for the clock widget, e.g. `Sunday, December 27`.
pub fn format_date(now: &LocalTime) -> String {
    format!(
        "{}, {} {}",
        WEEKDAYS_LONG_SUN0[now.weekday as usize % 7],
        MONTHS[(now.month.clamp(1, 12) - 1) as usize],
        now.day
    )
}

/// Milliseconds until the wall clock reaches the next minute boundary.
pub fn next_minute_delay_ms(second: u32, millis: u32) -> u32 {
    let elapsed = second.min(59) * 1000 + millis.min(999);
    (60_000u32.saturating_sub(elapsed)).max(50)
}

/// True when both timestamps fall on the same calendar day.
pub fn same_day(a: &LocalTime, b: &LocalTime) -> bool {
    a.year == b.year && a.month == b.month && a.day == b.day
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn december_2026_matches_bloom_calendar() {
        // Dec 1 2026 is a Tuesday; 31 days -> 5 rows.
        assert_eq!(first_weekday_sunday(2026, 12), 2);
        assert_eq!(calendar_offset(2026, 12, false), 2);
        assert_eq!(calendar_rows(2026, 12, false), 5);
        assert_eq!(calendar_offset(2026, 12, true), 1);
        assert_eq!(calendar_rows(2026, 12, true), 5);
    }

    #[test]
    fn february_2026_monday_first_needs_five_rows() {
        assert_eq!(first_weekday_sunday(2026, 2), 0);
        assert_eq!(calendar_rows(2026, 2, false), 4);
        assert_eq!(calendar_offset(2026, 2, true), 6);
        assert_eq!(calendar_rows(2026, 2, true), 5);
    }

    #[test]
    fn leap_years_and_month_rollover() {
        assert!(is_leap_year(2024));
        assert!(!is_leap_year(2100));
        assert!(is_leap_year(2000));
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(move_month(2026, 12, 1), (2027, 1));
        assert_eq!(move_month(2026, 1, -1), (2025, 12));
        assert_eq!(move_month(2026, 3, -14), (2025, 1));
    }

    #[test]
    fn clock_formats_both_styles() {
        assert_eq!(format_clock(0, 5, true), "00:05");
        assert_eq!(format_clock(23, 59, true), "23:59");
        assert_eq!(format_clock(0, 5, false), "12:05 AM");
        assert_eq!(format_clock(12, 0, false), "12:00 PM");
        assert_eq!(format_clock(13, 7, false), "1:07 PM");
    }

    #[test]
    fn date_line_and_weekday_are_derived() {
        let now = LocalTime::from_ymd_hms(2026, 12, 27, 15, 42, 0);
        assert_eq!(now.weekday, 0);
        assert_eq!(format_date(&now), "Sunday, December 27");
        assert_eq!(LocalTime::from_ymd_hms(2026, 12, 1, 0, 0, 0).weekday, 2);
    }

    #[test]
    fn next_minute_delay_never_spins() {
        assert_eq!(next_minute_delay_ms(0, 0), 60_000);
        assert_eq!(next_minute_delay_ms(59, 750), 250);
        assert_eq!(next_minute_delay_ms(59, 999), 50);
    }
}
