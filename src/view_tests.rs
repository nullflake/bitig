use super::*;
use crate::config::tests::places;
use crate::draw::SHADOW;
use crate::store::tests::Temp;
use std::fs;

const SCREEN: f32 = 900.0;

struct Bench {
    dir: Temp,
    app: App,
    view: View,
    scale: f32,
    screen: f32,
}

impl Bench {
    fn new() -> Self {
        let dir = Temp::new();
        let vault = dir.0.join("Documents/Obsidian");
        fs::create_dir_all(vault.join(".obsidian")).unwrap();
        fs::create_dir_all(dir.0.join("Archive/.obsidian")).unwrap();
        let list = format!(
            r#"{{"vaults":{{"a":{{"path":"{}"}},"b":{{"path":"{}"}}}}}}"#,
            vault.display(),
            dir.0.join("Archive").display()
        );
        fs::write(dir.0.join("obsidian.json"), list).unwrap();
        let mut app = App::new(places(&dir.0));
        let tags = "rules theme music law mail windows recipes travel";
        app.found_tags(&vault, tags.split(' ').map(String::from).collect());
        Bench {
            dir,
            app,
            view: View::new(Theme::default(), Fonts::new("").unwrap()),
            scale: 1.0,
            screen: SCREEN,
        }
    }

    /// Draws a frame. With BITIG_SHOTS set, also keeps it for looking at.
    fn frame(&mut self, name: &str) -> f32 {
        let mut canvas = self.draw();
        for path in std::mem::take(&mut self.view.wanted) {
            let picture = load_picture(&path, self.scale);
            self.view.pictures.insert(path, picture);
            canvas = self.draw();
        }
        if let Some(dir) = std::env::var_os("BITIG_SHOTS") {
            let path = std::path::Path::new(&dir).join(format!("{name}.png"));
            canvas.on([0x50, 0x58, 0x60]).save_png(path).unwrap();
        }
        self.view.box_height(&self.app)
    }

    fn draw(&mut self) -> Canvas {
        let top = View::top(self.screen);
        self.view.fit(&self.app, self.screen, top, self.scale);
        let mut canvas = Canvas::new(WIDTH, HEIGHT, self.scale, SHADOW).unwrap();
        self.view.draw(&mut canvas, &self.app);
        canvas
    }

    fn write(&mut self, focus: Focus, text: &str) {
        self.app.focus(focus);
        self.app.insert(text);
    }

    fn can_click(&self, id: &Id) -> bool {
        let area = self.view.area(id).unwrap_or_else(|| panic!("{id:?}"));
        self.view.hit(area.x + area.w / 2.0, area.y + area.h / 2.0) == Some(id)
    }
}

#[test]
fn everything_shown_can_be_clicked() {
    let mut b = Bench::new();
    b.frame("empty");
    let always = [
        Id::Title,
        Id::Field,
        Id::Tags,
        Id::Settings,
        Id::Camera,
        Id::Save,
    ];
    for id in &always {
        assert!(b.can_click(id), "{id:?}");
    }
    b.write(
        Focus::Text,
        "https://music.youtube.com/watch?v=HH0pojCvq44\nfor the night",
    );
    b.frame("name from the text");
    fs::write(b.dir.0.join("Documents/Obsidian/sleep.md"), "").unwrap();
    b.write(Focus::Title, "sleep");
    b.app.tags = vec!["music".into(), "theme".into()];
    b.frame("title taken");
    for id in always.iter().chain(&[Id::Tag("music".into())]) {
        assert!(b.can_click(id), "{id:?}");
    }
}

#[test]
fn the_box_grows_with_the_text() {
    let mut b = Bench::new();
    let small = b.frame("small");
    b.write(Focus::Text, "one\ntwo\nthree");
    assert_eq!(b.frame("three"), small);
    b.write(Focus::Text, "\nfour");
    assert_eq!(b.frame("four"), small + 22.0);
    b.write(Focus::Text, &"\nmore".repeat(200));
    let most = b.frame("grown");
    assert!(most <= SCREEN / 2.0 && most > SCREEN / 2.0 - 22.0, "{most}");
    b.app.message = Some("Could not save the note: permission denied".into());
    let with_message = b.frame("error");
    assert!(with_message <= SCREEN / 2.0);
    // On a large screen there is still room for what opens below.
    b.screen = 2000.0;
    assert!(b.frame("large screen") <= HEIGHT - BELOW);
    b.screen = 300.0;
    b.frame("low screen");
    assert_eq!(b.view.rows, ROWS);
}

