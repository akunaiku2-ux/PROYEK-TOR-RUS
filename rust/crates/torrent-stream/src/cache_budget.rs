//! Stream-only cache state: playback modes, open handles, LRU eviction and deferred deletion
//! (BAB 10.3 step 5 and BAB 10.4).
//!
//! The state lives in memory behind [`SharedBudget`]. A stream takes a [`HandleGuard`] that
//! increments `active_handles` and decrements it on `Drop`, so a watched file is never chosen
//! for eviction. Times are passed in explicitly so the rules can be tested without a clock.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::cache_policy::{self, CacheEntry};
use crate::reader::PlaybackMode;

/// Shared handle to the budget, cloned into every [`HandleGuard`].
pub type SharedBudget = Arc<Mutex<CacheBudget>>;

/// Errors from [`CacheBudget`] operations.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BudgetError {
    #[error("no cache entry with id {0}")]
    UnknownEntry(String),
    #[error("entry {0} is already registered")]
    Duplicate(String),
}

/// One streamed (or kept) file in the cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub torrent_id: String,
    pub file_index: u64,
    pub local_path: PathBuf,
    /// Verified bytes on disk. Converting the mode never changes this.
    pub bytes: u64,
    pub mode: PlaybackMode,
    /// Set by `keep_streamed_file`. Pinned entries are never evicted.
    pub keep_pinned: bool,
    pub active_handles: u32,
    pub last_access_ms: u64,
    /// When the last handle closed. `None` while a handle is open or before the first close.
    pub closed_at_ms: Option<u64>,
}

/// In-memory stream cache state for all torrents.
#[derive(Debug)]
pub struct CacheBudget {
    entries: HashMap<String, Entry>,
    quota_bytes: u64,
}

/// Directory for a stream-only file: `<cache_dir>/stream_tmp/<torrent_id>/` (BAB 10.4).
pub fn stream_tmp_dir(cache_dir: &Path, torrent_id: &str) -> PathBuf {
    cache_dir.join("stream_tmp").join(torrent_id)
}

impl CacheBudget {
    /// Empty budget with a disk quota for stream-only files.
    pub fn new(quota_bytes: u64) -> Self {
        Self {
            entries: HashMap::new(),
            quota_bytes,
        }
    }

    /// Wrap the budget for sharing between streams and the cleaner.
    pub fn shared(self) -> SharedBudget {
        Arc::new(Mutex::new(self))
    }

    /// Lock a shared budget. A poisoned lock still yields the state, since every mutation here
    /// leaves the map consistent.
    pub fn lock(shared: &SharedBudget) -> MutexGuard<'_, CacheBudget> {
        shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Current quota in bytes.
    pub fn quota_bytes(&self) -> u64 {
        self.quota_bytes
    }

    /// Changes the disk quota. The next sweep applies it.
    pub fn set_quota(&mut self, quota_bytes: u64) {
        self.quota_bytes = quota_bytes;
    }

