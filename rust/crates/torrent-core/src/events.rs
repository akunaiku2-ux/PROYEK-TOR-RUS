//! Event bus for the platform layer (BAB 13.3).
//!
//! Subscribers get every event sent after they subscribe. A subscriber that falls behind
//! misses the oldest events and gets a lagged error from `recv`. It should then re-read state
//! from the facade. Events carry ids, flags and progress counts, never paths, tokens or
//! addresses.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::broadcast;

use crate::{Engine, NetworkState, TorrentEngine, TorrentSummary, locked, summary};

/// Events kept for a slow subscriber before the oldest are dropped.
pub(crate) const EVENT_CAPACITY: usize = 256;

/// Period of the snapshot ticker (BAB 13.3 asks for 150 to 250 ms).
pub(crate) const TICK_MS: u64 = 200;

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
    /// Every torrent of the session, sent every `TICK_MS` while a subscriber listens.
    TorrentsTick {
        torrents: Vec<TorrentSummary>,
    },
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

    /// Starts the snapshot ticker of a running session. The task ends when the session stops.
    pub(crate) fn spawn_ticker(&self, session: Arc<Engine>) -> Result<(), crate::TorrentCoreError> {
        let events = self.events.clone();
        let task = tokio::spawn(async move {
            let mut ticks = tokio::time::interval(Duration::from_millis(TICK_MS));
            ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                ticks.tick().await;
                if events.receiver_count() == 0 {
                    continue;
                }
                let torrents = session_summaries(&session);
                let _ = events.send(CoreEvent::TorrentsTick { torrents });
            }
        });
        *locked(&self.ticker)? = Some(task);
        Ok(())
    }
}

fn session_summaries(session: &Engine) -> Vec<TorrentSummary> {
    session
        .info_hashes()
        .into_iter()
        .filter_map(|hash| summary(session, hash).ok())
        .collect()
}
