# Events and errors (M0 draft)

## Errors
`TorrentCoreError` (in `torrent-core`, `thiserror`). Stable codes, never renumbered:

| Code | Variant | Meaning |
|---|---|---|
| 1001 | `InvalidConfig` | a `CoreConfig` field is invalid |
| 1002 | `UnsupportedTls` | requested `TlsMode` is not available on this build |
| 2001 | `InvalidInput` | a magnet, URL, path or regex was rejected |
| 2002 | `NotFound` | torrent id or file id does not exist |
| 3001 | `Storage` | disk error (no path in the message) |
| 4001 | `Network` | network error (no IP in the message) |
| 9001 | `Internal` | a panic was caught at the boundary, or a bug |

## Events
`torrent-core` sends `CoreEvent` on a broadcast channel (`subscribe()`). The UniFFI layer forwards the same
events as `AppEvent` to the platform listener. Events are sent when something changes. They carry ids and
flags only, never file contents, tokens, paths or peer addresses.

- `SessionStarted`, `SessionStopped`
- `TorrentAdded { id }`, `TorrentRemoved { id }`, `TorrentPaused { id }`, `TorrentResumed { id }`
- `NetworkStateChanged(state)`, `NetworkPolicyChanged { paused }`
- `SettingChanged { key }`, `ProxyChanged`, `RssChanged`
- `TorrentsTick { torrents }`: every torrent's summary (id, paused, finished, progress and total bytes,
  live peers), sent every 200 ms while a subscriber listens. It is the throttled progress stream the M0
  draft called `TorrentProgress`. Ids stay strings (info hashes), not `u64`.

A subscriber that falls behind skips old events and should re-read state.
