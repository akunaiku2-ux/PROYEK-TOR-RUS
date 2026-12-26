//! Adapter over the pinned rqbit fork (ADR-0002).
//!
//! Layout:
//! * Pure logic (CI-tested without a network): [`sanitize`], [`piece_map`], [`ledger_guard`],
//!   [`policy`], [`registry`].
//! * The rqbit adapter ([`adapter`]): the only module that touches `librqbit`. Its types never
//!   appear in this crate's public signatures.

pub mod adapter;
pub mod events;
pub mod journal;
pub mod ledger_guard;
pub mod piece_map;
pub mod policy;
pub mod registry;
pub mod sanitize;
pub mod stream_book;
pub mod supervisor;
pub mod trackers;
pub mod web_sources;
#[cfg(rqbit_patched)]
pub mod webseed_fallback;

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
