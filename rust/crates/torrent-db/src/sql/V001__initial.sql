-- ============================================================================
-- V001__initial.sql — Torrent & Streaming Engine Local Ledger
-- Target: SQLite >= 3.54.1 (rusqlite >= 0.43.0 bundled)
-- ============================================================================

CREATE TABLE IF NOT EXISTS schema_migrations (
    version         INTEGER PRIMARY KEY,
    name            TEXT    NOT NULL,
    checksum_sha256 TEXT    NOT NULL,
    applied_at_ms   INTEGER NOT NULL
) STRICT;

-- 1. Daftar utama torrent & HTTP downloads yang dikelola sesi
CREATE TABLE IF NOT EXISTS torrents (
    id                      TEXT    PRIMARY KEY,          -- UUIDv4 lokal stabil
    rqbit_id                INTEGER,                      -- ID internal runtime saat sesi aktif (nullable)
    info_hash_hex           TEXT    NOT NULL UNIQUE,      -- v1 40-hex atau v2 64-hex (lowercase)
    v2_info_hash_hex        TEXT,                         -- BEP 52 hybrid torrent v2 hash jika ada
    name                    TEXT    NOT NULL,
    source_kind             TEXT    NOT NULL CHECK (source_kind IN ('magnet', 'torrent_file')),
    magnet_uri              TEXT,                         -- disimpan tanpa PII sensitif
    torrent_file_blob_path  TEXT,                         -- salinan .torrent untuk re-add/recovery bersih
    save_dir                TEXT    NOT NULL,
    run_mode                TEXT    NOT NULL CHECK (run_mode IN ('download', 'stream_only')),
    state                   TEXT    NOT NULL CHECK (state IN (
                                'initializing', 'fetching_metadata', 'checking',
                                'downloading', 'streaming', 'seeding',
                                'paused', 'completed', 'error'
                            )),
    is_private              INTEGER NOT NULL DEFAULT 0 CHECK (is_private IN (0, 1)),
    sequential              INTEGER NOT NULL DEFAULT 1 CHECK (sequential IN (0, 1)),
    no_seed                 INTEGER NOT NULL DEFAULT 0 CHECK (no_seed IN (0, 1)),
    mse_mode                TEXT    NOT NULL DEFAULT 'enabled' CHECK (mse_mode IN ('disabled', 'enabled', 'forced')),
    share_ratio_limit       REAL,                         -- NULL = tak terbatas; mis. 1.0 = berhenti di rasio 1.0
    seed_time_limit_secs    INTEGER,                      -- NULL = tak terbatas
    seeding_elapsed_secs    INTEGER NOT NULL DEFAULT 0,
    total_bytes             INTEGER NOT NULL DEFAULT 0,
    selected_bytes          INTEGER NOT NULL DEFAULT 0,
    verified_bytes          INTEGER NOT NULL DEFAULT 0,   -- BUKAN fs::metadata().len()!
    uploaded_bytes          INTEGER NOT NULL DEFAULT 0,
    piece_count             INTEGER NOT NULL DEFAULT 0,
    piece_length_bytes      INTEGER NOT NULL DEFAULT 0,
    max_dl_bps              INTEGER,                      -- NULL = ikuti batas global
    max_ul_bps              INTEGER,                      -- NULL = ikuti batas global
    error_code              TEXT,
    error_message           TEXT,
    needs_recheck           INTEGER NOT NULL DEFAULT 0 CHECK (needs_recheck IN (0, 1)),
    auto_delete_on_close    INTEGER NOT NULL DEFAULT 0 CHECK (auto_delete_on_close IN (0, 1)),
    added_at_ms             INTEGER NOT NULL,
    completed_at_ms         INTEGER,
    last_active_at_ms       INTEGER NOT NULL
) STRICT;

