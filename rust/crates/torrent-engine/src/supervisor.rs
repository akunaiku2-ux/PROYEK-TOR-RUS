//! Background loops that keep the ledger and the engine in step (BAB 7.3).
//!
//! Each loop runs until its stop channel fires. Every loop uses the same engine, so no two loops
//! hold different views of one torrent.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::watch;
use torrent_db::Db;

use crate::adapter::Engine;
use crate::events::{EngineEvent, RecoveryReason, SeedStopReason};
use crate::journal;
use crate::ledger_guard::{
    CHECKPOINT_INTERVAL, RecoveryBudget, StallTracker, WATCHDOG_INTERVAL, WATCHDOG_WINDOW,
    WatchdogSample, watchdog_step,
};
use crate::policy::{ShareLimits, seeding_stop_reason};

/// How often a finished torrent is checked against its share limits.
pub const SEEDING_CHECK_INTERVAL: Duration = Duration::from_secs(10);

/// Checkpoint every [`CHECKPOINT_INTERVAL`] until `stop` becomes `true`. Returns the number of
/// failed checkpoints. A failure is counted and the loop keeps running, so one transient database
/// error does not end checkpointing.
pub async fn checkpoint_loop(
    engine: Arc<Engine>,
    db: Arc<Db>,
    hash: String,
    mut stop: watch::Receiver<bool>,
) -> u32 {
    let mut failures = 0u32;
    let mut ticker = tokio::time::interval(CHECKPOINT_INTERVAL);
    loop {
        tokio::select! {
            _ = ticker.tick() => {
                if journal::checkpoint(&engine, &db, &hash).is_err() {
                    failures += 1;
                }
            }
            _ = stop.changed() => break,
        }
    }
    failures
}

/// Stuck-piece watchdog (bug #773). Runs for [`WATCHDOG_WINDOW`] after a resume. When a near-done
/// torrent with live peers stops gaining bytes, it restarts the torrent lightly and emits
/// [`EngineEvent::PieceRecoveryTriggered`]. Recoveries are capped per hour by [`RecoveryBudget`].
/// `hint` is the in-flight piece list recorded at the last pause.
pub async fn stuck_piece_watchdog(
    engine: Arc<Engine>,
    hash: String,
    hint: Vec<usize>,
    mut stop: watch::Receiver<bool>,
) {
    let started = Instant::now();
    let mut tracker = StallTracker::default();
    let mut budget = RecoveryBudget::default();
    let mut ticker = tokio::time::interval(WATCHDOG_INTERVAL);
    loop {
        tokio::select! {
            _ = ticker.tick() => {}
            _ = stop.changed() => break,
        }
        let since = started.elapsed();
        if since > WATCHDOG_WINDOW {
            break;
        }
        let (Ok(p), Ok(have)) = (engine.progress(&hash), engine.have_pieces(&hash)) else {
            break;
        };
        let remaining = have.iter().filter(|h| !**h).count() as u64;
        let hinted_missing = hint.iter().any(|&i| have.get(i) == Some(&false));
        let (gained, stalled) = tracker.observe(since, p.progress_bytes);
        let sample = WatchdogSample {
            since_unpause: since,
            remaining_pieces: remaining,
            connected_unchoked_peers: p.live_peers,
            verified_bytes_delta: gained,
            since_last_progress: stalled,
            hinted_piece_still_missing: hinted_missing,
        };
        if let Some(reason) = watchdog_step(&mut budget, journal::now_ms() as u64, sample) {
            // The recovery is a light restart; if it fails the next sample sees the same stall.
            let _ = engine.restart_light(&hash).await;
            engine.emit(EngineEvent::PieceRecoveryTriggered {
                hash: hash.clone(),
                reason,
            });
            tracker = StallTracker::default();
        }
    }
}

/// Seeding monitor: once a torrent is finished, pause it when it has reached a share limit or
/// when it is marked `no_seed`. Returns the reason it stopped, or `None` when stopped by `stop`.
pub async fn seeding_monitor(
    engine: Arc<Engine>,
    hash: String,
    limits: ShareLimits,
    no_seed: bool,
    mut stop: watch::Receiver<bool>,
) -> Option<SeedStopReason> {
    let mut ticker = tokio::time::interval(SEEDING_CHECK_INTERVAL);
    let mut seeding_since: Option<Instant> = None;
    loop {
        tokio::select! {
            _ = ticker.tick() => {}
            _ = stop.changed() => return None,
        }
        let Ok(p) = engine.progress(&hash) else {
            return None;
        };
        if p.finished && seeding_since.is_none() {
            seeding_since = Some(Instant::now());
        }
        let seeding_secs = seeding_since.map_or(0, |t| t.elapsed().as_secs() as i64);
        if let Some(reason) = seeding_stop_reason(
            p.finished,
            no_seed,
            limits,
            p.uploaded_bytes,
            p.total_bytes,
            seeding_secs,
        ) {
            let _ = engine.pause(&hash).await;
            engine.emit(EngineEvent::SeedingStopped {
                hash: hash.clone(),
                reason,
            });
            return Some(reason);
        }
    }
}

/// Map a recovery reason to its stable name for logs and the ledger.
pub fn recovery_reason_name(reason: RecoveryReason) -> &'static str {
    match reason {
        RecoveryReason::StuckNearDone => "stuck_near_done",
    }
}
