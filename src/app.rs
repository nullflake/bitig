//! What the box does, without a screen: the note being written, its title and
//! tags, and every rule about when something is saved.
//!
//! The box only takes new notes; reading and changing them is up to Obsidian.
//! What was not saved yet is kept as a draft.

use crate::clock;
use crate::config::{self, Config, Places};
use crate::editor::{Editor, Move};
use crate::obsidian::{self, Vault};
use crate::{rules, store};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const AUTOSAVE: Duration = Duration::from_secs(2);
/// Vaults that the settings offer.
const VAULTS: usize = 5;

/// Where typed text goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Focus {
    #[default]
    Text,
    Title,
    Tags,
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

/// The name a note will get.
#[derive(Clone, Debug, PartialEq)]
pub struct Name {
    pub name: String,
    /// The number at its end, " 2", when the name alone is taken.
    pub number: String,
}

/// Something the tag list offers.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub tag: String,
    pub new: bool,
}

/// One of the values that the settings offer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Setting {
    Vault(usize),
    Notify(bool),
}

pub struct App {
    places: Places,
    pub config: Config,
    vault: Vault,
    /// False when the vault was not found.
    pub ready: bool,
    pub text: Editor,
    pub title: Editor,
    /// The tag being typed.
    pub typed: Editor,
    pub focus: Focus,
    pub tags: Vec<String>,
    /// Tags that the vault has, the most used one first.
    known: Vec<String>,
    /// Somebody has to read the tags of the vault.
    pub tags_wanted: bool,
    /// The marked choice in the tag list.
    pub marked: Option<usize>,
    pub vaults: Vec<PathBuf>,
    dirty: bool,
    edited: Instant,
    /// What went wrong.
    pub message: Option<String>,
    /// Closing failed once and the user was told.
    warned: bool,
    pub effects: Vec<Effect>,
}

impl App {
    pub fn new(places: Places) -> Self {
        let config = Config::load(&places);
        let ready = obsidian::is_vault(&config.vault);
        let mut app = App {
            vault: Vault::read(&config.vault),
            places,
            config,
            ready,
            text: Editor::new(""),
            title: Editor::new(""),
            typed: Editor::new(""),
            focus: Focus::Text,
            tags: vec![],
            known: vec![],
            tags_wanted: ready,
            marked: None,
            vaults: vec![],
            dirty: false,
            edited: Instant::now(),
            message: None,
            warned: false,
            effects: vec![],
        };
        app.load_draft();
        if !ready {
            app.load_vaults();
        }
        app
    }

    // The draft -------------------------------------------------------------

    fn draft(&self) -> PathBuf {
        self.places.state.join("draft.md")
    }

    fn state(&self) -> PathBuf {
        self.places.state.join("state.toml")
    }

    fn load_draft(&mut self) {
        match store::read(&self.draft()) {
            Ok(text) => self.text = Editor::new(&text),
            Err(e) => self.fail(format!("Could not read the draft: {e}")),
        }
        let state = store::read(&self.state()).unwrap_or_default();
        for (name, value) in config::values(&state) {
            match name {
                "title" => self.title = Editor::new(value),
                "tags" => {
                    self.tags = value
                        .split(',')
                        .filter(|t| !t.is_empty())
                        .map(String::from)
                        .collect();
                }
                _ => {}
            }
        }
    }

    /// False means that the note only exists in the box.
    fn save_draft(&mut self) -> bool {
        if !self.dirty {
            return true;
        }
        let _ = std::fs::create_dir_all(&self.places.state);
        // File names cannot have a quotation mark either.
        let state = format!(
            "title = \"{}\"\ntags = \"{}\"\n",
            self.title.text().replace('"', " "),
            self.tags.join(",")
        );
        let written = store::write(&self.draft(), self.text.text())
            .and_then(|()| store::write(&self.state(), &state));
        if let Err(e) = written {
            self.fail(format!("Could not save the draft: {e}"));
            return false;
        }
        self.dirty = false;
        true
    }

    fn fail(&mut self, text: impl Into<String>) {
        self.message = Some(text.into());
    }

    fn changed(&mut self) {
        self.dirty = true;
        self.edited = Instant::now();
        self.message = None;
        self.warned = false;
    }

    // What is shown ---------------------------------------------------------

    pub fn vault(&self) -> &Path {
        &self.config.vault
    }

    /// The name the note would get now; None while there is no note.
    pub fn name(&self) -> Option<Name> {
        let title = rules::title_name(self.title.text());
        let name = if !title.is_empty() {
            title
        } else if self.text.text().trim().is_empty() {
            return None;
        } else {
            let stamp = clock::now().format("YYYY-MM-DD HH.mm");
            rules::text_name(self.text.text(), &stamp)
        };
        let free = store::free(self.vault.notes(), &name);
        Some(Name {
            number: free.strip_prefix(&name).unwrap_or_default().into(),
            name: free,
        })
    }

