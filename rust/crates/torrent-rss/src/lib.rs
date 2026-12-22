//! RSS 2.0 / Atom 1.0 feed parsing and auto-download rules (Master Prompt BAB 11).
//!
//! This crate is pure logic: no network and no disk. The caller fetches the feed through the
//! guarded HTTP client (timeout, [`FEED_TIMEOUT_SECS`], `ssrf_guard`) and passes the body here.
//! The parser is a small, bounded XML reader: DOCTYPE and entity declarations are refused, so
//! entity expansion attacks are impossible by construction.

use std::collections::HashSet;

use regex::{Regex, RegexBuilder};

/// Maximum feed body size accepted from the network (BAB 11).
pub const MAX_FEED_BYTES: usize = 5 * 1024 * 1024;
/// Items processed per poll; the rest of the feed is ignored (BAB 11).
pub const MAX_ITEMS_PER_POLL: usize = 200;
/// Minimum interval between polls of one feed (BAB 11).
pub const MIN_POLL_INTERVAL_SECS: u64 = 300;
/// Request timeout for one poll (BAB 11).
pub const FEED_TIMEOUT_SECS: u64 = 20;
/// Compiled-regex size limit. The `regex` crate is linear-time, so there is no catastrophic
/// backtracking; the limit only bounds memory for hostile patterns.
pub const REGEX_SIZE_LIMIT: usize = 256 * 1024;

const MAX_DEPTH: usize = 64;
const MAX_ATTRIBUTES: usize = 64;
const MAX_URL_LEN: usize = 2048;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RssError {
    #[error("feed body exceeds 5 MiB")]
    TooLarge,
    #[error("feed is not valid RSS 2.0 or Atom 1.0: {0}")]
    Malformed(&'static str),
    #[error("filter pattern is invalid or too large")]
    InvalidPattern,
    #[error("feed URL must be an http or https URL without credentials")]
    InvalidUrl,
}

/// One feed entry that matched the structural requirements (it has an identity).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedItem {
    /// Stable identity: `guid`, Atom `id`, or the link/enclosure as fallback.
    pub guid: String,
    pub title: String,
    pub link: Option<String>,
    pub enclosure_url: Option<String>,
    pub size_bytes: Option<u64>,
    /// Lowercase 40-hex BitTorrent v1 info hash, when the feed provides one.
    pub info_hash_hex: Option<String>,
    pub pub_date: Option<String>,
}

/// What to do with a matching item (BAB 11, "Mode aksi").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RssAction {
    NotifyOnly,
    Download,
    StreamOnly,
}

#[derive(Debug, Default)]
struct Node {
    name: String,
    attrs: Vec<(String, String)>,
    text: String,
    children: Vec<Node>,
}

impl Node {
    fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }

    fn child_text(&self, name: &str) -> Option<String> {
        self.child(name)
            .map(|c| c.text.trim().to_owned())
            .filter(|s| !s.is_empty())
    }

    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

