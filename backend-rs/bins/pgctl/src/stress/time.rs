//! Civil time without a date-time dependency.
//!
//! Reports use the same two shapes as the TypeScript harness: an ISO-8601 UTC timestamp and a
//! `YYYYMMDDHHMMSS` run id. The conversion is the classic days-to-civil algorithm, so the module
//! has no dependency and is trivially testable at epoch boundaries and leap days.

/// Convert a Unix timestamp to `YYYY-MM-DDTHH:MM:SSZ`.
#[must_use]
pub fn format_iso8601(unix: u64) -> String {
    let (year, month, day, hour, minute, second) = parts(unix);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Convert a Unix timestamp to the report directory name `YYYYMMDDHHMMSS`.
#[must_use]
pub fn run_id_for(unix: u64) -> String {
    let (year, month, day, hour, minute, second) = parts(unix);
    format!("{year:04}{month:02}{day:02}{hour:02}{minute:02}{second:02}")
}

/// Days since the Unix epoch to a proleptic Gregorian `(year, month, day)`.
#[must_use]
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    // Howard Hinnant's `civil_from_days`; valid for the whole range used by reports.
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097; // [0, 146096]
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    let year = if month <= 2 { year + 1 } else { year };
    (
        year,
        u32::try_from(month).unwrap_or(1),
        u32::try_from(day).unwrap_or(1),
    )
}

fn parts(unix: u64) -> (i64, u32, u32, u64, u64, u64) {
    let days = i64::try_from(unix / 86_400).unwrap_or(i64::MAX);
    let seconds = unix % 86_400;
    let (year, month, day) = civil_from_days(days);
    (
        year,
        month,
        day,
        seconds / 3_600,
        (seconds % 3_600) / 60,
        seconds % 60,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_epoch_is_the_epoch() {
        assert_eq!(format_iso8601(0), "1970-01-01T00:00:00Z");
        assert_eq!(run_id_for(0), "19700101000000");
    }

    #[test]
    fn leap_days_and_known_instants_match_date_u() {
        // `date -u -d '2024-02-29 12:34:56' +%s`
        assert_eq!(format_iso8601(1_709_210_096), "2024-02-29T12:34:56Z");
        // `date -u -d '2026-11-29 00:00:00' +%s`
        assert_eq!(format_iso8601(1_795_910_400), "2026-11-29T00:00:00Z");
        assert_eq!(run_id_for(1_795_910_400), "20261129000000");
    }

    #[test]
    fn a_day_rolls_over_cleanly() {
        assert_eq!(format_iso8601(86_399), "1970-01-01T23:59:59Z");
        assert_eq!(format_iso8601(86_400), "1970-01-02T00:00:00Z");
    }

    #[test]
    fn civil_from_days_handles_before_the_epoch() {
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(0), (1970, 1, 1));
    }
}
