//! The text field on screen: wrapping, scrolling and where the cursor is.

use crate::draw::{Canvas, Fonts, Rect};
use crate::editor::{Editor, Move};
use crate::theme::Theme;
use cosmic_text::{
    AttrsList, Buffer, BufferLine, Cursor, LayoutGlyph, LineEnding, Metrics, Scroll, Shaping, Wrap,
};
use unicode_segmentation::UnicodeSegmentation;

/// Letters and lines, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Type {
    pub size: f32,
    pub line: f32,
}

pub struct Field {
    buffer: Buffer,
    /// A field with one line does not wrap; it moves sideways instead.
    single: bool,
    /// How far, in real pixels.
    aside: f32,
    line: f32,
    scale: f32,
    revision: Option<u64>,
    cursor: usize,
    /// Column that up and down try to keep.
    column: Option<f32>,
}

impl Field {
    pub fn new() -> Self {
        let mut buffer = Buffer::new_empty(Metrics::new(15.0, 22.0));
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_tab_width(4);
        Field {
            buffer,
            single: false,
            aside: 0.0,
            line: 22.0,
            scale: 1.0,
            revision: None,
            cursor: usize::MAX,
            column: None,
        }
    }

    pub fn single() -> Self {
        let mut field = Self::new();
        field.buffer.set_wrap(Wrap::None);
        field.single = true;
        field
    }

    /// Takes over text and measures; `h` is None to keep the height.
    fn prepare(
        &mut self,
        fonts: &Fonts,
        editor: &Editor,
        kind: Type,
        w: f32,
        h: Option<f32>,
        scale: f32,
    ) {
        (self.scale, self.line) = (scale, kind.line);
        let height = h.map_or(self.buffer.size().1, |h| Some(h * scale));
        self.buffer.set_metrics_and_size(
            Metrics::new(kind.size * scale, kind.line * scale),
            Some(w * scale),
            height,
        );
        if self.revision != Some(editor.revision) {
            self.revision = Some(editor.revision);
            self.set_text(fonts, editor.text());
            self.cursor = usize::MAX;
        }
    }

    /// How many rows the text takes, counted up to `most`.
    pub fn count(
        &mut self,
        fonts: &mut Fonts,
        editor: &Editor,
        kind: Type,
        w: f32,
        scale: f32,
        most: usize,
    ) -> usize {
        self.prepare(fonts, editor, kind, w, None, scale);
        let mut rows = 0;
        for line in 0..self.buffer.lines.len() {
            rows += self.rows(fonts, line);
            if rows >= most {
                return most;
            }
        }
        rows
    }

    /// Brings the field up to date before drawing or measuring.
    pub fn update(
        &mut self,
        fonts: &mut Fonts,
        editor: &Editor,
        kind: Type,
        w: f32,
        h: f32,
        scale: f32,
    ) {
        let before = self.buffer.size();
        self.prepare(fonts, editor, kind, w, Some(h), scale);
        if self.cursor == editor.cursor() && self.buffer.size() == before {
            self.buffer.shape_until_scroll(&mut fonts.system, false);
        } else {
            self.cursor = editor.cursor();
            let at = self.locate(editor.text(), self.cursor);
            self.buffer.shape_until_cursor(&mut fonts.system, at, false);
        }
        if self.single {
            let at = self.locate(editor.text(), editor.cursor());
            let (_, _, x) = self.row_of(fonts, at);
            let room = (w - 2.0) * scale;
            let most = (self.width() * scale - room).max(0.0);
            self.aside = self.aside.clamp((x - room).max(0.0), x).min(most);
        }
    }

    /// Width of the widest row that is shown.
    pub fn width(&self) -> f32 {
        self.buffer
            .layout_runs()
            .map(|run| run.line_w / self.scale)
            .fold(0.0, f32::max)
    }

