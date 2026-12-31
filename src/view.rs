//! What the box looks like, and what lies under the pointer.

use crate::app::{App, Focus, Setting};
use crate::draw::{Canvas, Fonts, Rect, font, text_width};
use crate::field::{Field, Type};
use crate::icons::Icon;
use crate::theme::{Theme, mix};
use std::collections::HashMap;
use std::path::PathBuf;
use tiny_skia::Pixmap;

pub const WIDTH: f32 = 632.0;
/// Room for the box and what opens below it.
pub const HEIGHT: f32 = 800.0;
const BELOW: f32 = 280.0;
const PAD: f32 = 16.0;
const GAP: f32 = 10.0;
const BAR: f32 = 30.0;
const TITLE: f32 = 38.0;
/// Corner radii by role: the box and what opens over it, what is clicked or
/// written in, and what lies inside a row or is small. Next to the edge of its
/// container a shape gets `max(role, outer radius - gap)`.
const SURFACE: f32 = 10.0;
const CONTROL: f32 = 6.0;
const DETAIL: f32 = 4.0;
/// Rows of text in a box that was just opened.
const ROWS: usize = 3;
const PICTURES: usize = 5;
const CHOICE: f32 = 30.0;
const CHOICES: usize = 6;
const FIELD_PAD: f32 = 10.0;
/// The letters of title and text.
const LETTERS: Type = Type {
    size: 15.0,
    line: 22.0,
};
const MESSAGE: f32 = 26.0;
const TAG_INPUT: f32 = 130.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Id {
    Field,
    Title,
    Tags,
    /// A chosen tag, which a click takes away.
    Tag(String),
    Choice(usize),
    Settings,
    Setting(Setting),
    Camera,
    Save,
    /// The box itself, where nothing happens.
    Box,
}

struct Hit {
    area: Rect,
    id: Id,
    tip: &'static str,
}

#[derive(Default)]
struct Panel {
    /// What the arrow keys have reached.
    marked: Option<usize>,
}

pub struct View {
    /// Rows of text that are shown.
    rows: usize,
    /// How far down things may be drawn, seen from the top of the box.
    room: f32,
    pub theme: Theme,
    pub fonts: Fonts,
    pub field: Field,
    pub title: Field,
    tag: Field,
    hits: Vec<Hit>,
    pub hovered: Option<Id>,
    /// The pointer has rested on something long enough for a tooltip.
    pub show_tip: bool,
    /// The first tag in the list, and the marked one it was chosen for.
    first: usize,
    marked: Option<usize>,
    panel: Option<Panel>,
    /// Loaded pictures; None for those that could not be read.
    pub pictures: HashMap<PathBuf, Option<Pixmap>>,
    /// Pictures that somebody has to load.
    pub wanted: Vec<PathBuf>,
}

