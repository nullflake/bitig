//! Local time without a time zone library.

pub struct Now {
    pub year: i32,
    /// From 1.
    pub month: i32,
    pub day: i32,
    /// 0 is Sunday.
    pub weekday: i32,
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
        year: t.tm_year + 1900,
        month: t.tm_mon + 1,
        day: t.tm_mday,
        weekday: t.tm_wday,
        hour: t.tm_hour,
        minute: t.tm_min,
        second: t.tm_sec,
    }
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

impl Now {
    /// Follows a pattern as Obsidian writes them: "YYYY-MM-DD", "[Week of] D MMMM".
    /// What is not understood stays as it is.
    pub fn format(&self, pattern: &str) -> String {
        let month = MONTHS[(self.month - 1).clamp(0, 11) as usize];
        let day = DAYS[self.weekday.clamp(0, 6) as usize];
        let half = (self.hour + 11) % 12 + 1;
        let mut out = String::new();
        let mut rest = pattern;
        while let Some(c) = rest.chars().next() {
            if c == '['
                && let Some(end) = rest.find(']')
            {
                out.push_str(&rest[1..end]);
                rest = &rest[end + 1..];
                continue;
            }
            let len = rest.chars().take_while(|x| *x == c).count() * c.len_utf8();
            let token = &rest[..len];
            rest = &rest[len..];
            out.push_str(&match token {
                "YYYY" => self.year.to_string(),
                "YY" => format!("{:02}", self.year % 100),
                "MMMM" => month.into(),
                "MMM" => month[..3].into(),
                "MM" => format!("{:02}", self.month),
                "M" => self.month.to_string(),
                "DD" => format!("{:02}", self.day),
                "D" => self.day.to_string(),
                "dddd" => day.into(),
                "ddd" => day[..3].into(),
                "HH" => format!("{:02}", self.hour),
                "H" => self.hour.to_string(),
                "hh" => format!("{half:02}"),
                "h" => half.to_string(),
                "mm" => format!("{:02}", self.minute),
                "m" => self.minute.to_string(),
                "ss" => format!("{:02}", self.second),
                "s" => self.second.to_string(),
                "A" => if self.hour < 12 { "AM" } else { "PM" }.into(),
                "a" => if self.hour < 12 { "am" } else { "pm" }.into(),
                other => other.into(),
            });
        }
        out
    }
}

/// For file names: "2026-12-26 11.04.43".
pub fn stamp() -> String {
    now().format("YYYY-MM-DD HH.mm.ss")
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const NOON: Now = Now {
        year: 2027,
        month: 1,
        day: 5,
        weekday: 2,
        hour: 12,
        minute: 4,
        second: 9,
    };

    #[test]
    fn patterns() {
        for (pattern, text) in [
            ("YYYY-MM-DD", "2027-01-05"),
            ("HH:mm", "12:04"),
            ("dddd, D MMMM YY", "Tuesday, 5 January 27"),
            ("ddd D MMM h:m:s a", "Tue 5 Jan 12:4:9 pm"),
            ("[Day] D", "Day 5"),
            ("ş [open", "ş [open"),
            ("", ""),
        ] {
            assert_eq!(NOON.format(pattern), text);
        }
        let night = Now { hour: 0, ..NOON };
        assert_eq!(night.format("hh A"), "12 AM");
        assert_eq!(stamp().len(), 19);
    }
}
