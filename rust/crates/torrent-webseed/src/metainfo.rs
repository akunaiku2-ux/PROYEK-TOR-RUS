//! Fetch the `.torrent` named by a magnet `xs=` parameter (BAB 8.2).
//!
//! The source must be `http` or `https`. It goes through the SSRF guard, and its redirects are
//! followed by hand, each hop checked. The body is capped at [`MAX_TORRENT_BYTES`]. The caller
//! must still check that the info hash matches the magnet's `xt`.

use torrent_http::{HttpError, Proxy};

use crate::error::WebSeedError;
use crate::fetch::request_following;
use crate::ssrf_guard::validate_and_pin_url;

/// Largest `.torrent` accepted from an `xs=` source (BAB 8.2).
pub const MAX_TORRENT_BYTES: usize = 10 * 1024 * 1024;

/// Fetch a `.torrent` through the guard, with no loopback allowed.
pub async fn fetch_torrent_file(raw: &str, proxy: Option<Proxy>) -> Result<Vec<u8>, WebSeedError> {
    fetch_metainfo(raw, proxy, false, MAX_TORRENT_BYTES).await
}

/// Same as [`fetch_torrent_file`] but allows loopback and a custom cap. Only for the mock-server
/// tests (feature `loopback-test`).
#[cfg(feature = "loopback-test")]
pub async fn fetch_torrent_file_loopback(
    raw: &str,
    proxy: Option<Proxy>,
    max_bytes: usize,
) -> Result<Vec<u8>, WebSeedError> {
    fetch_metainfo(raw, proxy, true, max_bytes).await
}

async fn fetch_metainfo(
    raw: &str,
    proxy: Option<Proxy>,
    allow_private: bool,
    max_bytes: usize,
) -> Result<Vec<u8>, WebSeedError> {
    let (url, addrs) = validate_and_pin_url(raw, allow_private).await?;
    let resp = request_following(url, addrs, proxy.as_ref(), allow_private, &[], max_bytes).await?;
    if resp.status != 200 {
        return Err(WebSeedError::Transfer(HttpError::Status(resp.status)));
    }
    if resp.body.len() > max_bytes {
        return Err(WebSeedError::Transfer(HttpError::TooLarge(max_bytes)));
    }
    Ok(resp.body)
}
