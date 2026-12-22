//! BEP 19 web seeds and the anti-SSRF guard (BAB 8).
//!
//! * [`ssrf_guard`]: refuses non-public addresses and re-checks every redirect hop.
//! * [`sources`]: BEP 19 URL building (single- and multi-file) and piece-to-file spans.
//! * [`cooldown`]: per-source failure tracking with 60 s / 300 s / 1800 s cooldowns.
//!
//! * [`fetch`]: fetch one piece from its file slices through the guard, then check its SHA-1.

pub mod cooldown;
pub mod fetch;
pub mod error;
pub mod sources;
pub mod ssrf_guard;

pub use error::WebSeedError;
pub use fetch::{PieceJob, TorrentFile, fetch_piece};
