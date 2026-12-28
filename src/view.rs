//! What the box looks like, and what lies under the pointer.

use crate::app::{App, Tab};
use crate::clock;
use crate::draw::{Canvas, Font, Fonts, Rect, font, text_width};
use crate::field::{Field, LINE};
use crate::icons::Icon;
use crate::rules;
use crate::theme::{Theme, mix};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::SystemTime;
use tiny_skia::Pixmap;

pub const WIDTH: f32 = 632.0;
/// Room for the box and what opens above it.
pub const HEIGHT: f32 = 700.0;
const PAD: f32 = 16.0;
const GAP: f32 = 10.0;
const BAR: f32 = 30.0;
const ROW: f32 = 34.0;
const ROW_GAP: f32 = 2.0;
/// Corner radii by role: the box and what opens over it, what is clicked or
/// written in, and what lies inside a row or is small. Next to the edge of its
/// container a shape gets `max(role, outer radius - gap)`.
const SURFACE: f32 = 10.0;
const CONTROL: f32 = 6.0;
const DETAIL: f32 = 4.0;
/// Rows seen without scrolling, and rows there are at all.
const ROWS: usize = 6;
const ROW_LIMIT: usize = 40;
const PICTURES: usize = 5;
const PICKER_ROW: f32 = 30.0;
const PICKER_ROWS: usize = 8;
const FIELD_PAD: f32 = 10.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Id {
    Field,
    Folder,
    Choice(usize),
    Undo,
    Camera,
    Back,
    Save,
    Tab(Tab),
    Check(String),
    Row(Tab, String),
    Obsidian(Tab, String),
    Trash(Tab, String),
    List,
    /// The box itself, where nothing happens.
    Box,
}

struct Hit {
    area: Rect,
    id: Id,
    tip: &'static str,
}

#[derive(Default)]
struct Picker {
    selected: usize,
    scroll: f32,
}

pub struct View {
    /// The most rows of the list that are shown at once.
    rows: usize,
    pub theme: Theme,
    pub fonts: Fonts,
    pub field: Field,
    hits: Vec<Hit>,
    pub hovered: Option<Id>,
    /// The pointer has rested on something long enough for a tooltip.
    pub show_tip: bool,
    scroll: [f32; 2],
    picker: Option<Picker>,
    /// Loaded pictures; None for those that could not be read.
    pub pictures: HashMap<PathBuf, Option<Pixmap>>,
    /// Pictures that somebody has to load.
    pub wanted: Vec<PathBuf>,
}

impl View {
    pub fn new(theme: Theme, fonts: Fonts) -> Self {
        View {
            rows: ROWS,
            theme,
            fonts,
            field: Field::new(),
            hits: vec![],
            hovered: None,
            show_tip: false,
            scroll: [0.0; 2],
            picker: None,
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

    fn has_lists(app: &App) -> bool {
        !app.tasks.is_empty() || !app.notes.is_empty()
    }

    /// As tall as the open list needs, up to a few rows. Only the lower edge
    /// of the box moves when the tab changes.
    fn list_height(&self, app: &App) -> f32 {
        let len = match app.tab {
            Tab::Notes => app.notes.len(),
            Tab::Tasks => app.tasks.len(),
        };
        let rows = len.clamp(1, self.rows) as f32;
        rows * ROW + (rows - 1.0) * ROW_GAP
    }

    fn field_height(app: &App) -> f32 {
        if app.is_note_open() {
            10.0 * LINE
        } else {
            5.0 * LINE + 6.0
        }
    }

    /// Shows fewer rows where the box would be higher than `room`.
    pub fn fit(&mut self, app: &App, room: f32) {
        self.rows = ROWS;
        while self.rows > 1 && self.box_height(app) > room {
            self.rows -= 1;
        }
    }

    pub fn box_height(&self, app: &App) -> f32 {
        if !app.ready {
            return 2.0 * PAD + 72.0;
        }
        let mut h = 2.0 * PAD + Self::field_height(app) + 2.0 * FIELD_PAD + GAP + BAR;
        if app.heading().is_some() {
            h += 20.0 + GAP;
        }
        if !app.pictures().is_empty() {
            h += 60.0 + GAP;
        }
        if Self::has_lists(app) {
            h += GAP + 1.0 + GAP + BAR + 6.0 + self.list_height(app);
        }
        h
    }

    // Folder picker ---------------------------------------------------------

    pub fn picker_open(&self) -> bool {
        self.picker.is_some()
    }

    pub fn open_picker(&mut self, app: &mut App) {
        app.load_folders();
        let selected = app
            .folders
            .iter()
            .position(|f| f == app.destination())
            .unwrap_or(0);
        self.picker = Some(Picker {
            selected,
            scroll: 0.0,
        });
        self.move_picker(app, 0);
    }

    pub fn close_picker(&mut self) {
        self.picker = None;
    }

    pub fn move_picker(&mut self, app: &App, by: isize) {
        let Some(p) = &mut self.picker else { return };
        p.selected = p
            .selected
            .saturating_add_signed(by)
            .min(app.folders.len().saturating_sub(1));
        let (top, shown) = (
            p.selected as f32 * PICKER_ROW,
            PICKER_ROWS as f32 * PICKER_ROW,
        );
        p.scroll = p.scroll.clamp((top + PICKER_ROW - shown).max(0.0), top);
    }

    pub fn picked<'a>(&self, app: &'a App) -> Option<&'a str> {
        app.folders
            .get(self.picker.as_ref()?.selected)
            .map(String::as_str)
    }