/// Parses an RSS 2.0 or Atom 1.0 body into at most [`MAX_ITEMS_PER_POLL`] items.
///
/// Items without any identity (no guid, id, link or enclosure) are skipped.
pub fn parse_feed(body: &[u8]) -> Result<Vec<FeedItem>, RssError> {
    if body.len() > MAX_FEED_BYTES {
        return Err(RssError::TooLarge);
    }
    let text = std::str::from_utf8(body).map_err(|_| RssError::Malformed("body is not UTF-8"))?;
    let document = parse_document(text)?;
    let has_root = document
        .children
        .iter()
        .any(|c| c.name == "rss" || c.name == "feed");
    if !has_root {
        return Err(RssError::Malformed("root element is neither rss nor feed"));
    }
    let mut nodes = Vec::new();
    collect_items(&document, &mut nodes);
    Ok(nodes
        .into_iter()
        .take(MAX_ITEMS_PER_POLL)
        .filter_map(item_from_node)
        .collect())
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn push_text(stack: &mut [Node], text: &str) {
    if let Some(top) = stack.last_mut() {
        top.text.push_str(text);
    }
}

/// Builds a tree from the token stream. The returned node is a synthetic document root.
fn parse_document(src: &str) -> Result<Node, RssError> {
    let mut stack = vec![Node::default()];
    let mut rest = src;
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            push_text(&mut stack, &unescape(rest));
            break;
        };
        if lt > 0 {
            push_text(&mut stack, &unescape(&rest[..lt]));
        }
        rest = &rest[lt..];
        if let Some(body) = rest.strip_prefix("<![CDATA[") {
            let end = body
                .find("]]>")
                .ok_or(RssError::Malformed("unterminated CDATA"))?;
            // CDATA is literal text: it is not unescaped.
            push_text(&mut stack, &body[..end]);
            rest = &body[end + 3..];
        } else if let Some(body) = rest.strip_prefix("<!--") {
            let end = body
                .find("-->")
                .ok_or(RssError::Malformed("unterminated comment"))?;
            rest = &body[end + 3..];
        } else if rest.starts_with("<?") {
            let end = rest
                .find("?>")
                .ok_or(RssError::Malformed("unterminated processing instruction"))?;
            rest = &rest[end + 2..];
        } else if rest.starts_with("<!") {
            return Err(RssError::Malformed("DOCTYPE and declarations are refused"));
        } else {
            let end = tag_end(rest).ok_or(RssError::Malformed("unterminated tag"))?;
            let inner = &rest[1..end];
            rest = &rest[end + 1..];
            if let Some(close) = inner.strip_prefix('/') {
                let name = local(close.trim());
                if stack.len() <= 1 {
                    return Err(RssError::Malformed("closing tag without opening tag"));
                }
                let node = stack
                    .pop()
                    .ok_or(RssError::Malformed("closing tag without opening tag"))?;
                if node.name != name {
                    return Err(RssError::Malformed("mismatched closing tag"));
                }
                let parent = stack
                    .last_mut()
                    .ok_or(RssError::Malformed("closing tag without opening tag"))?;
                parent.children.push(node);
            } else {
                let self_closing = inner.ends_with('/');
                let body = inner.trim_end_matches('/');
                let split = body.find(char::is_whitespace).unwrap_or(body.len());
                let raw_name = &body[..split];
                if raw_name.is_empty() {
                    return Err(RssError::Malformed("empty tag name"));
                }
                let node = Node {
                    name: local(raw_name).to_owned(),
                    attrs: parse_attributes(&body[split..])?,
                    text: String::new(),
                    children: Vec::new(),
                };
                if self_closing {
                    let parent = stack
                        .last_mut()
                        .ok_or(RssError::Malformed("element outside document"))?;
                    parent.children.push(node);
                } else {
                    if stack.len() > MAX_DEPTH {
                        return Err(RssError::Malformed("elements nested too deeply"));
                    }
                    stack.push(node);
                }
            }
        }
    }
    if stack.len() != 1 {
        return Err(RssError::Malformed("unclosed element"));
    }
    stack.pop().ok_or(RssError::Malformed("empty document"))
}

/// Index of the `>` that closes the tag starting at `s[0] == '<'`, ignoring quoted attributes.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (i, c) in s.char_indices().skip(1) {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None => match c {
                '"' | '\'' => quote = Some(c),
                '>' => return Some(i),
                _ => {}
            },
        }
    }
    None
}

fn parse_attributes(mut src: &str) -> Result<Vec<(String, String)>, RssError> {
    let mut out = Vec::new();
    loop {
        src = src.trim_start();
        if src.is_empty() {
            break;
        }
        let eq = src
            .find('=')
            .ok_or(RssError::Malformed("attribute without value"))?;
        let name = local(src[..eq].trim()).to_owned();
        let after = src[eq + 1..].trim_start();
        let quote = after
            .chars()
            .next()
            .filter(|c| *c == '"' || *c == '\'')
            .ok_or(RssError::Malformed("unquoted attribute value"))?;
        let body = &after[1..];
        let end = body
            .find(quote)
            .ok_or(RssError::Malformed("unterminated attribute value"))?;
        out.push((name, unescape(&body[..end])));
        if out.len() > MAX_ATTRIBUTES {
            return Err(RssError::Malformed("too many attributes"));
        }
        src = &body[end + 1..];
    }
    Ok(out)
}

/// Decodes the five predefined entities and numeric references. Unknown entities are kept.
fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let decoded = after
            .find(';')
            .filter(|semi| *semi <= 10)
            .and_then(|semi| decode_entity(&after[..semi]).map(|c| (c, semi)));
        match decoded {
            Some((c, semi)) => {
                out.push(c);
                rest = &after[semi + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn decode_entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let number = name.strip_prefix('#')?;
            let code: u32 = if let Some(hex) = number.strip_prefix(['x', 'X']) {
                u32::from_str_radix(hex, 16).ok()?
            } else {
                number.parse().ok()?
            };
            char::from_u32(code)
        }
    }
}