    /// Files of the pictures in the text.
    pub fn pictures(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for part in self.text.text().split("![[").skip(1) {
            let Some(end) = part.find(']') else { continue };
            let name = part[..end].split(['|', '#']).next().unwrap_or_default();
            if name.is_empty() || name.contains(['/', '\n']) {
                continue;
            }
            let path = self.vault.files().join(name);
            if path.is_file() && !out.contains(&path) {
                out.push(path);
            }
        }
        out
    }

    // Writing ---------------------------------------------------------------

    pub fn active(&self) -> &Editor {
        match self.focus {
            Focus::Text => &self.text,
            Focus::Title => &self.title,
            Focus::Tags => &self.typed,
        }
    }

    pub fn active_mut(&mut self) -> &mut Editor {
        match self.focus {
            Focus::Text => &mut self.text,
            Focus::Title => &mut self.title,
            Focus::Tags => &mut self.typed,
        }
    }

    /// Runs an edit where the cursor is and notices whether anything changed.
    pub fn edit(&mut self, change: impl FnOnce(&mut Editor)) {
        if !self.ready {
            return;
        }
        let editor = self.active_mut();
        let before = editor.revision;
        change(editor);
        if editor.revision == before {
            return;
        }
        self.changed();
        if self.focus == Focus::Tags {
            let empty = self.typed.text().trim().is_empty();
            self.marked = (!empty).then_some(0);
        }
    }

    /// Text that was typed or pasted. Title and tags have a single line.
    pub fn insert(&mut self, text: &str) {
        if self.focus == Focus::Text {
            return self.edit(|e| e.insert(text));
        }
        let line = text.trim_end_matches(['\n', '\r']);
        let line = line.replace(['\n', '\r', '\t'], " ");
        self.edit(|e| e.insert(&line));
    }

    pub fn focus(&mut self, to: Focus) {
        if self.focus != to {
            self.focus = to;
            self.marked = None;
        }
    }

    /// From the text to the title, the tags and back to the text.
    pub fn next(&mut self, back: bool) {
        self.focus(match (self.focus, back) {
            (Focus::Text, false) | (Focus::Tags, true) => Focus::Title,
            (Focus::Title, false) | (Focus::Text, true) => Focus::Tags,
            (Focus::Tags, false) | (Focus::Title, true) => Focus::Text,
        });
    }

    // Tags ------------------------------------------------------------------

    /// The tags of a vault, once they have been read.
    pub fn found_tags(&mut self, vault: &Path, tags: Vec<String>) {
        if vault == self.config.vault {
            self.known = tags;
        }
    }

    /// What the list offers for what was typed: tags that begin with it, tags
    /// that contain it, and a new one.
    pub fn choices(&self) -> Vec<Choice> {
        let typed = self.typed.text().trim().trim_start_matches('#');
        let wanted = rules::fold(typed);
        let is = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
        let chosen = |tag: &str| self.tags.iter().any(|t| is(t, tag));
        let mut found: Vec<(u8, &String)> = self
            .known
            .iter()
            .filter(|tag| !chosen(tag))
            .filter_map(|tag| {
                let folded = rules::fold(tag);
                let rank = match folded.find(&wanted)? {
                    _ if is(tag, typed) => 0,
                    0 => 1,
                    _ => 2,
                };
                Some((rank, tag))
            })
            .collect();
        found.sort_by_key(|(rank, _)| *rank);
        let mut out: Vec<Choice> = found
            .into_iter()
            .map(|(_, tag)| Choice {
                tag: tag.clone(),
                new: false,
            })
            .collect();
        if let Some(tag) = rules::new_tag(typed)
            && !chosen(&tag)
            && !self.known.iter().any(|t| is(t, &tag))
        {
            out.push(Choice { tag, new: true });
        }
        out
    }

    pub fn mark(&mut self, by: isize) {
        let len = self.choices().len();
        self.marked = match self.marked {
            _ if len == 0 => None,
            None => Some(if by > 0 { 0 } else { len - 1 }),
            Some(at) => Some(at.saturating_add_signed(by).min(len - 1)),
        };
    }

    /// Takes a tag from the list; false when there was none to take.
    pub fn choose_tag(&mut self, at: Option<usize>) -> bool {
        let Some(choice) = at.and_then(|at| self.choices().into_iter().nth(at)) else {
            return false;
        };
        self.tags.push(choice.tag);
        self.changed();
        self.forget_typed();
        true
    }

    pub fn forget_typed(&mut self) {
        self.typed = Editor::new("");
        self.marked = None;
    }

    pub fn remove_tag(&mut self, tag: &str) {
        self.tags.retain(|t| t != tag);
        self.changed();
    }

    // Saving ----------------------------------------------------------------

