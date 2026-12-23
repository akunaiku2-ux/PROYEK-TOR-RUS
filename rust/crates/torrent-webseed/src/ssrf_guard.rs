//! Anti-SSRF guard for web seed and feed URLs (BAB 8.3).
//!
//! `.torrent` files, magnet links and feeds come from untrusted sources, so a URL may point at
//! loopback, a LAN router or a cloud metadata address. Every resolved address is checked, and
//! every redirect hop is checked again before it is followed.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use url::{Host, Url};

use crate::error::WebSeedError;

/// Redirects followed before giving up.
pub const MAX_REDIRECTS: usize = 5;

/// `true` only for globally routable unicast addresses.
pub fn is_public_routable_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_ipv4(v4),
        IpAddr::V6(v6) => is_public_ipv6(v6),
    }
}

fn is_public_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    let is_cgnat = o[0] == 100 && (64..=127).contains(&o[1]);
    let is_benchmark = o[0] == 198 && (18..=19).contains(&o[1]);
    let is_testnet = (o[0] == 192 && o[1] == 0 && o[2] == 2)
        || (o[0] == 198 && o[1] == 51 && o[2] == 100)
        || (o[0] == 203 && o[1] == 0 && o[2] == 113);
    let is_zero_net = o[0] == 0;

    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || ip.is_unspecified()
        || is_cgnat
        || is_benchmark
        || is_testnet
        || is_zero_net)
}

fn is_public_ipv6(ip: Ipv6Addr) -> bool {
    // IPv4-mapped addresses (::ffff:127.0.0.1) are judged by their IPv4 meaning.
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return is_public_ipv4(mapped);
    }
    let segs = ip.segments();
    let is_unique_local = (segs[0] & 0xfe00) == 0xfc00;
    let is_link_local = (segs[0] & 0xffc0) == 0xfe80;
    let is_doc = segs[0] == 0x2001 && segs[1] == 0x0db8;

    !(ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || is_unique_local
        || is_link_local
        || is_doc)
}

/// Check scheme, credentials, host and resolved addresses. Returns the parsed URL and the
/// addresses that passed, so the caller can pin them (defeats DNS rebinding).
///
/// `allow_private_override` exists for tests and for user-entered LAN URLs; feeds and torrent
/// data never set it.
pub async fn validate_and_pin_url(
    raw_url: &str,
    allow_private_override: bool,
) -> Result<(Url, Vec<SocketAddr>), WebSeedError> {
    let parsed = Url::parse(raw_url)?;
    match parsed.scheme() {
        "http" | "https" => {}
        other => return Err(WebSeedError::DisallowedScheme(other.to_owned())),
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(WebSeedError::EmbeddedCredentialsForbidden);
    }
    let port = parsed
        .port_or_known_default()
        .ok_or(WebSeedError::MissingPort)?;

    let addrs: Vec<SocketAddr> = match parsed.host() {
        None => return Err(WebSeedError::MissingHost),
        Some(Host::Ipv4(ip)) => vec![SocketAddr::new(IpAddr::V4(ip), port)],
        Some(Host::Ipv6(ip)) => vec![SocketAddr::new(IpAddr::V6(ip), port)],
        Some(Host::Domain(domain)) => {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((domain, port)).await?.collect();
            if found.is_empty() {
                return Err(WebSeedError::DnsResolutionEmpty(domain.to_owned()));
            }
            found
        }
    };

    if !allow_private_override {
        for addr in &addrs {
            if !is_public_routable_ip(addr.ip()) {
                return Err(WebSeedError::SsrfBlockedIp(addr.ip()));
            }
        }
    }
    Ok((parsed, addrs))
}

