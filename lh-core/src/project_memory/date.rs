use crate::store::TimestampMs;

const MS_PER_DAY: i64 = 86_400_000;

/// The absolute UTC calendar date of a timestamp as `YYYY-MM-DD`, so an index
/// line stays byte-stable between edits instead of aging every day.
pub fn calendar_date(now: TimestampMs) -> String {
    let days = now.0.div_euclid(MS_PER_DAY);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

pub fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes.iter().enumerate().all(|(index, byte)| {
        index == 4 || index == 7 || byte.is_ascii_digit()
    }) {
        return false;
    }
    let year: i64 = value[0..4].parse().unwrap_or(-1);
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..10].parse().unwrap_or(0);
    if !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    day <= days_in_month(year, month)
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Days since 1970-01-01 to a proleptic Gregorian date (Howard Hinnant's
/// civil-from-days algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (year + i64::from(month <= 2), month, day)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn known_timestamps_render_their_utc_dates() {
        assert_eq!(calendar_date(TimestampMs(0)), "1970-01-01");
        assert_eq!(calendar_date(TimestampMs(-1)), "1969-12-31");
        assert_eq!(calendar_date(TimestampMs(951_782_400_000)), "2000-02-29");
        assert_eq!(calendar_date(TimestampMs(1_763_424_000_000)), "2025-11-18");
        assert_eq!(calendar_date(TimestampMs(1_794_960_000_000)), "2026-11-18");
        assert_eq!(calendar_date(TimestampMs(86_399_999)), "1970-01-01");
        assert_eq!(calendar_date(TimestampMs(86_400_000)), "1970-01-02");
    }

    #[test]
    fn date_validation_accepts_real_dates_and_rejects_the_rest() {
        assert!(valid_date("2026-04-12"));
        assert!(valid_date("2000-02-29"));
        assert!(valid_date("1970-01-01"));
        assert!(!valid_date("2026-02-29"));
        assert!(!valid_date("2026-13-01"));
        assert!(!valid_date("2026-04-31"));
        assert!(!valid_date("2026-04-00"));
        assert!(!valid_date("2026-4-12"));
        assert!(!valid_date("2026/04/12"));
        assert!(!valid_date("yesterday"));
        assert!(!valid_date(""));
    }
}