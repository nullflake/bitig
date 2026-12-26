//! The text being written: cursor, selection and undo. Knows nothing about
//! how lines wrap; the screen passes in positions for up, down and clicks.

use std::sync::atomic::{AtomicU64, Ordering};
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

const UNDO_LIMIT: usize = 500;

#[derive(Clone, Debug, PartialEq)]
struct State {
    text: String,
    cursor: usize,
    anchor: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Type,
    Erase,
    Other,
}

#[derive(Debug)]
pub struct Editor {
    now: State,
    past: Vec<State>,
    future: Vec<State>,
    /// What the last edit was; typing in one go is undone in one go.
    run: Option<Kind>,
    /// Differs for every text there has been, also between editors.
    pub revision: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Move {
    Left,
    Right,
    WordLeft,
    WordRight,
    LineEnd,
    Start,
    End,
    To(usize),
}

impl Editor {
    pub fn new(text: &str) -> Self {
        let text = clean(text);
        let at = text.len();
        Editor {
            now: State {
                text,
                cursor: at,
                anchor: at,
            },
            past: vec![],
            future: vec![],
            run: None,
            revision: next_revision(),
        }
    }

    pub fn text(&self) -> &str {
        &self.now.text
    }

    pub fn cursor(&self) -> usize {
        self.now.cursor
    }

    pub fn selection(&self) -> std::ops::Range<usize> {
        let (a, b) = (self.now.cursor, self.now.anchor);
        a.min(b)..a.max(b)
    }

    pub fn selected(&self) -> &str {
        &self.now.text[self.selection()]
    }

    pub fn go(&mut self, to: Move, select: bool) {
        self.run = None;
        let sel = self.selection();
        self.now.cursor = match to {
            Move::Left if !select && !sel.is_empty() => sel.start,
            Move::Right if !select && !sel.is_empty() => sel.end,
            to => self.target(to),
        };
        if !select {
            self.now.anchor = self.now.cursor;
        }
    }

    pub fn select_all(&mut self) {
        self.run = None;
        self.now.anchor = 0;
        self.now.cursor = self.now.text.len();
    }

    pub fn select_word(&mut self, at: usize) {
        let at = self.boundary(at);
        let word = self
            .now
            .text
            .split_word_bound_indices()
            .find(|(i, w)| at < i + w.len());
        let (start, len) = word.map_or((self.now.text.len(), 0), |(i, w)| (i, w.len()));
        self.run = None;
        self.now.anchor = start;
        self.now.cursor = start + len;
    }

    pub fn select_line(&mut self, at: usize) {
        let at = self.boundary(at);
        self.run = None;
        self.now.anchor = self.line_start(at);
        self.now.cursor = self.line_end(at);
    }

    /// Puts text in place of the selection.
    pub fn insert(&mut self, text: &str) {
        let text = clean(text);
        if text.is_empty() {
            return;
        }
        let typed = text.chars().count() == 1 && self.selection().is_empty();
        // A new word starts a new step.
        let kind = if typed && !text.starts_with(char::is_whitespace) {
            Kind::Type
        } else {
            Kind::Other
        };
        self.replace(self.selection(), &text, kind);
    }

    /// Erases the selection, or what lies between the cursor and `to`.
    pub fn erase(&mut self, to: Move) {
        let mut range = self.selection();
        if range.is_empty() {
            let (at, to) = (self.now.cursor, self.target(to));
            range = at.min(to)..at.max(to);
        }
        if !range.is_empty() {
            self.replace(range, "", Kind::Erase);
        }
    }

    pub fn erase_selection(&mut self) {
        if !self.selection().is_empty() {
            self.erase(Move::Left);
        }
    }

    pub fn undo(&mut self) -> bool {
        self.run = None;
        let Some(old) = self.past.pop() else {
            return false;
        };
        self.revision = next_revision();
        self.future.push(std::mem::replace(&mut self.now, old));
        true
    }

    pub fn redo(&mut self) -> bool {
        self.run = None;
        let Some(new) = self.future.pop() else {
            return false;
        };
        self.revision = next_revision();
        self.past.push(std::mem::replace(&mut self.now, new));
        true
    }

