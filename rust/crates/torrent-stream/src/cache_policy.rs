//! Stream-only cache decisions: LRU eviction and the close grace period (BAB 10.4).

/// Grace period before an auto-deleted stream file is removed, lower bound (seconds).
pub const GRACE_MIN_SECS: u64 = 30;
/// Grace period upper bound (seconds).
pub const GRACE_MAX_SECS: u64 = 60;

/// One stream-only cache entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheEntry {
    pub id: String,
    pub bytes: u64,
    pub last_access_ms: u64,
    pub active_handles: u32,
    pub keep_pinned: bool,
}

/// Clamp the grace period to 30..=60 seconds.
pub fn clamp_grace(secs: u64) -> u64 {
    secs.clamp(GRACE_MIN_SECS, GRACE_MAX_SECS)
}

/// Entries to delete, least recently used first, until the cache fits `quota_bytes`.
///
/// An entry is never chosen while it is pinned or has an open handle, so a file that is being
/// watched is not removed. The result may still exceed the quota when nothing else can go.
pub fn eviction_plan(entries: &[CacheEntry], quota_bytes: u64) -> Vec<String> {
    let mut used: u64 = entries
        .iter()
        .fold(0u64, |acc, e| acc.saturating_add(e.bytes));
    if used <= quota_bytes {
        return Vec::new();
    }
    let mut candidates: Vec<&CacheEntry> = entries
        .iter()
        .filter(|e| !e.keep_pinned && e.active_handles == 0)
        .collect();
    candidates.sort_by_key(|e| e.last_access_ms);

    let mut plan = Vec::new();
    for entry in candidates {
        if used <= quota_bytes {
            break;
        }
        used = used.saturating_sub(entry.bytes);
        plan.push(entry.id.clone());
    }
    plan
}

/// Whether a file closed at `closed_at_ms` may be deleted now, after the grace period.
pub fn delete_due(closed_at_ms: u64, now_ms: u64, grace_secs: u64) -> bool {
    let grace_ms = clamp_grace(grace_secs).saturating_mul(1000);
    now_ms >= closed_at_ms.saturating_add(grace_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, bytes: u64, last: u64, handles: u32, pinned: bool) -> CacheEntry {
        CacheEntry {
            id: id.into(),
            bytes,
            last_access_ms: last,
            active_handles: handles,
            keep_pinned: pinned,
        }
    }

    #[test]
    fn nothing_is_evicted_under_quota() {
        let e = [entry("a", 10, 1, 0, false)];
        assert!(eviction_plan(&e, 10).is_empty());
    }

    #[test]
    fn evicts_least_recently_used_first_and_skips_watched_or_pinned() {
        let entries = [
            entry("old-watched", 100, 1, 1, false),
            entry("oldest", 100, 2, 0, false),
            entry("pinned", 100, 3, 0, true),
            entry("recent", 100, 4, 0, false),
        ];
        // 400 used, quota 200: remove "oldest" (300), then "recent" (200).
        assert_eq!(eviction_plan(&entries, 200), vec!["oldest", "recent"]);
    }

    #[test]
    fn grace_period_is_clamped_to_30_to_60_seconds() {
        assert_eq!(clamp_grace(0), 30);
        assert_eq!(clamp_grace(45), 45);
        assert_eq!(clamp_grace(600), 60);
        assert!(!delete_due(0, 29_999, 30));
        assert!(delete_due(0, 30_000, 30));
    }
}
