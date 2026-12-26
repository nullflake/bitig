//! Rules that touch neither disk nor screen: dates, tasks and file names.

/// Days since 1970-01-01 in the local calendar.
pub type Day = i64;

const DAY_NAMES: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const MONTH_NAMES: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

pub fn day(year: i64, month: i64, day: i64) -> Day {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

pub fn date(day: Day) -> (i64, i64, i64) {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        yoe + era * 400 + i64::from(month <= 2),
        month,
        doy - (153 * mp + 2) / 5 + 1,
    )
}

pub fn iso(day: Day) -> String {
    let (y, m, d) = date(day);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Rejects days that do not exist, such as 2026-02-31.
pub fn parse_iso(s: &str) -> Option<Day> {
    let b = s.as_bytes();
    let shape = b.len() == 10
        && b.iter().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                *c == b'-'
            } else {
                c.is_ascii_digit()
            }
        });
    if !shape {
        return None;
    }
    valid_day(
        s[..4].parse().ok()?,
        s[5..7].parse().ok()?,
        s[8..].parse().ok()?,
    )
}

fn valid_day(y: i64, m: i64, d: i64) -> Option<Day> {
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let n = day(y, m, d);
    (date(n) == (y, m, d)).then_some(n)
}

/// 0 is Sunday.
fn weekday(day: Day) -> i64 {
    (day + 4).rem_euclid(7)
}

/// Lower case without Turkish accents.
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(|c| {
            let plain = match c {
                'ı' | 'İ' | 'î' | 'Î' => 'i',
                'ş' | 'Ş' => 's',
                'ğ' | 'Ğ' => 'g',
                'ü' | 'Ü' | 'û' | 'Û' => 'u',
                'ö' | 'Ö' => 'o',
                'ç' | 'Ç' => 'c',
                'â' | 'Â' => 'a',
                c => c,
            };
            plain.to_lowercase()
        })
        .collect()
}

fn weekday_named(word: &str) -> Option<i64> {
    const TURKISH: [&str; 7] = [
        "pazar",
        "pazartesi",
        "sali",
        "carsamba",
        "persembe",
        "cuma",
        "cumartesi",
    ];
    let at = TURKISH
        .iter()
        .position(|n| *n == word)
        .or_else(|| DAY_NAMES.iter().position(|n| n.eq_ignore_ascii_case(word)))?;
    Some(at as i64)
}

fn month_named(word: &str) -> Option<i64> {
    const TURKISH: [&str; 12] = [
        "ocak", "subat", "mart", "nisan", "mayis", "haziran", "temmuz", "agustos", "eylul", "ekim",
        "kasim", "aralik",
    ];
    const ENGLISH: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    let at = TURKISH
        .iter()
        .position(|n| *n == word)
        .or_else(|| ENGLISH.iter().position(|n| *n == word))
        .or_else(|| {
            MONTH_NAMES
                .iter()
                .position(|n| n.eq_ignore_ascii_case(word))
        })?;
    Some(at as i64 + 1)
}

fn number(word: &str, digits: usize) -> Option<i64> {
    let plain =
        !word.is_empty() && word.len() <= digits && word.bytes().all(|c| c.is_ascii_digit());
    if plain { word.parse().ok() } else { None }
}