    /// Only lines that changed are shaped again.
    fn set_text(&mut self, fonts: &Fonts, text: &str) {
        let new: Vec<&str> = text.split('\n').collect();
        let old = &mut self.buffer.lines;
        let head = old
            .iter()
            .zip(&new)
            .take_while(|(a, b)| a.text() == **b)
            .count();
        let left = old.len().min(new.len()) - head;
        let tail = old
            .iter()
            .rev()
            .zip(new.iter().rev())
            .take(left)
            .take_while(|(a, b)| a.text() == **b)
            .count();
        let attrs = AttrsList::new(&fonts.attrs());
        let made = new[head..new.len() - tail]
            .iter()
            .map(|line| BufferLine::new(*line, LineEnding::Lf, attrs.clone(), Shaping::Advanced));
        let end = old.len() - tail;
        old.splice(head..end, made);
        // A shorter text may end above what is scrolled to.
        let scroll = self.buffer.scroll();
        self.buffer.set_scroll(Scroll {
            vertical: scroll.vertical + 0.01,
            ..scroll
        });
        self.buffer.set_scroll(scroll);
    }

    fn locate(&self, text: &str, at: usize) -> Cursor {
        let line = text[..at].matches('\n').count();
        let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
        Cursor::new(line, at - start)
    }

    fn offset(&self, line: usize, index: usize) -> usize {
        self.buffer.lines[..line]
            .iter()
            .map(|l| l.text().len() + 1)
            .sum::<usize>()
            + index
    }

    /// The text position under a point of the field.
    pub fn position(&self, x: f32, y: f32) -> usize {
        let (x, y) = (x * self.scale + self.aside, y * self.scale);
        let mut hit = 0;
        let mut first = true;
        for run in self.buffer.layout_runs() {
            if y >= run.line_top || first {
                hit = self.offset(run.line_i, index_at(run.glyphs, run.text, x));
            }
            first = false;
        }
        hit
    }

    /// A move of whole visual lines, and the start or end of one.
    pub fn vertical(&mut self, fonts: &mut Fonts, editor: &Editor, lines: i32) -> Move {
        let at = self.locate(editor.text(), editor.cursor());
        let (mut line, mut row, x) = self.row_of(fonts, at);
        let x = *self.column.get_or_insert(x);
        for _ in 0..lines.abs() {
            if lines < 0 {
                if row > 0 {
                    row -= 1;
                } else if line > 0 {
                    line -= 1;
                    row = self.rows(fonts, line) - 1;
                } else {
                    return Move::Start;
                }
            } else if row + 1 < self.rows(fonts, line) {
                row += 1;
            } else if line + 1 < self.buffer.lines.len() {
                (line, row) = (line + 1, 0);
            } else {
                return Move::End;
            }
        }
        let text = self.buffer.lines[line].text().to_string();
        let index = self
            .buffer
            .line_layout(&mut fonts.system, line)
            .and_then(|rows| rows.get(row))
            .map_or(0, |r| index_at(&r.glyphs, &text, x));
        Move::To(self.offset(line, index))
    }

    /// Start or end of the line as it is seen, not as it is stored.
    pub fn edge(&mut self, fonts: &mut Fonts, editor: &Editor, end: bool) -> Move {
        let at = self.locate(editor.text(), editor.cursor());
        let (line, row, _) = self.row_of(fonts, at);
        let text = self.buffer.lines[line].text().to_string();
        let x = if end { f32::MAX } else { f32::MIN };
        let index = self
            .buffer
            .line_layout(&mut fonts.system, line)
            .and_then(|rows| rows.get(row))
            .map_or(0, |r| index_at(&r.glyphs, &text, x));
        Move::To(self.offset(line, index))
    }

    pub fn forget_column(&mut self) {
        self.column = None;
    }

    pub fn page(&self) -> i32 {
        let line = self.line * self.scale;
        let height = self.buffer.size().1.unwrap_or(line);
        ((height / line) as i32 - 1).max(1)
    }

    fn rows(&mut self, fonts: &mut Fonts, line: usize) -> usize {
        self.buffer
            .line_layout(&mut fonts.system, line)
            .map_or(1, |rows| rows.len().max(1))
    }

