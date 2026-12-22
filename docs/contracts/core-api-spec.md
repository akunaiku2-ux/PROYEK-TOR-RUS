# Core API spec (M0 contract, v0.1.0)

This file is the contract between `AGENT-CORE` and `AGENT-UI`. Changing a name, type or meaning is a
breaking change: open an Issue labelled `handoff:core-to-ui` + `contract-change` before merging.

## Crates and their public surface

| Crate | Public surface at v0.1.0 | Consumer |
|---|---|---|
| `torrent-core` | `TorrentEngine` facade, `CoreConfig`, `TlsMode`, DTOs, `TorrentCoreError`, `EngineEvent` | `windows/` (in-process), `torrent-ffi` |
| `torrent-ffi` | UniFFI surface mirroring `torrent-core` (see `uniffi-contract.md`) | `app-android/` |
| others | internal to `torrent-core` | none |

## v0.1.0 facade (signatures fixed; bodies are stubs until M3)

```rust
pub struct CoreConfig { pub data_dir: std::path::PathBuf, pub tls: TlsMode }
pub enum TlsMode { WebpkiRoots, PlatformVerifier }
pub struct TorrentEngine { /* private */ }
impl TorrentEngine {
    pub fn new(config: CoreConfig) -> Result<Self, TorrentCoreError>;
    pub fn engine_version(&self) -> String;   // "torrent-core <crate ver> / rqbit 9.1.0 @088b5c98"
}
```

At M0 `TorrentEngine::new` only validates the config and returns a typed error for
`TlsMode::PlatformVerifier` (not yet supported). No function panics.

## Rules
- No type from `librqbit`, `rusqlite`, `reqwest`, `axum`, or `hyper` appears in these signatures (BAB 13).
- Paths are passed as UTF-8 strings across FFI; invalid UTF-8 is an error, not a panic.
- All numeric DTO fields that can be large use `u64`; the FFI never receives a 50 000-element JSON array.
- Versioning: semver on `core-contract-v<MAJOR.MINOR.PATCH>`; M0 tag is `core-contract-v0.1.0`.
