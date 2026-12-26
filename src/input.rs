//! What keys and the pointer do.

use crate::app::App;
use crate::draw::Rect;
use crate::editor::Move;
use crate::field::LINE;
use crate::view::{Id, View};
use std::time::{Duration, Instant};
use xkbcommon::xkb::Keysym;

const DOUBLE_CLICK: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Clip {
    Copy,
    Cut,
    Paste,
}

/// One key press; returns what the clipboard has to do.
pub fn key(
    app: &mut App,
    view: &mut View,
    sym: Keysym,
    ctrl: bool,
    shift: bool,
    text: &str,
) -> Option<Clip> {
    if view.picker_open() {
        match sym {
            Keysym::Escape => view.close_picker(),
            Keysym::Up => view.move_picker(app, -1),
            Keysym::Down => view.move_picker(app, 1),
            Keysym::Return | Keysym::KP_Enter => pick(app, view),
            _ => {}
        }
        return None;
    }
    let vertical = |app: &mut App, view: &mut View, lines: i32| {
        let to = view.field.vertical(&mut view.fonts, &app.editor, lines);
        app.editor.go(to, shift);
    };
    match sym {
        Keysym::Up if !ctrl => {
            return {
                let _: () = vertical(app, view, -1);
                none(())
            };
        }
        Keysym::Down if !ctrl => {
            return {
                let _: () = vertical(app, view, 1);
                none(())
            };
        }
        Keysym::Page_Up => {
            let page = view.field.page();
            return {
                let _: () = vertical(app, view, -page);
                none(())
            };
        }
        Keysym::Page_Down => {
            let page = view.field.page();
            return {
                let _: () = vertical(app, view, page);
                none(())
            };
        }
        _ => view.field.forget_column(),
    }
    match (sym, ctrl) {
        (Keysym::Escape, _) => app.back(),
        (Keysym::Return | Keysym::KP_Enter, true) => app.submit(),
        (Keysym::Return | Keysym::KP_Enter, false) => app.edit(|e| e.insert("\n")),
        (Keysym::Tab, false) => app.edit(|e| e.insert("\t")),
        (Keysym::BackSpace, _) => {
            app.edit(|e| e.erase(if ctrl { Move::WordLeft } else { Move::Left }))
        }
        (Keysym::Delete, _) if shift && !ctrl => return Some(Clip::Cut),
        (Keysym::Delete, _) => {
            app.edit(|e| e.erase(if ctrl { Move::WordRight } else { Move::Right }))
        }
        (Keysym::Insert, false) if shift => return Some(Clip::Paste),
        (Keysym::Insert, true) => return Some(Clip::Copy),
        (Keysym::Left, _) => app
            .editor
            .go(if ctrl { Move::WordLeft } else { Move::Left }, shift),
        (Keysym::Right, _) => app
            .editor
            .go(if ctrl { Move::WordRight } else { Move::Right }, shift),
        (Keysym::Home, true) => app.editor.go(Move::Start, shift),
        (Keysym::End, true) => app.editor.go(Move::End, shift),
        (Keysym::Home | Keysym::End, false) => {
            let to = view
                .field
                .edge(&mut view.fonts, &app.editor, sym == Keysym::End);
            app.editor.go(to, shift);
        }
        (_, true) => match sym.key_char().map(|c| c.to_ascii_lowercase()) {
            Some('a') => app.editor.select_all(),
            Some('c') => return Some(Clip::Copy),
            Some('x') => return Some(Clip::Cut),
            Some('v') => return Some(Clip::Paste),
            Some('z') if shift => app.edit(|e| _ = e.redo()),
            Some('z') => app.edit(|e| _ = e.undo()),
            Some('y') => app.edit(|e| _ = e.redo()),
            _ => {}
        },
        (_, false) => {
            if !text.is_empty() && !text.chars().any(char::is_control) {
                app.edit(|e| e.insert(text));
            }
        }
    }
    None
}

