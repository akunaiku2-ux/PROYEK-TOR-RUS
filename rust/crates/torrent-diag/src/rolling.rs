//! Rolling log file (BAB 12.2). Each line is redacted before it is written. The file is rotated
//! when the next line would make it larger than the limit, and only the newest rotated files are
//! kept: `alirin.log`, then `alirin.log.1` (newest) up to `alirin.log.<keep>`.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::redact_sensitive;

/// Smallest size limit accepted, so a tiny value cannot rotate on every line.
const MIN_MAX_BYTES: u64 = 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RollingLog {
    path: PathBuf,
    max_bytes: u64,
    keep: usize,
}

impl RollingLog {
    /// A log at `path` that rotates past `max_bytes` and keeps `keep` rotated files. Values
    /// below the minimums are raised: 1 KiB for the size, one file for `keep`.
    pub fn new(path: PathBuf, max_bytes: u64, keep: usize) -> Self {
        Self {
            path,
            max_bytes: max_bytes.max(MIN_MAX_BYTES),
            keep: keep.max(1),
        }
    }

    /// Path of the active file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Redacts one line and appends it, rotating first when needed. Creates the file if it does
    /// not exist. The line is written as is, without a timestamp.
    pub fn write_line(&self, line: &str, mask_peer_ips: bool) -> io::Result<()> {
        let redacted = redact_sensitive(line, mask_peer_ips);
        let current = fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);
        let needed = u64::try_from(redacted.len())
            .unwrap_or(u64::MAX)
            .saturating_add(1);
        if current > 0 && current.saturating_add(needed) > self.max_bytes {
            self.rotate()?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        writeln!(file, "{redacted}")
    }

    fn numbered(&self, n: usize) -> PathBuf {
        let mut name = self.path.as_os_str().to_owned();
        name.push(format!(".{n}"));
        PathBuf::from(name)
    }

    /// Shifts `.1` to `.2` and so on, drops the oldest, and moves the active file to `.1`.
    fn rotate(&self) -> io::Result<()> {
        let oldest = self.numbered(self.keep);
        if oldest.exists() {
            fs::remove_file(&oldest)?;
        }
        for n in (1..self.keep).rev() {
            let from = self.numbered(n);
            if from.exists() {
                fs::rename(&from, self.numbered(n + 1))?;
            }
        }
        fs::rename(&self.path, self.numbered(1))
    }
}
