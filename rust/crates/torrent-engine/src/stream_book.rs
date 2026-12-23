//! Stream bookkeeping for the engine (BAB 10.3 warm-up and BAB 10.4 modes).
//!
//! * Warm-up: while a file streams, its torrent requests pieces in order with the first and last
//!   piece of each file first (container headers and MP4/MKV indexes), and the streamed file gets
//!   a higher file priority. When the last stream of a torrent closes, the piece order and the
//!   file priorities that were in place before are restored.
//! * Stream-only cache: a stream-only torrent writes to `<cache_dir>/stream_tmp/<hash>/`. Each
//!   streamed file is an entry in [`CacheBudget`]. Entries with no open handle are deleted after
//!   the grace period, and the least recently used ones are evicted to stay within the quota.
//!   Entries that are kept become normal downloads.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use librqbit::{ManagedTorrent, PieceOrder};
use torrent_db::Db;
use torrent_db::repo::{self, StreamEntryRow};
use torrent_stream::cache_budget::{CacheBudget, Entry, SharedBudget, stream_tmp_dir};
use torrent_stream::reader::PlaybackMode;

/// Where stream-only files live and how long they are kept (BAB 10.4).
#[derive(Debug, Clone)]
pub struct StreamCacheConfig {
    /// Root of the cache. Stream-only files go under `<cache_dir>/stream_tmp/<hash>/`.
    pub cache_dir: PathBuf,
    /// Disk quota for stream-only files. Least recently used files are evicted above it.
    pub quota_bytes: u64,
    /// Grace period after the last close before a stream-only file is deleted. Clamped to
    /// 30..=60 seconds by `torrent_stream::cache_policy::clamp_grace`.
    pub grace_secs: u64,
}

/// What a torrent had before its first stream opened.
#[derive(Default)]
struct Saved {
    active: usize,
    order: Option<PieceOrder>,
    priorities: Option<Vec<u8>>,
}

/// Shared state of every stream in one engine.
pub struct StreamBook {
    saved: Mutex<HashMap<String, Saved>>,
    /// Torrents whose output is a stream-only folder.
    stream_only: Mutex<HashSet<String>>,
    /// `None` when the engine has no stream cache configured.
    budget: Option<SharedBudget>,
    /// The ledger that persists the cache index (`stream_cache_entries`). Set by
    /// `Engine::attach_stream_ledger`.
    ledger: Mutex<Option<Arc<Db>>>,
}

impl StreamBook {
    pub fn new(cache_enabled: bool, quota_bytes: u64) -> Self {
        Self {
            saved: Mutex::new(HashMap::new()),
            stream_only: Mutex::new(HashSet::new()),
            budget: cache_enabled.then(|| CacheBudget::new(quota_bytes).shared()),
            ledger: Mutex::new(None),
        }
    }

    pub fn ledger(&self) -> Option<Arc<Db>> {
        lock(&self.ledger).clone()
    }

    pub fn set_ledger(&self, db: Arc<Db>) {
        *lock(&self.ledger) = Some(db);
    }

    pub fn budget(&self) -> Option<&SharedBudget> {
        self.budget.as_ref()
    }

    pub fn mark_stream_only(&self, hash: &str) {
        lock(&self.stream_only).insert(hash.to_owned());
    }

    pub fn unmark_stream_only(&self, hash: &str) {
        lock(&self.stream_only).remove(hash);
    }

    pub fn is_stream_only(&self, hash: &str) -> bool {
        lock(&self.stream_only).contains(hash)
    }

    /// Whether any stream of `hash` is open.
    pub fn has_open_streams(&self, hash: &str) -> bool {
        lock(&self.saved).get(hash).is_some_and(|s| s.active > 0)
    }

    /// Start one stream of file `file_index`: warm-up priorities now, restore on the last close.
    /// `cache_id` is the stream-only cache entry to close when the stream drops.
    pub fn open(
        self: &Arc<Self>,
        handle: &Arc<ManagedTorrent>,
        hash: &str,
        file_index: usize,
        cache_id: Option<String>,
    ) -> StreamGuard {
        {
            let mut saved = lock(&self.saved);
            let entry = saved.entry(hash.to_owned()).or_default();
            if entry.active == 0 {
                entry.order = Some(handle.piece_order());
                entry.priorities = Some(handle.file_priorities());
            }
            entry.active += 1;
        }
        // Warm-up (BAB 10.3): in-order pieces, first and last piece of each file first.
        handle.set_piece_order(PieceOrder::InOrder {
            first_and_last_first: true,
        });
        let mut levels = handle.file_priorities();
        if levels.is_empty() {
            // No levels set yet: every file has the default level, one per file.
            let files = handle.with_metadata(|m| m.file_infos.len()).unwrap_or(0);
            levels = vec![1; files];
        }
        let top = levels.iter().copied().max().unwrap_or(1).max(1);
        if let Some(level) = levels.get_mut(file_index) {
            *level = top.saturating_add(1);
            handle.set_file_priorities(levels);
        }
        StreamGuard {
            book: Arc::clone(self),
            handle: Arc::clone(handle),
            hash: hash.to_owned(),
            cache_id,
        }
    }

