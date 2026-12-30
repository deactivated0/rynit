use std::io;

const SECONDS_PER_DAY: i64 = 86_400;
const NANOS_PER_SECOND: u64 = 1_000_000_000;
const GREGORIAN_CYCLE_DAYS: i64 = 146_097;

/// A compact UTC recurrence compiled from a supported calendar expression.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Calendar {
    pub(crate) year: Option<u16>,
    pub(crate) weekdays: u8,
    pub(crate) months: u16,
    pub(crate) days: u32,
    pub(crate) last_day: bool,
    pub(crate) hours: u32,
    pub(crate) minutes: u64,
    pub(crate) seconds: u64,
    pub(crate) nanosecond: u32,
}

impl Calendar {
    pub fn parse(input: &str) -> io::Result<Self> {
        let normalized = input.trim().to_ascii_lowercase();
        let expression = match normalized.as_str() {
            "minutely" => "*-*-* *:*:00".to_owned(),
            "hourly" => "*-*-* *:00:00".to_owned(),
            "daily" => "*-*-* 00:00:00".to_owned(),
            "weekly" => "mon *-*-* 00:00:00".to_owned(),
            "monthly" => "*-*-01 00:00:00".to_owned(),
            "yearly" | "annually" => "*-01-01 00:00:00".to_owned(),
            "quarterly" => "*-01,04,07,10-01 00:00:00".to_owned(),
            "semiannually" => "*-01,07-01 00:00:00".to_owned(),
            _ => input.trim().to_owned(),
        };
        let mut expression = expression;
        let separator = expression.char_indices().find_map(|(index, ch)| {
            if !matches!(ch, 'T' | 't') || index == 0 {
                return None;
            }
            let before = expression.as_bytes()[index - 1];
            let after = expression.as_bytes().get(index + 1).copied()?;
            let date_end = ch == 'T'
                || before.is_ascii_digit()
                || before == b'*'
                || expression[..index].ends_with("last");
            let time_start = after.is_ascii_digit() || after == b'*';
            (date_end && time_start && expression[index + 1..].contains(':')).then_some(index)
        });
        if let Some(index) = separator {
            expression.replace_range(index..index + 1, " ");
        }
        let expression = expression.to_ascii_lowercase();
        let mut parts = [""; 4];
        let mut part_count = 0usize;
        let mut too_many = false;
        let mut trailing_utc = false;
        let mut non_utc_timezone = false;
        for part in expression.split_whitespace() {
            if trailing_utc {
                non_utc_timezone = true;
                trailing_utc = false;
            }
            if part.eq_ignore_ascii_case("utc") {
                trailing_utc = true;
            } else if part.contains('/')
                && part
                    .get(part.len().saturating_sub(4)..)
                    .is_some_and(|suffix| suffix.eq_ignore_ascii_case("/UTC"))
            {
                non_utc_timezone = true;
            }
            if part_count < parts.len() {
                parts[part_count] = part;
            } else {
                too_many = true;
            }
            part_count = part_count.saturating_add(1);
        }
        if non_utc_timezone {
            return Err(invalid("OnCalendar supports UTC only"));
        }
        let part_count = part_count.saturating_sub(usize::from(trailing_utc));
        if too_many || part_count == 0 || part_count > 3 {
            return Err(invalid("unsupported OnCalendar expression"));
        }

        let mut index = 0;
        let weekdays = if looks_like_weekdays(parts[0]) {
            index += 1;
            parse_weekdays(parts[0])?
        } else {
            0x7f
        };
        let rest = &parts[index..part_count];
        let (date, time) = match rest {
            [] => (None, None),
            [one] if one.contains(':') => (None, Some(*one)),
            [one] => (Some(*one), None),
            [date, time] if time.contains(':') => (Some(*date), Some(*time)),
            _ => return Err(invalid("expected a date followed by a time")),
        };

        let mut result = Self {
            year: None,
            weekdays,
            months: mask_all(1, 12) as u16,
            days: mask_all(1, 31) as u32,
            last_day: false,
            hours: 1,
            minutes: 1,
            seconds: 1,
            nanosecond: 0,
        };
        if let Some(date) = date {
            result.parse_date(date)?;
        }
        if let Some(time) = time {
            result.parse_time(time)?;
        }
        if !result.has_matching_date() {
            return Err(invalid("OnCalendar expression has no matching date"));
        }
        Ok(result)
    }

