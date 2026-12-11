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

fn month_days(year: u32, month: u32) -> u32 {
    match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn valid_date(year: u32, month: u32, day: u32) -> Option<String> {
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) { return None; }
    (1..=month_days(year, month)).contains(&day).then(|| format!("{year:04}-{month:02}-{day:02}"))
}

/// Move by one day or one week, issuing a query only when the month changes.
pub(crate) fn boundary_query(current: GridDateJump, label: &str, horizontal: bool, direction: i32) -> Option<String> {
    let day = number(label)?;
    if !(1..=9999).contains(&current.year) || !(1..=12).contains(&current.month)
        || !(1..=month_days(current.year, current.month)).contains(&day) { return None; }
    let (mut year, mut month) = (current.year, current.month);
    let delta = direction.signum() * if horizontal { 1 } else { 7 };
    let mut target = i32::try_from(day).ok()? + delta;
    if target < 1 {
        if month == 1 { year = year.checked_sub(1)?; month = 12; } else { month -= 1; }
        target += i32::try_from(month_days(year, month)).ok()?;
    } else if target > i32::try_from(month_days(year, month)).ok()? {
        target -= i32::try_from(month_days(year, month)).ok()?;
        if month == 12 { year += 1; month = 1; } else { month += 1; }
    } else { return None; }
    valid_date(year, month, u32::try_from(target).ok()?)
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
    fn arrows_cross_month_and_year_boundaries_by_exact_day_or_week() {
        let feb = GridDateJump { year: 2028, month: 2 };
        assert_eq!(boundary_query(feb, "29", true, 1).as_deref(), Some("2028-03-01"));
        assert_eq!(boundary_query(feb, "25", false, 1).as_deref(), Some("2028-03-03"));
        assert_eq!(boundary_query(feb, "2", false, -1).as_deref(), Some("2028-01-26"));
        assert_eq!(boundary_query(feb, "15", true, 1), None);
        assert_eq!(boundary_query(feb, "30", true, 1), None);
        assert_eq!(boundary_query(feb, "day", true, 1), None);
        let jan = GridDateJump { year: 2027, month: 1 };
        assert_eq!(boundary_query(jan, "1", true, -1).as_deref(), Some("2026-12-31"));
        let dec = GridDateJump { year: 2026, month: 12 };
        assert_eq!(boundary_query(dec, "31", false, 1).as_deref(), Some("2027-01-07"));
        assert_eq!(boundary_query(GridDateJump { year: 1, month: 1 }, "1", true, -1), None);
        assert_eq!(boundary_query(GridDateJump { year: 9999, month: 12 }, "31", true, 1), None);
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