    /// Takes over a text that changed elsewhere and keeps the cursor beside
    /// the same words.
    pub fn follow(&mut self, text: &str) {
        let text = clean(text);
        if text == self.now.text {
            return;
        }
        let old = &self.now.text;
        let same = |a: &mut dyn Iterator<Item = (char, char)>| -> usize {
            a.take_while(|(a, b)| a == b)
                .map(|(c, _)| c.len_utf8())
                .sum()
        };
        let head = same(&mut old.chars().zip(text.chars()));
        let tail = same(&mut old[head..].chars().rev().zip(text[head..].chars().rev()));
        let moved = |at: usize| {
            if at <= head {
                at
            } else {
                text.len() - (old.len() - at).min(tail)
            }
        };
        let (cursor, anchor) = (moved(self.now.cursor), moved(self.now.anchor));
        self.remember(Kind::Other);
        self.now = State {
            text,
            cursor,
            anchor,
        };
        self.run = None;
    }

    fn replace(&mut self, range: std::ops::Range<usize>, text: &str, kind: Kind) {
        self.remember(kind);
        self.now.cursor = range.start + text.len();
        self.now.anchor = self.now.cursor;
        self.now.text.replace_range(range, text);
    }

    fn remember(&mut self, kind: Kind) {
        self.future.clear();
        self.revision = next_revision();
        if kind == Kind::Other || self.run != Some(kind) {
            self.past.push(self.now.clone());
            if self.past.len() > UNDO_LIMIT {
                self.past.remove(0);
            }
        }
        self.run = Some(kind);
    }

    fn target(&self, to: Move) -> usize {
        let (text, at) = (&self.now.text, self.now.cursor);
        match to {
            Move::Left => self.step(at, false),
            Move::Right => self.step(at, true),
            Move::WordLeft => text[..at]
                .split_word_bound_indices()
                .rev()
                .find(|(_, w)| !w.trim().is_empty())
                .map_or(0, |(i, _)| i),
            Move::WordRight => text[at..]
                .split_word_bound_indices()
                .find(|(_, w)| !w.trim().is_empty())
                .map_or(text.len(), |(i, w)| at + i + w.len()),
            Move::LineEnd => self.line_end(at),
            Move::Start => 0,
            Move::End => text.len(),
            Move::To(at) => self.boundary(at),
        }
    }

    fn step(&self, at: usize, forward: bool) -> usize {
        let mut cursor = GraphemeCursor::new(at, self.now.text.len(), true);
        let next = if forward {
            cursor.next_boundary(&self.now.text, 0)
        } else {
            cursor.prev_boundary(&self.now.text, 0)
        };
        next.ok().flatten().unwrap_or(at)
    }

    fn line_start(&self, at: usize) -> usize {
        self.now.text[..at].rfind('\n').map_or(0, |i| i + 1)
    }

    fn line_end(&self, at: usize) -> usize {
        self.now.text[at..]
            .find('\n')
            .map_or(self.now.text.len(), |i| at + i)
    }

    fn boundary(&self, at: usize) -> usize {
        let text = &self.now.text;
        let mut at = at.min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        at
    }
}

fn next_revision() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed)
}

