//! Stream reader over a torrent file (BAB 10.3): warm-up ranges, concurrency cap, cancel-on-seek
//! and the two playback modes (BAB 10.4).
//!
//! The reader does not talk to librqbit. It reads through [`PieceSource`], which the engine
//! adapter implements over `ManagedTorrent`. Everything here is pure logic or async code over
//! that trait, so it is tested with an in-memory source.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// Bytes at the start of a video file that are fetched first (container header).
pub const WARM_HEAD_BYTES: u64 = 1024 * 1024;
/// Bytes at the end of MP4/MOV/MKV files that are fetched first (`moov` atom or Cues).
pub const WARM_TAIL_BYTES: u64 = 2 * 1024 * 1024;
/// Most stream responses that may be active at the same time.
pub const MAX_CONCURRENT_STREAMS: usize = 4;
/// Smallest and largest read per poll.
pub const READ_MIN_BYTES: usize = 64 * 1024;
pub const READ_MAX_BYTES: usize = 256 * 1024;

/// Inclusive byte ranges to prioritise before playback starts.
///
/// Always the first [`WARM_HEAD_BYTES`]. For `.mp4`, `.m4v`, `.mov`, and `.mkv` also the last
/// [`WARM_TAIL_BYTES`], where those containers often keep their index. Overlapping ranges merge.
pub fn warm_up_ranges(total: u64, file_name: &str) -> Vec<(u64, u64)> {
    if total == 0 {
        return Vec::new();
    }
    let mut ranges = vec![(0, WARM_HEAD_BYTES.min(total) - 1)];
    if has_tail_index(file_name) && total > WARM_HEAD_BYTES {
        let tail_start = total.saturating_sub(WARM_TAIL_BYTES);
        let tail = (tail_start, total - 1);
        match ranges.last_mut() {
            Some(last) if tail.0 <= last.1 + 1 => last.1 = last.1.max(tail.1),
            _ => ranges.push(tail),
        }
    }
    ranges
}

fn has_tail_index(file_name: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    [".mp4", ".m4v", ".mov", ".mkv"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

/// Playback mode of a stream (BAB 10.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackMode {
    /// Temporary file in the cache; removed after the grace period unless kept.
    StreamOnly,
    /// File kept in the save directory; downloading continues after the player closes.
    DownloadWhileWatching,
}

impl PlaybackMode {
    /// Whether closing the player may delete the file (subject to the grace period).
    pub fn auto_delete_on_close(self) -> bool {
        matches!(self, PlaybackMode::StreamOnly)
    }
}

/// Counts active stream responses and refuses more than [`MAX_CONCURRENT_STREAMS`].
#[derive(Debug, Default)]
pub struct StreamLimiter {
    active: AtomicUsize,
}

impl StreamLimiter {
    /// A permit, or `None` when the cap is reached. The permit releases its slot on drop.
    pub fn try_acquire(self: &Arc<Self>) -> Option<StreamPermit> {
        let mut current = self.active.load(Ordering::Acquire);
        loop {
            if current >= MAX_CONCURRENT_STREAMS {
                return None;
            }
            match self.active.compare_exchange_weak(
                current,
                current + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    return Some(StreamPermit {
                        limiter: Arc::clone(self),
                    });
                }
                Err(now) => current = now,
            }
        }
    }

    /// Number of active permits.
    pub fn active(&self) -> usize {
        self.active.load(Ordering::Acquire)
    }
}

/// Holds one stream slot until dropped.
#[derive(Debug)]
pub struct StreamPermit {
    limiter: Arc<StreamLimiter>,
}

impl Drop for StreamPermit {
    fn drop(&mut self) {
        self.limiter.active.fetch_sub(1, Ordering::AcqRel);
    }
}

/// A generation counter. Every seek bumps it, and reads started under an older generation stop.
#[derive(Debug, Default)]
pub struct SeekGate {
    generation: AtomicU64,
}

impl SeekGate {
    pub fn current(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    /// Record a seek. Returns the new generation.
    pub fn bump(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::AcqRel) + 1
    }
}

/// Errors from a stream read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReadError {
    #[error("read cancelled by a seek")]
    Cancelled,
    #[error("read past the end of the file")]
    OutOfRange,
    #[error("source failed: {0}")]
    Source(String),
}

/// Reads a byte range of one file. The engine adapter implements this over the torrent. The
/// future must be cancel-safe: dropping it must not leave bytes half-written.
pub trait PieceSource: Send + Sync {
    fn read_at(
        &self,
        offset: u64,
        len: usize,
    ) -> impl Future<Output = Result<Vec<u8>, ReadError>> + Send;
}

