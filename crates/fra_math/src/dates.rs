use crate::{FraMathError, Result, SECONDS_PER_DAY};

pub trait Calendar {
    fn is_business_day(
        &self,
        day: i64,
    ) -> bool;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct WeekendOnly;

impl Calendar for WeekendOnly {
    fn is_business_day(
        &self,
        day: i64,
    ) -> bool {
        !matches!(weekday(day), Weekday::Saturday | Weekday::Sunday)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

pub fn weekday(day: i64) -> Weekday {
    // Day 0 (1970-01-01) was a Thursday.
    const DAYS: [Weekday; 7] = [
        Weekday::Thursday,
        Weekday::Friday,
        Weekday::Saturday,
        Weekday::Sunday,
        Weekday::Monday,
        Weekday::Tuesday,
        Weekday::Wednesday,
    ];
    DAYS[day.rem_euclid(7) as usize]
}

pub fn day_of(timestamp: i64) -> i64 {
    timestamp.div_euclid(SECONDS_PER_DAY)
}

pub fn timestamp_of(day: i64) -> Result<i64> {
    day.checked_mul(SECONDS_PER_DAY)
        .ok_or(FraMathError::DateOutOfRange)
}

const MIN_YEAR: i64 = 1;
const MAX_YEAR: i64 = 9999;

// Howard Hinnant's days_from_civil / civil_from_days: https://howardhinnant.github.io/date_algorithms.html
pub fn days_from_civil(
    year: i64,
    month: u32,
    day: u32,
) -> Result<i64> {
    if !(MIN_YEAR..=MAX_YEAR).contains(&year)
        || !(1..=12).contains(&month)
        || !(1..=days_in_month(year, month)).contains(&day)
    {
        return Err(FraMathError::DateOutOfRange);
    }
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let shifted_month = (month as i64 + 9) % 12;
    let day_of_year = (153 * shifted_month + 2) / 5 + day as i64 - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    Ok(era * 146_097 + day_of_era - 719_468)
}

pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * shifted_month + 2) / 5 + 1) as u32;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    } as u32;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(
    year: i64,
    month: u32,
) -> u32 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 31,
    }
}

pub fn add_months(
    day: i64,
    months: u32,
) -> Result<i64> {
    let (year, month, day_of_month) = civil_from_days(day);
    let month_index = year * 12 + (month as i64 - 1) + months as i64;
    let target_year = month_index.div_euclid(12);
    if !(MIN_YEAR..=MAX_YEAR).contains(&target_year) {
        return Err(FraMathError::DateOutOfRange);
    }
    let target_month = (month_index.rem_euclid(12) + 1) as u32;
    let target_day = day_of_month.min(days_in_month(target_year, target_month));
    days_from_civil(target_year, target_month, target_day)
}

fn following<C: Calendar>(
    day: i64,
    calendar: &C,
) -> i64 {
    let mut candidate = day;
    while !calendar.is_business_day(candidate) {
        candidate += 1;
    }
    candidate
}

fn preceding<C: Calendar>(
    day: i64,
    calendar: &C,
) -> i64 {
    let mut candidate = day;
    while !calendar.is_business_day(candidate) {
        candidate -= 1;
    }
    candidate
}

pub fn modified_following<C: Calendar>(
    day: i64,
    calendar: &C,
) -> i64 {
    let next = following(day, calendar);
    if civil_from_days(next).1 == civil_from_days(day).1 {
        next
    } else {
        preceding(day, calendar)
    }
}

pub fn derive_period<C: Calendar>(
    trade_timestamp: i64,
    offset_months: u8,
    tenor_months: u8,
    calendar: &C,
) -> Result<(i64, i64)> {
    if tenor_months == 0 {
        return Err(FraMathError::ZeroTenor);
    }
    let trade_day = day_of(trade_timestamp);
    let start = add_months(trade_day, offset_months as u32)?;
    let end = add_months(trade_day, offset_months as u32 + tenor_months as u32)?;
    Ok((
        timestamp_of(modified_following(start, calendar))?,
        timestamp_of(modified_following(end, calendar))?,
    ))
}

pub fn next_business_day<C: Calendar>(
    timestamp: i64,
    calendar: &C,
) -> Result<i64> {
    timestamp_of(following(day_of(timestamp) + 1, calendar))
}

pub fn days_until(
    from: i64,
    to: i64,
) -> Result<u16> {
    let days = day_of(to) - day_of(from);
    u16::try_from(days).map_err(|_| FraMathError::InvalidPeriod)
}