    /// One stream closed. The last close of a torrent restores its previous state.
    fn close(&self, handle: &ManagedTorrent, hash: &str) {
        let mut saved = lock(&self.saved);
        let Some(entry) = saved.get_mut(hash) else {
            return;
        };
        entry.active = entry.active.saturating_sub(1);
        if entry.active == 0 {
            if let Some(order) = entry.order.take() {
                handle.set_piece_order(order);
            }
            if let Some(levels) = entry.priorities.take() {
                handle.set_file_priorities(levels);
            }
            saved.remove(hash);
        }
    }
}

/// Lives as long as a stream. Dropping it closes the stream.
pub struct StreamGuard {
    book: Arc<StreamBook>,
    handle: Arc<ManagedTorrent>,
    hash: String,
    cache_id: Option<String>,
}

impl Drop for StreamGuard {
    fn drop(&mut self) {
        self.book.close(&self.handle, &self.hash);
        if let (Some(budget), Some(id)) = (self.book.budget(), self.cache_id.as_deref()) {
            // Verified bytes at close, so the ledger and the quota see the real size.
            let verified = self.handle.stats().progress_bytes;
            let entry = {
                let mut b = CacheBudget::lock(budget);
                let _ = b.set_bytes(id, verified);
                let _ = b.close_handle(id, now_ms());
                b.get(id).cloned()
            };
            if let (Some(entry), Some(db)) = (entry, self.book.ledger()) {
                let _ = persist(&db, &entry, &self.hash);
            }
        }
    }
}

/// Cache entry id of one streamed file.
pub fn entry_id(hash: &str, file_index: usize) -> String {
    format!("{hash}:{file_index}")
}

/// Write one cache entry to the ledger (BAB 10.4). The torrent must be in the ledger, because
/// the entry refers to its row.
pub fn persist(db: &Db, entry: &Entry, hash: &str) -> Result<(), String> {
    let torrent = repo::get_torrent_by_hash(db, hash)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("torrent {hash} is not in the ledger"))?;
    repo::upsert_stream_entry(
        db,
        &StreamEntryRow {
            id: entry.id.clone(),
            torrent_id: torrent.id,
            file_index: i64::try_from(entry.file_index).map_err(|e| e.to_string())?,
            local_path: entry.local_path.to_string_lossy().into_owned(),
            allocated_bytes: i64::try_from(entry.bytes).map_err(|e| e.to_string())?,
            keep_pinned: entry.keep_pinned,
            active_handles: i64::from(entry.active_handles),
            last_accessed_at_ms: i64::try_from(entry.last_access_ms).map_err(|e| e.to_string())?,
            created_at_ms: i64::try_from(entry.last_access_ms).map_err(|e| e.to_string())?,
        },
    )
    .map_err(|e| e.to_string())
}

/// Register (if needed) and open the cache entry of a stream-only file, and persist it.
/// Returns the entry id. The torrent must already be in the ledger.
pub fn open_cache_entry(
    budget: &SharedBudget,
    cache_dir: &std::path::Path,
    db: &Db,
    hash: &str,
    file_index: usize,
    relative: PathBuf,
) -> Result<String, String> {
    if repo::get_torrent_by_hash(db, hash)
        .map_err(|e| e.to_string())?
        .is_none()
    {
        return Err(format!("torrent {hash} is not in the ledger"));
    }
    let id = entry_id(hash, file_index);
    let local_path = stream_tmp_dir(cache_dir, hash).join(relative);
    let now = now_ms();
    let mut b = CacheBudget::lock(budget);
    if b.get(&id).is_none() {
        b.register(
            &id,
            hash,
            file_index as u64,
            local_path,
            PlaybackMode::StreamOnly,
            now,
        )
        .map_err(|e| e.to_string())?;
    }
    b.open_handle(&id, now).map_err(|e| e.to_string())?;
    let entry = b
        .get(&id)
        .cloned()
        .ok_or_else(|| format!("no entry {id}"))?;
    drop(b);
    if let Err(e) = persist(db, &entry, hash) {
        let _ = CacheBudget::lock(budget).close_handle(&id, now);
        return Err(e);
    }
    Ok(id)
}

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Lock a budget, shared with the stream guards.
pub fn lock_budget(budget: &SharedBudget) -> MutexGuard<'_, CacheBudget> {
    CacheBudget::lock(budget)
}
