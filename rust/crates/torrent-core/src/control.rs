//! Torrent controls of BAB 13.3: inspect before adding, add from any source, details, file
//! priorities, share and speed limits, and recheck. Share rules and speed caps live for the
//! session only. The platform calls [`TorrentEngine::enforce_share_limits`] on its periodic tick.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use torrent_engine::adapter::{Engine, EngineError};
use torrent_engine::policy::{
    FilePriority as EnginePriority, ShareLimits, file_levels, share_limit_reached, wanted_files,
};

use crate::events::CoreEvent;
use crate::{MAX_TORRENT_FILE_BYTES, TorrentCoreError, TorrentEngine, TorrentSummary};
use crate::{add_err, engine_err, locked, summary};

/// Longest wait for a magnet's metadata during inspection.
const METADATA_WAIT: Duration = Duration::from_secs(30);
const METADATA_STEP: Duration = Duration::from_millis(250);
const MAX_MAGNET_CHARS: usize = 8192;
/// Most buckets a piece map returns, so a seek bar query stays small.
const MAX_PIECE_BUCKETS: usize = 4096;

/// Where a new torrent comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TorrentSource {
    Magnet(String),
    TorrentBytes(Vec<u8>),
    /// A `.torrent` file on disk, read whole and checked against the size cap.
    TorrentPath(String),
}

/// One torrent to add. `start_paused` adds it without starting it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddTorrentRequest {
    pub source: TorrentSource,
    pub start_paused: bool,
}

/// One file of a torrent, as seen before or after adding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub index: u32,
    /// Relative path inside the torrent, with `/` between folders.
    pub path: String,
    pub length: u64,
}

/// What a torrent contains, read without keeping it in the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TorrentPreview {
    pub total_bytes: u64,
    pub is_private: bool,
    pub files: Vec<FileEntry>,
}

/// Optional filters for [`TorrentEngine::list_torrents_filtered`]. `None` matches both.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TorrentListFilter {
    pub paused: Option<bool>,
    pub finished: Option<bool>,
}

/// Priority of one file. `Skip` files are not downloaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilePriority {
    Skip,
    Normal,
    High,
}

/// One file of a torrent in the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDetail {
    pub index: u32,
    pub path: String,
    pub length: u64,
    pub priority: FilePriority,
}

/// Details of one torrent in the session. Peers, trackers, web seeds, speed history and piece
/// maps are not part of this release (see `docs/contracts/core-api-spec.md`).
#[derive(Debug, Clone, PartialEq)]
pub struct TorrentDetail {
    pub summary: TorrentSummary,
    pub uploaded_bytes: u64,
    pub files: Vec<FileDetail>,
    pub share_ratio_limit: Option<f64>,
    pub seed_time_limit_secs: Option<u64>,
    pub no_seed: bool,
    pub download_limit_bps: Option<u64>,
    pub upload_limit_bps: Option<u64>,
}

/// Piece states of one file, grouped into buckets for a seek bar. Each bucket is `0` when none of
/// its pieces are there, `1` when some are, and `2` when all are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilePieceMap {
    pub file_index: u32,
    /// Pieces that hold the file, before grouping.
    pub piece_count: u32,
    pub buckets: Vec<u8>,
}

/// Groups piece flags into at most `buckets` buckets, in piece order.
pub(crate) fn bucketize(have: &[bool], buckets: usize) -> Vec<u8> {
    if have.is_empty() || buckets == 0 {
        return Vec::new();
    }
    let count = buckets.min(have.len());
    (0..count)
        .map(|b| {
            let start = b * have.len() / count;
            let end = ((b + 1) * have.len() / count).max(start + 1);
            let slice = &have[start..end];
            let got = slice.iter().filter(|h| **h).count();
            if got == 0 {
                0
            } else if got == slice.len() {
                2
            } else {
                1
            }
        })
        .collect()
}

/// Share rule of one torrent. `None` means unlimited.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct ShareRule {
    pub ratio: Option<f64>,
    pub seed_time_secs: Option<u64>,
    pub no_seed: bool,
}