pub fn year_fraction_days(
    start: i64,
    end: i64,
) -> Result<u16> {
    if end <= start {
        return Err(FraMathError::InvalidPeriod);
    }
    let days = (end - start) / SECONDS_PER_DAY;
    match u16::try_from(days) {
        Ok(0) => Err(FraMathError::ZeroDays),
        Ok(days) => Ok(days),
        Err(_) => Err(FraMathError::InvalidPeriod),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(
        year: i64,
        month: u32,
        day_of_month: u32,
    ) -> i64 {
        days_from_civil(year, month, day_of_month).unwrap()
    }

    fn timestamp(
        year: i64,
        month: u32,
        day_of_month: u32,
    ) -> i64 {
        day(year, month, day_of_month) * SECONDS_PER_DAY
    }

    #[test]
    fn civil_round_trip_and_known_dates() {
        assert_eq!(day(1970, 1, 1), 0);
        assert_eq!(day(2000, 3, 1), 11_017);
        assert_eq!(day(2026, 12, 3), 20_790);
        for days in [-719_162, -1, 0, 59, 11_016, 20_790, 2_932_896] {
            let (year, month, day_of_month) = civil_from_days(days);
            assert_eq!(days_from_civil(year, month, day_of_month), Ok(days));
        }
    }

    #[test]
    fn invalid_civil_dates_are_rejected() {
        for (year, month, day_of_month) in [
            (0, 12, 31),
            (10_000, 1, 1),
            (2026, 0, 1),
            (2026, 13, 1),
            (2026, 1, 0),
            (2026, 4, 31),
            (2027, 2, 29),
        ] {
            assert_eq!(
                days_from_civil(year, month, day_of_month),
                Err(FraMathError::DateOutOfRange)
            );
        }
        assert_eq!(day(2028, 2, 29) + 1, day(2028, 3, 1));
    }

    #[test]
    fn weekdays() {
        assert_eq!(weekday(0), Weekday::Thursday);
        assert_eq!(weekday(day(2026, 12, 3)), Weekday::Thursday);
        assert_eq!(weekday(day(2026, 10, 31)), Weekday::Saturday);
        assert_eq!(weekday(day(1969, 12, 31)), Weekday::Wednesday);
    }

    #[test]
    fn add_months_clamps_to_month_end() {
        assert_eq!(add_months(day(2027, 1, 31), 1), Ok(day(2027, 2, 28)));
        assert_eq!(add_months(day(2028, 1, 31), 1), Ok(day(2028, 2, 29)));
        assert_eq!(add_months(day(2026, 11, 30), 3), Ok(day(2027, 2, 28)));
        assert_eq!(add_months(day(2026, 12, 15), 13), Ok(day(2028, 1, 15)));
        assert_eq!(add_months(day(2026, 5, 31), 0), Ok(day(2026, 5, 31)));
    }

    #[test]
    fn modified_following_rolls_back_at_month_end() {
        assert_eq!(
            modified_following(day(2026, 10, 31), &WeekendOnly),
            day(2026, 10, 30)
        );
        assert_eq!(
            modified_following(day(2026, 10, 17), &WeekendOnly),
            day(2026, 10, 19)
        );
        assert_eq!(
            modified_following(day(2026, 10, 14), &WeekendOnly),
            day(2026, 10, 14)
        );
    }

    #[test]
    fn derive_period_month_end_roll() {
        let trade = timestamp(2026, 7, 31) + 15 * 3_600 + 30 * 60;
        let (start, end) = derive_period(trade, 3, 3, &WeekendOnly).unwrap();
        assert_eq!(start, timestamp(2026, 10, 30));
        assert_eq!(end, timestamp(2027, 1, 29));
        assert_eq!(year_fraction_days(start, end), Ok(91));
    }

    #[test]
    fn derive_period_clamps_short_months() {
        let (start, _) = derive_period(timestamp(2026, 11, 30), 3, 1, &WeekendOnly).unwrap();
        assert_eq!(start, timestamp(2027, 2, 26));
    }

    #[test]
    fn derive_period_rejects_zero_tenor() {
        assert_eq!(
            derive_period(timestamp(2026, 12, 3), 3, 0, &WeekendOnly),
            Err(FraMathError::ZeroTenor)
        );
    }

    #[test]
    fn next_business_day_skips_weekend() {
        let friday_afternoon = timestamp(2026, 12, 4) + 16 * 3_600;
        assert_eq!(
            next_business_day(friday_afternoon, &WeekendOnly),
            Ok(timestamp(2026, 12, 7))
        );
        assert_eq!(
            next_business_day(timestamp(2026, 12, 7), &WeekendOnly),
            Ok(timestamp(2026, 12, 8))
        );
    }

    #[test]
    fn days_until_counts_calendar_days() {
        assert_eq!(
            days_until(timestamp(2026, 12, 4), timestamp(2026, 12, 7)),
            Ok(3)
        );
        assert_eq!(
            days_until(timestamp(2026, 12, 7), timestamp(2026, 12, 8)),
            Ok(1)
        );
        assert_eq!(
            days_until(timestamp(2026, 12, 7), timestamp(2026, 12, 7) + 100),
            Ok(0)
        );
        assert_eq!(
            days_until(timestamp(2026, 12, 8), timestamp(2026, 12, 7)),
            Err(FraMathError::InvalidPeriod)
        );
    }

    #[test]
    fn year_fraction_days_validates() {
        assert_eq!(year_fraction_days(0, SECONDS_PER_DAY * 89), Ok(89));
        assert_eq!(year_fraction_days(10, 10), Err(FraMathError::InvalidPeriod));
        assert_eq!(year_fraction_days(10, 100), Err(FraMathError::ZeroDays));
        assert_eq!(
            year_fraction_days(0, SECONDS_PER_DAY * 70_000),
            Err(FraMathError::InvalidPeriod)
        );
    }
}
