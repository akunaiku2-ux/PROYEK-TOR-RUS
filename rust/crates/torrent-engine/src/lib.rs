//! Adapter over the pinned rqbit fork (ADR-0002).
//!
//! No `librqbit` type may leave this crate. M0 only proves that the pinned revision builds and
//! reports its version. The session, adapter and ledger guard arrive in M1.

/// The exact `anefzaoui/rqbit` commit this crate is built against. Must match ADR-0002 and
/// `Cargo.toml`.
pub const RQBIT_REV: &str = "088b5c987a2ded11c0141cbe806e570d11e90c4f";

/// Version of the rqbit workspace crate `librqbit` at the pinned revision.
pub fn rqbit_version() -> &'static str {
    librqbit::version()
}

/// Human-readable engine identity, e.g. `rqbit 9.1.0 @088b5c98`.
pub fn pinned_engine_label() -> String {
    let short = RQBIT_REV.get(..8).unwrap_or(RQBIT_REV);
    format!("rqbit {} @{}", rqbit_version(), short)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_is_a_full_40_char_sha() {
        assert_eq!(RQBIT_REV.len(), 40);
        assert!(RQBIT_REV.bytes().all(|b| b.is_ascii_hexdigit()));
    }

    #[test]
    fn label_contains_version_and_short_sha() {
        let label = pinned_engine_label();
        assert!(label.starts_with("rqbit "));
        assert!(label.ends_with("@088b5c98"));
    }
}
