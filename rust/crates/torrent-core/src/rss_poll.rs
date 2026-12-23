//! RSS polling (BAB 11). A feed is fetched under the SSRF guard with its stored validators,
//! parsed, filtered, and stored. Matches with `auto_mode = download` start a torrent when the
//! feed has `auto_start` on. The first poll of a feed only records its items: it never starts
//! downloads, so adding a feed with a long back catalogue does not flood the queue.

use std::collections::HashSet;
use std::time::Duration;

use torrent_db::rss::{self, RssFeedRow, SeenItemRow};
use torrent_rss::{FeedItem, FilterRule};

use crate::events::CoreEvent;
use crate::{TorrentCoreError, TorrentEngine, db_err, now_ms};

/// Longest wait for one feed, from connect to the last body byte (BAB 11).
const FEED_TIMEOUT: Duration = Duration::from_secs(torrent_rss::FEED_TIMEOUT_SECS);
/// Longest title kept for an item. Titles come from the feed and are shown to the user.
const MAX_TITLE_CHARS: usize = 300;

/// An item that is not a duplicate, with the result of the feed's filter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Planned {
    pub item: FeedItem,
    pub matched: bool,
}

/// Whether a feed is due at `now_ms`. Disabled feeds are never due. A feed never polled is due.
/// The interval is clamped to the minimum (BAB 11).
/// The interval is multiplied by `scale` (2 in the background, 1 in front).
pub(crate) fn is_due(row: &RssFeedRow, now_ms: i64, scale: u64) -> bool {
    if !row.is_enabled {
        return false;
    }
    let requested = u64::try_from(row.poll_interval_secs).unwrap_or(0);
    let base = torrent_rss::effective_poll_interval_secs(requested);
    let interval_secs = base.saturating_mul(scale);
    let interval_ms = i64::try_from(interval_secs.saturating_mul(1000)).unwrap_or(i64::MAX);
    match row.last_poll_at_ms {
        None => true,
        Some(last) => now_ms.saturating_sub(last) >= interval_ms,
    }
}

/// Drops items that are already known, or that repeat an earlier item of the same feed, and
/// marks the rest as matched or not. Only the first `MAX_ITEMS_PER_POLL` items are looked at.
pub(crate) fn plan_items(
    items: Vec<FeedItem>,
    filter: &FilterRule,
    seen_guids: &HashSet<String>,
    known_hashes: &HashSet<String>,
) -> Vec<Planned> {
    let mut batch_guids: HashSet<String> = HashSet::new();
    items
        .into_iter()
        .take(torrent_rss::MAX_ITEMS_PER_POLL)
        .filter(|item| {
            !torrent_rss::is_duplicate(item, seen_guids, known_hashes)
                && batch_guids.insert(item.guid.clone())
        })
        .map(|item| {
            let matched = filter.matches(&item);
            Planned { item, matched }
        })
        .collect()
}

fn filter_for(row: &RssFeedRow) -> Result<FilterRule, TorrentCoreError> {
    FilterRule::new(
        row.include_pattern.as_deref(),
        row.exclude_pattern.as_deref(),
        row.min_size_bytes.and_then(|v| u64::try_from(v).ok()),
        row.max_size_bytes.and_then(|v| u64::try_from(v).ok()),
    )
    .map_err(|_| TorrentCoreError::InvalidInput("filter pattern".to_owned()))
}

/// The item as stored. The link is the page link, or the enclosure when there is no link.
fn stored_item(feed_id: &str, planned: &Planned, now: i64) -> SeenItemRow {
    let item = &planned.item;
    SeenItemRow {
        feed_id: feed_id.to_owned(),
        item_guid: item.guid.clone(),
        info_hash_hex: item.info_hash_hex.clone(),
        title: item.title.chars().take(MAX_TITLE_CHARS).collect(),
        link_or_magnet: item
            .link
            .clone()
            .or_else(|| item.enclosure_url.clone())
            .unwrap_or_default(),
        size_bytes: item.size_bytes.and_then(|v| i64::try_from(v).ok()),
        matched_rule: planned.matched,
        // Feed dates are not parsed in this release, so the publish time stays unset.
        published_at_ms: None,
        seen_at_ms: now,
    }
}

impl TorrentEngine {
    /// Polls one feed now, whatever its schedule. Returns how many new items were stored. A
    /// failure is recorded on the feed (`last_error`) and returned.
    pub async fn poll_rss_feed_now(&self, id: &str) -> Result<u32, TorrentCoreError> {
        let row = rss::get_feed(&self.db, id)
            .map_err(db_err)?
            .ok_or(TorrentCoreError::NotFound)?;
        self.poll_feed(&row).await
    }

