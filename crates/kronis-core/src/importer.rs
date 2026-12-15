use std::{collections::HashMap, path::Path};

use chrono::{DateTime, FixedOffset};
use serde::Deserialize;

use crate::{
    error::Result,
    graph::KronisDb,
    types::{new_uuid_v7, now_ms, ActivityTypePayload, Node, TimeBlockPayload},
};

#[derive(Debug, Deserialize)]
struct LegacyColor {
    r: u8,
    g: u8,
    b: u8,
}

#[derive(Debug, Deserialize)]
struct LegacyBlockType {
    id: u8,
    name: String,
    color: LegacyColor,
}

#[derive(Debug, Deserialize)]
struct LegacyTimeBlock {
    start_time: DateTime<FixedOffset>,
    end_time: DateTime<FixedOffset>,
    block_type_id: u8,
    title: String,
}

#[derive(Debug, Deserialize)]
struct LegacyCurrentBlock {
    block_type_id: u8,
    current_block_name: String,
}

#[derive(Debug, Clone)]
pub struct ImportReport {
    pub block_types_imported: usize,
    pub time_blocks_imported: usize,
    pub midnight_stitches: usize,
}

const MAX_IMPORT_FILE_BYTES: u64 = 16 * 1024 * 1024;

fn read_safe_json_file(path: &Path) -> Result<String> {
    use std::io::Read as _;
    let meta = std::fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(crate::error::KronisError::Validation(format!(
            "refusing non-regular file or symlink during import: {}",
            path.display()
        )));
    }
    if meta.len() > MAX_IMPORT_FILE_BYTES {
        return Err(crate::error::KronisError::Validation(format!(
            "import file exceeds 16 MiB safety limit: {}",
            path.display()
        )));
    }
    let file = std::fs::File::open(path)?;
    let mut buf = String::new();
    file.take(MAX_IMPORT_FILE_BYTES + 1).read_to_string(&mut buf)?;
    Ok(buf)
}

