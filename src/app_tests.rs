use super::*;
use crate::rules::iso;
use crate::store::tests::{Temp, age};
use std::fs;
use std::os::unix::fs::PermissionsExt;

struct Bench {
    dir: Temp,
    app: App,
}

fn open_box(dir: &Path) -> App {
    let config = Config::parse(&format!("vault = \"{}\"", dir.join("vault").display()), dir);
    App::new(config, dir.join("state"), dir.join("Trash"))
}

impl Bench {
    fn new() -> Self {
        let dir = Temp::new();
        fs::create_dir_all(dir.0.join("vault/.obsidian")).unwrap();
        let app = open_box(&dir.0);
        Bench { dir, app }
    }

    /// Closes the box and opens it again, as a new process would.
    fn reopen(&mut self) {
        self.app.close();
        assert_eq!(
            self.app.effects.last(),
            Some(&Effect::Close),
            "{:?}",
            self.app.message
        );
        self.app = open_box(&self.dir.0);
    }

    fn write(&mut self, text: &str) {
        for c in text.chars() {
            self.app.edit(|e| e.insert(&c.to_string()));
        }
    }

    fn save(&mut self, text: &str) -> bool {
        self.write(text);
        self.submit()
    }

    fn submit(&mut self) -> bool {
        self.app.effects.clear();
        self.app.submit();
        let closed = self.app.effects.last() == Some(&Effect::Close);
        if closed {
            self.app = open_box(&self.dir.0);
        }
        closed
    }

    /// Two seconds without typing.
    fn rest(&mut self) {
        self.app.edited = Instant::now().checked_sub(AUTOSAVE).unwrap();
        self.app.tick();
    }

    fn path(&self, path: &str) -> PathBuf {
        self.dir.0.join("vault/Quick").join(path)
    }

    fn put(&mut self, path: &str, text: &str) {
        let path = self.path(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        self.app.tick();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.path(path)).unwrap_or_else(|_| "MISSING".into())
    }

    fn files(&self, dir: &str) -> Vec<String> {
        let mut out: Vec<String> = fs::read_dir(self.path(dir))
            .into_iter()
            .flatten()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        out.sort();
        out
    }

    fn text(&self) -> &str {
        self.app.editor.text()
    }

    fn set_text(&mut self, text: &str) {
        self.app.edit(|e| {
            e.select_all();
            e.erase_selection();
            e.insert(text);
        });
    }

    fn lock(&self, dir: &str, locked: bool) {
        let mode = if locked { 0o500 } else { 0o700 };
        fs::set_permissions(self.path(dir), fs::Permissions::from_mode(mode)).unwrap();
    }

    fn message(&self) -> &str {
        self.app.message.as_ref().map_or("", |m| &m.0)
    }
}

fn in_days(n: i64) -> String {
    iso(clock::today() + n)
}

fn task(done: bool, due: &str, body: &str) -> String {
    let due = if due.is_empty() {
        String::new()
    } else {
        format!("due: {due}\n")
    };
    format!("---\ndone: {done}\n{due}---\n{body}")
}

#[test]
fn a_note_is_named_after_its_first_line() {
    let mut b = Bench::new();
    b.write("Alışveriş: süt / ekmek\nikinci satır");
    assert_eq!(b.app.hint().0, "Note: Alışveriş süt ekmek");
    b.app.submit();
    let path = b.path("Notes/Alışveriş süt ekmek.md");
    let notice = Effect::Notify {
        title: "Saved to Quick/Notes".into(),
        body: "Alışveriş süt ekmek".into(),
        path,
    };
    assert_eq!(b.app.effects, [notice, Effect::Close]);
    assert_eq!(
        b.read("Notes/Alışveriş süt ekmek.md"),
        "Alışveriş: süt / ekmek\nikinci satır\n"
    );
    b.reopen();
    assert_eq!(b.text(), "");
    assert!(b.save("Alışveriş: süt / ekmek"));
    assert_eq!(
        b.files("Notes"),
        ["Alışveriş süt ekmek 2.md", "Alışveriş süt ekmek.md"]
    );
}