    /// Polls every enabled feed whose interval has passed. Needs a running session, since
    /// matches can start torrents. One failing feed does not stop the others. Returns the new
    /// items stored across all feeds.
    pub async fn poll_due_rss_feeds(&self) -> Result<u32, TorrentCoreError> {
        self.session()?;
        let now = now_ms();
        let rows = rss::list_feeds(&self.db).map_err(db_err)?;
        let mut total = 0u32;
        let scale = self.poll_scale();
        for row in rows.iter().filter(|row| is_due(row, now, scale)) {
            if let Ok(stored) = self.poll_feed(row).await {
                total = total.saturating_add(stored);
            }
        }
        Ok(total)
    }

    async fn poll_feed(&self, row: &RssFeedRow) -> Result<u32, TorrentCoreError> {
        let now = now_ms();
        let proxy = self.active_proxy()?;
        let mut validators: Vec<(&str, String)> = Vec::new();
        if let Some(etag) = &row.last_etag {
            validators.push(("If-None-Match", etag.clone()));
        }
        if let Some(modified) = &row.last_modified {
            validators.push(("If-Modified-Since", modified.clone()));
        }
        let fetch = torrent_webseed::feed::fetch_feed(
            &row.url,
            proxy,
            &validators,
            torrent_rss::MAX_FEED_BYTES,
        );
        let response = match tokio::time::timeout(FEED_TIMEOUT, fetch).await {
            Ok(Ok(response)) => response,
            Ok(Err(_)) => return self.fail_poll(row, now, "fetch failed"),
            Err(_) => return self.fail_poll(row, now, "timeout"),
        };
        if response.status == 304 {
            rss::record_poll(&self.db, &row.id, now, None, None, None).map_err(db_err)?;
            self.emit(CoreEvent::RssChanged);
            return Ok(0);
        }
        if response.status != 200 {
            let reason = format!("HTTP status {}", response.status);
            return self.fail_poll(row, now, &reason);
        }
        let etag = response.header("ETag").map(str::to_owned);
        let modified = response.header("Last-Modified").map(str::to_owned);
        let items = match torrent_rss::parse_feed(&response.body) {
            Ok(items) => items,
            Err(_) => return self.fail_poll(row, now, "feed is not RSS or Atom"),
        };
        let filter = match filter_for(row) {
            Ok(filter) => filter,
            Err(_) => return self.fail_poll(row, now, "filter pattern is invalid"),
        };
        let seen = rss::seen_guids(&self.db, &row.id).map_err(db_err)?;
        let known = rss::known_info_hashes(&self.db).map_err(db_err)?;
        let planned = plan_items(items, &filter, &seen, &known);

        // The first poll is a baseline: items are recorded, nothing starts.
        let baseline = row.last_poll_at_ms.is_none();
        let may_start = !baseline && row.auto_start && row.auto_mode == "download";
        let mut stored = 0u32;
        let mut to_start: Vec<String> = Vec::new();
        for entry in &planned {
            let record = stored_item(&row.id, entry, now);
            if rss::insert_seen_item(&self.db, &record).map_err(db_err)? {
                stored = stored.saturating_add(1);
                let hash = entry
                    .item
                    .info_hash_hex
                    .as_ref()
                    .filter(|_| may_start && entry.matched);
                if let Some(hash) = hash {
                    to_start.push(hash.clone());
                }
            }
        }
        for hash in to_start {
            // A torrent that cannot start does not fail the poll. The item stays recorded.
            let _ = self
                .add_magnet(&format!("magnet:?xt=urn:btih:{hash}"))
                .await;
        }
        rss::record_poll(
            &self.db,
            &row.id,
            now,
            etag.as_deref(),
            modified.as_deref(),
            None,
        )
        .map_err(db_err)?;
        self.emit(CoreEvent::RssChanged);
        Ok(stored)
    }

