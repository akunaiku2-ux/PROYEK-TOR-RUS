//! Connections for `http://` and `https://` (BAB 9).
//!
//! TLS uses rustls with the ring provider and the Mozilla root bundle (`webpki-roots`, ADR-0003).
//! No OpenSSL is linked (CORE-HC-05). [`Net::pinned`] makes the client connect to addresses that
//! already passed the SSRF guard, so DNS cannot change the target after validation.
//!
//! [`Net::proxy`] routes connections through a SOCKS5 proxy (RFC 1928, with username/password
//! from RFC 1929) or an HTTP proxy (`CONNECT` for `https`, absolute-form requests for `http`).
//! With SOCKS5 and pinned addresses the proxy receives the checked IP address, so pinning still
//! holds. With an HTTP proxy the proxy resolves the name itself, so pinning does not apply on
//! that path (see ADR-0002, revised).

use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, RootCertStore};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use url::Url;

use crate::error::HttpError;

/// Network options shared by every request of one download.
#[derive(Debug, Clone, Default)]
pub struct Net {
    /// Connect to these addresses instead of resolving the host (DNS pinning).
    pub pinned: Option<Vec<SocketAddr>>,
    /// Extra trust anchors on top of the Mozilla bundle. Used for private CAs and in tests.
    pub extra_roots: Vec<CertificateDer<'static>>,
    /// Outbound proxy for every connection. `None` connects directly.
    pub proxy: Option<Proxy>,
}

/// Credentials for a proxy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Auth {
    pub username: String,
    pub password: String,
}

/// An outbound proxy (BAB 9.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Proxy {
    /// SOCKS5. Addresses are sent as IPs when pinned, otherwise as names for the proxy to resolve.
    Socks5 {
        host: String,
        port: u16,
        auth: Option<Auth>,
    },
    /// HTTP proxy: `CONNECT` tunnels for `https`, absolute-form requests for `http`.
    Http {
        host: String,
        port: u16,
        auth: Option<Auth>,
    },
}

impl Proxy {
    /// Parse `socks5://`, `socks5h://` or `http://` proxy URLs. User information becomes the
    /// credentials (percent-decoded). Default ports are 1080 for SOCKS5 and 80 for HTTP.
    pub fn parse(raw: &str) -> Result<Self, HttpError> {
        let url = Url::parse(raw)?;
        let host = url
            .host_str()
            .ok_or_else(|| proxy_err("the proxy URL has no host"))?
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_owned();
        let auth = if url.username().is_empty() {
            None
        } else {
            Some(Auth {
                username: percent_decode(url.username()),
                password: percent_decode(url.password().unwrap_or("")),
            })
        };
        match url.scheme() {
            "socks5" | "socks5h" => Ok(Proxy::Socks5 {
                host,
                port: url.port().unwrap_or(1080),
                auth,
            }),
            "http" => Ok(Proxy::Http {
                host,
                port: url.port().unwrap_or(80),
                auth,
            }),
            other => Err(proxy_err(format!("proxy scheme {other} is not supported"))),
        }
    }
}

fn percent_decode(raw: &str) -> String {
    percent_encoding::percent_decode_str(raw)
        .decode_utf8_lossy()
        .into_owned()
}

fn proxy_err(message: impl Into<String>) -> HttpError {
    HttpError::Proxy(message.into())
}

/// A plain or TLS connection.
pub enum Stream {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

impl AsyncRead for Stream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_read(cx, buf),
            Stream::Tls(s) => Pin::new(&mut **s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Stream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_write(cx, buf),
            Stream::Tls(s) => Pin::new(&mut **s).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_flush(cx),
            Stream::Tls(s) => Pin::new(&mut **s).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_shutdown(cx),
            Stream::Tls(s) => Pin::new(&mut **s).poll_shutdown(cx),
        }
    }
}

/// Whether requests for `url` must use the absolute form (`GET http://host/path`) because an
/// HTTP proxy forwards them.
pub fn uses_absolute_form(url: &Url, net: &Net) -> bool {
    url.scheme() == "http" && matches!(net.proxy, Some(Proxy::Http { .. }))
}

/// `Basic` credentials for `Proxy-Authorization`, when an HTTP proxy has credentials.
pub fn proxy_authorization(net: &Net) -> Option<String> {
    match &net.proxy {
        Some(Proxy::Http { auth, .. }) => auth.as_ref().map(basic_token),
        _ => None,
    }
}