/// Object-safe form of [`PieceSource`], so the server can hold any source behind one type.
pub trait DynPieceSource: Send + Sync {
    fn read_at_dyn<'a>(
        &'a self,
        offset: u64,
        len: usize,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, ReadError>> + Send + 'a>>;
}

impl<S: PieceSource> DynPieceSource for S {
    fn read_at_dyn<'a>(
        &'a self,
        offset: u64,
        len: usize,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, ReadError>> + Send + 'a>> {
        Box::pin(self.read_at(offset, len))
    }
}

/// A shared, type-erased piece source. It implements [`PieceSource`] itself, so it can back a
/// [`StreamReader`] inside the server.
#[derive(Clone)]
pub struct SharedSource(Arc<dyn DynPieceSource>);

impl SharedSource {
    pub fn new(source: Arc<dyn DynPieceSource>) -> Self {
        Self(source)
    }
}

impl std::fmt::Debug for SharedSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SharedSource")
    }
}

/// A file of a piece-backed torrent that the server may read, such as one of its subtitles.
pub struct PieceFile {
    /// Path inside the torrent, `/`-separated.
    pub path: String,
    /// File size in bytes.
    pub total: u64,
    /// Reads verified bytes of this file.
    pub source: Arc<dyn DynPieceSource>,
}

impl std::fmt::Debug for PieceFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PieceFile")
            .field("path", &self.path)
            .field("total", &self.total)
            .finish_non_exhaustive()
    }
}

impl PieceSource for SharedSource {
    fn read_at(
        &self,
        offset: u64,
        len: usize,
    ) -> impl Future<Output = Result<Vec<u8>, ReadError>> + Send {
        self.0.read_at_dyn(offset, len)
    }
}

/// A seekable reader over one file.
pub struct StreamReader<S: PieceSource> {
    source: Arc<S>,
    total: u64,
    pos: u64,
    gate: Arc<SeekGate>,
    generation: u64,
}

impl<S: PieceSource> StreamReader<S> {
    pub fn new(source: Arc<S>, total: u64, gate: Arc<SeekGate>) -> Self {
        let generation = gate.current();
        Self {
            source,
            total,
            pos: 0,
            gate,
            generation,
        }
    }

    /// Current read position.
    pub fn position(&self) -> u64 {
        self.pos
    }

    /// Move the read position. This cancels reads in flight on this reader.
    pub fn seek(&mut self, pos: u64) {
        self.gate.bump();
        self.generation = self.gate.current();
        self.pos = pos.min(self.total);
    }

    /// Read the next chunk. Returns an empty vector at end of file.
    pub async fn read_chunk(&mut self, requested: usize) -> Result<Vec<u8>, ReadError> {
        if self.pos >= self.total {
            return Ok(Vec::new());
        }
        if self.gate.current() != self.generation {
            return Err(ReadError::Cancelled);
        }
        let want =
            clamp_read(requested).min(usize::try_from(self.total - self.pos).unwrap_or(usize::MAX));
        let bytes = self.source.read_at(self.pos, want).await?;
        if self.gate.current() != self.generation {
            return Err(ReadError::Cancelled);
        }
        if bytes.len() > want {
            return Err(ReadError::Source(
                "source returned more bytes than asked".into(),
            ));
        }
        self.pos += bytes.len() as u64;
        Ok(bytes)
    }
}

