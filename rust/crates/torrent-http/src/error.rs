use thiserror::Error;

#[derive(Debug, Error)]
pub enum HttpError {
    #[error("invalid URL: {0}")]
    Url(#[from] url::ParseError),
    #[error("scheme {0} is not supported (http and https only)")]
    UnsupportedScheme(String),
    #[error("HTTP status {0}")]
    Status(u16),
    #[error("server ignored the Range header")]
    RangeIgnored,
    #[error("the file changed on the server since it was probed")]
    SourceChanged,
    #[error("malformed HTTP response")]
    MalformedResponse,
    #[error("chunked transfer encoding is not supported")]
    ChunkedUnsupported,
    #[error("response is larger than the {0}-byte limit")]
    TooLarge(usize),
    #[error("body length did not match the requested range")]
    ShortBody,
    #[error("download incomplete")]
    Incomplete,
    #[error("TLS error: {0}")]
    Tls(String),
    #[error("SHA-256 mismatch: expected {expected}, got {actual}")]
    ShaMismatch { expected: String, actual: String },
    #[error("proxy: {0}")]
    Proxy(String),
    #[error("not enough disk space: need {needed} bytes, {free} available")]
    InsufficientDiskSpace { needed: u64, free: u64 },
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}