CREATE INDEX IF NOT EXISTS idx_torrents_state ON torrents(state);
CREATE INDEX IF NOT EXISTS idx_torrents_mode ON torrents(run_mode);
CREATE INDEX IF NOT EXISTS idx_torrents_last_active ON torrents(last_active_at_ms DESC);

-- 2. Daftar file per torrent (mendukung selective download & prioritas per file)
CREATE TABLE IF NOT EXISTS torrent_files (
    torrent_id      TEXT    NOT NULL REFERENCES torrents(id) ON DELETE CASCADE,
    file_index      INTEGER NOT NULL,
    relative_path   TEXT    NOT NULL,                     -- sudah disanitasi anti '../'!
    display_name    TEXT    NOT NULL,
    size_bytes      INTEGER NOT NULL DEFAULT 0,
    byte_offset     INTEGER NOT NULL DEFAULT 0,           -- offset dalam payload gabungan torrent
    priority        TEXT    NOT NULL DEFAULT 'normal' CHECK (priority IN ('skip', 'low', 'normal', 'high')),
    verified_bytes  INTEGER NOT NULL DEFAULT 0,
    media_kind      TEXT    NOT NULL DEFAULT 'other' CHECK (media_kind IN ('video', 'audio', 'subtitle', 'image', 'archive', 'other')),
    mime_type       TEXT    NOT NULL DEFAULT 'application/octet-stream',
    PRIMARY KEY (torrent_id, file_index)
) STRICT;

CREATE INDEX IF NOT EXISTS idx_torrent_files_media ON torrent_files(torrent_id, media_kind);

