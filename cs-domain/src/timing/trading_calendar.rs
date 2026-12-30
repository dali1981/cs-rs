use crate::datetime::{eastern_to_utc, MarketTime, EASTERN};
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, Utc, Weekday};

/// NYSE trading calendar: weekends, exchange holidays and 13:00 early closes.
///
/// Holidays are computed from NYSE Rule 7.2, so no year runs out: a holiday
/// on a Saturday is observed the Friday before, on a Sunday the Monday
/// after, except New Year's Day on a Saturday, which is not observed (the
/// Friday closes the year). Closures outside the rules are listed in
/// `SPECIAL_CLOSURES` (RS-3.1).
pub struct TradingCalendar;

/// One-off NYSE full closures outside the holiday rules, sorted.
const SPECIAL_CLOSURES: &[(i32, u32, u32)] = &[
    (2001, 9, 11), // September 11
    (2001, 9, 12),
    (2001, 9, 13),
    (2001, 9, 14),
    (2004, 6, 11),  // President Reagan's funeral
    (2007, 1, 2),   // President Ford's funeral
    (2012, 10, 29), // Hurricane Sandy
    (2012, 10, 30),
    (2018, 12, 5), // President G. H. W. Bush's funeral
    (2025, 1, 9),  // President Carter's funeral
];

impl TradingCalendar {
    /// Whether the NYSE is open on `date`: a weekday that is not a holiday
    pub fn is_trading_day(date: NaiveDate) -> bool {
        !matches!(date.weekday(), Weekday::Sat | Weekday::Sun) && !Self::is_holiday(date)
    }

    /// Whether the NYSE is closed all day on `date` for a holiday or a
    /// one-off closure
    pub fn is_holiday(date: NaiveDate) -> bool {
        let y = date.year();
        let observed = [
            Self::new_year_observed(y),
            Some(nth_weekday(y, 1, Weekday::Mon, 3)), // Martin Luther King Jr. Day
            Some(nth_weekday(y, 2, Weekday::Mon, 3)), // Washington's Birthday
            Some(easter_sunday(y) - Duration::days(2)), // Good Friday
            Some(last_weekday(y, 5, Weekday::Mon)),   // Memorial Day
            (y >= 2022).then(|| observed_date(ymd(y, 6, 19))), // Juneteenth
            Some(observed_date(ymd(y, 7, 4))),        // Independence Day
            Some(nth_weekday(y, 9, Weekday::Mon, 1)), // Labor Day
            Some(Self::thanksgiving(y)),
            Some(observed_date(ymd(y, 12, 25))), // Christmas
        ];
        observed.contains(&Some(date))
            || SPECIAL_CLOSURES
                .binary_search(&(y, date.month(), date.day()))
                .is_ok()
    }

    /// Whether `date` is a trading day on which the NYSE closes at 13:00 ET:
    /// the day after Thanksgiving, and July 3 and December 24 when they are
    /// trading days
    pub fn is_early_close(date: NaiveDate) -> bool {
        let y = date.year();
        Self::is_trading_day(date)
            && (date == Self::thanksgiving(y) + Duration::days(1)
                || date == ymd(y, 7, 3)
                || date == ymd(y, 12, 24))
    }

    /// The regular-session close on `date`, in ET: 13:00 on an early-close
    /// day, otherwise 16:00. Says nothing about whether `date` trades.
    pub fn session_close(date: NaiveDate) -> NaiveTime {
        if Self::is_early_close(date) {
            MarketTime::EARLY_CLOSE.to_naive_time()
        } else {
            MarketTime::MARKET_CLOSE.to_naive_time()
        }
    }

    /// Whether `time` falls in the regular session: from 09:30 ET to the
    /// day's close (16:00, or 13:00 on an early close), on a trading day
    pub fn in_regular_session(time: DateTime<Utc>) -> bool {
        let et = time.with_timezone(&EASTERN);
        let date = et.date_naive();
        Self::is_trading_day(date)
            && et.time() >= MarketTime::MARKET_OPEN.to_naive_time()
            && et.time() < Self::session_close(date)
    }

    /// The instant of a trade scheduled at `time` ET on `date`. A time after
    /// an early close moves back to the close, where the as-of lookup reads
    /// the session's last bars; on a regular day `time` is kept.
    pub fn trade_time(date: NaiveDate, time: NaiveTime) -> DateTime<Utc> {
        eastern_to_utc(date, time.min(Self::session_close(date)))
    }

