//! Rules that touch neither disk nor screen: file names, tags and templates.

use crate::clock::Now;

/// Longer names are hard to read and, above 255 bytes, impossible.
const NAME_CHARS: usize = 60;
const TITLE_CHARS: usize = 120;
const NAME_BYTES: usize = 230;

/// Lower case without Turkish accents.
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(|c| match c {
            'İ' | 'I' | 'ı' => 'i'.to_lowercase(),
            c => c.to_lowercase(),
        })
        .map(|c| match c {
            'ç' => 'c',
            'ğ' => 'g',
            'ö' => 'o',
            'ş' => 's',
            'ü' => 'u',
            'â' => 'a',
            'î' => 'i',
            'û' => 'u',
            c => c,
        })
        .collect()
}

// Names ---------------------------------------------------------------------

/// Without the characters that file names or links in Obsidian cannot have.
fn clean(line: &str, limit: usize) -> String {
    let line = line.replace(
        |c: char| c.is_control() || "\\/:*?\"<>|#^[]".contains(c),
        " ",
    );
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = line.trim_start_matches(['.', ' ']);
    let end = line
        .char_indices()
        .enumerate()
        .find(|(n, (at, c))| *n == limit || at + c.len_utf8() > NAME_BYTES)
        .map_or(line.len(), |(_, (at, _))| at);
    line[..end].trim().into()
}

/// The file name for a title that was typed; empty when nothing is left of it.
pub fn title_name(title: &str) -> String {
    clean(title, TITLE_CHARS)
}

/// A file name from the first line that says something. `stamp` names notes
/// that hold only a picture.
pub fn text_name(text: &str, stamp: &str) -> String {
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with("```") || line.starts_with("~~~") {
            continue; // the code below says more than its language
        }
        if let Some(site) = site(line) {
            return clean(site, NAME_CHARS);
        }
        let line = without_embeds(line);
        let line = without_marker(line.trim());
        if line.contains(|c: char| c.is_alphanumeric()) {
            let name = clean(line, NAME_CHARS);
            if !name.is_empty() {
                return name;
            }
        }
    }
    if text.contains("![[") {
        format!("Screenshot {stamp}")
    } else {
        "Note".into()
    }
}

/// "music.youtube.com" for a line that is a link and nothing else.
fn site(line: &str) -> Option<&str> {
    let rest = line
        .strip_prefix("https://")
        .or_else(|| line.strip_prefix("http://"))?;
    if line.contains(char::is_whitespace) {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit('@').next()?.split(':').next()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    host.contains(char::is_alphanumeric).then_some(host)
}

/// "- [ ] milk" is about milk.
fn without_marker(line: &str) -> &str {
    let Some(rest) = ["- ", "* ", "+ ", "> "]
        .iter()
        .find_map(|m| line.strip_prefix(m))
    else {
        return line;
    };
    let rest = rest.trim_start();
    ["[ ] ", "[x] "]
        .iter()
        .find_map(|m| rest.strip_prefix(m))
        .unwrap_or(rest)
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

// Tags ----------------------------------------------------------------------

/// What was typed as Obsidian accepts it: lower case and without spaces.
/// None when no tag can be made of it; numbers alone are none.
pub fn new_tag(typed: &str) -> Option<String> {
    let typed = typed.trim().trim_start_matches('#');
    let tag = typed
        .replace('İ', "i")
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-");
    let tag: String = tag
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '/'))
        .collect();
    let tag = tag.trim_matches(['/', '-']);
    tag.contains(char::is_alphabetic).then(|| tag.into())
}

/// The property lines at the top of a note and the text below them.
fn split(raw: &str) -> Option<(&str, &str)> {
    let start = raw
        .strip_prefix("---\n")
        .or_else(|| raw.strip_prefix("---\r\n"))?;
    let mut at = 0;
    for line in start.split_inclusive('\n') {
        if line.trim_end() == "---" {
            return Some((&start[..at], &start[at + line.len()..]));
        }
        at += line.len();
    }
    None
}

