//! The rqbit adapter. The only module that names `librqbit` types.
//!
//! Handles never leave this module. Callers address torrents by lowercase info-hash hex.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use librqbit::api::TorrentIdOrHash;
use librqbit::limits::LimitsConfig;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, Api, ListenerMode, ListenerOptions,
    ManagedTorrent, PieceOrder, Session, SessionOptions,
};
use std::io::SeekFrom;

use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeek, AsyncSeekExt};
use tokio::sync::{Mutex as AsyncMutex, broadcast};
use torrent_stream::reader::{PieceSource, PlaybackMode, ReadError};

use crate::events::EngineEvent;
use crate::policy::{MseMode, tracker_edit_allowed};
use crate::registry::{Registry, RegistryError};
use crate::stream_book::{
    StreamBook, StreamCacheConfig, StreamGuard, lock_budget, now_ms, open_cache_entry, persist,
};
use crate::web_sources;
use torrent_db::Db;
use torrent_db::repo;
use torrent_stream::cache_budget::stream_tmp_dir;
use torrent_stream::cache_policy::clamp_grace;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("engine error: {0}")]
    Engine(String),
    #[error("unknown torrent {0}")]
    Unknown(String),
    /// Refused: metadata is not resolved yet. The fork's `Session::delete` panics in this state
    /// (`expect("TODO")`), so the adapter never calls it.
    #[error("torrent {0} has no resolved metadata yet; retry when it is resolved")]
    NotResolved(String),
    /// Refused: private torrents (BEP 27) keep their tracker list from the metainfo.
    #[error("torrent {0} is private: its trackers cannot be edited")]
    PrivateTorrent(String),
    #[error(transparent)]
    Registry(#[from] RegistryError),
}

pub type Result<T> = std::result::Result<T, EngineError>;

/// Longest wait for one `xs=` source before the magnet is added without it.
const EXACT_SOURCE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// Settings applied when the engine starts.
#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub output_dir: PathBuf,
    pub mse: MseMode,
    /// TCP listen address for incoming peers. `None` means outgoing connections only.
    pub listen: Option<SocketAddr>,
    /// DHT. Off keeps a session hermetic (tests, LAN-only use).
    pub dht: bool,
    /// Local service discovery (LSD, BEP 14), independent of DHT.
    pub lsd: bool,
    /// UPnP port mapping for the TCP listener. Needs `listen`.
    pub upnp: bool,
    /// uTP (BEP 29) alongside TCP on the listener port. Needs `listen`.
    pub utp: bool,
    /// Peer exchange (ut_pex, BEP 11): send PEX to peers. Needs the patched rqbit (`rust/patches/0002`).
    pub pex: bool,
    /// Web seeds: the torrent's own BEP 19 seeds and the HTTP fallback. Off stops both.
    pub webseed_enabled: bool,
    /// Outbound proxy (SOCKS5 or HTTP CONNECT, BAB 9.4) for web seed fallback fetches. `None`
    /// connects directly.
    pub proxy: Option<torrent_http::Proxy>,
    /// Stream cache for stream-only playback (BAB 10.4). `None` disables stream-only torrents.
    pub stream: Option<StreamCacheConfig>,
}

/// Byte-level progress of one torrent, as reported by the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// Bytes of verified pieces (never file sizes on disk, CORE-HC-13).
    pub progress_bytes: u64,
    pub total_bytes: u64,
    pub uploaded_bytes: u64,
    pub finished: bool,
    /// Peers with a live connection.
    pub live_peers: u32,
}

/// What a torrent was added from, kept so that its tracker list can be rebuilt.
#[derive(Debug, Clone)]
enum AddSource {
    Magnet(String),
    Bytes(Vec<u8>),
}

/// The engine: one rqbit session plus the handles it manages.
pub struct Engine {
    session: Arc<Session>,
    registry: Registry,
    handles: Mutex<HashMap<String, Arc<ManagedTorrent>>>,
    sources: Mutex<HashMap<String, AddSource>>,
    /// Hashes with a running fallback web seed task (one per torrent).
    #[cfg_attr(not(rqbit_patched), allow(dead_code))]
    fallbacks: Arc<Mutex<HashSet<String>>>,
    /// Proxy for web seed fallback fetches, from [`EngineConfig::proxy`].
    #[cfg_attr(not(rqbit_patched), allow(dead_code))]
    proxy: Option<torrent_http::Proxy>,
    /// Web seeds on or off, from [`EngineConfig::webseed_enabled`].
    webseed_enabled: bool,
    book: Arc<StreamBook>,
    stream_cfg: Option<StreamCacheConfig>,
    events: broadcast::Sender<EngineEvent>,
    next_id: AtomicU64,
}

/// Whether the fork may fetch one web seed URL: the setting must be on and the URL must pass the
/// native guard.
fn web_seed_allowed(enabled: bool, url: &url::Url) -> bool {
    enabled && torrent_webseed::ssrf_guard::native_web_seed_allowed(url)
}

/// The incoming listener for `addr`. uTP shares the port: the TCP listener stays, and uTP is added
/// with its default socket options. Without `utp` the listener is TCP only, as before. The uTP
/// bind is not required, so a failed UDP bind falls back to TCP.
pub(crate) fn listener_options(addr: SocketAddr, upnp: bool, utp: bool) -> ListenerOptions {
    ListenerOptions {
        mode: if utp {
            ListenerMode::TcpAndUtp
        } else {
            ListenerMode::TcpOnly
        },
        listen_addr: addr,
        enable_upnp_port_forwarding: upnp,
        utp_opts: utp.then(Default::default),
        announce_port: None,
        ipv4_only: addr.is_ipv4(),
        max_pending_incoming_handshake_checks: 256,
        require_utp: false,
    }
}