    pub fn wheel(&mut self, app: &App, x: f32, y: f32, by: f32) {
        if let Some(p) = &mut self.picker {
            let most = app.folders.len().saturating_sub(PICKER_ROWS) as f32 * PICKER_ROW;
            p.scroll = (p.scroll + by).clamp(0.0, most);
            return;
        }
        if self.area(&Id::List).is_some_and(|a| a.contains(x, y)) {
            self.scroll[app.tab as usize] += by; // kept in range while drawing
        } else if self.area(&Id::Field).is_some_and(|a| a.contains(x, y)) {
            self.field.scroll(&mut self.fonts, by);
        }
    }

    pub fn field_position(&self, x: f32, y: f32) -> usize {
        let area = self.area(&Id::Field).unwrap_or_default().inset(FIELD_PAD);
        self.field.position(x - area.x, y - area.y)
    }

    // Drawing ---------------------------------------------------------------

    fn is_hovered(&self, id: &Id) -> bool {
        self.hovered.as_ref() == Some(id)
    }

    fn add(&mut self, area: Rect, id: Id, tip: &'static str) {
        self.hits.push(Hit { area, id, tip });
    }

    fn icon_button(
        &mut self,
        c: &mut Canvas,
        icon: Icon,
        area: Rect,
        id: Id,
        tip: &'static str,
        alpha: f32,
    ) {
        let hovered = self.is_hovered(&id);
        if hovered {
            let in_row = matches!(id, Id::Check(_) | Id::Trash(..) | Id::Obsidian(..));
            let radius = if in_row { DETAIL } else { CONTROL };
            c.fill(area, radius, self.theme.fg, 0.1);
        }
        let color = if hovered {
            self.theme.fg
        } else {
            self.theme.dim
        };
        let alpha = if hovered { 1.0 } else { alpha };
        c.icon(
            icon,
            area.x + area.w / 2.0,
            area.y + area.h / 2.0,
            18.0,
            color,
            alpha,
        );
        self.add(area, id, tip);
    }