-- 3. Piece Journal Ledger (Mitigasi eksplisit bug librqbit #735 & #773!)
CREATE TABLE IF NOT EXISTS piece_journal (
    torrent_id          TEXT    PRIMARY KEY REFERENCES torrents(id) ON DELETE CASCADE,
    piece_count         INTEGER NOT NULL,
    piece_length_bytes  INTEGER NOT NULL,
    verified_bitmask    BLOB    NOT NULL,                 -- 1 bit per piece (ceil(piece_count / 8) byte)
    last_completed_idx  INTEGER,
    in_flight_hint_blob BLOB,                             -- opsional indeks piece yang aktif tepat sebelum pause
    dirty_since_flush   INTEGER NOT NULL DEFAULT 0 CHECK (dirty_since_flush IN (0, 1)),
    last_flushed_at_ms  INTEGER NOT NULL
) STRICT;

-- 4. Tracker per torrent (mendukung edit live + status announce)
CREATE TABLE IF NOT EXISTS torrent_trackers (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    torrent_id          TEXT    NOT NULL REFERENCES torrents(id) ON DELETE CASCADE,
    url                 TEXT    NOT NULL,
    tier                INTEGER NOT NULL DEFAULT 0,
    is_custom           INTEGER NOT NULL DEFAULT 0 CHECK (is_custom IN (0, 1)),
    is_enabled          INTEGER NOT NULL DEFAULT 1 CHECK (is_enabled IN (0, 1)),
    last_status         TEXT,
    last_seeders        INTEGER,
    last_leechers       INTEGER,
    last_error          TEXT,
    last_announce_at_ms INTEGER,
    UNIQUE (torrent_id, url)
) STRICT;

-- 5. Web Seeds BEP 19 (url-list & magnet ws=)
CREATE TABLE IF NOT EXISTS torrent_webseeds (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    torrent_id      TEXT    NOT NULL REFERENCES torrents(id) ON DELETE CASCADE,
    url             TEXT    NOT NULL,
    is_enabled      INTEGER NOT NULL DEFAULT 1 CHECK (is_enabled IN (0, 1)),
    fail_count      INTEGER NOT NULL DEFAULT 0,
    cooldown_until_ms INTEGER,
    bytes_fetched   INTEGER NOT NULL DEFAULT 0,
    last_error      TEXT,
    UNIQUE (torrent_id, url)
) STRICT;

-- 6. Cache Stream-Only & Disk Budget LRU
CREATE TABLE IF NOT EXISTS stream_cache_entries (
    id                  TEXT    PRIMARY KEY,
    torrent_id          TEXT    NOT NULL REFERENCES torrents(id) ON DELETE CASCADE,
    file_index          INTEGER NOT NULL,
    local_path          TEXT    NOT NULL,
    allocated_bytes     INTEGER NOT NULL DEFAULT 0,       -- byte terverifikasi aktual yang menempati disk
    keep_pinned         INTEGER NOT NULL DEFAULT 0 CHECK (keep_pinned IN (0, 1)),
    active_handles      INTEGER NOT NULL DEFAULT 0,       -- >0 = sedang ditonton, DILARANG dieviksi LRU!
    last_accessed_at_ms INTEGER NOT NULL,
    created_at_ms       INTEGER NOT NULL,
    UNIQUE (torrent_id, file_index)
) STRICT;

CREATE INDEX IF NOT EXISTS idx_stream_cache_lru
    ON stream_cache_entries(keep_pinned, active_handles, last_accessed_at_ms ASC);

-- 7. Riwayat pemutaran & Continue Watching
CREATE TABLE IF NOT EXISTS playback_history (
    media_key           TEXT    PRIMARY KEY,              -- "<info_hash_hex>:<file_index>" atau "http:<id>"
    torrent_id          TEXT,
    file_index          INTEGER,
    title               TEXT    NOT NULL,
    duration_ms         INTEGER NOT NULL DEFAULT 0,
    position_ms         INTEGER NOT NULL DEFAULT 0,
    completed           INTEGER NOT NULL DEFAULT 0 CHECK (completed IN (0, 1)),
    selected_subtitle   TEXT,
    selected_audio      TEXT,
    playback_speed      REAL    NOT NULL DEFAULT 1.0,
    updated_at_ms       INTEGER NOT NULL
) STRICT;

CREATE INDEX IF NOT EXISTS idx_playback_recent ON playback_history(updated_at_ms DESC);

-- 8. RSS / Atom Feeds & Auto-Download Rules
CREATE TABLE IF NOT EXISTS rss_feeds (
    id                  TEXT    PRIMARY KEY,
    title               TEXT    NOT NULL,
    url                 TEXT    NOT NULL UNIQUE,
    is_enabled          INTEGER NOT NULL DEFAULT 1 CHECK (is_enabled IN (0, 1)),
    poll_interval_secs  INTEGER NOT NULL DEFAULT 1800,    -- minimal 300 detik (anti-hammer!)
    include_pattern     TEXT,                             -- regex atau glob
    exclude_pattern     TEXT,
    min_size_bytes      INTEGER,
    max_size_bytes      INTEGER,
    target_dir          TEXT,
    auto_mode           TEXT    NOT NULL DEFAULT 'download' CHECK (auto_mode IN ('notify_only', 'download', 'stream_only')),
    auto_start          INTEGER NOT NULL DEFAULT 1 CHECK (auto_start IN (0, 1)),
    last_etag           TEXT,
    last_modified       TEXT,
    last_poll_at_ms     INTEGER,
    last_error          TEXT,
    created_at_ms       INTEGER NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS rss_seen_items (
    feed_id         TEXT    NOT NULL REFERENCES rss_feeds(id) ON DELETE CASCADE,
    item_guid       TEXT    NOT NULL,
    info_hash_hex   TEXT,
    title           TEXT    NOT NULL,
    link_or_magnet  TEXT    NOT NULL,
    size_bytes      INTEGER,
    matched_rule    INTEGER NOT NULL DEFAULT 0 CHECK (matched_rule IN (0, 1)),
    published_at_ms INTEGER,
    seen_at_ms      INTEGER NOT NULL,
    PRIMARY KEY (feed_id, item_guid)
) STRICT;

-- 9. Companion Direct HTTP/HTTPS Segmented Downloads
CREATE TABLE IF NOT EXISTS http_downloads (
    id                  TEXT    PRIMARY KEY,
    url                 TEXT    NOT NULL,
    final_url           TEXT,
    file_name           TEXT    NOT NULL,
    save_dir            TEXT    NOT NULL,
    temp_part_path      TEXT    NOT NULL,
    total_bytes         INTEGER,                          -- NULL jika chunked tanpa Content-Length
    downloaded_bytes    INTEGER NOT NULL DEFAULT 0,
    accept_ranges       INTEGER NOT NULL DEFAULT 0 CHECK (accept_ranges IN (0, 1)),
    etag                TEXT,
    last_modified       TEXT,
    expected_sha256     TEXT,
    expected_blake3     TEXT,
    connections         INTEGER NOT NULL DEFAULT 4 CHECK (connections BETWEEN 1 AND 16),
    custom_headers_json TEXT,                             -- redacted di logger!
    state               TEXT    NOT NULL CHECK (state IN (
                            'queued', 'probing', 'downloading', 'paused',
                            'verifying', 'completed', 'error', 'cancelled'
                        )),
    error_message       TEXT,
    added_at_ms         INTEGER NOT NULL,
    completed_at_ms     INTEGER,
    updated_at_ms       INTEGER NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS http_segments (
    download_id     TEXT    NOT NULL REFERENCES http_downloads(id) ON DELETE CASCADE,
    segment_index   INTEGER NOT NULL,
    range_start     INTEGER NOT NULL,
    range_end       INTEGER NOT NULL,                     -- inklusif
    current_offset  INTEGER NOT NULL,
    state           TEXT    NOT NULL CHECK (state IN ('pending', 'running', 'done', 'error')),
    PRIMARY KEY (download_id, segment_index)
) STRICT;

-- 10. Proxy Profiles
CREATE TABLE IF NOT EXISTS proxies (
    id              TEXT    PRIMARY KEY,
    label           TEXT    NOT NULL,
    kind            TEXT    NOT NULL CHECK (kind IN ('socks5', 'socks5h', 'http')),
    host            TEXT    NOT NULL,
    port            INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
    username        TEXT,
    password_sealed BLOB,                                 -- disensor di log!
    is_active       INTEGER NOT NULL DEFAULT 0 CHECK (is_active IN (0, 1)),
    last_latency_ms INTEGER,
    last_error      TEXT,
    last_checked_ms INTEGER,
    created_at_ms   INTEGER NOT NULL
) STRICT;

-- 11. Settings Key-Value (validasi tipe di lapisan Rust repo/settings.rs)
CREATE TABLE IF NOT EXISTS app_settings (
    key             TEXT    PRIMARY KEY,
    value_json      TEXT    NOT NULL,
    updated_at_ms   INTEGER NOT NULL
) STRICT;

-- 12. Default seed settings netral & konservatif (tanpa tracker/sumber ilegal!)
INSERT OR IGNORE INTO app_settings (key, value_json, updated_at_ms) VALUES
    ('stream_cache_quota_bytes', '4294967296', 0),        -- 4 GiB default untuk Stream-Only
    ('default_run_mode', '"download"', 0),
    ('global_max_dl_bps', '0', 0),                        -- 0 = unlimited
    ('global_max_ul_bps', '0', 0),
    ('no_seed_default', 'false', 0),
    ('wifi_only', 'false', 0),
    ('enable_dht', 'true', 0),
    ('enable_pex', 'true', 0),
    ('enable_lsd', 'true', 0),
    ('enable_upnp', 'true', 0),
    ('enable_utp', 'false', 0),                           -- default false sesuai rqbit 9.1.0!
    ('mse_mode', '"enabled"', 0),
    ('listen_port', '0', 0),                              -- 0 = auto random high port
    ('sequential_default', 'true', 0),
    ('privacy_mask_peer_ips_in_logs', 'true', 0),
    ('max_concurrent_torrents', '3', 0),
    ('webseed_enabled', 'true', 0);
