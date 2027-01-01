//! ISO 8601 calendar dates (`YYYY-MM-DD`) and months (`YYYY-MM`) used by
//! personal-data payloads.

use std::cmp::Ordering;
use std::fmt;

/// A real Gregorian calendar date written as `YYYY-MM-DD`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CalendarDate {
    month: CalendarMonth,
    day: u8,
}

/// A calendar month written as `YYYY-MM`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CalendarMonth {
    year: u16,
    month: u8,
}

enum CalendarMonthPart {
    Year,
    Month,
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

impl From<u16> for YearLength {
    fn from(year: u16) -> Self {
        match (year % 4, year % 100, year % 400) {
            (_, _, 0) => Self::Leap,
            (_, 0, _) => Self::Common,
            (0, _, _) => Self::Leap,
            _ => Self::Common,
        }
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
        self.month.format_part(&CalendarMonthPart::Year)
    }

    /// Two-digit month (`01`–`12`).
    #[must_use]
    pub fn month_text(&self) -> String {
        self.month.format_part(&CalendarMonthPart::Month)
    }

    /// Two-digit day of month (`01`–`31`).
    #[must_use]
    pub fn day_text(&self) -> String {
        let Self { day, .. } = self;
        format!("{day:02}")
    }
}

impl TryFrom<&str> for CalendarDate {
    type Error = CalendarDateError;

    fn try_from(raw: &str) -> Result<Self, Self::Error> {
        let (month, day) = raw.rsplit_once('-').ok_or(CalendarDateError)?;
        let month = CalendarMonth::try_from(month)?;
        let [tens @ b'0'..=b'9', units @ b'0'..=b'9'] = day.as_bytes() else {
            return Err(CalendarDateError);
        };
        let day = (tens - b'0') * 10 + (units - b'0');
        match day {
            0 => Err(CalendarDateError),
            _ if day > month.last_day() => Err(CalendarDateError),
            _ => Ok(Self { month, day }),
        }
    }
}

impl TryFrom<&str> for CalendarMonth {
    type Error = CalendarDateError;

    fn try_from(raw: &str) -> Result<Self, Self::Error> {
        let (year, month) = raw.split_once('-').ok_or(CalendarDateError)?;
        match (year.len(), month.len()) {
            (4, 2)
                if year
                    .bytes()
                    .chain(month.bytes())
                    .all(|digit| digit.is_ascii_digit()) => {}
            _ => return Err(CalendarDateError),
        }
        let year = year.parse::<u16>().map_err(|_| CalendarDateError)?;
        let month = month.parse::<u8>().map_err(|_| CalendarDateError)?;
        match (year, month) {
            (1.., 1..=12) => Ok(Self { year, month }),
            _ => Err(CalendarDateError),
        }
    }
}

impl CalendarMonth {
    fn format_part(self, part: &CalendarMonthPart) -> String {
        match part {
            CalendarMonthPart::Year => format!("{:04}", self.year),
            CalendarMonthPart::Month => format!("{:02}", self.month),
        }
    }

    fn last_day(self) -> u8 {
        match self.month {
            4 | 6 | 9 | 11 => 30,
            2 => match YearLength::from(self.year) {
                YearLength::Common => 28,
                YearLength::Leap => 29,
            },
            _ => 31,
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

impl TryFrom<&str> for DocumentDateEntry {
    type Error = CalendarDateError;
    /// Trim the field; blank means unset, otherwise a real day or month.
    fn try_from(raw: &str) -> Result<Self, Self::Error> {
        let text = raw.trim();
        match text.matches('-').count() {
            _ if text.is_empty() => Ok(Self::Unset),
            1 => CalendarMonth::try_from(text).map(Self::Month),
            _ => CalendarDate::try_from(text).map(Self::Day),
        }
    }
}
#[derive(PartialEq, Eq, Debug)]
pub(super) enum DocumentChronology {
    Open,
    Comparable(Ordering),
}

impl DocumentDateEntry {
    /// Chronological order of two set dates. A month-only side compares by
    /// month, so `2030-01` neither precedes nor follows `2030-01-15`.
    pub(super) fn chronology(self, other: Self) -> DocumentChronology {
        match (self, other) {
            (Self::Unset, _) | (_, Self::Unset) => DocumentChronology::Open,
            (Self::Day(left), Self::Day(right)) => DocumentChronology::Comparable(left.cmp(&right)),
            (Self::Day(left), Self::Month(right)) => {
                DocumentChronology::Comparable(left.month.cmp(&right))
            }
            (Self::Month(left), Self::Day(right)) => {
                DocumentChronology::Comparable(left.cmp(&right.month))
            }
            (Self::Month(left), Self::Month(right)) => {
                DocumentChronology::Comparable(left.cmp(&right))
            }
        }
    }
}

impl fmt::Display for CalendarDate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { month, day } = self;
        write!(formatter, "{month}-{day:02}")
    }
}

impl fmt::Debug for CalendarDate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CalendarDate([REDACTED])")
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CalendarDate, CalendarDateError, CalendarMonth, DocumentChronology, DocumentDateEntry,
    };
    use std::cmp::Ordering;

