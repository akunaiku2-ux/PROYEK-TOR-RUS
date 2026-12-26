//! Fallback web seed fetcher (ADR-0006 rule 2, BAB 8.4).
//!
//! A piece that the swarm has not delivered for [`STALL_SECS`] is fetched from the web seeds with
//! `torrent_webseed::fetch_piece`. That path runs the SSRF guard, pins the addresses it checked,
//! and verifies SHA-1. Only then are the bytes given to the engine with
//! `TorrentStateLive::store_verified_piece`. The engine refuses a piece that is complete or in
//! flight, so a peer that delivers the piece first wins and the fallback does nothing harmful.
//!
//! Each web seed has its own health (BAB 8.4): three soft failures or one hard failure (`404`,
//! `410`, `403`) start a cooldown. The state is kept in memory and, when the ledger is attached,
//! written to `torrent_webseeds`. The URL is stored without credentials or query string.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use librqbit::api::TorrentIdOrHash;
use librqbit::{Api, ManagedTorrent, Session};
use torrent_db::Db;
use torrent_db::repo::{self, WebSeedStatusRow};
use torrent_http::Proxy;
use torrent_webseed::cooldown::Health;
use torrent_webseed::sources::piece_spans;
use torrent_webseed::{Layout, PieceJob, TorrentFile};
use url::Url;

/// A wanted piece missing this long is considered stalled. Shortened under the test feature.
#[cfg(not(feature = "loopback-test"))]
pub const STALL_SECS: u64 = 60;
#[cfg(feature = "loopback-test")]
pub const STALL_SECS: u64 = 3;
/// How often the fetcher looks at the piece map.
#[cfg(not(feature = "loopback-test"))]
pub const POLL_SECS: u64 = 10;
#[cfg(feature = "loopback-test")]
pub const POLL_SECS: u64 = 1;
/// Pause after a failed fetch before the next attempt.
#[cfg(not(feature = "loopback-test"))]
pub const RETRY_SECS: u64 = 30;
#[cfg(feature = "loopback-test")]
pub const RETRY_SECS: u64 = 3;

/// Where web seed health is recorded: the ledger and the torrent's row id. `None` keeps the
/// health in memory only, for example when no ledger is attached.
pub type StatusSink = Option<(Arc<Db>, String)>;

/// Read the layout from a torrent whose metadata is resolved. Torrents with padding files are
/// refused for now.
pub fn read_layout(handle: &ManagedTorrent) -> Result<Layout, String> {
    handle
        .with_metadata(|m| -> Result<Layout, String> {
            if m.file_infos.iter().any(|f| f.attrs.padding) {
                return Err(
                    "web seed fallback does not support torrents with padding files yet".to_owned(),
                );
            }
            let info = m.info.info();
            let raw: &[u8] = info.pieces.as_ref();
            let (chunks, _rest) = raw.as_chunks::<20>();
            let files: Vec<TorrentFile> = m
                .file_infos
                .iter()
                .map(|fi| TorrentFile {
                    offset: fi.offset_in_torrent,
                    len: fi.len,
                    components: fi
                        .relative_filename
                        .iter()
                        .map(|c| c.to_string_lossy().into_owned())
                        .collect(),
                })
                .collect();
            Layout::new(
                u64::from(info.piece_length),
                chunks.to_vec(),
                files,
                info.length.is_some(),
            )
            .map_err(|e| e.to_string())
        })
        .map_err(|e| e.to_string())?
}

/// The per-file levels the fallback acts on. With no levels set, every file has the default
/// level 1, the same convention as the stream book. Files past the end of the levels, and files
/// left out by `only_files`, count as 0 (not wanted).
fn effective_priorities(handle: &ManagedTorrent, files: usize) -> Vec<u8> {
    let mut levels = handle.file_priorities();
    if levels.is_empty() {
        levels = vec![1; files];
    }
    levels.resize(files, 0);
    if let Some(only) = handle.only_files() {
        for (index, level) in levels.iter_mut().enumerate() {
            if !only.contains(&index) {
                *level = 0;
            }
        }
    }
    levels
}