fn none<T>((): ()) -> Option<T> {
    None
}

fn pick(app: &mut App, view: &mut View) {
    if let Some(folder) = view.picked(app).map(String::from) {
        app.choose_folder(&folder);
    }
    view.close_picker();
}

#[derive(Default)]
pub struct Mouse {
    pub x: f32,
    pub y: f32,
    /// What the button went down on; the inner None is outside the box.
    pressed: Option<Option<Id>>,
    last: Option<(Instant, f32, f32)>,
    clicks: u32,
}

impl Mouse {
    /// Returns whether something has to be drawn again.
    pub fn moved(&mut self, app: &mut App, view: &mut View, x: f32, y: f32) -> bool {
        (self.x, self.y) = (x, y);
        if self.pressed == Some(Some(Id::Field)) {
            if self.clicks == 1 {
                let area = view.area(&Id::Field).unwrap_or_default();
                drag_scroll(view, area, y);
                let at = view.field_position(x, y);
                app.editor.go(Move::To(at), true);
            }
            return true;
        }
        let now = view.hit(x, y).cloned();
        let changed = now != view.hovered;
        if changed {
            view.hovered = now;
            view.show_tip = false;
        }
        changed
    }

    pub fn left(&mut self, view: &mut View) {
        self.pressed = None;
        view.hovered = None;
        view.show_tip = false;
    }

    pub fn press(&mut self, app: &mut App, view: &mut View, shift: bool) {
        view.show_tip = false;
        let id = view.hit(self.x, self.y).cloned();
        if view.picker_open() && !matches!(id, Some(Id::Choice(_))) {
            view.close_picker();
            self.pressed = None;
            return;
        }
        if id == Some(Id::Field) {
            let near = |(at, x, y): &(Instant, f32, f32)| {
                at.elapsed() < DOUBLE_CLICK && (x - self.x).abs() < 5.0 && (y - self.y).abs() < 5.0
            };
            self.clicks = if self.last.as_ref().is_some_and(near) {
                self.clicks % 3 + 1
            } else {
                1
            };
            self.last = Some((Instant::now(), self.x, self.y));
            let at = view.field_position(self.x, self.y);
            view.field.forget_column();
            match self.clicks {
                1 => app.editor.go(Move::To(at), shift),
                2 => app.editor.select_word(at),
                _ => app.editor.select_line(at),
            }
        }
        self.pressed = Some(id);
    }

    pub fn release(&mut self, app: &mut App, view: &mut View) {
        let Some(pressed) = self.pressed.take() else {
            return;
        };
        if view.hit(self.x, self.y) != pressed.as_ref() {
            return;
        }
        let Some(id) = pressed else {
            app.close();
            return;
        };
        match id {
            Id::Field | Id::List | Id::Box => {}
            Id::Folder => view.open_picker(app),
            Id::Choice(i) => {
                if let Some(folder) = app.folders.get(i).cloned() {
                    app.choose_folder(&folder);
                }
                view.close_picker();
            }
            Id::Undo => app.undo(),
            Id::Camera => app.capture(),
            Id::Back => app.back(),
            Id::Save => app.submit(),
            Id::Tab(tab) => app.show_tab(tab),
            Id::Check(name) => app.toggle_task(&name),
            Id::Row(tab, name) => app.open(tab, &name),
            Id::Obsidian(tab, name) => app.open_in_obsidian(tab, &name),
            Id::Trash(tab, name) => app.delete(tab, &name),
        }
    }
}

