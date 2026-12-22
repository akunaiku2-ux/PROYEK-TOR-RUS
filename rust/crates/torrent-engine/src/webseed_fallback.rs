//! Fallback web seed fetcher (ADR-0006 rule 2, BAB 8.4).
//!
//! A piece that the swarm has not delivered for [`STALL_SECS`] is fetched from the web seeds with
//! `torrent_webseed::fetch_piece`. That path runs the SSRF guard, pins the addresses it checked,
//! and verifies SHA-1. Only then are the bytes given to the engine with
//! `TorrentStateLive::store_verified_piece`. The engine refuses a piece that is complete or in
//! flight, so a peer that delivers the piece first wins and the fallback does nothing harmful.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use librqbit::api::TorrentIdOrHash;
use librqbit::{Api, ManagedTorrent, Session};
use torrent_http::Proxy;
use torrent_webseed::sources::piece_spans;
use torrent_webseed::{PieceJob, TorrentFile, fetch_piece};
use url::Url;

/// A wanted piece missing this long is considered stalled.
pub const STALL_SECS: u64 = 60;
/// How often the fetcher looks at the piece map.
pub const POLL_SECS: u64 = 10;
/// Pause after a failed fetch before the next attempt.
pub const RETRY_SECS: u64 = 30;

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

/// Read the layout from a torrent whose metadata is resolved.
pub fn read_layout(handle: &ManagedTorrent) -> Result<Layout, String> {
    handle
        .with_metadata(|m| {
            let info = m.info.info();
            let raw: &[u8] = info.pieces.as_ref();
            let hashes = raw
                .chunks_exact(20)
                .map(|c| {
                    let mut a = [0u8; 20];
                    a.copy_from_slice(c);
                    a
                })
                .collect();
            let mut files = Vec::with_capacity(m.file_infos.len());
            let mut bounds = Vec::with_capacity(m.file_infos.len());
            for fi in &m.file_infos {
                let components = fi
                    .relative_filename
                    .iter()
                    .map(|c| c.to_string_lossy().into_owned())
                    .collect();
                files.push(TorrentFile {
                    offset: fi.offset_in_torrent,
                    len: fi.len,
                    components,
                });
                bounds.push((fi.offset_in_torrent, fi.len));
            }
            Layout {
                piece_len: u64::from(info.piece_length),
                total: m.info.lengths().total_length(),
                hashes,
                files,
                bounds,
                single_file: info.length.is_some(),
            }
        })
        .map_err(|e| e.to_string())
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

/// Fetch piece `index` from the first web seed that answers, and store it in the engine.
async fn fetch_and_store(
    handle: &ManagedTorrent,
    layout: &Layout,
    bases: &[Url],
    proxy: &Option<Proxy>,
    index: u64,
) -> Result<(), String> {
    let expected = *layout
        .hashes
        .get(index as usize)
        .ok_or_else(|| format!("piece {index} has no hash"))?;
    let mut last_error = String::from("no web seed");
    for base in bases {
        let job = PieceJob {
            base,
            single_file: layout.single_file,
            files: &layout.files,
            total: layout.total,
            piece_index: index,
            piece_len: layout.piece_len,
            expected_sha1: expected,
            proxy: proxy.clone(),
        };
        match fetch_piece(&job).await {
            Ok(bytes) => {
                let live = handle
                    .live()
                    .ok_or_else(|| "torrent is not running".to_owned())?;
                let index = u32::try_from(index).map_err(|e| e.to_string())?;
                return live
                    .store_verified_piece(index, &bytes)
                    .await
                    .map_err(|e| e.to_string());
            }
            Err(e) => last_error = format!("{base}: {e}"),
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
) {
    if handle.wait_until_initialized().await.is_err() {
        return;
    }
    let layout = match read_layout(&handle) {
        Ok(layout) => layout,
        Err(_) => return,
    };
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
        let priorities = handle.file_priorities();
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
                if fetch_and_store(&handle, &layout, &bases, &proxy, piece)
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
}
