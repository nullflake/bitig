use super::*;
use crate::config::Config;
use crate::draw::SHADOW;
use crate::rules::iso;
use crate::store::tests::{Temp, age};
use std::fs;

struct Bench {
    dir: Temp,
    app: App,
    view: View,
    scale: f32,
}

impl Bench {
    fn new() -> Self {
        let dir = Temp::new();
        for sub in [
            "vault/.obsidian",
            "vault/Quick/Notes",
            "vault/Quick/Tasks",
            "vault/Quick/images",
        ] {
            fs::create_dir_all(dir.0.join(sub)).unwrap();
        }
        let view = View::new(Theme::default(), Fonts::new("").unwrap());
        let app = Self::app(&dir);
        Bench {
            dir,
            app,
            view,
            scale: 1.0,
        }
    }

    fn app(dir: &Temp) -> App {
        let config = Config::parse(
            &format!("vault = \"{}\"", dir.0.join("vault").display()),
            &dir.0,
        );
        App::new(config, dir.0.join("state"), dir.0.join("Trash"))
    }

    fn put(&mut self, path: &str, text: &str, old: u64) {
        let path = self.dir.0.join("vault/Quick").join(path);
        fs::write(&path, text).unwrap();
        age(&path, old);
        self.app.tick();
    }

    /// Draws a frame. With BITIG_SHOTS set, also keeps it for looking at.
    fn frame(&mut self, name: &str) -> Canvas {
        let mut canvas = Canvas::new(WIDTH, HEIGHT, self.scale, SHADOW).unwrap();
        self.view.draw(&mut canvas, &self.app);
        for path in std::mem::take(&mut self.view.wanted) {
            let picture = load_picture(&path, self.scale);
            self.view.pictures.insert(path, picture);
            canvas = Canvas::new(WIDTH, HEIGHT, self.scale, SHADOW).unwrap();
            self.view.draw(&mut canvas, &self.app);
        }
        if let Some(dir) = std::env::var_os("BITIG_SHOTS") {
            let path = std::path::Path::new(&dir).join(format!("{name}.png"));
            canvas.on([0x50, 0x58, 0x60]).save_png(path).unwrap();
        }
        canvas
    }

    fn fill(&mut self) {
        let day = |n: i64| iso(clock::today() + n);
        let task = |done: bool, due: String| format!("---\ndone: {done}\n{due}---\n");
        self.put("Notes/Alışveriş listesi.md", "", 30);
        self.put("Notes/Toplantı notları.md", "", 400);
        self.put("Notes/A very long title that goes on and on until there is no more room for it at all.md", "", 90_000);
        self.put(
            "Tasks/pay the bill.md",
            &task(false, format!("due: {}\n", day(-2))),
            10,
        );
        self.put(
            "Tasks/call home.md",
            &task(false, format!("due: {}\n", day(1))),
            10,
        );
        self.put("Tasks/read.md", &task(false, String::new()), 7300);
        self.put(
            "Tasks/done.md",
            &task(true, format!("due: {}\n", day(-9))),
            10,
        );
    }

    fn click(&mut self, id: &Id) -> bool {
        let area = self.view.area(id).unwrap();
        self.view.hit(area.x + area.w / 2.0, area.y + area.h / 2.0) == Some(id)
    }
}

#[test]
fn everything_shown_can_be_clicked() {
    let mut b = Bench::new();
    b.fill();
    b.frame("empty");
    for id in [
        Id::Field,
        Id::Folder,
        Id::Camera,
        Id::Save,
        Id::Tab(Tab::Notes),
        Id::Tab(Tab::Tasks),
    ] {
        assert!(b.click(&id), "{id:?}");
    }
    assert!(b.click(&Id::Row(Tab::Notes, "Alışveriş listesi.md".into())));
    assert!(b.view.area(&Id::Undo).is_none() && b.view.area(&Id::Back).is_none());
    b.app.show_tab(Tab::Tasks);
    b.app.toggle_task("read.md");
    b.frame("tasks");
    for id in [
        Id::Check("read.md".into()),
        Id::Obsidian(Tab::Tasks, "read.md".into()),
        Id::Trash(Tab::Tasks, "read.md".into()),
        Id::Undo,
    ] {
        assert!(b.click(&id), "{id:?}");
    }
    b.app.open(Tab::Notes, "Alışveriş listesi.md");
    b.app.edit(|e| e.insert("süt\nekmek"));
    b.frame("note");
    assert!(b.click(&Id::Back) && b.click(&Id::Folder));
}