#[test]
fn an_empty_box_saves_nothing() {
    let mut b = Bench::new();
    assert!(!b.submit() && !b.save(" \n "));
    assert!(b.files("Notes").is_empty());
}

#[test]
fn tasks_become_files() {
    let mut b = Bench::new();
    b.write("+ faturayı öde yarın");
    assert_eq!(
        b.app.hint(),
        ("Task: faturayı öde  ·  tomorrow".into(), true)
    );
    assert_eq!(b.app.destination(), "Quick/Tasks");
    assert!(b.submit());
    assert_eq!(
        b.read("Tasks/faturayı öde.md"),
        task(false, &in_days(1), "")
    );
    b.write("+ a\n+ b 3 gün sonra");
    assert_eq!(b.app.hint().0, "2 tasks will be added");
    assert!(b.submit());
    assert_eq!(
        b.read("Tasks/a.md") + &b.read("Tasks/b.md"),
        task(false, "", "") + &task(false, &in_days(3), "")
    );
    assert!(b.save("+ a"));
    assert_eq!(
        b.files("Tasks"),
        ["a 2.md", "a.md", "b.md", "faturayı öde.md"]
    );
    assert!(b.save("+ ara 10:30 a/b"));
    assert_eq!(
        b.read("Tasks/ara 10 30 a b.md"),
        task(false, "", "ara 10:30 a/b\n")
    );
    assert!(b.app.tasks.iter().any(|t| t.title == "ara 10:30 a/b"));
}

#[test]
fn a_lone_plus_is_not_saved() {
    let mut b = Bench::new();
    assert!(!b.save("+"));
    assert_eq!(b.app.hint().0, "Write the task after +");
    assert!(b.files("Notes").is_empty() && b.files("Tasks").is_empty());
    b.set_text("+90 555 000");
    assert_eq!(b.app.destination(), "Quick/Notes");
    assert!(b.submit());
    assert_eq!(b.files("Notes"), ["+90 555 000.md"]);
}

#[test]
fn unfinished_text_comes_back() {
    let mut b = Bench::new();
    b.write("yarım kalan");
    b.reopen();
    assert!(b.files("Notes").is_empty());
    b.write(" düşünce");
    assert!(b.submit());
    assert_eq!(
        b.read("Notes/yarım kalan düşünce.md"),
        "yarım kalan düşünce\n"
    );
    // Without closing properly, two idle seconds are enough.
    b.write("draft");
    b.rest();
    b.app = open_box(&b.dir.0);
    assert_eq!(b.text(), "draft");
}

#[test]
fn nothing_is_lost_when_the_disk_refuses() {
    let mut b = Bench::new();
    b.save("x");
    b.save("+ x");
    b.lock("Notes", true);
    b.lock("Tasks", true);
    assert!(!b.save("yazılamayan"));
    assert_eq!(
        (b.text(), b.message()),
        ("yazılamayan", "Could not save the note: permission denied")
    );
    b.set_text("+ bir\n+ iki");
    assert!(!b.submit());
    assert_eq!(b.files("Tasks"), ["x.md"]);
    b.lock("Notes", false);
    b.lock("Tasks", false);
    assert!(b.submit());
    assert_eq!(b.files("Tasks"), ["bir.md", "iki.md", "x.md"]);
}

#[test]
fn closing_warns_before_discarding() {
    let mut b = Bench::new();
    b.put("Notes/n.md", "old");
    b.app.open(Tab::Notes, "n.md");
    b.write(" new");
    b.lock("Notes", true);
    b.app.close();
    assert_eq!(b.app.effects, []);
    assert!(
        b.message()
            .starts_with("Close again to discard. Could not save")
    );
    b.write("er");
    b.app.close();
    assert_eq!(b.app.effects, [], "typing asks again");
    b.app.close();
    assert_eq!(b.app.effects, [Effect::Close]);
    b.lock("Notes", false);
    assert_eq!(b.read("Notes/n.md"), "old");
}

