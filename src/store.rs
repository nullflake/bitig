//! Notes and tasks on disk. Nothing here overwrites a file it was not asked to.

use crate::{clock, rules};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// File name with ".md".
    pub name: String,
    pub title: String,
    pub modified: SystemTime,
    pub day: Option<rules::Day>,
    pub done: bool,
    size: u64,
}

pub fn base(name: &str) -> &str {
    name.strip_suffix(".md").unwrap_or(name)
}

/// The file's text, "" when there is no file.
pub fn read(path: &Path) -> Result<String, String> {
    match fs::read(path) {
        Ok(bytes) => String::from_utf8(bytes).map_err(|_| "it is not a text file".into()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(reason(&e)),
    }
}

fn reason(e: &std::io::Error) -> String {
    match e.kind() {
        ErrorKind::PermissionDenied => "permission denied".into(),
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => "the disk is full".into(),
        ErrorKind::ReadOnlyFilesystem => "the disk is read-only".into(),
        ErrorKind::NotFound => "it is not there".into(),
        _ => e.to_string(),
    }
}

/// Replaces a file in one step, so that a crash or a full disk leaves the old
/// text and not half of the new one.
pub fn write(path: &Path, text: &str) -> Result<(), String> {
    let path = &fs::canonicalize(path).unwrap_or_else(|_| path.into());
    let dir = path.parent().unwrap_or(Path::new("/"));
    let temp = dir.join(format!(".bitig-{}.tmp", std::process::id()));
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&temp)?;
        if let Ok(old) = fs::metadata(path) {
            file.set_permissions(old.permissions())?;
        }
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&temp, path)
    })();
    result.map_err(|e| {
        let _ = fs::remove_file(&temp);
        reason(&e)
    })
}

/// Creates a file under the first free name, "title 2" and so on.
pub fn create(dir: &Path, title: &str, extension: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| reason(&e))?;
    for name in names(title, extension) {
        let path = dir.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                return match file.write_all(bytes).and_then(|()| file.sync_all()) {
                    Ok(()) => Ok(path),
                    Err(e) => {
                        let _ = fs::remove_file(&path);
                        Err(reason(&e))
                    }
                };
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(reason(&e)),
        }
    }
    Err("no free name".into())
}

fn names(title: &str, extension: &str) -> impl Iterator<Item = String> {
    let first = format!("{title}.{extension}");
    std::iter::once(first).chain((2..100_000).map(move |i| format!("{title} {i}.{extension}")))
}

/// Moves a file without ever replacing another one.
fn move_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(()),
        // Another disk, or a file system without this kind of rename.
        Err(rustix::io::Errno::XDEV | rustix::io::Errno::INVAL | rustix::io::Errno::NOSYS) => {
            let bytes = fs::read(from)?;
            let mut file = OpenOptions::new().write(true).create_new(true).open(to)?;
            file.write_all(&bytes)?;
            if let Ok(modified) = fs::metadata(from).and_then(|m| m.modified()) {
                let _ = file.set_modified(modified);
            }
            file.sync_all()?;
            fs::remove_file(from)
        }
        Err(e) => Err(e.into()),
    }
}

/// Gives a file a new title and returns its new name, numbered if taken.
pub fn rename(dir: &Path, name: &str, title: &str) -> Result<String, String> {
    for new in names(title, "md") {
        if new == name {
            return Ok(new);
        }
        match move_new(&dir.join(name), &dir.join(&new)) {
            Ok(()) => return Ok(new),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(reason(&e)),
        }
    }
    Err("no free name".into())
}

/// Where a deleted file went.
#[derive(Debug)]
pub struct Trashed {
    from: PathBuf,
    file: PathBuf,
    info: PathBuf,
}

/// Follows the freedesktop.org trash specification.
pub fn trash_into(trash: &Path, path: &Path) -> Result<Trashed, String> {
    let (files, infos) = (trash.join("files"), trash.join("info"));
    for dir in [&files, &infos] {
        fs::create_dir_all(dir).map_err(|e| reason(&e))?;
    }
    let (n, name) = (
        clock::now(),
        path.file_name().unwrap_or_default().to_string_lossy(),
    );
    let text = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}T{:02}:{:02}:{:02}\n",
        encode(&path.to_string_lossy(), true),
        rules::iso(n.day),
        n.hour,
        n.minute,
        n.second
    );
    for title in names(base(&name), "md") {
        let (file, info) = (files.join(&title), infos.join(format!("{title}.trashinfo")));
        match OpenOptions::new().write(true).create_new(true).open(&info) {
            Ok(mut f) => {
                let moved = f
                    .write_all(text.as_bytes())
                    .and_then(|()| move_new(path, &file));
                match moved {
                    Ok(()) => {
                        return Ok(Trashed {
                            from: path.into(),
                            file,
                            info,
                        });
                    }
                    Err(e) => {
                        let _ = fs::remove_file(&info);
                        if e.kind() != ErrorKind::AlreadyExists {
                            return Err(reason(&e));
                        }
                    }
                }
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(reason(&e)),
        }
    }
    Err("no free name in the trash".into())
}