/// Whether any file that overlaps `piece` has a non-zero priority.
pub fn piece_wanted(layout: &Layout, piece: u64, priorities: &[u8]) -> bool {
    piece_spans(piece, layout.piece_len, layout.total, &layout.bounds)
        .iter()
        .any(|span| priorities.get(span.file_index).copied().unwrap_or(0) > 0)
}

/// Indices of pieces the engine does not have yet.
fn missing(haves: &[bool]) -> impl Iterator<Item = u64> + '_ {
    haves
        .iter()
        .enumerate()
        .filter(|(_, have)| !**have)
        .map(|(i, _)| i as u64)
}

/// The engine's piece map, read through the session.
fn dump_haves(session: &Arc<Session>, handle: &ManagedTorrent) -> Result<Vec<bool>, String> {
    let api = Api::new(Arc::clone(session), None);
    let (bits, total) = api
        .api_dump_haves(TorrentIdOrHash::Hash(handle.info_hash()))
        .map_err(|e| format!("{e:?}"))?;
    Ok((0..total as usize)
        .map(|i| i < bits.len() && bits[i])
        .collect())
}

/// The URL without user information or query, for logs and the ledger.
fn redacted(url: &Url) -> String {
    let mut clean = url.clone();
    let _ = clean.set_username("");
    let _ = clean.set_password(None);
    clean.set_query(None);
    clean.set_fragment(None);
    clean.to_string()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

/// Write one web seed's health to the ledger. Best effort: the fetch result does not depend on
/// the row, for example when the torrent is not in the ledger yet.
fn record(sink: &StatusSink, url: &Url, health: &Health, error: Option<&str>, bytes: u64) {
    let Some((db, torrent_id)) = sink else {
        return;
    };
    let until = health.until_ms();
    let row = WebSeedStatusRow {
        torrent_id: torrent_id.clone(),
        url: redacted(url),
        fail_count: i64::from(health.consecutive_failures()),
        cooldown_until_ms: (until > 0).then(|| i64::try_from(until).unwrap_or(i64::MAX)),
        last_error: error.map(str::to_owned),
        bytes_fetched: i64::try_from(bytes).unwrap_or(i64::MAX),
    };
    let _ = repo::record_webseed_attempt(db, &row);
}

/// What a fetch attempt needs about the torrent.
struct Source<'a> {
    handle: &'a ManagedTorrent,
    layout: &'a Layout,
    bases: &'a [Url],
    proxy: &'a Option<Proxy>,
    sink: &'a StatusSink,
}

/// Fetch piece `index` from the first web seed that is available and answers, and store it in
/// the engine. A web seed in cooldown is skipped.
async fn fetch_and_store(
    src: &Source<'_>,
    health: &mut [Health],
    index: u64,
    now: u64,
) -> Result<(), String> {
    let expected = *src
        .layout
        .hashes
        .get(index as usize)
        .ok_or_else(|| format!("piece {index} has no hash"))?;
    let mut last_error = String::from("no web seed");
    for (i, base) in src.bases.iter().enumerate() {
        if !health[i].is_available(now) {
            last_error = format!("{}: cooling down", redacted(base));
            continue;
        }
        let job = PieceJob {
            base,
            single_file: src.layout.single_file,
            files: &src.layout.files,
            total: src.layout.total,
            piece_index: index,
            piece_len: src.layout.piece_len,
            expected_sha1: expected,
            proxy: src.proxy.clone(),
        };
        // Under the test feature the loopback variant is used, so mock servers can be reached.
        // Production builds never enable the feature (see Cargo.toml).
        #[cfg(not(feature = "loopback-test"))]
        let fetched = torrent_webseed::fetch_piece(&job).await;
        #[cfg(feature = "loopback-test")]
        let fetched = {
            let addrs = base.socket_addrs(|| None).unwrap_or_default();
            torrent_webseed::fetch_piece_loopback(&job, addrs).await
        };
        match fetched {
            Ok(bytes) => {
                health[i].record_success();
                record(src.sink, base, &health[i], None, bytes.len() as u64);
                let live = src
                    .handle
                    .live()
                    .ok_or_else(|| "torrent is not running".to_owned())?;
                let index = u32::try_from(index).map_err(|e| e.to_string())?;
                return live
                    .store_verified_piece(index, &bytes)
                    .await
                    .map_err(|e| e.to_string());
            }
            Err(e) => {
                let message = e.to_string();
                health[i].record_failure(now, e.is_hard_failure());
                last_error = format!("{}: {message}", redacted(base));
                record(src.sink, base, &health[i], Some(&message), 0);
            }
        }
    }
    Err(last_error)
}

