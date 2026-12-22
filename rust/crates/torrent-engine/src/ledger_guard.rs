//! Ledger guard: decision logic for the mitigations of librqbit bugs #735 and #773 (BAB 7.3).
//!
//! The functions here are pure: they take numbers and timestamps and return decisions. The
//! adapter performs the I/O (reading rqbit state, writing the journal, calling pause/recheck).

use std::time::Duration;

/// Interval of the background checkpoint loop (bug #735).
pub const CHECKPOINT_INTERVAL: Duration = Duration::from_secs(10);
/// Watchdog cadence after unpause (bug #773).
pub const WATCHDOG_INTERVAL: Duration = Duration::from_secs(15);
/// The watchdog only runs during this window after unpause.
pub const WATCHDOG_WINDOW: Duration = Duration::from_secs(90);
/// No byte progress for this long while close to done means the piece is stuck.
pub const STUCK_AFTER: Duration = Duration::from_secs(45);
/// A torrent may get at most this many automatic recoveries per hour.
pub const MAX_RECOVERIES_PER_HOUR: u32 = 2;

/// What startup must do after comparing the ledger with rqbit's restored state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupAction {
    /// Ledger and engine agree and no recheck was flagged.
    Trust,
    /// Ledger has more verified pieces than the engine restored, or the ledger was flagged.
    /// Run a targeted verification before downloading (UI badge: "Verifying cached pieces...").
    VerifyCachedPieces,
}

/// Compare the ledger count with the engine's restored completed count.
pub fn startup_decision(
    ledger_verified: usize,
    engine_verified: usize,
    needs_recheck: bool,
) -> StartupAction {
    if needs_recheck || ledger_verified > engine_verified {
        StartupAction::VerifyCachedPieces
    } else {
        StartupAction::Trust
    }
}

/// Whether the checkpoint loop should write the journal now.
/// Writes only when something changed since the last flush (`dirty_since_flush`).
pub fn should_checkpoint(dirty_since_flush: bool) -> bool {
    dirty_since_flush
}

/// Progress as a ratio, computed from verified pieces only (CORE-HC-13).
/// Never derived from file sizes on disk, so sparse files cannot inflate it.
///
/// `selected_piece_count` is the number of pieces that belong to selected files.
pub fn progress_ratio(verified_selected_pieces: u64, selected_piece_count: u64) -> f64 {
    if selected_piece_count == 0 {
        return 0.0;
    }
    (verified_selected_pieces.min(selected_piece_count) as f64) / (selected_piece_count as f64)
}

/// Snapshot of what the stuck-piece watchdog observes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WatchdogSample {
    pub since_unpause: Duration,
    pub remaining_pieces: u64,
    pub connected_unchoked_peers: u32,
    pub verified_bytes_delta: u64,
    /// Time since `verified_bytes` last grew.
    pub since_last_progress: Duration,
    /// True if any piece in the in-flight hint is still missing.
    pub hinted_piece_still_missing: bool,
}

/// Whether to trigger a light restart/recheck (bug #773).
pub fn watchdog_should_recover(s: WatchdogSample) -> bool {
    if s.since_unpause > WATCHDOG_WINDOW {
        return false;
    }
    if s.remaining_pieces == 0 || s.connected_unchoked_peers == 0 {
        return false;
    }
    if s.verified_bytes_delta > 0 {
        return false;
    }
    let near_done = s.remaining_pieces <= 4 || s.hinted_piece_still_missing;
    near_done && s.since_last_progress >= STUCK_AFTER
}

/// Rate limiter for automatic recoveries: at most [`MAX_RECOVERIES_PER_HOUR`] in any hour.
#[derive(Debug, Default, Clone)]
pub struct RecoveryBudget {
    /// Timestamps (ms) of recent recoveries, oldest first.
    recent_ms: Vec<u64>,
}

impl RecoveryBudget {
    /// Record a recovery at `now_ms` if the budget allows it. Returns `true` when allowed.
    pub fn try_consume(&mut self, now_ms: u64) -> bool {
        let hour = 3_600_000u64;
        self.recent_ms.retain(|t| now_ms.saturating_sub(*t) < hour);
        if (self.recent_ms.len() as u32) >= MAX_RECOVERIES_PER_HOUR {
            return false;
        }
        self.recent_ms.push(now_ms);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_flags_ledger_ahead_of_engine() {
        // Bug #735: pieces flushed to the ledger but lost in the engine's .bitv.
        assert_eq!(
            startup_decision(120, 100, false),
            StartupAction::VerifyCachedPieces
        );
        assert_eq!(startup_decision(100, 100, false), StartupAction::Trust);
        assert_eq!(startup_decision(90, 100, false), StartupAction::Trust);
    }

    #[test]
    fn startup_honours_recheck_flag() {
        assert_eq!(
            startup_decision(0, 0, true),
            StartupAction::VerifyCachedPieces
        );
    }

    #[test]
    fn checkpoint_only_when_dirty() {
        assert!(should_checkpoint(true));
        assert!(!should_checkpoint(false));
    }

    #[test]
    fn progress_never_uses_file_size_and_is_clamped() {
        assert_eq!(progress_ratio(0, 0), 0.0);
        assert_eq!(progress_ratio(5, 10), 0.5);
        assert_eq!(progress_ratio(50, 10), 1.0);
    }

    #[test]
    fn watchdog_triggers_on_stuck_near_done_piece() {
        let s = WatchdogSample {
            since_unpause: Duration::from_secs(60),
            remaining_pieces: 2,
            connected_unchoked_peers: 3,
            verified_bytes_delta: 0,
            since_last_progress: Duration::from_secs(50),
            hinted_piece_still_missing: true,
        };
        assert!(watchdog_should_recover(s));
    }

    #[test]
    fn watchdog_stays_quiet_outside_conditions() {
        let base = WatchdogSample {
            since_unpause: Duration::from_secs(60),
            remaining_pieces: 2,
            connected_unchoked_peers: 3,
            verified_bytes_delta: 0,
            since_last_progress: Duration::from_secs(50),
            hinted_piece_still_missing: false,
        };
        assert!(watchdog_should_recover(base));
        assert!(!watchdog_should_recover(WatchdogSample {
            since_unpause: Duration::from_secs(91),
            ..base
        }));
        assert!(!watchdog_should_recover(WatchdogSample {
            connected_unchoked_peers: 0,
            ..base
        }));
        assert!(!watchdog_should_recover(WatchdogSample {
            remaining_pieces: 5,
            ..base
        }));
        assert!(!watchdog_should_recover(WatchdogSample {
            verified_bytes_delta: 1,
            ..base
        }));
        assert!(!watchdog_should_recover(WatchdogSample {
            since_last_progress: Duration::from_secs(44),
            ..base
        }));
    }

    #[test]
    fn recovery_budget_is_two_per_hour() {
        let mut b = RecoveryBudget::default();
        assert!(b.try_consume(0));
        assert!(b.try_consume(1_000));
        assert!(!b.try_consume(2_000));
        // After an hour the first slot frees up.
        assert!(b.try_consume(3_600_001));
    }
}