    /// Draws a text button that ends at `right` and returns where it starts.
    fn button(&mut self, c: &mut Canvas, text: &str, right: f32, y: f32, id: Id) -> f32 {
        let main = id == Id::Save;
        let hovered = self.is_hovered(&id);
        let t = self.theme;
        let f = if main {
            font(14.0, t.on_accent).bold()
        } else {
            font(14.0, if hovered { t.fg } else { t.dim })
        };
        let w = text_width(&mut self.fonts, text, f, c.scale) + if main { 28.0 } else { 20.0 };
        let area = Rect::new(right - w, y, w, BAR);
        if main {
            c.fill(area, CONTROL, t.accent, if hovered { 0.88 } else { 1.0 });
        } else if hovered {
            c.fill(area, CONTROL, t.raised, 1.0);
        }
        let x = area.x + if main { 14.0 } else { 10.0 };
        c.text(&mut self.fonts, text, x, y + BAR / 2.0, w, f);
        self.add(area, id, if main { "Ctrl+Enter" } else { "" });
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
        if !app.ready {
            c.text(
                &mut self.fonts,
                "Obsidian vault not found",
                x,
                y + 12.0,
                w,
                font(15.0, t.fg).bold(),
            );
            let why = format!("There is no .obsidian folder in {}", app.vault().display());
            c.text(&mut self.fonts, &why, x, y + 38.0, w, font(14.0, t.dim));
            let file = crate::config::config_dir().join("config.toml");
            let fix = format!("Set vault = \"…\" in {}", file.display());
            c.text(&mut self.fonts, &fix, x, y + 60.0, w, font(14.0, t.dim));
            return;
        }
        if let Some(heading) = app.heading() {
            let arrow = Rect::new(x - 4.0, y - 5.0, BAR, BAR);
            self.icon_button(c, Icon::Back, arrow, Id::Back, "", 1.0);
            let f = font(14.0, t.accent).bold();
            c.text(&mut self.fonts, heading, x + 32.0, y + 10.0, w - 32.0, f);
            y += 20.0 + GAP;
        }
        let frame = Rect::new(x, y, w, Self::field_height(app) + 2.0 * FIELD_PAD);
        self.draw_field(c, app, frame);
        y += frame.h + GAP;
        y = self.draw_pictures(c, app, x, y);
        self.draw_actions(c, app, x, y, w);
        let bar = y;
        y += BAR;
        if Self::has_lists(app) {
            y += GAP;
            c.fill(Rect::new(x, y, w, 1.0), 0.0, t.line, 0.6);
            y += 1.0 + GAP;
            self.draw_tabs(c, app, x, y);
            y += BAR + 6.0;
            self.draw_list(c, app, Rect::new(x, y, w, self.list_height(app)));
        }
        if self.picker.is_some() {
            self.draw_picker(c, app, x, bar + BAR + 4.0);
        }
        self.draw_tip(c);
    }

    fn draw_field(&mut self, c: &mut Canvas, app: &App, frame: Rect) {
        let t = self.theme;
        c.fill(frame, CONTROL, t.field, 1.0);
        let text = frame.inset(FIELD_PAD);
        self.field
            .update(&mut self.fonts, &app.editor, text.w, text.h, c.scale);
        if app.editor.text().is_empty() {
            let hint = if app.heading().is_some() {
                "Write what's on your mind…"
            } else {
                "Write what's on your mind, or start with + for a task"
            };
            c.text(
                &mut self.fonts,
                hint,
                text.x + 3.0,
                text.y + LINE / 2.0,
                text.w,
                font(15.0, t.faint),
            );
        }
        self.field.draw(c, &mut self.fonts, &app.editor, text, &t);
        self.add(frame, Id::Field, "");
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
        let t = self.theme;
        let mid = y + BAR / 2.0;
        let mut right = self.button(c, "Save", x + w, y, Id::Save) - 6.0;
        self.icon_button(
            c,
            Icon::Camera,
            Rect::new(right - BAR, y, BAR, BAR),
            Id::Camera,
            "Add screenshot",
            1.0,
        );
        right -= BAR + 4.0;
        if app.can_undo() {
            right = self.button(c, "Undo", right, y, Id::Undo) - 4.0;
        }
        // Tasks always go to their own folder.
        let fixed = app.is_task();
        let area = Rect::new(x, y, 170.0, BAR);
        let on = !fixed && (self.is_hovered(&Id::Folder) || self.picker.is_some());
        c.fill(area, CONTROL, t.raised, if on { 1.0 } else { 0.6 });
        let color = if fixed { t.dim } else { t.fg };
        let room = if fixed { 150.0 } else { 128.0 };
        c.text(
            &mut self.fonts,
            app.destination(),
            x + 10.0,
            mid,
            room,
            font(14.0, color),
        );
        if !fixed {
            c.icon(Icon::Chevron, x + 154.0, mid, 14.0, t.dim, 1.0);
            self.add(area, Id::Folder, "");
        }
        let left = x + 180.0;
        let (text, color) = match &app.message {
            Some((text, true)) => (text.clone(), t.error),
            Some((text, false)) => (text.clone(), t.dim),
            None => {
                let (text, task) = app.hint();
                (text, if task { t.accent } else { t.dim })
            }
        };
        c.text(
            &mut self.fonts,
            &text,
            left,
            mid,
            right - left - 4.0,
            font(14.0, color),
        );
    }

