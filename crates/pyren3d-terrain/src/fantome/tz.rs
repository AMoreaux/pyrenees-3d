//! Europe/Paris civil time without a time-zone database.
//!
//! Paris is CET (UTC+1) in winter and CEST (UTC+2) in summer. Under the EU
//! rule (directive 2000/84/EC), summer time runs from the last Sunday of March
//! at 01:00 UTC to the last Sunday of October at 01:00 UTC. All arithmetic is
//! integer civil-date arithmetic (H. Hinnant's `days_from_civil` /
//! `civil_from_days`, shared with [`crate::sun`]).
//!
//! Wording follows the app's French typography: « 11 déc. 2026 »,
//! « 1er juil. 2027 », « 9 h 30 ». The spaces are plain spaces, as in the
//! ghost description of the spec (« Départ : 11 déc. 2026, 9 h 30 »).

use crate::sun::{civil_from_days, days_from_civil};
use std::fmt::Write as _;

const DAY_S: i64 = 86_400;
const HOUR_S: i64 = 3_600;

const MONTHS: [&str; 12] = [
    "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
    "déc.",
];

/// A Europe/Paris wall-clock reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Civil {
    pub y: i32,
    pub mo: u32,
    pub d: u32,
    pub h: u32,
    pub mi: u32,
    pub s: u32,
}

/// Day number (since 1970-01-01) of the last Sunday of a 31-day month.
fn last_sunday(year: i32, month: u32) -> i64 {
    let last = days_from_civil(year, month, 31);
    // 1970-01-01 was a Thursday: (days + 4) mod 7 is 0 on Sundays.
    last - (last + 4).rem_euclid(7)
}

/// Start of summer time of `year` (last Sunday of March, 01:00 UTC), unix s.
pub fn summer_start_utc(year: i32) -> i64 {
    last_sunday(year, 3) * DAY_S + HOUR_S
}

/// End of summer time of `year` (last Sunday of October, 01:00 UTC), unix s.
pub fn summer_end_utc(year: i32) -> i64 {
    last_sunday(year, 10) * DAY_S + HOUR_S
}

/// UTC offset of Europe/Paris at an instant, in seconds: 3 600 or 7 200.
pub fn paris_offset_s(unix_s: i64) -> i64 {
    let (year, _, _) = civil_from_days(unix_s.div_euclid(DAY_S));
    if unix_s >= summer_start_utc(year) && unix_s < summer_end_utc(year) {
        2 * HOUR_S
    } else {
        HOUR_S
    }
}

/// Paris wall time to unix seconds.
///
/// * Spring gap (02:00–02:59 on the last Sunday of March does not exist): the
///   reading is taken with the offset in effect just before the change
///   (standard time, UTC+1), so 02:30 gives 01:30 UTC, i.e. 03:30 CEST.
/// * Autumn overlap (02:00–02:59 on the last Sunday of October happens twice):
///   the first occurrence, still in summer time (UTC+2), is returned.
pub fn paris_to_utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
    let local = days_from_civil(y, mo, d) * DAY_S + i64::from(h) * HOUR_S + i64::from(mi) * 60;
    let summer = local - 2 * HOUR_S;
    if paris_offset_s(summer) == 2 * HOUR_S {
        summer
    } else {
        local - HOUR_S
    }
}

/// Europe/Paris wall clock of an instant.
pub fn paris_civil(unix_s: i64) -> Civil {
    civil(unix_s + paris_offset_s(unix_s))
}

fn civil(s: i64) -> Civil {
    let (y, mo, d) = civil_from_days(s.div_euclid(DAY_S));
    let sod = s.rem_euclid(DAY_S);
    Civil {
        y,
        mo,
        d,
        h: (sod / HOUR_S) as u32,
        mi: (sod % HOUR_S / 60) as u32,
        s: (sod % 60) as u32,
    }
}

/// Appends `2026-12-11T08:30:00Z` (UTC, to the second, GPX 1.1 `xsd:dateTime`).
pub fn push_iso_utc(out: &mut String, unix_s: i64) {
    let c = civil(unix_s);
    let _ = write!(
        out,
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        c.y, c.mo, c.d, c.h, c.mi, c.s
    );
}

/// `2026-12-11T08:30:00Z`.
pub fn iso_utc(unix_s: i64) -> String {
    let mut out = String::with_capacity(20);
    push_iso_utc(&mut out, unix_s);
    out
}

/// Paris date « 11 déc. 2026 », « 1er juil. 2027 ».
pub fn date_fr(unix_s: i64) -> String {
    let c = paris_civil(unix_s);
    let month = MONTHS[(c.mo as usize).clamp(1, 12) - 1];
    if c.d == 1 {
        format!("1er {month} {}", c.y)
    } else {
        format!("{} {month} {}", c.d, c.y)
    }
}

