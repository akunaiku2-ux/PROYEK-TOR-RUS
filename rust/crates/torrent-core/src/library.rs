//! Proxies, playback history, RSS feeds, storage status and the wifi-only policy (BAB 13.3).

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use torrent_db::catalog::{self, PlaybackRow, ProxyRow};
use torrent_db::rss::{self, RssFeedRow};
use torrent_http::Proxy;
use torrent_http::transport::Auth;

use crate::events::CoreEvent;
use crate::governor;
use crate::settings::{bool_setting, int_setting};
use crate::{TorrentCoreError, TorrentEngine, db_err, locked, now_ms};

/// Time limit for one proxy probe, covering the whole handshake.
const PROBE_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_TEXT_BYTES: usize = 512;

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// A new id, unique within the process and across restarts (time plus a counter).
pub(crate) fn new_id(prefix: &str) -> String {
    let n = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{:x}-{:x}", now_ms(), n)
}

fn invalid(message: &str) -> TorrentCoreError {
    TorrentCoreError::InvalidInput(message.to_owned())
}

fn checked_text(value: &str, what: &str) -> Result<(), TorrentCoreError> {
    if value.is_empty() || value.len() > MAX_TEXT_BYTES {
        return Err(invalid(&format!("{what} length")));
    }
    Ok(())
}

/// A proxy to add. `kind` is `socks5`, `socks5h` (both resolve names on the proxy) or `http`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyInput {
    pub label: String,
    pub kind: String,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    /// Held in memory for this session only. Never written to the ledger.
    pub password: Option<String>,
}

/// A stored proxy. The password is not part of it; only whether one is held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyInfo {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub has_password: bool,
    pub is_active: bool,
    pub last_latency_ms: Option<u64>,
    pub last_error: Option<String>,
    pub last_checked_ms: Option<i64>,
}

/// Result of [`TorrentEngine::probe_proxy`]. `error` is a stable name such as `timeout`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyProbe {
    pub ok: bool,
    pub latency_ms: Option<u64>,
    pub error: Option<String>,
}

/// One playback position. `media_key` is `<info_hash>:<file_index>` or `http:<id>`.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaybackEntry {
    pub media_key: String,
    pub torrent_id: Option<String>,
    pub file_index: Option<i64>,
    pub title: String,
    pub duration_ms: u64,
    pub position_ms: u64,
    pub completed: bool,
    pub selected_subtitle: Option<String>,
    pub selected_audio: Option<String>,
    pub playback_speed: f64,
    pub updated_at_ms: i64,
}

/// One RSS feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RssFeedInfo {
    pub id: String,
    pub title: String,
    pub url: String,
    pub is_enabled: bool,
    pub poll_interval_secs: u64,
    pub auto_mode: String,
    pub last_poll_at_ms: Option<i64>,
    pub last_error: Option<String>,
}

/// One item a feed has produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RssItemInfo {
    pub item_guid: String,
    pub title: String,
    pub link_or_magnet: String,
    pub info_hash_hex: Option<String>,
    pub size_bytes: Option<i64>,
    pub matched_rule: bool,
    pub seen_at_ms: i64,
}

/// Storage use for the storage screen (BAB 13.3). `stream_cache_used_bytes` is zero while the
/// session is stopped, because the cache budget lives in the running session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StorageBreakdown {
    pub data_dir_free_bytes: Option<u64>,
    pub stream_cache_quota_bytes: u64,
    pub stream_cache_used_bytes: u64,
}

/// Disk and cache figures for the storage screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StorageStatus {
    /// Free bytes on the data directory's file system. `None` where the platform has no check.
    pub data_dir_free_bytes: Option<u64>,
    /// Upper bound for the stream cache (`stream_cache_quota_bytes`).
    pub stream_cache_quota_bytes: u64,
}