/// Whether a finished torrent must stop seeding now. `no_seed` stops it at once. Otherwise the
/// ratio or the seeding time must have been reached.
pub(crate) fn seeding_must_stop(
    rule: ShareRule,
    uploaded: u64,
    downloaded: u64,
    seeding_secs: u64,
) -> bool {
    if rule.no_seed {
        return true;
    }
    let limits = ShareLimits {
        ratio: rule.ratio,
        seed_time_secs: rule
            .seed_time_secs
            .map(|s| i64::try_from(s).unwrap_or(i64::MAX)),
    };
    let seeding = i64::try_from(seeding_secs).unwrap_or(i64::MAX);
    share_limit_reached(limits, uploaded, downloaded, seeding)
}

fn to_engine(priority: FilePriority) -> EnginePriority {
    match priority {
        FilePriority::Skip => EnginePriority::Skip,
        FilePriority::Normal => EnginePriority::Normal,
        FilePriority::High => EnginePriority::High,
    }
}

/// Engine level `0` is skip, `1` normal, `2` high. Any other level counts as high.
fn from_level(level: u8) -> FilePriority {
    match level {
        0 => FilePriority::Skip,
        1 => FilePriority::Normal,
        _ => FilePriority::High,
    }
}

fn file_entries(files: Vec<(String, u64)>) -> Vec<FileEntry> {
    files
        .into_iter()
        .enumerate()
        .map(|(i, (path, length))| FileEntry {
            index: u32::try_from(i).unwrap_or(u32::MAX),
            path,
            length,
        })
        .collect()
}

fn invalid(what: &str) -> TorrentCoreError {
    TorrentCoreError::InvalidInput(what.to_owned())
}

/// Reads a `.torrent` file, refusing empty files and files over the size cap.
fn read_torrent_file(path: &str) -> Result<Vec<u8>, TorrentCoreError> {
    let meta = std::fs::metadata(path).map_err(|_| TorrentCoreError::NotFound)?;
    let len = usize::try_from(meta.len()).unwrap_or(usize::MAX);
    if len == 0 || len > MAX_TORRENT_FILE_BYTES {
        return Err(invalid("torrent file size"));
    }
    std::fs::read(path).map_err(|_| TorrentCoreError::Storage)
}

/// Waits (bounded) for the metadata of a torrent that was added paused, then reads its files.
/// The torrent is removed again afterwards unless it was already in the session. Its files on
/// disk are kept.
async fn inspect_added(
    session: &Engine,
    before: &[String],
    added: Result<String, EngineError>,
) -> Result<TorrentPreview, TorrentCoreError> {
    let id = added.map_err(|e| add_err(&e))?;
    let existed = before.contains(&id);
    let preview = wait_for_preview(session, &id).await;
    if !existed {
        let _ = session.remove(&id, false).await;
    }
    preview
}

async fn wait_for_preview(session: &Engine, id: &str) -> Result<TorrentPreview, TorrentCoreError> {
    let started = Instant::now();
    let files = loop {
        match session.files(id) {
            Ok(files) => break files,
            Err(_) if started.elapsed() < METADATA_WAIT => {
                tokio::time::sleep(METADATA_STEP).await;
            }
            Err(_) => return Err(TorrentCoreError::Network),
        }
    };
    let is_private = session.is_private(id).map_err(|e| engine_err(&e))?;
    let total_bytes = files.iter().map(|(_, len)| *len).sum::<u64>();
    Ok(TorrentPreview {
        total_bytes,
        is_private,
        files: file_entries(files),
    })
}

impl TorrentEngine {
    /// The platform reports whether the app is in front. In the background, RSS feeds poll at
    /// twice their interval.
    pub fn on_app_foreground(&self, is_foreground: bool) {
        self.foreground.store(is_foreground, Ordering::Relaxed);
    }

    /// Multiplier for the RSS poll interval: 1 in front, 2 in the background.
    pub(crate) fn poll_scale(&self) -> u64 {
        if self.foreground.load(Ordering::Relaxed) {
            1
        } else {
            2
        }
    }

    /// Caps the stream cache, in bytes. The next cache sweep applies it.
    pub fn set_stream_cache_quota_bytes(&self, bytes: u64) -> Result<(), TorrentCoreError> {
        let value = i64::try_from(bytes);
        let value = value.map_err(|_| invalid("stream cache quota"))?;
        self.set_setting("stream_cache_quota_bytes", serde_json::json!(value))?;
        if let Some(session) = crate::locked(&self.session)?.clone() {
            session.set_stream_quota(bytes);
        }
        Ok(())
    }