    pub fn next_after(self, now_ns: u64) -> Option<u64> {
        let now_seconds = (now_ns / NANOS_PER_SECOND).min(i64::MAX as u64) as i64;
        let now_fraction = (now_ns % NANOS_PER_SECOND) as u32;
        let today = now_seconds.div_euclid(SECONDS_PER_DAY);
        let second_of_day = now_seconds.rem_euclid(SECONDS_PER_DAY) as u32;
        let (current_year, _, _) = civil_from_days(today);
        let (first, last) = if let Some(year) = self.year {
            let year = i64::from(year);
            if year < current_year {
                return None;
            }
            if year == current_year {
                (today, days_from_civil(year + 1, 1, 1) - 1)
            } else {
                (
                    days_from_civil(year, 1, 1),
                    days_from_civil(year + 1, 1, 1) - 1,
                )
            }
        } else {
            (today, today + GREGORIAN_CYCLE_DAYS)
        };
        for day in first..=last {
            if !self.matches_date(day) {
                continue;
            }
            let lower = if day == today { second_of_day } else { 0 };
            if let Some(time) = self.time_at_or_after(lower) {
                if day == today && time == second_of_day && self.nanosecond <= now_fraction {
                    if let Some(time) = self.time_at_or_after(second_of_day.saturating_add(1)) {
                        let seconds = day
                            .saturating_mul(SECONDS_PER_DAY)
                            .saturating_add(i64::from(time));
                        if seconds >= 0 {
                            return Some(
                                (seconds as u64)
                                    .saturating_mul(NANOS_PER_SECOND)
                                    .saturating_add(u64::from(self.nanosecond)),
                            );
                        }
                    }
                    continue;
                }
                let seconds = day
                    .saturating_mul(SECONDS_PER_DAY)
                    .saturating_add(i64::from(time));
                if seconds >= 0 {
                    return Some(
                        (seconds as u64)
                            .saturating_mul(NANOS_PER_SECOND)
                            .saturating_add(u64::from(self.nanosecond)),
                    );
                }
            }
        }
        None
    }

    pub fn previous_at_or_before(self, now_ns: u64) -> Option<u64> {
        let now_seconds = (now_ns / NANOS_PER_SECOND).min(i64::MAX as u64) as i64;
        let now_fraction = (now_ns % NANOS_PER_SECOND) as u32;
        let today = now_seconds.div_euclid(SECONDS_PER_DAY);
        let second_of_day = now_seconds.rem_euclid(SECONDS_PER_DAY) as u32;
        let (current_year, _, _) = civil_from_days(today);
        let first_day = if let Some(year) = self.year {
            let year = i64::from(year);
            if year > current_year {
                return None;
            }
            days_from_civil(year, 1, 1)
        } else {
            today - GREGORIAN_CYCLE_DAYS
        };
        let last_day = match self.year {
            Some(year) if i64::from(year) < current_year => {
                days_from_civil(i64::from(year) + 1, 1, 1) - 1
            }
            _ => today,
        };
        for day in (first_day..=last_day).rev() {
            if !self.matches_date(day) {
                continue;
            }
            let mut upper = if day == today { second_of_day } else { 86_399 };
            if day == today && self.nanosecond > now_fraction {
                upper = upper.saturating_sub(1);
            }
            if let Some(time) = self.time_at_or_before(upper) {
                let seconds = day
                    .saturating_mul(SECONDS_PER_DAY)
                    .saturating_add(i64::from(time));
                if seconds >= 0 {
                    return Some(
                        (seconds as u64)
                            .saturating_mul(NANOS_PER_SECOND)
                            .saturating_add(u64::from(self.nanosecond)),
                    );
                }
            }
        }
        None
    }