    /// Visual row and horizontal place of a cursor within its line.
    fn row_of(&mut self, fonts: &mut Fonts, at: Cursor) -> (usize, usize, f32) {
        let text = self.buffer.lines[at.line].text().to_string();
        let Some(rows) = self.buffer.line_layout(&mut fonts.system, at.line) else {
            return (at.line, 0, 0.0);
        };
        let starts = |g: &[LayoutGlyph]| g.iter().map(|g| g.start).min();
        let row = rows
            .iter()
            .rposition(|r| starts(&r.glyphs).is_some_and(|start| start <= at.index))
            .unwrap_or(0);
        (
            at.line,
            row,
            rows.get(row)
                .map_or(0.0, |r| place_of(&r.glyphs, &text, at.index)),
        )
    }

    pub fn scroll(&mut self, fonts: &mut Fonts, by: f32) {
        let mut scroll = self.buffer.scroll();
        scroll.vertical += by * self.scale;
        self.buffer.set_scroll(scroll);
        self.buffer.shape_until_scroll(&mut fonts.system, false);
    }

    pub fn draw(
        &mut self,
        canvas: &mut Canvas,
        fonts: &mut Fonts,
        editor: &Editor,
        area: Rect,
        theme: &Theme,
        focused: bool,
    ) {
        let s = self.scale;
        let sel = if focused { editor.selection() } else { 0..0 };
        let (from, to) = (
            self.locate(editor.text(), sel.start),
            self.locate(editor.text(), sel.end),
        );
        let at = self.locate(editor.text(), editor.cursor());
        let (_, cursor_row, cursor_x) = self.row_of(fonts, at);
        let (mut line, mut row) = (usize::MAX, 0);
        let (left, top) = (area.x * s - self.aside, area.y * s);
        let height = self.line;
        let scroll = self.buffer.scroll();
        canvas.clip(Some(area));
        // The first visible row may not be the first of its line.
        let skipped = self.skipped_rows(fonts, scroll);
        for run in self.buffer.layout_runs() {
            row = match line {
                usize::MAX => skipped,
                l if l == run.line_i => row + 1,
                _ => 0,
            };
            line = run.line_i;
            let y = top + run.line_top;
            if !sel.is_empty() && line >= from.line && line <= to.line {
                for (x, w) in run.highlight(from, to) {
                    let r = Rect::new((left + x) / s, y / s, w / s, run.line_height / s);
                    canvas.fill(r, 0.0, theme.accent, 0.35);
                }
                // An empty line inside the selection still shows as selected.
                if run.glyphs.is_empty() && line < to.line {
                    canvas.fill(
                        Rect::new(area.x, y / s, 5.0, height),
                        0.0,
                        theme.accent,
                        0.35,
                    );
                }
            }
            canvas.glyphs(
                fonts,
                run.glyphs,
                left,
                (top + run.line_y).round(),
                theme.fg,
                1.0,
            );
            if focused && line == at.line && row == cursor_row {
                let x = ((left + cursor_x).round() / s).min(area.x + area.w - 1.5);
                canvas.fill(
                    Rect::new(x, y / s + 2.0, 1.5, height - 4.0),
                    0.0,
                    theme.accent,
                    1.0,
                );
            }
        }
        canvas.clip(None);
    }

    fn skipped_rows(&mut self, fonts: &mut Fonts, scroll: Scroll) -> usize {
        let rows = self.rows(fonts, scroll.line);
        // Rows that lie wholly above the field are left out by the layout.
        ((scroll.vertical / (self.line * self.scale) + 0.001) as usize).min(rows - 1)
    }
}

/// Where a cursor may stand inside a glyph; "fi" can be a single one.
fn stops(g: &LayoutGlyph, line: &str) -> Vec<usize> {
    let cluster = line.get(g.start..g.end).unwrap_or_default();
    let mut out: Vec<usize> = cluster
        .grapheme_indices(true)
        .map(|(i, _)| g.start + i)
        .collect();
    out.push(g.end);
    out
}

