//! Minimal HTTP/1.1 client over plain TCP (`http://` only in this build).
//!
//! Each request sends `Connection: close` and reads the response to the end, so framing is
//! simple. Chunked responses are refused rather than mis-read.

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use url::Url;

use crate::error::HttpError;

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

/// Parse a URL and accept only `http`.
pub fn parse_http_url(raw: &str) -> Result<Url, HttpError> {
    let url = Url::parse(raw)?;
    match url.scheme() {
        "http" => Ok(url),
        other => Err(HttpError::UnsupportedScheme(other.to_owned())),
    }
}

/// Send one request and read the whole response.
pub async fn request(
    url: &Url,
    method: &str,
    extra: &[(&str, String)],
) -> Result<Response, HttpError> {
    let host = url.host_str().ok_or(HttpError::MalformedResponse)?;
    let bare_host = host.trim_start_matches('[').trim_end_matches(']');
    let port = url.port_or_known_default().unwrap_or(80);
    let mut socket = TcpStream::connect((bare_host, port)).await?;

    let mut target = url.path().to_owned();
    if let Some(query) = url.query() {
        target.push('?');
        target.push_str(query);
    }
    let host_header = match url.port() {
        Some(p) => format!("{host}:{p}"),
        None => host.to_owned(),
    };
    let mut req = format!(
        "{method} {target} HTTP/1.1\r\nHost: {host_header}\r\nConnection: close\r\nAccept-Encoding: identity\r\nUser-Agent: alirin-torrent-http/0.1\r\n"
    );
    for (name, value) in extra {
        req.push_str(&format!("{name}: {value}\r\n"));
    }
    req.push_str("\r\n");
    socket.write_all(req.as_bytes()).await?;

    let mut raw = Vec::new();
    socket.read_to_end(&mut raw).await?;
    parse_response(&raw)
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
    fn https_is_refused_in_this_build() {
        assert!(matches!(
            parse_http_url("https://example.com/a"),
            Err(HttpError::UnsupportedScheme(_))
        ));
        assert!(parse_http_url("http://127.0.0.1:8080/a").is_ok());
    }
}