    fn parse_date(&mut self, value: &str) -> io::Result<()> {
        let mut fields = value.split('-');
        let first = fields.next();
        let second = fields.next();
        let third = fields.next();
        if fields.next().is_some() {
            return Err(invalid("date must be [YEAR-]MONTH-DAY"));
        }
        let (year, month, day) = match (first, second, third) {
            (Some(year), Some(month), Some(day)) => (Some(year), month, day),
            (Some(month), Some(day), None) => (None, month, day),
            (Some("*"), None, None) => (None, "*", "*"),
            _ => return Err(invalid("date must be [YEAR-]MONTH-DAY")),
        };
        if let Some(year) = year.filter(|year| *year != "*") {
            let parsed = year
                .parse::<u16>()
                .ok()
                .filter(|year| (1970..=9999).contains(year))
                .ok_or_else(|| invalid("OnCalendar year must be between 1970 and 9999"))?;
            self.year = Some(parsed);
        }
        self.months = parse_mask(month, 1, 12, Some(month_value))? as u16;
        if day == "last" {
            self.days = 0;
            self.last_day = true;
        } else {
            self.days = parse_mask(day, 1, 31, None)? as u32;
        }
        Ok(())
    }

    fn parse_time(&mut self, value: &str) -> io::Result<()> {
        let mut fields = value.split(':');
        let Some(hour) = fields.next() else {
            return Err(invalid("time must be HOUR[:MINUTE[:SECOND]]"));
        };
        let minute = fields.next();
        let second = fields.next();
        if fields.next().is_some() {
            return Err(invalid("time must be HOUR[:MINUTE[:SECOND]]"));
        }
        self.hours = parse_mask(hour, 0, 23, None)? as u32;
        if let Some(minute) = minute {
            self.minutes = parse_mask(minute, 0, 59, None)?;
        }
        if let Some(second) = second {
            let (seconds, fraction) = match second.split_once('.') {
                Some((seconds, fraction)) => {
                    if fraction.is_empty()
                        || fraction.len() > 9
                        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
                    {
                        return Err(invalid("fractional seconds require one to nine digits"));
                    }
                    let value = fraction
                        .parse::<u32>()
                        .map_err(|_| invalid("invalid fractional seconds"))?;
                    let nanos = value * 10_u32.pow((9 - fraction.len()) as u32);
                    (seconds, nanos)
                }
                None => (second, 0),
            };
            self.seconds = parse_mask(seconds, 0, 59, None)?;
            self.nanosecond = fraction;
        }
        Ok(())
    }

    fn has_matching_date(self) -> bool {
        let (start, end) = if let Some(year) = self.year {
            let start = days_from_civil(i64::from(year), 1, 1);
            (start, days_from_civil(i64::from(year) + 1, 1, 1))
        } else {
            let start = days_from_civil(2000, 1, 1);
            (start, start + GREGORIAN_CYCLE_DAYS)
        };
        (start..end).any(|day| self.matches_date(day))
    }

    fn matches_date(self, days: i64) -> bool {
        let (year, month, day) = civil_from_days(days);
        let weekday = (days + 3).rem_euclid(7) as u8;
        let day_matches =
            self.days & (1 << day) != 0 || (self.last_day && day == days_in_month(year, month));
        self.year.is_none_or(|expected| i64::from(expected) == year)
            && self.months & (1 << month) != 0
            && day_matches
            && self.weekdays & (1 << weekday) != 0
    }

    fn time_at_or_after(self, lower: u32) -> Option<u32> {
        if lower >= 86_400 {
            return None;
        }
        let min_hour = (lower / 3_600) as u8;
        let mut hour = next_bit(u64::from(self.hours), min_hour, 23)?;
        loop {
            let min_minute = if hour == min_hour {
                ((lower / 60) % 60) as u8
            } else {
                0
            };
            let mut minute = next_bit(self.minutes, min_minute, 59);
            while let Some(candidate_minute) = minute {
                let min_second = if hour == min_hour && candidate_minute == min_minute {
                    (lower % 60) as u8
                } else {
                    0
                };
                if let Some(second) = next_bit(self.seconds, min_second, 59) {
                    return Some(
                        u32::from(hour) * 3_600
                            + u32::from(candidate_minute) * 60
                            + u32::from(second),
                    );
                }
                if candidate_minute == 59 {
                    break;
                }
                minute = next_bit(self.minutes, candidate_minute + 1, 59);
            }
            if hour == 23 {
                return None;
            }
            hour = next_bit(u64::from(self.hours), hour + 1, 23)?;
        }
    }