    fn new_year_observed(year: i32) -> Option<NaiveDate> {
        let day = ymd(year, 1, 1);
        match day.weekday() {
            Weekday::Sat => None,
            Weekday::Sun => Some(day + Duration::days(1)),
            _ => Some(day),
        }
    }

    fn thanksgiving(year: i32) -> NaiveDate {
        nth_weekday(year, 11, Weekday::Thu, 4)
    }

    /// Get next trading day
    pub fn next_trading_day(date: NaiveDate) -> NaiveDate {
        let mut next = date + chrono::Duration::days(1);
        while !Self::is_trading_day(next) {
            next += chrono::Duration::days(1);
        }
        next
    }

    /// Get previous trading day
    pub fn previous_trading_day(date: NaiveDate) -> NaiveDate {
        let mut prev = date - chrono::Duration::days(1);
        while !Self::is_trading_day(prev) {
            prev -= chrono::Duration::days(1);
        }
        prev
    }

    /// Iterate over trading days in range (inclusive)
    pub fn trading_days_between(
        start: NaiveDate,
        end: NaiveDate,
    ) -> impl Iterator<Item = NaiveDate> {
        let mut current = start;
        std::iter::from_fn(move || {
            while current <= end && !Self::is_trading_day(current) {
                current += chrono::Duration::days(1);
            }
            if current <= end {
                let result = current;
                current += chrono::Duration::days(1);
                Some(result)
            } else {
                None
            }
        })
    }

    /// Get N trading days before a date
    ///
    /// Example: n_trading_days_before(2024-12-03, 6)
    ///          -> 2024-11-22 (skipping weekends and Thanksgiving)
    pub fn n_trading_days_before(date: NaiveDate, n: usize) -> NaiveDate {
        let mut result = date;
        let mut count = 0;
        while count < n {
            result = Self::previous_trading_day(result);
            count += 1;
        }
        result
    }

    /// Get N trading days after a date
    ///
    /// Example: n_trading_days_after(2025-01-10, 5)
    ///          -> 2025-01-17 (skipping weekends)
    pub fn n_trading_days_after(date: NaiveDate, n: usize) -> NaiveDate {
        let mut result = date;
        let mut count = 0;
        while count < n {
            result = Self::next_trading_day(result);
            count += 1;
        }
        result
    }

    /// Count trading days between two dates (exclusive of start, inclusive of end)
    pub fn trading_days_count(start: NaiveDate, end: NaiveDate) -> usize {
        if end <= start {
            0
        } else {
            Self::trading_days_between(start + Duration::days(1), end).count()
        }
    }
}

fn ymd(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid calendar date")
}

/// A fixed-date holiday moved off the weekend: Saturday to the Friday
/// before, Sunday to the Monday after
fn observed_date(day: NaiveDate) -> NaiveDate {
    match day.weekday() {
        Weekday::Sat => day - Duration::days(1),
        Weekday::Sun => day + Duration::days(1),
        _ => day,
    }
}

/// The `n`th `weekday` of `month` (n starts at 1)
fn nth_weekday(year: i32, month: u32, weekday: Weekday, n: u32) -> NaiveDate {
    NaiveDate::from_weekday_of_month_opt(year, month, weekday, n as u8)
        .expect("month has that weekday")
}

/// The last `weekday` of `month`
fn last_weekday(year: i32, month: u32, weekday: Weekday) -> NaiveDate {
    let first_of_next = if month == 12 {
        ymd(year + 1, 1, 1)
    } else {
        ymd(year, month + 1, 1)
    };
    let mut day = first_of_next - Duration::days(1);
    while day.weekday() != weekday {
        day -= Duration::days(1);
    }
    day
}