/// Splits "pay the bill tomorrow" into the task and its day. The date comes
/// last, in English or Turkish, and never makes up the whole text.
pub fn parse_task(input: &str, today: Day) -> (String, Option<Day>) {
    let words: Vec<&str> = input.split_whitespace().collect();
    let f: Vec<String> = words.iter().map(|w| fold(w)).collect();
    let f: Vec<&str> = f.iter().map(String::as_str).collect();
    let cut = |k: usize, day: Day| (words[..words.len() - k].join(" "), Some(day));
    if let [_, .., n, "gun", "sonra"] = f[..]
        && let Some(n) = number(n, 3)
    {
        return cut(3, today + n);
    }
    if let [_, .., "in", n, "day" | "days"] = f[..]
        && let Some(n) = number(n, 3)
    {
        return cut(3, today + n);
    }
    if let [_, .., "next", "week"] = f[..] {
        return cut(2, today + 7);
    }
    if let [_, .., a, b] = f[..]
        && words.len() > 2
    {
        // "5 jan" and "jan 5"
        let pair = match (number(a, 2), month_named(b), month_named(a), number(b, 2)) {
            (Some(d), Some(m), _, _) | (_, _, Some(m), Some(d)) => Some((d, m)),
            _ => None,
        };
        if let Some((d, m)) = pair {
            let year = date(today).0;
            let next = [year, year + 1]
                .into_iter()
                .filter_map(|y| valid_day(y, m, d))
                .find(|n| *n >= today);
            if let Some(n) = next {
                return cut(2, n);
            }
        }
    }
    if let [_, .., w] = f[..] {
        let found = match w {
            "bugun" | "today" => Some(today),
            "yarin" | "tomorrow" => Some(today + 1),
            "haftaya" => Some(today + 7),
            _ => parse_iso(w).or_else(|| {
                let ahead = (weekday_named(w)? - weekday(today)).rem_euclid(7);
                Some(today + if ahead == 0 { 7 } else { ahead })
            }),
        };
        if let Some(n) = found {
            return cut(1, n);
        }
    }
    (words.join(" "), None)
}

pub fn day_label(day: Day, today: Day) -> String {
    match day - today {
        -1 => "yesterday".into(),
        n if n < 0 => format!("{}d ago", -n),
        0 => "today".into(),
        1 => "tomorrow".into(),
        n if n < 7 => DAY_NAMES[weekday(day) as usize].into(),
        n => {
            let (y, m, d) = date(day);
            let month = MONTH_NAMES[m as usize - 1];
            if n > 300 {
                format!("{d} {month} {y}")
            } else {
                format!("{d} {month}")
            }
        }
    }
}

pub fn ago(seconds: i64) -> String {
    match seconds.max(0) / 60 {
        0 => "now".into(),
        m if m < 60 => format!("{m}m"),
        m if m < 1440 => format!("{}h", m / 60),
        m => format!("{}d", m / 1440),
    }
}

/// The rest of a line that starts with "+". Numbers such as "+90 555" are not tasks.
fn after_plus(line: &str) -> Option<&str> {
    let rest = line.trim().strip_prefix('+')?;
    (!rest.starts_with(|c: char| c.is_ascii_digit())).then(|| rest.trim())
}

/// A line that holds one picture. Below a task it belongs to that task.
fn is_embed(line: &str) -> bool {
    line.trim()
        .strip_prefix("![[")
        .and_then(|l| l.strip_suffix("]]"))
        .is_some_and(|name| !name.is_empty() && !name.contains(']'))
}

/// True as soon as "+" is typed.
pub fn is_task(text: &str) -> bool {
    let mut any = false;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        if after_plus(line).is_some() {
            any = true;
        } else if !(any && is_embed(line)) {
            return false;
        }
    }
    any
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Task {
    pub title: String,
    pub day: Option<Day>,
    pub body: String,
    pub done: bool,
}

/// The tasks in the text, or None when it is a note.
pub fn tasks(text: &str, today: Day) -> Option<Vec<Task>> {
    let mut out: Vec<Task> = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        match (after_plus(line), out.last_mut()) {
            (Some(""), _) => {}
            (Some(rest), _) => {
                let (title, day) = parse_task(rest, today);
                out.push(Task {
                    title,
                    day,
                    ..Task::default()
                });
            }
            (None, Some(task)) if is_embed(line) => {
                task.body.push_str(line.trim());
                task.body.push('\n');
            }
            _ => return None,
        }
    }
    (!out.is_empty()).then_some(out)
}

pub fn shorten(s: &str, limit: usize) -> &str {
    s.char_indices().nth(limit).map_or(s, |(at, _)| &s[..at])
}

/// A file name from the first line that has one, without the characters that
/// break links in Obsidian. `stamp` names notes that hold only a picture.
pub fn note_name(text: &str, stamp: &str) -> String {
    for line in text.lines() {
        let clean = without_embeds(line).replace(
            |c: char| c.is_control() || "\\/:*?\"<>|#^[]".contains(c),
            " ",
        );
        let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
        let clean = clean.trim_start_matches(['.', ' ']);
        if !clean.is_empty() {
            return shorten(clean, 60).trim().into();
        }
    }
    if text.contains("![[") {
        format!("Screenshot {stamp}")
    } else {
        "Note".into()
    }
}

