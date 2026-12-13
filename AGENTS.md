# Kronis — Agent & Engineering Rules

Kronis is a local-first, multiuser-capable personal exocortex: a distributed node-edge knowledge graph (`cr-sqlite` over `iroh`), passive smartwatch/device telemetry, contiguous 24×7 time logging, and low-friction inference designed to **reduce cognitive load** during Dr-42's MD Pathology residency and INI-SS exam sprint.

## Hard Constraints

1. **Offline-first, no central server, no cloud:** `iroh` P2P transport + local SQLite (`cr-sqlite`). Google OAuth is only a first-login bootstrap for a deterministic `user_hash` (`sha256(sub)`), cached locally forever after.
2. **Only `cr-sqlite` owns CRDT merging:** Never re-implement hand-rolled row-level LWW SQL merges. Use soft `deleted` tombstones; never hard-delete replicated rows.
3. **Contiguous 24×7 time model:** Residents do not live on neat midnight-to-midnight diurnal cycles. `TimeBlock` nodes store exact `[start_ms, end_ms]` (`end_ms = null` while active) and must **never** be artificially split at `00:00:00` in storage. Only UI renderers clip intervals to a viewport (24h `SemiClock` + sunrise/sunset circadian markers).
4. **Raw telemetry never enters the CRDT graph:** 50–100 Hz watch IMU streams stay in local JSONL/time stores. Only derived objects (`SensorSession`, `ActivityCluster`, `ActivityInference`, `Context`, `TimeBlock`, `MicroLabel`) enter `nodes`/`edges`.
5. **Absence of digital signal is evidence:** Analog activity (microscope, FNAC, physical books, clinical rounds, workouts, woodworking) is first-class. Every `ActivityInference` node must carry an `evidence` array.
6. **Hospital data hygiene:** Never store patient names, IDs, case numbers, diagnosis text, or raw EMR content in the graph. Clinical procedures are logged strictly by category/activity type.
7. **AI ceiling (3.8 GB VRAM):** No generative LLM in the hot local loop. Use pretrained embeddings + energy/decision scoring (`suppress` / `propose` / `assert`) over typed ontology choices; keep larger models (Gemma 4 / Qwen 4) out-of-band as optional batch narrators.
8. **Vue 3 Options API only:** All Vue components in `apps/kronis-desktop` **must** use the classic Options API (`export default defineComponent({ data(), computed, methods, mounted() })`). Do **not** use `<script setup>` or Composition API.
9. **Thin Kotlin watch collector:** `android/watch-probe` uses plain Kotlin + `SensorManager` + `FOREGROUND_SERVICE_HEALTH` (`android.useAndroidX=false`). No Android Studio required; build via Gradle CLI + `adb`.
10. **Host environment:** Primary dev host is Fedora Linux 44 using system packages (`dnf5` when needed). NixOS/Arch machines are accessed only via SSH when explicitly coordinated.

## Workspace Layout

- `crates/kronis-core`: SQLite + `cr-sqlite` kernel (`nodes`, `edges`, `type_registry`), UUIDv7 IDs, `Person`/`Device`/`Space`, day-one ontology pack, contiguous `TimeBlock` operations (`start`, `next`, `split`, `adjust`), and `time-scheduler` JSON importer.
- `crates/kronis-sync`: Ed25519 device identity (`node.key`), space-scoped capability auth, `iroh` peer transport, and Google OAuth PKCE bootstrap.
- `crates/kronis-telemetry-hub`: TCP `:11210` length-framed ingestion (`[4-byte BE len][UTF-8 JSON]`) accepting schema 1 (`samples`) and schema 2 (`events`), Ed25519 signature verification, and `telemetry/<owner>/<device>/<day>.jsonl` persistence.
- `crates/kronis-ai`: Windowing (2/5/10 s), feature extraction, versioned `ActivityCluster`s, multi-channel evidence fusion, and Phase-2 energy-head inference.
- `crates/kronis-cli`: CLI binary for running the hub, importing `time-scheduler` data, and inspecting the graph.
- `apps/kronis-desktop`: Tauri v2 + Vue 3 Options API desktop & Android app (`SemiClock`, `TimeCards`, `Analysis`, Graph view, 1-tap `MicroLabel` deck, Mesh peers, 6-theme industrial-monospace palette).
- `android/watch-probe`: Wear OS collector targeting OnePlus Watch 2R (`OPWWE234`, SDK 34).

## Shared Contracts & Verification

- **Before editing across crates:** Check `crates/kronis-core` public types first (`Node`, `Edge`, `TypeRegistryEntry`, `TimeBlockPayload`, `InferencePayload`, `SpaceId`).
- **Rust checks:** Run `cargo check --workspace` and `cargo test --workspace` after changes.
- **Frontend checks:** Run `npm run build` (`vue-tsc --noEmit && vite build`) inside `apps/kronis-desktop` after Vue/TS edits.
- **No `unwrap()` / `expect()` in library or server crates** unless strictly documented for test fixtures or static compile-time constants.
