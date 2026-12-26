//! What the box does, without a screen: the text being written, the open file,
//! the lists and every rule about when something is saved.
//!
//! The box always opens ready for a new note. Text that was not saved yet is
//! kept as a draft; an open note or task saves itself.

use crate::clock;
use crate::config::{self, Config};
use crate::editor::{Editor, Move};
use crate::merge::merge;
use crate::rules::{self, Day, Task};
use crate::store::{self, Item, Trashed, base};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const AUTOSAVE: Duration = Duration::from_secs(2);
const FOLDER_LIMIT: usize = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tab {
    #[default]
    Notes,
    Tasks,
}

/// Things only the window can do.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Close,
    Open(PathBuf),
    Notify {
        title: String,
        body: String,
        path: PathBuf,
    },
    Capture,
}

/// The file being edited.
#[derive(Debug)]
struct Doc {
    name: String,
    tab: Tab,
    /// The task as it was put in the box, and the day written there.
    was: Task,
    shown: Option<Day>,
    /// The file as we last knew it.
    raw: String,
}

#[derive(Debug)]
enum Undo {
    Done { name: String, done: bool },
    Trash { name: String, file: Trashed },
}

pub struct App {
    config: Config,
    state: PathBuf,
    trash: PathBuf,
    /// False when the vault was not found.
    pub ready: bool,
    pub editor: Editor,
    current: Option<Doc>,
    /// The open file as last seen on disk, in the form shown in the box.
    loaded: String,
    dirty: bool,
    edited: Instant,
    /// Folder for the next note; empty for the default one.
    target: String,
    pub folders: Vec<String>,
    pub notes: Vec<Item>,
    pub tasks: Vec<Item>,
    reader: store::Tasks,
    pub tab: Tab,
    /// The kind of text in the box; the tab follows it when it changes.
    kind: Option<Tab>,
    pub message: Option<(String, bool)>,
    undo: Option<Undo>,
    /// Closing failed once and the user was told.
    warned: bool,
    pub effects: Vec<Effect>,
}

impl App {
    pub fn new(config: Config, state: PathBuf, trash: PathBuf) -> Self {
        let mut app = App {
            ready: config.vault.join(".obsidian").is_dir(),
            config,
            state,
            trash,
            editor: Editor::new(""),
            current: None,
            loaded: String::new(),
            dirty: false,
            edited: Instant::now(),
            target: String::new(),
            folders: vec![],
            notes: vec![],
            tasks: vec![],
            reader: store::Tasks::default(),
            tab: Tab::Notes,
            kind: None,
            message: None,
            undo: None,
            warned: false,
            effects: vec![],
        };
        if app.ready {
            app.show_draft();
            app.load_state();
            app.refresh();
        }
        app
    }

    fn load_state(&mut self) {
        let text = store::read(&self.state.join("state.toml")).unwrap_or_default();
        for (name, value) in config::values(&text) {
            match (name, value) {
                ("tab", "tasks") => self.tab = Tab::Tasks,
                // A folder choice only belongs to the text it was made for.
                ("folder", folder)
                    if !self.is_empty() && self.config.vault.join(folder).is_dir() =>
                {
                    self.set_target(folder);
                }
                _ => {}
            }
        }
        self.kind = self.kind_now();
    }

    fn save_state(&self) {
        let tab = if self.tab == Tab::Tasks {
            "tasks"
        } else {
            "notes"
        };
        let _ = std::fs::create_dir_all(&self.state);
        let text = format!("tab = \"{tab}\"\nfolder = \"{}\"\n", self.target);
        let _ = store::write(&self.state.join("state.toml"), &text);
    }

    // What is shown ------------------------------------------------------

    pub fn vault(&self) -> &Path {
        &self.config.vault
    }

    pub fn is_open(&self, tab: Tab, name: &str) -> bool {
        self.current
            .as_ref()
            .is_some_and(|d| d.tab == tab && d.name == name)
    }

    /// The heading above an open file.
    pub fn heading(&self) -> Option<&str> {
        let doc = self.current.as_ref()?;
        Some(if doc.tab == Tab::Tasks {
            "Task"
        } else {
            base(&doc.name)
        })
    }

    pub fn is_note_open(&self) -> bool {
        self.current.as_ref().is_some_and(|d| d.tab == Tab::Notes)
    }