    /// Records a failed poll on the feed and returns a network error. The reason never holds
    /// the URL, the proxy or the response body.
    fn fail_poll(&self, row: &RssFeedRow, now: i64, reason: &str) -> Result<u32, TorrentCoreError> {
        rss::record_poll(&self.db, &row.id, now, None, None, Some(reason)).map_err(db_err)?;
        self.emit(CoreEvent::RssChanged);
        Err(TorrentCoreError::Network)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(guid: &str, title: &str, hash: Option<&str>, size: Option<u64>) -> FeedItem {
        FeedItem {
            guid: guid.to_owned(),
            title: title.to_owned(),
            link: None,
            enclosure_url: None,
            size_bytes: size,
            info_hash_hex: hash.map(str::to_owned),
            pub_date: None,
        }
    }

    fn row(last_poll: Option<i64>, enabled: bool, interval: i64) -> RssFeedRow {
        RssFeedRow {
            id: "feed-1".to_owned(),
            title: "t".to_owned(),
            url: "https://example.com/rss".to_owned(),
            is_enabled: enabled,
            poll_interval_secs: interval,
            include_pattern: None,
            exclude_pattern: None,
            min_size_bytes: None,
            max_size_bytes: None,
            target_dir: None,
            auto_mode: "download".to_owned(),
            auto_start: true,
            last_etag: None,
            last_modified: None,
            last_poll_at_ms: last_poll,
            last_error: None,
            created_at_ms: 0,
        }
    }

    #[test]
    fn a_feed_is_due_by_its_clamped_interval() {
        let never_polled = row(None, true, 60);
        assert!(is_due(&never_polled, 1_000, 1));
        // 60 s requested, clamped to 300 s: not due after 299 s, due at 300 s.
        let polled = row(Some(1_000_000), true, 60);
        assert!(!is_due(&polled, 1_000_000 + 299_000, 1));
        assert!(is_due(&polled, 1_000_000 + 300_000, 1));
        assert!(!is_due(&row(None, false, 300), 0, 1));
        // In the background the interval doubles.
        assert!(!is_due(&polled, 1_000_000 + 300_000, 2));
        assert!(is_due(&polled, 1_000_000 + 600_000, 2));
    }

    #[test]
    fn duplicates_by_guid_or_hash_are_dropped_and_matches_marked() {
        let hash_a = "a".repeat(40);
        let hash_b = "b".repeat(40);
        let items = vec![
            feed("g1", "Show 01 1080p", Some(&hash_a), Some(900)),
            feed("g2", "Show 02 720p", None, Some(400)),
            feed("g3", "Show 03 1080p", Some(&hash_b), Some(1500)),
            feed("g1", "Show 01 again", None, None),
        ];
        let seen: HashSet<String> = ["g2".to_owned()].into_iter().collect();
        let known: HashSet<String> = [hash_b.clone()].into_iter().collect();
        let filter = FilterRule::new(Some("1080p"), None, None, Some(1000)).unwrap();
        let planned = plan_items(items, &filter, &seen, &known);
        let guids: Vec<(&str, bool)> = planned
            .iter()
            .map(|p| (p.item.guid.as_str(), p.matched))
            .collect();
        // g2 is seen, g3 is known by hash, g1 repeats: only the first g1 remains, and it matches.
        assert_eq!(guids, vec![("g1", true)]);
    }

    #[test]
    fn at_most_the_item_limit_is_planned() {
        let items: Vec<FeedItem> = (0..250)
            .map(|i| feed(&format!("g{i}"), "x", None, None))
            .collect();
        let filter = FilterRule::new(None, None, None, None).unwrap();
        let planned = plan_items(items, &filter, &HashSet::new(), &HashSet::new());
        assert_eq!(planned.len(), torrent_rss::MAX_ITEMS_PER_POLL);
    }

    #[test]
    fn stored_title_is_capped() {
        let long = "x".repeat(MAX_TITLE_CHARS + 50);
        let planned = Planned {
            item: feed("g", &long, None, None),
            matched: false,
        };
        let stored = stored_item("feed-1", &planned, 5);
        assert_eq!(stored.title.chars().count(), MAX_TITLE_CHARS);
        assert_eq!(stored.seen_at_ms, 5);
    }

    fn engine_in_temp(name: &str) -> (crate::TorrentEngine, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("alirin-rss-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let engine = crate::TorrentEngine::new(crate::CoreConfig {
            data_dir: dir.clone(),
            tls: crate::TlsMode::WebpkiRoots,
        })
        .unwrap();
        (engine, dir)
    }

    #[tokio::test]
    async fn a_feed_on_a_private_address_is_refused_and_the_failure_is_kept() {
        let (engine, dir) = engine_in_temp("ssrf");
        let id = engine
            .add_rss_feed("http://127.0.0.1:9/feed.xml", "local", 300)
            .unwrap();
        let err = engine.poll_rss_feed_now(&id).await.unwrap_err();
        assert_eq!(err, TorrentCoreError::Network);
        let feed = engine.list_rss_feeds().unwrap().remove(0);
        assert_eq!(feed.last_error.as_deref(), Some("fetch failed"));
        assert!(feed.last_poll_at_ms.is_some());
        assert_eq!(
            engine.poll_rss_feed_now("feed-missing").await,
            Err(TorrentCoreError::NotFound)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn due_polling_needs_a_running_session() {
        let (engine, dir) = engine_in_temp("not-started");
        engine
            .add_rss_feed("https://example.com/feed.xml", "public", 300)
            .unwrap();
        assert_eq!(
            engine.poll_due_rss_feeds().await,
            Err(TorrentCoreError::NotStarted)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