fn proxy_info(row: ProxyRow, has_password: bool) -> ProxyInfo {
    ProxyInfo {
        id: row.id,
        label: row.label,
        kind: row.kind,
        host: row.host,
        port: u16::try_from(row.port).unwrap_or(0),
        username: row.username,
        has_password,
        is_active: row.is_active,
        last_latency_ms: row.last_latency_ms.and_then(|v| u64::try_from(v).ok()),
        last_error: row.last_error,
        last_checked_ms: row.last_checked_ms,
    }
}

fn playback_row(entry: &PlaybackEntry) -> Result<PlaybackRow, TorrentCoreError> {
    Ok(PlaybackRow {
        media_key: entry.media_key.clone(),
        torrent_id: entry.torrent_id.clone(),
        file_index: entry.file_index,
        title: entry.title.clone(),
        duration_ms: i64::try_from(entry.duration_ms).map_err(|_| invalid("duration"))?,
        position_ms: i64::try_from(entry.position_ms).map_err(|_| invalid("position"))?,
        completed: entry.completed,
        selected_subtitle: entry.selected_subtitle.clone(),
        selected_audio: entry.selected_audio.clone(),
        playback_speed: entry.playback_speed,
        updated_at_ms: entry.updated_at_ms,
    })
}

fn playback_entry(row: PlaybackRow) -> PlaybackEntry {
    PlaybackEntry {
        media_key: row.media_key,
        torrent_id: row.torrent_id,
        file_index: row.file_index,
        title: row.title,
        duration_ms: u64::try_from(row.duration_ms).unwrap_or(0),
        position_ms: u64::try_from(row.position_ms).unwrap_or(0),
        completed: row.completed,
        selected_subtitle: row.selected_subtitle,
        selected_audio: row.selected_audio,
        playback_speed: row.playback_speed,
        updated_at_ms: row.updated_at_ms,
    }
}

impl TorrentEngine {
    /// Stores a proxy and returns its id. The password stays in memory for this session.
    pub fn add_proxy(&self, input: ProxyInput) -> Result<String, TorrentCoreError> {
        checked_text(&input.label, "label")?;
        if !matches!(input.kind.as_str(), "socks5" | "socks5h" | "http") {
            return Err(invalid("proxy kind must be socks5, socks5h or http"));
        }
        checked_text(&input.host, "host")?;
        if input.host.chars().any(char::is_whitespace) || input.port == 0 {
            return Err(invalid("proxy host or port"));
        }
        if let Some(user) = &input.username {
            checked_text(user, "username")?;
        }
        if let Some(pass) = &input.password {
            checked_text(pass, "password")?;
        }
        let id = new_id("proxy");
        catalog::upsert_proxy(
            &self.db,
            &ProxyRow {
                id: id.clone(),
                label: input.label,
                kind: input.kind,
                host: input.host,
                port: i64::from(input.port),
                username: input.username,
                is_active: false,
                last_latency_ms: None,
                last_error: None,
                last_checked_ms: None,
                created_at_ms: now_ms(),
            },
        )
        .map_err(db_err)?;
        if let Some(password) = input.password {
            locked(&self.proxy_passwords)?.insert(id.clone(), password);
        }
        self.emit(CoreEvent::ProxyChanged);
        Ok(id)
    }

    /// Every stored proxy, oldest first.
    pub fn list_proxies(&self) -> Result<Vec<ProxyInfo>, TorrentCoreError> {
        let passwords = locked(&self.proxy_passwords)?;
        let rows = catalog::list_proxies(&self.db).map_err(db_err)?;
        Ok(rows
            .into_iter()
            .map(|row| {
                let has_password = passwords.contains_key(&row.id);
                proxy_info(row, has_password)
            })
            .collect())
    }

    /// Removes a proxy, its password, and its active flag.
    pub fn remove_proxy(&self, id: &str) -> Result<(), TorrentCoreError> {
        catalog::delete_proxy(&self.db, id).map_err(db_err)?;
        locked(&self.proxy_passwords)?.remove(id);
        self.emit(CoreEvent::ProxyChanged);
        Ok(())
    }