    /// Piece states of one file of a torrent, grouped into at most `max_buckets` buckets.
    pub fn get_piece_map_for_file(
        &self,
        id: &str,
        file_index: u32,
        max_buckets: u32,
    ) -> Result<FilePieceMap, TorrentCoreError> {
        let buckets = usize::try_from(max_buckets).unwrap_or(usize::MAX);
        if buckets == 0 || buckets > MAX_PIECE_BUCKETS {
            return Err(invalid("piece buckets"));
        }
        let (session, hash) = self.known_id(id)?;
        let index = usize::try_from(file_index).unwrap_or(usize::MAX);
        let (first, last) = session
            .file_piece_range(&hash, index)
            .map_err(|e| engine_err(&e))?;
        let have = session.have_pieces(&hash).map_err(|e| engine_err(&e))?;
        let span: Vec<bool> = (first..=last)
            .map(|p| have.get(p).copied().unwrap_or(false))
            .collect();
        Ok(FilePieceMap {
            file_index,
            piece_count: u32::try_from(span.len()).unwrap_or(u32::MAX),
            buckets: bucketize(&span, buckets),
        })
    }

    /// Reads a magnet's files without keeping the torrent. Needs a running session.
    pub async fn inspect_magnet(&self, uri: &str) -> Result<TorrentPreview, TorrentCoreError> {
        if uri.is_empty() || uri.len() > MAX_MAGNET_CHARS {
            return Err(invalid("magnet link length"));
        }
        let session = self.session()?;
        let before = session.info_hashes();
        let added = session.add_magnet(uri, true).await;
        inspect_added(&session, &before, added).await
    }

    /// Reads the files of a `.torrent` given as bytes. Needs a running session.
    pub async fn inspect_torrent_bytes(
        &self,
        bytes: Vec<u8>,
    ) -> Result<TorrentPreview, TorrentCoreError> {
        if bytes.is_empty() || bytes.len() > MAX_TORRENT_FILE_BYTES {
            return Err(invalid("torrent file size"));
        }
        let session = self.session()?;
        let before = session.info_hashes();
        let added = session.add_torrent_bytes(bytes, true).await;
        inspect_added(&session, &before, added).await
    }

    /// Reads the files of a `.torrent` on disk. Needs a running session.
    pub async fn inspect_torrent_path(
        &self,
        path: &str,
    ) -> Result<TorrentPreview, TorrentCoreError> {
        let bytes = read_torrent_file(path)?;
        self.inspect_torrent_bytes(bytes).await
    }

    /// Adds a torrent from any source and returns its id. `start_paused` pauses it at once.
    pub async fn add_torrent(
        &self,
        request: AddTorrentRequest,
    ) -> Result<String, TorrentCoreError> {
        let id = match request.source {
            TorrentSource::Magnet(uri) => self.add_magnet(&uri).await?,
            TorrentSource::TorrentBytes(bytes) => self.add_torrent_bytes(bytes).await?,
            TorrentSource::TorrentPath(path) => {
                let bytes = read_torrent_file(&path)?;
                self.add_torrent_bytes(bytes).await?
            }
        };
        if request.start_paused {
            self.pause_torrent(&id).await?;
        }
        Ok(id)
    }

    /// Torrents in the session that match the filter.
    pub fn list_torrents_filtered(
        &self,
        filter: TorrentListFilter,
    ) -> Result<Vec<TorrentSummary>, TorrentCoreError> {
        Ok(self
            .list_torrents()?
            .into_iter()
            .filter(|t| filter.paused.is_none_or(|p| t.paused == p))
            .filter(|t| filter.finished.is_none_or(|f| t.finished == f))
            .collect())
    }

    /// One torrent with its files, file priorities, uploaded bytes and limits.
    pub fn get_torrent_detail(&self, id: &str) -> Result<TorrentDetail, TorrentCoreError> {
        let (session, hash) = self.known_id(id)?;
        let base = summary(&session, hash.clone())?;
        let uploaded_bytes = session
            .progress(&hash)
            .map_err(|e| engine_err(&e))?
            .uploaded_bytes;
        let files = session.files(&hash).map_err(|e| engine_err(&e))?;
        let levels = session.file_priorities(&hash).map_err(|e| engine_err(&e))?;
        let files = file_entries(files)
            .into_iter()
            .map(|f| {
                let i = usize::try_from(f.index).unwrap_or(usize::MAX);
                let level = levels.get(i).copied().unwrap_or(1);
                FileDetail {
                    index: f.index,
                    path: f.path,
                    length: f.length,
                    priority: from_level(level),
                }
            })
            .collect();
        let rule = locked(&self.share_rules)?
            .get(&hash)
            .copied()
            .unwrap_or_default();
        let download_limit_bps = locked(&self.download_limits)?.get(&hash).copied();
        let upload_limit_bps = locked(&self.upload_limits)?.get(&hash).copied();
        Ok(TorrentDetail {
            summary: base,
            uploaded_bytes,
            files,
            share_ratio_limit: rule.ratio,
            seed_time_limit_secs: rule.seed_time_secs,
            no_seed: rule.no_seed,
            download_limit_bps,
            upload_limit_bps,
        })
    }

