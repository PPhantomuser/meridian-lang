/// Formats UTC `epoch_ms` with `offset_minutes` into ISO-8601 (`YYYY-MM-DDTHH:MM:SSZ` or `+HH:MM`).
pub fn time_format_iso(epoch_ms: i64, offset_minutes: i64) -> String {
    let local_ms = epoch_ms.saturating_add(offset_minutes.saturating_mul(60_000));
    let total_secs = local_ms.div_euclid(1000);
    let days = total_secs.div_euclid(86_400);
    let secs_of_day = total_secs.rem_euclid(86_400);

    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;

    // Howard Hinnant's civil_from_days (days since 1970-01-01)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };

    if offset_minutes == 0 {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            year, m, d, hour, minute, second
        )
    } else {
        let sign = if offset_minutes >= 0 { '+' } else { '-' };
        let abs_min = offset_minutes.abs();
        let oh = abs_min / 60;
        let om = abs_min % 60;
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{}{:02}:{:02}",
            year, m, d, hour, minute, second, sign, oh, om
        )
    }
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Parses an ISO-8601 timestamp (`YYYY-MM-DDTHH:MM:SS[Z|+HH:MM|-HH:MM]`) into UTC epoch milliseconds.
pub fn time_parse_iso(iso: &str) -> Result<i64, String> {
    let s = iso.trim();
    if s.len() < 19 {
        return Err(format!("Invalid ISO-8601 timestamp '{}'", iso));
    }
    let year: i64 = s[0..4].parse().map_err(|_| "Invalid year".to_string())?;
    let month: i64 = s[5..7].parse().map_err(|_| "Invalid month".to_string())?;
    let day: i64 = s[8..10].parse().map_err(|_| "Invalid day".to_string())?;
    let hour: i64 = s[11..13].parse().map_err(|_| "Invalid hour".to_string())?;
    let minute: i64 = s[14..16].parse().map_err(|_| "Invalid minute".to_string())?;
    let second: i64 = s[17..19].parse().map_err(|_| "Invalid second".to_string())?;

    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 59 {
        return Err(format!("Out-of-range ISO-8601 component in '{}'", iso));
    }

    let mut rest = &s[19..];
    let mut millis: i64 = 0;
    if let Some(after_dot) = rest.strip_prefix('.') {
        let digits_end = after_dot
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(after_dot.len());
        let frac = &after_dot[..digits_end.min(3)];
        if !frac.is_empty() {
            let mut m: i64 = frac.parse().unwrap_or(0);
            if frac.len() == 1 {
                m *= 100;
            } else if frac.len() == 2 {
                m *= 10;
            }
            millis = m;
        }
        rest = &after_dot[digits_end..];
    }

    let offset_mins: i64 = if rest.is_empty() || rest == "Z" || rest == "z" {
        0
    } else if let Some(off) = rest.strip_prefix('+').or_else(|| rest.strip_prefix('-')) {
        let sign = if rest.starts_with('-') { -1 } else { 1 };
        let clean: String = off.chars().filter(|c| *c != ':').collect();
        if clean.len() < 4 {
            return Err(format!("Invalid timezone offset in '{}'", iso));
        }
        let oh: i64 = clean[0..2].parse().map_err(|_| "Invalid offset hour".to_string())?;
        let om: i64 = clean[2..4].parse().map_err(|_| "Invalid offset minute".to_string())?;
        sign * (oh * 60 + om)
    } else {
        return Err(format!("Invalid timezone suffix in '{}'", iso));
    };

    let days = days_from_civil(year, month, day);
    let local_secs = days * 86_400 + hour * 3600 + minute * 60 + second;
    let utc_ms = (local_secs - offset_mins * 60) * 1000 + millis;
    Ok(utc_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_iso_roundtrip_and_timezone() {
        let ms = time_parse_iso("2026-12-07T16:00:00+05:30").unwrap();
        assert_eq!(time_format_iso(ms, 0), "2026-12-07T10:30:00Z");
        assert_eq!(time_format_iso(ms, 330), "2026-12-07T16:00:00+05:30");
    }
}
