//! Loopback range server, stream-only cache and subtitle discovery (BAB 10).
//!
//! * [`range`]: RFC 9110 `Range` parsing (pure, CI-tested).
//! * [`token`]: 32-hex CSPRNG tokens, constant-time comparison, Internal and External grants.
//! * [`server`]: the loopback HTTP server bound to `127.0.0.1` only.
//! * [`subtitles`] and [`cache_policy`]: pure decision logic.
//!
//! * [`reader`]: warm-up ranges, the four-stream cap, cancel-on-seek, and [`reader::PieceSource`].
//!
//! The engine adapter that implements `PieceSource` over a live `ManagedTorrent` is not written
//! yet. Until it is, the reader runs only against an in-memory source in tests.

pub mod cache_policy;
pub mod range;
pub mod reader;
pub mod server;
pub mod subtitles;
pub mod token;

pub use server::{ServerError, StreamServer};
pub use subtitles::SubtitleFile;
