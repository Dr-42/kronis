use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::error::{KronisError, Result};

pub const KERNEL_DDL: &str = r#"
PRAGMA foreign_keys = ON;
PRAGMA journal_mode = WAL;

CREATE TABLE IF NOT EXISTS nodes (
    id          TEXT PRIMARY KEY NOT NULL,
    kind        TEXT NOT NULL DEFAULT '',
    space       TEXT NOT NULL DEFAULT 'private',
    owner       TEXT NOT NULL DEFAULT '',
    created_at  INTEGER NOT NULL DEFAULT 0,
    updated_at  INTEGER NOT NULL DEFAULT 0,
    deleted     INTEGER NOT NULL DEFAULT 0,
    payload     TEXT NOT NULL DEFAULT '{}'
);

CREATE INDEX IF NOT EXISTS idx_nodes_kind_space
    ON nodes (kind, space) WHERE deleted = 0;
CREATE INDEX IF NOT EXISTS idx_nodes_updated
    ON nodes (updated_at);
CREATE INDEX IF NOT EXISTS idx_nodes_timeblock_start
    ON nodes (CAST(json_extract(payload, '$.start_ms') AS INTEGER))
    WHERE kind = 'TimeBlock' AND deleted = 0;
CREATE INDEX IF NOT EXISTS idx_nodes_task_due
    ON nodes (json_extract(payload, '$.due'))
    WHERE kind = 'Task' AND deleted = 0;

CREATE TABLE IF NOT EXISTS edges (
    id          TEXT PRIMARY KEY NOT NULL,
    kind        TEXT NOT NULL DEFAULT '',
    src         TEXT NOT NULL DEFAULT '',
    dst         TEXT NOT NULL DEFAULT '',
    space       TEXT NOT NULL DEFAULT 'private',
    owner       TEXT NOT NULL DEFAULT '',
    created_at  INTEGER NOT NULL DEFAULT 0,
    updated_at  INTEGER NOT NULL DEFAULT 0,
    deleted     INTEGER NOT NULL DEFAULT 0,
    payload     TEXT NOT NULL DEFAULT '{}'
);

CREATE INDEX IF NOT EXISTS idx_edges_src
    ON edges (src, kind) WHERE deleted = 0;
CREATE INDEX IF NOT EXISTS idx_edges_dst
    ON edges (dst, kind) WHERE deleted = 0;

CREATE TABLE IF NOT EXISTS type_registry (
    kind           TEXT NOT NULL DEFAULT '',
    category       TEXT NOT NULL DEFAULT 'node' CHECK (category IN ('node', 'edge')),
    version        INTEGER NOT NULL DEFAULT 1,
    payload_schema TEXT NOT NULL DEFAULT '{}',
    constraints    TEXT NOT NULL DEFAULT '{}',
    ui             TEXT NOT NULL DEFAULT '{}',
    space          TEXT NOT NULL DEFAULT 'private',
    owner          TEXT NOT NULL DEFAULT '',
    updated_at     INTEGER NOT NULL DEFAULT 0,
    deleted        INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (kind, space)
);
"#;

pub fn resolve_crsqlite_path() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("KRONIS_CRSQLITE_PATH") {
        let p = PathBuf::from(explicit);
        if p.exists() {
            return Some(p);
        }
    }

    let mut candidates = Vec::new();
    #[cfg(debug_assertions)]
    {
        candidates.push(PathBuf::from(".cache/crsqlite/crsqlite.so"));
        candidates.push(PathBuf::from("../.cache/crsqlite/crsqlite.so"));
        candidates.push(PathBuf::from("../../.cache/crsqlite/crsqlite.so"));
        candidates.push(PathBuf::from(".cache/crsqlite-android/crsqlite.so"));
    }
    candidates.extend([
        PathBuf::from("/usr/local/lib/crsqlite.so"),
        PathBuf::from("/usr/lib/crsqlite.so"),
        PathBuf::from("/usr/lib64/crsqlite.so"),
    ]);

    if let Ok(ld_paths) = std::env::var("LD_LIBRARY_PATH") {
        for dir in ld_paths.split(':').filter(|s| !s.is_empty()) {
            let base = PathBuf::from(dir);
            candidates.push(base.join("libcrsqlite.so"));
            candidates.push(base.join("crsqlite.so"));
        }
    }

    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent() {
            candidates.push(dir.join("crsqlite.so"));
            candidates.push(dir.join("libcrsqlite.so"));
        }

    #[cfg(target_os = "android")]
    if let Ok(maps) = std::fs::read_to_string("/proc/self/maps") {
        for line in maps.lines() {
            if let Some(idx) = line.find('/') {
                let mapped = Path::new(&line[idx..]);
                if mapped
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.contains("kronis_desktop_lib"))
                    .unwrap_or(false)
                {
                    if let Some(dir) = mapped.parent() {
                        candidates.push(dir.join("libcrsqlite.so"));
                        candidates.push(dir.join("crsqlite.so"));
                    }
                }
            }
        }
    }

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(workspace_root) = manifest_dir.parent().and_then(|p| p.parent()) {
        candidates.push(workspace_root.join(".cache/crsqlite/crsqlite.so"));
    }

    candidates.into_iter().find(|p| p.exists())
}

pub fn load_crsqlite(conn: &Connection, path: &Path) -> Result<()> {
    unsafe {
        let _guard = rusqlite::LoadExtensionGuard::new(conn)?;
        conn.load_extension(path, Some("sqlite3_crsqlite_init"))
            .map_err(|e| KronisError::CrSqlite(format!("failed loading {}: {e}", path.display())))?;
    }
    Ok(())
}

pub fn enable_crr(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "SELECT crsql_as_crr('nodes');
         SELECT crsql_as_crr('edges');
         SELECT crsql_as_crr('type_registry');",
    )
    .map_err(|e| KronisError::CrSqlite(format!("crsql_as_crr failed: {e}")))?;
    Ok(())
}