impl Engine {
    pub async fn start(cfg: EngineConfig) -> Result<Self> {
        let mut opts = SessionOptions {
            fastresume: true,
            ..Default::default()
        };
        // ADR-0006 / ADR-0002 revision: the fork fetches web seeds natively only from public IP
        // literals. Hostnames go through torrent-webseed, which pins the addresses it checked.
        let webseed_on = cfg.webseed_enabled;
        let web_seed_guard: Arc<dyn Fn(&url::Url) -> bool + Send + Sync> =
            Arc::new(move |url: &url::Url| web_seed_allowed(webseed_on, url));
        opts.web_seed_filter = Some(web_seed_guard);
        if !cfg.dht {
            opts.dht = None;
        }
        opts.disable_local_service_discovery = !cfg.lsd;
        opts.listen = cfg
            .listen
            .map(|addr| listener_options(addr, cfg.upnp, cfg.utp));
        #[cfg(rqbit_patched)]
        {
            opts.disable_pex = !cfg.pex;
        }
        let book = Arc::new(StreamBook::new(
            cfg.stream.is_some(),
            cfg.stream.as_ref().map_or(0, |s| s.quota_bytes),
        ));
        let session = Session::new_with_opts(cfg.output_dir, opts)
            .await
            .map_err(|e| EngineError::Engine(e.to_string()))?;
        session.set_encryption(cfg.mse.to_engine());
        let (events, _) = broadcast::channel(256);
        Ok(Self {
            session,
            registry: Registry::new(),
            handles: Mutex::new(HashMap::new()),
            sources: Mutex::new(HashMap::new()),
            fallbacks: Arc::new(Mutex::new(HashSet::new())),
            proxy: cfg.proxy,
            webseed_enabled: cfg.webseed_enabled,
            book,
            stream_cfg: cfg.stream,
            events,
            next_id: AtomicU64::new(1),
        })
    }

    /// Subscribe to engine events. Subscribe before the work that may emit them.
    pub fn events(&self) -> broadcast::Receiver<EngineEvent> {
        self.events.subscribe()
    }

    /// Publish an event. Dropped silently when nobody listens.
    pub fn emit(&self, event: EngineEvent) {
        let _ = self.events.send(event);
    }

    /// Add a magnet link. Returns the lowercase info-hash hex. Adding an existing torrent is not
    /// an error: the existing handle is returned (concurrent-add safe, see [`Registry`]).
    pub async fn add_magnet(&self, uri: &str, paused: bool) -> Result<String> {
        let web = web_sources::magnet_web_seeds(uri);
        let opts = AddTorrentOptions {
            paused,
            ..Default::default()
        };
        // An `xs=` source gives the `.torrent` directly, when its info hash is the magnet's (BAB 8.2).
        if let Some(bytes) = self.exact_source(uri).await {
            return self.add(AddSource::Bytes(bytes), opts, web).await;
        }
        self.add(AddSource::Magnet(uri.to_owned()), opts, web).await
    }

    /// The first `xs=` source whose `.torrent` matches the magnet's info hash. A source that
    /// fails, times out, or names another torrent is skipped.
    async fn exact_source(&self, uri: &str) -> Option<Vec<u8>> {
        let expected = librqbit::Magnet::parse(uri).ok()?.as_id20()?.as_string();
        for raw in web_sources::magnet_exact_sources(uri) {
            let fetched = tokio::time::timeout(
                EXACT_SOURCE_TIMEOUT,
                torrent_webseed::fetch_torrent_file(&raw, self.proxy.clone()),
            )
            .await;
            let Ok(Ok(bytes)) = fetched else {
                continue;
            };
            let matches = librqbit::torrent_from_bytes(&bytes)
                .map(|meta| meta.info_hash.as_string() == expected)
                .unwrap_or(false);
            if matches {
                return Some(bytes);
            }
        }
        None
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
        self.add(AddSource::Bytes(bytes), opts, Vec::new()).await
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
        self.add(AddSource::Bytes(bytes), opts, Vec::new()).await
    }

    async fn add(
        &self,
        source: AddSource,
        opts: AddTorrentOptions,
        extra_web: Vec<String>,
    ) -> Result<String> {
        let add = match &source {
            AddSource::Magnet(uri) => AddTorrent::from_url(uri.clone()),
            AddSource::Bytes(bytes) => AddTorrent::from_bytes(bytes.clone()),
        };
        let source_kind = match &source {
            AddSource::Magnet(_) => "magnet",
            AddSource::Bytes(_) => "torrent_file",
        };
        let paused = opts.paused;
        let save_dir = opts.output_folder.clone().unwrap_or_default();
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
        // Web seeds named by the source (a magnet's `ws=`, a torrent's `url-list`) plus the
        // caller's extra ones (BAB 8.2).
        let mut seeds = extra_web;
        seeds.extend(match &source {
            AddSource::Magnet(uri) => web_sources::magnet_web_seeds(uri),
            AddSource::Bytes(bytes) => web_sources::torrent_web_seeds(bytes),
        });
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        match self.registry.register(&hash, id) {
            Ok(()) | Err(RegistryError::Duplicate(_)) => {}
            Err(e) => return Err(e.into()),
        }
        self.handles
            .lock()
            .map_err(|_| poisoned())?
            .insert(hash.clone(), handle);
        self.sources
            .lock()
            .map_err(|_| poisoned())?
            .insert(hash.clone(), source);
        self.record_in_ledger(&hash, source_kind, paused, save_dir)?;
        self.arm_webseed_fallback(&hash, seeds);
        Ok(hash)
    }