fn without_embeds(line: &str) -> String {
    let (mut out, mut rest) = (String::new(), line);
    while let Some(start) = rest.find("![[") {
        let Some(end) = rest[start..].find("]]") else {
            break;
        };
        out.push_str(&rest[..start]);
        out.push(' ');
        rest = &rest[start + end + 2..];
    }
    out + rest
}

// Task files
//
// Each task is a file named after it. The properties at the top hold
// "done: true/false" and, if there is one, "due: 2026-12-27"; the rest is the
// description. A task that does not fit in a file name ("call at 10:30") is
// written out in full on the first line of the description.

/// The property lines and the text below them.
fn split(raw: &str) -> (&str, &str) {
    let is_fence = |line: &str| line.trim_end() == "---" && line.starts_with("---");
    let mut lines = raw.split_inclusive('\n');
    let Some(first) = lines.next().filter(|l| is_fence(l) && l.ends_with('\n')) else {
        return ("", raw);
    };
    let mut at = first.len();
    for line in lines {
        if is_fence(line) {
            return (&raw[first.len()..at], &raw[at + line.len()..]);
        }
        at += line.len();
    }
    ("", raw)
}

fn join(front: &str, body: &str) -> String {
    format!("---\n{front}---\n{body}")
}

fn key<'a>(front: &'a str, name: &str) -> Option<&'a str> {
    let line = front
        .lines()
        .find_map(|l| l.strip_prefix(name)?.strip_prefix(':'))?
        .trim();
    let quoted = |q: char| line.strip_prefix(q).and_then(|l| l.strip_suffix(q));
    Some(quoted('"').or_else(|| quoted('\'')).unwrap_or(line))
}

/// None removes the line. Every other property stays as it is.
fn set_key(front: &str, name: &str, value: Option<&str>) -> String {
    let (mut out, mut found) = (String::new(), false);
    let new = value.map(|v| format!("{name}: {v}\n")).unwrap_or_default();
    for line in front.split_inclusive('\n') {
        if !found && line.strip_prefix(name).is_some_and(|l| l.starts_with(':')) {
            found = true;
            out.push_str(&new);
        } else {
            out.push_str(line);
        }
    }
    if !found {
        out.push_str(&new);
    }
    out
}

fn due(front: &str) -> Option<Day> {
    parse_iso(key(front, "due")?.get(..10)?)
}

fn is_lossy(title: &str) -> bool {
    note_name(title, "") != title
}

/// `name` is the file name without ".md".
pub fn read_task(name: &str, raw: &str) -> Task {
    let (front, body) = split(raw);
    let mut task = Task {
        title: name.into(),
        day: due(front),
        body: body.into(),
        done: key(front, "done").is_some_and(|v| v.eq_ignore_ascii_case("true")),
    };
    let (first, rest) = body.split_once('\n').unwrap_or((body, ""));
    let first = first.trim();
    let is_heading = first.trim_start_matches('#').starts_with(' ') && first.starts_with('#');
    if !first.is_empty() && !is_heading && is_lossy(first) {
        let short = note_name(first, "");
        let numbered = name
            .strip_prefix(&short)
            .and_then(|n| n.strip_prefix(' '))
            .is_some_and(|n| number(n, 9).is_some());
        if name == short || numbered {
            task.title = first.into();
            task.body = rest.into();
        }
    }
    task
}

fn heading(task: &Task) -> String {
    match task.day {
        Some(day) => format!("{} {}", task.title, iso(day)),
        None => task.title.clone(),
    }
}

/// How the box shows a task: the task and its day first, the description below.
pub fn view_task(task: &Task) -> String {
    let head = heading(task);
    if task.body.is_empty() {
        head
    } else {
        format!("{head}\n{}", task.body)
    }
}

