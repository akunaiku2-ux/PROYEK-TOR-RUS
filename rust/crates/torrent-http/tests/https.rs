//! HTTPS tests against a local TLS server with a test-only certificate (tests/fixtures).

use std::sync::Arc;

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use torrent_http::{HttpError, Net, Options, download};

const CERT_PEM: &[u8] = include_bytes!("fixtures/test-cert.pem");
const KEY_PEM: &[u8] = include_bytes!("fixtures/test-key.pem");

fn test_certs() -> Vec<CertificateDer<'static>> {
    CertificateDer::pem_slice_iter(CERT_PEM)
        .collect::<Result<_, _>>()
        .expect("certificate fixture")
}

async fn tls_server(body: Arc<Vec<u8>>) -> u16 {
    let key = PrivateKeyDer::from_pem_slice(KEY_PEM).expect("key fixture");
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(test_certs(), key)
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
    let port = tls_server(Arc::new(body.clone())).await;
    let dir = scratch("ok");
    let opts = Options {
        connections: 1,
        expected_sha256: Some(expected),
        net: Net {
            // Pinned to loopback: the SSRF guard already ran in production, and DNS is not used.
            pinned: Some(vec![format!("127.0.0.1:{port}").parse().unwrap()]),
            extra_roots: test_certs(),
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
    let port = tls_server(Arc::new(vec![1, 2, 3])).await;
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
