//! Stream tokens: 16 CSPRNG bytes as 32 lowercase hex characters (BAB 10.1).

use std::path::PathBuf;
use std::sync::Arc;

use subtle::ConstantTimeEq;
use thiserror::Error;

use crate::reader::{PieceFile, SharedSource};

/// Raw token length in bytes before hex encoding.
pub const TOKEN_BYTES: usize = 16;
/// External grants: default lifetime, 6 hours.
pub const EXTERNAL_TTL_DEFAULT_SECS: u64 = 6 * 3600;
/// External grants: shortest allowed lifetime, 15 minutes.
pub const EXTERNAL_TTL_MIN_SECS: u64 = 15 * 60;
/// External grants: longest allowed lifetime, 24 hours.
pub const EXTERNAL_TTL_MAX_SECS: u64 = 24 * 3600;

#[derive(Debug, Error)]
pub enum TokenError {
    #[error("system random source unavailable")]
    Random,
}

/// Generate a new token: 16 random bytes, 32 lowercase hex characters.
pub fn new_token() -> Result<String, TokenError> {
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::getrandom(&mut bytes).map_err(|_| TokenError::Random)?;
    Ok(hex_lower(&bytes))
}

/// Lowercase hex encoding.
pub fn hex_lower(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether a string has the shape of a token (32 lowercase hex characters).
pub fn is_well_formed(token: &str) -> bool {
    token.len() == TOKEN_BYTES * 2
        && token
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Constant-time equality of two tokens. Length differences are not secret.
pub fn tokens_equal(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

/// Clamp an external grant lifetime to 15 minutes ..= 24 hours (default 6 hours).
pub fn clamp_external_ttl(secs: Option<u64>) -> u64 {
    secs.unwrap_or(EXTERNAL_TTL_DEFAULT_SECS)
        .clamp(EXTERNAL_TTL_MIN_SECS, EXTERNAL_TTL_MAX_SECS)
}

/// Who a token was issued to, and until when it works.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// Embedded player (ExoPlayer, mpv). Revoked when its stream session closes.
    Internal { session_id: String },
    /// External player (VLC, MX Player). Expires at `expires_at_ms` (Unix ms).
    External { expires_at_ms: u64 },
}

/// Where the bytes of a granted file come from.
#[derive(Debug, Clone)]
pub enum Backing {
    /// A file on disk at `Grant::path`.
    Disk,
    /// A torrent file read through a piece source. `total` is its size in bytes. `files` are
    /// the other files of the torrent that may be served (subtitles).
    Pieces {
        source: SharedSource,
        total: u64,
        files: Arc<Vec<PieceFile>>,
    },
}

/// A token that grants read access to one file.
#[derive(Debug, Clone)]
pub struct Grant {
    pub token: String,
    /// The file path for `Backing::Disk`, or the file name shown in the URL for pieces.
    pub path: PathBuf,
    pub kind: Kind,
    pub backing: Backing,
}

/// The set of live grants. Not thread-safe by itself; the server wraps it in a mutex.
#[derive(Debug, Default)]
pub struct TokenRegistry {
    grants: Vec<Grant>,
}

impl TokenRegistry {
    /// Issue a new grant for a file on disk and return its token.
    pub fn grant(&mut self, path: PathBuf, kind: Kind) -> Result<String, TokenError> {
        self.grant_with_backing(path, kind, Backing::Disk)
    }

    /// Issue a new grant with any backing and return its token.
    pub fn grant_with_backing(
        &mut self,
        path: PathBuf,
        kind: Kind,
        backing: Backing,
    ) -> Result<String, TokenError> {
        let token = new_token()?;
        self.grants.push(Grant {
            token: token.clone(),
            path,
            kind,
            backing,
        });
        Ok(token)
    }

    /// Find the live grant for `presented`. Every stored token is compared, so the time taken
    /// does not reveal which entry matched.
    pub fn validate(&self, presented: &str, now_ms: u64) -> Option<&Grant> {
        let mut found = None;
        for grant in &self.grants {
            let live = match &grant.kind {
                Kind::Internal { .. } => true,
                Kind::External { expires_at_ms } => now_ms < *expires_at_ms,
            };
            if live && tokens_equal(&grant.token, presented) {
                found = Some(grant);
            }
        }
        found
    }

    /// Revoke one token immediately. Returns `true` if it existed.
    pub fn revoke(&mut self, token: &str) -> bool {
        let before = self.grants.len();
        self.grants.retain(|g| !tokens_equal(&g.token, token));
        before != self.grants.len()
    }

    /// Revoke every internal grant of a stream session.
    pub fn close_session(&mut self, session_id: &str) {
        self.grants.retain(|g| match &g.kind {
            Kind::Internal { session_id: s } => s != session_id,
            Kind::External { .. } => true,
        });
    }

    /// Drop external grants whose lifetime has passed.
    pub fn prune_expired(&mut self, now_ms: u64) {
        self.grants.retain(|g| match &g.kind {
            Kind::External { expires_at_ms } => now_ms < *expires_at_ms,
            Kind::Internal { .. } => true,
        });
    }

    pub fn len(&self) -> usize {
        self.grants.len()
    }

    pub fn is_empty(&self) -> bool {
        self.grants.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_is_32_lowercase_hex() {
        let t = new_token().expect("random");
        assert_eq!(t.len(), 32);
        assert!(is_well_formed(&t));
        assert!(!is_well_formed(&t.to_uppercase()) || !t.chars().any(char::is_alphabetic));
    }

    #[test]
    fn malformed_tokens_are_rejected() {
        assert!(!is_well_formed(""));
        assert!(!is_well_formed(&"g".repeat(32)));
        assert!(!is_well_formed(&"A".repeat(32)));
        assert!(!is_well_formed(&"a".repeat(31)));
    }

    #[test]
    fn external_ttl_is_clamped() {
        assert_eq!(clamp_external_ttl(None), EXTERNAL_TTL_DEFAULT_SECS);
        assert_eq!(clamp_external_ttl(Some(1)), EXTERNAL_TTL_MIN_SECS);
        assert_eq!(clamp_external_ttl(Some(u64::MAX)), EXTERNAL_TTL_MAX_SECS);
    }

    #[test]
    fn internal_grant_is_revoked_with_its_session() {
        let mut reg = TokenRegistry::default();
        let t = reg
            .grant(
                PathBuf::from("/x"),
                Kind::Internal {
                    session_id: "s1".into(),
                },
            )
            .unwrap();
        assert!(reg.validate(&t, 0).is_some());
        reg.close_session("s1");
        assert!(reg.validate(&t, 0).is_none());
        assert!(reg.is_empty());
    }

    #[test]
    fn external_grant_expires_and_can_be_revoked() {
        let mut reg = TokenRegistry::default();
        let t = reg
            .grant(
                PathBuf::from("/x"),
                Kind::External {
                    expires_at_ms: 1_000,
                },
            )
            .unwrap();
        assert!(reg.validate(&t, 999).is_some());
        assert!(reg.validate(&t, 1_000).is_none());
        reg.prune_expired(1_000);
        assert_eq!(reg.len(), 0);

        let t2 = reg
            .grant(
                PathBuf::from("/y"),
                Kind::External {
                    expires_at_ms: u64::MAX,
                },
            )
            .unwrap();
        assert!(reg.revoke(&t2));
        assert!(reg.validate(&t2, 0).is_none());
        assert!(!reg.revoke(&t2));
    }

    #[test]
    fn wrong_token_never_matches() {
        let mut reg = TokenRegistry::default();
        reg.grant(
            PathBuf::from("/x"),
            Kind::Internal {
                session_id: "s".into(),
            },
        )
        .unwrap();
        assert!(reg.validate(&"0".repeat(32), 0).is_none());
        assert!(reg.validate("", 0).is_none());
    }
}
