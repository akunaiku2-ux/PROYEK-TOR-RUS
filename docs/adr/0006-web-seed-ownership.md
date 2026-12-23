# ADR-0006: Web seed ownership and URL guard

- Status: Accepted (M2)
- Owner: AGENT-CORE
- Relates to: ADR-0002 (rqbit fork), BAB 8 (`torrent-webseed`), CORE-HC-09 (no GPL code)

## Context
BEP 19 web seeds come from `.torrent` `url-list` fields, from magnet `ws=` parameters, and from
feeds. All of them come from untrusted sources. A web seed URL can point at loopback, a LAN
router, or a cloud metadata address (SSRF). The pinned fork (ADR-0002) already has native web
seed support: `SessionOptions::web_seed_filter` is asked about every web seed before it is used,
and the fork fetches pieces with its own HTTP client and checks them against their hashes.

The fork's filter is synchronous and receives only the URL. It cannot resolve DNS or pin addresses,
and it cannot be given verified bytes from outside. So the fork's piece picker cannot be driven by
our `fetch_piece`.

## Decision
1. **We own the URL policy.** `torrent-webseed::ssrf_guard` is the only place that decides which
   web seed URLs may be used.
   - `url_passes_static_checks` (sync, no DNS) runs as `web_seed_filter` in `torrent-engine`.
     It refuses non-HTTP(S) schemes, embedded credentials, non-public IP literals, `localhost`,
     and `.local`, `.localhost`, `.internal` names.
   - `validate_and_pin_url` (async, DNS) and redirect re-validation (≤ 5 hops) run in the
     `torrent-webseed` fetch path, which is used for direct web seed piece fetches and for
     `xs=`/`.torrent` downloads.
2. **Our fetcher is the fallback, not the scheduler.** `torrent-webseed::fetch_piece` fetches a
   piece with BEP 19 range rules, pinned addresses, and SHA-1 verification. The engine calls it
   for pieces missing for 60 s (`webseed_fallback`) and stores the result with
   `TorrentStateLive::store_verified_piece` (rust/patches/0001). The engine refuses a piece that is
   complete or in flight.
3. **The fork's native fetch stays on**, but only for URLs that pass rule 1. This keeps the
   behaviour of the pinned fork and adds our policy on top.

## Consequences
- A web seed is refused before any connection if its literal host is private or local.
- **Gap closed (M2, ADR-0002 revision):** the fork's native web seed path accepts only public IP
  literals (`ssrf_guard::native_web_seed_allowed`, used as `web_seed_filter` and for redirects). A
  hostname therefore never reaches the fork's resolver. Hostnames are fetched by the fallback
  (`torrent-engine::webseed_fallback`) through `fetch_piece`, which resolves once, validates every
  address, and pins the connection to the validated addresses (rule 2). Redirects are refused.
  Limit: with an HTTP proxy the proxy resolves the name itself, so pinning does not apply there.
- **Previous gap (kept for history):** the fork resolves DNS
  itself, so a public hostname that later resolves to a private address (DNS rebinding) is not
  caught by the sync filter. Options: a DNS policy in the fork's HTTP client (needs a fork change,
  so ADR-0002 must be revised), or disabling native web seeds (`web_seed_filter` returning `false`
  for all names).
- Verified-bytes injection into the fork (needed for rule 2) is not confirmed to exist. It must be
  checked in the fork before M2 closes.
- Tests: `torrent-webseed` unit tests for the static checks, and the existing SSRF and mock HTTP
  tests. Nothing in this ADR needs network access in CI.

## M2 completion note

- The fallback runs for `ws=`, `xs=` and `url-list` sources, armed by every add path (ADR-0002,
  "M2 completion"). It does not replace the fork's native path. Both use the same guard.
- Limit kept as stated above: with an HTTP proxy, pinning does not apply, because the proxy
  resolves the name. SOCKS5 with pinned addresses sends the checked IP to the proxy.

