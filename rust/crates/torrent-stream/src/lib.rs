//! Loopback range server, stream-only cache and subtitle discovery (BAB 10).
//!
//! * [`range`]: RFC 9110 `Range` parsing (pure, CI-tested).
//! * [`token`]: 32-hex CSPRNG tokens, constant-time comparison, Internal and External grants.
//! * [`server`]: the loopback HTTP server bound to `127.0.0.1` only.
//! * [`subtitles`] and [`cache_policy`]: pure decision logic.
//!
//! Not in this crate yet: reading pieces from a live torrent (needs the engine's stream handle
//! and the cancel-on-seek hook). See the M2 report in `docs/`.

pub mod cache_policy;
pub mod range;
pub mod server;
pub mod subtitles;
pub mod token;

pub use server::{ServerError, StreamServer};
