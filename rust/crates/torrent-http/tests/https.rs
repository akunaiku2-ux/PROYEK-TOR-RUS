//! HTTPS tests against a local TLS server. The certificate is generated at test time (rcgen),
//! so no private key is committed. Only the self-signed root is trusted, through `extra_roots`.

use std::sync::Arc;

use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use torrent_http::{HttpError, Net, Options, download};

/// A fresh self-signed identity for `localhost` and `127.0.0.1`.
fn test_identity() -> (Vec<CertificateDer<'static>>, PrivateKeyDer<'static>) {
    let certified = rcgen::generate_simple_self_signed(vec![
        "localhost".to_owned(),
        "127.0.0.1".to_owned(),
    ])
    .expect("self-signed certificate");
    let cert = certified.cert.der().clone();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
        certified.key_pair.serialize_der(),
    ));
    (vec![cert], key)
}

/// The ring provider for the test server (the same one the client ships).
#[allow(deprecated)] // rustls marks the constructor deprecated; it is the provider we ship.
fn ring_provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

async fn tls_server(
    body: Arc<Vec<u8>>,
    certs: Vec<CertificateDer<'static>>,
    key: PrivateKeyDer<'static>,
) -> u16 {
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(ring_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .unwrap();
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                break;
            };
            let acceptor = acceptor.clone();
            let body = Arc::clone(&body);
            tokio::spawn(async move {
                let Ok(mut tls) = acceptor.accept(tcp).await else {
                    return;
                };
                let mut buf = Vec::new();
                let mut chunk = [0u8; 512];
                while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    match tls.read(&mut chunk).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    }
                }
                let is_get = buf.starts_with(b"GET ");
                let head = format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                    body.len()
                );
                let _ = tls.write_all(head.as_bytes()).await;
                if is_get {
                    let _ = tls.write_all(&body).await;
                }
                let _ = tls.shutdown().await;
            });
        }
    });
    port
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("alirin-https-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

#[tokio::test]
async fn https_download_is_verified_against_the_extra_root() {
    let body: Vec<u8> = (0..50_000u32).map(|i| (i % 253) as u8).collect();
    let expected: String = Sha256::digest(&body)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let (certs, key) = test_identity();
    let port = tls_server(Arc::new(body.clone()), certs.clone(), key).await;
    let dir = scratch("ok");
    let opts = Options {
        connections: 1,
        expected_sha256: Some(expected),
        net: Net {
            // Pinned to loopback: the SSRF guard already ran in production, and DNS is not used.
            pinned: Some(vec![format!("127.0.0.1:{port}").parse().unwrap()]),
            extra_roots: certs,
        },
    };
    let path = download(&format!("https://localhost:{port}/f/data.bin"), &dir, &opts)
        .await
        .expect("https download");
    assert_eq!(std::fs::read(&path).unwrap(), body);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn untrusted_certificate_is_refused() {
    let (certs, key) = test_identity();
    let port = tls_server(Arc::new(vec![1, 2, 3]), certs, key).await;
    let dir = scratch("untrusted");
    let opts = Options {
        connections: 1,
        expected_sha256: None,
        net: Net {
            pinned: Some(vec![format!("127.0.0.1:{port}").parse().unwrap()]),
            extra_roots: Vec::new(),
        },
    };
    let err = download(&format!("https://localhost:{port}/f/x.bin"), &dir, &opts)
        .await
        .expect_err("self-signed certificate must not be trusted by default");
    assert!(matches!(err, HttpError::Tls(_)), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}
