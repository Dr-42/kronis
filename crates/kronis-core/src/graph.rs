use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PackApplyReport {
    pub added: usize,
    pub updated: usize,
    pub removed_unused: usize,
    pub preserved_in_use: usize,
}

use crate::{
    error::{KronisError, Result},
    ontology::{
        day_one_activity_types, day_one_registry_entries, load_default_starter_pack,
        pack_activity_types, pack_registry_entries, OntologyPack,
    },
    schema::{enable_crr, load_crsqlite, resolve_crsqlite_path, KERNEL_DDL},
    types::{now_ms, CrrChange, Edge, Node, TypeCategory, TypeRegistryEntry},
};

pub struct KronisDb {
    conn: Connection,
    crsqlite_loaded: bool,
}

impl KronisDb {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.busy_timeout(std::time::Duration::from_millis(5000))?;
        conn.execute_batch(KERNEL_DDL)?;
        let mut crsqlite_loaded = false;
        if let Some(ext_path) = resolve_crsqlite_path() {
            load_crsqlite(&conn, &ext_path)?;
            enable_crr(&conn)?;
            crsqlite_loaded = true;
        }
        Ok(Self {
            conn,
            crsqlite_loaded,
        })
    }

    pub fn is_crsqlite_loaded(&self) -> bool {
        self.crsqlite_loaded
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn seed_day_one(&self, owner: &str, space: &str) -> Result<()> {
        let _ = day_one_registry_entries;
        let _ = day_one_activity_types;
        self.seed_day_one_from_pack(owner, space, &load_default_starter_pack())
    }

    pub fn seed_day_one_from_pack(&self, owner: &str, space: &str, pack: &OntologyPack) -> Result<()> {
        let ts = now_ms();
        for entry in pack_registry_entries(pack, owner, space, ts) {
            self.upsert_registry_entry_if_absent(&entry)?;
        }

        let existing_types = self.list_nodes_by_kind("ActivityType", space)?;
        if existing_types.is_empty() {
            for act in pack_activity_types(pack) {
                let node = Node {
                    id: format!("acttype:{space}:{}", act.name),
                    kind: "ActivityType".to_string(),
                    space: space.to_string(),
                    owner: owner.to_string(),
                    created_at: ts,
                    updated_at: ts,
                    deleted: false,
                    payload: serde_json::to_value(act)?,
                };
                self.upsert_node(&node)?;
            }
        }
        Ok(())
    }

    /// Applies an `OntologyPack` to an existing or fresh space.
    /// When `replace_unused` is true, existing `ActivityType` nodes not present in the pack
    /// are tombstoned ONLY if they have zero referencing `TimeBlock` entries.
    pub fn apply_ontology_pack(
        &self,
        owner: &str,
        space: &str,
        pack: &OntologyPack,
        replace_unused: bool,
    ) -> Result<PackApplyReport> {
        let ts = now_ms();
        for entry in pack_registry_entries(pack, owner, space, ts) {
            self.upsert_registry_entry_if_absent(&entry)?;
        }

        let existing_types = self.list_nodes_by_kind("ActivityType", space)?;
        let timeblocks = self.list_nodes_by_kind("TimeBlock", space)?;
        let mut block_counts: HashMap<String, usize> = HashMap::new();
        for tb in &timeblocks {
            if let Some(act) = tb.payload.get("activity_type").and_then(|v| v.as_str()) {
                *block_counts.entry(act.to_string()).or_insert(0) += 1;
            }
        }

        let pack_names: HashSet<String> = pack
            .activity_types
            .iter()
            .map(|a| a.name.clone())
            .collect();
        let existing_by_name: HashMap<String, Node> = existing_types
            .into_iter()
            .filter_map(|n| {
                let name = n
                    .payload
                    .get("name")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)?;
                Some((name, n))
            })
            .collect();

        let mut report = PackApplyReport::default();

        if replace_unused {
            for (name, node) in &existing_by_name {
                if !pack_names.contains(name) {
                    if block_counts.get(name).copied().unwrap_or(0) == 0 {
                        if self.tombstone_node(&node.id, ts)? {
                            report.removed_unused += 1;
                        }
                    } else {
                        report.preserved_in_use += 1;
                    }
                }
            }
        }

        for act in pack_activity_types(pack) {
            if let Some(existing) = existing_by_name.get(&act.name) {
                let updated = Node {
                    id: existing.id.clone(),
                    kind: "ActivityType".to_string(),
                    space: space.to_string(),
                    owner: existing.owner.clone(),
                    created_at: existing.created_at,
                    updated_at: ts,
                    deleted: false,
                    payload: serde_json::to_value(act)?,
                };
                self.upsert_node(&updated)?;
                report.updated += 1;
            } else {
                let node = Node {
                    id: format!("acttype:{space}:{}", act.name),
                    kind: "ActivityType".to_string(),
                    space: space.to_string(),
                    owner: owner.to_string(),
                    created_at: ts,
                    updated_at: ts,
                    deleted: false,
                    payload: serde_json::to_value(act)?,
                };
                self.upsert_node(&node)?;
                report.added += 1;
            }
        }

        Ok(report)
    }

    pub fn upsert_node(&self, node: &Node) -> Result<()> {
        let payload_str = serde_json::to_string(&node.payload)?;
        self.conn.execute(
            "INSERT INTO nodes (id, kind, space, owner, created_at, updated_at, deleted, payload)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
                kind = excluded.kind,
                space = excluded.space,
                owner = excluded.owner,
                updated_at = excluded.updated_at,
                deleted = excluded.deleted,
                payload = excluded.payload",
            params![
                node.id,
                node.kind,
                node.space,
                node.owner,
                node.created_at,
                node.updated_at,
                i32::from(node.deleted),
                payload_str,
            ],
        )?;
        Ok(())
    }

    pub fn get_node(&self, id: &str) -> Result<Option<Node>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, space, owner, created_at, updated_at, deleted, payload
             FROM nodes WHERE id = ?1",
        )?;
        stmt.query_row(params![id], Self::row_to_node)
            .optional()
            .map_err(KronisError::from)
    }

    pub fn list_nodes_by_kind(&self, kind: &str, space: &str) -> Result<Vec<Node>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, space, owner, created_at, updated_at, deleted, payload
             FROM nodes
             WHERE kind = ?1 AND space = ?2 AND deleted = 0
             ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map(params![kind, space], Self::row_to_node)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn list_all_nodes(&self, space: &str, limit: usize) -> Result<Vec<Node>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, space, owner, created_at, updated_at, deleted, payload
             FROM nodes
             WHERE space = ?1 AND deleted = 0
             ORDER BY updated_at DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![space, limit as i64], Self::row_to_node)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn tombstone_node(&self, id: &str, ts_ms: i64) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE nodes SET deleted = 1, updated_at = ?2 WHERE id = ?1 AND deleted = 0",
            params![id, ts_ms],
        )?;
        Ok(changed > 0)
    }

    /// Returns true if any non-deleted node is missing required metadata (`kind` or `owner`),
    /// which indicates a partial CRDT column replay onto a reset or truncated database.
    pub fn has_partial_ghost_nodes(&self, space: &str) -> Result<bool> {
        let exists: i64 = self.conn.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM nodes
                WHERE space = ?1 AND deleted = 0
                  AND (trim(kind) = '' OR trim(owner) = '')
                LIMIT 1
            )",
            params![space],
            |r| r.get(0),
        )?;
        Ok(exists != 0)
    }

    /// Returns the number of non-deleted nodes in `space`.
    pub fn count_active_nodes(&self, space: &str) -> Result<usize> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM nodes WHERE space = ?1 AND deleted = 0",
            params![space],
            |r| r.get(0),
        )?;
        Ok(count.max(0) as usize)
    }

    /// Finds the canonical `inference_review` MicroLabel for `inf_id` if already persisted.
    pub fn find_inference_verdict(&self, space: &str, inf_id: &str) -> Result<Option<Node>> {
        let canonical_id = format!("ml:inf:{inf_id}");
        if let Some(node) = self.get_node(&canonical_id)?
            && !node.deleted
        {
            return Ok(Some(node));
        }
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, space, owner, created_at, updated_at, deleted, payload
             FROM nodes
             WHERE kind = 'MicroLabel' AND space = ?1 AND deleted = 0
               AND json_extract(payload, '$.target_node_id') = ?2
               AND json_extract(payload, '$.context') = 'inference_review'
             ORDER BY updated_at DESC
             LIMIT 1",
        )?;
        stmt.query_row(params![space, inf_id], Self::row_to_node)
            .optional()
            .map_err(KronisError::from)
    }

    /// Finds the most relevant recent `ActivityInference` around `ts_ms` for watch verdicts
    /// without explicit `target_node_id`, checking active rows first then recently tombstoned rows
    /// so synced alerts from another device never cause a watch verdict to be dropped.
    pub fn find_recent_inference_for_review(
        &self,
        space: &str,
        label: &str,
        is_negative: bool,
        ts_ms: i64,
        max_age_ms: i64,
    ) -> Result<Option<Node>> {
        let min_created = ts_ms.saturating_sub(max_age_ms);
        let max_created = ts_ms.saturating_add(120_000);
        for want_deleted in [0i32, 1i32] {
            let mut stmt = self.conn.prepare(
                "SELECT id, kind, space, owner, created_at, updated_at, deleted, payload
                 FROM nodes
                 WHERE kind = 'ActivityInference' AND space = ?1 AND deleted = ?2
                   AND created_at >= ?3 AND created_at <= ?4
                 ORDER BY created_at DESC
                 LIMIT 20",
            )?;
            let rows = stmt.query_map(
                params![space, want_deleted, min_created, max_created],
                Self::row_to_node,
            )?;
            for row in rows {
                let node = row?;
                let inf_label = node
                    .payload
                    .get("label")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if is_negative || inf_label.eq_ignore_ascii_case(label) {
                    return Ok(Some(node));
                }
            }
        }
        Ok(None)
    }

    pub fn upsert_edge(&self, edge: &Edge) -> Result<()> {
        let payload_str = serde_json::to_string(&edge.payload)?;
        self.conn.execute(
            "INSERT INTO edges (id, kind, src, dst, space, owner, created_at, updated_at, deleted, payload)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(id) DO UPDATE SET
                kind = excluded.kind,
                src = excluded.src,
                dst = excluded.dst,
                space = excluded.space,
                owner = excluded.owner,
                updated_at = excluded.updated_at,
                deleted = excluded.deleted,
                payload = excluded.payload",
            params![
                edge.id,
                edge.kind,
                edge.src,
                edge.dst,
                edge.space,
                edge.owner,
                edge.created_at,
                edge.updated_at,
                i32::from(edge.deleted),
                payload_str,
            ],
        )?;
        Ok(())
    }

    pub fn list_edges_from(&self, src: &str, space: &str) -> Result<Vec<Edge>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, src, dst, space, owner, created_at, updated_at, deleted, payload
             FROM edges
             WHERE src = ?1 AND space = ?2 AND deleted = 0
             ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map(params![src, space], Self::row_to_edge)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn list_edges_to(&self, dst: &str, space: &str) -> Result<Vec<Edge>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, src, dst, space, owner, created_at, updated_at, deleted, payload
             FROM edges
             WHERE dst = ?1 AND space = ?2 AND deleted = 0
             ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map(params![dst, space], Self::row_to_edge)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn list_all_edges(&self, space: &str, limit: usize) -> Result<Vec<Edge>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, src, dst, space, owner, created_at, updated_at, deleted, payload
             FROM edges
             WHERE space = ?1 AND deleted = 0
             ORDER BY updated_at DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![space, limit as i64], Self::row_to_edge)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn tombstone_edge(&self, id: &str, ts_ms: i64) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE edges SET deleted = 1, updated_at = ?2 WHERE id = ?1 AND deleted = 0",
            params![id, ts_ms],
        )?;
        Ok(changed > 0)
    }

    pub fn upsert_registry_entry(&self, entry: &TypeRegistryEntry) -> Result<()> {
        self.conn.execute(
            "INSERT INTO type_registry (kind, category, version, payload_schema, constraints, ui, space, owner, updated_at, deleted)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(kind, space) DO UPDATE SET
                category = excluded.category,
                version = excluded.version,
                payload_schema = excluded.payload_schema,
                constraints = excluded.constraints,
                ui = excluded.ui,
                owner = excluded.owner,
                updated_at = excluded.updated_at,
                deleted = excluded.deleted",
            params![
                entry.kind,
                entry.category.as_str(),
                entry.version,
                serde_json::to_string(&entry.payload_schema)?,
                serde_json::to_string(&entry.constraints)?,
                serde_json::to_string(&entry.ui)?,
                entry.space,
                entry.owner,
                entry.updated_at,
                i32::from(entry.deleted),
            ],
        )?;
        Ok(())
    }

    fn upsert_registry_entry_if_absent(&self, entry: &TypeRegistryEntry) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO type_registry (kind, category, version, payload_schema, constraints, ui, space, owner, updated_at, deleted)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                entry.kind,
                entry.category.as_str(),
                entry.version,
                serde_json::to_string(&entry.payload_schema)?,
                serde_json::to_string(&entry.constraints)?,
                serde_json::to_string(&entry.ui)?,
                entry.space,
                entry.owner,
                entry.updated_at,
                i32::from(entry.deleted),
            ],
        )?;
        Ok(())
    }

    pub fn list_registry_entries(&self, space: &str) -> Result<Vec<TypeRegistryEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT kind, category, version, payload_schema, constraints, ui, space, owner, updated_at, deleted
             FROM type_registry
             WHERE space = ?1 AND deleted = 0
             ORDER BY category ASC, kind ASC",
        )?;
        let rows = stmt.query_map(params![space], Self::row_to_registry)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn db_version(&self) -> Result<i64> {
        if !self.crsqlite_loaded {
            return Err(KronisError::CrSqlite("crsqlite extension not loaded".into()));
        }
        let ver: i64 = self
            .conn
            .query_row("SELECT crsql_db_version()", [], |r| r.get(0))?;
        Ok(ver)
    }

    pub fn site_id(&self) -> Result<Vec<u8>> {
        if !self.crsqlite_loaded {
            return Err(KronisError::CrSqlite("crsqlite extension not loaded".into()));
        }
        let site: Vec<u8> = self
            .conn
            .query_row("SELECT crsql_site_id()", [], |r| r.get(0))?;
        Ok(site)
    }

    pub fn extract_crr_changes(&self, since_db_version: i64) -> Result<Vec<CrrChange>> {
        if !self.crsqlite_loaded {
            return Err(KronisError::CrSqlite("crsqlite extension not loaded".into()));
        }
        let mut stmt = self.conn.prepare(
            r#"SELECT "table", pk, cid, val, col_version, db_version, site_id, cl, seq
               FROM crsql_changes
               WHERE db_version > ?1
               ORDER BY db_version ASC, seq ASC"#,
        )?;
        let rows = stmt.query_map(params![since_db_version], |row| {
            let val_ref = row.get_ref(3)?;
            let val = match val_ref {
                rusqlite::types::ValueRef::Null => None,
                rusqlite::types::ValueRef::Integer(i) => Some(Value::from(i)),
                rusqlite::types::ValueRef::Real(f) => Some(Value::from(f)),
                rusqlite::types::ValueRef::Text(t) => {
                    Some(Value::from(String::from_utf8_lossy(t).into_owned()))
                }
                rusqlite::types::ValueRef::Blob(b) => Some(Value::from(b.to_vec())),
            };
            Ok(CrrChange {
                table: row.get(0)?,
                pk: row.get(1)?,
                cid: row.get(2)?,
                val,
                col_version: row.get(4)?,
                db_version: row.get(5)?,
                site_id: row.get(6)?,
                cl: row.get(7)?,
                seq: row.get(8)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn apply_crr_changes(&mut self, changes: &[CrrChange]) -> Result<usize> {
        if !self.crsqlite_loaded {
            return Err(KronisError::CrSqlite("crsqlite extension not loaded".into()));
        }
        if changes.is_empty() {
            return Ok(0);
        }
        let before_ver = self.db_version()?;
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                r#"INSERT INTO crsql_changes ("table", pk, cid, val, col_version, db_version, site_id, cl, seq)
                   VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"#,
            )?;
            for c in changes {
                if !matches!(c.table.as_str(), "nodes" | "edges" | "type_registry") {
                    return Err(KronisError::Validation(format!(
                        "disallowed CRR table in sync payload: {}",
                        c.table
                    )));
                }
                let sql_val = match &c.val {
                    None => rusqlite::types::Value::Null,
                    Some(Value::Null) => rusqlite::types::Value::Null,
                    Some(Value::Bool(b)) => rusqlite::types::Value::Integer(i64::from(*b)),
                    Some(Value::Number(n)) => {
                        if let Some(i) = n.as_i64() {
                            rusqlite::types::Value::Integer(i)
                        } else if let Some(f) = n.as_f64() {
                            rusqlite::types::Value::Real(f)
                        } else {
                            rusqlite::types::Value::Text(n.to_string())
                        }
                    }
                    Some(Value::String(s)) => rusqlite::types::Value::Text(s.clone()),
                    Some(other) => rusqlite::types::Value::Text(other.to_string()),
                };
                stmt.execute(params![
                    c.table,
                    c.pk,
                    c.cid,
                    sql_val,
                    c.col_version,
                    c.db_version,
                    c.site_id,
                    c.cl,
                    c.seq,
                ])?;
            }
        }
        tx.commit()?;
        let after_ver = self.db_version()?;
        if after_ver <= before_ver {
            return Ok(0);
        }
        let won_count: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM crsql_changes WHERE db_version = ?1",
                params![after_ver],
                |r| r.get(0),
            )
            .unwrap_or(1);
        Ok((won_count as usize).max(1))
    }

    fn row_to_node(row: &Row<'_>) -> rusqlite::Result<Node> {
        let payload_str: String = row.get(7)?;
        let payload = serde_json::from_str(&payload_str).unwrap_or(Value::Null);
        let deleted_i: i64 = row.get(6)?;
        Ok(Node {
            id: row.get(0)?,
            kind: row.get(1)?,
            space: row.get(2)?,
            owner: row.get(3)?,
            created_at: row.get(4)?,
            updated_at: row.get(5)?,
            deleted: deleted_i != 0,
            payload,
        })
    }

    fn row_to_edge(row: &Row<'_>) -> rusqlite::Result<Edge> {
        let payload_str: String = row.get(9)?;
        let payload = serde_json::from_str(&payload_str).unwrap_or(Value::Null);
        let deleted_i: i64 = row.get(8)?;
        Ok(Edge {
            id: row.get(0)?,
            kind: row.get(1)?,
            src: row.get(2)?,
            dst: row.get(3)?,
            space: row.get(4)?,
            owner: row.get(5)?,
            created_at: row.get(6)?,
            updated_at: row.get(7)?,
            deleted: deleted_i != 0,
            payload,
        })
    }

    fn row_to_registry(row: &Row<'_>) -> rusqlite::Result<TypeRegistryEntry> {
        let cat_str: String = row.get(1)?;
        let schema_str: String = row.get(3)?;
        let constraints_str: String = row.get(4)?;
        let ui_str: String = row.get(5)?;
        let deleted_i: i64 = row.get(9)?;
        Ok(TypeRegistryEntry {
            kind: row.get(0)?,
            category: TypeCategory::parse(&cat_str).unwrap_or(TypeCategory::Node),
            version: row.get(2)?,
            payload_schema: serde_json::from_str(&schema_str).unwrap_or(Value::Null),
            constraints: serde_json::from_str(&constraints_str).unwrap_or(Value::Null),
            ui: serde_json::from_str(&ui_str).unwrap_or(Value::Null),
            space: row.get(6)?,
            owner: row.get(7)?,
            updated_at: row.get(8)?,
            deleted: deleted_i != 0,
        })
    }
}

impl Drop for KronisDb {
    fn drop(&mut self) {
        if self.crsqlite_loaded {
            let _ = self.conn.execute_batch("SELECT crsql_finalize();");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::new_uuid_v7;
    use serde_json::json;

    #[test]
    fn kernel_crud_and_seed() {
        let db = KronisDb::open_in_memory().expect("open memory db");
        db.seed_day_one("user1", "private").expect("seed");

        let types = db
            .list_nodes_by_kind("ActivityType", "private")
            .expect("list activity types");
        assert!(types.len() >= 12);

        let reg = db
            .list_registry_entries("private")
            .expect("list registry entries");
        assert!(reg.iter().any(|r| r.kind == "TimeBlock"));
        assert!(reg.iter().any(|r| r.kind == "Task"));

        // Verify optional wizard domain pack seeding works from JSON.
        let medical_pack = crate::ontology::load_wizard_packs()
            .into_iter()
            .find(|p| p.id == "clinical_medical")
            .expect("clinical pack");
        let med_db = KronisDb::open_in_memory().expect("open med db");
        med_db
            .seed_day_one_from_pack("user2", "private", &medical_pack)
            .expect("seed medical pack");
        let med_reg = med_db
            .list_registry_entries("private")
            .expect("med registry");
        assert!(med_reg.iter().any(|r| r.kind == "clinical.case"));

        // Applying developer pack swaps unused starter types while keeping types used by TimeBlocks
        let dev_pack = crate::ontology::load_wizard_packs()
            .into_iter()
            .find(|p| p.id == "developer")
            .expect("developer pack");
        let block_node = Node {
            id: new_uuid_v7(),
            kind: "TimeBlock".to_string(),
            space: "private".to_string(),
            owner: "user2".to_string(),
            created_at: 2000,
            updated_at: 2000,
            deleted: false,
            payload: json!({"activity_type": "clinical.rounds", "title": "Morning Rounds", "start_ms": 2000}),
        };
        med_db.upsert_node(&block_node).expect("insert timeblock");
        let apply_rep = med_db
            .apply_ontology_pack("user2", "private", &dev_pack, true)
            .expect("apply developer pack");
        assert!(apply_rep.removed_unused > 0);
        assert_eq!(apply_rep.preserved_in_use, 1);
        let after_types = med_db
            .list_nodes_by_kind("ActivityType", "private")
            .expect("list types");
        assert!(after_types
            .iter()
            .any(|n| n.payload.get("name").and_then(|v| v.as_str()) == Some("debugging")));
        assert!(after_types
            .iter()
            .any(|n| n.payload.get("name").and_then(|v| v.as_str()) == Some("clinical.rounds")));

        let id = new_uuid_v7();
        let node = Node {
            id: id.clone(),
            kind: "Task".to_string(),
            space: "private".to_string(),
            owner: "user1".to_string(),
            created_at: 1000,
            updated_at: 1000,
            deleted: false,
            payload: json!({"title": "Prepare presentation", "status": "open"}),
        };
        db.upsert_node(&node).expect("upsert node");
        assert!(db.get_node(&id).expect("get node").is_some());

        assert!(db.tombstone_node(&id, 1005).expect("tombstone"));
        let tomb = db.get_node(&id).expect("get tombstoned").expect("exists");
        assert!(tomb.deleted);
    }

    #[test]
    fn crsqlite_delta_sync_between_two_nodes() {
        let db_a = KronisDb::open_in_memory().expect("open A");
        let mut db_b = KronisDb::open_in_memory().expect("open B");
        if !db_a.is_crsqlite_loaded() || !db_b.is_crsqlite_loaded() {
            panic!("expected .cache/crsqlite/crsqlite.so to load in test");
        }

        let id = new_uuid_v7();
        let node = Node {
            id: id.clone(),
            kind: "Concept".to_string(),
            space: "private".to_string(),
            owner: "dr42".to_string(),
            created_at: 2000,
            updated_at: 2000,
            deleted: false,
            payload: json!({"title": "Follicular neoplasm", "body": "Bethesda IV"}),
        };
        db_a.upsert_node(&node).expect("insert on A");

        let changes = db_a.extract_crr_changes(0).expect("extract changes");
        assert!(!changes.is_empty());

        let applied = db_b.apply_crr_changes(&changes).expect("apply on B");
        assert_eq!(applied, changes.len());

        // Re-applying identical CRR rows must report 0 net changes so idle sync never storms.
        let noop_applied = db_b.apply_crr_changes(&changes).expect("idempotent re-apply");
        assert_eq!(noop_applied, 0);

        let synced = db_b.get_node(&id).expect("get on B").expect("node synced");
        assert_eq!(synced.payload["title"], "Follicular neoplasm");
        assert!(!db_b.has_partial_ghost_nodes("private").expect("ghost check"));
        assert_eq!(db_b.count_active_nodes("private").expect("count"), 1);

        // Partial column replay (missing kind/owner) must be detected as a ghost row.
        db_b.conn()
            .execute(
                "INSERT INTO nodes (id, kind, space, owner, created_at, updated_at, deleted, payload)
                 VALUES ('ghost-1', '', 'private', '', 0, 1234, 0, '{}')",
                [],
            )
            .expect("insert ghost");
        assert!(db_b.has_partial_ghost_nodes("private").expect("ghost detected"));
    }
}
