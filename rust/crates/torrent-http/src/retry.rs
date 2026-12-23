//! Retry policy for transient HTTP failures (BAB 9.3).

use std::time::Duration;

/// Retries after the first attempt.
pub const MAX_RETRIES: u32 = 5;

const BACKOFF_SECS: [u64; 5] = [1, 2, 4, 8, 16];

/// Exponential backoff for retry `attempt` (0-based): 1 s, 2 s, 4 s, 8 s, 16 s.
pub fn backoff(attempt: u32) -> Duration {
    let idx = usize::try_from(attempt)
        .unwrap_or(usize::MAX)
        .min(BACKOFF_SECS.len() - 1);
    Duration::from_secs(BACKOFF_SECS[idx])
}

/// Statuses worth retrying: rate limiting and upstream failures.
pub fn is_retryable_status(code: u16) -> bool {
    matches!(code, 429 | 502 | 503 | 504)
}

/// Parse a `Retry-After` value given in seconds.
pub fn retry_after(value: &str) -> Option<Duration> {
    value.trim().parse::<u64>().ok().map(Duration::from_secs)
}

/// The wait before retry `attempt`: the backoff, or `Retry-After` when the server asks for longer.
pub fn delay(attempt: u32, retry_after: Option<Duration>) -> Duration {
    match retry_after {
        Some(hint) => hint.max(backoff(attempt)),
        None => backoff(attempt),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_and_caps() {
        let secs: Vec<u64> = (0..7).map(|a| backoff(a).as_secs()).collect();
        assert_eq!(secs, vec![1, 2, 4, 8, 16, 16, 16]);
    }

    #[test]
    fn only_rate_limit_and_upstream_errors_retry() {
        for code in [429, 502, 503, 504] {
            assert!(is_retryable_status(code));
        }
        for code in [200, 206, 403, 404, 410, 500] {
            assert!(!is_retryable_status(code));
        }
    }

    #[test]
    fn retry_after_is_honoured_when_longer() {
        assert_eq!(retry_after(" 30 "), Some(Duration::from_secs(30)));
        assert_eq!(retry_after("Wed, 21 Oct"), None);
        assert_eq!(
            delay(0, Some(Duration::from_secs(10))),
            Duration::from_secs(10)
        );
        assert_eq!(
            delay(3, Some(Duration::from_secs(1))),
            Duration::from_secs(8)
        );
    }
}
