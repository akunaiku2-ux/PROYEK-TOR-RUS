//! SOCKS5 proxy path (BAB 9.4). A mock SOCKS5 server on loopback checks the handshake and the
//! destination the client asks for, then serves a plain HTTP range response.

use std::net::SocketAddr;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use torrent_http::{Net, Proxy, fetch_range};
use url::Url;

/// Reads one HTTP request head and returns it.
async fn read_head(stream: &mut TcpStream) -> String {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(stream.read_u8().await.expect("request byte"));
    }
    String::from_utf8(head).expect("utf8 request")
}

/// Accepts one SOCKS5 client, answers CONNECT for a domain name, then serves one range.
/// Returns the requested destination (host, port) and the HTTP request line.
async fn mock_socks5(listener: TcpListener) -> (String, u16, String) {
    let (mut conn, _) = listener.accept().await.expect("accept");

    let mut greeting = [0u8; 2];
    conn.read_exact(&mut greeting).await.expect("greeting");
    let mut methods = vec![0u8; usize::from(greeting[1])];
    conn.read_exact(&mut methods).await.expect("methods");
    assert!(methods.contains(&0x00), "client offers no-auth");
    conn.write_all(&[0x05, 0x00]).await.expect("method reply");

    let mut req = [0u8; 4];
    conn.read_exact(&mut req).await.expect("connect header");
    assert_eq!(req[..2], [0x05, 0x01], "CONNECT command");
    assert_eq!(req[3], 0x03, "domain name, so the proxy resolves it");
    let mut len = [0u8; 1];
    conn.read_exact(&mut len).await.expect("name length");
    let mut name = vec![0u8; usize::from(len[0])];
    conn.read_exact(&mut name).await.expect("name");
    let mut port = [0u8; 2];
    conn.read_exact(&mut port).await.expect("port");
    conn.write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
        .await
        .expect("connect reply");

    let head = read_head(&mut conn).await;
    let body = b"abcd";
    let reply = format!(
        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-3/10\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    conn.write_all(reply.as_bytes()).await.expect("reply head");
    conn.write_all(body).await.expect("reply body");
    conn.shutdown().await.ok();

    (
        String::from_utf8(name).expect("utf8 name"),
        u16::from_be_bytes(port),
        head.lines().next().unwrap_or_default().to_owned(),
    )
}

#[tokio::test]
async fn range_request_goes_through_socks5_with_domain_name() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let proxy_addr: SocketAddr = listener.local_addr().expect("addr");
    let server = tokio::spawn(mock_socks5(listener));

    let net = Net {
        proxy: Some(
            Proxy::parse(&format!("socks5://127.0.0.1:{}", proxy_addr.port())).expect("proxy url"),
        ),
        ..Net::default()
    };
    let url = Url::parse("http://files.example.invalid:8080/data.bin").expect("url");
    let bytes = fetch_range(&url, 0, 3, &net).await.expect("range via proxy");
    assert_eq!(bytes, b"abcd");

    let (name, port, request_line) = server.await.expect("mock task");
    assert_eq!(name, "files.example.invalid");
    assert_eq!(port, 8080);
    assert_eq!(request_line, "GET /data.bin HTTP/1.1");
}
