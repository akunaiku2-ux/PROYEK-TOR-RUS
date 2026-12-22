//! Per-source health: cooldowns after repeated failure (BAB 8.4).

/// Cooldown lengths in seconds, escalating with each cooldown.
pub const COOLDOWN_SECS: [u64; 3] = [60, 300, 1800];
/// Consecutive soft failures (timeouts, 5xx) before a cooldown starts.
pub const SOFT_FAILURES_BEFORE_COOLDOWN: u32 = 3;

/// Health of one web seed source.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Health {
    consecutive_failures: u32,
    cooldown_level: usize,
    until_ms: u64,
}

impl Health {
    /// Whether the source may be used at `now_ms`.
    pub fn is_available(&self, now_ms: u64) -> bool {
        now_ms >= self.until_ms
    }

    /// Failures in a row since the last success or cooldown.
    pub fn consecutive_failures(&self) -> u32 {
        self.consecutive_failures
    }

    /// Time (Unix ms) when the current cooldown ends. `0` if none is active.
    pub fn until_ms(&self) -> u64 {
        self.until_ms
    }

    /// Record a failed request. `hard` marks `404`, `410` or `403`: those start a cooldown at
    /// once. Returns the new cooldown end when one started.
    pub fn record_failure(&mut self, now_ms: u64, hard: bool) -> Option<u64> {
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        if !hard && self.consecutive_failures < SOFT_FAILURES_BEFORE_COOLDOWN {
            return None;
        }
        let last = COOLDOWN_SECS.len() - 1;
        let secs = COOLDOWN_SECS[self.cooldown_level.min(last)];
        self.cooldown_level = (self.cooldown_level + 1).min(last);
        self.consecutive_failures = 0;
        self.until_ms = now_ms.saturating_add(secs.saturating_mul(1000));
        Some(self.until_ms)
    }

    /// A successful request clears the failure streak and the escalation.
    pub fn record_success(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_soft_failures_start_a_60s_cooldown() {
        let mut h = Health::default();
        assert_eq!(h.record_failure(0, false), None);
        assert_eq!(h.record_failure(0, false), None);
        assert_eq!(h.record_failure(1_000, false), Some(61_000));
        assert!(!h.is_available(60_999));
        assert!(h.is_available(61_000));
    }

    #[test]
    fn hard_failure_cools_down_at_once_and_escalates() {
        let mut h = Health::default();
        assert_eq!(h.record_failure(0, true), Some(60_000));
        assert_eq!(h.record_failure(60_000, true), Some(360_000));
        assert_eq!(h.record_failure(360_000, true), Some(2_160_000));
        // The last level is the ceiling.
        assert_eq!(h.record_failure(2_160_000, true), Some(3_960_000));
    }

    #[test]
    fn success_resets_escalation() {
        let mut h = Health::default();
        h.record_failure(0, true);
        h.record_success();
        assert_eq!(h, Health::default());
        assert_eq!(h.record_failure(0, true), Some(60_000));
    }
}
