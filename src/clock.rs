//! Local time without a time zone library.

use crate::rules::{self, Day};

pub struct Now {
    pub day: Day,
    pub hour: i32,
    pub minute: i32,
    pub second: i32,
}

pub fn now() -> Now {
    // SAFETY: both calls only write to the values passed in.
    let t = unsafe {
        let mut t: libc::tm = std::mem::zeroed();
        let seconds = libc::time(std::ptr::null_mut());
        libc::localtime_r(&raw const seconds, &raw mut t);
        t
    };
    Now {
        day: rules::day(
            i64::from(t.tm_year) + 1900,
            i64::from(t.tm_mon) + 1,
            i64::from(t.tm_mday),
        ),
        hour: t.tm_hour,
        minute: t.tm_min,
        second: t.tm_sec,
    }
}

pub fn today() -> Day {
    now().day
}

/// For file names: "2026-12-26 11.04".
pub fn stamp() -> String {
    let n = now();
    format!("{} {:02}.{:02}", rules::iso(n.day), n.hour, n.minute)
}

/// "2026-12-26 11.04.43"
pub fn full_stamp() -> String {
    format!("{}.{:02}", stamp(), now().second)
}