/// Western Easter Sunday (the anonymous Gregorian algorithm)
fn easter_sunday(year: i32) -> NaiveDate {
    let a = year % 19;
    let b = year / 100;
    let c = year % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = (h + l - 7 * m + 114) % 31 + 1;
    ymd(year, month as u32, day as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_trading_day_weekday() {
        // Monday, June 2, 2025
        let monday = NaiveDate::from_ymd_opt(2025, 6, 2).unwrap();
        assert!(TradingCalendar::is_trading_day(monday));
    }

    #[test]
    fn test_is_trading_day_saturday() {
        // Saturday, June 7, 2025
        let saturday = NaiveDate::from_ymd_opt(2025, 6, 7).unwrap();
        assert!(!TradingCalendar::is_trading_day(saturday));
    }

    #[test]
    fn test_is_trading_day_sunday() {
        // Sunday, June 8, 2025
        let sunday = NaiveDate::from_ymd_opt(2025, 6, 8).unwrap();
        assert!(!TradingCalendar::is_trading_day(sunday));
    }

    #[test]
    fn test_next_trading_day_weekday() {
        // Monday -> Tuesday
        let monday = NaiveDate::from_ymd_opt(2025, 6, 2).unwrap();
        let next = TradingCalendar::next_trading_day(monday);
        assert_eq!(next, NaiveDate::from_ymd_opt(2025, 6, 3).unwrap());
    }

    #[test]
    fn test_next_trading_day_friday() {
        // Friday -> Monday (skip weekend)
        let friday = NaiveDate::from_ymd_opt(2025, 6, 6).unwrap();
        let next = TradingCalendar::next_trading_day(friday);
        assert_eq!(next, NaiveDate::from_ymd_opt(2025, 6, 9).unwrap());
    }

    #[test]
    fn test_next_trading_day_saturday() {
        // Saturday -> Monday
        let saturday = NaiveDate::from_ymd_opt(2025, 6, 7).unwrap();
        let next = TradingCalendar::next_trading_day(saturday);
        assert_eq!(next, NaiveDate::from_ymd_opt(2025, 6, 9).unwrap());
    }

    #[test]
    fn test_previous_trading_day_weekday() {
        // Tuesday -> Monday
        let tuesday = NaiveDate::from_ymd_opt(2025, 6, 3).unwrap();
        let prev = TradingCalendar::previous_trading_day(tuesday);
        assert_eq!(prev, NaiveDate::from_ymd_opt(2025, 6, 2).unwrap());
    }

    #[test]
    fn test_previous_trading_day_monday() {
        // Monday -> Friday (skip weekend)
        let monday = NaiveDate::from_ymd_opt(2025, 6, 9).unwrap();
        let prev = TradingCalendar::previous_trading_day(monday);
        assert_eq!(prev, NaiveDate::from_ymd_opt(2025, 6, 6).unwrap());
    }

    #[test]
    fn test_previous_trading_day_sunday() {
        // Sunday -> Friday
        let sunday = NaiveDate::from_ymd_opt(2025, 6, 8).unwrap();
        let prev = TradingCalendar::previous_trading_day(sunday);
        assert_eq!(prev, NaiveDate::from_ymd_opt(2025, 6, 6).unwrap());
    }

    #[test]
    fn test_trading_days_between_same_week() {
        let start = NaiveDate::from_ymd_opt(2025, 6, 2).unwrap(); // Monday
        let end = NaiveDate::from_ymd_opt(2025, 6, 6).unwrap(); // Friday

        let days: Vec<_> = TradingCalendar::trading_days_between(start, end).collect();
        assert_eq!(days.len(), 5); // Mon, Tue, Wed, Thu, Fri
    }

    #[test]
    fn test_trading_days_between_with_weekend() {
        let start = NaiveDate::from_ymd_opt(2025, 6, 6).unwrap(); // Friday
        let end = NaiveDate::from_ymd_opt(2025, 6, 10).unwrap(); // Tuesday

        let days: Vec<_> = TradingCalendar::trading_days_between(start, end).collect();
        assert_eq!(days.len(), 3); // Fri, Mon, Tue (skip Sat, Sun)

        assert_eq!(days[0], NaiveDate::from_ymd_opt(2025, 6, 6).unwrap());
        assert_eq!(days[1], NaiveDate::from_ymd_opt(2025, 6, 9).unwrap());
        assert_eq!(days[2], NaiveDate::from_ymd_opt(2025, 6, 10).unwrap());
    }

    #[test]
    fn test_trading_days_between_starting_on_weekend() {
        let start = NaiveDate::from_ymd_opt(2025, 6, 7).unwrap(); // Saturday
        let end = NaiveDate::from_ymd_opt(2025, 6, 10).unwrap(); // Tuesday

        let days: Vec<_> = TradingCalendar::trading_days_between(start, end).collect();
        assert_eq!(days.len(), 2); // Mon, Tue (skip Sat, Sun)
    }

    #[test]
    fn test_trading_days_between_single_day() {
        let date = NaiveDate::from_ymd_opt(2025, 6, 2).unwrap(); // Monday

        let days: Vec<_> = TradingCalendar::trading_days_between(date, date).collect();
        assert_eq!(days.len(), 1);
        assert_eq!(days[0], date);
    }

    #[test]
    fn test_trading_days_between_weekend_only() {
        let start = NaiveDate::from_ymd_opt(2025, 6, 7).unwrap(); // Saturday
        let end = NaiveDate::from_ymd_opt(2025, 6, 8).unwrap(); // Sunday

        let days: Vec<_> = TradingCalendar::trading_days_between(start, end).collect();
        assert_eq!(days.len(), 0); // No trading days on weekend
    }

    #[test]
    fn test_n_trading_days_after_same_week() {
        // Monday + 4 days = Friday
        let monday = NaiveDate::from_ymd_opt(2025, 6, 2).unwrap();
        let result = TradingCalendar::n_trading_days_after(monday, 4);
        assert_eq!(result, NaiveDate::from_ymd_opt(2025, 6, 6).unwrap());
    }

    #[test]
    fn test_n_trading_days_after_with_weekend() {
        // Friday + 3 days = Wednesday (skip weekend)
        let friday = NaiveDate::from_ymd_opt(2025, 6, 6).unwrap();
        let result = TradingCalendar::n_trading_days_after(friday, 3);
        assert_eq!(result, NaiveDate::from_ymd_opt(2025, 6, 11).unwrap());
    }

    #[test]
    fn test_n_trading_days_before_with_weekend() {
        // Monday 2025-03-31 - 5 trading days = Monday 2025-03-24 (skip weekend)
        let monday = NaiveDate::from_ymd_opt(2025, 3, 31).unwrap();
        let result = TradingCalendar::n_trading_days_before(monday, 5);

        // Expected: Mon 3/24 (5 days before Mon 3/31, skipping Sat/Sun 3/29-30)
        let expected = NaiveDate::from_ymd_opt(2025, 3, 24).unwrap();
        assert_eq!(result, expected);

        // Verify it's not Saturday
        assert_ne!(result.weekday(), Weekday::Sat);
        assert_ne!(result.weekday(), Weekday::Sun);

        // Verify result is a Monday
        assert_eq!(result.weekday(), Weekday::Mon);
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn trading_calendar_skips_nyse_holidays() {
        // GS reported 2024-01-16, after MLK Day; FRO 2024-11-27, before Thanksgiving
        assert_eq!(
            TradingCalendar::previous_trading_day(d(2024, 1, 16)),
            d(2024, 1, 12)
        );
        assert_eq!(
            TradingCalendar::next_trading_day(d(2024, 11, 27)),
            d(2024, 11, 29)
        );
        assert_eq!(
            TradingCalendar::n_trading_days_before(d(2024, 12, 3), 6),
            d(2024, 11, 22)
        );
    }

    /// The NYSE's published closures for 2024-2028, and nothing else
    /// (nyse.com/markets/hours-calendars; 2021-2025 also match the trading
    /// days in the Polygon minute files)
    #[test]
    fn holidays_match_the_nyse_calendar() {
        let published = [
            d(2024, 1, 1),
            d(2024, 1, 15),
            d(2024, 2, 19),
            d(2024, 3, 29),
            d(2024, 5, 27),
            d(2024, 6, 19),
            d(2024, 7, 4),
            d(2024, 9, 2),
            d(2024, 11, 28),
            d(2024, 12, 25),
            d(2025, 1, 1),
            d(2025, 1, 9),
            d(2025, 1, 20),
            d(2025, 2, 17),
            d(2025, 4, 18),
            d(2025, 5, 26),
            d(2025, 6, 19),
            d(2025, 7, 4),
            d(2025, 9, 1),
            d(2025, 11, 27),
            d(2025, 12, 25),
            d(2026, 1, 1),
            d(2026, 1, 19),
            d(2026, 2, 16),
            d(2026, 4, 3),
            d(2026, 5, 25),
            d(2026, 6, 19),
            d(2026, 7, 3),
            d(2026, 9, 7),
            d(2026, 11, 26),
            d(2026, 12, 25),
            d(2027, 1, 1),
            d(2027, 1, 18),
            d(2027, 2, 15),
            d(2027, 3, 26),
            d(2027, 5, 31),
            d(2027, 6, 18),
            d(2027, 7, 5),
            d(2027, 9, 6),
            d(2027, 11, 25),
            d(2027, 12, 24),
            d(2028, 1, 17),
            d(2028, 2, 21),
            d(2028, 4, 14),
            d(2028, 5, 29),
            d(2028, 6, 19),
            d(2028, 7, 4),
            d(2028, 9, 4),
            d(2028, 11, 23),
            d(2028, 12, 25),
        ];
        let computed: Vec<NaiveDate> = d(2024, 1, 1)
            .iter_days()
            .take_while(|day| *day <= d(2028, 12, 31))
            .filter(|day| TradingCalendar::is_holiday(*day))
            .collect();
        assert_eq!(computed, published);
    }

    #[test]
    fn saturday_new_year_is_not_observed() {
        // 2022-01-01 and 2028-01-01 are Saturdays: the Friday before trades
        assert!(TradingCalendar::is_trading_day(d(2021, 12, 31)));
        assert!(TradingCalendar::is_trading_day(d(2027, 12, 31)));
        // 2023-01-01 is a Sunday: observed Monday
        assert!(!TradingCalendar::is_trading_day(d(2023, 1, 2)));
    }

    #[test]
    fn early_closes_match_the_nyse_calendar() {
        let published = [
            d(2024, 7, 3),
            d(2024, 11, 29),
            d(2024, 12, 24),
            d(2025, 7, 3),
            d(2025, 11, 28),
            d(2025, 12, 24),
            d(2026, 11, 27),
            d(2026, 12, 24),
            d(2027, 11, 26),
            d(2028, 7, 3),
            d(2028, 11, 24),
        ];
        let computed: Vec<NaiveDate> = d(2024, 1, 1)
            .iter_days()
            .take_while(|day| *day <= d(2028, 12, 31))
            .filter(|day| TradingCalendar::is_early_close(*day))
            .collect();
        assert_eq!(computed, published);
    }

    #[test]
    fn trade_time_moves_back_to_an_early_close() {
        let t = |h, m| NaiveTime::from_hms_opt(h, m, 0).unwrap();
        // FRO's exit on Friday 2024-11-29: 15:55 ET becomes the 13:00 ET close
        assert_eq!(
            TradingCalendar::trade_time(d(2024, 11, 29), t(15, 55)),
            eastern_to_utc(d(2024, 11, 29), t(13, 0))
        );
        // Earlier times and regular days are untouched
        assert_eq!(
            TradingCalendar::trade_time(d(2024, 11, 29), t(10, 0)),
            eastern_to_utc(d(2024, 11, 29), t(10, 0))
        );
        assert_eq!(
            TradingCalendar::trade_time(d(2024, 12, 2), t(15, 55)),
            eastern_to_utc(d(2024, 12, 2), t(15, 55))
        );
    }

    #[test]
    fn trading_days_count_is_half_open_start_exclusive_end_inclusive() {
        // Same day (Mon -> Mon) and reversed ranges yield 0
        assert_eq!(
            TradingCalendar::trading_days_count(d(2025, 8, 4), d(2025, 8, 4)),
            0
        );
        assert_eq!(
            TradingCalendar::trading_days_count(d(2025, 8, 6), d(2025, 8, 4)),
            0
        );
        // Mon -> Tue = 1
        assert_eq!(
            TradingCalendar::trading_days_count(d(2025, 8, 4), d(2025, 8, 5)),
            1
        );
        // Mon -> Fri = 4 (Tue, Wed, Thu, Fri)
        assert_eq!(
            TradingCalendar::trading_days_count(d(2025, 8, 4), d(2025, 8, 8)),
            4
        );
        // Fri -> Mon = 1 (skips Sat/Sun)
        assert_eq!(
            TradingCalendar::trading_days_count(d(2025, 8, 8), d(2025, 8, 11)),
            1
        );
        // Thu before Good Friday (2025-04-18) -> Mon (2025-04-21) = 1
        assert_eq!(
            TradingCalendar::trading_days_count(d(2025, 4, 17), d(2025, 4, 21)),
            1
        );
        // Wed before Thanksgiving (2024-11-28) -> Fri (2024-11-29) = 1
        assert_eq!(
            TradingCalendar::trading_days_count(d(2024, 11, 27), d(2024, 11, 29)),
            1
        );
    }
}