    /// Makes one proxy active, or none with `None`. The session uses the proxy from its next
    /// start. A running session is not changed.
    pub fn set_active_proxy(&self, id: Option<&str>) -> Result<(), TorrentCoreError> {
        catalog::set_active_proxy(&self.db, id).map_err(db_err)?;
        self.emit(CoreEvent::ProxyChanged);
        Ok(())
    }

    /// Opens a tunnel through a stored proxy to `target_host:target_port` and records the
    /// result on the proxy row. The caller chooses the target.
    pub async fn probe_proxy(
        &self,
        id: &str,
        target_host: &str,
        target_port: u16,
    ) -> Result<ProxyProbe, TorrentCoreError> {
        checked_text(target_host, "target host")?;
        if target_port == 0 {
            return Err(invalid("target port"));
        }
        let row = catalog::get_proxy(&self.db, id)
            .map_err(db_err)?
            .ok_or(TorrentCoreError::NotFound)?;
        let proxy = self.build_proxy(&row)?;
        let outcome =
            torrent_diag::net_probe::probe(&proxy, target_host, target_port, PROBE_TIMEOUT).await;
        let (latency_ms, error) = match outcome {
            Ok(report) => (Some(report.rtt_ms), None),
            Err(e) => (None, Some(e.as_str().to_owned())),
        };
        let stored_latency = latency_ms.map(|v| i64::try_from(v).unwrap_or(i64::MAX));
        catalog::record_proxy_probe(&self.db, id, stored_latency, error.as_deref(), now_ms())
            .map_err(db_err)?;
        self.emit(CoreEvent::ProxyChanged);
        Ok(ProxyProbe {
            ok: error.is_none(),
            latency_ms,
            error,
        })
    }

    /// Engine-side proxy for the active row, or `None` when no proxy is active.
    pub(crate) fn active_proxy(&self) -> Result<Option<Proxy>, TorrentCoreError> {
        let active = catalog::list_proxies(&self.db)
            .map_err(db_err)?
            .into_iter()
            .find(|row| row.is_active);
        active.map(|row| self.build_proxy(&row)).transpose()
    }

    fn build_proxy(&self, row: &ProxyRow) -> Result<Proxy, TorrentCoreError> {
        let port = u16::try_from(row.port).map_err(|_| TorrentCoreError::Internal)?;
        let password = locked(&self.proxy_passwords)?.get(&row.id).cloned();
        let auth = match (row.username.clone(), password) {
            (Some(username), Some(password)) => Some(Auth { username, password }),
            _ => None,
        };
        Ok(if row.kind == "http" {
            Proxy::Http {
                host: row.host.clone(),
                port,
                auth,
            }
        } else {
            Proxy::Socks5 {
                host: row.host.clone(),
                port,
                auth,
            }
        })
    }

    /// Saves a playback position. `updated_at_ms` is set by the facade.
    pub fn save_playback(&self, entry: PlaybackEntry) -> Result<(), TorrentCoreError> {
        checked_text(&entry.media_key, "media key")?;
        if entry.title.len() > MAX_TEXT_BYTES {
            return Err(invalid("title length"));
        }
        if entry.duration_ms > 0 && entry.position_ms > entry.duration_ms {
            return Err(invalid("position is past the end"));
        }
        if !(0.25..=4.0).contains(&entry.playback_speed) {
            return Err(invalid("playback speed must be between 0.25 and 4"));
        }
        let mut row = playback_row(&entry)?;
        row.updated_at_ms = now_ms();
        catalog::upsert_playback(&self.db, &row).map_err(db_err)
    }

    /// Unfinished playback, most recent first. `limit` is clamped to 1..=200.
    pub fn continue_watching(&self, limit: u32) -> Result<Vec<PlaybackEntry>, TorrentCoreError> {
        let rows = catalog::list_continue_watching(&self.db, i64::from(limit.clamp(1, 200)))
            .map_err(db_err)?;
        Ok(rows.into_iter().map(playback_entry).collect())
    }

