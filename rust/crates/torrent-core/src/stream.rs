//! Playback URLs for torrent files (BAB 10.3). A file is served on the loopback stream server
//! while the torrent downloads, in order, so playback can start early.

use std::sync::Arc;

use torrent_stream::{ServerError, StreamServer};

use torrent_stream::token_from_url;

use crate::library::new_id;
use crate::{TorrentCoreError, TorrentEngine, engine_err, locked};

/// A granted playback URL. Close it with [`TorrentEngine::close_stream`] when the player stops.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamSession {
    pub session_id: String,
    /// Loopback URL that carries its own token. Only this device can reach it.
    pub stream_url: String,
    pub file_name: String,
    pub total_bytes: u64,
}

fn stream_err(_: ServerError) -> TorrentCoreError {
    TorrentCoreError::Network
}

impl TorrentEngine {
    /// The stream server of the running session.
    pub(crate) fn stream_server(&self) -> Result<Arc<StreamServer>, TorrentCoreError> {
        locked(&self.stream_server)?
            .clone()
            .ok_or(TorrentCoreError::NotStarted)
    }

    /// Grants a playback URL for one file of a torrent in the session. Pieces are requested in
    /// order, so the file plays while it downloads. A file that is still missing blocks the
    /// player until its pieces arrive. The URL works only on this device.
    pub async fn open_stream(
        &self,
        id: &str,
        file_index: u32,
    ) -> Result<StreamSession, TorrentCoreError> {
        self.open_granted(id, file_index, None).await
    }

    /// Like [`Self::open_stream`], but the URL is for an external player (BAB 10.3). It lives
    /// for `ttl_secs`, clamped to 15 minutes ..= 24 hours (default 6 hours), or until
    /// [`Self::revoke_stream_token`] or [`Self::close_stream`] is called for its session.
    pub async fn open_external_stream(
        &self,
        id: &str,
        file_index: u32,
        ttl_secs: Option<u64>,
    ) -> Result<StreamSession, TorrentCoreError> {
        self.open_granted(id, file_index, Some(ttl_secs)).await
    }

    /// `external` is `None` for an internal grant, or the lifetime of an external one.
    async fn open_granted(
        &self,
        id: &str,
        file_index: u32,
        external: Option<Option<u64>>,
    ) -> Result<StreamSession, TorrentCoreError> {
        let (session, hash) = self.known_id(id)?;
        let server = self.stream_server()?;
        let index = usize::try_from(file_index)
            .map_err(|_| TorrentCoreError::InvalidInput("file index".to_owned()))?;
        let (file_name, total_bytes) = session
            .file_info(&hash, index)
            .map_err(|e| engine_err(&e))?;
        session
            .set_sequential(&hash, true)
            .map_err(|e| engine_err(&e))?;
        let source = session
            .open_file_source(&hash, index)
            .await
            .map_err(|e| engine_err(&e))?;
        let session_id = new_id("stream");
        let stream_url = match external {
            None => server
                .grant_internal_pieces(&file_name, total_bytes, Arc::new(source), &session_id)
                .map_err(stream_err)?,
            Some(ttl_secs) => {
                let url = server
                    .grant_external_pieces(&file_name, total_bytes, Arc::new(source), ttl_secs)
                    .map_err(stream_err)?;
                let token = token_from_url(&url)
                    .ok_or(TorrentCoreError::Internal)?
                    .to_owned();
                locked(&self.external_streams)?.insert(session_id.clone(), token);
                url
            }
        };
        Ok(StreamSession {
            session_id,
            stream_url,
            file_name,
            total_bytes,
        })
    }

    /// Revokes every URL of one stream session, external ones included. Unknown ids are not an
    /// error.
    pub fn close_stream(&self, session_id: &str) -> Result<(), TorrentCoreError> {
        self.stream_server()?.close_session(session_id);
        self.revoke_stream_token(session_id)
    }

    /// Revokes the external URL of a stream session now, before its time limit. Internal
    /// sessions and unknown ids are not an error.
    pub fn revoke_stream_token(&self, session_id: &str) -> Result<(), TorrentCoreError> {
        let token = locked(&self.external_streams)?.remove(session_id);
        if let Some(token) = token {
            self.stream_server()?.revoke(&token);
        }
        Ok(())
    }
}