    /// Look up an entry.
    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.entries.get(id)
    }

    /// Add a new entry with no open handles. A stream-only entry starts closed, so the grace
    /// period runs from the moment it was created.
    pub fn register(
        &mut self,
        id: &str,
        torrent_id: &str,
        file_index: u64,
        local_path: PathBuf,
        mode: PlaybackMode,
        now_ms: u64,
    ) -> Result<(), BudgetError> {
        if self.entries.contains_key(id) {
            return Err(BudgetError::Duplicate(id.to_owned()));
        }
        let entry = Entry {
            id: id.to_owned(),
            torrent_id: torrent_id.to_owned(),
            file_index,
            local_path,
            bytes: 0,
            mode,
            keep_pinned: false,
            active_handles: 0,
            last_access_ms: now_ms,
            closed_at_ms: Some(now_ms),
        };
        self.entries.insert(entry.id.clone(), entry);
        Ok(())
    }

    /// Record the verified byte count of an entry (called as pieces complete).
    pub fn set_bytes(&mut self, id: &str, bytes: u64) -> Result<(), BudgetError> {
        self.entry_mut(id)?.bytes = bytes;
        Ok(())
    }

    /// Open a handle: `active_handles += 1`, and the access time is updated.
    pub fn open_handle(&mut self, id: &str, now_ms: u64) -> Result<(), BudgetError> {
        let entry = self.entry_mut(id)?;
        entry.active_handles = entry.active_handles.saturating_add(1);
        entry.last_access_ms = now_ms;
        entry.closed_at_ms = None;
        Ok(())
    }

    /// Close a handle. When the last one closes, the close time starts the grace period.
    pub fn close_handle(&mut self, id: &str, now_ms: u64) -> Result<(), BudgetError> {
        let entry = self.entry_mut(id)?;
        entry.active_handles = entry.active_handles.saturating_sub(1);
        entry.last_access_ms = now_ms;
        if entry.active_handles == 0 {
            entry.closed_at_ms = Some(now_ms);
        }
        Ok(())
    }

    /// `keep_streamed_file`: the file becomes a normal download. Its mode changes to
    /// `DownloadWhileWatching`, it is pinned, and the pending deletion is cancelled. No byte is
    /// removed or rewritten.
    pub fn keep_streamed_file(&mut self, id: &str) -> Result<(), BudgetError> {
        let entry = self.entry_mut(id)?;
        entry.mode = PlaybackMode::DownloadWhileWatching;
        entry.keep_pinned = true;
        entry.closed_at_ms = None;
        Ok(())
    }

    /// Entries whose grace period ended and which may now be deleted, sorted by id.
    ///
    /// Only stream-only entries with no open handle qualify. The caller removes the files and
    /// then calls [`CacheBudget::remove`].
    pub fn due_deletions(&self, now_ms: u64, grace_secs: u64) -> Vec<String> {
        let mut due: Vec<String> = self
            .entries
            .values()
            .filter(|e| e.mode.auto_delete_on_close() && !e.keep_pinned)
            .filter(|e| e.active_handles == 0)
            .filter(|e| {
                e.closed_at_ms
                    .is_some_and(|closed| cache_policy::delete_due(closed, now_ms, grace_secs))
            })
            .map(|e| e.id.clone())
            .collect();
        due.sort();
        due
    }

    /// LRU eviction plan for the stream-only quota (BAB 10.4).
    ///
    /// Download-mode and pinned entries are excluded from the candidates. The quota is counted
    /// over stream-only entries only, because download-mode files are never evicted.
    pub fn eviction_plan(&self) -> Vec<String> {
        let stream_only: Vec<CacheEntry> = self
            .entries
            .values()
            .filter(|e| e.mode.auto_delete_on_close())
            .map(|e| CacheEntry {
                id: e.id.clone(),
                bytes: e.bytes,
                last_access_ms: e.last_access_ms,
                active_handles: e.active_handles,
                keep_pinned: e.keep_pinned,
            })
            .collect();
        cache_policy::eviction_plan(&stream_only, self.quota_bytes)
    }

    /// Every entry, in no particular order.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.values()
    }

    /// Verified bytes of every entry together.
    pub fn used_bytes(&self) -> u64 {
        self.entries
            .values()
            .map(|e| e.bytes)
            .fold(0_u64, u64::saturating_add)
    }

    /// Forget an entry after its files were removed. Returns the removed entry.
    pub fn remove(&mut self, id: &str) -> Option<Entry> {
        self.entries.remove(id)
    }

    fn entry_mut(&mut self, id: &str) -> Result<&mut Entry, BudgetError> {
        self.entries
            .get_mut(id)
            .ok_or_else(|| BudgetError::UnknownEntry(id.to_owned()))
    }
}

/// Holds one open handle on an entry. Dropping it closes the handle (BAB 10.3 step 5).
#[derive(Debug)]
pub struct HandleGuard {
    budget: SharedBudget,
    id: String,
    now: fn() -> u64,
}

impl HandleGuard {
    /// Open a handle on `id`. `now` supplies the close time when the guard drops.
    pub fn open(
        budget: &SharedBudget,
        id: &str,
        now_ms: u64,
        now: fn() -> u64,
    ) -> Result<Self, BudgetError> {
        CacheBudget::lock(budget).open_handle(id, now_ms)?;
        Ok(Self {
            budget: Arc::clone(budget),
            id: id.to_owned(),
            now,
        })
    }

    /// The entry this guard holds.
    pub fn id(&self) -> &str {
        &self.id
    }
}

