//! Ledger integration (BAB 7.3): checkpoints, flush before pause, startup verification.
//!
//! All byte counts come from the engine's verified-piece progress (CORE-HC-13), never from file
//! sizes on disk.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use thiserror::Error;
use torrent_db::repo;
use torrent_db::{Db, DbError};

use crate::adapter::{Engine, EngineError, Progress};
use crate::ledger_guard::{CHECKPOINT_INTERVAL, StartupAction, startup_decision};

#[derive(Debug, Error)]
pub enum JournalError {
    #[error(transparent)]
    Engine(#[from] EngineError),
    #[error(transparent)]
    Db(#[from] DbError),
}

pub type Result<T> = std::result::Result<T, JournalError>;

/// Current wall-clock time in milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// Write the engine's verified byte count for one torrent to the ledger.
pub fn checkpoint(engine: &Engine, db: &Db, torrent_id: &str, hash: &str) -> Result<Progress> {
    let p = engine.progress(hash)?;
    repo::set_verified_progress(db, torrent_id, saturating_i64(p.progress_bytes))?;
    Ok(p)
}

/// Flush before pause (bug #735): checkpoint, pause, then checkpoint again so the final value
/// reflects what was verified before the engine stopped. Marks the ledger row `paused`.
pub async fn pause_with_flush(
    engine: &Engine,
    db: &Db,
    torrent_id: &str,
    hash: &str,
) -> Result<Progress> {
    checkpoint(engine, db, torrent_id, hash)?;
    engine.pause(hash).await?;
    let last = checkpoint(engine, db, torrent_id, hash)?;
    repo::set_state(db, torrent_id, "paused", now_ms())?;
    Ok(last)
}

/// Periodic checkpoint (bug #735): every [`CHECKPOINT_INTERVAL`] until `stop` flips to `true`.
/// Returns the number of checkpoints that failed. Failures are counted, not hidden, and the loop
/// keeps running so one transient database error does not end the checkpointing.
pub async fn checkpoint_loop(
    engine: Arc<Engine>,
    db: Arc<Db>,
    torrent_id: String,
    hash: String,
    mut stop: tokio::sync::watch::Receiver<bool>,
) -> u32 {
    let mut failures = 0u32;
    let mut ticker = tokio::time::interval(CHECKPOINT_INTERVAL);
    loop {
        tokio::select! {
            _ = ticker.tick() => {
                if checkpoint(&engine, &db, &torrent_id, &hash).is_err() {
                    failures += 1;
                }
            }
            _ = stop.changed() => break,
        }
    }
    failures
}

/// Decide what startup must do, by comparing the ledger with the engine's restored progress.
///
/// Call this only after the engine has finished its initial check of the restored data, because
/// a torrent that is still initializing reports zero progress.
pub fn startup_action(
    db: &Db,
    hash: &str,
    engine_progress_bytes: u64,
    piece_length_bytes: u64,
) -> Result<Option<StartupAction>> {
    let Some(row) = repo::get_torrent_by_hash(db, hash)? else {
        return Ok(None);
    };
    let piece_len = piece_length_bytes.max(1);
    let ledger_pieces = saturating_u64(row.verified_bytes) / piece_len;
    let engine_pieces = engine_progress_bytes / piece_len;
    Ok(Some(startup_decision(
        usize::try_from(ledger_pieces).unwrap_or(usize::MAX),
        usize::try_from(engine_pieces).unwrap_or(usize::MAX),
        row.needs_recheck,
    )))
}

fn saturating_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

fn saturating_u64(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}
