//! The rqbit adapter. The only module that names `librqbit` types.
//!
//! Handles never leave this module. Callers address torrents by lowercase info-hash hex.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use librqbit::limits::LimitsConfig;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, ListenerMode, ListenerOptions,
    ManagedTorrent, Session, SessionOptions,
};
use thiserror::Error;

use crate::policy::MseMode;
use crate::registry::{Registry, RegistryError};

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("engine error: {0}")]
    Engine(String),
    #[error("unknown torrent {0}")]
    Unknown(String),
    /// Refused to remove: metadata is not resolved yet. The fork's `Session::delete` panics in
    /// this state (`expect("TODO")`), so the adapter never calls it.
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
    /// TCP listen address for incoming peers. `None` means outgoing connections only.
    pub listen: Option<SocketAddr>,
    /// DHT and local service discovery. Off keeps a session hermetic (tests, LAN-only use).
    pub dht: bool,
}

/// Byte-level progress of one torrent, as reported by the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub progress_bytes: u64,
    pub total_bytes: u64,
    pub finished: bool,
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
        let mut opts = SessionOptions {
            fastresume: true,
            ..Default::default()
        };
        if !cfg.dht {
            opts.dht = None;
            opts.disable_local_service_discovery = true;
        }
        if let Some(addr) = cfg.listen {
            opts.listen = Some(ListenerOptions {
                mode: ListenerMode::TcpOnly,
                listen_addr: addr,
                enable_upnp_port_forwarding: false,
                utp_opts: None,
                announce_port: None,
                ipv4_only: addr.is_ipv4(),
                max_pending_incoming_handshake_checks: 256,
                require_utp: false,
            });
        }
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

    /// Add a magnet link. Returns the lowercase info-hash hex. Adding an existing torrent is not
    /// an error: the existing handle is returned (concurrent-add safe, see [`Registry`]).
    pub async fn add_magnet(&self, uri: &str, paused: bool) -> Result<String> {
        let opts = AddTorrentOptions {
            paused,
            ..Default::default()
        };
        self.add(AddTorrent::from_url(uri.to_owned()), opts).await
    }

    /// Add a `.torrent` file from its bytes.
    pub async fn add_torrent_bytes(&self, bytes: Vec<u8>, paused: bool) -> Result<String> {
        self.add_torrent_bytes_with_peers(bytes, Vec::new(), paused)
            .await
    }

    /// Add a `.torrent` file and connect to the given peers first.
    pub async fn add_torrent_bytes_with_peers(
        &self,
        bytes: Vec<u8>,
        peers: Vec<SocketAddr>,
        paused: bool,
    ) -> Result<String> {
        let opts = AddTorrentOptions {
            paused,
            initial_peers: Some(peers),
            ..Default::default()
        };
        self.add(AddTorrent::from_bytes(bytes), opts).await
    }

    /// Add a torrent whose data already exists on disk: a seed, or a resume of a ledger entry.
    /// Existing files are reused and verified piece by piece. Use only when the ledger already
    /// knows this torrent, because a plain add refuses to touch existing files.
    pub async fn add_existing_torrent_bytes(
        &self,
        bytes: Vec<u8>,
        peers: Vec<SocketAddr>,
        paused: bool,
    ) -> Result<String> {
        let opts = AddTorrentOptions {
            paused,
            initial_peers: Some(peers),
            overwrite: true,
            ..Default::default()
        };
        self.add(AddTorrent::from_bytes(bytes), opts).await
    }

    async fn add(&self, add: AddTorrent<'_>, opts: AddTorrentOptions) -> Result<String> {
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

    /// Current byte progress of a torrent.
    pub fn progress(&self, hash: &str) -> Result<Progress> {
        let s = self.handle(hash)?.stats();
        Ok(Progress {
            progress_bytes: s.progress_bytes,
            total_bytes: s.total_bytes,
            finished: s.finished,
        })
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

    /// Cap download speed for one torrent. `None` means unlimited.
    pub fn set_download_limit(&self, hash: &str, bytes_per_sec: Option<u32>) -> Result<()> {
        let h = self.handle(hash)?;
        h.set_ratelimits(LimitsConfig {
            upload_bps: None,
            download_bps: bytes_per_sec.and_then(NonZeroU32::new),
        });
        Ok(())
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