/// Clamp a requested read size into the BAB 10.3 range (64 KiB to 256 KiB).
pub fn clamp_read(requested: usize) -> usize {
    requested.clamp(READ_MIN_BYTES, READ_MAX_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn warm_up_is_head_only_for_plain_files() {
        assert_eq!(
            warm_up_ranges(10 << 20, "doc.pdf"),
            vec![(0, WARM_HEAD_BYTES - 1)]
        );
    }

    #[test]
    fn warm_up_adds_tail_for_mp4_and_mkv() {
        let total = 100 << 20;
        let expected = vec![
            (0, WARM_HEAD_BYTES - 1),
            (total - WARM_TAIL_BYTES, total - 1),
        ];
        assert_eq!(warm_up_ranges(total, "Movie.MP4"), expected);
        assert_eq!(warm_up_ranges(total, "clip.mkv"), expected);
    }

    #[test]
    fn small_files_and_overlaps_merge() {
        assert_eq!(warm_up_ranges(500, "a.mp4"), vec![(0, 499)]);
        assert_eq!(warm_up_ranges(0, "a.mp4"), Vec::new());
        // A file of 2.5 MiB: head 0..1 MiB and tail 0.5..2.5 MiB overlap and merge.
        let total = (2 << 20) + (512 << 10);
        assert_eq!(warm_up_ranges(total, "a.mp4"), vec![(0, total - 1)]);
    }

    #[test]
    fn limiter_caps_at_four_and_releases_on_drop() {
        let limiter = Arc::new(StreamLimiter::default());
        let held: Vec<StreamPermit> = (0..MAX_CONCURRENT_STREAMS)
            .map(|_| limiter.try_acquire().expect("slot"))
            .collect();
        assert!(limiter.try_acquire().is_none());
        assert_eq!(limiter.active(), MAX_CONCURRENT_STREAMS);
        drop(held);
        assert_eq!(limiter.active(), 0);
        assert!(limiter.try_acquire().is_some());
    }

    #[test]
    fn playback_modes_decide_auto_delete() {
        assert!(PlaybackMode::StreamOnly.auto_delete_on_close());
        assert!(!PlaybackMode::DownloadWhileWatching.auto_delete_on_close());
    }

    struct Memory {
        data: Vec<u8>,
        reads: Mutex<Vec<(u64, usize)>>,
        gate: Option<Arc<SeekGate>>,
    }

    impl PieceSource for Memory {
        async fn read_at(&self, offset: u64, len: usize) -> Result<Vec<u8>, ReadError> {
            self.reads.lock().unwrap().push((offset, len));
            // A seek that happens while this read is in flight must cancel it.
            if let Some(gate) = &self.gate {
                gate.bump();
            }
            let start = usize::try_from(offset).unwrap();
            let end = (start + len).min(self.data.len());
            Ok(self.data[start..end].to_vec())
        }
    }

    fn memory(len: usize, gate: Option<Arc<SeekGate>>) -> Arc<Memory> {
        Arc::new(Memory {
            data: (0..len).map(|i| (i % 251) as u8).collect(),
            reads: Mutex::new(Vec::new()),
            gate,
        })
    }

    #[tokio::test]
    async fn reads_whole_file_in_clamped_chunks() {
        let len = 600 * 1024;
        let src = memory(len, None);
        let mut reader =
            StreamReader::new(Arc::clone(&src), len as u64, Arc::new(SeekGate::default()));
        let mut out = Vec::new();
        loop {
            let chunk = reader.read_chunk(1).await.unwrap();
            if chunk.is_empty() {
                break;
            }
            out.extend_from_slice(&chunk);
        }
        assert_eq!(out, src.data);
        let reads = src.reads.lock().unwrap();
        assert!(reads.iter().all(|(_, n)| *n <= READ_MAX_BYTES));
        // Every read except the last (which may be the short tail) is the minimum size.
        let (_, body) = reads.split_last().unwrap();
        assert!(body.iter().all(|(_, n)| *n == READ_MIN_BYTES));
    }

    #[tokio::test]
    async fn seek_moves_the_position() {
        let src = memory(1000, None);
        let mut reader = StreamReader::new(Arc::clone(&src), 1000, Arc::new(SeekGate::default()));
        reader.seek(900);
        let chunk = reader.read_chunk(READ_MIN_BYTES).await.unwrap();
        assert_eq!(chunk, src.data[900..1000]);
        assert_eq!(reader.position(), 1000);
        assert!(reader.read_chunk(10).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn seek_during_a_read_cancels_it() {
        let gate = Arc::new(SeekGate::default());
        let src = memory(1000, Some(Arc::clone(&gate)));
        let mut reader = StreamReader::new(Arc::clone(&src), 1000, Arc::clone(&gate));
        let err = reader
            .read_chunk(READ_MIN_BYTES)
            .await
            .expect_err("cancelled");
        assert_eq!(err, ReadError::Cancelled);
    }

    #[tokio::test]
    async fn another_reader_seek_cancels_older_reader() {
        let gate = Arc::new(SeekGate::default());
        let src = memory(1000, None);
        let mut old = StreamReader::new(Arc::clone(&src), 1000, Arc::clone(&gate));
        let mut newer = StreamReader::new(Arc::clone(&src), 1000, Arc::clone(&gate));
        newer.seek(0);
        assert_eq!(old.read_chunk(10).await.unwrap_err(), ReadError::Cancelled);
        assert!(newer.read_chunk(10).await.is_ok());
    }
}
