//! BEP 19 web seeds and the anti-SSRF guard (BAB 8).
//!
//! * [`ssrf_guard`]: refuses non-public addresses and re-checks every redirect hop.
//! * [`sources`]: BEP 19 URL building (single- and multi-file) and piece-to-file spans.
//! * [`cooldown`]: per-source failure tracking with 60 s / 300 s / 1800 s cooldowns.
//!
//! Byte transfer over HTTP(S) for web seeds is not in this crate yet (see the M2 report).

pub mod cooldown;
pub mod error;
pub mod sources;
pub mod ssrf_guard;

pub use error::WebSeedError;
