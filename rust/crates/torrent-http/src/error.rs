use thiserror::Error;

#[derive(Debug, Error)]
pub enum HttpError {
    #[error("invalid URL: {0}")]
    Url(#[from] url::ParseError),
    #[error("scheme {0} is not supported in this build (http only)")]
    UnsupportedScheme(String),
    #[error("HTTP status {0}")]
    Status(u16),
    #[error("server ignored the Range header")]
    RangeIgnored,
    #[error("malformed HTTP response")]
    MalformedResponse,
    #[error("chunked transfer encoding is not supported")]
    ChunkedUnsupported,
    #[error("body length did not match the requested range")]
    ShortBody,
    #[error("download incomplete")]
    Incomplete,
    #[error("SHA-256 mismatch: expected {expected}, got {actual}")]
    ShaMismatch { expected: String, actual: String },
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}
