//! Date helpers matching the JavaScript `Date` semantics used by the web apps.

use chrono::{
    DateTime, Datelike, Duration, Months, NaiveDate, NaiveDateTime, Timelike, Utc,
};

pub fn parse_date(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d").ok()
}

pub fn format_date(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

/// Mirrors JavaScript `new Date(year, month0, day)` where out-of-range days roll
/// over into the next month (e.g. Feb 29 in a non-leap target year → Mar 1).
pub fn js_local_date(year: i32, month0: i32, day: u32) -> NaiveDate {
    let total_months = (year as i64) * 12 + (month0 as i64);
    let y = total_months.div_euclid(12) as i32;
    let m = (total_months.rem_euclid(12) + 1) as u32;
    let first = NaiveDate::from_ymd_opt(y, m, 1)
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(1970, 1, 1).unwrap());
    first + Duration::days(day as i64 - 1)
}

pub fn add_days(d: NaiveDate, days: i64) -> NaiveDate {
    d + Duration::days(days)
}

fn local_naive_from_unix(ts: i64, nanos: u32) -> NaiveDateTime {
    let offset = local_offset_seconds(ts) as i64;
    DateTime::from_timestamp(ts + offset, nanos)
        .map(|dt| dt.naive_utc())
        .unwrap_or_else(|| Utc::now().naive_utc())
}

#[cfg(unix)]
fn local_offset_seconds(ts: i64) -> i32 {
    unsafe {
        let t = ts as libc::time_t;
        let mut tm = std::mem::zeroed::<libc::tm>();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return 0;
        }
        tm.tm_gmtoff as i32
    }
}

#[cfg(unix)]
fn local_naive_to_unix_secs(ndt: &NaiveDateTime) -> Option<i64> {
    use chrono::Datelike;
    unsafe {
        let mut tm = std::mem::zeroed::<libc::tm>();
        tm.tm_sec = ndt.second() as libc::c_int;
        tm.tm_min = ndt.minute() as libc::c_int;
        tm.tm_hour = ndt.hour() as libc::c_int;
        tm.tm_mday = ndt.day() as libc::c_int;
        tm.tm_mon = (ndt.month() - 1) as libc::c_int;
        tm.tm_year = (ndt.year() - 1900) as libc::c_int;
        tm.tm_isdst = -1;
        let secs = libc::mktime(&mut tm) as i64;
        if secs < 0 { None } else { Some(secs) }
    }
}

pub fn today() -> NaiveDate {
    let now = Utc::now();
    local_naive_from_unix(now.timestamp(), now.timestamp_subsec_nanos()).date()
}

pub fn today_iso() -> String {
    format_date(today())
}

pub fn now_local_input_value() -> String {
    let now = Utc::now();
    local_naive_from_unix(now.timestamp(), now.timestamp_subsec_nanos()).format("%Y-%m-%dT%H:%M").to_string()
}

pub fn iso_to_local_datetime(iso: &str) -> Option<NaiveDateTime> {
    if let Ok(dt) = DateTime::parse_from_rfc3339(iso) {
        return Some(local_naive_from_unix(dt.timestamp(), dt.timestamp_subsec_nanos()));
    }
    if let Ok(dt) = DateTime::parse_from_str(iso, "%Y-%m-%d %H:%M:%S %z") {
        return Some(local_naive_from_unix(dt.timestamp(), dt.timestamp_subsec_nanos()));
    }
    for fmt in [
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
    ] {
        if let Ok(ndt) = NaiveDateTime::parse_from_str(iso, fmt) {
            return Some(ndt);
        }
    }
    parse_date(iso).and_then(|d| d.and_hms_opt(0, 0, 0))
}

pub fn iso_to_local_input_value(iso: &str) -> String {
    iso_to_local_datetime(iso)
        .map(|dt| dt.format("%Y-%m-%dT%H:%M").to_string())
        .unwrap_or_else(now_local_input_value)
}

