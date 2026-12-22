//! Clipboard classification (Ctrl+V smart paste). Pure + unit-tested (UI spec §8.5 / §12.2).

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipTarget {
    Magnet(String),
    Http(String),
}

/// Classify clipboard text into a torrent target, or `None` if it is not a supported source.
/// Rejects dangerous schemes (`javascript:`, `file:`, `data:`) per UI-HC-08.
pub fn classify_clipboard(text: &str) -> Option<ClipTarget> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    if t.starts_with("magnet:?") || t.starts_with("magnet:") {
        // Accept v1 (urn:btih:) and v2 (urn:btmh:) magnet links.
        if t.contains("xt=") {
            return Some(ClipTarget::Magnet(t.to_owned()));
        }
        return None;
    }
    if t.starts_with("http://") || t.starts_with("https://") {
        return Some(ClipTarget::Http(t.to_owned()));
    }
    // Reject everything else (javascript:, file:, data:, plain prose, etc.).
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_magnet_v1() {
        let c = classify_clipboard("magnet:?xt=urn:btih:ABC123&dn=Movie");
        assert_eq!(
            c,
            Some(ClipTarget::Magnet(
                "magnet:?xt=urn:btih:ABC123&dn=Movie".into()
            ))
        );
    }

    #[test]
    fn detects_magnet_v2() {
        let c = classify_clipboard("  magnet:?xt=urn:btmh:1220abc  ");
        assert!(matches!(c, Some(ClipTarget::Magnet(_))));
    }

    #[test]
    fn detects_http_and_https() {
        assert!(matches!(
            classify_clipboard("https://example.com/file.torrent"),
            Some(ClipTarget::Http(_))
        ));
        assert!(matches!(
            classify_clipboard("http://127.0.0.1:8080/x"),
            Some(ClipTarget::Http(_))
        ));
    }

    #[test]
    fn rejects_non_sources() {
        assert_eq!(classify_clipboard(""), None);
        assert_eq!(classify_clipboard("just some text"), None);
        assert_eq!(classify_clipboard("javascript:alert(1)"), None);
        assert_eq!(classify_clipboard("file:///C:/x.torrent"), None);
        assert_eq!(classify_clipboard("data:text/plain,hello"), None);
        assert_eq!(classify_clipboard("magnet: (no xt)"), None);
    }
}
