//! Mapping of product settings onto engine options: MSE/PE, file priorities, share limits,
//! and private-torrent restrictions (BAB 7.2 invariant 3).

use std::collections::HashSet;

use thiserror::Error;

use crate::events::SeedStopReason;

/// Per-torrent or global MSE/PE mode as stored in the ledger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MseMode {
    Disabled,
    Enabled,
    Forced,
}

#[derive(Debug, Error, PartialEq, Eq)]
#[error("unknown mse_mode '{0}' (expected disabled, enabled or forced)")]
pub struct UnknownMseMode(pub String);

impl MseMode {
    pub fn parse(s: &str) -> Result<Self, UnknownMseMode> {
        match s {
            "disabled" => Ok(Self::Disabled),
            "enabled" => Ok(Self::Enabled),
            "forced" => Ok(Self::Forced),
            other => Err(UnknownMseMode(other.to_owned())),
        }
    }

    /// The engine policy this mode maps to. `Forced` refuses plain connections.
    pub fn to_engine(self) -> librqbit::EncryptionPolicy {
        match self {
            Self::Disabled => librqbit::EncryptionPolicy::Disabled,
            Self::Enabled => librqbit::EncryptionPolicy::Prefer,
            Self::Forced => librqbit::EncryptionPolicy::Require,
        }
    }
}

/// Per-file download priority.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilePriority {
    /// Not downloaded.
    Skip,
    Normal,
    /// Downloaded first (streaming window).
    High,
}

/// Indices of files that are wanted (not skipped). The engine receives this set through
/// `update_only_files`. High-priority ordering is applied by the adapter via piece order.
pub fn wanted_files(priorities: &[FilePriority]) -> HashSet<usize> {
    priorities
        .iter()
        .enumerate()
        .filter(|(_, p)| **p != FilePriority::Skip)
        .map(|(i, _)| i)
        .collect()
}

/// Share limits. `None` means unlimited.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShareLimits {
    pub ratio: Option<f64>,
    pub seed_time_secs: Option<i64>,
}

/// Whether a seeding torrent has reached a limit and should be moved to `Completed`.
pub fn share_limit_reached(
    limits: ShareLimits,
    uploaded: u64,
    downloaded: u64,
    seeding_secs: i64,
) -> bool {
    let ratio_hit = limits
        .ratio
        .is_some_and(|r| downloaded > 0 && (uploaded as f64) / (downloaded as f64) >= r);
    let time_hit = limits.seed_time_secs.is_some_and(|t| seeding_secs >= t);
    ratio_hit || time_hit
}

/// Engine priority level for each file. Skipped files get 0 and are also left out of the wanted set
/// (see [`wanted_files`]). A higher level is downloaded first.
pub fn file_levels(priorities: &[FilePriority]) -> Vec<u8> {
    priorities
        .iter()
        .map(|p| match p {
            FilePriority::Skip => 0,
            FilePriority::Normal => 1,
            FilePriority::High => 2,
        })
        .collect()
}

/// Why a finished torrent should stop seeding, if it should. `downloaded` is the torrent's total
/// size: a completed torrent has downloaded all of it, so the ratio is uploaded / total.
pub fn seeding_stop_reason(
    finished: bool,
    no_seed: bool,
    limits: ShareLimits,
    uploaded: u64,
    downloaded: u64,
    seeding_secs: i64,
) -> Option<SeedStopReason> {
    if !finished {
        return None;
    }
    if no_seed {
        return Some(SeedStopReason::NoSeed);
    }
    if limits
        .ratio
        .is_some_and(|r| downloaded > 0 && (uploaded as f64) / (downloaded as f64) >= r)
    {
        return Some(SeedStopReason::RatioLimit);
    }
    if limits.seed_time_secs.is_some_and(|t| seeding_secs >= t) {
        return Some(SeedStopReason::SeedTimeLimit);
    }
    None
}

