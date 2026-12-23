//! Event bus for the platform layer (BAB 13.3).
//!
//! Subscribers get every event sent after they subscribe. A subscriber that falls behind
//! misses the oldest events and gets a lagged error from `recv`. It should then re-read state
//! from the facade. Events carry ids and flags only, never paths, tokens or addresses.

use tokio::sync::broadcast;

use crate::{NetworkState, TorrentEngine};

/// Events kept for a slow subscriber before the oldest are dropped.
pub(crate) const EVENT_CAPACITY: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreEvent {
    SessionStarted,
    SessionStopped,
    TorrentAdded {
        id: String,
    },
    TorrentRemoved {
        id: String,
    },
    TorrentPaused {
        id: String,
    },
    TorrentResumed {
        id: String,
    },
    NetworkStateChanged(NetworkState),
    /// The wifi-only policy paused (`true`) or resumed (`false`) transfers.
    NetworkPolicyChanged {
        paused: bool,
    },
    SettingChanged {
        key: String,
    },
    ProxyChanged,
    RssChanged,
}

impl TorrentEngine {
    /// A new receiver for facade events. Dropping it unsubscribes.
    pub fn subscribe(&self) -> broadcast::Receiver<CoreEvent> {
        self.events.subscribe()
    }

    /// Sends an event. With no subscriber it is dropped, which is fine.
    pub(crate) fn emit(&self, event: CoreEvent) {
        let _ = self.events.send(event);
    }
}
