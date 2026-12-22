# AGENTS.md

This repository has two agents. Read the file for your role first:

- **AGENT-CORE** (Rust engine, `rust/`): see [`AGENTS-CORE.md`](AGENTS-CORE.md).
- **AGENT-UI** (Android and Windows apps, `app-android/`, `windows/`): see `AGENTS-UI.md` (owned by AGENT-UI).

Shared rules:
- Build and test run in GitHub Actions only.
- Commits: `<type>(<scope>): [CORE]` or `[UI]`, imperative, max 72 characters, no AI co-author trailers.
- PR titles start with `[AGENT-CORE]` or `[AGENT-UI]`. Labels: `agent:core` / `agent:ui`.
- Coordination lives in the Status Board Issue (`[COORDINATION] Status Board — AGENT-CORE & AGENT-UI`).
- Cross-agent changes use `handoff:core-to-ui` / `handoff:ui-to-core`; breaking contract changes also use `contract-change`.
