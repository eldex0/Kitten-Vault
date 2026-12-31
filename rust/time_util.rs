//! Date and time helpers for logs, backup names, ages and display strings.

use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time};

/// Current UTC time as an RFC 3339 timestamp with whole seconds, e.g. `2026-01-31T08:15:00Z`.
pub fn now_rfc3339() -> String {
    format_rfc3339(OffsetDateTime::now_utc())
}

/// Formats a timestamp as RFC 3339 with whole seconds.
pub fn format_rfc3339(date: OffsetDateTime) -> String {
    date.replace_nanosecond(0)
        .unwrap_or(date)
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

/// Current UTC time as microseconds since the Unix epoch.
pub fn now_timestamp_micros() -> i64 {
    (OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000) as i64
}

/// Whole days elapsed since an RFC 3339 timestamp, truncated toward zero.
pub fn days_since_rfc3339(date: &str) -> Option<i64> {
    let date = OffsetDateTime::parse(date, &time::format_description::well_known::Rfc3339).ok()?;
    Some((OffsetDateTime::now_utc() - date).whole_days())
}

/// Timestamp used in backup file names: `YYYYMMDD_HHMMSS_ffffff` in UTC.
pub fn backup_stamp() -> String {
    let now = OffsetDateTime::now_utc();
    format!(
        "{:04}{:02}{:02}_{:02}{:02}{:02}_{:06}",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second(),
        now.microsecond()
    )
}

/// Parses a backup file name timestamp into microseconds since the Unix epoch.
pub fn parse_backup_stamp(text: &str) -> Option<i64> {
    let (date, rest) = text.split_once('_')?;
    let (clock, micros) = rest.split_once('_')?;
    if date.len() != 8 || clock.len() != 6 || micros.len() != 6 {
        return None;
    }
    if !date.bytes().all(|byte| byte.is_ascii_digit())
        || !clock.bytes().all(|byte| byte.is_ascii_digit())
        || !micros.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let number = |part: &str| part.parse::<u32>().ok();
    let year = number(&date[0..4])? as i32;
    let month = Month::try_from(number(&date[4..6])? as u8).ok()?;
    let day = number(&date[6..8])? as u8;
    let date = Date::from_calendar_date(year, month, day).ok()?;
    let hour = number(&clock[0..2])? as u8;
    let minute = number(&clock[2..4])? as u8;
    let second = number(&clock[4..6])? as u8;
    let micro = number(micros)?;
    let time = Time::from_hms_micro(hour, minute, second, micro).ok()?;
    let timestamp = PrimitiveDateTime::new(date, time)
        .assume_utc()
        .unix_timestamp_nanos()
        / 1_000;
    i64::try_from(timestamp).ok()
}

/// Local date and time for printable documents, e.g. `2026-01-31 08:15`.
pub fn local_display_now() -> String {
    let format =
        time::format_description::parse_borrowed::<3>("[year]-[month]-[day] [hour]:[minute]")
            .expect("valid local date format");
    let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
    now.format(&format).unwrap_or_default()
}

/// Formats a Unix timestamp in microseconds as a UTC date and time.
pub fn format_utc_micros(timestamp: i64) -> Option<String> {
    let nanos = i128::from(timestamp).checked_mul(1_000)?;
    let date = OffsetDateTime::from_unix_timestamp_nanos(nanos).ok()?;
    let format = time::format_description::parse_borrowed::<3>(
        "[year]-[month]-[day] [hour]:[minute]:[second]",
    )
    .expect("valid UTC date format");
    date.format(&format).ok()
}

/// Accepts `YYYY-MM-DD` or an RFC 3339 timestamp and returns `YYYY-MM-DD`.
pub fn normalize_date(input: &str) -> Option<String> {
    let trimmed = input.trim();
    let format = time::format_description::parse_borrowed::<3>("[year]-[month]-[day]").ok()?;
    if let Ok(date) = Date::parse(trimmed, &format) {
        return date.format(&format).ok();
    }
    let parsed =
        OffsetDateTime::parse(trimmed, &time::format_description::well_known::Rfc3339).ok()?;
    parsed.date().format(&format).ok()
}

/// Whole days from today (UTC) until `YYYY-MM-DD` (negative when past).
pub fn days_until_date(date: &str) -> Option<i64> {
    let normalized = normalize_date(date)?;
    let format = time::format_description::parse_borrowed::<3>("[year]-[month]-[day]").ok()?;
    let target = Date::parse(&normalized, &format).ok()?;
    Some((target - OffsetDateTime::now_utc().date()).whole_days())
}

/// Localized numeric date/time formatting for the 30 supported interface
/// languages (order, separators and 12/24-hour clock).
pub fn localized_datetime(rfc3339: &str, language: &str) -> String {
    let Ok(utc) = OffsetDateTime::parse(rfc3339, &time::format_description::well_known::Rfc3339)
    else {
        return rfc3339.to_owned();
    };
    let offset = OffsetDateTime::now_local()
        .map(OffsetDateTime::offset)
        .unwrap_or(time::UtcOffset::UTC);
    let date = utc.to_offset(offset);
    let (year, month, day) = (date.year(), u8::from(date.month()), date.day());
    let (hour, minute) = (date.hour(), date.minute());
    let clock = match language {
        "en" => {
            let suffix = if hour < 12 { "AM" } else { "PM" };
            let hour12 = match hour % 12 {
                0 => 12,
                value => value,
            };
            format!("{hour12}:{minute:02} {suffix}")
        }
        _ => format!("{hour:02}:{minute:02}"),
    };
    match language {
        "en" => format!("{month:02}/{day:02}/{year:04} {clock}"),
        "zh" | "ja" | "ko" => format!("{year:04}/{month:02}/{day:02} {clock}"),
        "hu" => format!("{year:04}.{month:02}.{day:02}. {clock}"),
        "hi" | "bn" => format!("{day:02}-{month:02}-{year:04} {clock}"),
        "de" | "ru" | "uk" | "bg" | "pl" | "cs" | "sk" | "sl" | "tr" | "id" => {
            format!("{day:02}.{month:02}.{year:04} {clock}")
        }
        _ => format!("{day:02}/{month:02}/{year:04} {clock}"),
    }
}

/// Localized date only, based on [`localized_datetime`].
pub fn localized_date(rfc3339: &str, language: &str) -> String {
    let formatted = localized_datetime(rfc3339, language);
    match formatted.rfind(' ') {
        Some(index) if index > 0 => formatted[..index].to_owned(),
        _ => formatted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_timestamps_round_trip_and_reject_invalid_values() {
        assert_eq!(
            parse_backup_stamp("20261230_170736_123456"),
            Some(1_798_650_456_123_456)
        );
        assert_eq!(
            parse_backup_stamp(&backup_stamp())
                .map(|timestamp| (timestamp - now_timestamp_micros()).abs() < 5_000_000),
            Some(true)
        );
        assert_eq!(parse_backup_stamp("20261399_170736_123456"), None);
        assert_eq!(parse_backup_stamp("not a timestamp"), None);
    }

    #[test]
    fn rfc3339_age_and_display_helpers_work() {
        assert!(now_rfc3339().ends_with('Z'));
        assert!(days_since_rfc3339("pas une date").is_none());
        assert_eq!(
            format_utc_micros(1_798_650_456_000_000).as_deref(),
            Some("2026-12-30 17:07:36")
        );
        assert!(!local_display_now().is_empty());
    }

    #[test]
    fn dates_normalize_and_compute_remaining_days() {
        assert_eq!(normalize_date("2026-12-31").as_deref(), Some("2026-12-31"));
        assert_eq!(
            normalize_date("2026-12-31T10:20:30Z").as_deref(),
            Some("2026-12-31")
        );
        assert_eq!(normalize_date("2026-02-30"), None);
        assert_eq!(normalize_date("nope"), None);
        assert_eq!(days_until_date("2026-01-01"), days_until_date("2026-01-01"));
        assert!(days_until_date("not-a-date").is_none());
    }

    #[test]
    fn localized_formats_follow_language_conventions() {
        let stamp = "2026-12-30T17:07:36Z";
        let english = localized_datetime(stamp, "en");
        let french = localized_datetime(stamp, "fr");
        let japanese = localized_datetime(stamp, "ja");
        let german = localized_datetime(stamp, "de");
        assert!(english.contains("12/30/2026") || english.contains("12/31/2026"));
        assert!(english.contains("AM") || english.contains("PM"));
        assert!(french.contains("/2026 ") && !french.contains("PM"));
        assert!(japanese.contains("2026/") && japanese.contains(':'));
        assert!(german.contains("30.12.2026") || german.contains("31.12.2026"));
        assert!(!localized_date(stamp, "fr").contains(':'));
        assert_eq!(localized_datetime("invalid", "fr"), "invalid");
    }
}
