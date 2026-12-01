//! Event-driven watching with raw inotify.
//!
//! Polling two tiny files once a second is cheap but never free: it wakes the
//! CPU forever. inotify blocks in the kernel instead, costing nothing while
//! the theme is idle and reacting in milliseconds when it changes. Written
//! against libc directly so the CLI does not grow an async runtime.

use std::ffi::CString;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use crate::error::{Error, Result};

const HEADER: usize = 16; // wd, mask, cookie, len

const MASK: u32 =
    libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_CREATE | libc::IN_DELETE | libc::IN_ONLYDIR;

pub struct Watcher {
    fd: i32,
    buffer: [u8; 4096],
}

impl Watcher {
    pub fn new() -> Result<Self> {
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
        if fd < 0 {
            return Err(Error::Device(format!(
                "inotify_init1: {}",
                io::Error::last_os_error()
            )));
        }
        Ok(Self {
            fd,
            buffer: [0; 4096],
        })
    }

    /// Returns false when the directory does not exist yet, which is normal
    /// at login before DMS has written its cache.
    pub fn add(&self, dir: &Path) -> bool {
        let Ok(path) = CString::new(dir.as_os_str().as_bytes()) else {
            return false;
        };
        unsafe { libc::inotify_add_watch(self.fd, path.as_ptr(), MASK) >= 0 }
    }

    /// Blocks until an event arrives. Costs nothing while idle.
    pub fn wait(&mut self) -> io::Result<usize> {
        let n = unsafe { libc::read(self.fd, self.buffer.as_mut_ptr().cast(), self.buffer.len()) };
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(n as usize)
    }

    /// True when the batch mentions a file we care about.
    pub fn relevant(&self, len: usize) -> bool {
        let mut offset = 0usize;
        while offset + HEADER <= len {
            let name_len = u32::from_ne_bytes(
                self.buffer[offset + 12..offset + 16]
                    .try_into()
                    .expect("4 bytes"),
            ) as usize;
            let start = offset + HEADER;
            let end = start + name_len;
            if end > len {
                break;
            }
            let name = &self.buffer[start..end];
            let name = name.split(|b| *b == 0).next().unwrap_or(&[]);
            if name.is_empty() || name == b"dms-colors.json" || name == b"config.toml" {
                return true;
            }
            offset = end;
        }
        false
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        unsafe { libc::close(self.fd) };
    }
}