    /// Removes one playback entry, or all with `None`. Returns how many were removed.
    pub fn clear_playback(&self, media_key: Option<&str>) -> Result<u64, TorrentCoreError> {
        catalog::clear_playback(&self.db, media_key).map_err(db_err)
    }

    /// Adds an RSS feed and returns its id. The URL is checked and must be new.
    pub fn add_rss_feed(
        &self,
        url: &str,
        title: &str,
        poll_interval_secs: u64,
    ) -> Result<String, TorrentCoreError> {
        checked_text(title, "title")?;
        torrent_rss::validate_feed_url(url).map_err(|_| invalid("feed url"))?;
        let existing = rss::list_feeds(&self.db).map_err(db_err)?;
        if existing.iter().any(|feed| feed.url == url) {
            return Err(invalid("feed already added"));
        }
        let interval = torrent_rss::effective_poll_interval_secs(poll_interval_secs);
        let id = new_id("feed");
        rss::upsert_feed(
            &self.db,
            &RssFeedRow {
                id: id.clone(),
                title: title.to_owned(),
                url: url.to_owned(),
                is_enabled: true,
                poll_interval_secs: i64::try_from(interval).unwrap_or(i64::MAX),
                include_pattern: None,
                exclude_pattern: None,
                min_size_bytes: None,
                max_size_bytes: None,
                target_dir: None,
                auto_mode: "download".to_owned(),
                auto_start: true,
                last_etag: None,
                last_modified: None,
                last_poll_at_ms: None,
                last_error: None,
                created_at_ms: now_ms(),
            },
        )
        .map_err(db_err)?;
        self.emit(CoreEvent::RssChanged);
        Ok(id)
    }

    /// Every RSS feed, oldest first.
    pub fn list_rss_feeds(&self) -> Result<Vec<RssFeedInfo>, TorrentCoreError> {
        let rows = rss::list_feeds(&self.db).map_err(db_err)?;
        Ok(rows
            .into_iter()
            .map(|row| RssFeedInfo {
                id: row.id,
                title: row.title,
                url: row.url,
                is_enabled: row.is_enabled,
                poll_interval_secs: u64::try_from(row.poll_interval_secs).unwrap_or(0),
                auto_mode: row.auto_mode,
                last_poll_at_ms: row.last_poll_at_ms,
                last_error: row.last_error,
            })
            .collect())
    }

    /// Turns a feed on or off. Polling of enabled feeds is not part of this facade yet.
    pub fn set_rss_feed_enabled(&self, id: &str, enabled: bool) -> Result<(), TorrentCoreError> {
        let mut row = rss::get_feed(&self.db, id)
            .map_err(db_err)?
            .ok_or(TorrentCoreError::NotFound)?;
        row.is_enabled = enabled;
        rss::upsert_feed(&self.db, &row).map_err(db_err)?;
        self.emit(CoreEvent::RssChanged);
        Ok(())
    }

    /// Removes a feed and the items it produced.
    pub fn remove_rss_feed(&self, id: &str) -> Result<(), TorrentCoreError> {
        rss::delete_feed(&self.db, id).map_err(db_err)?;
        self.emit(CoreEvent::RssChanged);
        Ok(())
    }

    /// Items a feed has produced, newest first. `limit` is clamped to 1..=500.
    pub fn list_rss_items(
        &self,
        feed_id: &str,
        limit: u32,
    ) -> Result<Vec<RssItemInfo>, TorrentCoreError> {
        let rows = rss::list_seen_items(&self.db, feed_id, i64::from(limit.clamp(1, 500)))
            .map_err(db_err)?;
        Ok(rows
            .into_iter()
            .map(|row| RssItemInfo {
                item_guid: row.item_guid,
                title: row.title,
                link_or_magnet: row.link_or_magnet,
                info_hash_hex: row.info_hash_hex,
                size_bytes: row.size_bytes,
                matched_rule: row.matched_rule,
                seen_at_ms: row.seen_at_ms,
            })
            .collect())
    }