#[test]
fn an_open_note_saves_itself() {
    let mut b = Bench::new();
    b.write("draft");
    b.put("Notes/n.md", "one\n");
    b.app.open(Tab::Notes, "n.md");
    assert_eq!(
        (b.app.heading(), b.text(), b.app.hint().0.as_str()),
        (Some("n"), "one\n", "Saved")
    );
    b.write("two");
    assert_eq!(b.app.hint().0, "Editing…");
    b.app.tick();
    assert_eq!(b.read("Notes/n.md"), "one\n", "waits for a pause");
    b.rest();
    assert_eq!(
        (b.read("Notes/n.md").as_str(), b.app.hint().0.as_str()),
        ("one\ntwo", "Saved")
    );
    b.app.back();
    assert_eq!((b.text(), b.app.heading()), ("draft", None));
    b.app.open(Tab::Notes, "n.md");
    b.write("!");
    assert!(b.submit());
    assert_eq!(
        (b.read("Notes/n.md").as_str(), b.text()),
        ("one\ntwo!", "draft")
    );
}

#[test]
fn changes_made_elsewhere_are_kept() {
    let mut b = Bench::new();
    b.put("Notes/n.md", "one\ntwo\n");
    b.app.open(Tab::Notes, "n.md");
    b.put("Notes/n.md", "ONE\ntwo\n");
    assert_eq!(b.text(), "ONE\ntwo\n");
    b.write("mine");
    b.put("Notes/n.md", "ONE!\ntwo\n");
    assert_eq!(b.text(), "ONE!\ntwo\nmine");
    b.rest();
    assert_eq!(b.read("Notes/n.md"), "ONE!\ntwo\nmine");
}

#[test]
fn a_conflict_keeps_both_versions() {
    let mut b = Bench::new();
    b.put("Notes/n.md", "one");
    b.app.open(Tab::Notes, "n.md");
    b.set_text("mine");
    b.put("Notes/n.md", "theirs");
    assert_eq!(
        (b.text(), b.read("Notes/n.md").as_str()),
        ("theirs", "theirs")
    );
    assert_eq!(b.read("Notes/n (conflict).md"), "mine");
    assert_eq!(
        b.message(),
        "Changed elsewhere. Your version is now: n (conflict)"
    );
    b.put("Tasks/t.md", &task(false, "", "old"));
    b.app.open(Tab::Tasks, "t.md");
    b.set_text("t\nmine");
    b.put("Tasks/t.md", &task(false, "", "theirs"));
    assert_eq!(b.read("Tasks/t.md"), task(false, "", "theirs"));
    assert_eq!(b.read("Tasks/t (conflict).md"), task(false, "", "t\nmine"));
}

#[test]
fn a_conflict_found_while_saving_does_not_close() {
    let mut b = Bench::new();
    b.put("Notes/n.md", "one");
    b.app.open(Tab::Notes, "n.md");
    b.set_text("mine");
    fs::write(b.path("Notes/n.md"), "theirs").unwrap();
    assert!(!b.submit());
    assert_eq!(
        (b.text(), b.read("Notes/n (conflict).md").as_str()),
        ("theirs", "mine")
    );
}

#[test]
fn a_file_deleted_elsewhere_is_written_again() {
    let mut b = Bench::new();
    b.put("Notes/n.md", "one");
    b.app.open(Tab::Notes, "n.md");
    fs::remove_file(b.path("Notes/n.md")).unwrap();
    b.app.tick();
    assert_eq!(b.text(), "one");
    assert!(b.files("Notes").is_empty(), "looking is not writing");
    b.write(" two");
    b.rest();
    assert_eq!(b.read("Notes/n.md"), "one two");
}

#[test]
fn unreadable_files_are_left_alone() {
    let mut b = Bench::new();
    b.put("Notes/n.md", "");
    fs::write(b.path("Notes/n.md"), [0xff, 0xfe]).unwrap();
    b.app.open(Tab::Notes, "n.md");
    assert_eq!(
        (b.app.heading(), b.message()),
        (None, "Could not read the file: it is not a text file")
    );
    b.put("Notes/n.md", "good");
    b.app.open(Tab::Notes, "n.md");
    fs::write(b.path("Notes/n.md"), [0xff, 0xfe]).unwrap();
    b.write("x");
    b.rest();
    assert_eq!(fs::read(b.path("Notes/n.md")).unwrap(), [0xff, 0xfe]);
    assert!(b.app.dirty);
    b.app.open(Tab::Notes, "gone.md");
    assert!(
        b.app.is_open(Tab::Notes, "n.md"),
        "unsaved text is not replaced"
    );
}

