//! Loopback range server, stream-only cache and subtitle discovery (BAB 10).
//!
//! * [`range`]: RFC 9110 `Range` parsing (pure, CI-tested).
//! * [`token`]: 32-hex CSPRNG tokens, constant-time comparison, Internal and External grants.
//! * [`server`]: the loopback HTTP server bound to `127.0.0.1` only.
//! * [`subtitles`], [`cache_policy`] and [`cache_budget`]: pure decision logic and the stream-only
//!   state (modes, handles, LRU, deferred deletion).
//!
//! * [`reader`]: warm-up ranges, the four-stream cap, cancel-on-seek, and [`reader::PieceSource`].
//!   The adapter that implements `PieceSource` over a live `ManagedTorrent` is in `torrent-engine`
//!   (`Engine::open_file_source`). The server serves piece-backed grants through
//!   [`StreamServer::grant_internal_pieces`].

pub mod cache_budget;
pub mod cache_policy;
pub mod range;
pub mod reader;
pub mod server;
pub mod subtitles;
pub mod token;

pub use server::{ServerError, StreamServer, token_from_url};
pub use subtitles::SubtitleFile;
