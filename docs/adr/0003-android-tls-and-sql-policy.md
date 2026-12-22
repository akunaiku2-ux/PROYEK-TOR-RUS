# ADR-0003: Android TLS strategy and SQLite policy

- Status: Accepted (M0)
- Owner: AGENT-CORE

## Decision: TLS
- Every HTTP client uses **rustls** (`rust-tls`), never OpenSSL (CORE-HC-05). `default-features = false`
  is set on `librqbit`, `reqwest`, and any other crate that offers `default-tls`.
- **Android (`arm64-v8a`) root store: `webpki-roots` (Mozilla bundle), explicitly configured.**
  We do not depend on `rustls-platform-verifier` for Android in M0. Reason: it panics with
  "Expect rustls-platform-verifier to be initialized" unless the JNI context was initialised
  (CORE-HC-06), and the FFI layer cannot guarantee that before the first request.
- Windows and desktop: rustls with the same `webpki-roots` store, so behaviour is identical across
  platforms and no OS trust store is read in M0.
- `torrent-core` exposes `TlsMode::WebpkiRoots` (default). `TlsMode::PlatformVerifier` is reserved and
  returns a typed error until the JNI initialisation path is implemented and tested on a device.
- `reqwest` TLS is configured through `SessionOptions::configure_http_client` (librqbit) and an
  explicit `reqwest::ClientBuilder` in `torrent-http`/`torrent-webseed`.

## Decision: SQLite
- `rusqlite >= 0.43.0` with `bundled` (SQLite >= 3.54.1). Required by RUSTSEC-2026-0459 (CORE-HC-07).
- CI asserts the resolved `libsqlite3-sys` version >= 0.39.1 once `torrent-db` lands (M1).
- Migrations are embedded SQL, applied in `BEGIN IMMEDIATE ... COMMIT`, with a checksum in
  `schema_migrations`.

## Consequences
- Revisit TLS in M5 with a real Android device run; the decision is then either confirmed or superseded.