/// The `tags` property: where its lines are, and what they hold.
fn tag_lines(front: &str) -> Option<(std::ops::Range<usize>, Vec<String>)> {
    let mut found: Option<(std::ops::Range<usize>, Vec<String>)> = None;
    let mut at = 0;
    for line in front.split_inclusive('\n') {
        let end = at + line.len();
        if let Some((range, tags)) = &mut found {
            let inner = line.trim();
            if let Some(item) = inner.strip_prefix('-') {
                tags.extend(tag_value(item));
            } else if !inner.is_empty() || !line.ends_with('\n') {
                break;
            } else {
                at = end;
                continue; // an empty line only belongs to a list that goes on
            }
            range.end = end;
        } else if let Some(value) = line
            .strip_prefix("tags:")
            .or_else(|| line.strip_prefix("Tags:"))
        {
            let value = value.split(" #").next().unwrap_or_default().trim();
            let value = value.trim_start_matches('[').trim_end_matches(']');
            let tags = value.split([',', ' ']).filter_map(tag_value).collect();
            found = Some((at..end, tags));
        }
        at = end;
    }
    found
}

fn tag_value(text: &str) -> Option<String> {
    let text = text.trim().trim_matches(['"', '\'']);
    let text = text.trim_start_matches('#');
    (!text.is_empty() && text != "null").then(|| text.into())
}

/// The tags in the properties of a note.
pub fn tags_of(raw: &str) -> Vec<String> {
    split(raw)
        .and_then(|(front, _)| tag_lines(front))
        .map_or(vec![], |(_, tags)| tags)
}

// Templates -----------------------------------------------------------------

/// For vaults without a template of their own.
pub const TEMPLATE: &str = "---\ntags:\n---\n";

/// The whole file for a new note: the template with its gaps filled in, the
/// chosen tags among its properties and the text below.
pub fn note(template: &str, title: &str, tags: &[String], text: &str, now: &Now) -> String {
    let mut out = with_tags(&filled(template, title, now), tags);
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(text);
    if !text.is_empty() && !text.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// Fills in `{{title}}`, `{{date}}` and `{{time}}`, the last two also with a
/// pattern of their own: `{{date:DD.MM.YYYY}}`.
fn filled(template: &str, title: &str, now: &Now) -> String {
    let (mut out, mut rest) = (String::new(), template);
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let Some(end) = rest.find("}}") else { break };
        let inner = &rest[2..end];
        let (name, pattern) = inner
            .split_once(':')
            .map_or((inner, None), |(name, pattern)| (name, Some(pattern)));
        let value = match (name.to_ascii_lowercase().as_str(), pattern) {
            ("title", None) => title.into(),
            ("date", pattern) => now.format(pattern.unwrap_or("YYYY-MM-DD")),
            ("time", pattern) => now.format(pattern.unwrap_or("HH:mm")),
            _ => {
                // Not ours. A gap may still begin inside it.
                out.push_str("{{");
                rest = &rest[2..];
                continue;
            }
        };
        out.push_str(&value);
        rest = &rest[end + 2..];
    }
    out + rest
}

