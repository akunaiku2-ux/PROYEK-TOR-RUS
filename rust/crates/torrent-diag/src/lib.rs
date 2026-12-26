//! Redacted logging (Master Prompt BAB 12.2).
//!
//! Every line passes through [`redact_sensitive`] before it is stored in [`RingLogger`], so a
//! credential, a session token or a private passkey never reaches the buffer or a log file.
//! Proxy probes (BAB 12.1) live in [`net_probe`].

pub mod net_probe;
pub mod rolling;

pub use rolling::RollingLog;

use std::collections::VecDeque;
use std::net::Ipv6Addr;
use std::sync::LazyLock;

use regex::{Captures, Regex};

/// Lines kept in the in-memory ring buffer by default (BAB 12.2).
pub const DEFAULT_LOG_CAPACITY: usize = 2000;

const URL_CREDENTIALS_RE: &str = r"://[^/\s:@]+:[^/\s@]+@";
const SENSITIVE_HEADERS_RE: &str =
    r"(?i)\b((?:proxy-)?authorization|(?:set-)?cookie)\s*:\s*[^\r\n]+";
const LOOPBACK_TOKEN_RE: &str = r"127\.0\.0\.1:\d+/[0-9a-f]{32}/";
const QUERY_SECRET_RE: &str = r"([?&](?:passkey|token|auth|secret|key|sig|pid)=)[^&\s]+";
const IPV4_RE: &str = r"\b(\d{1,3})\.(\d{1,3})\.\d{1,3}\.\d{1,3}\b";
// Candidates only. Each one is confirmed by parsing it as an IPv6 address.
const IPV6_CANDIDATE_RE: &str = r"[0-9A-Fa-f:]{2,39}";

fn compile(pattern: &str) -> Regex {
    Regex::new(pattern).expect("static redaction pattern is valid")
}

static URL_CREDENTIALS: LazyLock<Regex> = LazyLock::new(|| compile(URL_CREDENTIALS_RE));
static SENSITIVE_HEADERS: LazyLock<Regex> = LazyLock::new(|| compile(SENSITIVE_HEADERS_RE));
static LOOPBACK_TOKEN: LazyLock<Regex> = LazyLock::new(|| compile(LOOPBACK_TOKEN_RE));
static QUERY_SECRET: LazyLock<Regex> = LazyLock::new(|| compile(QUERY_SECRET_RE));
static IPV4: LazyLock<Regex> = LazyLock::new(|| compile(IPV4_RE));
static IPV6_CANDIDATE: LazyLock<Regex> = LazyLock::new(|| compile(IPV6_CANDIDATE_RE));

/// Removes secrets from one log line.
///
/// Always applied: URL credentials, `Authorization`/`Cookie` style headers, the loopback stream
/// token, and private tracker query parameters. With `mask_peer_ips` (default on in the product,
/// BAB 12.2) IPv4 addresses keep only their first two octets, and IPv6 addresses keep only their
/// first two groups. Loopback addresses are kept.
pub fn redact_sensitive(line: &str, mask_peer_ips: bool) -> String {
    let mut out = URL_CREDENTIALS
        .replace_all(line, "://[REDACTED]:[REDACTED]@")
        .into_owned();
    out = SENSITIVE_HEADERS
        .replace_all(&out, "${1}: [REDACTED]")
        .into_owned();
    out = LOOPBACK_TOKEN
        .replace_all(&out, "127.0.0.1:<port>/[TOKEN]/")
        .into_owned();
    out = QUERY_SECRET
        .replace_all(&out, "${1}[REDACTED]")
        .into_owned();
    if mask_peer_ips {
        out = IPV4.replace_all(&out, mask_ipv4).into_owned();
        out = IPV6_CANDIDATE.replace_all(&out, mask_ipv6).into_owned();
    }
    out
}

fn mask_ipv4(caps: &Captures<'_>) -> String {
    let first = &caps[1];
    let second = &caps[2];
    if first == "127" {
        return caps[0].to_owned();
    }
    format!("{first}.{second}.*.*")
}

/// Keeps the first two groups of a real IPv6 address. Times such as `12:30:45` and the loopback
/// address are not addresses to mask, so they are returned unchanged.
fn mask_ipv6(caps: &Captures<'_>) -> String {
    let text = &caps[0];
    if !text.contains(':') {
        return text.to_owned();
    }
    match text.parse::<Ipv6Addr>() {
        Ok(addr) if !addr.is_loopback() => {
            let groups = addr.segments();
            format!("{:x}:{:x}::*", groups[0], groups[1])
        }
        _ => text.to_owned(),
    }
}

/// In-memory ring buffer of redacted log lines. The oldest line is dropped when full.
#[derive(Debug)]
pub struct RingLogger {
    lines: VecDeque<String>,
    capacity: usize,
    mask_peer_ips: bool,
}