    pub fn is_empty(&self) -> bool {
        self.editor.text().trim().is_empty()
    }

    pub fn is_new_task(&self) -> bool {
        self.current.is_none() && rules::is_task(self.editor.text())
    }

    /// Whether the text in the box is a task, new or open.
    pub fn is_task(&self) -> bool {
        self.current
            .as_ref()
            .map_or_else(|| self.is_new_task(), |d| d.tab == Tab::Tasks)
    }

    /// The folder of the text in the box.
    pub fn destination(&self) -> &str {
        match (self.is_task(), self.target.as_str()) {
            (true, _) => &self.config.tasks,
            (false, "") => &self.config.notes,
            (false, target) => target,
        }
    }

    pub fn can_undo(&self) -> bool {
        self.undo.is_some()
    }

    /// Says what saving will do before it happens. The flag marks a task.
    pub fn hint(&self) -> (String, bool) {
        let text = self.editor.text();
        if self.current.is_some() {
            return (if self.dirty { "Editing…" } else { "Saved" }.into(), false);
        }
        if self.is_empty() {
            return (String::new(), false);
        }
        let today = clock::today();
        match rules::tasks(text, today) {
            None if rules::is_task(text) => ("Write the task after +".into(), false),
            None => (
                format!("Note: {}", rules::note_name(text, &clock::stamp())),
                false,
            ),
            Some(new) if new.len() > 1 => (format!("{} tasks will be added", new.len()), true),
            Some(new) => (format!("Task: {}", described(&new[0], today)), true),
        }
    }

    /// Open tasks, and how many of them are due.
    pub fn task_counts(&self) -> (usize, usize) {
        let today = clock::today();
        let open = self.tasks.iter().filter(|t| !t.done);
        (
            open.clone().count(),
            open.filter(|t| t.day.is_some_and(|d| d <= today)).count(),
        )
    }

    /// Files of the pictures in the text.
    pub fn pictures(&self) -> Vec<PathBuf> {
        let dir = self.images_dir();
        let mut out = Vec::new();
        for part in self.editor.text().split("![[").skip(1) {
            let Some(end) = part.find(']') else { continue };
            let name = part[..end].split(['|', '#']).next().unwrap_or_default();
            if name.is_empty() || name.contains(['/', '\n']) {
                continue;
            }
            let path = dir.join(name);
            if path.is_file() && !out.contains(&path) {
                out.push(path);
            }
        }
        out
    }

    // Files ---------------------------------------------------------------

    fn dir(&self, tab: Tab) -> PathBuf {
        match (tab, self.target.as_str()) {
            (Tab::Tasks, _) => self.config.vault.join(&self.config.tasks),
            (Tab::Notes, "") => self.config.vault.join(&self.config.notes),
            (Tab::Notes, target) => self.config.vault.join(target),
        }
    }

    fn images_dir(&self) -> PathBuf {
        self.config.vault.join(self.config.images())
    }

    pub fn path(&self, tab: Tab, name: &str) -> PathBuf {
        self.dir(tab).join(name)
    }

    fn doc_path(&self, doc: &Doc) -> PathBuf {
        self.path(doc.tab, &doc.name)
    }

    fn refresh(&mut self) {
        self.notes = store::notes(&self.dir(Tab::Notes));
        self.tasks = self.reader.list(&self.dir(Tab::Tasks));
    }

    fn set_target(&mut self, folder: &str) {
        self.target = if folder == self.config.notes {
            String::new()
        } else {
            folder.into()
        };
    }

    fn fail(&mut self, text: impl Into<String>) {
        self.message = Some((text.into(), true));
    }

    fn draft(&self) -> PathBuf {
        self.state.join("draft.md")
    }

    // The open file -------------------------------------------------------

    /// A file's text in the form shown in the box.
    fn view_of(doc: &Doc, raw: &str) -> String {
        match doc.tab {
            Tab::Notes => raw.into(),
            Tab::Tasks => rules::view_task(&rules::read_task(base(&doc.name), raw)),
        }
    }

    fn parsed(&self, doc: &Doc) -> Task {
        rules::parse_view(self.editor.text(), &doc.was, doc.shown, clock::today())
    }

