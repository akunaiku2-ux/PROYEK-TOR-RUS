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
   piece with BEP 19 range rules, pinned addresses, and SHA-1 verification. It is called for
   stalled pieces, but only once the engine has an API to accept verified bytes for a piece.
   Until then it is tested in isolation and is not wired into the engine.
3. **The fork's native fetch stays on**, but only for URLs that pass rule 1. This keeps the
   behaviour of the pinned fork and adds our policy on top.

## Consequences
- A web seed is refused before any connection if its literal host is private or local.
- **Known gap (must be closed or accepted before `core-ready-v1.0.0`):** the fork resolves DNS
  itself, so a public hostname that later resolves to a private address (DNS rebinding) is not
  caught by the sync filter. Options: a DNS policy in the fork's HTTP client (needs a fork change,
  so ADR-0002 must be revised), or disabling native web seeds (`web_seed_filter` returning `false`
  for all names).
- Verified-bytes injection into the fork (needed for rule 2) is not confirmed to exist. It must be
  checked in the fork before M2 closes.
- Tests: `torrent-webseed` unit tests for the static checks, and the existing SSRF and mock HTTP
  tests. Nothing in this ADR needs network access in CI.
