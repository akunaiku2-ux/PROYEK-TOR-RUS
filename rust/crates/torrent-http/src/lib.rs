//! Direct segmented HTTP downloader with work stealing (BAB 9).
//!
//! * [`disposition`]: file names from `Content-Disposition` (RFC 5987/6266) and the URL.
//! * [`segment`]: segment plan and the work-stealing table (pure, CI-tested).
//! * [`retry`]: backoff schedule and retryable statuses.
//! * [`finalize`]: SHA-256 check, `sync_all`, and rename without overwriting.
//! * [`client`] and [`download`]: HTTP/1.1 over plain TCP (`http://` only in this build).
//!
//! `https://` needs the rustls client and is not in this crate yet (see the M2 report).

pub mod client;
pub mod disposition;
pub mod download;
pub mod error;
pub mod finalize;
pub mod retry;
pub mod segment;

pub use download::{Options, Probe, download, probe};
pub use error::HttpError;