impl View {
    pub fn new(theme: Theme, fonts: Fonts) -> Self {
        View {
            rows: ROWS,
            room: HEIGHT,
            theme,
            fonts,
            field: Field::new(),
            title: Field::single(),
            tag: Field::single(),
            hits: vec![],
            hovered: None,
            show_tip: false,
            first: 0,
            marked: None,
            panel: None,
            pictures: HashMap::new(),
            wanted: vec![],
        }
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<&Id> {
        self.hits
            .iter()
            .rev()
            .find(|h| h.area.contains(x, y))
            .map(|h| &h.id)
    }

    pub fn area(&self, id: &Id) -> Option<Rect> {
        self.hits.iter().rev().find(|h| h.id == *id).map(|h| h.area)
    }

    pub fn has_tip(&self) -> bool {
        self.hovered
            .as_ref()
            .is_some_and(|id| self.hits.iter().any(|h| h.id == *id && !h.tip.is_empty()))
    }

    // Size --------------------------------------------------------------------

    /// The highest the box gets on a screen: half of it.
    fn most(screen: f32) -> f32 {
        (screen / 2.0).min(HEIGHT - BELOW)
    }

    /// Where the box begins. It grows downwards from there, and is in the
    /// middle of the screen when it cannot grow any more.
    pub fn top(screen: f32) -> f32 {
        ((screen - Self::most(screen)) / 2.0).max(0.0)
    }

    /// Gives the text as many rows as it needs, as far as the screen allows.
    pub fn fit(&mut self, app: &App, screen: f32, top: f32, scale: f32) {
        self.room = (screen - top).min(HEIGHT);
        self.rows = ROWS;
        let kind = LETTERS;
        let free = Self::most(screen) - self.box_height(app);
        let most = ROWS + (free / kind.line).max(0.0) as usize;
        let w = WIDTH - 2.0 * (PAD + FIELD_PAD);
        let rows = self
            .field
            .count(&mut self.fonts, &app.text, kind, w, scale, most);
        self.rows = rows.max(ROWS);
    }

    pub fn box_height(&self, app: &App) -> f32 {
        if !app.ready {
            return 2.0 * PAD + 84.0;
        }
        let mut h = 2.0 * PAD + self.field_height() + GAP + BAR;
        if !app.pictures().is_empty() {
            h += 60.0 + GAP;
        }
        if app.message.is_some() {
            h += MESSAGE;
        }
        h
    }

    /// Title and text together.
    fn field_height(&self) -> f32 {
        TITLE + 1.0 + self.rows as f32 * LETTERS.line + 2.0 * FIELD_PAD
    }

    // Tag list and settings ---------------------------------------------------

    fn choices_shown(&self, y: f32) -> usize {
        (((self.room - y - 14.0) / CHOICE) as usize).clamp(2, CHOICES)
    }

    pub fn panel_open(&self) -> bool {
        self.panel.is_some()
    }

    pub fn open_panel(&mut self, app: &mut App) {
        app.load_vaults();
        self.panel = Some(Panel::default());
    }

    pub fn close_panel(&mut self) {
        self.panel = None;
    }

    pub fn mark_setting(&mut self, app: &App, by: isize) {
        let Some(panel) = &mut self.panel else { return };
        let last = app.settings().len() - 1;
        panel.marked = Some(match panel.marked {
            None => 0,
            Some(at) => at.saturating_add_signed(by).min(last),
        });
    }

    pub fn marked_setting(&self, app: &App) -> Option<Setting> {
        app.settings().get(self.panel.as_ref()?.marked?).copied()
    }

    pub fn wheel(&mut self, app: &App, x: f32, y: f32, by: f32) {
        match self.hit(x, y) {
            Some(Id::Choice(_)) => {
                let last = app.choices().len().saturating_sub(CHOICES);
                let step = if by < 0.0 { -1 } else { 1 };
                self.first = self.first.saturating_add_signed(step).min(last);
            }
            Some(Id::Field) => self.field.scroll(&mut self.fonts, by),
            _ => {}
        }
    }

    /// The place in the text or the title under a point.
    pub fn position(&self, id: &Id, x: f32, y: f32) -> usize {
        let area = self.area(id).unwrap_or_default();
        let field = match id {
            Id::Title => &self.title,
            Id::Tags => &self.tag,
            _ => &self.field,
        };
        let below = if *id == Id::Field { FIELD_PAD } else { 0.0 };
        field.position(x - area.x - FIELD_PAD, y - area.y - below)
    }

    // Drawing -----------------------------------------------------------------

    fn is_hovered(&self, id: &Id) -> bool {
        self.hovered.as_ref() == Some(id)
    }

    fn add(&mut self, area: Rect, id: Id, tip: &'static str) {
        self.hits.push(Hit { area, id, tip });
    }

    fn icon_button(&mut self, c: &mut Canvas, icon: Icon, area: Rect, id: Id, tip: &'static str) {
        let on = self.is_hovered(&id) || (id == Id::Settings && self.panel.is_some());
        let t = self.theme;
        if on {
            c.fill(area, CONTROL, t.fg, 0.1);
        }
        let (x, y) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
        c.icon(icon, x, y, 18.0, if on { t.fg } else { t.dim }, 1.0);
        self.add(area, id, tip);
    }

    /// Draws the main button so that it ends at `right`; returns where it starts.
    fn button(
        &mut self,
        c: &mut Canvas,
        text: &str,
        right: f32,
        y: f32,
        id: Id,
        tip: &'static str,
    ) -> f32 {
        let t = self.theme;
        let f = font(14.0, t.on_accent).bold();
        let w = text_width(&mut self.fonts, text, f, c.scale) + 28.0;
        let area = Rect::new(right - w, y, w, BAR);
        let alpha = if self.is_hovered(&id) { 0.88 } else { 1.0 };
        c.fill(area, CONTROL, t.accent, alpha);
        c.text(&mut self.fonts, text, area.x + 14.0, y + BAR / 2.0, w, f);
        self.add(area, id, tip);
        area.x
    }

    /// Draws the whole box; the canvas is `WIDTH` by `HEIGHT`.
    pub fn draw(&mut self, c: &mut Canvas, app: &App) {
        self.hits.clear();
        let t = self.theme;
        let whole = Rect::new(0.0, 0.0, WIDTH, self.box_height(app));
        if c.origin > 0.0 {
            c.shadow(whole, SURFACE);
        }
        c.framed(whole, SURFACE, t.bg, t.line);
        self.add(whole, Id::Box, "");
        let (x, w) = (PAD, WIDTH - 2.0 * PAD);
        let mut y = PAD;
        if app.ready {
            let frame = Rect::new(x, y, w, self.field_height());
            self.draw_field(c, app, frame);
            y += frame.h + GAP;
            y = self.draw_pictures(c, app, x, y);
            self.draw_actions(c, app, x, y, w);
            if let Some(message) = &app.message {
                let (at, f) = (y + BAR + MESSAGE / 2.0 + 4.0, font(14.0, t.error));
                c.text(&mut self.fonts, message, x + 2.0, at, w - 4.0, f);
            }
        } else {
            self.draw_no_vault(c, app, x, y, w);
            y = whole.h - PAD - BAR;
        }
        if self.panel.is_some() {
            self.draw_panel(c, app, x + w, y + BAR + 4.0);
        }
        self.draw_tip(c);
    }

    fn draw_no_vault(&mut self, c: &mut Canvas, app: &App, x: f32, y: f32, w: f32) {
        let t = self.theme;
        let mut line = |text: &str, y: f32, f| {
            c.text(&mut self.fonts, text, x, y, w, f);
        };
        line(
            "Obsidian vault not found",
            y + 12.0,
            font(15.0, t.fg).bold(),
        );
        let why = format!("There is no .obsidian folder in {}", app.vault().display());
        line(&why, y + 36.0, font(14.0, t.dim));
        if app.vaults.is_empty() {
            let file = crate::config::config_dir().join("config.toml");
            let fix = format!("Set vault = \"…\" in {}", file.display());
            line(&fix, y + 60.0, font(14.0, t.dim));
        } else {
            self.button(c, "Choose a vault", x + w, y + 54.0, Id::Settings, "");
        }
    }

    fn draw_field(&mut self, c: &mut Canvas, app: &App, frame: Rect) {
        let t = self.theme;
        let kind = LETTERS;
        c.fill(frame, CONTROL, t.field, 1.0);
        let (x, w) = (frame.x + FIELD_PAD, frame.w - 2.0 * FIELD_PAD);

        let bar = Rect::new(frame.x, frame.y, frame.w, TITLE);
        let mid = bar.y + TITLE / 2.0;
        let line = Rect::new(x, mid - kind.line / 2.0, w, kind.line);
        let scale = c.scale;
        let (fonts, title) = (&mut self.fonts, &app.title);
        self.title.update(fonts, title, kind, w, line.h, scale);
        let focused = app.focus == Focus::Title;
        self.title.draw(c, fonts, title, line, &t, focused);
        // The name comes from the text, or gets a number because it is taken.
        let faint = font(kind.size, t.faint);
        let name = app.name();
        if title.text().is_empty() {
            let name = name.map_or("Title".into(), |n| n.name);
            c.text(fonts, &name, x + 3.0, mid, w - 3.0, faint);
        } else if let Some(name) = name.filter(|n| !n.number.is_empty()) {
            let at = self.title.width() + 5.0;
            let number = name.number.trim();
            if at < w - 24.0 {
                c.text(fonts, number, x + at, mid, w - at, faint);
            }
        }
        self.add(bar, Id::Title, "");
        c.fill(Rect::new(x, bar.y + TITLE, w, 1.0), 0.0, t.line, 0.7);

        let top = bar.y + TITLE + 1.0;
        let below = Rect::new(frame.x, top, frame.w, frame.y + frame.h - top);
        let area = below.inset(FIELD_PAD);
        let (fonts, text) = (&mut self.fonts, &app.text);
        self.field.update(fonts, text, kind, area.w, area.h, scale);
        if text.text().is_empty() {
            let mid = area.y + kind.line / 2.0;
            let hint = "Write what's on your mind…";
            c.text(fonts, hint, area.x + 3.0, mid, area.w, faint);
        }
        let focused = app.focus == Focus::Text;
        self.field.draw(c, fonts, text, area, &t, focused);
        self.add(below, Id::Field, "");
    }

    fn draw_pictures(&mut self, c: &mut Canvas, app: &App, x: f32, y: f32) -> f32 {
        let paths = app.pictures();
        if paths.is_empty() {
            return y;
        }
        for (i, path) in paths.into_iter().take(PICTURES).enumerate() {
            let area = Rect::new(x + i as f32 * 104.0, y, 96.0, 60.0);
            c.fill(area, CONTROL, self.theme.raised, 1.0);
            match self.pictures.get(&path) {
                Some(Some(picture)) => c.picture(picture, area, CONTROL),
                Some(None) => {}
                None if self.wanted.contains(&path) => {}
                None => self.wanted.push(path),
            }
        }
        y + 60.0 + GAP
    }

    fn draw_actions(&mut self, c: &mut Canvas, app: &App, x: f32, y: f32, w: f32) {
        let tip = "Ctrl+Enter";
        let mut right = self.button(c, "Save", x + w, y, Id::Save, tip) - 6.0 - BAR;
        let square = |x: f32| Rect::new(x, y, BAR, BAR);
        let tip = "Add screenshot";
        self.icon_button(c, Icon::Camera, square(right), Id::Camera, tip);
        right -= BAR + 2.0;
        let tip = "Settings   Ctrl+,";
        self.icon_button(c, Icon::Settings, square(right), Id::Settings, tip);
        self.draw_tags(c, app, x, y, right - GAP);
    }

    fn draw_tags(&mut self, c: &mut Canvas, app: &App, x: f32, y: f32, right: f32) {
        const MOST: f32 = 150.0;
        let t = self.theme;
        let mid = y + BAR / 2.0;
        let writing = app.focus == Focus::Tags || !app.typed.text().is_empty();
        let f = font(14.0, t.fg);
        let label = font(14.0, t.dim);
        let button = text_width(&mut self.fonts, "Tag", label, c.scale) + 38.0;
        let mut room = right - x - if writing { TAG_INPUT } else { button };
        // The last tags are shown when there is no room for all.
        let mut widths: Vec<f32> = Vec::new();
        for tag in app.tags.iter().rev() {
            let w = text_width(&mut self.fonts, tag, f, c.scale).min(MOST) + 36.0;
            let more = if widths.len() + 1 < app.tags.len() {
                40.0
            } else {
                0.0
            };
            if w + 6.0 + more > room {
                break;
            }
            room -= w + 6.0;
            widths.push(w);
        }
        let hidden = app.tags.len() - widths.len();
        let mut x = x;
        if hidden > 0 {
            c.text(&mut self.fonts, &format!("+{hidden}"), x, mid, 34.0, label);
            x += 34.0;
        }
        for (tag, w) in app.tags[hidden..].iter().zip(widths.iter().rev()) {
            let area = Rect::new(x, y, *w, BAR);
            let id = Id::Tag(tag.clone());
            let on = self.is_hovered(&id);
            c.fill(area, CONTROL, t.raised, 1.0);
            c.text(&mut self.fonts, tag, x + 10.0, mid, MOST, f);
            let color = if on { t.fg } else { t.dim };
            c.icon(Icon::Close, x + w - 15.0, mid, 14.0, color, 1.0);
            self.add(area, id, "Remove tag");
            x += w + 6.0;
        }
        if !writing {
            let area = Rect::new(x, y, button, BAR);
            let on = self.is_hovered(&Id::Tags);
            let color = if on { t.fg } else { t.dim };
            c.fill(area, CONTROL, t.raised, if on { 1.0 } else { 0.6 });
            c.icon(Icon::Plus, x + 16.0, mid, 14.0, color, 1.0);
            c.text(
                &mut self.fonts,
                "Tag",
                x + 28.0,
                mid,
                40.0,
                font(14.0, color),
            );
            self.add(area, Id::Tags, "");
            return;
        }
        let area = Rect::new(x, y, TAG_INPUT, BAR);
        c.framed(area, CONTROL, t.field, t.line);
        let kind = Type {
            size: 14.0,
            line: 20.0,
        };
        let w = area.w - 2.0 * FIELD_PAD;
        let line = Rect::new(x + FIELD_PAD, mid - kind.line / 2.0, w, kind.line);
        let (fonts, typed) = (&mut self.fonts, &app.typed);
        self.tag.update(fonts, typed, kind, w, line.h, c.scale);
        if typed.text().is_empty() {
            c.text(fonts, "Tag", line.x + 3.0, mid, w, font(14.0, t.faint));
        }
        let focused = app.focus == Focus::Tags;
        self.tag.draw(c, fonts, typed, line, &t, focused);
        self.add(area, Id::Tags, "");
        if focused {
            self.draw_choices(c, app, x, y + BAR + 4.0);
        }
    }

    fn draw_choices(&mut self, c: &mut Canvas, app: &App, x: f32, y: f32) {
        let t = self.theme;
        let choices = app.choices();
        let note = match app.typed.text().trim() {
            "" if app.tags.is_empty() => "No tags yet, type one",
            "" => "No other tags",
            _ => "A tag needs a letter",
        };
        let most = self.choices_shown(y);
        let shown = choices.len().clamp(1, most);
        self.first = self.first.min(choices.len().saturating_sub(shown));
        if self.marked != app.marked {
            self.marked = app.marked;
            let at = app.marked.unwrap_or(0);
            self.first = self.first.clamp((at + 1).saturating_sub(shown), at);
        }
        let area = Rect::new(x, y, 220.0, shown as f32 * CHOICE + 8.0);
        c.framed(area, SURFACE, mix(t.bg, t.raised, 0.6), t.line);
        self.add(area, Id::Box, "");
        let inner = area.inset(4.0);
        if choices.is_empty() {
            let mid = inner.y + CHOICE / 2.0;
            c.text(
                &mut self.fonts,
                note,
                inner.x + 10.0,
                mid,
                inner.w - 14.0,
                font(14.0, t.dim),
            );
            return;
        }
        let rows = choices.iter().enumerate().skip(self.first).take(shown);
        for (row, (i, choice)) in rows.enumerate() {
            let y = inner.y + row as f32 * CHOICE;
            let area = Rect::new(inner.x, y, inner.w, CHOICE);
            self.draw_mark(c, area, app.marked == Some(i), &Id::Choice(i));
            let (mut x, mid) = (area.x + 10.0, y + CHOICE / 2.0);
            if choice.new {
                c.icon(Icon::Plus, x + 6.0, mid, 14.0, t.accent, 1.0);
                x += 20.0;
            }
            let w = area.x + area.w - x - 14.0;
            c.text(&mut self.fonts, &choice.tag, x, mid, w, font(14.0, t.fg));
            self.add(area, Id::Choice(i), "");
        }
        if choices.len() > shown {
            let size = (inner.h * shown as f32 / choices.len() as f32).max(16.0);
            let way = self.first as f32 / (choices.len() - shown) as f32;
            let y = inner.y + (inner.h - size) * way;
            let bar = Rect::new(inner.x + inner.w - 4.0, y, 3.0, size);
            c.fill(bar, 1.5, t.fg, 0.25);
        }
    }

    fn draw_mark(&self, c: &mut Canvas, area: Rect, marked: bool, id: &Id) {
        let alpha = match (marked, self.is_hovered(id)) {
            (true, _) => 0.12,
            (_, true) => 0.06,
            _ => return,
        };
        c.fill(area, CONTROL, self.theme.fg, alpha);
    }

    fn draw_panel(&mut self, c: &mut Canvas, app: &App, right: f32, y: f32) {
        const W: f32 = 320.0;
        const LABEL: f32 = 26.0;
        let t = self.theme;
        let vaults = app.vaults.len();
        let list = if vaults > 0 {
            LABEL + vaults as f32 * CHOICE + 8.0
        } else {
            0.0
        };
        let h = 2.0 * 8.0 + list + BAR;
        // Rather over the box than beyond the edge of the screen.
        let y = y.min(self.room - h - 6.0).max(0.0);
        let area = Rect::new(right - W, y, W, h);
        c.framed(area, SURFACE, mix(t.bg, t.raised, 0.6), t.line);
        self.add(area, Id::Box, "");
        let marked = self.marked_setting(app);
        let inner = area.inset(8.0);
        let (x, mut y) = (inner.x, inner.y);
        let small = font(13.0, t.dim);
        if vaults > 0 {
            let mid = y + LABEL / 2.0;
            c.text(&mut self.fonts, "Vault", x + 8.0, mid, 200.0, small);
            y += LABEL;
        }
        for (i, path) in app.vaults.iter().enumerate() {
            let setting = Setting::Vault(i);
            let row = Rect::new(x, y, inner.w, CHOICE);
            let mid = y + CHOICE / 2.0;
            self.draw_mark(c, row, marked == Some(setting), &Id::Setting(setting));
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let f = font(14.0, t.fg);
            c.text(&mut self.fonts, &name, x + 8.0, mid, inner.w - 40.0, f);
            if app.is_set(setting) {
                let x = x + inner.w - 16.0;
                c.icon(Icon::Check, x, mid, 14.0, t.accent, 1.0);
            }
            self.add(row, Id::Setting(setting), "");
            y += CHOICE;
        }
        if vaults > 0 {
            y += 8.0;
        }
        let mid = y + BAR / 2.0;
        c.text(&mut self.fonts, "Notification", x + 8.0, mid, 110.0, small);
        let mut right = x + inner.w;
        for (text, on) in [("Off", false), ("On", true)] {
            let setting = Setting::Notify(on);
            let id = Id::Setting(setting);
            let set = app.is_set(setting);
            let color = if set || self.is_hovered(&id) {
                t.fg
            } else {
                t.dim
            };
            let f = font(13.0, color);
            let w = text_width(&mut self.fonts, text, f, c.scale) + 20.0;
            let area = Rect::new(right - w, y, w, BAR);
            if set {
                c.fill(area, CONTROL, t.accent, 0.25);
            }
            self.draw_mark(c, area, marked == Some(setting), &id);
            c.text(&mut self.fonts, text, area.x + 10.0, mid, w, f);
            self.add(area, id, "");
            right -= w + 2.0;
        }
    }

    fn draw_tip(&mut self, c: &mut Canvas) {
        if !self.show_tip {
            return;
        }
        let Some(hit) = self
            .hits
            .iter()
            .rev()
            .find(|h| Some(&h.id) == self.hovered.as_ref())
        else {
            return;
        };
        if hit.tip.is_empty() {
            return;
        }
        let (tip, at) = (hit.tip, hit.area);
        let t = self.theme;
        let f = font(13.0, t.fg);
        let w = text_width(&mut self.fonts, tip, f, c.scale) + 16.0;
        let x = (at.x + at.w / 2.0 - w / 2.0).clamp(6.0, WIDTH - w - 6.0);
        let area = Rect::new(x, at.y - 28.0, w, 24.0);
        c.framed(area, DETAIL, t.raised, t.line);
        c.text(&mut self.fonts, tip, x + 8.0, area.y + 12.0, w, f);
    }
}

/// Reads a picture and makes it just large enough for its place.
pub fn load_picture(path: &std::path::Path, scale: f32) -> Option<Pixmap> {
    let reader = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?;
    let picture = reader.decode().ok()?;
    let (w, h) = ((96.0 * scale) as u32, (60.0 * scale) as u32);
    let small = if picture.width() > w || picture.height() > h {
        picture.resize_to_fill(w, h, image::imageops::FilterType::Triangle)
    } else {
        picture
    };
    let rgba = small.to_rgba8();
    let mut out = Pixmap::new(rgba.width(), rgba.height())?;
    for (to, from) in out.pixels_mut().iter_mut().zip(rgba.pixels()) {
        let [r, g, b, a] = from.0;
        *to = tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
    }
    Some(out)
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
