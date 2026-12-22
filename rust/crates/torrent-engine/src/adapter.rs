//! The rqbit adapter. The only module that names `librqbit` types.
//!
//! Handles never leave this module. Callers address torrents by lowercase info-hash hex.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use librqbit::{AddTorrent, AddTorrentResponse, ManagedTorrent, Session, SessionOptions};
use thiserror::Error;

use crate::policy::MseMode;
use crate::registry::{Registry, RegistryError};

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("engine error: {0}")]
    Engine(String),
    #[error("unknown torrent {0}")]
    Unknown(String),
    /// Refused to remove: metadata is not resolved yet. The fork's `Session::delete` panics in this
    /// state (`expect("TODO")`), so the adapter never calls it.
    #[error("torrent {0} has no resolved metadata yet; retry when it is resolved")]
    NotResolved(String),
    #[error(transparent)]
    Registry(#[from] RegistryError),
}

pub type Result<T> = std::result::Result<T, EngineError>;

/// Settings applied when the engine starts.
#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub output_dir: PathBuf,
    pub mse: MseMode,
}

/// The engine: one rqbit session plus the handles it manages.
pub struct Engine {
    session: Arc<Session>,
    registry: Registry,
    handles: Mutex<HashMap<String, Arc<ManagedTorrent>>>,
    next_id: AtomicU64,
}

impl Engine {
    pub async fn start(cfg: EngineConfig) -> Result<Self> {
        let opts = SessionOptions {
            fastresume: true,
            ..Default::default()
        };
        let session = Session::new_with_opts(cfg.output_dir, opts)
            .await
            .map_err(|e| EngineError::Engine(e.to_string()))?;
        session.set_encryption(cfg.mse.to_engine());
        Ok(Self {
            session,
            registry: Registry::new(),
            handles: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
        })
    }

    /// Add a magnet link. Returns the lowercase info-hash hex. Adding an existing torrent is not an
    /// error: the existing handle is returned (concurrent-add safe, see [`Registry`]).
    pub async fn add_magnet(&self, uri: &str, paused: bool) -> Result<String> {
        self.add(AddTorrent::from_url(uri.to_owned()), paused).await
    }

    /// Add a `.torrent` file from its bytes.
    pub async fn add_torrent_bytes(&self, bytes: Vec<u8>, paused: bool) -> Result<String> {
        self.add(AddTorrent::from_bytes(bytes), paused).await
    }

    async fn add(&self, add: AddTorrent<'_>, paused: bool) -> Result<String> {
        let opts = librqbit::AddTorrentOptions {
            paused,
            ..Default::default()
        };
        // Network work happens here, outside every lock.
        let resp = self
            .session
            .add_torrent(add, Some(opts))
            .await
            .map_err(|e| EngineError::Engine(e.to_string()))?;
        let handle = match resp {
            AddTorrentResponse::Added(_, h) | AddTorrentResponse::AlreadyManaged(_, h) => h,
            AddTorrentResponse::ListOnly(_) => {
                return Err(EngineError::Engine(
                    "unexpected list-only response".to_owned(),
                ));
            }
        };
        let hash = handle.info_hash().as_string();
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        match self.registry.register(&hash, id) {
            Ok(()) | Err(RegistryError::Duplicate(_)) => {}
            Err(e) => return Err(e.into()),
        }
        self.handles
            .lock()
            .map_err(|_| EngineError::Engine("handle map poisoned".to_owned()))?
            .insert(hash.clone(), handle);
        Ok(hash)
    }

    fn handle(&self, hash: &str) -> Result<Arc<ManagedTorrent>> {
        self.handles
            .lock()
            .map_err(|_| EngineError::Engine("handle map poisoned".to_owned()))?
            .get(hash)
            .cloned()
            .ok_or_else(|| EngineError::Unknown(hash.to_owned()))
    }

    pub async fn pause(&self, hash: &str) -> Result<()> {
        let h = self.handle(hash)?;
        self.session
            .pause(&h)
            .await
            .map_err(|e| EngineError::Engine(e.to_string()))
    }

    pub async fn unpause(&self, hash: &str) -> Result<()> {
        let h = self.handle(hash)?;
        self.session
            .unpause(&h)
            .await
            .map_err(|e| EngineError::Engine(e.to_string()))
    }

    pub fn is_paused(&self, hash: &str) -> Result<bool> {
        Ok(self.handle(hash)?.is_paused())
    }

    /// Restrict downloads to these file indices (file priorities: skipped files are absent).
    pub async fn set_wanted_files(&self, hash: &str, wanted: &HashSet<usize>) -> Result<()> {
        let h = self.handle(hash)?;
        self.session
            .update_only_files(&h, wanted)
            .await
            .map_err(|e| EngineError::Engine(e.to_string()))
    }

    /// Remove a torrent from the session. Refuses when metadata is unresolved (see
    /// [`EngineError::NotResolved`]). Files are kept when `delete_files` is false.
    pub async fn remove(&self, hash: &str, delete_files: bool) -> Result<()> {
        let h = self.handle(hash)?;
        // Guard for the fork's `expect("TODO")` on unresolved metadata inside `Session::delete`.
        h.with_metadata(|_| ())
            .map_err(|_| EngineError::NotResolved(hash.to_owned()))?;
        self.session
            .delete(
                librqbit::api::TorrentIdOrHash::Hash(h.info_hash()),
                delete_files,
            )
            .await
            .map_err(|e| EngineError::Engine(e.to_string()))?;
        self.handles
            .lock()
            .map_err(|_| EngineError::Engine("handle map poisoned".to_owned()))?
            .remove(hash);
        self.registry.release(hash)?;
        Ok(())
    }

    /// Choose the policy for new connections (MSE/PE).
    pub fn set_mse(&self, mode: MseMode) {
        self.session.set_encryption(mode.to_engine());
    }

    /// Stop the session (used on clean shutdown, after the ledger flush).
    pub async fn shutdown(&self) {
        self.session.stop().await;
    }
}