impl Trashed {
    pub fn restore(&self) -> Result<(), String> {
        move_new(&self.file, &self.from).map_err(|e| match e.kind() {
            ErrorKind::AlreadyExists => "the name is taken".into(),
            _ => reason(&e),
        })?;
        let _ = fs::remove_file(&self.info);
        Ok(())
    }
}

/// Percent-encoding for links; `path` keeps slashes.
pub fn encode(text: &str, path: bool) -> String {
    text.bytes()
        .map(|c| match c {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(c).to_string()
            }
            b'/' if path => "/".into(),
            c => format!("%{c:02X}"),
        })
        .collect()
}

/// The notes of a folder, newest first.
pub fn notes(dir: &Path) -> Vec<Item> {
    let mut out: Vec<Item> = files(dir).collect();
    out.sort_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

fn files(dir: &Path) -> impl Iterator<Item = Item> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if name.starts_with('.') || !name.ends_with(".md") {
                return None;
            }
            let meta = fs::metadata(entry.path())
                .ok()
                .filter(fs::Metadata::is_file)?;
            Some(Item {
                title: base(&name).into(),
                modified: meta.modified().ok()?,
                size: meta.len(),
                name,
                day: None,
                done: false,
            })
        })
}

/// Tasks have to be read to know whether they are done; unchanged files are
/// read only once.
#[derive(Default)]
pub struct Tasks {
    seen: HashMap<String, Item>,
}

impl Tasks {
    /// Open tasks first, by day and then newest first. Finished ones follow.
    pub fn list(&mut self, dir: &Path) -> Vec<Item> {
        let mut out: Vec<Item> = files(dir)
            .map(|mut item| {
                let known = self.seen.get(&item.name);
                if let Some(old) =
                    known.filter(|o| o.modified == item.modified && o.size == item.size)
                {
                    return old.clone();
                }
                if let Ok(bytes) = fs::read(dir.join(&item.name)) {
                    let task = rules::read_task(&item.title, &String::from_utf8_lossy(&bytes));
                    (item.title, item.day, item.done) = (task.title, task.day, task.done);
                }
                item
            })
            .collect();
        self.seen = out.iter().map(|i| (i.name.clone(), i.clone())).collect();
        out.sort_by(|a, b| {
            let day = |i: &Item| {
                if i.done {
                    i64::MAX
                } else {
                    i.day.unwrap_or(i64::MAX)
                }
            };
            (a.done.cmp(&b.done))
                .then(day(a).cmp(&day(b)))
                .then(b.modified.cmp(&a.modified))
                .then_with(|| a.name.cmp(&b.name))
        });
        out
    }

    /// For our own writes, which may leave time and size unchanged.
    pub fn forget(&mut self, name: &str) {
        self.seen.remove(name);
    }
}

