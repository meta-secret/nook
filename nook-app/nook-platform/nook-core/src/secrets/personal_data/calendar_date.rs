//! ISO 8601 calendar dates (`YYYY-MM-DD`) and months (`YYYY-MM`) used by
//! personal-data payloads.

use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;

/// A real Gregorian calendar date written as `YYYY-MM-DD`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CalendarDate {
    year: u16,
    month: u8,
    day: u8,
}

/// A calendar month written as `YYYY-MM`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CalendarMonth {
    year: u16,
    month: u8,
}

/// The text is not an ISO `YYYY-MM-DD` date that exists in the calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("expected a real calendar date written as YYYY-MM-DD")]
pub struct CalendarDateError;

/// Whether February has 29 days in a year.
enum YearLength {
    Common,
    Leap,
}

impl YearLength {
    fn of(year: u16) -> Self {
        match (year % 4, year % 100, year % 400) {
            (_, _, 0) => Self::Leap,
            (_, 0, _) => Self::Common,
            (0, _, _) => Self::Leap,
            _ => Self::Common,
        }
    }
}

impl From<&CalendarDate> for CalendarMonth {
    /// The month containing this date.
    fn from(date: &CalendarDate) -> Self {
        let CalendarDate { year, month, .. } = *date;
        Self { year, month }
    }
}

impl CalendarDate {
    /// ISO `YYYY-MM-DD` text.
    #[must_use]
    pub fn iso_text(&self) -> String {
        self.to_string()
    }

    /// Four-digit year (`1815`).
    #[must_use]
    pub fn year_text(&self) -> String {
        let Self { year, .. } = self;
        format!("{year:04}")
    }

    /// Two-digit month (`01`–`12`).
    #[must_use]
    pub fn month_text(&self) -> String {
        let Self { month, .. } = self;
        format!("{month:02}")
    }

    /// Two-digit day of month (`01`–`31`).
    #[must_use]
    pub fn day_text(&self) -> String {
        let Self { day, .. } = self;
        format!("{day:02}")
    }

    /// Parse a strict ISO `YYYY-MM-DD` date and verify that the day exists.
    pub fn parse(raw: &str) -> Result<Self, CalendarDateError> {
        let mut parts = raw.split('-');
        let (Some(year), Some(month), Some(day), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(CalendarDateError);
        };
        let year = CalendarDate::component::<u16>(year, 4)?;
        let month = CalendarDate::component::<u8>(month, 2)?;
        let day = CalendarDate::component::<u8>(day, 2)?;
        let last_day = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 => match YearLength::of(year) {
                YearLength::Common => 28,
                YearLength::Leap => 29,
            },
            _ => return Err(CalendarDateError),
        };
        match (year, day) {
            (0, _) | (_, 0) => Err(CalendarDateError),
            (_, day) if day > last_day => Err(CalendarDateError),
            _ => Ok(Self { year, month, day }),
        }
    }

    fn component<T: FromStr>(digits: &str, width: usize) -> Result<T, CalendarDateError> {
        match (
            digits.len() == width,
            digits.bytes().all(|byte| byte.is_ascii_digit()),
        ) {
            (true, true) => digits.parse().map_err(|_| CalendarDateError),
            _ => Err(CalendarDateError),
        }
    }
}

/// An optional date field: blank, or a valid calendar date.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DateEntry {
    Unset,
    Date(CalendarDate),
}

impl From<DateEntry> for String {
    /// Canonical stored text: empty when unset, otherwise `YYYY-MM-DD`.
    fn from(entry: DateEntry) -> Self {
        match entry {
            DateEntry::Unset => Self::new(),
            DateEntry::Date(date) => date.to_string(),
        }
    }
}

impl DateEntry {
    /// Trim the field; blank means unset, anything else must be a real date.
    pub(super) fn parse(raw: &str) -> Result<Self, CalendarDateError> {
        match raw.trim() {
            "" => Ok(Self::Unset),
            text => CalendarDate::parse(text).map(Self::Date),
        }
    }
}

impl CalendarMonth {
    /// Parse a strict ISO `YYYY-MM` month.
    pub fn parse(raw: &str) -> Result<Self, CalendarDateError> {
        let mut parts = raw.split('-');
        let (Some(year), Some(month), None) = (parts.next(), parts.next(), parts.next()) else {
            return Err(CalendarDateError);
        };
        let year = CalendarDate::component::<u16>(year, 4)?;
        let month = CalendarDate::component::<u8>(month, 2)?;
        match (year, month) {
            (0, _) | (_, 0 | 13..) => Err(CalendarDateError),
            _ => Ok(Self { year, month }),
        }
    }
}

impl fmt::Display for CalendarMonth {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { year, month } = self;
        write!(formatter, "{year:04}-{month:02}")
    }
}

impl fmt::Debug for CalendarMonth {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CalendarMonth([REDACTED])")
    }
}

/// An optional document date kept at the precision its source recorded:
/// a full day (`YYYY-MM-DD`) or only a month (`YYYY-MM`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DocumentDateEntry {
    Unset,
    Day(CalendarDate),
    Month(CalendarMonth),
}

impl From<DocumentDateEntry> for String {
    /// Canonical stored text at the recorded precision.
    fn from(entry: DocumentDateEntry) -> Self {
        match entry {
            DocumentDateEntry::Unset => Self::new(),
            DocumentDateEntry::Day(date) => date.to_string(),
            DocumentDateEntry::Month(month) => month.to_string(),
        }
    }
}

