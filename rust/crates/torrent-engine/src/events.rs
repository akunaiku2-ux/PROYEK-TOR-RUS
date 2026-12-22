//! Events emitted by the supervision loops (BAB 7.2 and 7.3).

/// Why the stuck-piece watchdog acted (bug #773).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryReason {
    /// A near-finished torrent stopped gaining bytes while peers were connected.
    StuckNearDone,
}

/// Why a seeding torrent was paused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeedStopReason {
    NoSeed,
    RatioLimit,
    SeedTimeLimit,
}

/// Engine events, delivered over a broadcast channel by [`crate::adapter::Engine::events`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineEvent {
    PieceRecoveryTriggered {
        hash: String,
        reason: RecoveryReason,
    },
    SeedingStopped {
        hash: String,
        reason: SeedStopReason,
    },
}