/// Run the fallback until the torrent is complete or its handle goes away.
pub async fn run(
    session: Arc<Session>,
    handle: Arc<ManagedTorrent>,
    bases: Vec<Url>,
    proxy: Option<Proxy>,
    sink: StatusSink,
) {
    if handle.wait_until_initialized().await.is_err() {
        return;
    }
    let layout = match read_layout(&handle) {
        Ok(layout) => layout,
        Err(_) => return,
    };
    let src = Source {
        handle: &handle,
        layout: &layout,
        bases: &bases,
        proxy: &proxy,
        sink: &sink,
    };
    let mut health = vec![Health::default(); bases.len()];
    // Piece index -> when it was first seen missing while wanted.
    let mut missing_since: HashMap<u64, Instant> = HashMap::new();
    loop {
        if handle.stats().finished {
            return;
        }
        if handle.is_paused() {
            tokio::time::sleep(Duration::from_secs(POLL_SECS)).await;
            continue;
        }
        let haves = match dump_haves(&session, &handle) {
            Ok(haves) => haves,
            Err(_) => {
                tokio::time::sleep(Duration::from_secs(POLL_SECS)).await;
                continue;
            }
        };
        let priorities = effective_priorities(&handle, layout.files.len());
        let now = Instant::now();
        let mut stalled: Option<u64> = None;
        let mut still_missing = HashMap::new();
        for piece in missing(&haves) {
            if !piece_wanted(&layout, piece, &priorities) {
                continue;
            }
            let since = missing_since.get(&piece).copied().unwrap_or(now);
            still_missing.insert(piece, since);
            if stalled.is_none() && now.duration_since(since) >= Duration::from_secs(STALL_SECS) {
                stalled = Some(piece);
            }
        }
        missing_since = still_missing;

        match stalled {
            Some(piece) => {
                if fetch_and_store(&src, &mut health, piece, now_ms())
                    .await
                    .is_err()
                {
                    // The piece's stall timer restarts, so the next try is one window away.
                    missing_since.insert(piece, Instant::now());
                    tokio::time::sleep(Duration::from_secs(RETRY_SECS)).await;
                } else {
                    missing_since.remove(&piece);
                }
            }
            None => tokio::time::sleep(Duration::from_secs(POLL_SECS)).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(total: u64, piece_len: u64, files: &[(u64, u64)]) -> Layout {
        Layout {
            piece_len,
            total,
            hashes: Vec::new(),
            files: Vec::new(),
            bounds: files.to_vec(),
            single_file: false,
        }
    }

    #[test]
    fn piece_is_wanted_when_an_overlapping_file_has_a_priority() {
        // Two files: [0, 100) and [100, 250); pieces of 100 bytes.
        let l = layout(250, 100, &[(0, 100), (100, 150)]);
        assert!(piece_wanted(&l, 0, &[1, 0]));
        assert!(!piece_wanted(&l, 0, &[0, 1]));
        // Piece 1 lies in the second file only.
        assert!(piece_wanted(&l, 1, &[0, 1]));
        assert!(!piece_wanted(&l, 1, &[1, 0]));
        assert!(!piece_wanted(&l, 2, &[1, 0]));
    }

    #[test]
    fn missing_lists_pieces_without_a_have_flag() {
        let haves = [true, false, true, false];
        let got: Vec<u64> = missing(&haves).collect();
        assert_eq!(got, vec![1, 3]);
    }

    #[test]
    fn redacted_urls_drop_credentials_and_query() {
        let url =
            Url::parse("https://user:secret@mirror.example/dir/x.iso?token=abc#frag").expect("url");
        assert_eq!(redacted(&url), "https://mirror.example/dir/x.iso");
    }
}