    #[test]
    fn months_parse_strictly_and_keep_their_precision() -> anyhow::Result<()> {
        assert_eq!(CalendarMonth::try_from("2030-12")?.to_string(), "2030-12");
        for raw in [
            "2030-13",
            "2030-00",
            "0000-01",
            "30-12",
            "2030-1",
            "2030/12",
            "2030-12-01",
        ] {
            assert_eq!(
                CalendarMonth::try_from(raw),
                Err(CalendarDateError),
                "{raw}"
            );
        }
        assert!(
            matches!(DocumentDateEntry::try_from(" 2030-12 ")?, DocumentDateEntry::Month(month) if month == CalendarMonth::try_from("2030-12")?)
        );
        assert!(
            matches!(DocumentDateEntry::try_from("2030-12-31")?, DocumentDateEntry::Day(day) if day == CalendarDate::try_from("2030-12-31")?)
        );
        assert!(matches!(
            DocumentDateEntry::try_from("")?,
            DocumentDateEntry::Unset
        ));
        for raw in ["2030", "30-12", "2030-02-30", "12/2030", "2030-12-"] {
            assert!(DocumentDateEntry::try_from(raw).is_err(), "{raw}");
        }
        Ok(())
    }

    #[test]
    fn document_dates_compare_by_month_when_either_side_is_month_only() -> anyhow::Result<()> {
        let day = |raw| DocumentDateEntry::try_from(raw);
        assert_eq!(
            day("2030-01-15")?.chronology(day("2030-01")?),
            DocumentChronology::Comparable(Ordering::Equal)
        );
        assert_eq!(
            day("2030-01")?.chronology(day("2030-02-01")?),
            DocumentChronology::Comparable(Ordering::Less)
        );
        assert_eq!(
            day("2030-03")?.chronology(day("2030-02")?),
            DocumentChronology::Comparable(Ordering::Greater)
        );
        assert_eq!(
            day("2030-01-15")?.chronology(day("2030-01-14")?),
            DocumentChronology::Comparable(Ordering::Greater)
        );
        assert_eq!(
            day("")?.chronology(day("2030-01")?),
            DocumentChronology::Open
        );
        Ok(())
    }

    #[test]
    fn accepts_real_dates_including_leap_days() -> anyhow::Result<()> {
        for raw in ["1990-01-31", "2000-02-29", "2024-02-29", "1815-12-10"] {
            assert_eq!(CalendarDate::try_from(raw)?.to_string(), raw);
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
            assert_eq!(CalendarDate::try_from(raw), Err(CalendarDateError), "{raw}");
        }
    }

    #[test]
    fn exposes_zero_padded_components() -> anyhow::Result<()> {
        let date = CalendarDate::try_from("0987-03-04")?;
        assert_eq!(date.year_text(), "0987");
        assert_eq!(date.month_text(), "03");
        assert_eq!(date.day_text(), "04");
        Ok(())
    }

    #[test]
    fn orders_chronologically_and_redacts_debug() -> anyhow::Result<()> {
        let earlier = CalendarDate::try_from("2020-12-31")?;
        let later = CalendarDate::try_from("2021-01-01")?;
        assert!(earlier < later);
        assert_eq!(format!("{later:?}"), "CalendarDate([REDACTED])");
        Ok(())
    }
}
