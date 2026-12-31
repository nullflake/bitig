use super::*;
use crate::config::tests::places;
use crate::store::tests::Temp;
use std::fs;
use std::os::unix::fs::PermissionsExt;

struct Bench {
    dir: Temp,
    app: App,
}

impl Bench {
    fn new() -> Self {
        Self::with(r#"{"newFileTemplate":"Template.md","attachmentFolderPath":"Files"}"#)
    }

    fn with(settings: &str) -> Self {
        let dir = Temp::new();
        let vault = dir.0.join("Documents/Obsidian");
        fs::create_dir_all(vault.join(".obsidian")).unwrap();
        fs::write(vault.join(".obsidian/app.json"), settings).unwrap();
        fs::write(vault.join("Template.md"), "---\ntags:\n---\n").unwrap();
        let app = App::new(places(&dir.0));
        Bench { dir, app }
    }

    /// Closes the box and opens it again, as a new process would.
    fn reopen(&mut self) {
        self.app.close();
        assert_eq!(self.app.effects, [Effect::Close], "{:?}", self.app.message);
        self.app = App::new(places(&self.dir.0));
    }

    fn write(&mut self, focus: Focus, text: &str) {
        self.app.focus(focus);
        for c in text.chars() {
            self.app.insert(&c.to_string());
        }
    }

    fn path(&self, path: &str) -> PathBuf {
        self.dir.0.join("Documents/Obsidian").join(path)
    }

    fn put(&self, path: &str, text: &str) {
        fs::create_dir_all(self.path(path).parent().unwrap()).unwrap();
        fs::write(self.path(path), text).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.path(path)).unwrap_or_else(|_| "MISSING".into())
    }

    fn read_tags(&mut self) {
        let vault = self.path("");
        let tags = Vault::read(&vault).tags(&vault);
        self.app
            .found_tags(self.app.vault().to_path_buf().as_path(), tags);
    }

    fn offered(&self) -> Vec<String> {
        let choices = self.app.choices().into_iter();
        choices
            .map(|c| if c.new { format!("+{}", c.tag) } else { c.tag })
            .collect()
    }

    fn name(&self) -> String {
        self.app.name().map_or("-".into(), |n| n.name)
    }
}