/// `Basic` token for a username and password (RFC 7617).
fn basic_token(auth: &Auth) -> String {
    let raw = format!("{}:{}", auth.username, auth.password);
    format!("Basic {}", base64_encode(raw.as_bytes()))
}

/// Open a connection for `url`. `https` performs a TLS handshake verified against the roots.
pub async fn connect(url: &Url, net: &Net) -> Result<Stream, HttpError> {
    let tls = match url.scheme() {
        "https" => true,
        "http" => false,
        other => return Err(HttpError::UnsupportedScheme(other.to_owned())),
    };
    let host = url.host_str().ok_or(HttpError::MalformedResponse)?;
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let port = url
        .port_or_known_default()
        .ok_or(HttpError::MalformedResponse)?;

    let tcp = match &net.proxy {
        None => match &net.pinned {
            Some(addrs) if !addrs.is_empty() => TcpStream::connect(addrs.as_slice()).await?,
            _ => TcpStream::connect((bare, port)).await?,
        },
        Some(Proxy::Socks5 {
            host: proxy_host,
            port: proxy_port,
            auth,
        }) => {
            let mut tcp = TcpStream::connect((proxy_host.as_str(), *proxy_port)).await?;
            socks5_connect(&mut tcp, bare, port, net.pinned.as_deref(), auth.as_ref()).await?;
            tcp
        }
        Some(Proxy::Http {
            host: proxy_host,
            port: proxy_port,
            auth,
        }) => {
            let mut tcp = TcpStream::connect((proxy_host.as_str(), *proxy_port)).await?;
            if tls {
                http_connect(&mut tcp, bare, port, auth.as_ref()).await?;
            }
            tcp
        }
    };
    if !tls {
        return Ok(Stream::Plain(tcp));
    }
    tls_wrap(tcp, bare, &net.extra_roots).await
}

async fn tls_wrap(
    tcp: TcpStream,
    bare: &str,
    extra_roots: &[CertificateDer<'static>],
) -> Result<Stream, HttpError> {
    let config = Arc::new(client_config(extra_roots)?);
    let name = ServerName::try_from(bare.to_owned())
        .map_err(|_| HttpError::Tls(format!("invalid server name {bare}")))?;
    let stream = TlsConnector::from(config)
        .connect(name, tcp)
        .await
        .map_err(|e| HttpError::Tls(e.to_string()))?;
    Ok(Stream::Tls(Box::new(stream)))
}

/// SOCKS5 greeting, optional username/password auth, and CONNECT (RFC 1928 and RFC 1929).
async fn socks5_connect(
    tcp: &mut TcpStream,
    host: &str,
    port: u16,
    pinned: Option<&[SocketAddr]>,
    auth: Option<&Auth>,
) -> Result<(), HttpError> {
    let mut methods = vec![0x00];
    if auth.is_some() {
        methods.push(0x02);
    }
    let mut greeting = vec![0x05, methods.len() as u8];
    greeting.extend_from_slice(&methods);
    tcp.write_all(&greeting).await?;

    let mut choice = [0u8; 2];
    tcp.read_exact(&mut choice).await?;
    if choice[0] != 0x05 {
        return Err(proxy_err("the proxy did not answer as SOCKS5"));
    }
    match choice[1] {
        0x00 => {}
        0x02 => {
            let auth = auth.ok_or_else(|| proxy_err("the proxy requires authentication"))?;
            let user = auth.username.as_bytes();
            let pass = auth.password.as_bytes();
            if user.len() > 255 || pass.len() > 255 {
                return Err(proxy_err("proxy credentials are too long"));
            }
            let mut msg = vec![0x01, user.len() as u8];
            msg.extend_from_slice(user);
            msg.push(pass.len() as u8);
            msg.extend_from_slice(pass);
            tcp.write_all(&msg).await?;
            let mut status = [0u8; 2];
            tcp.read_exact(&mut status).await?;
            if status[1] != 0x00 {
                return Err(proxy_err("the proxy refused the credentials"));
            }
        }
        _ => return Err(proxy_err("no SOCKS5 authentication method is acceptable")),
    }

    let mut request = vec![0x05, 0x01, 0x00];
    match pinned.and_then(|addrs| addrs.first()) {
        Some(addr) => match addr.ip() {
            IpAddr::V4(ip) => {
                request.push(0x01);
                request.extend_from_slice(&ip.octets());
            }
            IpAddr::V6(ip) => {
                request.push(0x04);
                request.extend_from_slice(&ip.octets());
            }
        },
        None => {
            let name = host.as_bytes();
            if name.len() > 255 {
                return Err(proxy_err("the host name is too long for SOCKS5"));
            }
            request.push(0x03);
            request.push(name.len() as u8);
            request.extend_from_slice(name);
        }
    }
    request.extend_from_slice(&port.to_be_bytes());
    tcp.write_all(&request).await?;

    let mut head = [0u8; 4];
    tcp.read_exact(&mut head).await?;
    if head[1] != 0x00 {
        let message = format!(
            "the proxy refused the connection (SOCKS5 reply {})",
            head[1]
        );
        return Err(proxy_err(message));
    }
    let bound_len = match head[3] {
        0x01 => 4,
        0x04 => 16,
        0x03 => {
            let mut len = [0u8; 1];
            tcp.read_exact(&mut len).await?;
            usize::from(len[0])
        }
        _ => return Err(proxy_err("the proxy sent an unknown address type")),
    };
    let mut bound = vec![0u8; bound_len + 2];
    tcp.read_exact(&mut bound).await?;
    Ok(())
}

/// `CONNECT host:port` through an HTTP proxy. Reads the response head one byte at a time so no
/// TLS bytes are consumed.
async fn http_connect(
    tcp: &mut TcpStream,
    host: &str,
    port: u16,
    auth: Option<&Auth>,
) -> Result<(), HttpError> {
    let authority = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let mut request = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n");
    if let Some(auth) = auth {
        let token = basic_token(auth);
        request.push_str(&format!("Proxy-Authorization: {token}\r\n"));
    }
    request.push_str("\r\n");
    tcp.write_all(request.as_bytes()).await?;

    let mut head = Vec::new();
    while !head.ends_with(&b"\r\n\r\n"[..]) {
        if head.len() > 8 * 1024 {
            return Err(proxy_err("the proxy's CONNECT response is too large"));
        }
        head.push(tcp.read_u8().await?);
    }
    let text = String::from_utf8_lossy(&head);
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| proxy_err("the proxy sent a malformed CONNECT response"))?;
    if status != 200 {
        let message = format!("the proxy refused CONNECT with status {status}");
        return Err(proxy_err(message));
    }
    Ok(())
}

