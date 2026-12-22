//! Connections for `http://` and `https://` (BAB 9).
//!
//! TLS uses rustls with the ring provider and the Mozilla root bundle (`webpki-roots`, ADR-0003).
//! No OpenSSL is linked (CORE-HC-05). [`Net::pinned`] makes the client connect to addresses that
//! already passed the SSRF guard, so DNS cannot change the target after validation.

use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, RootCertStore};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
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

    let tcp = match &net.pinned {
        Some(addrs) if !addrs.is_empty() => TcpStream::connect(addrs.as_slice()).await?,
        _ => TcpStream::connect((bare, port)).await?,
    };
    if !tls {
        return Ok(Stream::Plain(tcp));
    }

    let config = Arc::new(client_config(&net.extra_roots)?);
    let name = ServerName::try_from(bare.to_owned())
        .map_err(|_| HttpError::Tls(format!("invalid server name {bare}")))?;
    let stream = TlsConnector::from(config)
        .connect(name, tcp)
        .await
        .map_err(|e| HttpError::Tls(e.to_string()))?;
    Ok(Stream::Tls(Box::new(stream)))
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
    let builder =
        ClientConfig::builder_with_provider(Arc::new(ring_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|e| HttpError::Tls(e.to_string()))?;
    Ok(builder.with_root_certificates(roots).with_no_client_auth())
}
