//! Only one box at a time: starting the program again closes the open one.

use rustix::fs::{FlockOperation, flock};
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub struct Instance {
    pub listener: UnixListener,
    socket: PathBuf,
    /// Held for as long as this is the open box.
    _lock: File,
}

impl Instance {
    /// None when another box was open; it has been told to close.
    pub fn claim(dir: &Path, name: &str) -> std::io::Result<Option<Self>> {
        let socket = dir.join(format!("{name}.sock"));
        let lock = File::create(dir.join(format!("{name}.lock")))?;
        // The other one may just be starting or ending.
        for _ in 0..100 {
            if flock(&lock, FlockOperation::NonBlockingLockExclusive).is_ok() {
                let _ = fs::remove_file(&socket);
                let listener = UnixListener::bind(&socket)?;
                listener.set_nonblocking(true)?;
                return Ok(Some(Instance {
                    listener,
                    socket,
                    _lock: lock,
                }));
            }
            if let Ok(mut other) = UnixStream::connect(&socket) {
                let _ = other.write_all(b"x");
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Err(std::io::Error::other("the open box does not answer"))
    }

    /// Whether somebody asked this box to close.
    pub fn called(&self) -> bool {
        let mut called = false;
        while self.listener.accept().is_ok() {
            called = true;
        }
        called
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.socket);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::Temp;

    #[test]
    fn the_second_one_closes_the_first() {
        let t = Temp::new();
        let first = Instance::claim(&t.0, "bitig").unwrap().unwrap();
        assert!(!first.called());
        assert!(Instance::claim(&t.0, "bitig").unwrap().is_none());
        assert!(first.called() && !first.called());
        assert!(Instance::claim(&t.0, "other").unwrap().is_some());
        drop(first);
        // A socket left behind by a crash is no obstacle.
        fs::write(t.0.join("bitig.sock"), "").unwrap();
        assert!(Instance::claim(&t.0, "bitig").unwrap().is_some());
    }
}