/// Reads the text of the box back. `was` is the task that was put there: an
/// untouched first line is not interpreted again, so a task called "read
/// friday" keeps its name. `shown` is the day written in the box; it counts
/// even with words after it and gives way to a newly typed day.
pub fn parse_view(input: &str, was: &Task, shown: Option<Day>, today: Day) -> Task {
    let (first, body) = input.split_once('\n').unwrap_or((input, ""));
    let mut task = Task {
        body: body.into(),
        ..was.clone()
    };
    if first.trim() == heading(was).trim() {
        return task;
    }
    let shown_text = shown.map(iso);
    let mut kept = None;
    let words: Vec<&str> = after_plus(first)
        .unwrap_or(first)
        .split_whitespace()
        .filter(|w| {
            let hit = kept.is_none() && shown_text.as_deref() == Some(*w);
            if hit {
                kept = shown;
            }
            !hit
        })
        .collect();
    let (title, day) = parse_task(&words.join(" "), today);
    if !title.is_empty() {
        task.title = title;
        task.day = day.or(kept);
    }
    task
}

/// The file for a task. `raw` is what the disk holds; properties unknown to
/// us, and a "done" that changed there, are taken from it.
pub fn task_content(raw: &str, task: &Task) -> String {
    let mut front = split(raw).0.to_string();
    if key(&front, "done").is_none() {
        front = set_key(&front, "done", Some("false"));
    }
    if due(&front) != task.day {
        front = set_key(&front, "due", task.day.map(iso).as_deref());
    }
    let title = if is_lossy(&task.title) {
        format!("{}\n", task.title)
    } else {
        String::new()
    };
    join(&front, &(title + &task.body))
}