fn lock(path: &Path, locked: bool) {
    let mode = if locked { 0o500 } else { 0o700 };
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn a_note_goes_into_the_vault() {
    let mut b = Bench::new();
    b.write(Focus::Text, "Süt al\nve ekmek");
    b.app.submit(false);
    assert_eq!(b.read("Süt al.md"), "---\ntags:\n---\nSüt al\nve ekmek\n");
    assert_eq!(
        b.app.effects,
        [
            Effect::Notify {
                title: "Saved to Obsidian".into(),
                body: "Süt al".into(),
                path: b.path("Süt al.md"),
            },
            Effect::Close
        ]
    );
    b.app = App::new(places(&b.dir.0));
    assert_eq!(b.app.text.text(), "", "nothing is left for the next time");
}

#[test]
fn title_and_tags() {
    let mut b = Bench::new();
    b.write(Focus::Text, "https://a.b/c");
    assert_eq!(b.name(), "a.b");
    b.write(Focus::Title, "sleep: music");
    assert_eq!(b.name(), "sleep music");
    b.write(Focus::Tags, "Yeni Etiket");
    assert!(b.app.choose_tag(b.app.marked));
    // Not taken with Enter, but there when the note is saved.
    b.write(Focus::Tags, "music");
    b.app.submit(true);
    assert_eq!(
        b.read("sleep music.md"),
        "---\ntags:\n  - yeni-etiket\n  - music\n---\nhttps://a.b/c\n"
    );
    assert_eq!(
        b.app.effects,
        [Effect::Open(b.path("sleep music.md")), Effect::Close]
    );
}

#[test]
fn a_taken_name_gets_a_number() {
    let mut b = Bench::new();
    b.put("sleep.md", "old");
    b.write(Focus::Title, "sleep");
    let name = b.app.name().unwrap();
    assert_eq!(
        (name.name.as_str(), name.number.as_str()),
        ("sleep 2", " 2")
    );
    b.app.submit(false);
    assert_eq!(b.read("sleep.md"), "old");
    assert_eq!(b.read("sleep 2.md"), "---\ntags:\n---\n");
}

#[test]
fn an_empty_box_saves_nothing() {
    let mut b = Bench::new();
    b.app.submit(false);
    b.write(Focus::Text, " \n ");
    b.app.submit(false);
    b.write(Focus::Tags, "music");
    b.app.submit(false);
    assert!(b.app.effects.is_empty() && b.name() == "-");
    assert_eq!(fs::read_dir(b.path("")).unwrap().count(), 2);
    assert_eq!(b.app.tags, ["music"]);
}

#[test]
fn the_vault_says_where_and_how() {
    let mut b = Bench::with(
        r#"{"newFileLocation":"folder","newFileFolderPath":"In","attachmentFolderPath":"./img"}"#,
    );
    b.put("In/a.md", "");
    b.write(Focus::Text, "a");
    assert_eq!(b.name(), "a 2");
    b.app.add_picture(b"png", "png");
    assert_eq!(fs::read_dir(b.path("In/img")).unwrap().count(), 1);
    // Changed in Obsidian while the box is open.
    b.put(".obsidian/app.json", r#"{"newFileTemplate":"T.md"}"#);
    b.put("T.md", "---\ntags: [x]\n---\n# {{title}}\n");
    b.write(Focus::Tags, "y,");
    b.app.submit(false);
    assert!(
        b.read("a.md")
            .starts_with("---\ntags:\n  - x\n  - y\n---\n# a\na\n![[")
    );
}

#[test]
fn an_unreadable_template_is_told() {
    let mut b = Bench::new();
    fs::write(b.path("Template.md"), [0xff, 0xfe]).unwrap();
    b.write(Focus::Text, "x");
    b.app.submit(false);
    assert!(b.app.effects.is_empty() && b.app.message.as_ref().unwrap().contains("template"));
    assert_eq!(b.app.text.text(), "x");
}

#[test]
fn unfinished_notes_come_back() {
    let mut b = Bench::new();
    b.write(Focus::Text, "half\na note");
    b.write(Focus::Title, "My \"title\"");
    b.write(Focus::Tags, "one");
    b.app.choose_tag(Some(0));
    b.write(Focus::Tags, "two");
    b.app.choose_tag(Some(0));
    b.reopen();
    assert_eq!(b.app.text.text(), "half\na note");
    assert_eq!(b.app.title.text(), "My  title ");
    assert_eq!(
        (b.name().as_str(), b.app.tags.join(" ")),
        ("My title", "one two".into())
    );
    b.app.remove_tag("one");
    b.reopen();
    assert_eq!(b.app.tags, ["two"]);
    // Two seconds without typing are enough as well.
    b.write(Focus::Text, "!");
    b.app.edited = Instant::now().checked_sub(AUTOSAVE).unwrap();
    b.app.tick();
    assert_eq!(App::new(places(&b.dir.0)).text.text(), "half\na note!");
}

#[test]
fn nothing_is_lost_when_the_disk_refuses() {
    let mut b = Bench::new();
    b.write(Focus::Text, "keep me");
    lock(&b.path(""), true);
    b.app.submit(false);
    lock(&b.path(""), false);
    assert!(b.app.effects.is_empty());
    assert_eq!(
        b.app.message.as_deref(),
        Some("Could not save the note: permission denied")
    );
    assert_eq!(b.app.text.text(), "keep me");
    fs::remove_dir_all(b.path(".obsidian")).unwrap();
    b.app.submit(false);
    assert!(
        b.app
            .message
            .as_ref()
            .unwrap()
            .contains("not there any more")
    );
}

#[test]
fn closing_warns_before_discarding() {
    let mut b = Bench::new();
    fs::write(b.dir.0.join("state"), "in the way").unwrap();
    b.write(Focus::Text, "x");
    b.app.close();
    assert!(b.app.effects.is_empty());
    assert!(b.app.message.as_ref().unwrap().starts_with("Close again"));
    b.write(Focus::Text, "y");
    b.app.close();
    assert!(
        b.app.effects.is_empty(),
        "a changed text is warned about again"
    );
    b.app.close();
    assert_eq!(b.app.effects, [Effect::Close]);
}

#[test]
fn the_tag_list() {
    let mut b = Bench::new();
    for (name, tags) in [
        ("a", "rules"),
        ("b", "rules, theme"),
        ("c", "old-rules, şarkı"),
    ] {
        b.put(&format!("{name}.md"), &format!("---\ntags: {tags}\n---\n"));
    }
    b.read_tags();
    b.app.focus(Focus::Tags);
    assert_eq!(b.offered(), ["rules", "old-rules", "şarkı", "theme"]);
    assert_eq!(b.app.marked, None);
    assert!(!b.app.choose_tag(b.app.marked));
    b.write(Focus::Tags, "rul");
    assert_eq!(b.offered(), ["rules", "old-rules", "+rul"]);
    assert_eq!(b.app.marked, Some(0));
    b.app.mark(9);
    b.app.mark(-1);
    assert_eq!(b.app.marked, Some(1));
    b.app.choose_tag(b.app.marked);
    assert_eq!(b.app.tags, ["old-rules"]);
    b.write(Focus::Tags, "#Rules");
    assert_eq!(b.offered(), ["rules"], "chosen ones are not offered again");
    b.app.forget_typed();
    b.write(Focus::Tags, "SARKI");
    assert_eq!(b.offered(), ["şarkı", "+sarki"]);
    b.app.forget_typed();
    b.write(Focus::Tags, "42");
    assert!(b.offered().is_empty());
    b.app.mark(1);
    assert_eq!(b.app.marked, None);
}

#[test]
fn tags_of_another_vault_are_ignored() {
    let mut b = Bench::new();
    b.app.found_tags(Path::new("/other"), vec!["x".into()]);
    assert!(b.app.choices().is_empty());
}

#[test]
fn lines_stay_out_of_title_and_tags() {
    let mut b = Bench::new();
    b.app.focus(Focus::Title);
    b.app.insert("one\ntwo\r\n");
    assert_eq!(b.app.title.text(), "one two");
    b.app.focus(Focus::Text);
    b.app.insert("one\n\ttwo\n");
    assert_eq!(b.app.text.text(), "one\n\ttwo\n");
}

#[test]
fn pictures() {
    let mut b = Bench::new();
    b.write(Focus::Text, "one\ntwo");
    b.app.text.go(Move::Start, false);
    b.app.focus(Focus::Title);
    b.app.captured(Ok(Some(b"png".to_vec())));
    let name = fs::read_dir(b.path("Files")).unwrap().next().unwrap();
    let name = name.unwrap().file_name().into_string().unwrap();
    assert!(name.starts_with("Screenshot 2") && name.ends_with(".png"));
    assert_eq!(b.app.text.text(), format!("one\n![[{name}]]\ntwo"));
    assert_eq!(b.app.pictures(), [b.path("Files").join(&name)]);
    assert_eq!(b.app.title.text(), "");
    b.app.captured(Ok(None));
    assert_eq!(b.app.message, None);
    b.app.captured(Err("no camera".into()));
    assert_eq!(b.app.message.as_deref(), Some("no camera"));
    b.app.capture();
    assert_eq!(b.app.effects, [Effect::Capture]);
}

#[test]
fn settings_are_kept() {
    let mut b = Bench::new();
    fs::create_dir_all(b.dir.0.join("Second/.obsidian")).unwrap();
    let list = [b.path(""), b.dir.0.join("Second"), b.dir.0.join("Gone")]
        .iter()
        .enumerate()
        .map(|(i, p)| format!(r#""{i}":{{"path":"{}"}}"#, p.display()))
        .collect::<Vec<_>>()
        .join(",");
    fs::write(
        b.dir.0.join("obsidian.json"),
        format!(r#"{{"vaults":{{{list}}}}}"#),
    )
    .unwrap();
    b.app.load_vaults();
    assert_eq!(b.app.vaults.len(), 2);
    assert_eq!(b.app.settings().len(), 4);
    let is_set =
        |app: &App| -> Vec<bool> { app.settings().into_iter().map(|s| app.is_set(s)).collect() };
    assert_eq!(is_set(&b.app), [true, false, true, false]);
    b.write(Focus::Text, "hello");
    b.app.tags_wanted = false;
    for i in [1, 3] {
        b.app.set(b.app.settings()[i]);
    }
    assert!(b.app.tags_wanted && b.app.message.is_none());
    b.reopen();
    b.app.load_vaults();
    assert_eq!(is_set(&b.app), [false, true, false, true]);
    b.app.submit(false);
    assert_eq!(b.app.effects, [Effect::Close], "without a notification");
    assert!(b.dir.0.join("Second/hello.md").exists());
}

#[test]
fn a_missing_vault_is_not_created() {
    let t = Temp::new();
    let mut app = App::new(places(&t.0));
    app.insert("x");
    app.submit(false);
    app.capture();
    app.add_picture(b"x", "png");
    assert!(!app.ready && app.effects.is_empty() && app.text.text().is_empty());
    app.close();
    assert_eq!(app.effects, [Effect::Close]);
    assert_eq!(fs::read_dir(&t.0).unwrap().count(), 0);
}
