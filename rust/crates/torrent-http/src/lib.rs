//! Direct segmented HTTP downloader with work stealing (BAB 9).
//!
//! * [`disposition`]: file names from `Content-Disposition` (RFC 5987/6266) and the URL.
//! * [`segment`]: segment plan and the work-stealing table (pure, CI-tested).
//! * [`retry`]: backoff schedule and retryable statuses.
//! * [`finalize`]: SHA-256 check, `sync_all`, and rename without overwriting.
//! * [`transport`]: TCP and TLS (rustls, ring, Mozilla roots), optional DNS pinning.
//! * [`client`] and [`download`]: HTTP/1.1 over [`transport`]; `If-Range` on segment requests.

pub mod client;
pub mod disk;
pub mod disposition;
pub mod download;
pub mod error;
pub mod finalize;
pub mod retry;
pub mod segment;
pub mod transport;

pub use download::{
    Options, Outcome, PauseFlag, Probe, Resume, download, download_resumable, fetch_range, probe,
    probe_with,
};
pub use error::HttpError;
pub use segment::Saved;
pub use transport::{Auth, Net, Proxy};