    fn time_at_or_before(self, upper: u32) -> Option<u32> {
        let max_hour = (upper / 3_600) as u8;
        let mut hour = previous_bit(u64::from(self.hours), max_hour)?;
        loop {
            let max_minute = if hour == max_hour {
                ((upper / 60) % 60) as u8
            } else {
                59
            };
            let mut minute = previous_bit(self.minutes, max_minute);
            while let Some(candidate_minute) = minute {
                let max_second = if hour == max_hour && candidate_minute == max_minute {
                    (upper % 60) as u8
                } else {
                    59
                };
                if let Some(second) = previous_bit(self.seconds, max_second) {
                    return Some(
                        u32::from(hour) * 3_600
                            + u32::from(candidate_minute) * 60
                            + u32::from(second),
                    );
                }
                if candidate_minute == 0 {
                    break;
                }
                minute = previous_bit(self.minutes, candidate_minute - 1);
            }
            if hour == 0 {
                return None;
            }
            hour = previous_bit(u64::from(self.hours), hour - 1)?;
        }
    }
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn looks_like_weekdays(value: &str) -> bool {
    if value == "*" {
        return true;
    }
    value
        .split([',', '.'])
        .all(|part| part.is_empty() || weekday_value(part).is_some())
}

fn parse_weekdays(value: &str) -> io::Result<u8> {
    if value == "*" {
        return Ok(0x7f);
    }
    let mut mask = 0_u8;
    for item in value.split(',') {
        if let Some((first, last)) = item.split_once("..") {
            let first = weekday_value(first).ok_or_else(|| invalid("invalid weekday range"))?;
            let last = weekday_value(last).ok_or_else(|| invalid("invalid weekday range"))?;
            let mut day = first;
            loop {
                mask |= 1 << day;
                if day == last {
                    break;
                }
                day = (day + 1) % 7;
            }
        } else {
            let day = weekday_value(item).ok_or_else(|| invalid("invalid weekday"))?;
            mask |= 1 << day;
        }
    }
    (mask != 0)
        .then_some(mask)
        .ok_or_else(|| invalid("weekday list cannot be empty"))
}

fn weekday_value(value: &str) -> Option<u8> {
    Some(match value.to_ascii_lowercase().as_str() {
        "mon" | "monday" => 0,
        "tue" | "tues" | "tuesday" => 1,
        "wed" | "wednesday" => 2,
        "thu" | "thur" | "thurs" | "thursday" => 3,
        "fri" | "friday" => 4,
        "sat" | "saturday" => 5,
        "sun" | "sunday" => 6,
        _ => return None,
    })
}

fn month_value(value: &str) -> Option<u8> {
    let month = match value.to_ascii_lowercase().as_str() {
        "jan" | "january" => 1,
        "feb" | "february" => 2,
        "mar" | "march" => 3,
        "apr" | "april" => 4,
        "may" => 5,
        "jun" | "june" => 6,
        "jul" | "july" => 7,
        "aug" | "august" => 8,
        "sep" | "sept" | "september" => 9,
        "oct" | "october" => 10,
        "nov" | "november" => 11,
        "dec" | "december" => 12,
        _ => return None,
    };
    Some(month)
}

fn parse_mask(
    value: &str,
    min: u8,
    max: u8,
    names: Option<fn(&str) -> Option<u8>>,
) -> io::Result<u64> {
    let mut mask = 0_u64;
    for term in value.split(',') {
        if term.is_empty() {
            return Err(invalid("empty calendar field"));
        }
        let (range, step) = match term.split_once('/') {
            Some((range, step)) if !step.contains('/') => {
                let step = step
                    .parse::<u8>()
                    .ok()
                    .filter(|step| *step > 0)
                    .ok_or_else(|| invalid("calendar step must be positive"))?;
                (range, step)
            }
            Some(_) => return Err(invalid("invalid calendar step")),
            None => (term, 1),
        };
        let (first, last) = if range == "*" {
            (min, max)
        } else if let Some((first, last)) = range.split_once("..") {
            (
                parse_field_value(first, min, max, names)?,
                parse_field_value(last, min, max, names)?,
            )
        } else {
            let single = parse_field_value(range, min, max, names)?;
            (single, if term.contains('/') { max } else { single })
        };
        if first > last {
            return Err(invalid("descending calendar ranges are unsupported"));
        }
        let mut current = first;
        while current <= last {
            mask |= 1_u64 << current;
            match current.checked_add(step) {
                Some(next) if next > current => current = next,
                _ => break,
            }
        }
    }
    if mask == 0 {
        Err(invalid("calendar field cannot be empty"))
    } else {
        Ok(mask)
    }
}

fn parse_field_value(
    value: &str,
    min: u8,
    max: u8,
    names: Option<fn(&str) -> Option<u8>>,
) -> io::Result<u8> {
    let value = names
        .and_then(|parse| parse(value))
        .or_else(|| value.parse().ok());
    value
        .filter(|value: &u8| (*value >= min) && (*value <= max))
        .ok_or_else(|| invalid("calendar field value is outside its valid range"))
}

fn mask_all(min: u8, max: u8) -> u64 {
    ((1_u64 << (max + 1)) - 1) & !((1_u64 << min) - 1)
}

fn next_bit(mask: u64, min: u8, max: u8) -> Option<u8> {
    if min > max {
        return None;
    }
    let candidates = mask & (u64::MAX << min);
    let bit = candidates.trailing_zeros() as u8;
    (candidates != 0 && bit <= max).then_some(bit)
}

fn previous_bit(mask: u64, max: u8) -> Option<u8> {
    let candidates = mask & ((1_u64 << (max + 1)) - 1);
    if candidates == 0 {
        None
    } else {
        Some((63 - candidates.leading_zeros()) as u8)
    }
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let shifted_month = i64::from(month) + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let adjusted = days + 719_468;
    let era = adjusted.div_euclid(146_097);
    let day_of_era = adjusted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    (year, month as u32, day as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timestamp(year: i64, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> u64 {
        (days_from_civil(year, month, day) * SECONDS_PER_DAY
            + i64::from(hour * 3_600 + minute * 60 + second)) as u64
            * NANOS_PER_SECOND
    }

    #[test]
    fn aliases_compile_to_expected_schedules() {
        assert_eq!(
            Calendar::parse("hourly").unwrap(),
            Calendar::parse("*-*-* *:00:00").unwrap()
        );
        assert_eq!(
            Calendar::parse("weekly").unwrap(),
            Calendar::parse("Mon *-*-* 00:00:00").unwrap()
        );
        assert_eq!(
            Calendar::parse("quarterly").unwrap(),
            Calendar::parse("*-01,04,07,10-01 00:00:00").unwrap()
        );
    }

    #[test]
    fn supports_weekday_month_range_list_and_steps() {
        let calendar = Calendar::parse("Mon..Fri *-Jan..Mar-1,15 8..18/2:0,30:00").unwrap();
        let friday = timestamp(2027, 1, 1, 8, 29, 59);
        assert_eq!(
            calendar.next_after(friday),
            Some(timestamp(2027, 1, 1, 8, 30, 0))
        );
        assert_eq!(
            calendar.previous_at_or_before(friday),
            Some(timestamp(2027, 1, 1, 8, 0, 0))
        );
    }

    #[test]
    fn exact_date_and_weekday_match_and_reject_mismatches() {
        let calendar = Calendar::parse("Monday 2024-01-01 09:00").unwrap();
        assert_eq!(
            calendar.next_after(timestamp(2024, 1, 1, 8, 59, 59)),
            Some(timestamp(2024, 1, 1, 9, 0, 0))
        );
        assert_eq!(
            calendar.previous_at_or_before(timestamp(2024, 1, 2, 0, 0, 0)),
            Some(timestamp(2024, 1, 1, 9, 0, 0))
        );
        assert!(Calendar::parse("Tuesday 2024-01-01 09:00").is_err());
    }

    #[test]
    fn next_and_previous_handle_leap_day_and_strict_boundaries() {
        let calendar = Calendar::parse("*-02-29 00:00:00").unwrap();
        assert_eq!(
            calendar.next_after(timestamp(2024, 2, 28, 23, 59, 59)),
            Some(timestamp(2024, 2, 29, 0, 0, 0))
        );
        assert_eq!(
            calendar.previous_at_or_before(timestamp(2024, 3, 1, 0, 0, 0)),
            Some(timestamp(2024, 2, 29, 0, 0, 0))
        );
        assert_eq!(
            calendar.next_after(timestamp(2024, 2, 29, 0, 0, 0)),
            Some(timestamp(2028, 2, 29, 0, 0, 0))
        );
    }

    #[test]
    fn rejects_impossible_fields_and_non_utc_timezones() {
        assert_eq!(
            Calendar::parse("*-*-* 00:00:00 UTC").unwrap(),
            Calendar::parse("*-*-* 00:00:00").unwrap()
        );
        for value in [
            "*-02-30 00:00",
            "*-*-* 24:00",
            "*-*-* 00:60",
            "*-*-* 00:00 Europe/Berlin",
            "*-*-* UTC 00:00",
            "Funday *-*-* 00:00",
        ] {
            assert!(Calendar::parse(value).is_err(), "accepted {value}");
        }
    }

    #[test]
    fn fractional_seconds_keep_strict_next_and_inclusive_previous_boundaries() {
        let calendar = Calendar::parse("*-*-* *:*:*.375").unwrap();
        let at_second = timestamp(2027, 4, 5, 6, 7, 12);
        let occurrence = at_second + 375_000_000;
        assert_eq!(calendar.next_after(at_second), Some(occurrence));
        assert_eq!(
            calendar.next_after(occurrence),
            Some(occurrence + NANOS_PER_SECOND)
        );
        assert_eq!(calendar.previous_at_or_before(occurrence), Some(occurrence));
        assert_eq!(
            calendar.previous_at_or_before(occurrence - 1),
            Some(occurrence - NANOS_PER_SECOND)
        );
        assert_eq!(
            Calendar::parse("*-*-* *:*:*.5").unwrap().nanosecond,
            500_000_000
        );
    }

    #[test]
    fn time_search_checks_remaining_minutes_in_the_same_hour() {
        let every_minute_at_zero = Calendar::parse("*-*-* *:*:00").unwrap();
        let bound = timestamp(2027, 4, 5, 6, 7, 30);
        assert_eq!(
            every_minute_at_zero.next_after(bound),
            Some(timestamp(2027, 4, 5, 6, 8, 0))
        );
        assert_eq!(
            every_minute_at_zero.previous_at_or_before(bound),
            Some(timestamp(2027, 4, 5, 6, 7, 0))
        );

        let every_minute_at_thirty = Calendar::parse("*-*-* *:*:30").unwrap();
        let bound = timestamp(2027, 4, 5, 6, 7, 10);
        assert_eq!(
            every_minute_at_thirty.next_after(bound),
            Some(timestamp(2027, 4, 5, 6, 7, 30))
        );
        assert_eq!(
            every_minute_at_thirty.previous_at_or_before(bound),
            Some(timestamp(2027, 4, 5, 6, 6, 30))
        );

        let stepped_fraction = Calendar::parse("*-*-* *:*:00/5.250").unwrap();
        let bound = timestamp(2027, 4, 5, 6, 7, 58) + 900_000_000;
        assert_eq!(
            stepped_fraction.next_after(bound),
            Some(timestamp(2027, 4, 5, 6, 8, 0) + 250_000_000)
        );
        assert_eq!(
            stepped_fraction.previous_at_or_before(bound),
            Some(timestamp(2027, 4, 5, 6, 7, 55) + 250_000_000)
        );
    }

    #[test]
    fn rejects_malformed_fractional_seconds() {
        for value in [
            "*-*-* *:*:12.",
            "*-*-* *:*:12.1234567890",
            "*-*-* *:*:12.1x",
            "*-*-* *:*:60.5",
        ] {
            assert!(Calendar::parse(value).is_err(), "accepted {value}");
        }
    }

    #[test]
    fn last_day_schedules_follow_month_length_and_leap_years() {
        let calendar = Calendar::parse("*-02-last 00:00:00").unwrap();
        assert_eq!(Calendar::parse("*-02-lastT00:00:00").unwrap(), calendar);
        assert_eq!(
            calendar.next_after(timestamp(2024, 2, 28, 23, 59, 59)),
            Some(timestamp(2024, 2, 29, 0, 0, 0))
        );
        assert_eq!(
            calendar.previous_at_or_before(timestamp(2024, 3, 1, 0, 0, 0)),
            Some(timestamp(2024, 2, 29, 0, 0, 0))
        );
        assert_eq!(
            calendar.next_after(timestamp(2024, 2, 29, 0, 0, 0)),
            Some(timestamp(2025, 2, 28, 0, 0, 0))
        );
        assert!(Calendar::parse("*-02-30").is_err());
        assert!(Calendar::parse("Tuesday *-Oct-31 00:00").is_ok());
    }
}