#[test]
fn finishing_a_task() {
    let mut b = Bench::new();
    b.write("draft");
    b.put("Tasks/a.md", &task(false, "2026-01-02", "text\n"));
    b.app.toggle_task("a.md");
    assert_eq!(b.read("Tasks/a.md"), task(true, "2026-01-02", "text\n"));
    assert_eq!(
        (b.message(), b.app.tasks[0].done, b.app.task_counts()),
        ("Done: a", true, (0, 0))
    );
    b.app.undo();
    assert_eq!(
        (b.read("Tasks/a.md"), b.message(), b.app.can_undo()),
        (task(false, "2026-01-02", "text\n"), "", false)
    );
    assert_eq!(b.app.task_counts(), (1, 1));
    b.app.toggle_task("a.md");
    b.app.toggle_task("a.md");
    assert_eq!(
        (b.read("Tasks/a.md"), b.message()),
        (task(false, "2026-01-02", "text\n"), "Open again: a")
    );
    assert_eq!(b.text(), "draft");
    fs::remove_file(b.path("Tasks/a.md")).unwrap();
    b.app.toggle_task("a.md");
    assert_eq!(b.message(), "Task not found, it changed elsewhere");
    assert!(b.files("Tasks").is_empty());
}

#[test]
fn editing_a_task() {
    let mut b = Bench::new();
    b.put(
        "Tasks/a.md",
        &format!("---\ntags: [x]\ndone: false\ndue: {}\n---\n", in_days(5)),
    );
    b.app.open(Tab::Tasks, "a.md");
    assert_eq!(
        (b.app.heading(), b.text()),
        (Some("Task"), format!("a {}", in_days(5)).as_str())
    );
    b.set_text("b tomorrow\nmore");
    b.rest();
    let saved = format!(
        "---\ntags: [x]\ndone: false\ndue: {}\n---\nmore",
        in_days(1)
    );
    assert_eq!(
        (b.files("Tasks"), b.read("Tasks/b.md")),
        (vec!["b.md".to_string()], saved.clone())
    );
    assert_eq!(
        b.text(),
        "b tomorrow\nmore",
        "the cursor's line is not rewritten"
    );
    // Finished in Obsidian meanwhile.
    b.put("Tasks/b.md", &saved.replace("done: false", "done: true"));
    b.write("!");
    b.rest();
    assert_eq!(
        b.read("Tasks/b.md"),
        saved.replace("done: false", "done: true") + "!"
    );
    b.app.toggle_task("b.md");
    assert_eq!((b.read("Tasks/b.md"), b.app.heading()), (saved + "!", None));
}

#[test]
fn a_task_never_takes_another_ones_name() {
    let mut b = Bench::new();
    b.put("Tasks/a.md", &task(false, "", "A"));
    b.put("Tasks/b.md", &task(false, "", "B"));
    b.app.open(Tab::Tasks, "a.md");
    b.set_text("b\nA");
    b.rest();
    assert_eq!(b.files("Tasks"), ["b 2.md", "b.md"]);
    assert_eq!(
        (b.read("Tasks/b.md"), b.read("Tasks/b 2.md")),
        (task(false, "", "B"), task(false, "", "A"))
    );
    assert_eq!(b.text(), "b 2\nA");
    b.write("+");
    b.app.toggle_task("b 2.md");
    assert_eq!(b.read("Tasks/b 2.md"), task(true, "", "A+"));
}