/// Dragging past an edge of the field shows what lies there.
fn drag_scroll(view: &mut View, area: Rect, y: f32) {
    if y < area.y {
        view.field.scroll(&mut view.fonts, -LINE);
    } else if y > area.y + area.h {
        view.field.scroll(&mut view.fonts, LINE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Effect, Tab};
    use crate::config::Config;
    use crate::draw::{Canvas, Fonts};
    use crate::store::tests::Temp;
    use crate::theme::Theme;
    use crate::view::{HEIGHT, WIDTH};
    use std::fs;

    struct Bench {
        dir: Temp,
        app: App,
        view: View,
        mouse: Mouse,
    }

    impl Bench {
        fn new() -> Self {
            let dir = Temp::new();
            for sub in [
                "vault/.obsidian",
                "vault/Quick/Notes",
                "vault/Quick/Tasks",
                "vault/Other",
            ] {
                fs::create_dir_all(dir.0.join(sub)).unwrap();
            }
            fs::write(dir.0.join("vault/Quick/Notes/n.md"), "note").unwrap();
            fs::write(dir.0.join("vault/Quick/Tasks/t.md"), "").unwrap();
            let config = Config::parse(
                &format!("vault = \"{}\"", dir.0.join("vault").display()),
                &dir.0,
            );
            let app = App::new(config, dir.0.join("state"), dir.0.join("Trash"));
            let mut b = Bench {
                dir,
                app,
                view: View::new(Theme::default(), Fonts::new("").unwrap()),
                mouse: Mouse::default(),
            };
            b.draw();
            b
        }

        fn draw(&mut self) {
            self.view.draw(
                &mut Canvas::new(WIDTH, HEIGHT, 1.0, 0.0).unwrap(),
                &self.app,
            );
        }

        fn key(&mut self, sym: Keysym, ctrl: bool, shift: bool) -> Option<Clip> {
            let text = if ctrl {
                String::new()
            } else {
                sym.key_char().map(String::from).unwrap_or_default()
            };
            let clip = key(&mut self.app, &mut self.view, sym, ctrl, shift, &text);
            self.draw();
            clip
        }

        fn write(&mut self, text: &str) {
            for c in text.chars() {
                self.key(
                    if c == '\n' {
                        Keysym::Return
                    } else {
                        Keysym::from_char(c)
                    },
                    false,
                    false,
                );
            }
        }

        fn click_at(&mut self, x: f32, y: f32) {
            self.mouse.moved(&mut self.app, &mut self.view, x, y);
            self.mouse.press(&mut self.app, &mut self.view, false);
            self.mouse.release(&mut self.app, &mut self.view);
            self.draw();
        }

        fn click(&mut self, id: &Id) {
            let a = self
                .view
                .area(id)
                .unwrap_or_else(|| panic!("{id:?} is not shown"));
            self.click_at(a.x + a.w / 2.0, a.y + a.h / 2.0);
        }

        fn text(&self) -> &str {
            self.app.editor.text()
        }
    }

    #[test]
    fn writing() {
        let mut b = Bench::new();
        b.write("süt al\nekmek");
        assert_eq!(b.text(), "süt al\nekmek");
        b.key(Keysym::Up, false, false);
        b.write("X");
        let first = b.text().lines().next().unwrap().to_string();
        assert!(
            first.len() == "süt al".len() + 1 && first.replace('X', "") == "süt al",
            "{first}"
        );
        b.key(Keysym::End, true, false);
        b.key(Keysym::BackSpace, true, false);
        assert!(b.text().ends_with('\n'));
        b.key(Keysym::z, true, false);
        assert!(b.text().ends_with("ekmek"));
        b.key(Keysym::Z, true, true);
        assert!(b.text().ends_with('\n'));
        b.key(Keysym::a, true, false);
        assert_eq!(b.key(Keysym::c, true, false), Some(Clip::Copy));
        assert_eq!(b.key(Keysym::x, true, false), Some(Clip::Cut));
        assert_eq!(b.key(Keysym::v, true, false), Some(Clip::Paste));
        b.key(Keysym::Delete, false, false);
        assert_eq!(b.text(), "");
        b.key(Keysym::F1, false, false);
        b.key(Keysym::b, true, false);
        assert_eq!(b.text(), "");
    }

    #[test]
    fn saving_and_closing() {
        let mut b = Bench::new();
        b.write("hello");
        b.key(Keysym::Return, true, false);
        assert!(matches!(
            b.app.effects[..],
            [Effect::Notify { .. }, Effect::Close]
        ));
        assert!(b.dir.0.join("vault/Quick/Notes/hello.md").exists());
        b.app.effects.clear();
        b.key(Keysym::Escape, false, false);
        assert_eq!(b.app.effects, [Effect::Close]);
    }

    #[test]
    fn clicking_rows() {
        let mut b = Bench::new();
        b.click(&Id::Row(Tab::Notes, "n.md".into()));
        assert_eq!(b.text(), "note");
        b.click(&Id::Back);
        assert_eq!(b.text(), "");
        b.click(&Id::Tab(Tab::Tasks));
        b.click(&Id::Check("t.md".into()));
        assert!(b.app.tasks[0].done);
        b.click(&Id::Undo);
        assert!(!b.app.tasks[0].done);
        b.click(&Id::Trash(Tab::Tasks, "t.md".into()));
        assert!(b.app.tasks.is_empty());
        b.click(&Id::Undo);
        b.click(&Id::Camera);
        assert_eq!(b.app.effects, [Effect::Capture]);
        b.app.effects.clear();
        b.click(&Id::Obsidian(Tab::Tasks, "t.md".into()));
        assert_eq!(b.app.effects.len(), 2);
    }

    #[test]
    fn pressing_and_leaving_does_nothing() {
        let mut b = Bench::new();
        let a = b.view.area(&Id::Trash(Tab::Notes, "n.md".into())).unwrap();
        b.mouse.moved(&mut b.app, &mut b.view, a.x + 5.0, a.y + 5.0);
        b.mouse.press(&mut b.app, &mut b.view, false);
        b.mouse.moved(&mut b.app, &mut b.view, 20.0, 20.0);
        b.mouse.release(&mut b.app, &mut b.view);
        assert_eq!(b.app.notes.len(), 1);
    }

    #[test]
    fn a_click_outside_closes() {
        let mut b = Bench::new();
        b.click_at(300.0, HEIGHT - 5.0);
        assert_eq!(b.app.effects, [Effect::Close]);
    }

    #[test]
    fn selecting_with_the_mouse() {
        let mut b = Bench::new();
        b.write("one two three\nfour");
        let a = b.view.area(&Id::Field).unwrap();
        let (x, y) = (a.x + 12.0, a.y + 18.0);
        b.click_at(x, y);
        assert_eq!(b.app.editor.cursor(), 0);
        b.click_at(x, y);
        assert_eq!(b.app.editor.selected(), "one");
        b.click_at(x, y);
        assert_eq!(b.app.editor.selected(), "one two three");
        b.mouse.last = None;
        b.mouse.press(&mut b.app, &mut b.view, false);
        b.mouse.moved(&mut b.app, &mut b.view, x + 500.0, y + LINE);
        b.mouse.release(&mut b.app, &mut b.view);
        assert_eq!(b.app.editor.selected(), "one two three\nfour");
    }

    #[test]
    fn choosing_a_folder() {
        let mut b = Bench::new();
        b.write("x");
        b.click(&Id::Folder);
        b.key(Keysym::Escape, false, false);
        assert!(!b.view.picker_open() && b.app.effects.is_empty());
        b.click(&Id::Folder);
        b.key(Keysym::Down, false, false);
        b.key(Keysym::Return, false, false);
        assert_eq!((b.app.destination(), b.text()), ("Other", "x"));
        b.click(&Id::Folder);
        b.click(&Id::Choice(0));
        assert_eq!(b.app.destination(), "Quick/Notes");
        b.click(&Id::Folder);
        b.click_at(300.0, 40.0);
        assert!(!b.view.picker_open());
    }
}
