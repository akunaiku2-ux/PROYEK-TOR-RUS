//! BEP 19 web seeds and the anti-SSRF guard (BAB 8).
//!
//! * [`ssrf_guard`]: refuses non-public addresses and re-checks every redirect hop.
//! * [`sources`]: BEP 19 URL building (single- and multi-file) and piece-to-file spans.
//! * [`cooldown`]: per-source failure tracking with 60 s / 300 s / 1800 s cooldowns.
//!
//! * [`fetch`]: fetch one piece from its file slices through the guard, then check its SHA-1.

pub mod cooldown;
pub mod error;
pub mod feed;
pub mod fetch;
pub mod layout;
pub mod metainfo;
pub mod sources;
pub mod ssrf_guard;

pub use error::WebSeedError;
#[cfg(feature = "loopback-test")]
pub use fetch::fetch_piece_loopback;
pub use fetch::{PieceJob, TorrentFile, fetch_piece};
pub use layout::Layout;
#[cfg(feature = "loopback-test")]
pub use metainfo::fetch_torrent_file_loopback;
pub use metainfo::{MAX_TORRENT_BYTES, fetch_torrent_file};