impl RingLogger {
    /// A capacity of zero is treated as one.
    pub fn new(capacity: usize, mask_peer_ips: bool) -> Self {
        Self {
            lines: VecDeque::new(),
            capacity: capacity.max(1),
            mask_peer_ips,
        }
    }

    /// Redacts the line first, then stores it.
    pub fn push(&mut self, line: &str) {
        if self.lines.len() == self.capacity {
            self.lines.pop_front();
        }
        let redacted = redact_sensitive(line, self.mask_peer_ips);
        self.lines.push_back(redacted);
    }

    /// The newest `limit` lines, oldest first.
    pub fn recent(&self, limit: usize) -> Vec<String> {
        let skip = self.lines.len().saturating_sub(limit);
        self.lines.iter().skip(skip).cloned().collect()
    }

    pub fn clear(&mut self) {
        self.lines.clear();
    }

    /// Whether peer addresses are masked for lines stored from now on.
    pub fn mask_peer_ips(&self) -> bool {
        self.mask_peer_ips
    }

    /// Changes whether IPv4 peer addresses are masked for lines stored from now on.
    pub fn set_mask_peer_ips(&mut self, on: bool) {
        self.mask_peer_ips = on;
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipv6_peer_addresses_keep_two_groups() {
        let out = redact_sensitive("peer 2001:db8:1:2::5 ok", true);
        assert_eq!(out, "peer 2001:db8::* ok");
        let bracketed = redact_sensitive("tracker [2001:db8:aa::7]:6969", true);
        assert_eq!(bracketed, "tracker [2001:db8::*]:6969");
    }

    #[test]
    fn times_and_loopback_are_not_masked_as_ipv6() {
        assert_eq!(redact_sensitive("at 12:30:45 ok", true), "at 12:30:45 ok");
        assert_eq!(redact_sensitive("bind [::1]:6881", true), "bind [::1]:6881");
    }

    #[test]
    fn ipv6_is_kept_when_masking_is_off() {
        let line = "peer 2001:db8:1:2::5";
        assert_eq!(redact_sensitive(line, false), line);
    }

    #[test]
    fn url_credentials_are_removed() {
        let line = "fetch http://user:hunter2@tracker.example/a";
        let out = redact_sensitive(line, false);
        assert_eq!(out, "fetch http://[REDACTED]:[REDACTED]@tracker.example/a");
    }

    #[test]
    fn sensitive_headers_keep_their_name_only() {
        let cookie = redact_sensitive("Cookie: sid=abc; x=1", false);
        assert_eq!(cookie, "Cookie: [REDACTED]");
        let auth = redact_sensitive("authorization: Bearer tok", false);
        assert_eq!(auth, "authorization: [REDACTED]");
        let proxy = redact_sensitive("Proxy-Authorization: Basic zz", false);
        assert_eq!(proxy, "Proxy-Authorization: [REDACTED]");
    }

    #[test]
    fn loopback_stream_token_is_replaced() {
        let line = "stream http://127.0.0.1:53821/0123456789abcdef0123456789abcdef/movie.mkv";
        let out = redact_sensitive(line, false);
        assert_eq!(out, "stream http://127.0.0.1:<port>/[TOKEN]/movie.mkv");
    }

    #[test]
    fn private_query_parameters_are_removed() {
        let line = "GET https://t.example/announce?passkey=abc123&x=1";
        let out = redact_sensitive(line, false);
        assert_eq!(out, "GET https://t.example/announce?passkey=[REDACTED]&x=1");
    }

    #[test]
    fn peer_ipv4_is_masked_only_when_enabled() {
        let line = "peer 203.0.113.9:6881 via 127.0.0.1:1";
        assert_eq!(redact_sensitive(line, false), line);
        let out = redact_sensitive(line, true);
        assert_eq!(out, "peer 203.0.*.*:6881 via 127.0.0.1:1");
    }

    #[test]
    fn ring_drops_oldest_and_stores_only_redacted_lines() {
        let mut log = RingLogger::new(2, false);
        log.push("one");
        log.push("two");
        log.push("Cookie: secret-value");
        assert_eq!(log.len(), 2);
        assert!(!log.is_empty());
        let lines = log.recent(10);
        assert_eq!(
            lines,
            vec!["two".to_owned(), "Cookie: [REDACTED]".to_owned()]
        );
        assert_eq!(log.recent(1), vec!["Cookie: [REDACTED]".to_owned()]);
        log.clear();
        assert!(log.is_empty());
    }

    #[test]
    fn default_capacity_matches_the_spec() {
        assert_eq!(DEFAULT_LOG_CAPACITY, 2000);
    }
}