    /// Insert the torrent's ledger row once, when a ledger is attached. Stream entries refer to
    /// this row (BAB 10.4), so it must exist before the first stream opens. Metadata that is not
    /// known yet is stored as zero, and the name is the info hash until the metadata resolves.
    fn record_in_ledger(
        &self,
        hash: &str,
        source_kind: &str,
        paused: bool,
        save_dir: String,
    ) -> Result<()> {
        let Some(db) = self.book.ledger() else {
            return Ok(());
        };
        let ledger_err = |e: torrent_db::DbError| EngineError::Engine(e.to_string());
        if repo::get_torrent_by_hash(&db, hash)
            .map_err(ledger_err)?
            .is_some()
        {
            return Ok(());
        }
        let total = i64::try_from(self.progress(hash)?.total_bytes)
            .map_err(|e| EngineError::Engine(e.to_string()))?;
        let stream_only = self.book.is_stream_only(hash);
        let state = if paused {
            "paused"
        } else if stream_only {
            "streaming"
        } else {
            "initializing"
        };
        let added_at_ms =
            i64::try_from(now_ms()).map_err(|e| EngineError::Engine(e.to_string()))?;
        let run_mode = if stream_only {
            "stream_only"
        } else {
            "download"
        };
        repo::insert_torrent(
            &db,
            &repo::NewTorrent {
                id: format!("tor-{hash}"),
                info_hash_hex: hash.to_owned(),
                name: hash.to_owned(),
                source_kind: source_kind.to_owned(),
                save_dir,
                run_mode: run_mode.to_owned(),
                state: state.to_owned(),
                total_bytes: total,
                selected_bytes: total,
                piece_count: 0,
                piece_length_bytes: 0,
                added_at_ms,
            },
        )
        .map_err(ledger_err)
    }

    /// Info hashes of every torrent the session holds, in no particular order.
    pub fn info_hashes(&self) -> Vec<String> {
        match self.handles.lock() {
            Ok(handles) => handles.keys().cloned().collect(),
            Err(_) => Vec::new(),
        }
    }

    fn handle(&self, hash: &str) -> Result<Arc<ManagedTorrent>> {
        self.handles
            .lock()
            .map_err(|_| poisoned())?
            .get(hash)
            .cloned()
            .ok_or_else(|| EngineError::Unknown(hash.to_owned()))
    }

    /// Current progress of a torrent.
    pub fn progress(&self, hash: &str) -> Result<Progress> {
        let s = self.handle(hash)?.stats();
        Ok(Progress {
            progress_bytes: s.progress_bytes,
            total_bytes: s.total_bytes,
            uploaded_bytes: s.uploaded_bytes,
            finished: s.finished,
            live_peers: s.live.as_ref().map_or(0, |l| l.snapshot.peer_stats.live),
        })
    }

