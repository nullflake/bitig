//! Pixels shared with the compositor.

use rustix::fs::{MemfdFlags, ftruncate, memfd_create};
use rustix::mm::{MapFlags, ProtFlags, mmap, munmap};
use std::os::fd::{AsFd, OwnedFd};
use tiny_skia::Pixmap;

pub struct Shared {
    pub fd: OwnedFd,
    data: *mut u8,
    pub width: usize,
    pub height: usize,
    /// Rows and columns that hold something: x, y, width, height.
    used: [usize; 4],
}

impl Shared {
    /// A new area is transparent throughout.
    pub fn new(width: usize, height: usize) -> std::io::Result<Self> {
        let fd = memfd_create("bitig", MemfdFlags::CLOEXEC)?;
        let len = width * height * 4;
        ftruncate(&fd, len as u64)?;
        // SAFETY: a fresh mapping of a file that is `len` bytes long.
        let data = unsafe {
            mmap(
                std::ptr::null_mut(),
                len,
                ProtFlags::READ | ProtFlags::WRITE,
                MapFlags::SHARED,
                fd.as_fd(),
                0,
            )?
        };
        Ok(Shared {
            fd,
            data: data.cast(),
            width,
            height,
            used: [0; 4],
        })
    }

    pub fn len(&self) -> usize {
        self.width * self.height * 4
    }

    /// Replaces what was drawn before with `pixels` at x, y. Returns the area
    /// that changed.
    pub fn put(&mut self, pixels: &Pixmap, x: usize, y: usize) -> [usize; 4] {
        let (width, height) = (self.width, self.height);
        // SAFETY: the mapping is `len` bytes long and nobody else in this
        // program refers to it.
        let data = unsafe { std::slice::from_raw_parts_mut(self.data, self.len()) };
        let [ox, oy, ow, oh] = self.used;
        for row in oy..oy + oh {
            data[(row * width + ox) * 4..][..ow * 4].fill(0);
        }
        let w = (pixels.width() as usize).min(width.saturating_sub(x));
        let h = (pixels.height() as usize).min(height.saturating_sub(y));
        let stride = pixels.width() as usize * 4;
        for (row, line) in pixels.data().chunks_exact(stride).take(h).enumerate() {
            let to = &mut data[((y + row) * width + x) * 4..][..w * 4];
            for (to, from) in to
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(line.as_chunks::<4>().0)
            {
                *to = [from[2], from[1], from[0], from[3]];
            }
        }
        self.used = [x, y, w, h];
        if ow == 0 {
            return self.used;
        }
        let (l, t) = (x.min(ox), y.min(oy));
        [l, t, (x + w).max(ox + ow) - l, (y + h).max(oy + oh) - t]
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY: mapped in `new` with this length and not used afterwards.
        unsafe {
            let _ = munmap(self.data.cast(), self.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_pixels_are_cleared() {
        let mut s = Shared::new(20, 10).unwrap();
        let mut p = Pixmap::new(4, 4).unwrap();
        p.fill(tiny_skia::Color::from_rgba8(1, 2, 3, 255));
        assert_eq!(s.put(&p, 2, 3), [2, 3, 4, 4]);
        assert_eq!(s.put(&p, 18, 8), [2, 3, 18, 7]);
        // SAFETY: as in `put`.
        let data = unsafe { std::slice::from_raw_parts(s.data, s.len()) };
        let set: Vec<usize> = data
            .chunks(4)
            .enumerate()
            .filter(|(_, c)| c[3] != 0)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(set, [178, 179, 198, 199]);
        assert_eq!(data[178 * 4..][..4], [3, 2, 1, 255]);
        s.put(&p, 100, 100);
    }
}
