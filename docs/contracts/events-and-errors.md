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
`EngineEvent` is delivered through a throttled broadcaster (150–250 ms per torrent). M0 defines the
enum only:

- `TorrentAdded { id: u64 }`
- `TorrentProgress { id: u64, verified_bytes: u64, total_bytes: u64 }` (verified pieces only, HC-13)
- `TorrentStateChanged { id: u64, state: TorrentState }`
- `TorrentError { id: u64, code: u32 }`

Events never carry file contents, tokens, or peer IP addresses.