/// JS `new Date(value).toISOString()` for a datetime-local input string.
pub fn local_input_value_to_iso(value: &str) -> Option<String> {
    let trimmed = value.trim();
    let ndt = NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S")
        .or_else(|_| NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M"))
        .ok()?;
    local_naive_to_unix_secs(&ndt)
        .and_then(|secs| DateTime::from_timestamp(secs, 0))
        .map(|dt| format_utc_iso(dt.with_timezone(&Utc)))
}

/// Parses the flexible strings accepted by bulk-paste `new Date(str)`.
pub fn parse_js_datetime_iso(text: &str) -> Option<String> {
    let s = text.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(format_utc_iso(dt.with_timezone(&Utc)));
    }
    if let Some(d) = s.get(..10).and_then(parse_date) {
        let rest = s.get(10..).unwrap_or("").trim();
        if rest.is_empty() {
            // JS treats date-only strings as UTC midnight.
            return Some(format_utc_iso(d.and_hms_opt(0, 0, 0).unwrap().and_utc()));
        }
        let rest = rest
            .strip_prefix('T')
            .or_else(|| rest.strip_prefix(' '))
            .unwrap_or(rest);
        let rest = rest.strip_suffix('Z').unwrap_or(rest);
        for fmt in ["%H:%M:%S%.f", "%H:%M:%S", "%H:%M"] {
            if let Ok(t) = chrono::NaiveTime::parse_from_str(rest, fmt) {
                let ndt = d.and_time(t);
                if let Some(secs) = local_naive_to_unix_secs(&ndt) {
                    if let Some(dt) = DateTime::from_timestamp(secs, 0) {
                        return Some(format_utc_iso(dt.with_timezone(&Utc)));
                    }
                }
            }
        }
    }
    None
}

pub fn format_utc_iso(dt: DateTime<Utc>) -> String {
    dt.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

pub fn format_local_datetime(iso: &str) -> String {
    match iso_to_local_datetime(iso) {
        Some(dt) => {
            let hour12 = match dt.hour() % 12 {
                0 => 12,
                h => h,
            };
            let ampm = if dt.hour() < 12 { "AM" } else { "PM" };
            format!(
                "{}/{}, {}, {}:{:02}:{:02} {}",
                dt.month(),
                dt.day(),
                dt.year(),
                hour12,
                dt.minute(),
                dt.second(),
                ampm
            )
        }
        None => iso.to_string(),
    }
}

pub fn format_long_date(d: NaiveDate) -> String {
    d.format("%B %-d, %Y").to_string()
}

pub fn end_of_month(d: NaiveDate) -> NaiveDate {
    let next_first = if d.month() == 12 {
        NaiveDate::from_ymd_opt(d.year() + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(d.year(), d.month() + 1, 1)
    };
    next_first.map(|n| n - Duration::days(1)).unwrap_or(d)
}

pub fn end_of_current_month() -> NaiveDate {
    end_of_month(today())
}

pub fn first_of_month(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

pub fn sub_months_first(d: NaiveDate, months: u32) -> NaiveDate {
    first_of_month(d)
        .checked_sub_months(Months::new(months))
        .unwrap_or_else(|| first_of_month(d))
}

pub fn months_between(start: NaiveDate, end: NaiveDate) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = first_of_month(start);
    let last = first_of_month(end);
    while cur <= last {
        out.push(cur.format("%Y-%m").to_string());
        let Some(next) = cur.checked_add_months(Months::new(1)) else {
            break;
        };
        cur = next;
    }
    out
}

pub fn month_bucket(date: &str) -> String {
    date.get(..7).unwrap_or(date).to_string()
}

pub fn month_end_from_key(key: &str) -> Option<NaiveDate> {
    let year: i32 = key.get(..4)?.parse().ok()?;
    let month: u32 = key.get(5..7)?.parse().ok()?;
    let first = NaiveDate::from_ymd_opt(year, month, 1)?;
    Some(end_of_month(first))
}
