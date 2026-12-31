use super::*;
use crate::app::{Effect, Setting};
use crate::config::tests::places;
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
        let vault = dir.0.join("Documents/Obsidian");
        fs::create_dir_all(vault.join(".obsidian")).unwrap();
        let mut app = App::new(places(&dir.0));
        app.found_tags(&vault, vec!["music".into(), "theme".into()]);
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
        self.view.fit(&self.app, 900.0, View::top(900.0), 1.0);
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

    fn press(&mut self, sym: Keysym) {
        self.key(sym, false, false);
    }

    fn write(&mut self, text: &str) {
        for c in text.chars() {
            self.press(if c == '\n' {
                Keysym::Return
            } else {
                Keysym::from_char(c)
            });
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
        self.app.text.text()
    }
}

#[test]
fn writing() {
    let mut b = Bench::new();
    b.write("süt al\nekmek");
    assert_eq!(b.text(), "süt al\nekmek");
    b.press(Keysym::Up);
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
    b.press(Keysym::Delete);
    assert_eq!(b.text(), "");
    b.press(Keysym::F1);
    b.key(Keysym::b, true, false);
    assert_eq!(b.text(), "");
}

#[test]
fn a_note_without_the_mouse() {
    let mut b = Bench::new();
    b.write("some text");
    b.press(Keysym::Tab);
    b.write("My title\n");
    assert_eq!(b.app.focus, Focus::Text);
    b.press(Keysym::Tab);
    b.press(Keysym::Tab);
    assert_eq!(b.app.focus, Focus::Tags);
    b.write("mus\nNew one,the");
    b.press(Keysym::Tab);
    assert_eq!(b.app.tags, ["music", "new-one", "theme"]);
    b.press(Keysym::BackSpace);
    assert_eq!(b.app.tags, ["music", "new-one"]);
    b.press(Keysym::Tab);
    assert_eq!(b.app.focus, Focus::Text);
    b.key(Keysym::Return, true, false);
    assert!(matches!(
        b.app.effects[..],
        [Effect::Notify { .. }, Effect::Close]
    ));
    let saved = fs::read_to_string(b.dir.0.join("Documents/Obsidian/My title.md")).unwrap();
    assert_eq!(
        saved,
        "---\ntags:\n  - music\n  - new-one\n---\nsome text\n"
    );
}

#[test]
fn moving_between_the_fields() {
    let mut b = Bench::new();
    b.write("a");
    b.press(Keysym::Up);
    assert_eq!((b.app.focus, b.app.text.cursor()), (Focus::Text, 0));
    b.press(Keysym::Up);
    assert_eq!(b.app.focus, Focus::Title);
    b.press(Keysym::Down);
    assert_eq!(b.app.focus, Focus::Text);
    b.key(Keysym::ISO_Left_Tab, false, true);
    assert_eq!(b.app.focus, Focus::Tags);
    b.press(Keysym::Down);
    assert_eq!(b.app.marked, Some(0));
    b.press(Keysym::Return);
    b.press(Keysym::Return);
    assert_eq!((b.app.focus, b.app.tags.len()), (Focus::Text, 1));
    // With the title in focus, the usual keys work there.
    b.press(Keysym::Tab);
    b.write("one two");
    b.key(Keysym::BackSpace, true, false);
    b.press(Keysym::Home);
    b.write("X");
    assert_eq!((b.app.title.text(), b.text()), ("Xone ", "a"));
}

#[test]
fn escape_closes_one_thing_at_a_time() {
    let mut b = Bench::new();
    b.click(&Id::Tags);
    b.write("mu");
    b.key(Keysym::comma, true, false);
    assert!(b.view.panel_open());
    b.press(Keysym::Escape);
    assert!(!b.view.panel_open() && b.app.focus == Focus::Tags);
    b.press(Keysym::Escape);
    assert!(b.app.focus == Focus::Text && b.app.typed.text().is_empty());
    assert!(b.app.effects.is_empty() && b.app.tags.is_empty());
    b.press(Keysym::Escape);
    assert_eq!(b.app.effects, [Effect::Close]);
}