    fn draw_tabs(&mut self, c: &mut Canvas, app: &App, x: f32, y: f32) {
        let (open, due) = app.task_counts();
        let due = if due > 0 {
            format!("  ·  {due} due")
        } else {
            String::new()
        };
        let mut x = x;
        for (tab, text) in [
            (Tab::Notes, format!("Notes {}", app.notes.len())),
            (Tab::Tasks, format!("Tasks {open}{due}")),
        ] {
            let id = Id::Tab(tab);
            let t = self.theme;
            let active = app.tab == tab;
            let f = font(
                13.0,
                if active || self.is_hovered(&id) {
                    t.fg
                } else {
                    t.dim
                },
            );
            let w = text_width(&mut self.fonts, &text, f, c.scale) + 20.0;
            let area = Rect::new(x, y, w, BAR);
            if active {
                c.fill(area, CONTROL, t.raised, 1.0);
            }
            c.text(&mut self.fonts, &text, x + 10.0, y + BAR / 2.0, w, f);
            self.add(area, id, "");
            x += w + 4.0;
        }
    }

    fn draw_list(&mut self, c: &mut Canvas, app: &App, area: Rect) {
        let t = self.theme;
        self.add(area, Id::List, "");
        let (items, empty) = match app.tab {
            Tab::Notes => (&app.notes, "No notes here"),
            Tab::Tasks => (&app.tasks, "No tasks"),
        };
        if items.is_empty() {
            c.text(
                &mut self.fonts,
                empty,
                area.x + 10.0,
                area.y + ROW / 2.0,
                area.w,
                font(14.0, t.dim),
            );
            return;
        }
        let shown = items.len().min(ROW_LIMIT);
        let more = items.len() - shown;
        let content = (shown + usize::from(more > 0)) as f32 * (ROW + ROW_GAP) - ROW_GAP;
        let scroll = self.scroll[app.tab as usize].clamp(0.0, (content - area.h).max(0.0));
        self.scroll[app.tab as usize] = scroll;
        c.clip(Some(area));
        let (today, now) = (clock::today(), SystemTime::now());
        let bar = if content > area.h { 8.0 } else { 0.0 };
        for (i, item) in items.iter().take(shown).enumerate() {
            let y = area.y + i as f32 * (ROW + ROW_GAP) - scroll;
            if y + ROW <= area.y || y >= area.y + area.h {
                continue;
            }
            let end = match item.day {
                Some(day) => rules::day_label(day, today),
                None => rules::ago(
                    now.duration_since(item.modified)
                        .map_or(0, |d| d.as_secs() as i64),
                ),
            };
            let late = item.day.is_some_and(|d| d < today) && !item.done;
            self.draw_row(
                c,
                app,
                Rect::new(area.x, y, area.w - bar, ROW),
                area,
                item,
                &end,
                late,
            );
        }
        if more > 0 {
            let y = area.y + shown as f32 * (ROW + ROW_GAP) - scroll + ROW / 2.0;
            c.text(
                &mut self.fonts,
                &format!("{more} more in Obsidian"),
                area.x + 10.0,
                y,
                area.w,
                font(13.0, t.dim),
            );
        }
        if content > area.h {
            let size = (area.h * area.h / content).max(24.0);
            let y = area.y + (area.h - size) * scroll / (content - area.h);
            c.fill(
                Rect::new(area.x + area.w - 4.0, y, 3.0, size),
                1.5,
                t.fg,
                0.25,
            );
        }
        c.clip(None);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_row(
        &mut self,
        c: &mut Canvas,
        app: &App,
        row: Rect,
        list: Rect,
        item: &crate::store::Item,
        end: &str,
        late: bool,
    ) {
        let t = self.theme;
        let tab = app.tab;
        let name = || item.name.clone();
        let alpha = if item.done { 0.6 } else { 1.0 };
        let (mut x, mut right) = (row.x, row.x + row.w);
        let square = |x: f32| Rect::new(x, row.y + 2.0, BAR, BAR);
        let first = self.hits.len();
        // The whole row, so that nothing flickers between the icons above it.
        self.add(row, Id::Row(tab, name()), "");
        let open = app.is_open(tab, &item.name);
        let parts = [
            Id::Row(tab, name()),
            Id::Obsidian(tab, name()),
            Id::Trash(tab, name()),
            Id::Check(name()),
        ];
        let on = self.hovered.as_ref().is_some_and(|h| parts.contains(h));
        if open || on {
            c.fill(row, CONTROL, t.raised, if open { 1.0 } else { 0.7 });
        }
        // What can be done with a row steps back until the row is meant.
        let quiet = if on { 1.0 } else { 0.55 * alpha };
        if tab == Tab::Tasks {
            let (icon, tip) = if item.done {
                (Icon::CircleCheck, "Mark as not done")
            } else {
                (Icon::Circle, "Mark as done")
            };
            self.icon_button(c, icon, square(x), Id::Check(name()), tip, alpha);
            x += BAR + 4.0;
        }
        right -= BAR + 2.0;
        self.icon_button(
            c,
            Icon::Trash,
            square(right),
            Id::Trash(tab, name()),
            "Move to trash",
            quiet,
        );
        right -= BAR + 2.0;
        self.icon_button(
            c,
            Icon::External,
            square(right),
            Id::Obsidian(tab, name()),
            "Open in Obsidian",
            quiet,
        );
        right -= 4.0;
        let area = Rect::new(x, row.y, right - x, row.h);
        let small = Font {
            alpha,
            ..font(13.0, if late { t.error } else { t.dim })
        };
        let w = text_width(&mut self.fonts, end, small, c.scale);
        let mid = row.y + row.h / 2.0;
        c.text(&mut self.fonts, end, right - 10.0 - w, mid, w + 2.0, small);
        let title =
            font(15.0, if open { t.accent } else { t.fg }).alpha(if open { 1.0 } else { alpha });
        c.text(
            &mut self.fonts,
            &item.title,
            x + 10.0,
            mid,
            area.w - w - 32.0,
            title,
        );
        // Only what is seen can be clicked.
        for hit in &mut self.hits[first..] {
            hit.area = hit.area.overlap(&list);
        }
    }

    fn draw_picker(&mut self, c: &mut Canvas, app: &App, x: f32, y: f32) {
        let t = self.theme;
        let Some(Picker { selected, scroll }) = self.picker else {
            return;
        };
        let shown = app.folders.len().min(PICKER_ROWS) as f32;
        let area = Rect::new(x, y, 260.0, shown * PICKER_ROW + 8.0);
        c.framed(area, SURFACE, mix(t.bg, t.raised, 0.6), t.line);
        self.add(area, Id::Box, "");
        let inner = area.inset(4.0);
        c.clip(Some(inner));
        for (i, folder) in app.folders.iter().enumerate() {
            let row = Rect::new(
                inner.x,
                inner.y + i as f32 * PICKER_ROW - scroll,
                inner.w,
                PICKER_ROW,
            );
            let seen = row.overlap(&inner);
            if seen.h <= 0.0 {
                continue;
            }
            if i == selected || self.is_hovered(&Id::Choice(i)) {
                c.fill(row, CONTROL, t.fg, if i == selected { 0.12 } else { 0.06 });
            }
            c.text(
                &mut self.fonts,
                folder,
                row.x + 10.0,
                row.y + PICKER_ROW / 2.0,
                row.w - 34.0,
                font(14.0, t.fg),
            );
            if folder == app.destination() {
                c.icon(
                    Icon::Check,
                    row.x + row.w - 14.0,
                    row.y + PICKER_ROW / 2.0,
                    14.0,
                    t.accent,
                    1.0,
                );
            }
            self.add(seen, Id::Choice(i), "");
        }
        c.clip(None);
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
