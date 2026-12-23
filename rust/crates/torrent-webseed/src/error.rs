use std::net::IpAddr;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum WebSeedError {
    #[error("invalid URL: {0}")]
    Parse(#[from] url::ParseError),
    #[error("scheme {0} is not allowed (http or https only)")]
    DisallowedScheme(String),
    #[error("URL must not embed credentials")]
    EmbeddedCredentialsForbidden,
    #[error("URL has no host")]
    MissingHost,
    #[error("URL has no port and no default for its scheme")]
    MissingPort,
    #[error("DNS returned no addresses for {0}")]
    DnsResolutionEmpty(String),
    #[error("address {0} is not publicly routable")]
    SsrfBlockedIp(IpAddr),
    #[error("too many redirects (limit is 5)")]
    TooManyRedirects,
    #[error("multi-file web seed URL must end with '/'")]
    MultiFileNeedsTrailingSlash,
    #[error("URL cannot be used as a base for paths")]
    CannotBeABase,
    #[error("unsafe path component in torrent file list")]
    UnsafeComponent,
    #[error("network error: {0}")]
    Io(#[from] std::io::Error),
    #[error("transfer failed: {0}")]
    Transfer(#[from] torrent_http::HttpError),
    #[error("piece {0} did not match its SHA-1 hash")]
    HashMismatch(u64),
    #[error("torrent layout is invalid: {0}")]
    BadLayout(String),
}

impl WebSeedError {
    /// Hard failures (`404`, `410`, `403`) start a cooldown at once. Others count as soft.
    pub fn is_hard_failure(&self) -> bool {
        matches!(
            self,
            WebSeedError::Transfer(torrent_http::HttpError::Status(404 | 410 | 403))
        )
    }
}