#[test]
fn saving_and_opening() {
    let mut b = Bench::new();
    b.write("hello");
    b.key(Keysym::Return, true, true);
    assert!(matches!(
        b.app.effects[..],
        [Effect::Open(_), Effect::Close]
    ));
}

#[test]
fn tags_with_the_mouse() {
    let mut b = Bench::new();
    b.write("x");
    b.click(&Id::Tags);
    b.click(&Id::Choice(1));
    assert_eq!(b.app.tags, ["theme"]);
    b.click(&Id::Choice(0));
    b.click(&Id::Tag("theme".into()));
    assert_eq!(b.app.tags, ["music"]);
    b.click_at(300.0, HEIGHT - 5.0);
    assert!(b.app.focus == Focus::Text && b.app.effects.is_empty());
    b.click_at(300.0, HEIGHT - 5.0);
    assert_eq!(b.app.effects, [Effect::Close]);
}

#[test]
fn settings() {
    let mut b = Bench::new();
    b.click(&Id::Settings);
    b.click(&Id::Setting(Setting::Notify(false)));
    assert!(b.view.panel_open());
    assert!(!b.app.config.notify);
    b.click(&Id::Settings);
    assert!(!b.view.panel_open());
    b.key(Keysym::comma, true, false);
    for sym in [Keysym::Down, Keysym::Down, Keysym::Return] {
        b.press(sym);
    }
    assert!(b.app.config.notify);
    b.write("x");
    assert_eq!(b.text(), "", "typing does nothing meanwhile");
    b.click(&Id::Title);
    assert!(!b.view.panel_open() && b.app.focus == Focus::Text);
}

#[test]
fn pressing_and_leaving_does_nothing() {
    let mut b = Bench::new();
    b.write("x");
    let a = b.view.area(&Id::Save).unwrap();
    b.mouse.moved(&mut b.app, &mut b.view, a.x + 5.0, a.y + 5.0);
    b.mouse.press(&mut b.app, &mut b.view, false);
    b.mouse.moved(&mut b.app, &mut b.view, 20.0, 5.0);
    b.mouse.release(&mut b.app, &mut b.view);
    assert!(b.app.effects.is_empty());
    b.click(&Id::Camera);
    assert_eq!(b.app.effects, [Effect::Capture]);
}

#[test]
fn selecting_with_the_mouse() {
    let mut b = Bench::new();
    b.write("one two three\nfour");
    let a = b.view.area(&Id::Field).unwrap();
    let (x, y) = (a.x + 12.0, a.y + 18.0);
    b.click_at(x, y);
    assert_eq!(b.app.text.cursor(), 0);
    b.click_at(x, y);
    assert_eq!(b.app.text.selected(), "one");
    b.click_at(x, y);
    assert_eq!(b.app.text.selected(), "one two three");
    b.mouse.last = None;
    b.mouse.press(&mut b.app, &mut b.view, false);
    b.mouse.moved(&mut b.app, &mut b.view, x + 500.0, y + 22.0);
    b.mouse.release(&mut b.app, &mut b.view);
    assert_eq!(b.app.text.selected(), "one two three\nfour");
    b.mouse.last = None;
    b.click(&Id::Title);
    b.write("word");
    let a = b.view.area(&Id::Title).unwrap();
    b.click_at(a.x + 14.0, a.y + 10.0);
    b.click_at(a.x + 14.0, a.y + 10.0);
    assert_eq!(b.app.title.selected(), "word");
}

#[test]
fn without_a_vault() {
    let dir = Temp::new();
    let vault = dir.0.join("Mine");
    fs::create_dir_all(vault.join(".obsidian")).unwrap();
    let list = format!(r#"{{"vaults":{{"a":{{"path":"{}"}}}}}}"#, vault.display());
    fs::write(dir.0.join("obsidian.json"), list).unwrap();
    let mut b = Bench::new();
    b.app = App::new(places(&dir.0));
    b.dir = dir;
    b.draw();
    b.write("x");
    b.click(&Id::Settings);
    b.click(&Id::Setting(Setting::Vault(0)));
    assert!(b.app.ready);
    b.press(Keysym::Escape);
    b.write("x");
    assert_eq!(b.text(), "x");
}