/// Folders of the vault, two levels deep.
pub fn folders(root: &Path) -> Vec<String> {
    let inside = |dir: &Path| -> Vec<String> {
        let entries = fs::read_dir(dir).into_iter().flatten().flatten();
        entries
            .filter(|e| e.path().is_dir())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| !n.starts_with('.'))
            .collect()
    };
    let mut out = Vec::new();
    for top in inside(root) {
        out.extend(
            inside(&root.join(&top))
                .into_iter()
                .map(|sub| format!("{top}/{sub}")),
        );
        out.push(top);
    }
    out.sort_by_cached_key(|path| rules::fold(path));
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::time::Duration;

    pub struct Temp(pub PathBuf);

    impl Temp {
        pub fn new() -> Self {
            use std::sync::atomic::{AtomicU32, Ordering};
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("bitig-test-{}-{n}", std::process::id()));
            fs::create_dir_all(&dir).unwrap();
            Temp(dir)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    pub fn age(path: &Path, seconds: u64) {
        let when = SystemTime::now() - Duration::from_secs(seconds);
        OpenOptions::new()
            .append(true)
            .open(path)
            .unwrap()
            .set_modified(when)
            .unwrap();
    }

    #[test]
    fn creating_never_replaces() {
        let t = Temp::new();
        let dir = t.0.join("a/b");
        let one = create(&dir, "x", "md", b"1").unwrap();
        let two = create(&dir, "x", "md", b"2").unwrap();
        assert_eq!(
            (one.file_name().unwrap(), two.file_name().unwrap()),
            ("x.md".as_ref(), "x 2.md".as_ref())
        );
        assert_eq!(read(&one).unwrap() + &read(&two).unwrap(), "12");
    }

    #[test]
    fn writing_replaces_in_one_step() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let t = Temp::new();
        let path = t.0.join("x.md");
        fs::write(&path, "old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        symlink(&path, t.0.join("link.md")).unwrap();
        write(&t.0.join("link.md"), "new").unwrap();
        assert_eq!(read(&path).unwrap(), "new");
        assert!(t.0.join("link.md").is_symlink());
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o640
        );
        assert_eq!(fs::read_dir(&t.0).unwrap().count(), 2);
        assert_eq!(
            write(&t.0.join("no/x.md"), "x"),
            Err("it is not there".into())
        );
        assert_eq!(read(&t.0.join("none")), Ok(String::new()));
        fs::write(&path, [0xff, 0xfe]).unwrap();
        assert!(read(&path).is_err());
    }

    #[test]
    fn renaming() {
        let t = Temp::new();
        for name in ["a.md", "b.md"] {
            fs::write(t.0.join(name), name).unwrap();
        }
        assert_eq!(rename(&t.0, "a.md", "b").as_deref(), Ok("b 2.md"));
        assert_eq!(rename(&t.0, "b 2.md", "b").as_deref(), Ok("b 2.md"));
        assert_eq!(rename(&t.0, "b 2.md", "c").as_deref(), Ok("c.md"));
        assert_eq!(
            read(&t.0.join("b.md")).unwrap() + &read(&t.0.join("c.md")).unwrap(),
            "b.mda.md"
        );
        assert!(rename(&t.0, "none.md", "d").is_err());
    }

    #[test]
    fn trash_and_back() {
        let t = Temp::new();
        let (bin, path) = (t.0.join("Trash"), t.0.join("a ş.md"));
        fs::write(&path, "one").unwrap();
        age(&path, 5000);
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        let first = trash_into(&bin, &path).unwrap();
        fs::write(&path, "two").unwrap();
        let second = trash_into(&bin, &path).unwrap();
        assert!(
            !path.exists()
                && bin.join("files/a ş.md").exists()
                && bin.join("files/a ş 2.md").exists()
        );
        let info = read(&bin.join("info/a ş.md.trashinfo")).unwrap();
        let mut lines = info.lines();
        assert_eq!(lines.next(), Some("[Trash Info]"));
        assert!(lines.next().unwrap().ends_with("/a%20%C5%9F.md"));
        assert_eq!(
            lines.next().unwrap().len(),
            "DeletionDate=2026-12-26T11:04:43".len()
        );
        first.restore().unwrap();
        assert_eq!(read(&path).unwrap(), "one");
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
        assert_eq!(second.restore(), Err("the name is taken".into()));
        assert_eq!(fs::read_dir(bin.join("info")).unwrap().count(), 1);
        assert!(trash_into(&bin, &t.0.join("none.md")).is_err());
        assert_eq!(fs::read_dir(bin.join("info")).unwrap().count(), 1);
    }

    #[test]
    fn listing() {
        let t = Temp::new();
        let put = |name: &str, text: &str, seconds| {
            fs::write(t.0.join(name), text).unwrap();
            age(&t.0.join(name), seconds);
        };
        put("old.md", "", 100);
        put("new.md", "", 1);
        put(".hidden.md", "", 1);
        put("picture.png", "", 1);
        fs::create_dir(t.0.join("dir.md")).unwrap();
        let names = |items: &[Item]| {
            items
                .iter()
                .map(|i| base(&i.name))
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(names(&notes(&t.0)), "new old");
        put("late.md", "---\ndone: false\ndue: 2026-12-30\n---\n", 1);
        put("soon.md", "---\ndue: 2026-12-27\n---\n", 50);
        put("done.md", "---\ndone: true\ndue: 2026-12-01\n---\n", 1);
        put("done before.md", "---\ndone: true\n---\n", 9);
        let mut tasks = Tasks::default();
        assert_eq!(
            names(&tasks.list(&t.0)),
            "soon late new old done done before"
        );
        put("new.md", "---\ndone: true\n---\n", 0);
        assert_eq!(
            names(&tasks.list(&t.0)),
            "soon late old new done done before"
        );
        assert_eq!(notes(&t.0.join("none")), []);
    }

    #[test]
    fn folder_list() {
        let t = Temp::new();
        for dir in [
            "Quick/Notes/deep",
            "quick b",
            "Işık",
            ".obsidian/x",
            "ahşap",
        ] {
            fs::create_dir_all(t.0.join(dir)).unwrap();
        }
        fs::write(t.0.join("file"), "").unwrap();
        assert_eq!(
            folders(&t.0),
            ["ahşap", "Işık", "Quick", "quick b", "Quick/Notes"]
        );
    }

    #[test]
    fn links() {
        assert_eq!(encode("/a b/ş&?.md", false), "%2Fa%20b%2F%C5%9F%26%3F.md");
        assert_eq!(encode("/a b", true), "/a%20b");
    }
}
