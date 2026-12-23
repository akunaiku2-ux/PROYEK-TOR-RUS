//! Tracker lists read from a magnet link or a `.torrent` file (BAB 7). The engine fixes the
//! trackers at add time, so the list is read here and passed back to the engine when it changes.

use url::Url;

/// Most trackers kept for one torrent.
pub const MAX_TRACKERS: usize = 64;
/// Longest tracker URL accepted.
pub const MAX_TRACKER_CHARS: usize = 2048;
/// Deepest bencode nesting read. Real `.torrent` files nest about four levels.
const MAX_DEPTH: usize = 16;

/// A tracker the engine can announce to: `http`, `https` or `udp`, with a host and no
/// credentials.
pub fn is_valid_tracker(raw: &str) -> bool {
    if raw.len() > MAX_TRACKER_CHARS {
        return false;
    }
    match Url::parse(raw) {
        Ok(url) => {
            matches!(url.scheme(), "http" | "https" | "udp")
                && url.host().is_some()
                && url.username().is_empty()
                && url.password().is_none()
        }
        Err(_) => false,
    }
}

/// The `tr=` trackers of a magnet link. Invalid and repeated ones are dropped, the order is kept.
pub fn magnet_trackers(uri: &str) -> Vec<String> {
    let Ok(url) = Url::parse(uri) else {
        return Vec::new();
    };
    let raw: Vec<String> = url
        .query_pairs()
        .filter(|pair| pair.0 == "tr")
        .map(|pair| pair.1.into_owned())
        .collect();
    unique_valid(raw)
}

/// The trackers of a `.torrent` file: `announce` first, then every tier of `announce-list`.
/// Empty when the bytes do not parse as a torrent dictionary.
pub fn torrent_trackers(bytes: &[u8]) -> Vec<String> {
    let mut reader = Reader {
        data: bytes,
        pos: 0,
    };
    let Some(Value::Dict(top)) = reader.value(0) else {
        return Vec::new();
    };
    let mut raw = Vec::new();
    if let Some(Value::Bytes(announce)) = get(&top, b"announce") {
        raw.push(String::from_utf8_lossy(announce).into_owned());
    }
    if let Some(Value::List(tiers)) = get(&top, b"announce-list") {
        for tier in tiers {
            let Value::List(items) = tier else {
                continue;
            };
            for item in items {
                if let Value::Bytes(url) = item {
                    raw.push(String::from_utf8_lossy(url).into_owned());
                }
            }
        }
    }
    unique_valid(raw)
}

fn unique_valid(raw: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tracker in raw {
        if out.len() >= MAX_TRACKERS {
            break;
        }
        if is_valid_tracker(&tracker) && !out.contains(&tracker) {
            out.push(tracker);
        }
    }
    out
}

/// One bencoded value. Integers are not kept, only skipped.
enum Value<'a> {
    Bytes(&'a [u8]),
    Int,
    List(Vec<Value<'a>>),
    Dict(Vec<(&'a [u8], Value<'a>)>),
}

fn get<'v, 'a>(entries: &'v [(&'a [u8], Value<'a>)], key: &[u8]) -> Option<&'v Value<'a>> {
    entries.iter().find(|(k, _)| *k == key).map(|(_, v)| v)
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn value(&mut self, depth: usize) -> Option<Value<'a>> {
        if depth > MAX_DEPTH {
            return None;
        }
        match *self.data.get(self.pos)? {
            b'i' => {
                let end = self.find(b'e')?;
                self.pos = end + 1;
                Some(Value::Int)
            }
            b'l' => {
                self.pos += 1;
                let mut items = Vec::new();
                while *self.data.get(self.pos)? != b'e' {
                    items.push(self.value(depth + 1)?);
                }
                self.pos += 1;
                Some(Value::List(items))
            }
            b'd' => {
                self.pos += 1;
                let mut entries = Vec::new();
                while *self.data.get(self.pos)? != b'e' {
                    let key = self.bytes()?;
                    let value = self.value(depth + 1)?;
                    entries.push((key, value));
                }
                self.pos += 1;
                Some(Value::Dict(entries))
            }
            b'0'..=b'9' => Some(Value::Bytes(self.bytes()?)),
            _ => None,
        }
    }

    fn find(&self, byte: u8) -> Option<usize> {
        self.data[self.pos..]
            .iter()
            .position(|b| *b == byte)
            .map(|i| self.pos + i)
    }

    /// A length-prefixed byte string such as `4:spam`.
    fn bytes(&mut self) -> Option<&'a [u8]> {
        let colon = self.find(b':')?;
        let len: usize = std::str::from_utf8(&self.data[self.pos..colon])
            .ok()?
            .parse()
            .ok()?;
        let start = colon + 1;
        let end = start.checked_add(len)?;
        let out = self.data.get(start..end)?;
        self.pos = end;
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bencoded string of `text`.
    fn s(text: &str) -> String {
        format!("{}:{}", text.len(), text)
    }

    #[test]
    fn only_http_https_and_udp_trackers_with_a_host_pass() {
        assert!(is_valid_tracker("udp://t.test:80/announce"));
        assert!(is_valid_tracker("https://t.test/announce"));
        assert!(!is_valid_tracker("ftp://t.test/announce"));
        assert!(!is_valid_tracker("https://user:pw@t.test/announce"));
        assert!(!is_valid_tracker("not a url"));
    }

    #[test]
    fn magnet_trackers_keep_order_and_drop_bad_entries() {
        let uri = "magnet:?xt=urn:btih:00&tr=udp%3A%2F%2Ft.test%3A80\
                   &tr=http%3A%2F%2Fa.test%2Fann&tr=ftp%3A%2F%2Fbad&tr=udp%3A%2F%2Ft.test%3A80";
        assert_eq!(
            magnet_trackers(uri),
            vec!["udp://t.test:80".to_owned(), "http://a.test/ann".to_owned()]
        );
    }

    #[test]
    fn torrent_trackers_read_announce_and_announce_list() {
        let inner = format!("l{}{}e", s("udp://t.test:80"), s("http://a.test/ann"));
        let tiers = format!("l{inner}e");
        let body = format!(
            "d{}{}{}{}4:infod6:lengthi1eee",
            s("announce"),
            s("https://first.test/ann"),
            s("announce-list"),
            tiers
        );
        assert_eq!(
            torrent_trackers(body.as_bytes()),
            vec![
                "https://first.test/ann".to_owned(),
                "udp://t.test:80".to_owned(),
                "http://a.test/ann".to_owned(),
            ]
        );
    }

    #[test]
    fn broken_bencode_gives_no_trackers() {
        assert!(torrent_trackers(b"not a torrent").is_empty());
        assert!(torrent_trackers(b"d8:announce99:short").is_empty());
        assert!(torrent_trackers(b"").is_empty());
    }
}