pub fn set_done(raw: &str, done: bool) -> String {
    let (front, body) = split(raw);
    join(
        &set_key(front, "done", Some(if done { "true" } else { "false" })),
        body,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> Day {
        day(2026, 12, 26) // Saturday
    }

    fn check(input: &str, title: &str, due: Option<&str>) {
        check_on(input, title, due, now());
    }

    fn check_on(input: &str, title: &str, due: Option<&str>, today: Day) {
        let (t, d) = parse_task(input, today);
        assert_eq!((t.as_str(), d.map(iso).as_deref()), (title, due), "{input}");
    }

    #[test]
    fn calendar() {
        assert_eq!(day(1970, 1, 1), 0);
        for n in -200_000..200_000 {
            let (y, m, d) = date(n);
            assert_eq!(day(y, m, d), n);
        }
        assert_eq!(parse_iso("2026-02-31"), None);
        assert_eq!(
            parse_iso("2028-02-29").map(iso).as_deref(),
            Some("2028-02-29")
        );
        for bad in [
            "2026-13-01",
            "2026-00-10",
            "2026-1-011",
            "26-01-01",
            "2026/01/01",
            "ğ026-01-0",
        ] {
            assert_eq!(parse_iso(bad), None, "{bad}");
        }
    }

    #[test]
    fn turkish_dates() {
        check("faturayı öde yarın", "faturayı öde", Some("2026-12-27"));
        check("faturayı öde YARIN", "faturayı öde", Some("2026-12-27"));
        check("a bugün", "a", Some("2026-12-26"));
        check("a haftaya", "a", Some("2027-01-02"));
        check("a cuma", "a", Some("2027-01-01"));
        check("a Cumartesi", "a", Some("2027-01-02"));
        check("a salı", "a", Some("2026-12-29"));
        check("a ÇARŞAMBA", "a", Some("2026-12-30"));
        check("a pazar", "a", Some("2026-12-27"));
        check("a 3 gün sonra", "a", Some("2026-12-29"));
        check("a 5 ocak", "a", Some("2027-01-05"));
        check("öde ocak 5", "öde", Some("2027-01-05"));
        check("a 26 aralık", "a", Some("2026-12-26"));
        check("a 25 aralık", "a", Some("2027-12-25"));
        check("a 31 şubat", "a 31 şubat", None);
        check("a 0 ocak", "a 0 ocak", None);
        check("a 29 şubat", "a 29 şubat", None);
        check_on("a 29 şubat", "a", Some("2028-02-29"), day(2027, 12, 1));
        check_on("a 29 ŞUBAT", "a", Some("2028-02-29"), day(2028, 2, 1));
        check("yarın", "yarın", None);
        check("süt al", "süt al", None);
        check("  çok   boşluk  yarın ", "çok boşluk", Some("2026-12-27"));
        check_on("a yarın", "a", Some("2027-01-01"), day(2026, 12, 31));
    }

    #[test]
    fn english_dates() {
        check("pay tomorrow", "pay", Some("2026-12-27"));
        check("pay today", "pay", Some("2026-12-26"));
        check("pay next week", "pay", Some("2027-01-02"));
        check("pay in 3 days", "pay", Some("2026-12-29"));
        check("pay in 1 day", "pay", Some("2026-12-27"));
        check("pay Tuesday", "pay", Some("2026-12-29"));
        check("pay 5 jan", "pay", Some("2027-01-05"));
        check("pay jan 5", "pay", Some("2027-01-05"));
        check("pay 5 January", "pay", Some("2027-01-05"));
        check("pay 2027-03-04", "pay", Some("2027-03-04"));
        for same in [
            "tomorrow",
            "read next week in days",
            "you may",
            "in 3 days",
            "pay feb 31",
            "jan 5",
            "",
        ] {
            check(same, same, None);
        }
    }

    #[test]
    fn labels() {
        let on = |y, m, d| day_label(day(y, m, d), now());
        assert_eq!(on(2026, 12, 26), "today");
        assert_eq!(on(2026, 12, 25), "yesterday");
        assert_eq!(on(2026, 12, 21), "5d ago");
        assert_eq!(on(2026, 12, 27), "tomorrow");
        assert_eq!(on(2026, 12, 29), "Tuesday");
        assert_eq!(on(2027, 1, 5), "5 Jan");
        assert_eq!(on(2027, 12, 25), "25 Dec 2027");
        assert_eq!(
            [ago(30), ago(7200), ago(-5), ago(300), ago(90_000)],
            ["now", "2h", "now", "5m", "1d"]
        );
    }

    #[test]
    fn names() {
        let n = |s: &str| note_name(s, "NOW");
        assert_eq!(n("Alışveriş: süt / ekmek\nikinci"), "Alışveriş süt ekmek");
        assert_eq!(n("\n\n  # Başlık [x]"), "Başlık x");
        assert_eq!(n("...gizli"), "gizli");
        assert_eq!(n("../../etc"), "etc");
        assert_eq!(n("///\n**\nson"), "son");
        assert_eq!(n("  \n"), "Note");
        assert_eq!(n(&"ş".repeat(100)), "ş".repeat(60));
        assert_eq!(n("a\tb\r\nc"), "a b");
        assert_eq!(n("![[a.png]]\nbaşlık"), "başlık");
        assert_eq!(n("bak ![[a.png]]"), "bak");
        assert_eq!(n("![[a.png]]\n"), "Screenshot NOW");
        assert_eq!(
            (shorten("şşş", 3), shorten("", 3), shorten("şşşş", 3)),
            ("şşş", "", "şşş")
        );
    }

    #[test]
    fn task_lines() {
        for yes in [
            "+",
            "\n + a\n+ b\n",
            "+ 3 ekmek",
            "+ekmek",
            "+ a\n![[x.png]]\n",
        ] {
            assert!(is_task(yes), "{yes}");
        }
        for no in [
            "+ a\nnot",
            " \n",
            "a + b",
            "+90 555 000",
            "![[x.png]]\n+ a",
            "+ a\nsee ![[x.png]]",
            "![[x.png]]",
        ] {
            assert!(!is_task(no), "{no}");
        }
        for note in ["+ a\nnot", "+", "", "+90 555 000", "+\n![[x.png]]"] {
            assert_eq!(tasks(note, now()), None, "{note}");
        }
        let t = tasks("+ a   b yarın\n![[x.png]]\n\n+b\n", now()).unwrap();
        assert_eq!(t.len(), 2);
        assert_eq!(
            (t[0].title.as_str(), t[0].day, t[0].body.as_str()),
            ("a b", Some(now() + 1), "![[x.png]]\n")
        );
        assert_eq!(
            (t[1].title.as_str(), t[1].day, t[1].body.as_str()),
            ("b", None, "")
        );
    }

    fn task(title: &str, day: Option<Day>, body: &str) -> Task {
        Task {
            title: title.into(),
            day,
            body: body.into(),
            done: false,
        }
    }

    #[test]
    fn task_files() {
        let new = task_content("", &task("pay the bill", Some(now()), ""));
        assert_eq!(new, "---\ndone: false\ndue: 2026-12-26\n---\n");
        assert_eq!(
            task_content("", &task("a", None, "")),
            "---\ndone: false\n---\n"
        );
        let read = read_task("pay the bill", &new);
        assert_eq!(read, task("pay the bill", Some(now()), ""));
        assert_eq!(view_task(&read), "pay the bill 2026-12-26");
        assert_eq!(
            set_done(&new, true),
            "---\ndone: true\ndue: 2026-12-26\n---\n"
        );
        assert_eq!(set_done(&set_done(&new, true), false), new);
        assert!(read_task("x", &set_done(&new, true)).done);
    }

    #[test]
    fn names_that_do_not_fit_a_file_are_kept() {
        let long = "uzun iş ".repeat(20) + "son";
        for title in ["ara 10:30", "a/b", "issue #12 [x]", "???", "...a", &long] {
            let raw = task_content("", &task(title, Some(now()), "text\n"));
            let name = note_name(title, "");
            let back = read_task(&name, &raw);
            assert_eq!(back, task(title, Some(now()), "text\n"));
            assert_eq!(read_task(&format!("{name} 2"), &raw).title, title);
            assert_eq!(task_content(&raw, &back), raw);
        }
    }

    #[test]
    fn hand_written_files() {
        let hand = "---\ntags: [ev]\ndone:   TRUE\ndue: \"2026-12-30\"\nnot: a: b\n---\n\n# Başlık\nyazı\n";
        let mut h = read_task("Başlık", hand);
        assert_eq!(
            (h.title.as_str(), h.done, h.day.map(iso).as_deref()),
            ("Başlık", true, Some("2026-12-30"))
        );
        assert_eq!(h.body, "\n# Başlık\nyazı\n");
        assert_eq!(task_content(hand, &h), hand);
        assert_eq!(
            set_done(hand, false),
            hand.replace("done:   TRUE", "done: false")
        );
        h.day = None;
        assert_eq!(
            task_content(hand, &h),
            hand.replace("due: \"2026-12-30\"\n", "")
        );
        assert_eq!(read_task("a", "plain\n"), task("a", None, "plain\n"));
        assert_eq!(set_done("plain\n", true), "---\ndone: true\n---\nplain\n");
        assert_eq!(read_task("a", "---\nopen\n").body, "---\nopen\n");
        assert_eq!(read_task("a", "---\n---\nb").body, "b");
        assert!(read_task("a", "---\ndone: true\n---").done);
        assert!(read_task("a", "---\r\ndone: true\r\n---\r\nb").done);
        let soon = "---\ndone: false\ndue: soon\n---\n";
        assert_eq!(read_task("a", soon).day, None);
        assert_eq!(task_content(soon, &task("a", None, "")), soon);
        assert!(!read_task("a", "text\n---\ndone: true\n---\n").done);
        assert_eq!(read_task("test", "test:\n").title, "test:");
        assert_eq!(read_task("a", "other: text\n").title, "a");
        assert_eq!(read_task("Title", "# Title\n").title, "Title");
        assert_eq!(read_task("a", "---\ndue: ğğğğğğğğ\n---\n").day, None);
    }

    #[test]
    fn editing_a_task() {
        let shown = day(2026, 12, 28);
        let was = Task {
            done: true,
            ..task("a", Some(shown), "x\ny")
        };
        let edit = |s: &str| {
            let t = parse_view(s, &was, Some(shown), now());
            assert!(t.done);
            format!(
                "{}|{}|{}",
                t.title,
                t.day.map(iso).unwrap_or_default(),
                t.body
            )
        };
        assert_eq!(edit(&view_task(&was)), "a|2026-12-28|x\ny");
        assert_eq!(edit("a 2026-12-28 urgent"), "a urgent|2026-12-28|");
        assert_eq!(edit("a"), "a||");
        assert_eq!(edit("a 2026-12-28 2026-12-30"), "a|2026-12-30|");
        assert_eq!(edit("a 2026-12-28 tomorrow\nz"), "a|2026-12-27|z");
        assert_eq!(edit("2026-12-28"), "a|2026-12-28|");
        assert_eq!(edit("\nz"), "a|2026-12-28|z");
        assert_eq!(edit("+ b\n+ c"), "b||+ c");
        assert_eq!(edit("+90 555"), "+90 555||");
        let friday = task("read friday", None, "");
        let kept = parse_view("read friday\nmore", &friday, None, now());
        assert_eq!((kept.title.as_str(), kept.day), ("read friday", None));
    }
}