impl Drop for HandleGuard {
    fn drop(&mut self) {
        // The entry may already have been removed; that is not an error on drop.
        let _ = CacheBudget::lock(&self.budget).close_handle(&self.id, (self.now)());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn budget_with(quota: u64) -> CacheBudget {
        CacheBudget::new(quota)
    }

    fn add(b: &mut CacheBudget, id: &str, bytes: u64, mode: PlaybackMode, now: u64) {
        b.register(id, "t1", 0, PathBuf::from(id), mode, now)
            .expect("register");
        b.set_bytes(id, bytes).expect("bytes");
    }

    #[test]
    fn stream_tmp_dir_layout() {
        let dir = stream_tmp_dir(Path::new("/cache"), "abc");
        assert_eq!(dir, PathBuf::from("/cache/stream_tmp/abc"));
    }

    #[test]
    fn duplicate_and_unknown_ids_are_errors() {
        let mut b = budget_with(100);
        add(&mut b, "a", 1, PlaybackMode::StreamOnly, 0);
        let dup = b.register("a", "t1", 0, PathBuf::new(), PlaybackMode::StreamOnly, 0);
        assert_eq!(dup, Err(BudgetError::Duplicate("a".into())));
        assert_eq!(
            b.open_handle("missing", 0),
            Err(BudgetError::UnknownEntry("missing".into()))
        );
    }

    #[test]
    fn open_handle_blocks_eviction_and_deletion() {
        let mut b = budget_with(10);
        add(&mut b, "watched", 100, PlaybackMode::StreamOnly, 0);
        b.open_handle("watched", 5).expect("open");
        assert!(b.eviction_plan().is_empty());
        assert!(b.due_deletions(10_000_000, 30).is_empty());
    }

    #[test]
    fn last_close_starts_grace_period() {
        let mut b = budget_with(1000);
        add(&mut b, "a", 1, PlaybackMode::StreamOnly, 0);
        b.open_handle("a", 0).expect("open");
        b.open_handle("a", 1).expect("second open");
        b.close_handle("a", 2).expect("close one");
        assert_eq!(b.get("a").expect("entry").closed_at_ms, None);
        b.close_handle("a", 10_000).expect("close two");
        assert!(b.due_deletions(39_999, 30).is_empty());
        assert_eq!(b.due_deletions(40_000, 30), vec!["a".to_string()]);
    }

    #[test]
    fn keep_streamed_file_keeps_bytes_and_cancels_deletion() {
        let mut b = budget_with(1000);
        add(&mut b, "a", 777, PlaybackMode::StreamOnly, 0);
        b.open_handle("a", 0).expect("open");
        b.close_handle("a", 1).expect("close");
        b.keep_streamed_file("a").expect("keep");
        let e = b.get("a").expect("entry");
        assert_eq!(e.bytes, 777);
        assert_eq!(e.mode, PlaybackMode::DownloadWhileWatching);
        assert!(e.keep_pinned);
        assert!(b.due_deletions(u64::MAX / 2, 30).is_empty());
        assert!(b.eviction_plan().is_empty());
    }

    #[test]
    fn eviction_ignores_download_mode_entries() {
        let mut b = budget_with(150);
        add(
            &mut b,
            "download",
            500,
            PlaybackMode::DownloadWhileWatching,
            1,
        );
        add(&mut b, "old", 100, PlaybackMode::StreamOnly, 2);
        add(&mut b, "new", 100, PlaybackMode::StreamOnly, 3);
        assert_eq!(b.eviction_plan(), vec!["old".to_string()]);
    }

    #[test]
    fn guard_closes_handle_on_drop() {
        fn clock() -> u64 {
            7_000
        }
        let shared = budget_with(100).shared();
        CacheBudget::lock(&shared)
            .register("a", "t1", 0, PathBuf::new(), PlaybackMode::StreamOnly, 0)
            .expect("register");
        {
            let guard = HandleGuard::open(&shared, "a", 1, clock).expect("open");
            assert_eq!(guard.id(), "a");
            assert_eq!(
                CacheBudget::lock(&shared)
                    .get("a")
                    .expect("e")
                    .active_handles,
                1
            );
        }
        let b = CacheBudget::lock(&shared);
        let e = b.get("a").expect("entry");
        assert_eq!(e.active_handles, 0);
        assert_eq!(e.closed_at_ms, Some(7_000));
    }

    #[test]
    fn removed_entry_does_not_panic_guard_drop() {
        fn clock() -> u64 {
            0
        }
        let shared = budget_with(100).shared();
        CacheBudget::lock(&shared)
            .register("a", "t1", 0, PathBuf::new(), PlaybackMode::StreamOnly, 0)
            .expect("register");
        let guard = HandleGuard::open(&shared, "a", 0, clock).expect("open");
        CacheBudget::lock(&shared).remove("a");
        drop(guard);
        assert!(CacheBudget::lock(&shared).get("a").is_none());
    }
}