/// Validate a redirect target. `hops` is the number of redirects already followed.
pub async fn check_redirect(
    current: &Url,
    location: &str,
    hops: usize,
    allow_private_override: bool,
) -> Result<(Url, Vec<SocketAddr>), WebSeedError> {
    if hops >= MAX_REDIRECTS {
        return Err(WebSeedError::TooManyRedirects);
    }
    let next = current.join(location)?;
    validate_and_pin_url(next.as_str(), allow_private_override).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v4(s: &str) -> IpAddr {
        IpAddr::V4(s.parse().unwrap())
    }

    fn v6(s: &str) -> IpAddr {
        IpAddr::V6(s.parse().unwrap())
    }

    #[test]
    fn blocks_loopback_lan_link_local_and_metadata() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "198.18.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
        ] {
            assert!(!is_public_routable_ip(v4(ip)), "{ip} must be blocked");
        }
    }

    #[test]
    fn allows_public_ipv4() {
        for ip in ["8.8.8.8", "1.1.1.1", "93.184.216.34"] {
            assert!(is_public_routable_ip(v4(ip)), "{ip} must be allowed");
        }
    }

    #[test]
    fn blocks_ipv6_local_and_mapped_private() {
        assert!(!is_public_routable_ip(v6("::1")));
        assert!(!is_public_routable_ip(v6("::")));
        assert!(!is_public_routable_ip(v6("fc00::1")));
        assert!(!is_public_routable_ip(v6("fe80::1")));
        assert!(!is_public_routable_ip(v6("::ffff:127.0.0.1")));
        assert!(!is_public_routable_ip(v6("::ffff:192.168.1.1")));
        assert!(is_public_routable_ip(v6("2606:4700:4700::1111")));
    }

    #[tokio::test]
    async fn rejects_bad_scheme_and_embedded_credentials() {
        assert!(matches!(
            validate_and_pin_url("ftp://8.8.8.8/x", false).await,
            Err(WebSeedError::DisallowedScheme(_))
        ));
        assert!(matches!(
            validate_and_pin_url("http://user:pw@8.8.8.8/x", false).await,
            Err(WebSeedError::EmbeddedCredentialsForbidden)
        ));
    }

    #[tokio::test]
    async fn blocks_literal_private_targets_unless_overridden() {
        assert!(matches!(
            validate_and_pin_url("http://127.0.0.1:8080/file", false).await,
            Err(WebSeedError::SsrfBlockedIp(_))
        ));
        assert!(matches!(
            validate_and_pin_url("http://169.254.169.254/latest", false).await,
            Err(WebSeedError::SsrfBlockedIp(_))
        ));
        let (url, addrs) = validate_and_pin_url("http://127.0.0.1:8080/file", true)
            .await
            .expect("override allows loopback");
        assert_eq!(url.port(), Some(8080));
        assert_eq!(addrs.len(), 1);
    }

    #[tokio::test]
    async fn redirect_to_private_address_is_refused_and_hops_are_capped() {
        let base = Url::parse("http://8.8.8.8/start").unwrap();
        assert!(matches!(
            check_redirect(&base, "http://127.0.0.1/admin", 0, false).await,
            Err(WebSeedError::SsrfBlockedIp(_))
        ));
        assert!(matches!(
            check_redirect(&base, "http://8.8.8.8/next", MAX_REDIRECTS, false).await,
            Err(WebSeedError::TooManyRedirects)
        ));
    }
}

/// Synchronous pre-check with no DNS lookup, for use as a session-level filter (ADR-0006).
///
/// Refuses non-HTTP(S) schemes, embedded credentials, IP literals that are not public, and local
/// host names. It does not replace [`validate_and_pin_url`], which also checks the addresses a
/// name resolves to and pins them.
pub fn url_passes_static_checks(url: &Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    match url.host() {
        Some(Host::Ipv4(ip)) => is_public_routable_ip(IpAddr::V4(ip)),
        Some(Host::Ipv6(ip)) => is_public_routable_ip(IpAddr::V6(ip)),
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.').to_ascii_lowercase();
            let local = name == "localhost"
                || name.ends_with(".localhost")
                || name.ends_with(".local")
                || name.ends_with(".internal");
            !local
        }
        None => false,
    }
}

/// Whether the rqbit fork may fetch a web seed natively (ADR-0002 revision, ADR-0006).
///
/// The fork resolves hostnames itself and cannot pin the addresses it checked, so a public name
/// could later resolve to a private address (DNS rebinding). The native path therefore accepts
/// only public IP literals, and so only redirects to IP literals. Hostnames are fetched by
/// `fetch_piece`, which pins the addresses it validated.
pub fn native_web_seed_allowed(url: &Url) -> bool {
    url_passes_static_checks(url) && matches!(url.host(), Some(Host::Ipv4(_)) | Some(Host::Ipv6(_)))
}

#[cfg(test)]
mod native_policy_tests {
    use super::*;

    fn allowed(raw: &str) -> bool {
        native_web_seed_allowed(&Url::parse(raw).expect("url"))
    }

    #[test]
    fn only_public_ip_literals_go_native() {
        assert!(allowed("https://93.184.216.34/file.iso"));
        assert!(allowed("http://[2606:2800:220:1::1]/f"));
        assert!(!allowed("https://mirror.example.org/file.iso"));
        assert!(!allowed("https://127.0.0.1/f"));
        assert!(!allowed("https://169.254.169.254/latest"));
        assert!(!allowed("ftp://93.184.216.34/f"));
    }
}

#[cfg(test)]
mod static_check_tests {
    use super::*;

    fn allowed(raw: &str) -> bool {
        url_passes_static_checks(&Url::parse(raw).expect("url"))
    }

    #[test]
    fn public_https_hosts_pass() {
        assert!(allowed("https://mirror.example.org/file.iso"));
        assert!(allowed("http://93.184.216.34/file.iso"));
    }

    #[test]
    fn local_private_and_metadata_addresses_fail() {
        assert!(!allowed("http://127.0.0.1/x"));
        assert!(!allowed("http://169.254.169.254/latest/meta-data"));
        assert!(!allowed("http://192.168.1.1/x"));
        assert!(!allowed("http://[::1]/x"));
        assert!(!allowed("http://localhost:8080/x"));
        assert!(!allowed("http://nas.local/x"));
    }

    #[test]
    fn other_schemes_and_credentials_fail() {
        assert!(!allowed("ftp://example.org/x"));
        assert!(!allowed("file:///etc/passwd"));
        assert!(!allowed("https://user:secret@example.org/x"));
    }
}
