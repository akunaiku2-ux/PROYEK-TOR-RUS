//! Playback URLs for torrent files (BAB 10.3). A file is served on the loopback stream server
//! while the torrent downloads, in order, so playback can start early.

use std::sync::Arc;

use torrent_stream::StreamServer;
use torrent_stream::server::ServerError;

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
    /// player until its pieces arrive.
    pub async fn open_stream(
        &self,
        id: &str,
        file_index: u32,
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
        let stream_url = server
            .grant_internal_pieces(&file_name, total_bytes, Arc::new(source), &session_id)
            .map_err(stream_err)?;
        Ok(StreamSession {
            session_id,
            stream_url,
            file_name,
            total_bytes,
        })
    }

    /// Revokes every URL of one stream session. Unknown ids are not an error.
    pub fn close_stream(&self, session_id: &str) -> Result<(), TorrentCoreError> {
        self.stream_server()?.close_session(session_id);
        Ok(())
    }
}