/// Adds tags to those the text already has. Every other line stays as it is.
fn with_tags(raw: &str, new: &[String]) -> String {
    if new.is_empty() {
        return raw.into();
    }
    let (front, body) = split(raw).unwrap_or(("", raw));
    let (range, mut tags) = tag_lines(front).unwrap_or((front.len()..front.len(), vec![]));
    for tag in new {
        if !tags.iter().any(|t| fold(t) == fold(tag)) {
            tags.push(tag.clone());
        }
    }
    let list: String = tags.iter().map(|t| format!("  - {t}\n")).collect();
    format!(
        "---\n{}tags:\n{list}{}---\n{body}",
        &front[..range.start],
        &front[range.end..]
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::tests::NOON;

    #[test]
    fn names_from_the_text() {
        for (text, name) in [
            ("Süt al\nve ekmek", "Süt al"),
            ("\n\n# Heading: a/b", "Heading a b"),
            ("- [ ] milk", "milk"),
            ("+ call mom", "call mom"),
            ("+90 555", "+90 555"),
            ("-5 degrees", "-5 degrees"),
            ("..hidden", "hidden"),
            ("---\n***\nreal", "real"),
            ("???", "Note"),
            ("", "Note"),
            ("![[a.png]]", "Screenshot NOW"),
            ("![[a.png]]\nwith words", "with words"),
            ("see ![[a.png]] this", "see this"),
            ("```bash\nls -la\n```", "ls -la"),
            ("```", "Note"),
            (
                "https://music.youtube.com/watch?v=HH0&si=x",
                "music.youtube.com",
            ),
            ("https://www.example.org", "example.org"),
            ("http://me@host.net:8080/a", "host.net"),
            ("https://a.b/c is good", "https a.b c is good"),
            ("https://", "https"),
        ] {
            assert_eq!(text_name(text, "NOW"), name, "{text:?}");
        }
        assert_eq!(text_name(&"ş".repeat(300), ""), "ş".repeat(60));
    }

    #[test]
    fn names_from_a_title() {
        assert_eq!(title_name(" tpm & boot: how? "), "tpm & boot how");
        assert_eq!(title_name("?/"), "");
        assert_eq!(title_name(&"a".repeat(300)).len(), 120);
        let long = title_name(&"👍".repeat(300));
        assert!(long.len() <= NAME_BYTES && long.len() > NAME_BYTES - 4);
    }

    #[test]
    fn tags_are_made_to_fit() {
        for (typed, tag) in [
            ("Music", Some("music")),
            (" #Yeni Etiket ", Some("yeni-etiket")),
            ("İŞ", Some("iş")),
            ("a/b_c-d", Some("a/b_c-d")),
            ("what?!", Some("what")),
            ("2027", None),
            ("y2027", Some("y2027")),
            ("", None),
            ("#", None),
        ] {
            assert_eq!(new_tag(typed).as_deref(), tag, "{typed:?}");
        }
    }

    #[test]
    fn tags_are_found() {
        for (raw, tags) in [
            ("---\ntags:\n  - rules\n  - theme\n---\ntext", "rules theme"),
            ("---\ntags:\n- a\n\n- \"b\"\nother:\n  - c\n---\n", "a b"),
            ("---\nx: 1\ntags: [a, 'b']\n---\n", "a b"),
            ("---\ntags: a, b\n---\n", "a b"),
            ("---\r\ntags:\r\n  - win\r\n---\r\n", "win"),
            ("---\ntags:\n---\n- no\n", ""),
            ("---\ntags: null\n---\n", ""),
            ("---\ntags:\n  - never closed\n", ""),
            ("text\n---\ntags: a\n---\n", ""),
        ] {
            assert_eq!(tags_of(raw).join(" "), tags, "{raw:?}");
        }
    }

    fn made(template: &str, tags: &[&str], text: &str) -> String {
        let tags: Vec<String> = tags.iter().map(|t| t.to_string()).collect();
        note(template, "My note", &tags, text, &NOON)
    }

    #[test]
    fn notes_follow_the_template() {
        assert_eq!(made(TEMPLATE, &[], "hi"), "---\ntags:\n---\nhi\n");
        assert_eq!(
            made(TEMPLATE, &["a", "b"], "hi\n"),
            "---\ntags:\n  - a\n  - b\n---\nhi\n"
        );
        assert_eq!(
            made(
                "---\nx: 1\ntags: [A, c]\ny: 2\n---\n# Top",
                &["a", "b"],
                "hi"
            ),
            "---\nx: 1\ntags:\n  - A\n  - c\n  - b\ny: 2\n---\n# Top\nhi\n"
        );
        assert_eq!(made("", &[], "hi"), "hi\n");
        assert_eq!(made("", &["a"], ""), "---\ntags:\n  - a\n---\n");
        assert_eq!(
            made("---\nx: 1\n---\n", &["a"], "hi"),
            "---\nx: 1\ntags:\n  - a\n---\nhi\n"
        );
    }

    #[test]
    fn gaps_in_the_template_are_filled() {
        assert_eq!(
            made(
                "{{date}} {{Time}} {{date:D MMMM}} {{title}} {{other}} {{{{date}} {{",
                &[],
                "{{date}}"
            ),
            "2027-01-05 12:04 5 January My note {{other}} {{2027-01-05 {{\n{{date}}\n"
        );
    }
}