/// Private torrents (BEP 27) must not use DHT, PEX or LSD, and must not gain external trackers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeerDiscovery {
    pub dht: bool,
    pub pex: bool,
    pub lsd: bool,
}

pub fn discovery_for(is_private: bool, dht_enabled: bool) -> PeerDiscovery {
    if is_private {
        PeerDiscovery {
            dht: false,
            pex: false,
            lsd: false,
        }
    } else {
        PeerDiscovery {
            dht: dht_enabled,
            pex: true,
            lsd: true,
        }
    }
}

/// Whether a tracker may be added to a torrent. Private torrents accept only trackers that were
/// already in the metainfo.
pub fn tracker_edit_allowed(is_private: bool, already_in_metainfo: bool) -> bool {
    !is_private || already_in_metainfo
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mse_mode_parses_and_maps() {
        assert_eq!(MseMode::parse("enabled"), Ok(MseMode::Enabled));
        assert!(MseMode::parse("on").is_err());
        assert!(matches!(
            MseMode::Forced.to_engine(),
            librqbit::EncryptionPolicy::Require
        ));
        assert!(matches!(
            MseMode::Enabled.to_engine(),
            librqbit::EncryptionPolicy::Prefer
        ));
        assert!(matches!(
            MseMode::Disabled.to_engine(),
            librqbit::EncryptionPolicy::Disabled
        ));
    }

    #[test]
    fn skipped_files_are_not_wanted() {
        let w = wanted_files(&[FilePriority::Skip, FilePriority::Normal, FilePriority::High]);
        assert!(!w.contains(&0));
        assert!(w.contains(&1) && w.contains(&2));
    }

    #[test]
    fn share_limits_by_ratio_and_time() {
        let none = ShareLimits {
            ratio: None,
            seed_time_secs: None,
        };
        assert!(!share_limit_reached(none, 10_000, 1, 1_000_000));
        let ratio = ShareLimits {
            ratio: Some(1.5),
            seed_time_secs: None,
        };
        assert!(!share_limit_reached(ratio, 100, 100, 0));
        assert!(share_limit_reached(ratio, 150, 100, 0));
        let time = ShareLimits {
            ratio: None,
            seed_time_secs: Some(60),
        };
        assert!(share_limit_reached(time, 0, 0, 60));
    }

    #[test]
    fn private_torrents_disable_all_discovery() {
        assert_eq!(
            discovery_for(true, true),
            PeerDiscovery {
                dht: false,
                pex: false,
                lsd: false
            }
        );
        assert!(discovery_for(false, true).dht);
    }

    #[test]
    fn private_torrents_refuse_new_trackers() {
        assert!(!tracker_edit_allowed(true, false));
        assert!(tracker_edit_allowed(true, true));
        assert!(tracker_edit_allowed(false, false));
    }

    #[test]
    fn file_levels_skip_is_zero_and_high_is_top() {
        assert_eq!(
            file_levels(&[FilePriority::Skip, FilePriority::Normal, FilePriority::High]),
            vec![0, 1, 2]
        );
    }

    #[test]
    fn seeding_stops_on_no_seed_ratio_and_time() {
        let none = ShareLimits {
            ratio: None,
            seed_time_secs: None,
        };
        assert_eq!(seeding_stop_reason(false, true, none, 0, 10, 0), None);
        assert_eq!(
            seeding_stop_reason(true, true, none, 0, 10, 0),
            Some(SeedStopReason::NoSeed)
        );
        let ratio = ShareLimits {
            ratio: Some(1.0),
            seed_time_secs: None,
        };
        assert_eq!(seeding_stop_reason(true, false, ratio, 9, 10, 0), None);
        assert_eq!(
            seeding_stop_reason(true, false, ratio, 10, 10, 0),
            Some(SeedStopReason::RatioLimit)
        );
        let time = ShareLimits {
            ratio: None,
            seed_time_secs: Some(60),
        };
        assert_eq!(
            seeding_stop_reason(true, false, time, 0, 10, 60),
            Some(SeedStopReason::SeedTimeLimit)
        );
    }
}
