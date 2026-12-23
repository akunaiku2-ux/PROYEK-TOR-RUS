//! Fetch an RSS or Atom feed (BAB 11). The URL goes through the same SSRF guard as a torrent
//! source: `http` or `https` only, no credentials, public addresses only, pinned addresses, and
//! every redirect hop checked again. The caller sends the stored validators (`If-None-Match`,
//! `If-Modified-Since`) and caps the body size.

use torrent_http::Proxy;
use torrent_http::client::Response;

use crate::error::WebSeedError;
use crate::fetch::request_following;
use crate::ssrf_guard::validate_and_pin_url;

/// Fetch a feed through the guard. Returns the raw response, including `304 Not Modified`.
pub async fn fetch_feed(
    raw: &str,
    proxy: Option<Proxy>,
    extra: &[(&str, String)],
    max_bytes: usize,
) -> Result<Response, WebSeedError> {
    let (url, addrs) = validate_and_pin_url(raw, false).await?;
    request_following(url, addrs, proxy.as_ref(), false, extra, max_bytes).await
}