#[test]
fn long_lists_scroll_inside_the_box() {
    let mut b = Bench::new();
    for i in 0..60 {
        b.put(&format!("Notes/note {i:02}.md"), "", i * 60 + 1);
    }
    let height = b.view.box_height(&b.app);
    assert!(height < 500.0);
    b.frame("long");
    let list = b.view.area(&Id::List).unwrap();
    let row = |i: usize| Id::Row(Tab::Notes, format!("note {i:02}.md"));
    assert!(b.view.area(&row(5)).is_some() && b.view.area(&row(6)).is_none());
    b.view.wheel(&b.app, list.x + 9.0, list.y + 9.0, 50.0);
    b.frame("long scrolled");
    let first = b.view.area(&row(1)).unwrap();
    assert!(
        (first.y - list.y).abs() < 0.1 && first.h < ROW,
        "cut off at the edge: {first:?}"
    );
    b.view.wheel(&b.app, list.x + 9.0, list.y + 9.0, 99_999.0);
    b.frame("long end");
    assert!(b.view.area(&row(39)).is_some() && b.view.area(&row(40)).is_none());
    assert_eq!(b.view.box_height(&b.app), height);
}

#[test]
fn the_picker() {
    let mut b = Bench::new();
    for i in 0..20 {
        fs::create_dir(b.dir.0.join(format!("vault/Folder {i:02}"))).unwrap();
    }
    b.view.open_picker(&mut b.app);
    b.frame("picker");
    assert!(b.click(&Id::Choice(3)));
    b.view.move_picker(&b.app, 12);
    assert_eq!(b.view.picked(&b.app), Some("Folder 11"));
    b.frame("picker moved");
    assert!(b.click(&Id::Choice(12)) && b.view.area(&Id::Choice(1)).is_none());
    b.view.move_picker(&b.app, 99);
    assert_eq!(
        b.view.picked(&b.app),
        b.app.folders.last().map(String::as_str)
    );
    b.view.move_picker(&b.app, -99);
    assert_eq!(b.view.picked(&b.app), Some("Quick/Notes"));
}

#[test]
fn everything_fits() {
    let mut b = Bench::new();
    b.fill();
    for i in 0..9 {
        b.put(&format!("Notes/{i}.md"), "", 1);
    }
    let mut png = Vec::new();
    let picture = image::RgbImage::from_fn(300, 200, |x, y| image::Rgb([x as u8, y as u8, 90]));
    picture
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    b.app.open(Tab::Notes, "1.md");
    b.app.add_picture(&png, "png");
    b.app.edit(|e| e.select_all());
    b.view.hovered = Some(Id::Camera);
    b.view.show_tip = true;
    for scale in [1.0, 1.25, 2.0] {
        b.scale = scale;
        let c = b.frame(&format!("full {scale}"));
        assert_eq!(c.pixels.width(), ((WIDTH + 2.0 * SHADOW) * scale) as u32);
    }
    assert!(
        b.view.box_height(&b.app) <= HEIGHT,
        "{}",
        b.view.box_height(&b.app)
    );
    assert!(b.view.pictures.values().all(Option::is_some));
}

#[test]
fn other_states() {
    let mut b = Bench::new();
    b.frame("first use");
    b.app.edit(|e| e.insert("+ call mom tomorrow"));
    b.frame("task typed");
    assert!(b.view.area(&Id::Folder).is_none(), "tasks have one folder");
    b.app.edit(|e| {
        e.select_all();
        e.insert("long text ".repeat(80).as_str());
    });
    b.app.message = Some(("Could not save the note: permission denied".into(), true));
    b.frame("error");
    b.view.theme =
        Theme::parse("background=\"#eff1f5\"\nforeground=\"#4c4f69\"\naccent=\"#8839ef\"").unwrap();
    b.fill();
    b.frame("light");
    fs::remove_dir(b.dir.0.join("vault/.obsidian")).unwrap();
    b.app = Bench::app(&b.dir);
    b.frame("no vault");
    assert_eq!(b.view.hit(300.0, 30.0), Some(&Id::Box));
    assert_eq!(b.view.hit(300.0, 400.0), None);
}

#[test]
fn broken_pictures_are_no_problem() {
    let t = Temp::new();
    let path = t.0.join("x.png");
    fs::write(&path, b"not a picture").unwrap();
    assert!(load_picture(&path, 1.0).is_none() && load_picture(&t.0.join("none"), 1.0).is_none());
}

#[test]
fn low_screens_get_fewer_rows() {
    let mut b = Bench::new();
    for i in 0..20 {
        b.put(&format!("Notes/note {i:02}.md"), "", i + 1);
    }
    let whole = b.view.box_height(&b.app);
    b.view.fit(&b.app, whole - 50.0);
    let less = b.view.box_height(&b.app);
    assert!(less <= whole - 50.0 && less > whole - 100.0);
    b.view.fit(&b.app, whole);
    assert_eq!(b.view.box_height(&b.app), whole);
}

#[test]
fn the_box_is_as_tall_as_the_open_list() {
    let mut b = Bench::new();
    b.put("Notes/one.md", "", 1);
    for i in 0..4 {
        b.put(
            &format!("Tasks/task {i}.md"),
            "---\ndone: false\n---\n",
            i + 1,
        );
    }
    b.app.tab = Tab::Notes;
    let notes = b.view.box_height(&b.app);
    b.app.tab = Tab::Tasks;
    let tasks = b.view.box_height(&b.app);
    assert_eq!(tasks - notes, 3.0 * (ROW + ROW_GAP));
}