/// Paris time « 9 h 30 », « 14 h 05 », « 10 h 00 »: the minutes are always
/// written on two digits, even when they are zero, so the departure reads the
/// same way at every minute.
pub fn time_fr(unix_s: i64) -> String {
    let c = paris_civil(unix_s);
    format!("{} h {:02}", c.h, c.mi)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day_of(unix_s: i64) -> (i32, u32, u32) {
        civil_from_days(unix_s.div_euclid(DAY_S))
    }

    #[test]
    fn winter_and_summer_departures() {
        assert_eq!(
            iso_utc(paris_to_utc(2026, 12, 11, 9, 30)),
            "2026-12-11T08:30:00Z"
        );
        assert_eq!(
            iso_utc(paris_to_utc(2027, 7, 1, 9, 30)),
            "2027-07-01T07:30:00Z"
        );
        assert_eq!(paris_offset_s(paris_to_utc(2026, 12, 11, 9, 30)), 3_600);
        assert_eq!(paris_offset_s(paris_to_utc(2027, 7, 1, 9, 30)), 7_200);
    }

    #[test]
    fn last_sundays() {
        assert_eq!(day_of(summer_start_utc(2026)), (2026, 3, 29));
        assert_eq!(day_of(summer_end_utc(2026)), (2026, 10, 25));
        assert_eq!(day_of(summer_start_utc(2027)), (2027, 3, 28));
        assert_eq!(day_of(summer_end_utc(2027)), (2027, 10, 31));
        assert_eq!(iso_utc(summer_start_utc(2027)), "2027-03-28T01:00:00Z");
        assert_eq!(iso_utc(summer_end_utc(2027)), "2027-10-31T01:00:00Z");
    }

    #[test]
    fn spring_change_over_four_hours_of_one_second_steps() {
        let start = paris_to_utc(2027, 3, 28, 1, 0);
        assert_eq!(iso_utc(start), "2027-03-28T00:00:00Z");
        let change = summer_start_utc(2027);
        let mut previous: Option<(i64, Civil)> = None;
        for i in 0..=4 * 3_600 {
            let t = start + i;
            let c = paris_civil(t);
            if let Some((pt, pc)) = previous {
                assert_eq!(t - pt, 1);
                if t == change {
                    assert_eq!((pc.h, pc.mi, pc.s), (1, 59, 59));
                    assert_eq!((c.h, c.mi, c.s), (3, 0, 0));
                } else {
                    let pl = pc.h * 3_600 + pc.mi * 60 + pc.s;
                    let cl = c.h * 3_600 + c.mi * 60 + c.s;
                    assert_eq!(cl, pl + 1, "at {}", iso_utc(t));
                }
            }
            previous = Some((t, c));
        }
        // Paris shows 02:00 → 03:00 at 01:00:00Z (01:59:59 CET, then 03:00 CEST).
        assert_eq!(paris_civil(change - 1).h, 1);
        assert_eq!(paris_civil(change).h, 3);
        assert_eq!(iso_utc(change), "2027-03-28T01:00:00Z");
    }

    #[test]
    fn gap_and_overlap() {
        // Spring gap: 02:30 does not exist; read with standard time.
        let gap = paris_to_utc(2027, 3, 28, 2, 30);
        assert_eq!(iso_utc(gap), "2027-03-28T01:30:00Z");
        assert_eq!(
            paris_civil(gap),
            Civil {
                y: 2027,
                mo: 3,
                d: 28,
                h: 3,
                mi: 30,
                s: 0
            }
        );
        // Autumn overlap: first (summer) occurrence.
        assert_eq!(
            iso_utc(paris_to_utc(2027, 10, 31, 2, 30)),
            "2027-10-31T00:30:00Z"
        );
        assert_eq!(
            iso_utc(paris_to_utc(2027, 10, 31, 3, 0)),
            "2027-10-31T02:00:00Z"
        );
        assert_eq!(
            iso_utc(paris_to_utc(2027, 10, 31, 1, 59)),
            "2027-10-30T23:59:00Z"
        );
    }

    #[test]
    fn round_trips() {
        let mut t = paris_to_utc(2026, 1, 1, 0, 0);
        let end = paris_to_utc(2028, 1, 1, 0, 0);
        while t < end {
            let c = paris_civil(t);
            let back = paris_to_utc(c.y, c.mo, c.d, c.h, c.mi);
            let end = summer_end_utc(c.y);
            if (end..end + HOUR_S).contains(&t) {
                // Second pass of the autumn overlap: the first one is returned.
                assert_eq!(back, t - i64::from(c.s) - HOUR_S);
            } else {
                assert_eq!(back, t - i64::from(c.s));
            }
            t += 7 * 60 + 13;
        }
        for (y, mo, d, h, mi) in [
            (2026, 12, 11, 9, 30),
            (2027, 7, 1, 9, 30),
            (2027, 3, 28, 3, 0),
            (2027, 3, 28, 1, 59),
            (2027, 10, 31, 3, 0),
            (2024, 2, 29, 23, 59),
        ] {
            let c = paris_civil(paris_to_utc(y, mo, d, h, mi));
            assert_eq!((c.y, c.mo, c.d, c.h, c.mi, c.s), (y, mo, d, h, mi, 0));
        }
    }

    #[test]
    fn french_wording() {
        let t = paris_to_utc(2026, 12, 11, 9, 30);
        assert_eq!(date_fr(t), "11 déc. 2026");
        assert_eq!(time_fr(t), "9 h 30");
        let t = paris_to_utc(2027, 7, 1, 14, 5);
        assert_eq!(date_fr(t), "1er juil. 2027");
        assert_eq!(time_fr(t), "14 h 05");
        assert_eq!(time_fr(paris_to_utc(2027, 2, 2, 10, 0)), "10 h 00");
        assert_eq!(date_fr(paris_to_utc(2027, 2, 2, 10, 0)), "2 févr. 2027");
        // Late evening UTC is already the next day in Paris.
        assert_eq!(date_fr(paris_to_utc(2026, 12, 31, 23, 30)), "31 déc. 2026");
        assert_eq!(date_fr(paris_to_utc(2027, 1, 1, 0, 30)), "1er janv. 2027");
    }
}