    /// One flag per piece: `true` when the engine has the piece verified.
    pub fn have_pieces(&self, hash: &str) -> Result<Vec<bool>> {
        let h = self.handle(hash)?;
        let api = Api::new(Arc::clone(&self.session), None);
        let (bits, total) = api
            .api_dump_haves(TorrentIdOrHash::Hash(h.info_hash()))
            .map_err(|e| EngineError::Engine(format!("{e:?}")))?;
        Ok((0..total as usize)
            .map(|i| i < bits.len() && bits[i])
            .collect())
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

    /// Light restart (bug #773 recovery): pause and unpause, which re-requests in-flight pieces.
    pub async fn restart_light(&self, hash: &str) -> Result<()> {
        self.pause(hash).await?;
        self.unpause(hash).await
    }

    pub fn is_paused(&self, hash: &str) -> Result<bool> {
        Ok(self.handle(hash)?.is_paused())
    }

    /// Whether the metainfo marks the torrent private (BEP 27).
    pub fn is_private(&self, hash: &str) -> Result<bool> {
        let h = self.handle(hash)?;
        h.with_metadata(|m| m.info.info().private)
            .map_err(|_| EngineError::NotResolved(hash.to_owned()))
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

    /// Download and upload caps together, bytes per second. `None` means no cap. The engine
    /// replaces both caps at once, so the caller passes the current value of each.
    pub fn set_speed_limits(&self, hash: &str, dl: Option<u32>, ul: Option<u32>) -> Result<()> {
        let h = self.handle(hash)?;
        h.set_ratelimits(LimitsConfig {
            upload_bps: ul.and_then(NonZeroU32::new),
            download_bps: dl.and_then(NonZeroU32::new),
        });
        Ok(())
    }

    /// Name-and-length list of every file of a torrent, in torrent order. Fails while the
    /// metadata of a magnet link is still unresolved.
    pub fn files(&self, hash: &str) -> Result<Vec<(String, u64)>> {
        let handle = self.handle(hash)?;
        let files = handle
            .with_metadata(|m| {
                m.file_infos
                    .iter()
                    .map(|f| (f.relative_filename.to_string_lossy().into_owned(), f.len))
                    .collect::<Vec<_>>()
            })
            .map_err(|_| EngineError::NotResolved(hash.to_owned()))?;
        Ok(files)
    }

    /// First and last piece (inclusive) that hold the bytes of one file. Needs resolved metadata.
    pub fn file_piece_range(&self, hash: &str, file_index: usize) -> Result<(usize, usize)> {
        let handle = self.handle(hash)?;
        let found = handle
            .with_metadata(|m| {
                let info = m.info.info();
                let piece_len = u64::from(info.piece_length).max(1);
                let raw: &[u8] = info.pieces.as_ref();
                let total = u64::try_from(raw.len() / 20).unwrap_or(u64::MAX);
                m.file_infos.get(file_index).map(|f| {
                    let first = f.offset_in_torrent / piece_len;
                    let last = (f.offset_in_torrent + f.len.max(1) - 1) / piece_len;
                    (first, last.min(total.saturating_sub(1)))
                })
            })
            .map_err(|_| EngineError::NotResolved(hash.to_owned()))?;
        let (first, last) =
            found.ok_or_else(|| EngineError::Engine(format!("no file {file_index}")))?;
        let to_index = |v: u64| usize::try_from(v).unwrap_or(usize::MAX);
        Ok((to_index(first), to_index(last)))
    }

    /// Removes a torrent and adds it again from the same source, keeping its files. The engine
    /// checks the files on disk and announces again. The paused state is kept.
    pub async fn readd(&self, hash: &str) -> Result<String> {
        let source = self
            .sources
            .lock()
            .map_err(|_| poisoned())?
            .get(hash)
            .cloned()
            .ok_or_else(|| EngineError::Unknown(hash.to_owned()))?;
        let was_paused = self.is_paused(hash)?;
        self.remove(hash, false).await?;
        let opts = AddTorrentOptions {
            paused: true,
            overwrite: true,
            ..Default::default()
        };
        let new_hash = self.add(source, opts, Vec::new()).await?;
        if !was_paused {
            self.unpause(&new_hash).await?;
        }
        Ok(new_hash)
    }

    /// Wait until the torrent's initial check has finished. The engine refuses file selection
    /// while a torrent is initialising, so [`Engine::set_wanted_files`] waits here first.
    pub async fn wait_until_initialized(&self, hash: &str) -> Result<()> {
        self.handle(hash)?
            .wait_until_initialized()
            .await
            .map_err(|e| EngineError::Engine(e.to_string()))
    }

    /// Restrict downloads to these file indices (skipped files are absent).
    pub async fn set_wanted_files(&self, hash: &str, wanted: &HashSet<usize>) -> Result<()> {
        self.wait_until_initialized(hash).await?;
        let h = self.handle(hash)?;
        self.session
            .update_only_files(&h, wanted)
            .await
            .map_err(|e| EngineError::Engine(e.to_string()))
    }

    /// Per-file priority levels: a higher level is downloaded first (see
    /// [`crate::policy::file_levels`]).
    pub fn set_file_priorities(&self, hash: &str, levels: Vec<u8>) -> Result<()> {
        self.handle(hash)?.set_file_priorities(levels);
        Ok(())
    }

    /// Per-file priority levels as last set (see [`crate::policy::file_levels`]).
    pub fn file_priorities(&self, hash: &str) -> Result<Vec<u8>> {
        Ok(self.handle(hash)?.file_priorities())
    }

    /// File indices selected for download, or `None` when every file is selected.
    pub fn only_files(&self, hash: &str) -> Result<Option<Vec<usize>>> {
        Ok(self.handle(hash)?.only_files())
    }

    /// Whether piece selection is in-order (sequential) rather than rarest first.
    pub fn is_sequential(&self, hash: &str) -> Result<bool> {
        Ok(matches!(
            self.handle(hash)?.piece_order(),
            PieceOrder::InOrder { .. }
        ))
    }

    /// `true`: in-order (streaming) piece selection. `false`: rarest first.
    pub fn set_sequential(&self, hash: &str, sequential: bool) -> Result<()> {
        let order = if sequential {
            PieceOrder::InOrder {
                first_and_last_first: true,
            }
        } else {
            PieceOrder::RarestFirst
        };
        self.handle(hash)?.set_piece_order(order);
        Ok(())
    }

    /// Replace the tracker list. The fork fixes trackers at add time, so the torrent is removed
    /// from the session (files kept) and added again with the new list. Existing data is reused.
    /// The returned info hash is unchanged. A torrent that was running is running again afterwards.
    /// Private torrents are refused.
    pub async fn replace_trackers(&self, hash: &str, trackers: Vec<String>) -> Result<String> {
        // Policy (BAB 7): private torrents accept no new trackers. Only trackers already in the
        // metainfo are allowed, and this path never adds a new one, so private torrents are refused.
        if !tracker_edit_allowed(self.is_private(hash)?, false) {
            return Err(EngineError::PrivateTorrent(hash.to_owned()));
        }
        let source = self
            .sources
            .lock()
            .map_err(|_| poisoned())?
            .get(hash)
            .cloned()
            .ok_or_else(|| EngineError::Unknown(hash.to_owned()))?;
        let was_paused = self.is_paused(hash)?;
        self.remove(hash, false).await?;
        let opts = AddTorrentOptions {
            paused: true,
            overwrite: true,
            trackers: Some(trackers),
            ..Default::default()
        };
        let new_hash = self.add(source, opts, Vec::new()).await?;
        if !was_paused {
            self.unpause(&new_hash).await?;
        }
        Ok(new_hash)
    }

    /// Trackers named by the torrent's own source: a magnet's `tr=` or a `.torrent`'s announce
    /// list. Edits made later are kept by the facade, not here.
    pub fn source_trackers(&self, hash: &str) -> Result<Vec<String>> {
        let guard = self.sources.lock().map_err(|_| poisoned())?;
        match guard.get(hash) {
            Some(AddSource::Magnet(uri)) => Ok(crate::trackers::magnet_trackers(uri)),
            Some(AddSource::Bytes(bytes)) => Ok(crate::trackers::torrent_trackers(bytes)),
            None => Err(EngineError::Unknown(hash.to_owned())),
        }
    }

    /// Remove a torrent from the session. Refuses when metadata is unresolved (see
    /// [`EngineError::NotResolved`]). Files are kept when `delete_files` is false.
    pub async fn remove(&self, hash: &str, delete_files: bool) -> Result<()> {
        let h = self.handle(hash)?;
        // Guard for the fork's `expect("TODO")` on unresolved metadata inside `Session::delete`.
        h.with_metadata(|_| ())
            .map_err(|_| EngineError::NotResolved(hash.to_owned()))?;
        self.session
            .delete(TorrentIdOrHash::Hash(h.info_hash()), delete_files)
            .await
            .map_err(|e| EngineError::Engine(e.to_string()))?;
        self.handles.lock().map_err(|_| poisoned())?.remove(hash);
        self.sources.lock().map_err(|_| poisoned())?.remove(hash);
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

/// One file of a torrent, read through librqbit's stream (BAB 10.3). Reads wait for the pieces
/// they need, so playback starts as soon as the first pieces arrive.
///
/// The stream type is generic so this module never has to name librqbit's `FileStream`.
pub struct TorrentFileSource<S> {
    stream: AsyncMutex<S>,
    /// Closes the stream when the source drops (warm-up restore, cache handle).
    _guard: StreamGuard,
}

impl<S> PieceSource for TorrentFileSource<S>
where
    S: AsyncRead + AsyncSeek + Unpin + Send,
{
    async fn read_at(&self, offset: u64, len: usize) -> std::result::Result<Vec<u8>, ReadError> {
        let mut stream = self.stream.lock().await;
        stream
            .seek(SeekFrom::Start(offset))
            .await
            .map_err(|e| ReadError::Source(e.to_string()))?;
        let mut buf = vec![0u8; len];
        let mut filled = 0;
        while filled < len {
            let n = stream
                .read(&mut buf[filled..])
                .await
                .map_err(|e| ReadError::Source(e.to_string()))?;
            if n == 0 {
                break;
            }
            filled += n;
        }
        buf.truncate(filled);
        Ok(buf)
    }
}

impl Engine {
    /// Open file `file_index` of a torrent as a stream source. Waits for the initial check, so
    /// cached pieces are trusted only after they were verified. While the source lives, the file
    /// is warmed up (BAB 10.3). Dropping the last source of a torrent restores its priorities.
    /// Name (last path component) and length of one file of a torrent. Metadata of a magnet
    /// link that is still resolving gives `NotResolved`.
    pub fn file_info(&self, hash: &str, file_index: usize) -> Result<(String, u64)> {
        let handle = self.handle(hash)?;
        let found = handle
            .with_metadata(|m| {
                m.file_infos.get(file_index).map(|f| {
                    let name = f
                        .relative_filename
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    (name, f.len)
                })
            })
            .map_err(|_| EngineError::NotResolved(hash.to_owned()))?;
        found.ok_or_else(|| EngineError::Engine(format!("no file {file_index}")))
    }

    pub async fn open_file_source(
        &self,
        hash: &str,
        file_index: usize,
    ) -> Result<TorrentFileSource<impl AsyncRead + AsyncSeek + Unpin + Send + use<>>> {
        self.wait_until_initialized(hash).await?;
        let handle = self.handle(hash)?;
        let cache_id = if self.book.is_stream_only(hash) {
            let (budget, cfg, db) = match (
                self.book.budget(),
                self.stream_cfg.as_ref(),
                self.book.ledger(),
            ) {
                (Some(b), Some(c), Some(db)) => (b, c, db),
                _ => return Err(EngineError::Engine(STREAM_NOT_READY.to_owned())),
            };
            let relative = handle
                .with_metadata(|m| {
                    m.file_infos
                        .get(file_index)
                        .map(|f| f.relative_filename.clone())
                })
                .map_err(|e| EngineError::Engine(e.to_string()))?
                .ok_or_else(|| EngineError::Engine(format!("no file {file_index}")))?;
            Some(
                open_cache_entry(budget, &cfg.cache_dir, &db, hash, file_index, relative)
                    .map_err(EngineError::Engine)?,
            )
        } else {
            None
        };
        let guard = self.book.open(&handle, hash, file_index, cache_id);
        let stream = handle
            .stream(file_index)
            .await
            .map_err(|e| EngineError::Engine(e.to_string()))?;
        Ok(TorrentFileSource {
            stream: AsyncMutex::new(stream),
            _guard: guard,
        })
    }

    /// Add a torrent whose files are streamed and then removed (BAB 10.4). The torrent writes to
    /// `<cache_dir>/stream_tmp/<hash>/`. Only `.torrent` bytes are accepted, because the folder
    /// name needs the info hash before the add. The torrent must be in the ledger before its
    /// first stream opens.
    pub async fn add_stream_only_bytes(&self, bytes: Vec<u8>, paused: bool) -> Result<String> {
        let cfg = self
            .stream_cfg
            .as_ref()
            .ok_or_else(|| EngineError::Engine(STREAM_NOT_READY.to_owned()))?;
        if self.book.ledger().is_none() {
            return Err(EngineError::Engine(STREAM_NOT_READY.to_owned()));
        }
        let hash = {
            let meta = librqbit::torrent_from_bytes(&bytes)
                .map_err(|e| EngineError::Engine(format!("{e:?}")))?;
            meta.info_hash.as_string()
        };
        let folder = stream_tmp_dir(&cfg.cache_dir, &hash);
        // `overwrite` lets a replay within the grace period reuse the files already in the
        // folder: pieces are verified, not downloaded again. The folder is ours (stream_tmp).
        let opts = AddTorrentOptions {
            paused,
            overwrite: true,
            output_folder: Some(folder.to_string_lossy().into_owned()),
            ..Default::default()
        };
        // Marked before the add, so the ledger row is written as stream-only.
        self.book.mark_stream_only(&hash);
        let added = self.add(AddSource::Bytes(bytes), opts, Vec::new()).await;
        if added.is_err() {
            self.book.unmark_stream_only(&hash);
        }
        added
    }

    /// Load the cache index from the ledger after a restart (BAB 10.4). Entries whose file still
    /// exists are restored with the grace period starting now. Entries without a file are
    /// dropped, and stream folders without an entry are removed. Returns the restored count.
    /// Call this once after attaching the ledger, before any stream.
    pub fn attach_stream_ledger(&self, db: Arc<Db>) -> Result<usize> {
        let cfg = self
            .stream_cfg
            .as_ref()
            .ok_or_else(|| EngineError::Engine(STREAM_NOT_READY.to_owned()))?;
        let budget = self
            .book
            .budget()
            .ok_or_else(|| EngineError::Engine(STREAM_NOT_READY.to_owned()))?;
        let ledger_err = |e: torrent_db::DbError| EngineError::Engine(e.to_string());
        let hash_of: HashMap<String, String> = repo::list_torrents(&db)
            .map_err(ledger_err)?
            .into_iter()
            .map(|t| (t.id, t.info_hash_hex))
            .collect();
        self.book.set_ledger(Arc::clone(&db));

        let mut kept_dirs: HashSet<String> = HashSet::new();
        let mut restored = 0;
        for row in repo::list_stream_entries(&db).map_err(ledger_err)? {
            let Some(hash) = hash_of.get(&row.torrent_id).cloned() else {
                repo::delete_stream_entry(&db, &row.id).map_err(ledger_err)?;
                continue;
            };
            let path = PathBuf::from(&row.local_path);
            if !path.is_file() {
                repo::delete_stream_entry(&db, &row.id).map_err(ledger_err)?;
                continue;
            }
            let file_index =
                usize::try_from(row.file_index).map_err(|e| EngineError::Engine(e.to_string()))?;
            {
                let mut b = lock_budget(budget);
                let now = now_ms();
                b.register(
                    &row.id,
                    &hash,
                    file_index as u64,
                    path,
                    PlaybackMode::StreamOnly,
                    now,
                )
                .map_err(|e| EngineError::Engine(e.to_string()))?;
                b.set_bytes(&row.id, u64::try_from(row.allocated_bytes).unwrap_or(0))
                    .map_err(|e| EngineError::Engine(e.to_string()))?;
            }
            kept_dirs.insert(hash);
            restored += 1;
        }
        // Stream folders that no entry refers to are leftovers. Remove them.
        if let Ok(read) = std::fs::read_dir(cfg.cache_dir.join("stream_tmp")) {
            for dir in read.flatten() {
                let name = dir.file_name().to_string_lossy().into_owned();
                if !kept_dirs.contains(&name) {
                    let _ = std::fs::remove_dir_all(dir.path());
                }
            }
        }
        Ok(restored)
    }

    /// Delete stream-only files whose grace period ended, and evict the least recently used ones
    /// above the quota (BAB 10.4). Files with an open stream are never removed. Each removed
    /// torrent leaves the session, the disk, and the ledger, and its cache rows go with it.
    /// Returns the info hashes of the removed torrents.
    /// Verified bytes held by the stream cache. Zero when the cache is off.
    pub fn stream_cache_used_bytes(&self) -> u64 {
        self.book
            .budget()
            .map(|budget| lock_budget(budget).used_bytes())
            .unwrap_or(0)
    }

    pub async fn sweep_stream_cache(&self) -> Result<Vec<String>> {
        self.sweep(false).await
    }

    /// Changes the stream cache quota of the running session. The next sweep applies it.
    pub fn set_stream_quota(&self, bytes: u64) {
        if let Some(budget) = self.book.budget() {
            lock_budget(budget).set_quota(bytes);
        }
    }

    /// Removes every stream-only file that no stream uses and no pin keeps. A torrent with a
    /// pinned or open file keeps all its files. Returns the torrents removed.
    pub async fn clear_stream_cache(&self) -> Result<Vec<String>> {
        self.sweep(true).await
    }

    async fn sweep(&self, clear_all: bool) -> Result<Vec<String>> {
        let (Some(budget), Some(cfg)) = (self.book.budget(), self.stream_cfg.as_ref()) else {
            return Ok(Vec::new());
        };
        let ledger = self.book.ledger();
        // Refresh the verified byte counts first, so the quota uses real sizes.
        let ids: Vec<(String, String)> = {
            let b = lock_budget(budget);
            b.entries()
                .map(|e| (e.id.clone(), e.torrent_id.clone()))
                .collect()
        };
        for (id, torrent) in &ids {
            if let Ok(p) = self.progress(torrent) {
                let mut b = lock_budget(budget);
                let _ = b.set_bytes(id, p.progress_bytes);
                if let (Some(db), Some(entry)) = (&ledger, b.get(id).cloned()) {
                    let _ = persist(db, &entry, torrent);
                }
            }
        }
        let now = now_ms();
        let victims: Vec<String> = {
            let b = lock_budget(budget);
            if clear_all {
                let kept: HashSet<String> = b
                    .entries()
                    .filter(|e| e.keep_pinned || e.active_handles > 0)
                    .map(|e| e.torrent_id.clone())
                    .collect();
                b.entries()
                    .filter(|e| e.mode.auto_delete_on_close())
                    .filter(|e| !kept.contains(&e.torrent_id))
                    .map(|e| e.id.clone())
                    .collect()
            } else {
                let mut victims = b.due_deletions(now, clamp_grace(cfg.grace_secs));
                victims.extend(b.eviction_plan());
                victims
            }
        };
        let mut torrents: Vec<String> = {
            let b = lock_budget(budget);
            victims
                .iter()
                .filter_map(|id| b.get(id).map(|e| e.torrent_id.clone()))
                .collect()
        };
        torrents.sort();
        torrents.dedup();

        let mut removed = Vec::new();
        for torrent in torrents {
            // A torrent with any open stream keeps all its files.
            if self.book.has_open_streams(&torrent) {
                continue;
            }
            if self.handle(&torrent).is_ok() {
                self.remove(&torrent, true).await?;
            }
            let _ = std::fs::remove_dir_all(stream_tmp_dir(&cfg.cache_dir, &torrent));
            let owned: Vec<String> = {
                let mut b = lock_budget(budget);
                let owned: Vec<String> = b
                    .entries()
                    .filter(|e| e.torrent_id == torrent)
                    .map(|e| e.id.clone())
                    .collect();
                for id in &owned {
                    b.remove(id);
                }
                owned
            };
            if let Some(db) = &ledger {
                if let Ok(Some(row)) = repo::get_torrent_by_hash(db, &torrent) {
                    repo::delete_torrent(db, &row.id)
                        .map_err(|e| EngineError::Engine(e.to_string()))?;
                }
                for id in &owned {
                    let _ = repo::delete_stream_entry(db, id);
                }
            }
            self.book.unmark_stream_only(&torrent);
            removed.push(torrent);
        }
        Ok(removed)
    }

    /// Turn a stream-only torrent into a normal download (BAB 10.4, `keep_streamed_file`). The
    /// files move from the cache to `target_dir` without rewriting them, and the torrent is added
    /// again there with its existing data. The ledger row becomes `download`. Refused while a
    /// stream of the torrent is open, and for a target on another volume (the move is a rename).
    pub async fn keep_streamed_file(&self, hash: &str, target_dir: &std::path::Path) -> Result<()> {
        let cfg = self
            .stream_cfg
            .as_ref()
            .ok_or_else(|| EngineError::Engine(STREAM_NOT_READY.to_owned()))?;
        let ledger = self
            .book
            .ledger()
            .ok_or_else(|| EngineError::Engine(STREAM_NOT_READY.to_owned()))?;
        if !self.book.is_stream_only(hash) {
            return Err(EngineError::Engine(format!(
                "{hash} is not a stream-only torrent"
            )));
        }
        if self.book.has_open_streams(hash) {
            return Err(EngineError::Engine(format!(
                "{hash} still has an open stream"
            )));
        }
        let bytes = match self.sources.lock().map_err(|_| poisoned())?.get(hash) {
            Some(AddSource::Bytes(b)) => b.clone(),
            _ => {
                return Err(EngineError::Engine(
                    "stream-only torrents come from bytes".to_owned(),
                ));
            }
        };
        let paused = self.is_paused(hash)?;
        let src = stream_tmp_dir(&cfg.cache_dir, hash);

        self.remove(hash, false).await?;
        std::fs::create_dir_all(target_dir).map_err(|e| EngineError::Engine(e.to_string()))?;
        if src.exists() {
            for entry in std::fs::read_dir(&src).map_err(|e| EngineError::Engine(e.to_string()))? {
                let entry = entry.map_err(|e| EngineError::Engine(e.to_string()))?;
                std::fs::rename(entry.path(), target_dir.join(entry.file_name()))
                    .map_err(|e| EngineError::Engine(format!("move failed: {e}")))?;
            }
        }
        let _ = std::fs::remove_dir_all(&src);

        self.book.unmark_stream_only(hash);
        if let Some(budget) = self.book.budget() {
            let mut b = lock_budget(budget);
            let owned: Vec<String> = b
                .entries()
                .filter(|e| e.torrent_id == hash)
                .map(|e| e.id.clone())
                .collect();
            for id in owned {
                b.remove(&id);
            }
        }
        if let Some(row) = repo::get_torrent_by_hash(&ledger, hash)
            .map_err(|e| EngineError::Engine(e.to_string()))?
        {
            repo::set_run_mode(&ledger, &row.id, "download")
                .map_err(|e| EngineError::Engine(e.to_string()))?;
            // Entries of a download are not cache entries.
            for entry in repo::list_stream_entries(&ledger)
                .map_err(|e| EngineError::Engine(e.to_string()))?
                .into_iter()
                .filter(|e| e.torrent_id == row.id)
            {
                repo::delete_stream_entry(&ledger, &entry.id)
                    .map_err(|e| EngineError::Engine(e.to_string()))?;
            }
        }
        let opts = AddTorrentOptions {
            paused,
            overwrite: true,
            output_folder: Some(target_dir.to_string_lossy().into_owned()),
            ..Default::default()
        };
        self.add(AddSource::Bytes(bytes), opts, Vec::new()).await?;
        Ok(())
    }
}

/// Shown when a stream-only call runs without a stream cache or without an attached ledger.
const STREAM_NOT_READY: &str =
    "stream-only needs a stream cache config and an attached ledger (attach_stream_ledger)";

impl Engine {
    /// Write a piece that the caller fetched and verified (torrent-webseed fallback, ADR-0006).
    /// The engine refuses a piece that is complete or in flight.
    #[cfg(rqbit_patched)]
    pub async fn store_verified_piece(&self, hash: &str, index: u32, bytes: &[u8]) -> Result<()> {
        let handle = self.handle(hash)?;
        let live = handle
            .live()
            .ok_or_else(|| EngineError::NotResolved(hash.to_owned()))?;
        live.store_verified_piece(index, bytes)
            .await
            .map_err(|e| EngineError::Engine(e.to_string()))
    }

    /// Start the web seed fallback for a torrent that was just added. The fallback is optional:
    /// without it the torrent still runs on peers, so its failure is not an add failure.
    fn arm_webseed_fallback(&self, hash: &str, seeds: Vec<String>) {
        let seeds = web_sources::http_only_unique(seeds);
        if seeds.is_empty() || !self.webseed_enabled {
            return;
        }
        let _ = self.start_webseed_fallback(hash, seeds);
    }

    /// Where web seed health is recorded: the torrent's ledger row, when a ledger is attached and
    /// the torrent is in it.
    #[cfg(rqbit_patched)]
    fn status_sink(&self, hash: &str) -> crate::webseed_fallback::StatusSink {
        let db = self.book.ledger()?;
        let row = repo::get_torrent_by_hash(&db, hash).ok()??;
        Some((db, row.id))
    }

    /// Start the fallback web seed fetcher for a torrent (ADR-0006 rule 2). `bases` are the web
    /// seed URLs (`http`/`https` only). Hostnames are allowed here, because `fetch_piece` checks
    /// and pins their addresses. Only one fetcher runs per torrent. Torrents with padding files
    /// are refused for now. The metadata may still be unknown here (a magnet), so the layout is
    /// read inside the fetcher task, which also does that refusal.
    #[cfg(rqbit_patched)]
    pub fn start_webseed_fallback(&self, hash: &str, bases: Vec<String>) -> Result<()> {
        let handle = self.handle(hash)?;
        let mut urls = Vec::with_capacity(bases.len());
        for raw in &bases {
            let url = url::Url::parse(raw).map_err(|e| EngineError::Engine(e.to_string()))?;
            if !matches!(url.scheme(), "http" | "https") {
                return Err(EngineError::Engine(format!(
                    "web seed {raw} is not http(s)"
                )));
            }
            urls.push(url);
        }
        if urls.is_empty() {
            return Err(EngineError::Engine("no web seed URLs given".to_owned()));
        }
        {
            let mut running = self.fallbacks.lock().map_err(|_| poisoned())?;
            if !running.insert(hash.to_owned()) {
                return Ok(());
            }
        }
        let proxy = self.proxy.clone();
        let fallbacks = Arc::clone(&self.fallbacks);
        let session = Arc::clone(&self.session);
        let key = hash.to_owned();
        let sink = self.status_sink(hash);
        tokio::spawn(async move {
            crate::webseed_fallback::run(session, handle, urls, proxy, sink).await;
            if let Ok(mut running) = fallbacks.lock() {
                running.remove(&key);
            }
        });
        Ok(())
    }
    /// Without the patched rqbit source (see `build.rs`), verified injection is unavailable.
    #[cfg(not(rqbit_patched))]
    pub async fn store_verified_piece(
        &self,
        _hash: &str,
        _index: u32,
        _bytes: &[u8],
    ) -> Result<()> {
        Err(unpatched())
    }

    /// Without the patched rqbit source, the web seed fallback cannot run (ADR-0002, M2).
    #[cfg(not(rqbit_patched))]
    pub fn start_webseed_fallback(&self, _hash: &str, _bases: Vec<String>) -> Result<()> {
        Err(unpatched())
    }
}

/// The error for builds without the patched rqbit source.
#[cfg(not(rqbit_patched))]
fn unpatched() -> EngineError {
    EngineError::Engine(
        "web seed fallback needs the patched rqbit source: run scripts/prepare-rqbit.sh".to_owned(),
    )
}

fn poisoned() -> EngineError {
    EngineError::Engine("engine state lock poisoned".to_owned())
}

#[cfg(test)]
mod listener_tests {
    use super::*;

    #[test]
    fn tcp_only_listener_is_the_default_mapping() {
        let addr: SocketAddr = "0.0.0.0:6881".parse().unwrap();
        let opts = listener_options(addr, false, false);
        assert!(matches!(opts.mode, ListenerMode::TcpOnly));
        assert!(!opts.enable_upnp_port_forwarding);
        assert!(opts.utp_opts.is_none());
        assert!(!opts.require_utp);
    }

    #[test]
    fn utp_adds_the_udp_socket_and_upnp_follows_its_setting() {
        let addr: SocketAddr = "0.0.0.0:6881".parse().unwrap();
        let opts = listener_options(addr, true, true);
        assert!(matches!(opts.mode, ListenerMode::TcpAndUtp));
        assert!(opts.enable_upnp_port_forwarding);
        assert!(opts.utp_opts.is_some());
        assert!(
            !opts.require_utp,
            "a failed uTP bind must not stop the listener"
        );
    }
}