    /// The text as it would read after saving: a date instead of "tomorrow".
    fn settled(&self, doc: &Doc) -> String {
        match doc.tab {
            Tab::Notes => self.editor.text().into(),
            Tab::Tasks => rules::view_task(&self.parsed(doc)),
        }
    }

    /// Takes over what the disk holds.
    fn adopt(&mut self, raw: String) {
        let Some(doc) = &mut self.current else { return };
        if doc.tab == Tab::Tasks {
            doc.was = rules::read_task(base(&doc.name), &raw);
            doc.shown = doc.was.day;
        }
        self.loaded = Self::view_of(doc, &raw);
        doc.raw = raw;
        self.editor.follow(&self.loaded);
        self.dirty = false;
    }

    /// Both sides changed the same words: ours becomes a file of its own.
    fn keep_both(&mut self, remote: String) -> bool {
        let Some(doc) = &self.current else {
            return false;
        };
        let title = format!("{} (conflict)", base(&doc.name));
        let mut text = self.editor.text().to_string();
        if doc.tab == Tab::Tasks {
            let mut mine = self.parsed(doc);
            mine.body = format!("{}\n{}", mine.title, mine.body);
            mine.title.clone_from(&title);
            text = rules::task_content(&doc.raw, &mine);
        }
        match store::create(&self.dir(doc.tab), &title, "md", text.as_bytes()) {
            Err(e) => {
                self.fail(format!("Changed elsewhere, could not save your copy: {e}"));
                false
            }
            Ok(path) => {
                self.adopt(remote);
                let name = path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                self.fail(format!("Changed elsewhere. Your version is now: {name}"));
                self.refresh();
                true
            }
        }
    }

    /// Makes the text safe: a new one as the draft, an open file as itself.
    /// False means that the text only exists in the box.
    fn save(&mut self) -> bool {
        if !self.dirty {
            return true;
        }
        let Some(doc) = self.current.take() else {
            let _ = std::fs::create_dir_all(&self.state);
            if let Err(e) = store::write(&self.draft(), self.editor.text()) {
                self.fail(format!("Could not save the draft: {e}"));
                return false;
            }
            self.dirty = false;
            return true;
        };
        let path = self.doc_path(&doc);
        let exists = path.exists();
        let (raw, loaded) = (doc.raw.clone(), self.loaded.clone());
        let mine = self.settled(&doc);
        let read = store::read(&path);
        let view = read
            .as_ref()
            .map(|raw| Self::view_of(&doc, raw))
            .unwrap_or_default();
        self.current = Some(doc);
        let remote = match read {
            Err(e) => {
                self.fail(format!("Could not read the file, not saved: {e}"));
                return false;
            }
            // Deleted meanwhile: what is written here becomes a file again.
            Ok(_) if !exists => raw,
            Ok(remote) => remote,
        };
        if exists && view != loaded {
            match merge(&loaded, &mine, &view) {
                None => return self.keep_both(remote),
                Some(text) if text != mine => self.editor.follow(&text),
                Some(_) => {}
            }
        }
        self.write_open(&path, &remote)
    }

    fn write_open(&mut self, path: &Path, remote: &str) -> bool {
        let Some(doc) = &self.current else {
            return false;
        };
        if doc.tab == Tab::Notes {
            let text = self.editor.text().to_string();
            if let Err(e) = store::write(path, &text) {
                self.fail(format!("Could not save: {e}"));
                return false;
            }
            self.loaded.clone_from(&text);
            self.current.as_mut().expect("a file is open").raw = text;
            self.dirty = false;
            return true;
        }
        let task = self.parsed(doc);
        let content = rules::task_content(remote, &task);
        let old = rules::note_name(&doc.was.title, "");
        if let Err(e) = store::write(path, &content) {
            self.fail(format!("Could not save the task: {e}"));
            return false;
        }
        let mut name = doc.name.clone();
        self.reader.forget(&name);
        // The first line changed, so the file is renamed too.
        let new = rules::note_name(&task.title, "");
        if new != old {
            match store::rename(&self.dir(Tab::Tasks), &name, &new) {
                Ok(renamed) => name = renamed,
                Err(e) => {
                    self.fail(format!("Could not rename the task: {e}"));
                    return false;
                }
            }
        }
        let doc = self.current.as_mut().expect("a file is open");
        doc.name = name;
        doc.was = rules::read_task(base(&doc.name), &content);
        doc.raw.clone_from(&content);
        self.loaded = Self::view_of(doc, &content);
        self.dirty = false;
        if self.loaded != rules::view_task(&task) {
            self.adopt(content); // the name was taken and got a number
        }
        true
    }