impl DocumentDateEntry {
    /// Trim the field; blank means unset, otherwise a real day or month.
    pub(super) fn parse(raw: &str) -> Result<Self, CalendarDateError> {
        let text = raw.trim();
        match text.matches('-').count() {
            _ if text.is_empty() => Ok(Self::Unset),
            1 => CalendarMonth::parse(text).map(Self::Month),
            _ => CalendarDate::parse(text).map(Self::Day),
        }
    }

    /// Chronological order of two set dates. A month-only side compares by
    /// month, so `2030-01` neither precedes nor follows `2030-01-15`.
    pub(super) fn chronology(self, other: Self) -> Option<Ordering> {
        match (self, other) {
            (Self::Unset, _) | (_, Self::Unset) => None,
            (Self::Day(left), Self::Day(right)) => Some(left.cmp(&right)),
            (Self::Day(left), Self::Month(right)) => Some(CalendarMonth::from(&left).cmp(&right)),
            (Self::Month(left), Self::Day(right)) => Some(left.cmp(&CalendarMonth::from(&right))),
            (Self::Month(left), Self::Month(right)) => Some(left.cmp(&right)),
        }
    }
}

impl fmt::Display for CalendarDate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { year, month, day } = self;
        write!(formatter, "{year:04}-{month:02}-{day:02}")
    }
}

impl fmt::Debug for CalendarDate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CalendarDate([REDACTED])")
    }
}

#[cfg(test)]
mod tests {
    use super::{CalendarDate, CalendarDateError, CalendarMonth, DateEntry, DocumentDateEntry};
    use std::cmp::Ordering;

    #[test]
    fn months_parse_strictly_and_keep_their_precision() -> anyhow::Result<()> {
        assert_eq!(CalendarMonth::parse("2030-12")?.to_string(), "2030-12");
        for raw in [
            "2030-13",
            "2030-00",
            "0000-01",
            "30-12",
            "2030-1",
            "2030/12",
            "2030-12-01",
        ] {
            assert_eq!(CalendarMonth::parse(raw), Err(CalendarDateError), "{raw}");
        }
        assert_eq!(
            String::from(DocumentDateEntry::parse(" 2030-12 ")?),
            "2030-12"
        );
        assert_eq!(
            String::from(DocumentDateEntry::parse("2030-12-31")?),
            "2030-12-31"
        );
        assert_eq!(String::from(DocumentDateEntry::parse("")?), "");
        for raw in ["2030", "30-12", "2030-02-30", "12/2030", "2030-12-"] {
            assert!(DocumentDateEntry::parse(raw).is_err(), "{raw}");
        }
        Ok(())
    }

    #[test]
    fn document_dates_compare_by_month_when_either_side_is_month_only() -> anyhow::Result<()> {
        let day = |raw| DocumentDateEntry::parse(raw);
        assert_eq!(
            day("2030-01-15")?.chronology(day("2030-01")?),
            Some(Ordering::Equal)
        );
        assert_eq!(
            day("2030-01")?.chronology(day("2030-02-01")?),
            Some(Ordering::Less)
        );
        assert_eq!(
            day("2030-03")?.chronology(day("2030-02")?),
            Some(Ordering::Greater)
        );
        assert_eq!(
            day("2030-01-15")?.chronology(day("2030-01-14")?),
            Some(Ordering::Greater)
        );
        assert_eq!(day("")?.chronology(day("2030-01")?), None);
        Ok(())
    }

    #[test]
    fn accepts_real_dates_including_leap_days() -> anyhow::Result<()> {
        for raw in ["1990-01-31", "2000-02-29", "2024-02-29", "1815-12-10"] {
            assert_eq!(CalendarDate::parse(raw)?.to_string(), raw);
        }
        Ok(())
    }

    #[test]
    fn rejects_impossible_or_non_iso_dates() {
        for raw in [
            "1900-02-29",
            "2023-02-29",
            "2024-04-31",
            "2024-13-01",
            "2024-00-10",
            "2024-01-00",
            "0000-01-01",
            "24-01-01",
            "2024-1-01",
            "2024/01/01",
            "2024-01-01-01",
            "2024-01-01T00:00",
            "２０２４-01-01",
            "",
        ] {
            assert_eq!(CalendarDate::parse(raw), Err(CalendarDateError), "{raw}");
        }
    }

    #[test]
    fn date_entry_treats_blank_as_unset_and_trims_dates() -> anyhow::Result<()> {
        assert!(DateEntry::parse("  ")? == DateEntry::Unset);
        assert_eq!(
            String::from(DateEntry::parse(" 2030-06-01 ")?),
            "2030-06-01"
        );
        assert_eq!(String::from(DateEntry::parse("")?), "");
        assert!(DateEntry::parse("2030-06-31").is_err());
        Ok(())
    }

    #[test]
    fn exposes_zero_padded_components() -> anyhow::Result<()> {
        let date = CalendarDate::parse("0987-03-04")?;
        assert_eq!(date.year_text(), "0987");
        assert_eq!(date.month_text(), "03");
        assert_eq!(date.day_text(), "04");
        Ok(())
    }

    #[test]
    fn orders_chronologically_and_redacts_debug() -> anyhow::Result<()> {
        let earlier = CalendarDate::parse("2020-12-31")?;
        let later = CalendarDate::parse("2021-01-01")?;
        assert!(earlier < later);
        assert_eq!(format!("{later:?}"), "CalendarDate([REDACTED])");
        Ok(())
    }
}
