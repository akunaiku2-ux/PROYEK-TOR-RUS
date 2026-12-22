//! Minimal HTTP/1.1 client over [`crate::transport`] (`http://` and `https://`).
//!
//! Each request sends `Connection: close` and reads the response to the end, so framing is
//! simple. Chunked responses are refused rather than mis-read.

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use url::Url;

use crate::error::HttpError;
use crate::transport::{Net, connect, proxy_authorization, uses_absolute_form};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    /// First header value with this name (case-insensitive).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Parse a URL and accept `http` and `https`.
pub fn parse_http_url(raw: &str) -> Result<Url, HttpError> {
    let url = Url::parse(raw)?;
    match url.scheme() {
        "http" | "https" => Ok(url),
        other => Err(HttpError::UnsupportedScheme(other.to_owned())),
    }
}

/// Room for status line and headers on top of a body limit.
const HEAD_ROOM: usize = 64 * 1024;

/// Send one request and read the whole response.
pub async fn request(
    url: &Url,
    method: &str,
    extra: &[(&str, String)],
    net: &Net,
) -> Result<Response, HttpError> {
    request_capped(url, method, extra, net, usize::MAX).await
}

/// Like [`request`], but refuses a response whose body is larger than `max_body` (plus header
/// room). The limit is enforced while reading, so an oversized answer is never held in memory.
pub async fn request_capped(
    url: &Url,
    method: &str,
    extra: &[(&str, String)],
    net: &Net,
    max_body: usize,
) -> Result<Response, HttpError> {
    let host = url.host_str().ok_or(HttpError::MalformedResponse)?;
    let mut socket = connect(url, net).await?;

    let mut path = url.path().to_owned();
    if let Some(query) = url.query() {
        path.push('?');
        path.push_str(query);
    }
    let host_header = match url.port() {
        Some(p) => format!("{host}:{p}"),
        None => host.to_owned(),
    };
    // Through an HTTP proxy, plain-http requests carry the full URL (RFC 9112 §3.2.2).
    let target = if uses_absolute_form(url, net) {
        format!("http://{host_header}{path}")
    } else {
        path
    };
    let mut req = format!(
        "{method} {target} HTTP/1.1\r\nHost: {host_header}\r\nConnection: close\r\nAccept-Encoding: identity\r\nUser-Agent: alirin-torrent-http/0.1\r\n"
    );
    if let Some(auth) = proxy_authorization(net).filter(|_| uses_absolute_form(url, net)) {
        req.push_str(&format!("Proxy-Authorization: {auth}\r\n"));
    }
    for (name, value) in extra {
        req.push_str(&format!("{name}: {value}\r\n"));
    }
    req.push_str("\r\n");
    socket.write_all(req.as_bytes()).await?;
    socket.flush().await?;

    let raw = read_all(&mut socket, max_body.saturating_add(HEAD_ROOM)).await?;
    parse_response(&raw)
}

/// Read until EOF. Some TLS servers close without `close_notify`; that counts as EOF once bytes
/// were received. Truncated bodies are caught later by the length checks.
async fn read_all<R: AsyncRead + Unpin>(
    reader: &mut R,
    limit: usize,
) -> Result<Vec<u8>, HttpError> {
    let mut raw = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        match reader.read(&mut chunk).await {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&chunk[..n]);
                if raw.len() > limit {
                    return Err(HttpError::TooLarge(limit));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof && !raw.is_empty() => break,
            Err(e) => return Err(e.into()),
        }
    }
    Ok(raw)
}

/// Parse a complete raw response.
pub fn parse_response(raw: &[u8]) -> Result<Response, HttpError> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or(HttpError::MalformedResponse)?;
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let body = raw[split + 4..].to_vec();
    let mut lines = head.split("\r\n");
    let status_line = lines.next().ok_or(HttpError::MalformedResponse)?;
    let status: u16 = status_line
        .split(' ')
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or(HttpError::MalformedResponse)?;
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(n, v)| (n.trim().to_owned(), v.trim().to_owned()))
        .collect();
    let chunked = headers.iter().any(|(n, v)| {
        n.eq_ignore_ascii_case("transfer-encoding") && v.to_ascii_lowercase().contains("chunked")
    });
    if chunked {
        return Err(HttpError::ChunkedUnsupported);
    }
    Ok(Response {
        status,
        headers,
        body,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_status_headers_and_body() {
        let raw = b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-1/4\r\nX-A: 1\r\n\r\nab";
        let r = parse_response(raw).unwrap();
        assert_eq!(r.status, 206);
        assert_eq!(r.header("content-range"), Some("bytes 0-1/4"));
        assert_eq!(r.body, b"ab");
    }

    #[test]
    fn chunked_and_malformed_are_refused() {
        let chunked =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n";
        assert!(matches!(
            parse_response(chunked),
            Err(HttpError::ChunkedUnsupported)
        ));
        assert!(matches!(
            parse_response(b"garbage"),
            Err(HttpError::MalformedResponse)
        ));
    }

    #[test]
    fn http_and_https_are_accepted_other_schemes_refused() {
        assert!(parse_http_url("https://example.com/a").is_ok());
        assert!(parse_http_url("http://127.0.0.1:8080/a").is_ok());
        assert!(matches!(
            parse_http_url("ftp://example.com/a"),
            Err(HttpError::UnsupportedScheme(_))
        ));
    }
}