#[test]
fn the_tag_list_scrolls() {
    let mut b = Bench::new();
    b.app.focus(Focus::Tags);
    b.frame("tags");
    assert!(b.can_click(&Id::Choice(5)) && b.view.area(&Id::Choice(6)).is_none());
    b.app.mark(1);
    b.app.mark(6);
    b.frame("tags moved");
    assert!(b.can_click(&Id::Choice(6)) && b.view.area(&Id::Choice(0)).is_none());
    let at = b.view.area(&Id::Choice(3)).unwrap();
    for by in [-9.0, -9.0, -9.0] {
        b.view.wheel(&b.app, at.x + 9.0, at.y + 9.0, by);
        b.frame("tags back");
    }
    assert!(b.can_click(&Id::Choice(0)));
    b.view.wheel(&b.app, at.x + 9.0, at.y + 9.0, 9.0);
    b.frame("tags on");
    assert!(b.view.area(&Id::Choice(0)).is_none());
    b.write(Focus::Tags, "ru");
    b.frame("tags typed");
    assert!(b.can_click(&Id::Choice(1)) && b.view.area(&Id::Choice(2)).is_none());
    b.app.forget_typed();
    b.write(Focus::Tags, "42");
    b.frame("tags none");
    assert!(b.view.area(&Id::Choice(0)).is_none());
}

#[test]
fn many_tags_keep_out_of_the_way() {
    let mut b = Bench::new();
    b.app.tags = (0..12).map(|i| format!("quite-long-tag-{i}")).collect();
    for focus in [Focus::Text, Focus::Tags] {
        b.app.focus(focus);
        b.frame(&format!("many tags {focus:?}"));
        let input = b.view.area(&Id::Tags).unwrap();
        let settings = b.view.area(&Id::Settings).unwrap();
        assert!(input.x + input.w <= settings.x);
        assert!(b.can_click(&Id::Tag("quite-long-tag-11".into())));
        assert!(b.view.area(&Id::Tag("quite-long-tag-0".into())).is_none());
    }
}

#[test]
fn the_settings() {
    let mut b = Bench::new();
    b.view.open_panel(&mut b.app);
    b.view.mark_setting(&b.app, 1);
    b.view.mark_setting(&b.app, 2);
    b.frame("settings");
    let all = b.app.settings();
    assert_eq!(all.len(), 4);
    for setting in all {
        assert!(b.can_click(&Id::Setting(setting)), "{setting:?}");
    }
    assert_eq!(b.view.marked_setting(&b.app), Some(Setting::Notify(true)));
    b.screen = 420.0;
    b.frame("settings low");
    let last = b.view.area(&Id::Setting(Setting::Notify(true))).unwrap();
    assert!(View::top(420.0) + last.y + last.h <= 420.0);
}

#[test]
fn everything_together() {
    let mut b = Bench::new();
    let mut png = Vec::new();
    let picture = image::RgbImage::from_fn(300, 200, |x, y| image::Rgb([x as u8, y as u8, 90]));
    picture
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    b.write(Focus::Text, "long text ".repeat(80).as_str());
    b.write(Focus::Title, "A very long title that goes on and on until there is no more room for it at all, and then some");
    b.app.add_picture(&png, "png");
    b.app.text.select_all();
    b.view.hovered = Some(Id::Camera);
    b.view.show_tip = true;
    for scale in [1.0, 1.25, 2.0] {
        b.scale = scale;
        b.frame(&format!("full {scale}"));
    }
    assert!(b.view.pictures.len() == 1 && b.view.pictures.values().all(Option::is_some));
    b.view.theme =
        Theme::parse("background=\"#eff1f5\"\nforeground=\"#4c4f69\"\naccent=\"#8839ef\"").unwrap();
    b.view.open_panel(&mut b.app);
    b.scale = 1.0;
    b.frame("light");
}

#[test]
fn no_vault() {
    let mut b = Bench::new();
    fs::remove_dir(b.dir.0.join("Documents/Obsidian/.obsidian")).unwrap();
    b.app = App::new(places(&b.dir.0));
    b.frame("no vault");
    assert!(b.can_click(&Id::Settings));
    assert_eq!(b.view.hit(300.0, 30.0), Some(&Id::Box));
    assert_eq!(b.view.hit(300.0, 400.0), None);
    fs::remove_file(b.dir.0.join("obsidian.json")).unwrap();
    b.app = App::new(places(&b.dir.0));
    b.frame("no vault known");
    assert!(b.view.area(&Id::Settings).is_none());
}

#[test]
fn broken_pictures_are_no_problem() {
    let t = Temp::new();
    let path = t.0.join("x.png");
    fs::write(&path, b"not a picture").unwrap();
    assert!(load_picture(&path, 1.0).is_none() && load_picture(&t.0.join("none"), 1.0).is_none());
}
