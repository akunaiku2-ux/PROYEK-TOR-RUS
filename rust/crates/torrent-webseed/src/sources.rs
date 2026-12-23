//! BEP 19 URL building and piece-to-file mapping (BAB 8.2 and 8.4).

use url::Url;

use crate::error::WebSeedError;

/// Whether one path component from a torrent file list is safe to append to a URL.
pub fn is_safe_component(component: &str) -> bool {
    !component.is_empty()
        && component != "."
        && component != ".."
        && !component.contains('/')
        && !component.contains('\\')
        && !component.contains('\0')
}

/// The URL that serves one file of a torrent.
///
/// BEP 19: a URL that does not end in `/` names a single file directly. A URL that ends in `/`
/// is a directory, and the torrent's path components are appended with percent-encoding. A
/// multi-file torrent needs the directory form.
pub fn file_url(base: &Url, single_file: bool, components: &[&str]) -> Result<Url, WebSeedError> {
    let directory_form = base.path().ends_with('/');
    if !directory_form {
        if single_file {
            return Ok(base.clone());
        }
        return Err(WebSeedError::MultiFileNeedsTrailingSlash);
    }
    let mut url = base.clone();
    {
        let mut segments = url
            .path_segments_mut()
            .map_err(|()| WebSeedError::CannotBeABase)?;
        segments.pop_if_empty();
        for component in components {
            if !is_safe_component(component) {
                return Err(WebSeedError::UnsafeComponent);
            }
            segments.push(component);
        }
    }
    Ok(url)
}

/// Where a piece's bytes live: one slice of one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub file_index: usize,
    pub file_offset: u64,
    pub len: u64,
    /// Offset of this slice inside the piece.
    pub piece_offset: u64,
}

/// Map piece `piece_index` onto the files of the torrent.
///
/// `files` lists `(offset, length)` of each file in the torrent's byte stream, in order. The last
/// piece may be shorter than `piece_len`.
pub fn piece_spans(
    piece_index: u64,
    piece_len: u64,
    total: u64,
    files: &[(u64, u64)],
) -> Vec<Span> {
    if piece_len == 0 {
        return Vec::new();
    }
    let start = piece_index.saturating_mul(piece_len);
    if start >= total {
        return Vec::new();
    }
    let end = start.saturating_add(piece_len).min(total);
    let mut spans = Vec::new();
    for (file_index, &(file_offset, file_len)) in files.iter().enumerate() {
        let file_end = file_offset.saturating_add(file_len);
        let lo = start.max(file_offset);
        let hi = end.min(file_end);
        if lo < hi {
            spans.push(Span {
                file_index,
                file_offset: lo - file_offset,
                len: hi - lo,
                piece_offset: lo - start,
            });
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_file_url_is_used_as_is() {
        let base = Url::parse("https://mirror.example/iso/linux.iso").unwrap();
        assert_eq!(file_url(&base, true, &["linux.iso"]).unwrap(), base);
    }

    #[test]
    fn directory_url_gets_encoded_components() {
        let base = Url::parse("https://mirror.example/pub/").unwrap();
        let url = file_url(&base, false, &["Season 1", "ep 01 #2.mkv"]).unwrap();
        assert_eq!(
            url.as_str(),
            "https://mirror.example/pub/Season%201/ep%2001%20%232.mkv"
        );
    }

    #[test]
    fn multi_file_needs_directory_url() {
        let base = Url::parse("https://mirror.example/pub").unwrap();
        assert!(matches!(
            file_url(&base, false, &["a.bin"]),
            Err(WebSeedError::MultiFileNeedsTrailingSlash)
        ));
    }

    #[test]
    fn traversal_components_are_refused() {
        let base = Url::parse("https://mirror.example/pub/").unwrap();
        for bad in ["..", ".", "a/b", "a\\b", "x\0y", ""] {
            assert!(
                matches!(
                    file_url(&base, false, &[bad]),
                    Err(WebSeedError::UnsafeComponent)
                ),
                "{bad:?} must be refused"
            );
        }
    }

    #[test]
    fn piece_inside_one_file() {
        let spans = piece_spans(1, 100, 1000, &[(0, 1000)]);
        assert_eq!(
            spans,
            vec![Span {
                file_index: 0,
                file_offset: 100,
                len: 100,
                piece_offset: 0
            }]
        );
    }

    #[test]
    fn piece_crossing_two_files() {
        // File A: bytes 0..150, file B: bytes 150..300. Piece 1 covers 100..200.
        let files = [(0u64, 150u64), (150, 150)];
        let spans = piece_spans(1, 100, 300, &files);
        assert_eq!(
            spans,
            vec![
                Span {
                    file_index: 0,
                    file_offset: 100,
                    len: 50,
                    piece_offset: 0
                },
                Span {
                    file_index: 1,
                    file_offset: 0,
                    len: 50,
                    piece_offset: 50
                },
            ]
        );
    }

    #[test]
    fn last_piece_is_shorter_and_out_of_range_is_empty() {
        let files = [(0u64, 250u64)];
        let last = piece_spans(2, 100, 250, &files);
        assert_eq!(last[0].len, 50);
        assert!(piece_spans(3, 100, 250, &files).is_empty());
        assert!(piece_spans(0, 0, 250, &files).is_empty());
    }
}