fn collect_items<'a>(node: &'a Node, out: &mut Vec<&'a Node>) {
    for child in &node.children {
        if child.name == "item" || child.name == "entry" {
            out.push(child);
        } else {
            collect_items(child, out);
        }
    }
}

fn parse_u64(s: &str) -> Option<u64> {
    s.trim().parse::<u64>().ok()
}

fn normalize_info_hash(s: &str) -> Option<String> {
    let s = s.trim();
    if s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(s.to_ascii_lowercase())
    } else {
        None
    }
}

fn item_from_node(node: &Node) -> Option<FeedItem> {
    let mut link = node.child_text("link");
    let mut atom_alternate = None;
    let mut enclosure_url = None;
    let mut size_bytes = None;

    // Atom: <link rel="alternate|enclosure" href="..."/>
    for l in node.children.iter().filter(|c| c.name == "link") {
        if let Some(href) = l.attr("href") {
            match l.attr("rel").unwrap_or("alternate") {
                "enclosure" => {
                    enclosure_url = Some(href.to_owned());
                    size_bytes = l.attr("length").and_then(parse_u64);
                }
                "alternate" => atom_alternate = Some(href.to_owned()),
                _ => {}
            }
        }
    }
    if link.is_none() {
        link = atom_alternate;
    }

    // RSS 2.0: <enclosure url="..." length="..."/> overrides Atom enclosure links.
    if let Some(enc) = node.child("enclosure").filter(|e| e.attr("url").is_some()) {
        enclosure_url = enc.attr("url").map(str::to_owned);
        size_bytes = enc.attr("length").and_then(parse_u64).or(size_bytes);
    }

    let mut info_hash_hex = None;
    for c in &node.children {
        match c.name.as_str() {
            "infoHash" => info_hash_hex = info_hash_hex.or_else(|| normalize_info_hash(&c.text)),
            "size" => size_bytes = size_bytes.or_else(|| parse_u64(&c.text)),
            // Torznab: <torznab:attr name="infohash" value="..."/>
            "attr" => match (c.attr("name"), c.attr("value")) {
                (Some("infohash"), Some(v)) => {
                    info_hash_hex = info_hash_hex.or_else(|| normalize_info_hash(v));
                }
                (Some("size"), Some(v)) => size_bytes = size_bytes.or_else(|| parse_u64(v)),
                _ => {}
            },
            _ => {}
        }
    }

    let guid = node
        .child_text("guid")
        .or_else(|| node.child_text("id"))
        .or_else(|| link.clone())
        .or_else(|| enclosure_url.clone())?;

    Some(FeedItem {
        guid,
        title: node.child_text("title").unwrap_or_default(),
        link,
        enclosure_url,
        size_bytes,
        info_hash_hex,
        pub_date: node
            .child_text("pubDate")
            .or_else(|| node.child_text("published"))
            .or_else(|| node.child_text("updated")),
    })
}

/// Include/exclude title patterns and a size window (BAB 11, "Mesin Aturan Filter").
#[derive(Debug)]
pub struct FilterRule {
    include: Option<Regex>,
    exclude: Option<Regex>,
    min_size_bytes: Option<u64>,
    max_size_bytes: Option<u64>,
}

fn title_matches(pattern: &Option<Regex>, title: &str) -> bool {
    pattern.as_ref().is_some_and(|re| re.is_match(title))
}

fn compile_pattern(pattern: Option<&str>) -> Result<Option<Regex>, RssError> {
    pattern
        .filter(|p| !p.is_empty())
        .map(|p| {
            RegexBuilder::new(p)
                .size_limit(REGEX_SIZE_LIMIT)
                .case_insensitive(true)
                .build()
                .map_err(|_| RssError::InvalidPattern)
        })
        .transpose()
}

impl FilterRule {
    pub fn new(
        include: Option<&str>,
        exclude: Option<&str>,
        min_size_bytes: Option<u64>,
        max_size_bytes: Option<u64>,
    ) -> Result<Self, RssError> {
        Ok(Self {
            include: compile_pattern(include)?,
            exclude: compile_pattern(exclude)?,
            min_size_bytes,
            max_size_bytes,
        })
    }

