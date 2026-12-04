//! Dependency-free date handling for the two wire formats involved:
//!
//! * `Deprecation` (RFC 9745) uses a Structured Field Date (RFC 9651 §3.3.7): `@1688169599`
//! * `Sunset` (RFC 8594) uses an HTTP-date (RFC 9110 §5.6.7): `Sat, 31 Dec 2022 23:59:59 GMT`

use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Error returned when a date value cannot be parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateError {
    kind: &'static str,
}

impl DateError {
    const fn new(kind: &'static str) -> Self {
        Self { kind }
    }
}

impl fmt::Display for DateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid date: {}", self.kind)
    }
}

impl std::error::Error for DateError {}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const LONG_DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// Largest magnitude allowed for a Structured Field Integer (and thus Date).
const SF_INT_MAX: i64 = 999_999_999_999_999;

/// Convert a `SystemTime` into whole seconds relative to the Unix epoch
/// (sub-second precision is truncated toward negative infinity).
pub fn to_unix(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => {
            let d = e.duration();
            let secs = d.as_secs() as i64;
            if d.subsec_nanos() > 0 {
                -secs - 1
            } else {
                -secs
            }
        }
    }
}

/// Build a `SystemTime` from seconds relative to the Unix epoch, or `None` if the
/// platform's `SystemTime` cannot represent it (e.g. Windows is limited to years 1601-30827).
pub fn try_from_unix(secs: i64) -> Option<SystemTime> {
    if secs >= 0 {
        UNIX_EPOCH.checked_add(Duration::from_secs(secs as u64))
    } else {
        UNIX_EPOCH.checked_sub(Duration::from_secs(secs.unsigned_abs()))
    }
}

/// Build a `SystemTime` from seconds relative to the Unix epoch.
///
/// # Panics
///
/// If the value is outside the platform's `SystemTime` range; see [`try_from_unix`].
/// Parsers in this crate never panic and report such values as [`DateError`].
pub fn from_unix(secs: i64) -> SystemTime {
    try_from_unix(secs).expect("unix timestamp out of SystemTime range")
}

fn checked_time(secs: i64) -> Result<SystemTime, DateError> {
    try_from_unix(secs).ok_or(DateError::new("out of range for this platform"))
}

// Howard Hinnant's civil date algorithms (public domain).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(m);
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn days_in_month(y: i64, m: u32) -> u32 {
    match m {
        2 if is_leap(y) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Format a time as an IMF-fixdate, e.g. `Sun, 06 Nov 1994 08:49:37 GMT`.
///
/// Years outside `0..=9999` cannot be represented by the format and are clamped.
pub fn format_http_date(t: SystemTime) -> String {
    let min = days_from_civil(0, 1, 1) * 86_400;
    let max = days_from_civil(9999, 12, 31) * 86_400 + 86_399;
    let secs = to_unix(t).clamp(min, max);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    let wd = (days + 4).rem_euclid(7) as usize;
    format!(
        "{}, {:02} {} {:04} {:02}:{:02}:{:02} GMT",
        DAYS[wd],
        d,
        MONTHS[(m - 1) as usize],
        y,
        sod / 3600,
        (sod / 60) % 60,
        sod % 60
    )
}

/// Format a time as a Structured Field Date, e.g. `@1688169599`.
pub fn format_sf_date(t: SystemTime) -> String {
    format!("@{}", to_unix(t).clamp(-SF_INT_MAX, SF_INT_MAX))
}

/// Parse a Structured Field Date (`@` followed by an sf-integer).
///
/// Parameters (`;key=value`) are tolerated and ignored, as are surrounding spaces.
pub fn parse_sf_date(s: &str) -> Result<SystemTime, DateError> {
    let s = s.trim_matches(' ');
    let item = s.split(';').next().unwrap_or("").trim_end_matches(' ');
    let rest = item
        .strip_prefix('@')
        .ok_or(DateError::new("sf-date must start with '@'"))?;
    let (neg, digits) = match rest.strip_prefix('-') {
        Some(d) => (true, d),
        None => (false, rest),
    };
    if digits.is_empty() || digits.len() > 15 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(DateError::new("sf-date must be an integer of 1-15 digits"));
    }
    let n: i64 = digits
        .parse()
        .map_err(|_| DateError::new("sf-date out of range"))?;
    checked_time(if neg { -n } else { n })
}

fn num<T: std::str::FromStr>(s: &str, len: usize) -> Result<T, DateError> {
    if s.len() != len || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(DateError::new("expected fixed-width digits"));
    }
    s.parse().map_err(|_| DateError::new("bad number"))
}

