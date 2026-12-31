//! What Obsidian itself knows: its vaults, and where a vault keeps things.

use crate::{rules, store};
use serde_json::Value;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// Properties are at the top, so the rest of a long note is not read.
const TOP: u64 = 16 << 10;

/// The settings of a vault that decide what a new note looks like.
#[derive(Debug, Default, PartialEq)]
pub struct Vault {
    /// Folder for new notes; empty for the vault itself.
    notes: PathBuf,
    files: PathBuf,
    template: Option<PathBuf>,
}

fn json(path: &Path) -> Value {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// A path inside the vault, never one that leads out of it.
fn inside(path: &str) -> PathBuf {
    let parts = Path::new(path).components();
    if parts.clone().any(|p| p == Component::ParentDir) {
        return PathBuf::new();
    }
    parts
        .filter(|p| matches!(p, Component::Normal(_)))
        .collect()
}

impl Vault {
    pub fn read(root: &Path) -> Self {
        let app = json(&root.join(".obsidian/app.json"));
        let get = |name: &str| app[name].as_str().unwrap_or_default();
        let notes = if get("newFileLocation") == "folder" {
            inside(get("newFileFolderPath"))
        } else {
            PathBuf::new()
        };
        // "./" means beside the note.
        let files = match get("attachmentFolderPath") {
            "." => notes.clone(),
            path => match path.strip_prefix("./") {
                Some(below) => notes.join(inside(below)),
                None => inside(path),
            },
        };
        let template = inside(get("newFileTemplate"));
        Vault {
            notes: root.join(notes),
            files: root.join(files),
            template: (template != Path::new("")).then(|| root.join(template)),
        }
    }

    pub fn notes(&self) -> &Path {
        &self.notes
    }

    pub fn files(&self) -> &Path {
        &self.files
    }

    /// The template as it is now. Err when it is there but cannot be read.
    pub fn template(&self) -> Result<String, String> {
        for path in self.template_paths() {
            if path.is_file() {
                return store::read(&path);
            }
        }
        Ok(rules::TEMPLATE.into())
    }

    fn template_paths(&self) -> Vec<PathBuf> {
        self.template.iter().fold(vec![], |mut out, path| {
            let mut longer = path.clone().into_os_string();
            longer.push(".md");
            out.extend([path.clone(), longer.into()]);
            out
        })
    }

    /// Every tag in the vault, the most used one first.
    pub fn tags(&self, root: &Path) -> Vec<String> {
        let skip = self.template_paths();
        let mut count: HashMap<String, (String, usize)> = HashMap::new();
        let mut folders = vec![root.to_path_buf()];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
                let (path, name) = (entry.path(), entry.file_name());
                let hidden = name.to_string_lossy().starts_with('.');
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if hidden || skip.contains(&path) {
                    continue;
                }
                if kind.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|e| e == "md") {
                    for tag in rules::tags_of(&top(&path)) {
                        count.entry(tag.to_lowercase()).or_insert((tag, 0)).1 += 1;
                    }
                }
            }
        }
        let mut out: Vec<(String, usize)> = count.into_values().collect();
        out.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| rules::fold(&a.0).cmp(&rules::fold(&b.0)))
        });
        out.into_iter().map(|(tag, _)| tag).collect()
    }
}

