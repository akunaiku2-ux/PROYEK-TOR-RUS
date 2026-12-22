//! Ledger integration (BAB 7.3): piece-level checkpoints, flush before pause, startup
//! reconciliation, and the in-flight hint used by the stuck-piece watchdog (bug #773).
//!
//! Byte and piece counts come from the engine's verified pieces (CORE-HC-13), never from file
//! sizes on disk.

use std::time::{SystemTime, UNIX_EPOCH};

use thiserror::Error;
use torrent_db::repo::{self, JournalRow, TorrentRow};
use torrent_db::{Db, DbError};

use crate::adapter::{Engine, EngineError, Progress};
use crate::ledger_guard::{StartupAction, startup_decision};

/// At most this many lowest-index missing pieces are recorded as the in-flight hint at pause.
pub const IN_FLIGHT_HINT_MAX: usize = 4;

#[derive(Debug, Error)]
pub enum JournalError {
    #[error(transparent)]
    Engine(#[from] EngineError),
    #[error(transparent)]
    Db(#[from] DbError),
    #[error("torrent {0} is not in the ledger")]
    UnknownTorrent(String),
}

pub type Result<T> = std::result::Result<T, JournalError>;

/// Current wall-clock time in milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// Pack one flag per piece into bytes, MSB first (the ledger's `verified_bitmask` format).
pub fn pack_bits(bits: &[bool]) -> Vec<u8> {
    let mut out = vec![0u8; bits.len().div_ceil(8)];
    for (i, &b) in bits.iter().enumerate() {
        if b {
            out[i / 8] |= 0x80 >> (i % 8);
        }
    }
    out
}

/// Unpack `count` flags from an MSB-first bitmask. Missing bytes read as unset.
pub fn unpack_bits(bytes: &[u8], count: usize) -> Vec<bool> {
    (0..count)
        .map(|i| bytes.get(i / 8).is_some_and(|b| b & (0x80 >> (i % 8)) != 0))
        .collect()
}

/// Encode piece indices as little-endian `u32` values.
pub fn encode_hint(indices: &[usize]) -> Vec<u8> {
    indices
        .iter()
        .flat_map(|&i| u32::try_from(i).unwrap_or(u32::MAX).to_le_bytes())
        .collect()
}

/// Decode a hint written by [`encode_hint`]. A trailing partial value is ignored.
pub fn decode_hint(blob: &[u8]) -> Vec<usize> {
    blob.as_chunks::<4>()
        .0
        .iter()
        .map(|c| u32::from_le_bytes(*c) as usize)
        .collect()
}

fn row_for(db: &Db, hash: &str) -> Result<TorrentRow> {
    repo::get_torrent_by_hash(db, hash)?
        .ok_or_else(|| JournalError::UnknownTorrent(hash.to_owned()))
}

fn saturating_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

/// Write the engine's piece bitmask, byte total and optional in-flight hint for one torrent.
fn checkpoint_with(
    engine: &Engine,
    db: &Db,
    row: &TorrentRow,
    hint: Option<&[usize]>,
) -> Result<Progress> {
    let p = engine.progress(&row.info_hash_hex)?;
    let have = engine.have_pieces(&row.info_hash_hex)?;
    let last_completed_idx = have.iter().rposition(|h| *h).map(|i| i as i64);
    repo::upsert_journal(
        db,
        &row.id,
        &JournalRow {
            piece_count: have.len() as i64,
            piece_length_bytes: row.piece_length_bytes,
            verified_bitmask: pack_bits(&have),
            last_completed_idx,
            in_flight_hint: hint.map(encode_hint),
            dirty_since_flush: false,
            last_flushed_at_ms: now_ms(),
        },
    )?;
    repo::set_verified_progress(db, &row.id, saturating_i64(p.progress_bytes))?;
    Ok(p)
}

/// Checkpoint one torrent by info hash.
pub fn checkpoint(engine: &Engine, db: &Db, hash: &str) -> Result<Progress> {
    let row = row_for(db, hash)?;
    checkpoint_with(engine, db, &row, None)
}

/// Flush before pause (bug #735): checkpoint, record the in-flight hint (bug #773), pause, then
/// checkpoint again so the final value reflects what was verified before the engine stopped.
/// Marks the ledger row `paused`.
pub async fn pause_with_flush(engine: &Engine, db: &Db, hash: &str) -> Result<Progress> {
    let row = row_for(db, hash)?;
    checkpoint_with(engine, db, &row, None)?;
    let have = engine.have_pieces(hash)?;
    let hint: Vec<usize> = have
        .iter()
        .enumerate()
        .filter(|(_, h)| !**h)
        .map(|(i, _)| i)
        .take(IN_FLIGHT_HINT_MAX)
        .collect();
    engine.pause(hash).await?;
    let last = checkpoint_with(engine, db, &row, Some(&hint))?;
    repo::set_state(db, &row.id, "paused", now_ms())?;
    Ok(last)
}

/// The in-flight hint recorded at the last pause (empty when none).
pub fn in_flight_hint(db: &Db, hash: &str) -> Result<Vec<usize>> {
    let row = row_for(db, hash)?;
    Ok(repo::get_journal(db, &row.id)?
        .and_then(|j| j.in_flight_hint)
        .map(|blob| decode_hint(&blob))
        .unwrap_or_default())
}

/// Reconcile the ledger with what the engine restored (bug #735).
///
/// `engine_have` must come from a torrent that has finished its initial check: the engine verifies
/// every restored piece before it reports progress, so its bitmask is the authority. The ledger
/// count is compared with it. A ledger that claims more pieces than the engine yields
/// `VerifyCachedPieces`. Afterwards the journal is overwritten with the engine's bitmask and
/// `needs_recheck` is cleared.
pub fn reconcile_startup(db: &Db, hash: &str, engine_have: &[bool]) -> Result<StartupAction> {
    let row = row_for(db, hash)?;
    let ledger_count = repo::get_journal(db, &row.id)?
        .map(|j| {
            unpack_bits(&j.verified_bitmask, engine_have.len())
                .iter()
                .filter(|b| **b)
                .count()
        })
        .unwrap_or(0);
    let engine_count = engine_have.iter().filter(|b| **b).count();
    let decision = startup_decision(ledger_count, engine_count, row.needs_recheck);
    repo::upsert_journal(
        db,
        &row.id,
        &JournalRow {
            piece_count: engine_have.len() as i64,
            piece_length_bytes: row.piece_length_bytes,
            verified_bitmask: pack_bits(engine_have),
            last_completed_idx: engine_have.iter().rposition(|h| *h).map(|i| i as i64),
            in_flight_hint: None,
            dirty_since_flush: false,
            last_flushed_at_ms: now_ms(),
        },
    )?;
    repo::set_needs_recheck(db, &row.id, false)?;
    Ok(decision)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitmask_round_trip_is_msb_first() {
        let bits = [true, false, false, false, false, false, false, true, true];
        let packed = pack_bits(&bits);
        assert_eq!(packed, vec![0b1000_0001, 0b1000_0000]);
        assert_eq!(unpack_bits(&packed, bits.len()), bits.to_vec());
    }

    #[test]
    fn unpack_treats_missing_bytes_as_unset() {
        assert_eq!(unpack_bits(&[], 3), vec![false, false, false]);
    }

    #[test]
    fn hint_round_trip() {
        let hint = vec![0usize, 7, 300_000];
        assert_eq!(decode_hint(&encode_hint(&hint)), hint);
        assert_eq!(decode_hint(&[1, 2]), Vec::<usize>::new());
    }
}
