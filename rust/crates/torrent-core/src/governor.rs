//! Pure rules for transfer limits and the active-torrent cap (BAB 13.3).
//!
//! The facade applies the results to the engine. Keeping the rules here makes them testable
//! without a session.

/// The download cap for one torrent, in bytes per second. A cap of `0` means no cap.
///
/// The per-torrent cap and the global cap both apply, so the smaller of the two wins. `None`
/// means unlimited. A cap above `u32::MAX` is clamped, because the engine takes a `u32`.
pub fn effective_download_limit(per_torrent: Option<u64>, global: u64) -> Option<u32> {
    [
        per_torrent.filter(|v| *v > 0),
        Some(global).filter(|v| *v > 0),
    ]
    .into_iter()
    .flatten()
    .min()
    .map(|v| u32::try_from(v).unwrap_or(u32::MAX))
}

/// Whether one more torrent may become active, given how many are active now.
pub fn can_activate(active: usize, max_concurrent: u32) -> bool {
    active < usize::try_from(max_concurrent).unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_caps_means_unlimited() {
        assert_eq!(effective_download_limit(None, 0), None);
        assert_eq!(effective_download_limit(Some(0), 0), None);
    }

    #[test]
    fn the_smaller_cap_wins() {
        assert_eq!(effective_download_limit(Some(500), 1_000), Some(500));
        assert_eq!(effective_download_limit(Some(2_000), 1_000), Some(1_000));
        assert_eq!(effective_download_limit(None, 1_000), Some(1_000));
    }

    #[test]
    fn huge_caps_are_clamped_to_u32() {
        assert_eq!(effective_download_limit(None, u64::MAX), Some(u32::MAX));
    }

    #[test]
    fn cap_on_active_torrents() {
        assert!(can_activate(0, 1));
        assert!(!can_activate(1, 1));
        assert!(can_activate(2, 3));
    }
}
