//! Points in time.

/// Seconds since the Unix epoch, in UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Timestamp(i64);

impl Timestamp {
    /// Wraps a count of seconds since the Unix epoch.
    #[must_use]
    pub const fn from_unix_seconds(seconds: i64) -> Self {
        Self(seconds)
    }

    /// Seconds since the Unix epoch.
    #[must_use]
    pub const fn unix_seconds(self) -> i64 {
        self.0
    }

    /// The same moment a number of days earlier.
    #[must_use]
    pub const fn days_before(self, days: i64) -> Self {
        Self(self.0.saturating_sub(days.saturating_mul(86_400)))
    }

    /// Calendar date in UTC, as `YYYY-MM-DD`.
    #[must_use]
    pub fn civil_date(self) -> String {
        let days = self.0.div_euclid(86_400) + 719_468;
        let era = days.div_euclid(146_097);
        let day_of_era = days - era * 146_097;
        let year_of_era =
            (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let shifted_month = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
        let month = if shifted_month < 10 {
            shifted_month + 3
        } else {
            shifted_month - 9
        };
        let year = year_of_era + era * 400 + i64::from(month <= 2);
        format!("{year:04}-{month:02}-{day:02}")
    }

    /// Calendar date and time of day in UTC, as `YYYY-MM-DD HH:MM`.
    #[must_use]
    pub fn civil_minute(self) -> String {
        let seconds = self.0.rem_euclid(86_400);
        format!(
            "{} {:02}:{:02}",
            self.civil_date(),
            seconds / 3600,
            seconds % 3600 / 60
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_civil_utc() {
        assert_eq!(Timestamp(0).civil_date(), "1970-01-01");
        assert_eq!(Timestamp(1_797_379_200).civil_date(), "2026-12-16");
        assert_eq!(Timestamp(951_782_400).civil_date(), "2000-02-29");
        assert_eq!(
            Timestamp(1_797_379_200 + 3_723).civil_minute(),
            "2026-12-16 01:02"
        );
    }
}
