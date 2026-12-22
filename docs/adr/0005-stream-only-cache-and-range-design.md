# ADR-0005: Stream-only cache and HTTP Range design

- Status: Accepted (M0), implemented in M2
- Owner: AGENT-CORE

## Decision
- The streaming server (`torrent-stream`) binds **only to `127.0.0.1:0`** (ephemeral port) and
  requires a **32-hex CSPRNG token** (16 random bytes, hex encoded) in the URL path (CORE-HC-12).
- Range requests follow RFC 9110: closed (`a-b`), open (`a-`), suffix (`-n`). Multi-range returns
  `416` or the first range only; the decision is recorded when M2 is implemented.
- **Progress is taken from verified pieces only**, never from on-disk file size (CORE-HC-13).
- "Stream-only" mode keeps downloaded pieces in a temp cache under the app data directory, evicted by
  LRU with a byte budget. A file can be "kept" (promoted out of the cache) by the user.
- Seeking cancels the in-flight piece request of the old position and prioritises the pieces that
  cover the new position (plus container warm-up pieces for MP4 `moov` / MKV head and tail).

## Consequences
- The loopback server is not reachable from other devices; the token prevents other local processes
  from reading the stream without knowing the URL.
- Exact cache-eviction rules are tested in M2 with mock servers.
