# Kronis

A local-first, multiuser-capable personal exocortex: a distributed node–edge knowledge graph (`cr-sqlite` + `iroh`), contiguous 24×7 time logging, passive smartwatch telemetry, and evidence-based activity inference.

## Workspace Layout

- `crates/kronis-core` — SQLite + `cr-sqlite` graph kernel (`nodes`, `edges`, `type_registry`), `Person` / `Device` / `Space` identity, day-one ontology pack, contiguous 24×7 `TimeBlock` engine, and `time-scheduler` JSON importer.
- `crates/kronis-sync` — Ed25519 node identity, Space capability authorization, `iroh` P2P replication, and Google OAuth PKCE bootstrap.
- `crates/kronis-telemetry-hub` — TCP `:11210` length-framed telemetry receiver (schema 1 & 2, signed batches) persisting raw events to JSONL.
- `crates/kronis-ai` — Windowing, feature extraction, versioned `ActivityCluster`s, multi-channel evidence fusion, and local energy-head inference.
- `crates/kronis-cli` — Headless CLI for running the hub, importing `time-scheduler` history, and inspecting the graph.
- `apps/kronis-desktop` — Tauri v2 + Vue 3 (Options API) desktop & Android app.
- `android/watch-probe` — Thin Kotlin Wear OS telemetry collector for OnePlus Watch 2R (`OPWWE234`).
