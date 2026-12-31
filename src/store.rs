//! Files on disk. Nothing here overwrites a file it was not asked to.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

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

/// The first name that `create` would find free, without the extension.
pub fn free(dir: &Path, title: &str) -> String {
    names(title, "md")
        .find(|name| fs::symlink_metadata(dir.join(name)).is_err())
        .map_or_else(|| title.into(), |name| name[..name.len() - 3].into())
}

/// Percent-encoding for links.
pub fn encode(text: &str) -> String {
    text.bytes()
        .map(|c| match c {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(c).to_string()
            }
            c => format!("%{c:02X}"),
        })
        .collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;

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
        assert_eq!(
            (free(&dir, "x"), free(&dir, "y")),
            ("x 3".into(), "y".into())
        );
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
    fn links() {
        assert_eq!(encode("/a ş&.md"), "%2Fa%20%C5%9F%26.md");
    }
}