fn place_of(glyphs: &[LayoutGlyph], line: &str, index: usize) -> f32 {
    for g in glyphs {
        if index >= g.start && index < g.end {
            let stops = stops(g, line);
            let before = stops.iter().filter(|s| **s < index).count();
            let part = before as f32 / (stops.len() - 1).max(1) as f32;
            return if g.level.is_rtl() {
                g.x + g.w * (1.0 - part)
            } else {
                g.x + g.w * part
            };
        }
    }
    let last = glyphs.iter().max_by_key(|g| g.end);
    last.map_or(0.0, |g| if g.level.is_rtl() { g.x } else { g.x + g.w })
}

fn index_at(glyphs: &[LayoutGlyph], line: &str, x: f32) -> usize {
    let by_x = |a: &&LayoutGlyph, b: &&LayoutGlyph| a.x.total_cmp(&b.x);
    let Some(last) = glyphs.iter().max_by(by_x) else {
        return 0;
    };
    let g = glyphs
        .iter()
        .filter(|g| x < g.x + g.w)
        .min_by(by_x)
        .unwrap_or(last);
    let stops = stops(g, line);
    let part = ((x - g.x) / g.w.max(0.01)).clamp(0.0, 1.0);
    let part = if g.level.is_rtl() { 1.0 - part } else { part };
    let index = stops[(part * (stops.len() - 1) as f32).round() as usize];
    // The end of a wrapped row belongs to the next one, so stay before it.
    // A space at the wrap belongs to neither.
    let end = glyphs.iter().map(|g| g.end).max().unwrap_or(0);
    if index == end && end < line.len() && !line[end..].starts_with(' ') {
        glyphs.iter().map(|g| g.start).max().unwrap_or(index)
    } else {
        index
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: f32 = 22.0;
    const KIND: Type = Type {
        size: 15.0,
        line: LINE,
    };

    struct Bench {
        fonts: Fonts,
        field: Field,
        editor: Editor,
    }

    impl Bench {
        fn new(text: &str) -> Self {
            let mut b = Bench {
                fonts: Fonts::new("").unwrap(),
                field: Field::new(),
                editor: Editor::new(text),
            };
            b.update();
            b
        }

        fn update(&mut self) {
            self.field
                .update(&mut self.fonts, &self.editor, KIND, 200.0, 110.0, 1.5);
        }

        fn go(&mut self, to: Move) {
            self.field.forget_column();
            self.editor.go(to, false);
            self.update();
        }

        fn down(&mut self, lines: i32) -> usize {
            let to = self.field.vertical(&mut self.fonts, &self.editor, lines);
            self.editor.go(to, false);
            self.update();
            self.editor.cursor()
        }

        fn edge(&mut self, end: bool) -> usize {
            let to = self.field.edge(&mut self.fonts, &self.editor, end);
            self.editor.go(to, false);
            self.update();
            self.editor.cursor()
        }
    }

    #[test]
    fn up_and_down_keep_the_column() {
        let mut b = Bench::new("aaaaaa\n\naaaaaa\naa");
        b.go(Move::To(5));
        assert_eq!([b.down(1), b.down(1), b.down(1)], [7, 13, 17]);
        assert_eq!([b.down(-1), b.down(-1), b.down(-1)], [13, 7, 5]);
        assert_eq!([b.down(-1), b.down(9)], [0, 17]);
    }

    #[test]
    fn wrapped_rows() {
        let text = "one two three four five six seven eight nine ten eleven twelve";
        let mut b = Bench::new(text);
        b.go(Move::Start);
        let end = b.edge(true);
        assert!(end > 10 && end < 40, "{end}");
        assert_eq!(b.edge(true), end);
        assert_eq!(b.edge(false), 0);
        let second = b.down(1);
        assert!(second > end && second <= end + 2);
        assert_eq!(b.edge(false), second);
        assert_eq!(b.down(-1), 0);
        let long = "x".repeat(300);
        let mut b = Bench::new(&long);
        b.go(Move::Start);
        assert!(b.down(1) > 5);
    }

    // Every place in the text can be reached by clicking where it is drawn.
    #[test]
    fn clicks_find_the_cursor() {
        let mut b = Bench::new("Işık ğüş\n\nfour five six seven eight nine\nend");
        let text = b.editor.text().to_string();
        for (at, _) in text.char_indices() {
            b.go(Move::To(at));
            let cursor = b.field.locate(&text, at);
            let (line, row, x) = b.field.row_of(&mut b.fonts, cursor);
            let above: usize = (0..line).map(|l| b.field.rows(&mut b.fonts, l)).sum();
            if above + row >= 5 {
                continue; // scrolled
            }
            let y = (above + row) as f32 * LINE + LINE / 2.0;
            let hit = b.field.position(x / 1.5 + 0.1, y);
            assert_eq!(hit, at, "{:?}", &text[at..]);
        }
    }

    #[test]
    fn scrolling() {
        let text = (0..100)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let mut b = Bench::new(&text);
        assert!(b.field.position(0.0, 1.0) > text.len() - 20);
        b.field.scroll(&mut b.fonts, -100_000.0);
        assert_eq!(b.field.position(0.0, 1.0), 0);
        b.update();
        assert_eq!(
            b.field.position(0.0, 1.0),
            0,
            "looking around does not jump back"
        );
        b.field.scroll(&mut b.fonts, 2.0 * LINE);
        assert_eq!(b.field.position(0.0, 1.0), 4);
        b.editor.insert("x");
        b.update();
        assert!(
            b.field.position(0.0, 1.0) > text.len() - 20,
            "typing shows the cursor"
        );
        b.editor.select_all();
        b.editor.insert("a");
        b.update();
        assert_eq!(b.field.position(0.0, 1.0), 0);
        assert_eq!(b.field.position(150.0, 90.0), 1);
    }

    #[test]
    fn another_text() {
        let mut b = Bench::new("one");
        b.editor = Editor::new("other");
        b.update();
        assert_eq!(b.field.position(190.0, 1.0), 5);
    }

    #[test]
    fn counting_rows() {
        let mut b = Bench::new("one\n\nthree");
        let count = |b: &mut Bench, most| {
            b.field
                .count(&mut b.fonts, &b.editor, KIND, 200.0, 1.5, most)
        };
        assert_eq!((count(&mut b, 9), count(&mut b, 2)), (3, 2));
        b.editor.insert(" four five six seven eight nine ten");
        assert!(count(&mut b, 9) > 3);
        b.update();
        assert_eq!(b.field.position(0.0, 1.0), 0);
    }

    // A field that becomes higher shows the text above again.
    #[test]
    fn growing() {
        let mut b = Bench::new("1\n2\n3\n4\n5\n6");
        assert!(b.field.position(0.0, 1.0) > 0);
        b.field
            .update(&mut b.fonts, &b.editor, KIND, 200.0, 6.0 * LINE, 1.5);
        assert_eq!(b.field.position(0.0, 1.0), 0);
    }

    #[test]
    fn a_single_line_moves_sideways() {
        let mut b = Bench::new(&"word ".repeat(40));
        b.field = Field::single();
        b.update();
        assert!(b.field.position(0.0, 1.0) > 100);
        assert_eq!(b.field.position(199.0, 1.0), 200);
        b.go(Move::Start);
        assert_eq!(b.field.position(0.0, 1.0), 0);
        b.go(Move::End);
        b.editor.select_all();
        b.editor.insert("ab");
        b.update();
        assert_eq!(b.field.position(0.0, 1.0), 0);
    }

    // Reusing unchanged lines must give what a fresh field gives.
    #[test]
    fn random_edits() {
        let mut seed = 11u64;
        let mut roll = |n: usize| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize % n
        };
        let mut b = Bench::new("one\ntwo\nthree");
        for _ in 0..400 {
            b.editor.go(Move::To(roll(60)), roll(3) == 0);
            match roll(4) {
                0 => b.editor.insert(["a\nb", "\n", "\n\n", "ş"][roll(4)]),
                1 => b.editor.erase(Move::Left),
                2 => drop(b.editor.undo()),
                _ => drop(b.down(roll(5) as i32 - 2)),
            }
            b.update();
            let lines: Vec<&str> = b.field.buffer.lines.iter().map(BufferLine::text).collect();
            assert_eq!(lines.join("\n"), b.editor.text());
        }
    }
}