    /// Back to a new note, with the text left unfinished last time.
    fn show_draft(&mut self) -> bool {
        if !self.save() {
            return false;
        }
        self.current = None;
        self.loaded.clear();
        let text = match store::read(&self.draft()) {
            Ok(text) => text,
            Err(e) => {
                self.fail(format!("Could not read the draft: {e}"));
                String::new()
            }
        };
        self.editor = Editor::new(&text);
        self.kind = self.kind_now();
        true
    }

    // Actions -------------------------------------------------------------

    /// Runs an edit and notices whether the text changed.
    pub fn edit(&mut self, change: impl FnOnce(&mut Editor)) {
        let before = self.editor.revision;
        change(&mut self.editor);
        if self.editor.revision == before || !self.ready {
            return;
        }
        self.dirty = true;
        self.edited = Instant::now();
        self.message = None;
        self.undo = None;
        self.warned = false;
        if self.current.is_none() {
            let kind = self.kind_now();
            if let Some(tab) = kind.filter(|_| kind != self.kind) {
                self.tab = tab;
            }
            self.kind = kind;
        }
    }

    fn kind_now(&self) -> Option<Tab> {
        if self.is_empty() {
            return None;
        }
        Some(if rules::is_task(self.editor.text()) {
            Tab::Tasks
        } else {
            Tab::Notes
        })
    }

    pub fn open(&mut self, tab: Tab, name: &str) {
        if self.is_open(tab, name) || !self.save() {
            return;
        }
        let path = self.path(tab, name);
        if !path.exists() {
            self.fail("It is not there any more");
            self.refresh();
            return;
        }
        match store::read(&path) {
            Err(e) => self.fail(format!("Could not read the file: {e}")),
            Ok(raw) => {
                let doc = Doc {
                    name: name.into(),
                    tab,
                    was: Task::default(),
                    shown: None,
                    raw: String::new(),
                };
                self.current = Some(doc);
                self.adopt(raw);
                self.editor = Editor::new(&self.loaded);
                self.message = None;
                self.undo = None;
            }
        }
    }

    /// Esc: from an open file to the new note, and from there out of the box.
    pub fn back(&mut self) {
        if self.current.is_none() {
            return self.close();
        }
        self.message = None;
        if self.leave() {
            self.refresh();
        }
    }

    /// Puts an open file away. When it cannot be saved, the first try only warns.
    fn leave(&mut self) -> bool {
        if !self.save() && !self.warned {
            self.warn();
            return false;
        }
        self.dirty = false;
        self.warned = false;
        self.show_draft()
    }

    fn warn(&mut self) {
        self.warned = true;
        let why = self.message.take().map(|(m, _)| m).unwrap_or_default();
        self.fail(format!("Close again to discard. {why}"));
    }

    /// Ctrl+Enter.
    pub fn submit(&mut self) {
        if !self.ready {
            return;
        }
        self.message = None;
        let done = if self.current.is_some() {
            self.save() && self.message.is_none() && self.announce_open()
        } else {
            self.commit()
        };
        if done {
            self.save_state();
            self.effects.push(Effect::Close);
        }
    }

    fn announce_open(&mut self) -> bool {
        let Some(doc) = &self.current else {
            return false;
        };
        let (folder, title) = match doc.tab {
            Tab::Tasks => (self.config.tasks.clone(), doc.was.title.clone()),
            Tab::Notes => (self.destination().into(), base(&doc.name).into()),
        };
        let path = self.doc_path(doc);
        self.effects.push(Effect::Notify {
            title: format!("Saved to {folder}"),
            body: title,
            path,
        });
        true
    }

