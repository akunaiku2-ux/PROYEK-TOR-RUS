//! Tracker list edits (BAB 13.3). The engine fixes the trackers when a torrent is added, so an
//! edit re-adds the torrent with the full new list (`Engine::replace_trackers`). The list starts
//! from the torrent's own source. Private torrents keep their metainfo trackers: they accept no
//! new tracker and no removal.

use torrent_engine::adapter::Engine;
use torrent_engine::trackers::{MAX_TRACKERS, is_valid_tracker};

use crate::{TorrentCoreError, TorrentEngine, engine_err, locked};

fn invalid(what: &str) -> TorrentCoreError {
    TorrentCoreError::InvalidInput(what.to_owned())
}

impl TorrentEngine {
    /// The trackers a torrent announces to now: its source list, or the last edited list.
    pub fn list_trackers(&self, id: &str) -> Result<Vec<String>, TorrentCoreError> {
        let (session, hash) = self.known_id(id)?;
        self.current_trackers(&session, &hash)
    }

    /// Adds one tracker. A tracker already in the list is not an error.
    pub async fn add_tracker(&self, id: &str, url: &str) -> Result<(), TorrentCoreError> {
        if !is_valid_tracker(url) {
            return Err(invalid("tracker url"));
        }
        let (session, hash) = self.known_id(id)?;
        let current = self.current_trackers(&session, &hash)?;
        if current.iter().any(|t| t == url) {
            return Ok(());
        }
        if current.len() >= MAX_TRACKERS {
            return Err(invalid("too many trackers"));
        }
        if session.is_private(&hash).map_err(|e| engine_err(&e))? {
            return Err(invalid(
                "private torrent accepts only its metainfo trackers",
            ));
        }
        let mut next = current;
        next.push(url.to_owned());
        self.apply_trackers(&session, &hash, next).await
    }

    /// Removes one tracker. Private torrents keep their trackers, so this is refused for them.
    pub async fn remove_tracker(&self, id: &str, url: &str) -> Result<(), TorrentCoreError> {
        let (session, hash) = self.known_id(id)?;
        let current = self.current_trackers(&session, &hash)?;
        if !current.iter().any(|t| t == url) {
            return Err(TorrentCoreError::NotFound);
        }
        if session.is_private(&hash).map_err(|e| engine_err(&e))? {
            return Err(invalid("private torrent keeps its metainfo trackers"));
        }
        let next: Vec<String> = current.into_iter().filter(|t| t != url).collect();
        self.apply_trackers(&session, &hash, next).await
    }

    fn current_trackers(
        &self,
        session: &Engine,
        hash: &str,
    ) -> Result<Vec<String>, TorrentCoreError> {
        if let Some(list) = locked(&self.tracker_state)?.get(hash) {
            return Ok(list.clone());
        }
        session.source_trackers(hash).map_err(|e| engine_err(&e))
    }

    async fn apply_trackers(
        &self,
        session: &Engine,
        hash: &str,
        next: Vec<String>,
    ) -> Result<(), TorrentCoreError> {
        let new_hash = session
            .replace_trackers(hash, next.clone())
            .await
            .map_err(|e| engine_err(&e))?;
        locked(&self.tracker_state)?.insert(new_hash, next);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CoreConfig, TlsMode};

    #[tokio::test(flavor = "multi_thread")]
    async fn bad_tracker_url_is_refused_before_the_session_is_checked() {
        let dir = std::env::temp_dir().join(format!("alirin-tracker-{}", std::process::id()));
        let config = CoreConfig {
            data_dir: dir,
            tls: TlsMode::WebpkiRoots,
        };
        let engine = TorrentEngine::new(config).unwrap();
        let result = engine.add_tracker("00", "ftp://t.test/announce").await;
        assert!(matches!(result, Err(TorrentCoreError::InvalidInput(_))));
    }
}