/// Standard base64 with padding (RFC 4648). Only used for `Proxy-Authorization`.
fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(char::from(TABLE[((n >> 18) & 63) as usize]));
        out.push(char::from(TABLE[((n >> 12) & 63) as usize]));
        out.push(if chunk.len() > 1 {
            char::from(TABLE[((n >> 6) & 63) as usize])
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            char::from(TABLE[(n & 63) as usize])
        } else {
            '='
        });
    }
    out
}

/// The ring crypto provider (no OpenSSL, CORE-HC-05).
#[allow(deprecated)] // rustls marks the constructor deprecated; it is the provider we ship.
fn ring_provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

fn client_config(extra: &[CertificateDer<'static>]) -> Result<ClientConfig, HttpError> {
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    for cert in extra {
        roots
            .add(cert.clone())
            .map_err(|e| HttpError::Tls(e.to_string()))?;
    }
    let builder = ClientConfig::builder_with_provider(Arc::new(ring_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|e| HttpError::Tls(e.to_string()))?;
    Ok(builder.with_root_certificates(roots).with_no_client_auth())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc4648_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"a"), "YQ==");
        assert_eq!(base64_encode(b"user:pass"), "dXNlcjpwYXNz");
    }

    #[test]
    fn proxy_urls_parse_with_defaults_and_credentials() {
        assert_eq!(
            Proxy::parse("socks5://127.0.0.1").expect("socks5"),
            Proxy::Socks5 {
                host: "127.0.0.1".into(),
                port: 1080,
                auth: None,
            }
        );
        assert_eq!(
            Proxy::parse("socks5h://u%40x:p%3Ass@proxy.local:9050").expect("auth"),
            Proxy::Socks5 {
                host: "proxy.local".into(),
                port: 9050,
                auth: Some(Auth {
                    username: "u@x".into(),
                    password: "p:ss".into(),
                }),
            }
        );
        assert!(matches!(
            Proxy::parse("http://10.0.0.1:3128").expect("http"),
            Proxy::Http { port: 3128, .. }
        ));
        assert!(Proxy::parse("ftp://10.0.0.1").is_err());
    }
}