    /// Checks the files on disk again. The engine has no separate verify call, so the torrent is
    /// removed from the session and added again from the same source with its files kept. The
    /// paused state is kept.
    pub async fn recheck_torrent(&self, id: &str) -> Result<(), TorrentCoreError> {
        let (session, hash) = self.known_id(id)?;
        session.readd(&hash).await.map_err(|e| engine_err(&e))?;
        Ok(())
    }

    /// Announces to the trackers again. The engine announces when a torrent is added, so this
    /// uses the same re-add as [`Self::recheck_torrent`].
    pub async fn force_reannounce(&self, id: &str) -> Result<(), TorrentCoreError> {
        self.recheck_torrent(id).await
    }

    /// Sets one file's priority. A `Skip` file is left out of the download.
    pub async fn set_file_priority(
        &self,
        id: &str,
        file_index: u32,
        priority: FilePriority,
    ) -> Result<(), TorrentCoreError> {
        let (session, hash) = self.known_id(id)?;
        let count = session.files(&hash).map_err(|e| engine_err(&e))?.len();
        let index = usize::try_from(file_index).unwrap_or(usize::MAX);
        if index >= count {
            return Err(TorrentCoreError::NotFound);
        }
        let levels = session.file_priorities(&hash).map_err(|e| engine_err(&e))?;
        let mut priorities: Vec<EnginePriority> = (0..count)
            .map(|i| to_engine(from_level(levels.get(i).copied().unwrap_or(1))))
            .collect();
        priorities[index] = to_engine(priority);
        session
            .set_file_priorities(&hash, file_levels(&priorities))
            .map_err(|e| engine_err(&e))?;
        let wanted: HashSet<usize> = wanted_files(&priorities);
        session
            .set_wanted_files(&hash, &wanted)
            .await
            .map_err(|e| engine_err(&e))
    }

    /// Share rules for one torrent. `None` means unlimited. `no_seed` pauses the torrent as soon
    /// as it finishes. The rules live for the session and are checked by
    /// [`Self::enforce_share_limits`].
    pub fn set_share_limits(
        &self,
        id: &str,
        ratio: Option<f64>,
        seed_time_secs: Option<u64>,
        no_seed: bool,
    ) -> Result<(), TorrentCoreError> {
        let (_, hash) = self.known_id(id)?;
        if ratio.is_some_and(|r| !(r.is_finite() && r > 0.0)) {
            return Err(invalid("share ratio"));
        }
        locked(&self.share_rules)?.insert(
            hash,
            ShareRule {
                ratio,
                seed_time_secs,
                no_seed,
            },
        );
        Ok(())
    }

    /// Pauses finished torrents that reached their share rule and returns how many were paused.
    /// Seeding time counts from the first check that saw the torrent finished. A torrent the user
    /// resumes is paused again on the next check while its rule still holds.
    pub async fn enforce_share_limits(&self) -> Result<u32, TorrentCoreError> {
        let session = self.session()?;
        let now = Instant::now();
        let mut paused = 0u32;
        for hash in session.info_hashes() {
            let progress = session.progress(&hash).map_err(|e| engine_err(&e))?;
            if !progress.finished {
                locked(&self.seeding_since)?.remove(&hash);
                continue;
            }
            let since = *locked(&self.seeding_since)?
                .entry(hash.clone())
                .or_insert(now);
            if session.is_paused(&hash).map_err(|e| engine_err(&e))? {
                continue;
            }
            let rule = locked(&self.share_rules)?
                .get(&hash)
                .copied()
                .unwrap_or_default();
            let seeding_secs = now.duration_since(since).as_secs();
            if seeding_must_stop(
                rule,
                progress.uploaded_bytes,
                progress.total_bytes,
                seeding_secs,
            ) {
                session.pause(&hash).await.map_err(|e| engine_err(&e))?;
                self.emit(CoreEvent::TorrentPaused { id: hash });
                paused = paused.saturating_add(1);
            }
        }
        Ok(paused)
    }