    /// Free disk space and the stream cache quota.
    pub fn storage_status(&self) -> Result<StorageStatus, TorrentCoreError> {
        std::fs::create_dir_all(&self.data_dir).map_err(|_| TorrentCoreError::Storage)?;
        let free = torrent_http::disk::available_bytes(&self.data_dir)
            .map_err(|_| TorrentCoreError::Storage)?;
        let quota = int_setting(&self.db, "stream_cache_quota_bytes")?;
        Ok(StorageStatus {
            data_dir_free_bytes: free,
            stream_cache_quota_bytes: u64::try_from(quota).unwrap_or(0),
        })
    }

    /// Applies the wifi-only policy to the running session (BAB 13.2). On cellular or offline
    /// it pauses every active torrent and remembers which ones it paused. When the link is back
    /// it resumes exactly those. Torrents the user paused stay paused. Returns whether the
    /// policy holds transfers now. Call it after [`Self::notify_network_state`].
    pub async fn apply_network_policy(&self) -> Result<bool, TorrentCoreError> {
        let wifi_only = bool_setting(&self.db, "wifi_only")?;
        let hold = self.is_paused_by_network_policy(wifi_only)?;
        let Some(session) = locked(&self.session)?.clone() else {
            return Ok(hold);
        };
        if hold {
            let already_held = !locked(&self.policy_paused)?.is_empty();
            if already_held {
                return Ok(true);
            }
            let mut held = Vec::new();
            for hash in session.info_hashes() {
                let paused = session
                    .is_paused(&hash)
                    .map_err(|e| crate::engine_err(&e))?;
                if !paused {
                    session
                        .pause(&hash)
                        .await
                        .map_err(|e| crate::engine_err(&e))?;
                    held.push(hash);
                }
            }
            if !held.is_empty() {
                *locked(&self.policy_paused)? = held;
                self.emit(CoreEvent::NetworkPolicyChanged { paused: true });
            }
        } else {
            let held = std::mem::take(&mut *locked(&self.policy_paused)?);
            if !held.is_empty() {
                for hash in held {
                    if session.info_hashes().contains(&hash) {
                        session
                            .unpause(&hash)
                            .await
                            .map_err(|e| crate::engine_err(&e))?;
                    }
                }
                self.emit(CoreEvent::NetworkPolicyChanged { paused: false });
            }
        }
        Ok(hold)
    }

    /// Re-applies the effective download cap to every torrent in the session.
    pub(crate) fn reapply_download_limits(&self) -> Result<(), TorrentCoreError> {
        let Some(session) = locked(&self.session)?.clone() else {
            return Ok(());
        };
        for hash in session.info_hashes() {
            self.apply_download_limit(&session, &hash)?;
        }
        Ok(())
    }

    /// Sets the engine cap for one torrent: the smaller of its own cap and the global cap.
    pub(crate) fn apply_download_limit(
        &self,
        session: &torrent_engine::adapter::Engine,
        hash: &str,
    ) -> Result<(), TorrentCoreError> {
        let per_torrent = locked(&self.download_limits)?.get(hash).copied();
        let global = int_setting(&self.db, "global_max_dl_bps")?;
        let global = u64::try_from(global).unwrap_or(0);
        let limit = governor::effective_download_limit(per_torrent, global);
        // The engine replaces both caps at once, so the upload cap is passed along.
        let per_upload = locked(&self.upload_limits)?.get(hash).copied();
        let ul_setting = int_setting(&self.db, "global_max_ul_bps")?;
        let global_ul = u64::try_from(ul_setting).unwrap_or(0);
        let upload = governor::effective_upload_limit(per_upload, global_ul);
        session
            .set_speed_limits(hash, limit, upload)
            .map_err(|e| crate::engine_err(&e))
    }
}
