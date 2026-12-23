//! Web seed addresses named by a magnet link or a `.torrent` file (BAB 8.2).
//!
//! Only `http` and `https` addresses are kept, without duplicates, and at most
//! [`MAX_WEB_SEEDS`] of them. The safety checks (SSRF guard, redirects, pinning) happen later,
//! in `torrent-webseed`, at fetch time.

use url::Url;

/// The most web seeds one torrent uses. The same cap as the rqbit fork's native path.
pub const MAX_WEB_SEEDS: usize = 8;

/// The `ws=` web seeds of a magnet link.
pub fn magnet_web_seeds(uri: &str) -> Vec<String> {
    magnet_params(uri, "ws")
}

/// The `xs=` exact sources of a magnet link: URLs of a `.torrent` file.
pub fn magnet_exact_sources(uri: &str) -> Vec<String> {
    magnet_params(uri, "xs")
}

/// The `url-list` web seeds of a `.torrent` file. Empty when the bytes do not parse.
pub fn torrent_web_seeds(bytes: &[u8]) -> Vec<String> {
    let listed = librqbit::torrent_from_bytes(bytes)
        .map(|meta| meta.url_list)
        .unwrap_or_default();
    http_only_unique(listed)
}

/// Keep the `http`/`https` addresses, drop duplicates, and cap the count.
pub fn http_only_unique(urls: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in urls {
        if out.len() >= MAX_WEB_SEEDS {
            break;
        }
        if is_http(&raw) && !out.contains(&raw) {
            out.push(raw);
        }
    }
    out
}

fn magnet_params(uri: &str, key: &str) -> Vec<String> {
    let Ok(url) = Url::parse(uri) else {
        return Vec::new();
    };
    if url.scheme() != "magnet" {
        return Vec::new();
    }
    let values = url
        .query_pairs()
        .filter(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
        .collect();
    http_only_unique(values)
}

fn is_http(raw: &str) -> bool {
    Url::parse(raw).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn keeps_http_web_seeds_once_and_in_order() {
        let uri = format!(
            "magnet:?xt=urn:btih:{HASH}\
             &ws=https%3A%2F%2Fa.example%2Fx\
             &ws=ftp%3A%2F%2Fb.example%2Fy\
             &ws=https%3A%2F%2Fa.example%2Fx\
             &ws=http%3A%2F%2Fc.example%2Fz%2F"
        );
        assert_eq!(
            magnet_web_seeds(&uri),
            vec!["https://a.example/x", "http://c.example/z/"]
        );
    }

    #[test]
    fn exact_sources_are_read_from_xs_only() {
        let uri = format!(
            "magnet:?xt=urn:btih:{HASH}&ws=https%3A%2F%2Fa.example%2Fx\
             &xs=http%3A%2F%2Fc.example%2Fa.torrent"
        );
        assert_eq!(
            magnet_exact_sources(&uri),
            vec!["http://c.example/a.torrent"]
        );
        assert_eq!(magnet_web_seeds(&uri), vec!["https://a.example/x"]);
    }

    #[test]
    fn non_magnet_and_missing_parameters_give_nothing() {
        assert!(magnet_web_seeds("https://example.com/?ws=https://a.example/").is_empty());
        assert!(magnet_web_seeds("not a url").is_empty());
        assert!(magnet_exact_sources(&format!("magnet:?xt=urn:btih:{HASH}")).is_empty());
    }

    #[test]
    fn the_cap_holds() {
        let many: Vec<String> = (0..20).map(|i| format!("https://h{i}.example/")).collect();
        assert_eq!(http_only_unique(many).len(), MAX_WEB_SEEDS);
    }
}