/// Line endings become "\n" and invisible control characters are dropped.
fn clean(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace(['\r', '\u{2028}', '\u{2029}'], "\n")
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str) -> Editor {
        let mut e = Editor::new("");
        for c in text.chars() {
            e.insert(&c.to_string());
        }
        e
    }

    #[test]
    fn typing_and_erasing() {
        let mut e = typed("süt al");
        assert_eq!((e.text(), e.cursor()), ("süt al", 7));
        e.erase(Move::Left);
        assert_eq!(e.text(), "süt a");
        e.erase(Move::WordLeft);
        assert_eq!(e.text(), "süt ");
        e.erase(Move::WordLeft);
        assert_eq!(e.text(), "");
        e.erase(Move::Left);
        assert_eq!(e.text(), "");
        let mut e = Editor::new("abc");
        e.go(Move::Start, false);
        e.erase(Move::Right);
        assert_eq!(e.text(), "bc");
    }

    #[test]
    fn whole_characters() {
        for c in ["ğ", "👨‍👩‍👧", "e\u{301}", "🇹🇷"] {
            let mut e = Editor::new(&format!("a{c}b"));
            e.go(Move::Left, false);
            e.go(Move::Left, false);
            assert_eq!(e.cursor(), 1, "{c}");
            e.go(Move::Right, false);
            e.erase(Move::Left);
            assert_eq!(e.text(), "ab", "{c}");
        }
    }

    #[test]
    fn selection() {
        let mut e = Editor::new("one two three");
        e.go(Move::WordLeft, true);
        assert_eq!(e.selected(), "three");
        e.insert("3");
        assert_eq!(e.text(), "one two 3");
        e.select_all();
        assert_eq!(e.selected(), "one two 3");
        e.go(Move::Left, false);
        assert_eq!((e.cursor(), e.selected()), (0, ""));
        e.select_word(5);
        assert_eq!(e.selected(), "two");
        e.go(Move::Right, false);
        assert_eq!(e.cursor(), 7);
        let mut e = Editor::new("a\nbc d\ne");
        e.select_line(3);
        assert_eq!(e.selected(), "bc d");
        e.erase(Move::Left);
        assert_eq!(e.text(), "a\n\ne");
        e.select_word(99);
        assert_eq!(e.selected(), "");
    }

    #[test]
    fn lines_and_words() {
        let mut e = Editor::new("one two\nthree");
        e.go(Move::Start, false);
        e.go(Move::LineEnd, false);
        assert_eq!(e.cursor(), 7);
        e.go(Move::WordRight, false);
        assert_eq!(e.cursor(), 13);
        e.go(Move::WordLeft, false);
        e.go(Move::WordLeft, false);
        assert_eq!(e.cursor(), 4);
        e.go(Move::To(999), false);
        assert_eq!(e.cursor(), 13);
        let mut e = Editor::new("ş");
        e.go(Move::To(1), false);
        assert_eq!(e.cursor(), 0);
    }

    #[test]
    fn undo_by_word() {
        let mut e = typed("one two");
        assert!(e.undo());
        assert_eq!(e.text(), "one ");
        assert!(e.undo() && e.undo());
        assert_eq!(e.text(), "");
        assert!(!e.undo());
        assert!(e.redo() && e.redo() && e.redo());
        assert_eq!((e.text(), e.cursor()), ("one two", 7));
        assert!(!e.redo());
        e.undo();
        e.insert("x");
        assert!(!e.redo());
        assert_eq!(e.text(), "one x");
        let mut e = typed("abc");
        e.erase(Move::Left);
        e.erase(Move::Left);
        e.undo();
        assert_eq!(e.text(), "abc");
    }

    #[test]
    fn follows_changes_from_elsewhere() {
        let mut e = Editor::new("one two");
        e.go(Move::To(4), false);
        e.follow("zero one two");
        assert_eq!(e.cursor(), 9);
        e.follow("zero one two three");
        assert_eq!(e.cursor(), 9);
        e.follow("");
        assert_eq!(e.cursor(), 0);
        assert!(e.undo());
        assert_eq!(e.text(), "zero one two three");
    }

    #[test]
    fn pasted_text_is_cleaned() {
        let mut e = Editor::new("");
        e.insert("a\r\nb\rc\u{0}\u{1b}d\te");
        assert_eq!(e.text(), "a\nb\ncd\te");
    }

    // Any mix of actions must keep the cursor on a character boundary, and
    // undo must lead back to the beginning.
    #[test]
    fn random_use() {
        let mut seed = 7u64;
        let mut roll = |n: usize| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize % n
        };
        let moves = [
            Move::Left,
            Move::Right,
            Move::WordLeft,
            Move::WordRight,
            Move::LineEnd,
            Move::Start,
            Move::End,
            Move::To(3),
        ];
        for _ in 0..200 {
            let mut e = Editor::new("Işık 👨‍👩‍👧 e\u{301}\nğ");
            for _ in 0..100 {
                match roll(8) {
                    0 | 1 => e.insert(["a", " ", "\n", "ş", "🇹🇷", "two words"][roll(6)]),
                    2 => e.erase(moves[roll(8)]),
                    3 => e.go(Move::To(roll(40)), roll(2) == 0),
                    4 => drop(e.undo()),
                    5 => drop(e.redo()),
                    6 => e.follow(["x", "Işık", "longer text ş"][roll(3)]),
                    _ => e.go(moves[roll(8)], roll(2) == 0),
                }
                let sel = e.selection();
                assert!(e.text().is_char_boundary(sel.start) && e.text().is_char_boundary(sel.end));
            }
            while e.undo() {}
            assert_eq!(e.text(), "Işık 👨‍👩‍👧 e\u{301}\nğ");
        }
    }
}