    /// Download and upload caps for one torrent, bytes per second. `None` or `0` means no own
    /// cap. The global download cap still applies, and the smaller cap wins.
    pub fn set_torrent_speed_limits(
        &self,
        id: &str,
        max_dl_bps: Option<u64>,
        max_ul_bps: Option<u64>,
    ) -> Result<(), TorrentCoreError> {
        let (session, hash) = self.known_id(id)?;
        {
            let mut uploads = locked(&self.upload_limits)?;
            match max_ul_bps.filter(|bps| *bps > 0) {
                Some(bps) => uploads.insert(hash.clone(), bps),
                None => uploads.remove(&hash),
            };
        }
        {
            let mut downloads = locked(&self.download_limits)?;
            match max_dl_bps.filter(|bps| *bps > 0) {
                Some(bps) => downloads.insert(hash.clone(), bps),
                None => downloads.remove(&hash),
            };
        }
        self.apply_download_limit(&session, &hash)
    }

    /// Copies a stream-only torrent into a permanent folder. Without a target, the folder is
    /// `data_dir/downloads`. The copy is for the whole torrent, not one file.
    pub async fn keep_streamed_file(
        &self,
        id: &str,
        target_dir: Option<&str>,
    ) -> Result<(), TorrentCoreError> {
        let (session, hash) = self.known_id(id)?;
        let dir = match target_dir {
            Some(dir) if !dir.trim().is_empty() => PathBuf::from(dir),
            _ => self.data_dir().join("downloads"),
        };
        session
            .keep_streamed_file(&hash, &dir)
            .await
            .map_err(|e| engine_err(&e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(ratio: Option<f64>, secs: Option<u64>, no_seed: bool) -> ShareRule {
        ShareRule {
            ratio,
            seed_time_secs: secs,
            no_seed,
        }
    }

    #[test]
    fn no_seed_stops_at_once() {
        assert!(seeding_must_stop(rule(None, None, true), 0, 0, 0));
    }

    #[test]
    fn unlimited_rule_never_stops() {
        let open = rule(None, None, false);
        assert!(!seeding_must_stop(open, 1 << 40, 1, 1 << 30));
    }

    #[test]
    fn ratio_and_time_rules_stop_when_reached() {
        let ratio = rule(Some(2.0), None, false);
        assert!(seeding_must_stop(ratio, 200, 100, 0));
        assert!(!seeding_must_stop(ratio, 199, 100, 0));
        let timed = rule(None, Some(60), false);
        assert!(seeding_must_stop(timed, 0, 100, 60));
        assert!(!seeding_must_stop(timed, 0, 100, 59));
    }

    #[test]
    fn buckets_show_none_some_or_all() {
        assert_eq!(bucketize(&[true, true, false, false], 2), vec![2, 0]);
        assert_eq!(bucketize(&[true, false, true, true], 2), vec![1, 2]);
        assert_eq!(bucketize(&[true, false], 9), vec![2, 0]);
        assert!(bucketize(&[], 4).is_empty());
    }

    #[test]
    fn levels_map_to_priorities() {
        assert_eq!(from_level(0), FilePriority::Skip);
        assert_eq!(from_level(1), FilePriority::Normal);
        assert_eq!(from_level(2), FilePriority::High);
        assert_eq!(from_level(9), FilePriority::High);
    }

    #[test]
    fn file_entries_keep_torrent_order() {
        let raw = vec![("a".to_owned(), 5), ("b".to_owned(), 1)];
        let entries = file_entries(raw);
        assert_eq!(entries[1].index, 1);
        assert_eq!(entries[1].path, "b");
        assert_eq!(entries[0].length, 5);
    }

    #[test]
    fn torrent_file_size_is_checked() {
        let dir = std::env::temp_dir().join(format!("torrent-control-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let empty = dir.join("empty.torrent");
        std::fs::write(&empty, b"").unwrap();
        let empty_result = read_torrent_file(empty.to_str().unwrap());
        assert!(matches!(
            empty_result,
            Err(TorrentCoreError::InvalidInput(_))
        ));
        let missing = dir.join("missing.torrent");
        let missing_result = read_torrent_file(missing.to_str().unwrap());
        assert_eq!(missing_result, Err(TorrentCoreError::NotFound));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
