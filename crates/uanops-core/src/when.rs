//! Days and weeks, counted from 1 January 1970.

/// Year, month and day. https://howardhinnant.github.io/date_algorithms.html#civil_from_days
pub fn civil(day: u64) -> (u64, u64, u64) {
    let z = day + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    (yoe + era * 400 + (m <= 2) as u64, m, d)
}

/// The day it is somewhere that many milliseconds ahead of UTC.
pub fn day(ms: u64, offset_ms: i64) -> u64 {
    ms.saturating_add_signed(offset_ms) / 86_400_000
}
/// 0 is Monday.
pub fn weekday(day: u64) -> u64 {
    (day + 3) % 7
}

/// How much falls in each of the last weeks, by the Monday it begins with; the current one is last.
pub fn weekly(all: impl IntoIterator<Item = (u64, u32)>, now: u64, weeks: usize) -> Vec<(u64, u32)> {
    let last = now.saturating_sub(weekday(now));
    let mut out: Vec<(u64, u32)> = (0..weeks as u64).rev().map(|w| (last.saturating_sub(7 * w), 0)).collect();
    for (day, n) in all {
        if let Some(w) = out.iter_mut().rev().find(|w| w.0 <= day).filter(|w| day < w.0 + 7) {
            w.1 += n;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_weeks() {
        // Thursday 24 December 2026, in UTC and an hour before midnight's other side.
        let ms = 1_798_070_400_000;
        assert_eq!(civil(day(ms, 0)), (2026, 12, 24));
        assert_eq!(civil(day(ms, -5 * 3_600_000)), (2026, 12, 23));
        assert_eq!((weekday(day(ms, 0)), civil(0), weekday(0)), (3, (1970, 1, 1), 3));
        assert_eq!(civil(19_782), (2024, 2, 29));
        let now = day(ms, 0);
        let w = weekly([(now, 1), (now - 3, 2), (now - 4, 4), (now - 10, 8), (now - 11, 16), (now + 9, 32)], now, 2);
        assert_eq!(w, [(now - 10, 12), (now - 3, 3)]);
    }
}