fn month(s: &str) -> Result<u32, DateError> {
    MONTHS
        .iter()
        .position(|m| *m == s)
        .map(|i| i as u32 + 1)
        .ok_or(DateError::new("unknown month"))
}

fn time_of_day(s: &str) -> Result<i64, DateError> {
    let mut it = s.split(':');
    let (h, m, sec) = match (it.next(), it.next(), it.next(), it.next()) {
        (Some(h), Some(m), Some(s), None) => {
            (num::<i64>(h, 2)?, num::<i64>(m, 2)?, num::<i64>(s, 2)?)
        }
        _ => return Err(DateError::new("bad time of day")),
    };
    // RFC 9110 allows a leap second (60) in the grammar.
    if h > 23 || m > 59 || sec > 60 {
        return Err(DateError::new("time of day out of range"));
    }
    Ok(h * 3600 + m * 60 + sec)
}

fn assemble(y: i64, m: u32, d: u32, tod: i64) -> Result<SystemTime, DateError> {
    if d == 0 || d > days_in_month(y, m) {
        return Err(DateError::new("day out of range"));
    }
    checked_time(days_from_civil(y, m, d) * 86_400 + tod)
}

/// Parse an HTTP-date. All three formats from RFC 9110 §5.6.7 are accepted:
/// IMF-fixdate (preferred), obsolete RFC 850 and ANSI C `asctime()`.
pub fn parse_http_date(s: &str) -> Result<SystemTime, DateError> {
    let s = s.trim_matches(' ');
    let parts: Vec<&str> = s.split(' ').filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        // Sun, 06 Nov 1994 08:49:37 GMT
        [wd, d, mon, y, t, "GMT"] if wd.ends_with(',') => {
            if !DAYS.contains(&&wd[..wd.len() - 1]) {
                return Err(DateError::new("unknown day name"));
            }
            assemble(num(y, 4)?, month(mon)?, num(d, 2)?, time_of_day(t)?)
        }
        // Sunday, 06-Nov-94 08:49:37 GMT
        [wd, dmy, t, "GMT"] if wd.ends_with(',') => {
            if !LONG_DAYS.contains(&&wd[..wd.len() - 1]) {
                return Err(DateError::new("unknown day name"));
            }
            let mut it = dmy.split('-');
            let (d, mon, yy) = match (it.next(), it.next(), it.next(), it.next()) {
                (Some(d), Some(m), Some(y), None) => (num(d, 2)?, month(m)?, num::<i64>(y, 2)?),
                _ => return Err(DateError::new("bad rfc850 date")),
            };
            // Two-digit years: pivot at 70 (common practice, cf. RFC 9110 §5.6.7).
            let y = if yy < 70 { 2000 + yy } else { 1900 + yy };
            assemble(y, mon, d, time_of_day(t)?)
        }
        // Sun Nov  6 08:49:37 1994
        [wd, mon, d, t, y] => {
            if !DAYS.contains(wd) {
                return Err(DateError::new("unknown day name"));
            }
            if d.is_empty() || d.len() > 2 || !d.bytes().all(|b| b.is_ascii_digit()) {
                return Err(DateError::new("bad asctime day"));
            }
            let d: u32 = d.parse().map_err(|_| DateError::new("bad day"))?;
            assemble(num(y, 4)?, month(mon)?, d, time_of_day(t)?)
        }
        _ => Err(DateError::new("unrecognised HTTP-date format")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_roundtrip_wide_range() {
        for days in (-800_000..800_000).step_by(37) {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
    }

    #[test]
    fn epoch_and_negative() {
        assert_eq!(to_unix(from_unix(0)), 0);
        assert_eq!(to_unix(from_unix(-1)), -1);
        assert_eq!(
            to_unix(UNIX_EPOCH - Duration::from_millis(1500)),
            -2,
            "floors toward negative infinity"
        );
    }

    #[test]
    fn leap_years() {
        assert!(is_leap(2000));
        assert!(!is_leap(1900));
        assert!(is_leap(2024));
        assert_eq!(days_in_month(2023, 2), 28);
    }
}
