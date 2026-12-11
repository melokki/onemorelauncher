//! Deterministic Gregorian date entry for opted-in grid presentations.
use oml_plugin_sdk::presentation::GridDateJump;

pub(crate) const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const FULL_MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August",
    "September", "October", "November", "December",
];

fn year(text: &str) -> Option<u32> {
    if text.len() != 4 || !text.bytes().all(|b| b.is_ascii_digit()) { return None; }
    let value = text.parse().ok()?;
    (1..=9999).contains(&value).then_some(value)
}

fn number(text: &str) -> Option<u32> {
    if text.is_empty() || text.len() > 2 || !text.bytes().all(|b| b.is_ascii_digit()) { return None; }
    text.parse().ok()
}

fn named_month(text: &str) -> Option<u32> {
    FULL_MONTHS.iter().zip(MONTHS).position(|(full, short)|
        full.eq_ignore_ascii_case(text) || short.eq_ignore_ascii_case(text))
        .map(|index| index as u32 + 1)
}

fn valid_date(year: u32, month: u32, day: u32) -> Option<String> {
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) { return None; }
    let days = match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1..=days).contains(&day).then(|| format!("{year:04}-{month:02}-{day:02}"))
}

/// Month-only destinations select the first day; explicit days must exist.
pub(crate) fn parse(text: &str) -> Option<String> {
    let text = text.trim();
    if text.len() > 48 || !text.is_ascii() { return None; }
    if text.contains('-') {
        let mut parts = text.split('-');
        let y = year(parts.next()?)?;
        let m = parts.next()?;
        if m.len() != 2 { return None; }
        let m = number(m)?;
        let d = match parts.next() {
            Some(d) if d.len() == 2 => number(d)?,
            Some(_) => return None,
            None => 1,
        };
        if parts.next().is_some() { return None; }
        return valid_date(y, m, d);
    }
    let parts: Vec<_> = text.split_ascii_whitespace().collect();
    match parts.as_slice() {
        [m, y] => valid_date(year(y)?, named_month(m)?, 1),
        [d, m, y] => valid_date(year(y)?, named_month(m)?, number(d)?),
        _ => None,
    }
}

/// A blank entry refers to the displayed year. A four-digit year or a valid
/// date can drive the month buttons; invalid text never changes the calendar.
pub(crate) fn picker_year(text: &str, current: GridDateJump) -> Option<u32> {
    let text = text.trim();
    if text.is_empty() { return Some(current.year); }
    year(text).or_else(|| parse(text).and_then(|date| year(&date[..4])))
}

pub(crate) fn month_query(text: &str, current: GridDateJump, month: u32) -> Option<String> {
    valid_date(picker_year(text, current)?, month, 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_month_and_date_formats_are_canonical() {
        for (input, expected) in [("aug 2028", "2028-08-01"), (" SEPTEMBER 2020 ", "2020-09-01"),
            ("2028-08", "2028-08-01"), ("2028-08-24", "2028-08-24"), ("15 sep 2020", "2020-09-15"),
            ("29 Feb 2028", "2028-02-29"), ("0001-01-01", "0001-01-01"), ("9999-12", "9999-12-01")] {
            assert_eq!(parse(input).as_deref(), Some(expected), "{input}");
        }
    }

    #[test]
    fn malformed_and_impossible_dates_are_rejected() {
        for input in ["", "2028", "2028-8", "2028-08-1", "2028-00", "2028-13", "2028-02-30",
            "2027-02-29", "1900-02-29", "0000-01", "10000-01", "-001-01", "aug 28", "0 sep 2020",
            "2028-08-24-extra", "août 2028", "31 apr 2028", "day:2028-08-24:"] {
            assert_eq!(parse(input), None, "{input}");
        }
        assert_eq!(parse("2000-02-29").as_deref(), Some("2000-02-29"));
    }

    #[test]
    fn month_picker_uses_explicit_year_without_intermediate_queries() {
        let current = GridDateJump { year: 2027, month: 1 };
        assert_eq!(month_query("", current, 9).as_deref(), Some("2027-09-01"));
        assert_eq!(month_query("2020", current, 9).as_deref(), Some("2020-09-01"));
        assert_eq!(month_query("aug 2028", current, 12).as_deref(), Some("2028-12-01"));
        assert_eq!(month_query("202x", current, 9), None);
        assert_eq!(month_query("2020", current, 13), None);
    }
}
