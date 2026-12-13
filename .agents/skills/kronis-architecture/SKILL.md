---
name: kronis-architecture
description: >-
  Use when designing or editing Kronis's graph kernel, SQLite/cr-sqlite schema,
  type_registry ontology, Space authorization, iroh sync, or contiguous 24x7
  TimeBlock logic across crates/kronis-core and crates/kronis-sync.
---

# Kronis Graph & CRDT Architecture

## Kernel Schema Contract
Only three core tables live in the CRDT graph (`crates/kronis-core`):
- `nodes(id, kind, space, owner, created_at, updated_at, deleted, payload)`
- `edges(id, kind, src, dst, space, owner, created_at, updated_at, deleted, payload)`
- `type_registry(kind, category, version, payload_schema, constraints, ui, space, owner, updated_at, deleted)` — primary key `(kind, space)`

All IDs for `nodes` and `edges` use **UUIDv7**. Never create EAV attribute tables; promote hot JSON fields via generated columns or partial indexes (`WHERE deleted = 0`).

## `cr-sqlite` Rules
1. Enable CRDT tracking via `SELECT crsql_as_crr('<table_name>');` (after loading `crsqlite.so` via `rusqlite` `loadable_extension`).
2. Every non-PK `NOT NULL` column must carry a `DEFAULT` clause so `cr-sqlite` can materialize/merge out-of-order rows safely.
3. Never use `AUTOINCREMENT` or hard `DELETE` statements on CRR tables. Use `deleted = 1` tombstones and `ON CONFLICT` / `UPDATE` semantics.
4. Cluster names and inferred labels are **edges** (`labeled_as`, `inferred_from`, `named_by`, `correlates_with`), never in-place mutations that erase provenance.

## Contiguous 24×7 Time Model
- A `TimeBlock` node stores `start_ms: i64` and `end_ms: Option<i64>` (`None` while currently running) plus `activity_type`, `title`, `source`, and optional `evidence`.
- Never split a `TimeBlock` at `00:00:00` in storage. Night shifts, 36h hospital calls, and daytime post-call sleep remain single contiguous nodes.
- Query windows by overlap: `(end_ms IS NULL OR end_ms > window_start_ms) AND start_ms < window_end_ms`.
- `next_block` closes the active block at `now_ms` and starts the next block at `now_ms` (zero gap). `split_block` and `adjust_block` maintain adjacent block continuity when requested.

## Verification
1. Run `cargo test -p kronis-core -p kronis-sync`
2. If `KRONIS_CRSQLITE_PATH` (or `.cache/crsqlite/crsqlite.so`) is present, verify CRR merge tests run against real `cr-sqlite` delta extraction (`crsql_changes`).
