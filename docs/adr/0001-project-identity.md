# ADR-0001: Project identity

- Status: Accepted (M0)
- Owner: AGENT-CORE

## Context
The engine needs a brand name that is original, short, easy to say, and free of conflicts with
existing projects. The Master Prompt (BAB 2 / ADR-0001 section) forbids the names
`rqbit`, `HyperStream`, `Maglev`, `Rivulet`, `Ventic`, `Mister Download Manager`, `Orion`.

## Decision
- Brand / application name: **Alirin** (Indonesian: "flow / current").
- Android `applicationId`: **`id.alirin.torrent`** (owned by the Android UI; recorded here for the Status Board).
- Rust library names: `torrent-*` crates (unchanged, internal). Public FFI library name: `libtorrent_ffi.so`.
- Windows executable/product name: `Alirin`.
- License of our code: Apache-2.0. Third-party code is kept under its own license (see `NOTICE-CORE.md`).

## Consequences
- The brand must not be used by any reference project. A search of the reference repos (see
  `docs/core-audit.md`) found no `Alirin` identifier.
- Changing the brand or `applicationId` later is a breaking change and needs an Issue labelled
  `handoff:core-to-ui` + `contract-change`.