    /// Writes the note into the vault and closes the box.
    pub fn submit(&mut self, open: bool) {
        if !self.ready {
            return;
        }
        self.message = None;
        // A tag that was typed but not taken yet is meant as well.
        if !self.typed.text().trim().is_empty() {
            self.choose_tag(Some(self.marked.unwrap_or(0)));
        }
        if self.name().is_none() {
            return;
        }
        match self.commit() {
            Err(e) => self.fail(format!("Could not save the note: {e}")),
            Ok(path) => {
                if open {
                    self.effects.push(Effect::Open(path));
                } else if self.config.notify {
                    self.effects.push(self.notice(path));
                }
                self.text = Editor::new("");
                self.title = Editor::new("");
                self.tags.clear();
                self.forget_typed();
                self.dirty = true;
                self.save_draft(); // empties it
                self.effects.push(Effect::Close);
            }
        }
    }

    fn commit(&mut self) -> Result<PathBuf, String> {
        let root = &self.config.vault;
        if !obsidian::is_vault(root) {
            return Err("the vault is not there any more".into());
        }
        // Obsidian's settings may have changed since the box was opened.
        self.vault = Vault::read(root);
        let template = self
            .vault
            .template()
            .map_err(|e| format!("the template cannot be read, {e}"))?;
        let name = self.name().map(|n| n.name).unwrap_or_default();
        let note = rules::note(
            &template,
            &name,
            &self.tags,
            self.text.text(),
            &clock::now(),
        );
        store::create(self.vault.notes(), &name, "md", note.as_bytes())
    }

    fn notice(&self, path: PathBuf) -> Effect {
        let part = |p: Option<&OsStr>| p.unwrap_or_default().to_string_lossy().into_owned();
        Effect::Notify {
            title: format!("Saved to {}", part(path.parent().and_then(Path::file_name))),
            body: part(path.file_stem()),
            path,
        }
    }

    /// When the draft cannot be saved, the first try only warns.
    pub fn close(&mut self) {
        if self.ready && !self.save_draft() && !self.warned {
            self.warned = true;
            let why = self.message.take().unwrap_or_default();
            self.fail(format!("Close again to discard. {why}"));
            return;
        }
        self.effects.push(Effect::Close);
    }

    /// Called every second while the box is open.
    pub fn tick(&mut self) {
        if self.ready && self.dirty && self.edited.elapsed() >= AUTOSAVE {
            self.save_draft();
        }
    }

    // Pictures --------------------------------------------------------------

    /// The box gives way to the selection of a part of the screen.
    pub fn capture(&mut self) {
        if self.ready && self.save_draft() {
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
    }

    /// Stores a picture and puts it on a line of its own below the cursor's.
    pub fn add_picture(&mut self, bytes: &[u8], extension: &str) {
        if !self.ready {
            return;
        }
        let title = format!("Screenshot {}", clock::stamp());
        match store::create(self.vault.files(), &title, extension, bytes) {
            Err(e) => self.fail(format!("Could not save the picture: {e}")),
            Ok(path) => {
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                self.focus(Focus::Text);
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
                self.save_draft();
            }
        }
    }

    // Settings --------------------------------------------------------------

    pub fn load_vaults(&mut self) {
        let mut all = obsidian::vaults(&self.places.vaults);
        let now = &self.config.vault;
        if obsidian::is_vault(now) && !all.iter().take(VAULTS).any(|v| v == now) {
            all.retain(|v| v != now);
            all.insert(0, now.clone());
        }
        all.truncate(VAULTS);
        self.vaults = all;
    }

    /// Everything that can be chosen, in the order it is shown.
    pub fn settings(&self) -> Vec<Setting> {
        (0..self.vaults.len())
            .map(Setting::Vault)
            .chain([true, false].map(Setting::Notify))
            .collect()
    }

    pub fn is_set(&self, setting: Setting) -> bool {
        match setting {
            Setting::Vault(i) => self.vaults.get(i) == Some(&self.config.vault),
            Setting::Notify(on) => self.config.notify == on,
        }
    }

    pub fn set(&mut self, setting: Setting) {
        if self.is_set(setting) {
            return;
        }
        self.message = None;
        let (name, value) = match setting {
            Setting::Vault(i) => {
                let Some(path) = self.vaults.get(i).cloned() else {
                    return;
                };
                self.vault = Vault::read(&path);
                self.ready = obsidian::is_vault(&path);
                self.known.clear();
                self.tags_wanted = self.ready;
                self.config.vault = path;
                ("vault", self.config.vault.to_string_lossy().into_owned())
            }
            Setting::Notify(on) => {
                self.config.notify = on;
                ("notification", if on { "on" } else { "off" }.into())
            }
        };
        if let Err(e) = config::remember(&self.places.settings, name, &value) {
            self.fail(format!("Could not save the settings: {e}"));
        }
    }
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