    /// Title patterns are case-insensitive. A size window needs the item to report a size.
    pub fn matches(&self, item: &FeedItem) -> bool {
        if self.include.is_some() && !title_matches(&self.include, &item.title) {
            return false;
        }
        if title_matches(&self.exclude, &item.title) {
            return false;
        }
        if self.min_size_bytes.is_some() || self.max_size_bytes.is_some() {
            let Some(size) = item.size_bytes else {
                return false;
            };
            if self.min_size_bytes.is_some_and(|min| size < min) {
                return false;
            }
            if self.max_size_bytes.is_some_and(|max| size > max) {
                return false;
            }
        }
        true
    }
}

/// Deduplication (BAB 11): an item is known when its `(feed, guid)` was seen, or when its info
/// hash is already in the torrents table. The caller supplies both sets for one feed.
pub fn is_duplicate(
    item: &FeedItem,
    seen_guids: &HashSet<String>,
    known_info_hashes: &HashSet<String>,
) -> bool {
    if seen_guids.contains(&item.guid) {
        return true;
    }
    item.info_hash_hex
        .as_ref()
        .is_some_and(|hash| known_info_hashes.contains(hash))
}

/// Poll interval after clamping to the 300 s minimum.
pub fn effective_poll_interval_secs(requested: u64) -> u64 {
    requested.max(MIN_POLL_INTERVAL_SECS)
}

/// Structural check of a feed URL before it is handed to the guarded HTTP client.
/// Only `http`/`https`, no credentials, no whitespace, bounded length.
pub fn validate_feed_url(url: &str) -> Result<(), RssError> {
    if url.len() > MAX_URL_LEN || url.chars().any(char::is_whitespace) {
        return Err(RssError::InvalidUrl);
    }
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(RssError::InvalidUrl);
    }
    let Some(idx) = url.find("://") else {
        return Err(RssError::InvalidUrl);
    };
    let authority = url[idx + 3..].split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(RssError::InvalidUrl);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RSS: &str = r#"<?xml version="1.0"?>
<rss version="2.0" xmlns:nyaa="https://nyaa.si/xmlns/nyaa" xmlns:torznab="http://torznab.com/schemas/2015/feed">
<channel><title>feed</title>
<item>
  <title>Show S01E01 1080p</title>
  <link>https://example.org/view/1</link>
  <guid isPermaLink="false">g-1</guid>
  <pubDate>Mon, 01 Jan 2026 00:00:00 +0000</pubDate>
  <enclosure url="https://example.org/dl/1.torrent" length="1500000000" type="application/x-bittorrent"/>
  <nyaa:infoHash>0123456789ABCDEF0123456789abcdef01234567</nyaa:infoHash>
</item>
<item>
  <title><![CDATA[Show &amp; more <raw>]]></title>
  <guid>g-2</guid>
  <torznab:attr name="size" value="700"/>
  <torznab:attr name="infohash" value="FEDCBA9876543210FEDCBA9876543210FEDCBA98"/>
</item>
</channel></rss>"#;

    const ATOM: &str = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>a</title>
