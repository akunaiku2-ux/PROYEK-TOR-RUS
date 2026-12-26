//! Proxy probe against mock SOCKS5 and HTTP CONNECT servers on loopback (BAB 12.1).

use std::net::SocketAddr;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use torrent_diag::net_probe::{ProbeError, probe};
use torrent_http::Proxy;
use torrent_http::transport::Auth;

const LIMIT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy)]
enum Socks {
    /// Accepts "no authentication" and grants every CONNECT.
    Open,
    /// Requires username/password `alice`/`secret`.
    Login,
    /// Accepts the handshake, then answers the CONNECT with this `REP` code.
    Reject(u8),
}

async fn bind() -> (TcpListener, u16) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind mock");
    let port = listener.local_addr().expect("mock addr").port();
    (listener, port)
}

async fn socks_server(mode: Socks) -> u16 {
    let (listener, port) = bind().await;
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            tokio::spawn(async move {
                let _ = socks_session(&mut sock, mode).await;
            });
        }
    });
    port
}

async fn socks_session(sock: &mut TcpStream, mode: Socks) -> std::io::Result<()> {
    let mut head = [0u8; 2];
    sock.read_exact(&mut head).await?;
    let mut methods = vec![0u8; usize::from(head[1])];
    sock.read_exact(&mut methods).await?;
    let chosen = match mode {
        Socks::Login if methods.contains(&2) => 2,
        Socks::Login => 0xFF,
        Socks::Open | Socks::Reject(_) => 0,
    };
    sock.write_all(&[5, chosen]).await?;
    if chosen == 0xFF {
        return Ok(());
    }
    if chosen == 2 {
        let mut ver = [0u8; 2];
        sock.read_exact(&mut ver).await?;
        let mut user = vec![0u8; usize::from(ver[1])];
        sock.read_exact(&mut user).await?;
        let mut plen = [0u8; 1];
        sock.read_exact(&mut plen).await?;
        let mut pass = vec![0u8; usize::from(plen[0])];
        sock.read_exact(&mut pass).await?;
        let ok = user == b"alice" && pass == b"secret";
        sock.write_all(&[1, if ok { 0 } else { 1 }]).await?;
        if !ok {
            return Ok(());
        }
    }
    // ver, cmd, rsv, atyp, name length; then the name and the port.
    let mut req = [0u8; 5];
    sock.read_exact(&mut req).await?;
    let mut rest = vec![0u8; usize::from(req[4]) + 2];
    sock.read_exact(&mut rest).await?;
    let rep = match mode {
        Socks::Reject(code) => code,
        Socks::Open | Socks::Login => 0,
    };
    sock.write_all(&[5, rep, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
    Ok(())
}

/// HTTP proxy that answers every CONNECT with `status`.
async fn http_server(status: u16) -> u16 {
    let (listener, port) = bind().await;
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    match sock.read(&mut byte).await {
                        Ok(1) => head.push(byte[0]),
                        _ => return,
                    }
                }
                let reply = format!("HTTP/1.1 {status} reply\r\n\r\n");
                let _ = sock.write_all(reply.as_bytes()).await;
            });
        }
    });
    port
}

/// Accepts connections and never answers.
async fn silent_server() -> u16 {
    let (listener, port) = bind().await;
    tokio::spawn(async move {
        while let Ok((sock, _)) = listener.accept().await {
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(60)).await;
                drop(sock);
            });
        }
    });
    port
}

fn socks(port: u16, auth: Option<Auth>) -> Proxy {
    Proxy::Socks5 {
        host: "127.0.0.1".to_owned(),
        port,
        auth,
    }
}

fn login(user: &str, pass: &str) -> Option<Auth> {
    Some(Auth {
        username: user.to_owned(),
        password: pass.to_owned(),
    })
}

#[tokio::test]
async fn socks5_open_proxy_reports_a_round_trip() {
    let port = socks_server(Socks::Open).await;
    let report = probe(&socks(port, None), "tracker.example", 443, LIMIT)
        .await
        .expect("probe succeeds");
    assert!(report.rtt_ms < 5_000);
}

#[tokio::test]
async fn socks5_login_with_right_credentials_succeeds() {
    let port = socks_server(Socks::Login).await;
    let proxy = socks(port, login("alice", "secret"));
    assert!(probe(&proxy, "tracker.example", 443, LIMIT).await.is_ok());
}

#[tokio::test]
async fn socks5_login_with_wrong_credentials_is_auth_failed() {
    let port = socks_server(Socks::Login).await;
    let proxy = socks(port, login("alice", "wrong"));
    let err = probe(&proxy, "tracker.example", 443, LIMIT)
        .await
        .unwrap_err();
    assert_eq!(err, ProbeError::AuthFailed);
}

#[tokio::test]
async fn socks5_needing_login_without_credentials_is_auth_failed() {
    let port = socks_server(Socks::Login).await;
    let err = probe(&socks(port, None), "tracker.example", 443, LIMIT)
        .await
        .unwrap_err();
    assert_eq!(err, ProbeError::AuthFailed);
}

#[tokio::test]
async fn socks5_host_unreachable_is_dns_failed() {
    let port = socks_server(Socks::Reject(0x04)).await;
    let err = probe(&socks(port, None), "no.such.host.example", 443, LIMIT)
        .await
        .unwrap_err();
    assert_eq!(err, ProbeError::DnsFailed);
}

#[tokio::test]
async fn socks5_connection_refused_reply_is_refused() {
    let port = socks_server(Socks::Reject(0x05)).await;
    let err = probe(&socks(port, None), "tracker.example", 443, LIMIT)
        .await
        .unwrap_err();
    assert_eq!(err, ProbeError::Refused);
}

#[tokio::test]
async fn http_connect_200_succeeds() {
    let port = http_server(200).await;
    let proxy = Proxy::Http {
        host: "127.0.0.1".to_owned(),
        port,
        auth: None,
    };
    assert!(probe(&proxy, "tracker.example", 443, LIMIT).await.is_ok());
}

#[tokio::test]
async fn http_connect_407_is_auth_failed() {
    let port = http_server(407).await;
    let proxy = Proxy::Http {
        host: "127.0.0.1".to_owned(),
        port,
        auth: login("alice", "secret"),
    };
    let err = probe(&proxy, "tracker.example", 443, LIMIT)
        .await
        .unwrap_err();
    assert_eq!(err, ProbeError::AuthFailed);
}

#[tokio::test]
async fn silent_proxy_times_out() {
    let port = silent_server().await;
    let err = probe(
        &socks(port, None),
        "tracker.example",
        443,
        Duration::from_millis(300),
    )
    .await
    .unwrap_err();
    assert_eq!(err, ProbeError::Timeout);
}

#[tokio::test]
async fn closed_port_is_refused() {
    // Bind, note the port, then drop the listener so nothing answers there.
    let addr: SocketAddr = {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        listener.local_addr().expect("addr")
    };
    let err = probe(&socks(addr.port(), None), "tracker.example", 443, LIMIT)
        .await
        .unwrap_err();
    assert_eq!(err, ProbeError::Refused);
}