#[test]
fn trash_and_undo() {
    let mut b = Bench::new();
    b.put("Notes/n.md", "one");
    b.put("Tasks/t.md", &task(false, "", ""));
    b.app.delete(Tab::Tasks, "t.md");
    assert_eq!(
        (b.message(), b.files("Tasks").len(), b.app.tasks.len()),
        ("t moved to trash", 0, 0)
    );
    b.app.undo();
    assert_eq!(
        (b.read("Tasks/t.md"), b.app.tasks.len()),
        (task(false, "", ""), 1)
    );
    b.app.open(Tab::Notes, "n.md");
    b.write(" unsaved");
    b.app.delete(Tab::Notes, "n.md");
    assert_eq!((b.app.heading(), b.text()), (None, ""));
    b.rest();
    assert!(
        b.files("Notes").is_empty(),
        "autosave does not bring it back"
    );
    b.app.undo();
    assert_eq!(b.read("Notes/n.md"), "one unsaved");
    b.app.delete(Tab::Notes, "n.md");
    b.put("Notes/n.md", "new");
    b.app.undo();
    assert_eq!(
        (b.read("Notes/n.md").as_str(), b.message()),
        ("new", "Could not undo, the name is taken: n")
    );
    assert!(b.app.can_undo());
    b.write("typing");
    assert!(!b.app.can_undo());
}

#[test]
fn choosing_a_folder() {
    let mut b = Bench::new();
    fs::create_dir_all(b.dir.0.join("vault/Work/Ideas")).unwrap();
    b.put("Notes/n.md", "");
    b.put("Tasks/t.md", "");
    b.put("images/i.png", "");
    b.app.load_folders();
    assert_eq!(
        b.app.folders,
        ["Quick/Notes", "Quick", "Work", "Work/Ideas"]
    );
    b.write("idea");
    b.app.choose_folder("Work/Ideas");
    assert_eq!((b.app.destination(), b.app.notes.len()), ("Work/Ideas", 0));
    b.reopen();
    assert_eq!((b.app.destination(), b.text()), ("Work/Ideas", "idea"));
    assert!(b.submit());
    assert_eq!(b.read("../Work/Ideas/idea.md"), "idea\n");
    assert_eq!(b.app.destination(), "Quick/Notes");
    b.app.choose_folder("Work");
    b.reopen();
    assert_eq!(b.app.destination(), "Quick/Notes", "forgotten without text");
}

#[test]
fn leaving_an_open_note() {
    let mut b = Bench::new();
    fs::create_dir_all(b.path("Notes")).unwrap();
    fs::create_dir_all(b.dir.0.join("vault/Work")).unwrap();
    fs::write(b.dir.0.join("vault/Work/w.md"), "one").unwrap();
    b.app.choose_folder("Work");
    b.app.open(Tab::Notes, "w.md");
    b.write(" two");
    // Another folder can be chosen from inside a note.
    b.app.choose_folder("Quick/Notes");
    assert_eq!(
        (b.app.heading(), b.app.destination()),
        (None, "Quick/Notes")
    );
    assert_eq!(b.read("../Work/w.md"), "one two");
    assert!(b.files("Notes").is_empty());
    b.app.choose_folder("Work");
    b.app.open(Tab::Notes, "w.md");
    b.app.back();
    assert_eq!((b.app.heading(), b.app.destination()), (None, "Work"));
    assert!(b.app.effects.is_empty());
    b.app.back();
    assert_eq!(b.app.effects, [Effect::Close]);
}

#[test]
fn leaving_a_note_that_cannot_be_saved() {
    let mut b = Bench::new();
    b.put("Notes/n.md", "old");
    b.app.open(Tab::Notes, "n.md");
    b.write("!");
    b.lock("Notes", true);
    b.app.back();
    assert!(b.app.heading().is_some() && b.message().starts_with("Close again to discard"));
    b.app.choose_folder("Quick");
    assert_eq!(b.app.heading(), None);
    b.lock("Notes", false);
    assert_eq!((b.read("Notes/n.md").as_str(), b.text()), ("old", ""));
}

#[test]
fn tabs_follow_the_text() {
    let mut b = Bench::new();
    b.write("+");
    assert_eq!(b.app.tab, Tab::Tasks);
    b.app.show_tab(Tab::Notes);
    b.write(" a");
    assert_eq!(b.app.tab, Tab::Notes, "a choice stays");
    b.set_text("a");
    b.app.show_tab(Tab::Tasks);
    b.set_text("");
    b.write("x");
    assert_eq!(b.app.tab, Tab::Notes);
    b.app.show_tab(Tab::Tasks);
    b.reopen();
    assert_eq!(b.app.tab, Tab::Tasks);
    b.write("y");
    assert_eq!(b.app.tab, Tab::Tasks);
}

