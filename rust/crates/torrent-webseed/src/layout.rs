//! The torrent layout a web seed fetch needs (BAB 8.2 and 8.4).
//!
//! The engine reads the resolved metadata (piece length, piece hashes, file list) and passes it
//! here. This module checks that the parts fit together before any byte is requested, so a bad
//! `.torrent` cannot cause a wrong slice or a panic later.

use crate::error::WebSeedError;
use crate::fetch::TorrentFile;

/// The torrent's layout, read once from its metadata.
#[derive(Debug, Clone)]
pub struct Layout {
    pub piece_len: u64,
    pub total: u64,
    pub hashes: Vec<[u8; 20]>,
    pub files: Vec<TorrentFile>,
    /// `(offset, len)` of each file, in the same order as `files`.
    pub bounds: Vec<(u64, u64)>,
    pub single_file: bool,
}

impl Layout {
    /// Build the layout. `files` must be in torrent order and cover the payload with no gaps.
    /// `hashes` must hold exactly one SHA-1 per piece. A single-file torrent needs exactly one
    /// file, because BEP 19 then names that file by the URL itself.
    pub fn new(
        piece_len: u64,
        hashes: Vec<[u8; 20]>,
        files: Vec<TorrentFile>,
        single_file: bool,
    ) -> Result<Self, WebSeedError> {
        if piece_len == 0 {
            return Err(bad("piece length is zero"));
        }
        let mut total: u64 = 0;
        let mut bounds = Vec::with_capacity(files.len());
        for file in &files {
            if file.offset != total {
                return Err(bad("files are not contiguous"));
            }
            total = total
                .checked_add(file.len)
                .ok_or_else(|| bad("total size overflows"))?;
            bounds.push((file.offset, file.len));
        }
        if total == 0 {
            return Err(bad("the torrent has no payload"));
        }
        let pieces = total.div_ceil(piece_len);
        let have = u64::try_from(hashes.len()).unwrap_or(u64::MAX);
        if have != pieces {
            return Err(bad(&format!("{have} piece hashes for {pieces} pieces")));
        }
        if single_file && files.len() != 1 {
            return Err(bad("a single-file torrent must list exactly one file"));
        }
        Ok(Self {
            piece_len,
            total,
            hashes,
            files,
            bounds,
            single_file,
        })
    }

    /// Number of pieces in the torrent.
    pub fn piece_count(&self) -> u64 {
        self.total.div_ceil(self.piece_len)
    }
}

fn bad(reason: &str) -> WebSeedError {
    WebSeedError::BadLayout(reason.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(offset: u64, len: u64, name: &str) -> TorrentFile {
        TorrentFile {
            offset,
            len,
            components: vec![name.to_owned()],
        }
    }

    #[test]
    fn accepts_two_files_with_matching_hash_count() {
        // 250 bytes in pieces of 100: three pieces.
        let files = vec![file(0, 100, "a"), file(100, 150, "b")];
        let l = Layout::new(100, vec![[0; 20]; 3], files, false).expect("layout");
        assert_eq!(l.total, 250);
        assert_eq!(l.piece_count(), 3);
        assert_eq!(l.bounds, vec![(0, 100), (100, 150)]);
    }

    #[test]
    fn refuses_a_hash_count_that_does_not_match() {
        let files = vec![file(0, 250, "a")];
        assert!(matches!(
            Layout::new(100, vec![[0; 20]; 2], files, true),
            Err(WebSeedError::BadLayout(_))
        ));
    }

    #[test]
    fn refuses_gaps_and_overlaps_between_files() {
        let gap = vec![file(0, 100, "a"), file(120, 100, "b")];
        assert!(Layout::new(100, vec![[0; 20]; 2], gap, false).is_err());
        let overlap = vec![file(0, 100, "a"), file(50, 100, "b")];
        assert!(Layout::new(100, vec![[0; 20]; 2], overlap, false).is_err());
    }

    #[test]
    fn refuses_zero_piece_length_and_empty_payload() {
        assert!(Layout::new(0, vec![[0; 20]], vec![file(0, 10, "a")], true).is_err());
        assert!(Layout::new(10, Vec::new(), vec![file(0, 0, "a")], true).is_err());
    }

    #[test]
    fn single_file_needs_exactly_one_file() {
        let files = vec![file(0, 100, "a"), file(100, 100, "b")];
        assert!(Layout::new(100, vec![[0; 20]; 2], files, true).is_err());
    }
}