fn top(path: &Path) -> String {
    let mut bytes = Vec::new();
    if let Ok(file) = File::open(path) {
        let _ = file.take(TOP).read_to_end(&mut bytes);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The vaults that Obsidian has opened before and that are still there.
pub fn vaults(list: &Path) -> Vec<PathBuf> {
    let list = json(list);
    let mut out: Vec<PathBuf> = list["vaults"]
        .as_object()
        .into_iter()
        .flat_map(|all| all.values())
        .filter_map(|v| v["path"].as_str())
        .map(PathBuf::from)
        .filter(|path| is_vault(path))
        .collect();
    out.sort_by_cached_key(|path| rules::fold(&path.to_string_lossy()));
    out
}

pub fn is_vault(path: &Path) -> bool {
    path.join(".obsidian").is_dir()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::Temp;

    fn vault(settings: &str) -> (Temp, Vault) {
        let t = Temp::new();
        fs::create_dir_all(t.0.join(".obsidian")).unwrap();
        fs::write(t.0.join(".obsidian/app.json"), settings).unwrap();
        let v = Vault::read(&t.0);
        (t, v)
    }

    #[test]
    fn places() {
        for (settings, notes, files) in [
            ("", "", ""),
            ("{}", "", ""),
            ("not json", "", ""),
            (r#"{"attachmentFolderPath":"/"}"#, "", ""),
            (r#"{"attachmentFolderPath":"Files"}"#, "", "Files"),
            (
                r#"{"newFileLocation":"folder","newFileFolderPath":"In/New","attachmentFolderPath":"./img"}"#,
                "In/New",
                "In/New/img",
            ),
            (
                r#"{"newFileLocation":"folder","newFileFolderPath":"In","attachmentFolderPath":"./"}"#,
                "In",
                "In",
            ),
            (
                r#"{"newFileLocation":"current","newFileFolderPath":"In"}"#,
                "",
                "",
            ),
            (
                r#"{"newFileLocation":"folder","newFileFolderPath":"../out","attachmentFolderPath":"/etc/../.."}"#,
                "",
                "",
            ),
        ] {
            let (t, v) = vault(settings);
            assert_eq!(v.notes(), t.0.join(notes), "{settings}");
            assert_eq!(v.files(), t.0.join(files), "{settings}");
        }
    }

    #[test]
    fn templates() {
        let (t, v) = vault(r#"{"newFileTemplate":"T/New"}"#);
        assert_eq!(v.template().as_deref(), Ok(rules::TEMPLATE), "missing");
        fs::create_dir(t.0.join("T")).unwrap();
        fs::write(t.0.join("T/New.md"), "one").unwrap();
        assert_eq!(v.template().as_deref(), Ok("one"));
        fs::write(t.0.join("T/New.md"), "two").unwrap();
        assert_eq!(v.template().as_deref(), Ok("two"), "read every time");
        fs::write(t.0.join("T/New.md"), [0xff]).unwrap();
        assert!(v.template().is_err());
        assert_eq!(vault("{}").1.template().as_deref(), Ok(rules::TEMPLATE));
    }

    #[test]
    fn tags_by_use() {
        let (t, v) = vault(r#"{"newFileTemplate":"Template.md"}"#);
        fs::create_dir(t.0.join("sub")).unwrap();
        for (name, tags) in [
            ("a.md", "[theme, Rules]"),
            ("sub/b.md", "rules"),
            ("c.md", "şarkı"),
            ("Template.md", "from-template"),
            (".obsidian/d.md", "hidden"),
            ("e.txt", "text"),
        ] {
            fs::write(t.0.join(name), format!("---\ntags: {tags}\n---\n")).unwrap();
        }
        let tags = v.tags(&t.0);
        assert_eq!(tags[0].to_lowercase(), "rules");
        assert_eq!(tags[1..], ["şarkı", "theme"]);
    }

    #[test]
    fn known_vaults() {
        let t = Temp::new();
        for name in ["b", "A"] {
            fs::create_dir_all(t.0.join(name).join(".obsidian")).unwrap();
        }
        let list = t.0.join("obsidian.json");
        let entry = |name: &str| format!(r#""{name}":{{"path":"{}"}}"#, t.0.join(name).display());
        let text = format!(
            r#"{{"vaults":{{{},{},{}}}}}"#,
            entry("b"),
            entry("gone"),
            entry("A")
        );
        fs::write(&list, text).unwrap();
        assert_eq!(vaults(&list), [t.0.join("A"), t.0.join("b")]);
        assert!(vaults(&t.0.join("none")).is_empty());
    }
}