#[test]
fn pictures() {
    let mut b = Bench::new();
    b.write("before\nafter");
    b.app.edit(|e| e.go(Move::To(3), false));
    b.app.add_picture(b"png", "png");
    let name = b.files("images").pop().unwrap();
    assert!(name.starts_with("Screenshot 2") && name.ends_with(".png"));
    assert_eq!(b.text(), format!("before\n![[{name}]]\nafter"));
    assert_eq!(b.app.pictures(), [b.path("images").join(&name)]);
    assert_eq!(fs::read(b.path("images").join(&name)).unwrap(), b"png");
    b.set_text("+ a tomorrow");
    b.app.capture();
    assert_eq!(b.app.effects, [Effect::Capture]);
    b.app.captured(Ok(None));
    assert_eq!((b.text(), b.message()), ("+ a tomorrow", ""));
    b.app.captured(Err("slurp is not installed".into()));
    assert_eq!(
        (b.text(), b.message()),
        ("+ a tomorrow", "slurp is not installed")
    );
    b.app.captured(Ok(Some(b"two".to_vec())));
    assert!(b.app.is_new_task() && b.app.pictures().len() == 1);
    let line = b.text().lines().nth(1).unwrap().to_string();
    assert!(b.submit());
    assert_eq!(
        b.read("Tasks/a.md"),
        task(false, &in_days(1), &format!("{line}\n"))
    );
    b.app.add_picture(b"three", "png");
    assert!(b.submit());
    assert!(b.files("Notes")[0].starts_with("Screenshot 2"));
}

#[test]
fn a_picture_goes_into_the_open_task() {
    let mut b = Bench::new();
    b.put("Tasks/a.md", &task(false, "", ""));
    b.app.open(Tab::Tasks, "a.md");
    b.app.add_picture(b"x", "png");
    let name = b.files("images").pop().unwrap();
    assert_eq!(
        b.read("Tasks/a.md"),
        task(false, "", &format!("![[{name}]]\n"))
    );
}

#[test]
fn opening_in_obsidian_saves_first() {
    let mut b = Bench::new();
    b.put("Tasks/a.md", &task(false, "", ""));
    b.app.open(Tab::Tasks, "a.md");
    b.set_text("b");
    b.app.open_in_obsidian(Tab::Tasks, "a.md");
    assert_eq!(
        b.app.effects,
        [Effect::Open(b.path("Tasks/b.md")), Effect::Close]
    );
    assert_eq!(b.files("Tasks"), ["b.md"]);
}

#[test]
fn lists_are_sorted_and_live() {
    let mut b = Bench::new();
    b.put("Notes/old.md", "");
    age(&b.path("Notes/old.md"), 500);
    b.put("Notes/new.md", "");
    let titles: Vec<_> = b.app.notes.iter().map(|n| n.title.as_str()).collect();
    assert_eq!(titles, ["new", "old"]);
    fs::remove_file(b.path("Notes/new.md")).unwrap();
    b.app.tick();
    assert_eq!(b.app.notes.len(), 1);
}

#[test]
fn a_missing_vault_is_not_created() {
    let dir = Temp::new();
    let mut app = open_box(&dir.0);
    assert!(!app.ready);
    app.edit(|e| e.insert("x"));
    app.submit();
    app.tick();
    app.add_picture(b"x", "png");
    assert_eq!(app.effects, []);
    app.close();
    assert_eq!(app.effects, [Effect::Close]);
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 0);
}

// Large vaults must not make typing or the clock stutter.
#[test]
fn large_folders() {
    let mut b = Bench::new();
    fs::create_dir_all(b.path("Notes")).unwrap();
    fs::create_dir_all(b.path("Tasks")).unwrap();
    for i in 0..3000 {
        fs::write(b.path(&format!("Notes/{i}.md")), "x").unwrap();
        fs::write(b.path(&format!("Tasks/{i}.md")), task(i % 2 == 0, "", "")).unwrap();
    }
    b.app.tick();
    assert_eq!((b.app.notes.len(), b.app.task_counts().0), (3000, 1500));
    let start = Instant::now();
    b.app.tick();
    assert!(
        start.elapsed() < Duration::from_millis(500),
        "{:?}",
        start.elapsed()
    );
}