pub fn import_time_scheduler_dir(
    db: &KronisDb,
    data_dir: &Path,
    owner: &str,
    space: &str,
) -> Result<ImportReport> {
    let dir_meta = std::fs::symlink_metadata(data_dir)?;
    if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
        return Err(crate::error::KronisError::Validation(format!(
            "import root must be a real directory (not a symlink): {}",
            data_dir.display()
        )));
    }
    let ts = now_ms();
    let mut type_map: HashMap<u8, String> = HashMap::new();
    let mut block_types_imported = 0usize;

    let bt_path = data_dir.join("blocktypes.json");
    if bt_path.exists() {
        let raw = read_safe_json_file(&bt_path)?;
        let legacy_types: Vec<LegacyBlockType> = serde_json::from_str(&raw)?;
        for bt in legacy_types {
            let color_hex = format!("#{:02x}{:02x}{:02x}", bt.color.r, bt.color.g, bt.color.b);
            let payload = ActivityTypePayload {
                name: bt.name.clone(),
                color_hex,
                icon: Some(crate::ontology::default_icon_for_activity(&bt.name).to_string()),
                icon_path: None,
                parent: Some("legacy.time_scheduler".to_string()),
                context_group: None,
            };
            let node = Node {
                id: new_uuid_v7(),
                kind: "ActivityType".to_string(),
                space: space.to_string(),
                owner: owner.to_string(),
                created_at: ts,
                updated_at: ts,
                deleted: false,
                payload: serde_json::to_value(payload)?,
            };
            db.upsert_node(&node)?;
            type_map.insert(bt.id, bt.name);
            block_types_imported += 1;
        }
    }

    let mut raw_blocks: Vec<LegacyTimeBlock> = Vec::new();
    let tb_dir = data_dir.join("timeblocks");
    if tb_dir.exists() {
        let mut files: Vec<_> = std::fs::read_dir(&tb_dir)?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
            .collect();
        files.sort();
        for f in files {
            let raw = read_safe_json_file(&f)?;
            if raw.trim().is_empty() {
                continue;
            }
            let mut day_blocks: Vec<LegacyTimeBlock> = serde_json::from_str(&raw)?;
            raw_blocks.append(&mut day_blocks);
        }
    }

    raw_blocks.sort_by_key(|b| b.start_time.timestamp_millis());

    // Stitch blocks that time-scheduler-server artificially split at 23:59:59 -> 00:00:00.
    let mut stitched: Vec<TimeBlockPayload> = Vec::new();
    let mut midnight_stitches = 0usize;
    for b in raw_blocks {
        let start_ms = b.start_time.timestamp_millis();
        let end_ms = b.end_time.timestamp_millis();
        let act_name = type_map
            .get(&b.block_type_id)
            .cloned()
            .unwrap_or_else(|| format!("legacy.{}", b.block_type_id));

        if let Some(prev) = stitched.last_mut() {
            let prev_end = prev.end_ms.unwrap_or(0);
            let gap_ms = (start_ms - prev_end).abs();
            if prev.title == b.title && prev.activity_type == act_name && gap_ms <= 2_000 {
                prev.end_ms = Some(end_ms);
                midnight_stitches += 1;
                continue;
            }
        }

        stitched.push(TimeBlockPayload {
            start_ms,
            end_ms: Some(end_ms),
            activity_type: act_name,
            title: b.title,
            source: "time_scheduler_import".to_string(),
            confidence: None,
            evidence: vec!["imported:time_scheduler".to_string()],
        });
    }

    let time_blocks_imported = stitched.len();
    for payload in stitched {
        let node = Node {
            id: new_uuid_v7(),
            kind: "TimeBlock".to_string(),
            space: space.to_string(),
            owner: owner.to_string(),
            created_at: payload.start_ms,
            updated_at: ts,
            deleted: false,
            payload: serde_json::to_value(payload)?,
        };
        db.upsert_node(&node)?;
    }

    let cb_path = data_dir.join("currentblock.json");
    if cb_path.exists() && db.active_timeblock(space)?.is_none() {
        let raw = read_safe_json_file(&cb_path)?;
        let cb: LegacyCurrentBlock = serde_json::from_str(&raw)?;
        let act_name = type_map
            .get(&cb.block_type_id)
            .cloned()
            .unwrap_or_else(|| format!("legacy.{}", cb.block_type_id));
        let start_ms = db
            .query_timeblocks_overlapping(i64::MIN / 2, i64::MAX / 2, space)?
            .last()
            .and_then(|b| b.payload.end_ms)
            .unwrap_or(ts);
        db.start_or_switch_timeblock(
            owner,
            space,
            start_ms,
            &act_name,
            &cb.current_block_name,
            "time_scheduler_import",
            vec!["imported:currentblock".to_string()],
        )?;
    }

    Ok(ImportReport {
        block_types_imported,
        time_blocks_imported,
        midnight_stitches,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_and_stitches_midnight_split() {
        let dir = std::env::temp_dir().join(format!("kronis_import_test_{}", now_ms()));
        std::fs::create_dir_all(dir.join("timeblocks")).unwrap();
        std::fs::write(
            dir.join("blocktypes.json"),
            r#"[{"id": 1, "name": "Sleep", "color": {"r": 10, "g": 20, "b": 100}}]"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("timeblocks/2026-01-01.json"),
            r#"[{"start_time":"2026-01-01T23:00:00+05:30","end_time":"2026-01-01T23:59:59+05:30","block_type_id":1,"title":"Sleep"}]"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("timeblocks/2026-01-02.json"),
            r#"[{"start_time":"2026-01-02T00:00:00+05:30","end_time":"2026-01-02T07:00:00+05:30","block_type_id":1,"title":"Sleep"}]"#,
        )
        .unwrap();

        let db = KronisDb::open_in_memory().unwrap();
        let report = import_time_scheduler_dir(&db, &dir, "dr42", "private").unwrap();
        assert_eq!(report.block_types_imported, 1);
        assert_eq!(report.midnight_stitches, 1);
        assert_eq!(report.time_blocks_imported, 1);

        let _ = std::fs::remove_dir_all(dir);
    }
}