<entry><title>Ep 2</title><id>tag:x:2</id><updated>2026-01-02T00:00:00Z</updated>
<link rel="alternate" href="https://ex.org/2"/>
<link rel="enclosure" href="https://ex.org/2.torrent" length="42"/></entry></feed>"#;

    #[test]
    fn parses_rss_items_with_cdata_and_torznab_fields() {
        let items = parse_feed(RSS.as_bytes()).unwrap();
        assert_eq!(items.len(), 2);
        let first = &items[0];
        assert_eq!(first.guid, "g-1");
        assert_eq!(first.title, "Show S01E01 1080p");
        assert_eq!(first.link.as_deref(), Some("https://example.org/view/1"));
        assert_eq!(first.size_bytes, Some(1_500_000_000));
        assert_eq!(
            first.info_hash_hex.as_deref(),
            Some("0123456789abcdef0123456789abcdef01234567")
        );
        assert_eq!(
            first.pub_date.as_deref(),
            Some("Mon, 01 Jan 2026 00:00:00 +0000")
        );
        let second = &items[1];
        assert_eq!(second.title, "Show &amp; more <raw>");
        assert_eq!(second.size_bytes, Some(700));
        assert_eq!(
            second.info_hash_hex.as_deref(),
            Some("fedcba9876543210fedcba9876543210fedcba98")
        );
    }

    #[test]
    fn parses_atom_entries() {
        let items = parse_feed(ATOM.as_bytes()).unwrap();
        assert_eq!(items.len(), 1);
        let entry = &items[0];
        assert_eq!(entry.guid, "tag:x:2");
        assert_eq!(entry.link.as_deref(), Some("https://ex.org/2"));
        assert_eq!(
            entry.enclosure_url.as_deref(),
            Some("https://ex.org/2.torrent")
        );
        assert_eq!(entry.size_bytes, Some(42));
        assert_eq!(entry.pub_date.as_deref(), Some("2026-01-02T00:00:00Z"));
    }

    #[test]
    fn refuses_doctype_and_entity_declarations() {
        let xml = r#"<!DOCTYPE rss [<!ENTITY a "b">]><rss><channel></channel></rss>"#;
        assert!(parse_feed(xml.as_bytes()).is_err());
    }

    #[test]
    fn rejects_bodies_over_five_mib() {
        let body = vec![b' '; MAX_FEED_BYTES + 1];
        assert_eq!(parse_feed(&body), Err(RssError::TooLarge));
    }

    #[test]
    fn rejects_documents_that_are_not_feeds() {
        assert!(matches!(
            parse_feed(b"<html><body></body></html>"),
            Err(RssError::Malformed(_))
        ));
        assert!(parse_feed(b"<rss><channel><item><title>x</title>").is_err());
    }

    #[test]
    fn processes_at_most_two_hundred_items_per_poll() {
        let items: String = (0..250)
            .map(|i| format!("<item><title>t{i}</title><guid>g{i}</guid></item>"))
            .collect();
        let xml = format!("<rss><channel>{items}</channel></rss>");
        assert_eq!(
            parse_feed(xml.as_bytes()).unwrap().len(),
            MAX_ITEMS_PER_POLL
        );
    }

    #[test]
    fn skips_items_without_identity() {
        let xml = "<rss><channel><item><title>no id</title></item></channel></rss>";
        assert!(parse_feed(xml.as_bytes()).unwrap().is_empty());
    }

    fn item(title: &str, size: Option<u64>) -> FeedItem {
        FeedItem {
            guid: format!("guid-{title}"),
            title: title.to_owned(),
            link: None,
            enclosure_url: None,
            size_bytes: size,
            info_hash_hex: None,
            pub_date: None,
        }
    }

    #[test]
    fn include_and_exclude_patterns_are_case_insensitive() {
        let rule = FilterRule::new(Some("show s01"), Some("CAM"), None, None).unwrap();
        assert!(rule.matches(&item("Show S01E02 720p", None)));
        assert!(!rule.matches(&item("Show S01E02 CAM", None)));
        assert!(!rule.matches(&item("Show S02E01", None)));
    }

    #[test]
    fn size_window_requires_a_reported_size() {
        let rule = FilterRule::new(None, None, Some(100), Some(1000)).unwrap();
        assert!(rule.matches(&item("a", Some(500))));
        assert!(!rule.matches(&item("a", Some(50))));
        assert!(!rule.matches(&item("a", Some(5000))));
        assert!(!rule.matches(&item("a", None)));
    }

    #[test]
    fn invalid_patterns_are_rejected() {
        assert_eq!(
            FilterRule::new(Some("("), None, None, None).unwrap_err(),
            RssError::InvalidPattern
        );
    }

    #[test]
    fn duplicates_by_guid_or_known_info_hash() {
        let mut it = item("x", None);
        let mut seen = HashSet::new();
        let mut known = HashSet::new();
        assert!(!is_duplicate(&it, &seen, &known));
        seen.insert(it.guid.clone());
        assert!(is_duplicate(&it, &seen, &known));

        let mut other = item("y", None);
        other.info_hash_hex = Some("a".repeat(40));
        known.insert("a".repeat(40));
        assert!(is_duplicate(&other, &HashSet::new(), &known));
        it.info_hash_hex = None;
        assert!(!is_duplicate(&it, &HashSet::new(), &known));
    }

    #[test]
    fn poll_interval_is_clamped_to_five_minutes() {
        assert_eq!(effective_poll_interval_secs(60), 300);
        assert_eq!(effective_poll_interval_secs(900), 900);
    }

    #[test]
    fn feed_urls_must_be_plain_http_or_https() {
        assert!(validate_feed_url("https://example.org/feed.xml?x=1").is_ok());
        assert!(validate_feed_url("ftp://example.org/feed.xml").is_err());
        assert!(validate_feed_url("https://user:pw@example.org/feed.xml").is_err());
        assert!(validate_feed_url("https:///feed.xml").is_err());
        assert!(validate_feed_url("https://exa mple.org/").is_err());
    }
}