    /// Writes the new note or tasks into the vault.
    fn commit(&mut self) -> bool {
        let text = self.editor.text().to_string();
        let today = clock::today();
        let new = rules::tasks(&text, today);
        if text.trim().is_empty() || (new.is_none() && rules::is_task(&text)) {
            return false;
        }
        let notice = if let Some(new) = new {
            let Some(path) = self.add_tasks(&new) else {
                return false;
            };
            match &new[..] {
                [task] => Effect::Notify {
                    title: "Task added".into(),
                    body: described(task, today),
                    path,
                },
                _ => Effect::Notify {
                    title: format!("{} tasks added", new.len()),
                    body: String::new(),
                    path,
                },
            }
        } else {
            let title = rules::note_name(&text, &clock::stamp());
            let end = if text.ends_with('\n') { "" } else { "\n" };
            match store::create(
                &self.dir(Tab::Notes),
                &title,
                "md",
                format!("{text}{end}").as_bytes(),
            ) {
                Err(e) => {
                    self.fail(format!("Could not save the note: {e}"));
                    return false;
                }
                Ok(path) => {
                    let body = path
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    Effect::Notify {
                        title: format!("Saved to {}", self.destination()),
                        body,
                        path,
                    }
                }
            }
        };
        self.effects.push(notice);
        self.editor = Editor::new("");
        self.kind = None;
        self.target.clear();
        self.dirty = true;
        self.save(); // empties the draft
        true
    }

    /// One file for each task, or none at all when one of them fails.
    fn add_tasks(&mut self, new: &[Task]) -> Option<PathBuf> {
        let dir = self.dir(Tab::Tasks);
        let mut written: Vec<PathBuf> = Vec::new();
        for task in new {
            let content = rules::task_content("", task);
            match store::create(
                &dir,
                &rules::note_name(&task.title, ""),
                "md",
                content.as_bytes(),
            ) {
                Ok(path) => written.push(path),
                Err(e) => {
                    self.fail(format!("Could not save the task: {e}"));
                    for path in &written {
                        let _ = std::fs::remove_file(path);
                    }
                    return None;
                }
            }
        }
        written.into_iter().next()
    }

    /// When the text cannot be saved, the first try only warns.
    pub fn close(&mut self) {
        if self.ready && !self.save() && !self.warned {
            self.warn();
            return;
        }
        if self.ready {
            self.save_state();
        }
        self.effects.push(Effect::Close);
    }

    pub fn show_tab(&mut self, tab: Tab) {
        self.tab = tab;
    }

    pub fn load_folders(&mut self) {
        let images = self.config.images();
        let (notes, tasks) = (&self.config.notes, &self.config.tasks);
        self.folders = std::iter::once(notes.clone())
            .chain(
                store::folders(&self.config.vault)
                    .into_iter()
                    .filter(|f| *f != images && f != notes && f != tasks),
            )
            .take(FOLDER_LIMIT)
            .collect();
    }

    pub fn choose_folder(&mut self, folder: &str) {
        self.message = None;
        // An open note belongs to the folder that is about to change.
        if self.current.is_some() && !self.leave() {
            return;
        }
        self.set_target(folder);
        self.undo = None;
        self.refresh();
    }

    fn set_done(&mut self, name: &str, done: bool) -> bool {
        let path = self.path(Tab::Tasks, name);
        if !path.exists() {
            self.fail("Task not found, it changed elsewhere");
            return false;
        }
        let result =
            store::read(&path).and_then(|raw| store::write(&path, &rules::set_done(&raw, done)));
        self.reader.forget(name);
        if let Err(e) = &result {
            self.fail(format!("Could not save the task: {e}"));
        }
        result.is_ok()
    }

    pub fn toggle_task(&mut self, name: &str) {
        let Some(task) = self.tasks.iter().find(|t| t.name == name).cloned() else {
            return;
        };
        let same = self.is_open(Tab::Tasks, name);
        if !self.save() {
            return;
        }
        // Saving may have renamed it.
        let name = self
            .current
            .as_ref()
            .filter(|_| same)
            .map_or(task.name, |d| d.name.clone());
        if self.set_done(&name, !task.done) {
            if same {
                self.show_draft();
            }
            let what = if task.done { "Open again" } else { "Done" };
            self.message = Some((
                format!("{what}: {}", rules::shorten(&task.title, 48)),
                false,
            ));
            self.undo = Some(Undo::Done {
                name,
                done: task.done,
            });
        }
        self.refresh();
    }

