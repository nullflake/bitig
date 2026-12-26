//! Joins two edits of the same text.

/// The text both sides started from is `base`. Returns None when they changed
/// the same place differently, so that nobody's words are guessed away.
pub fn merge(base: &str, mine: &str, theirs: &str) -> Option<String> {
    if mine == theirs || theirs == base {
        return Some(mine.into());
    }
    if mine == base {
        return Some(theirs.into());
    }
    let (a, b) = (edit(base, mine), edit(base, theirs));
    let (first, second) = if (a.start, a.end) <= (b.start, b.end) {
        (&a, &b)
    } else {
        (&b, &a)
    };
    // Two insertions at one place would need a guess about their order,
    // except at the end, where both are additions of their own.
    let same_place =
        first.end == second.start && (first.start == first.end || second.start == second.end);
    let both_append = a.start == base.len() && b.start == base.len();
    if both_append {
        let glue = if b.new.ends_with('\n') || a.new.starts_with('\n') {
            ""
        } else {
            "\n"
        };
        return Some(format!("{base}{}{glue}{}", b.new, a.new));
    }
    if first.end > second.start || same_place {
        return None;
    }
    Some(format!(
        "{}{}{}{}{}",
        &base[..first.start],
        first.new,
        &base[first.end..second.start],
        second.new,
        &base[second.end..]
    ))
}

/// One replaced stretch of the base.
struct Edit<'a> {
    start: usize,
    end: usize,
    new: &'a str,
}

fn edit<'a>(base: &str, new: &'a str) -> Edit<'a> {
    let start: usize = base
        .chars()
        .zip(new.chars())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum();
    let tail: usize = base[start..]
        .chars()
        .rev()
        .zip(new[start..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum();
    Edit {
        start,
        end: base.len() - tail,
        new: &new[start..new.len() - tail],
    }
}

#[cfg(test)]
mod tests {
    use super::merge;

    #[test]
    fn one_side() {
        assert_eq!(merge("a", "a", "b").as_deref(), Some("b"));
        assert_eq!(merge("a", "b", "a").as_deref(), Some("b"));
        assert_eq!(merge("a", "b", "b").as_deref(), Some("b"));
        assert_eq!(merge("", "", "").as_deref(), Some(""));
    }

    #[test]
    fn different_places() {
        assert_eq!(
            merge("one\ntwo\nthree", "ONE\ntwo\nthree", "one\ntwo\nTHREE").as_deref(),
            Some("ONE\ntwo\nTHREE")
        );
        assert_eq!(
            merge("one\ntwo\nthree", "one\ntwo\nTHREE", "ONE\ntwo\nthree").as_deref(),
            Some("ONE\ntwo\nTHREE")
        );
        assert_eq!(merge("ş ğ ü", "ç ğ ü", "ş ğ ö").as_deref(), Some("ç ğ ö"));
    }

    #[test]
    fn additions_at_the_end() {
        assert_eq!(
            merge("a\n", "a\nmine", "a\ntheirs\n").as_deref(),
            Some("a\ntheirs\nmine")
        );
        assert_eq!(
            merge("a", "a\nmine", "a\ntheirs").as_deref(),
            Some("a\ntheirs\nmine")
        );
        assert_eq!(
            merge("a\n", "a\nmine", "a\ntheirs").as_deref(),
            Some("a\ntheirs\nmine")
        );
    }

    #[test]
    fn conflicts() {
        assert_eq!(merge("one two", "one 2", "one zwei"), None);
        assert_eq!(merge("text", "mine", "theirs"), None);
        assert_eq!(merge("a b", "a x b", "a y b"), None);
        assert_eq!(merge("abc", "aXc", "ac"), None);
    }

    // Whatever happens, no word that one side added may vanish.
    #[test]
    fn nothing_added_is_lost() {
        let base = "alpha beta gamma";
        let texts: Vec<String> = (0..=base.len())
            .flat_map(|at| {
                ["<m>", " ", "\n"].map(|add| format!("{}{add}{}", &base[..at], &base[at..]))
            })
            .collect();
        for mine in &texts {
            for theirs in &texts {
                let theirs = theirs.replace("<m>", "<t>");
                if let Some(both) = merge(base, mine, &theirs) {
                    assert!(
                        !mine.contains("<m>") || both.contains("<m>"),
                        "{mine:?} {theirs:?} {both:?}"
                    );
                    assert!(
                        !theirs.contains("<t>") || both.contains("<t>"),
                        "{mine:?} {theirs:?} {both:?}"
                    );
                }
            }
        }
    }
}