    pub fn open_in_obsidian(&mut self, tab: Tab, name: &str) {
        let same = self.is_open(tab, name);
        if !self.save() {
            return;
        }
        let path = match &self.current {
            Some(doc) if same => self.doc_path(doc),
            _ => self.path(tab, name),
        };
        self.save_state();
        self.effects.extend([Effect::Open(path), Effect::Close]);
    }

    pub fn delete(&mut self, tab: Tab, name: &str) {
        let same = self.is_open(tab, name);
        // Unsaved words go to the trash too, so that undo brings them back.
        if same && !self.save() {
            return;
        }
        let name = self
            .current
            .as_ref()
            .filter(|_| same)
            .map_or(name.to_string(), |d| d.name.clone());
        match store::trash_into(&self.trash, &self.path(tab, &name)) {
            Err(e) => self.fail(format!("Could not move to trash: {e}")),
            Ok(file) => {
                if same {
                    self.show_draft();
                }
                self.message = Some((format!("{} moved to trash", base(&name)), false));
                self.undo = Some(Undo::Trash { name, file });
            }
        }
        self.refresh();
    }

    pub fn undo(&mut self) {
        let Some(undo) = self.undo.take() else { return };
        let done = match &undo {
            Undo::Done { name, done } => self.set_done(name, *done),
            Undo::Trash { name, file } => match file.restore() {
                Ok(()) => true,
                Err(e) => {
                    self.fail(format!("Could not undo, {e}: {}", base(name)));
                    false
                }
            },
        };
        if done {
            self.message = None;
        } else {
            self.undo = Some(undo);
        }
        self.refresh();
    }

    // Pictures --------------------------------------------------------------

    /// The box gives way to the selection of a part of the screen.
    pub fn capture(&mut self) {
        if self.ready && self.save() {
            self.message = None;
            self.effects.push(Effect::Capture);
        }
    }

    /// None when the selection was cancelled.
    pub fn captured(&mut self, result: Result<Option<Vec<u8>>, String>) {
        match result {
            Ok(None) => {}
            Ok(Some(bytes)) => self.add_picture(&bytes, "png"),
            Err(e) => self.fail(e),
        }
        self.refresh();
    }

    /// Stores a picture and puts it on a line of its own below the cursor's.
    pub fn add_picture(&mut self, bytes: &[u8], extension: &str) {
        if !self.ready {
            return;
        }
        let title = format!("Screenshot {}", clock::full_stamp());
        match store::create(&self.images_dir(), &title, extension, bytes) {
            Err(e) => self.fail(format!("Could not save the picture: {e}")),
            Ok(path) => {
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                self.edit(|e| {
                    e.erase_selection();
                    e.go(Move::LineEnd, false);
                    let text = e.text();
                    let at = e.cursor();
                    let before = if at == 0 || text[..at].ends_with('\n') {
                        ""
                    } else {
                        "\n"
                    };
                    let after = if at == text.len() { "\n" } else { "" };
                    e.insert(&format!("{before}![[{name}]]{after}"));
                });
                self.save();
            }
        }
    }

    // Time --------------------------------------------------------------------

    /// Called every second while the box is open.
    pub fn tick(&mut self) {
        if !self.ready {
            return;
        }
        if self.dirty && self.edited.elapsed() >= AUTOSAVE {
            self.save();
        }
        self.follow_disk();
        self.refresh();
    }

    /// Shows changes made to the open file elsewhere.
    fn follow_disk(&mut self) {
        let Some(doc) = &self.current else { return };
        let path = self.doc_path(doc);
        if !path.exists() {
            return;
        }
        let Ok(raw) = store::read(&path) else { return };
        let view = Self::view_of(doc, &raw);
        if view == self.loaded {
            return;
        }
        let mine = self.settled(doc);
        match merge(&self.loaded, &mine, &view) {
            None => drop(self.keep_both(raw)),
            Some(text) if text == view => self.adopt(raw),
            Some(text) => {
                if text != mine {
                    self.editor.follow(&text);
                }
                self.loaded = view;
                self.dirty = true;
            }
        }
    }
}

fn described(task: &Task, today: Day) -> String {
    let title = rules::shorten(&task.title, 48);
    match task.day {
        Some(day) => format!("{title}  ·  {}", rules::day_label(day, today)),
        None => title.into(),
    }
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
