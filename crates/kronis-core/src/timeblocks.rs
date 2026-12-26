use std::collections::HashMap;

use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::{
    error::{KronisError, Result},
    graph::KronisDb,
    types::{new_uuid_v7, now_ms, Node, TimeBlockPayload},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimeBlockRecord {
    pub id: String,
    pub payload: TimeBlockPayload,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityDuration {
    pub activity_type: String,
    pub duration_ms: i64,
    pub percentage: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailyBucket {
    pub day_utc: String,
    pub activity_type: String,
    pub duration_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisSummary {
    pub start_ms: i64,
    pub end_ms: i64,
    pub total_ms: i64,
    pub breakdown: Vec<ActivityDuration>,
    pub daily_trends: Vec<DailyBucket>,
}

impl KronisDb {
    pub fn active_timeblock(&self, space: &str) -> Result<Option<TimeBlockRecord>> {
        let mut stmt = self.conn().prepare(
            "SELECT id, payload FROM nodes
             WHERE kind = 'TimeBlock' AND space = ?1 AND deleted = 0
               AND json_extract(payload, '$.end_ms') IS NULL
             ORDER BY CAST(json_extract(payload, '$.start_ms') AS INTEGER) DESC
             LIMIT 1",
        )?;
        let mut rows = stmt.query(params![space])?;
        if let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            let payload_str: String = row.get(1)?;
            let payload: TimeBlockPayload = serde_json::from_str(&payload_str)?;
            return Ok(Some(TimeBlockRecord { id, payload }));
        }
        Ok(None)
    }

    /// Finds the TimeBlock enclosing `ts_ms` (`start_ms <= ts_ms` and open or ending after `ts_ms`).
    pub fn find_timeblock_at(&self, space: &str, ts_ms: i64) -> Result<Option<TimeBlockRecord>> {
        let mut enclosing = self.query_timeblocks_overlapping(ts_ms, ts_ms.saturating_add(1), space)?;
        enclosing.retain(|b| {
            b.payload.start_ms <= ts_ms
                && b.payload.end_ms.is_none_or(|end_ms| ts_ms < end_ms)
        });
        Ok(enclosing.into_iter().max_by_key(|b| b.payload.start_ms))
    }

    /// Coalesces into the currently active TimeBlock if `activity_type` is unchanged;
    /// otherwise closes the active block at `ts_ms` and starts a new contiguous block.
    #[allow(clippy::too_many_arguments)]
    pub fn start_or_switch_timeblock(
        &self,
        owner: &str,
        space: &str,
        ts_ms: i64,
        activity_type: &str,
        title: &str,
        source: &str,
        evidence: Vec<String>,
    ) -> Result<TimeBlockRecord> {
        if let Some(mut active) = self.active_timeblock(space)? {
            if ts_ms < active.payload.start_ms {
                return Err(KronisError::Validation(
                    "new block start_ms cannot precede active block start_ms".into(),
                ));
            }
            if active.payload.activity_type == activity_type {
                for ev in evidence {
                    if !active.payload.evidence.contains(&ev) {
                        active.payload.evidence.push(ev);
                    }
                }
                if let Some(mut node) = self.get_node(&active.id)? {
                    node.updated_at = ts_ms;
                    node.payload = serde_json::to_value(&active.payload)?;
                    self.upsert_node(&node)?;
                }
                return Ok(active);
            }
            active.payload.end_ms = Some(ts_ms);
            if let Some(mut node) = self.get_node(&active.id)? {
                node.updated_at = ts_ms;
                node.payload = serde_json::to_value(&active.payload)?;
                self.upsert_node(&node)?;
            }
        }

        let payload = TimeBlockPayload {
            start_ms: ts_ms,
            end_ms: None,
            activity_type: activity_type.to_string(),
            title: title.to_string(),
            source: source.to_string(),
            confidence: None,
            evidence,
        };
        let id = new_uuid_v7();
        let node = Node {
            id: id.clone(),
            kind: "TimeBlock".to_string(),
            space: space.to_string(),
            owner: owner.to_string(),
            created_at: ts_ms,
            updated_at: ts_ms,
            deleted: false,
            payload: serde_json::to_value(&payload)?,
        };
        self.upsert_node(&node)?;
        Ok(TimeBlockRecord { id, payload })
    }

    /// Replays an offline or delayed switch event timestamped at `ts_ms`.
    /// When `ts_ms` is current or ahead of the active block, delegates to
    /// `start_or_switch_timeblock`; when `ts_ms` falls in an earlier interval,
    /// inserts/splits cleanly at `ts_ms` so buffered watch taps are never dropped.
    #[allow(clippy::too_many_arguments)]
    pub fn replay_historical_switch(
        &self,
        owner: &str,
        space: &str,
        ts_ms: i64,
        activity_type: &str,
        title: &str,
        source: &str,
        evidence: Vec<String>,
    ) -> Result<TimeBlockRecord> {
        let active_start = self.active_timeblock(space)?.map(|b| b.payload.start_ms);
        if active_start.is_none_or(|s| ts_ms >= s) {
            return self.start_or_switch_timeblock(
                owner,
                space,
                ts_ms,
                activity_type,
                title,
                source,
                evidence,
            );
        }

        let enclosing = self
            .query_timeblocks_overlapping(ts_ms, ts_ms + 1, space)?
            .into_iter()
            .find(|b| {
                b.payload.start_ms <= ts_ms
                    && b.payload.end_ms.is_none_or(|end_ms| ts_ms < end_ms)
            });

        if let Some(target) = enclosing {
            if target.payload.activity_type == activity_type {
                return Ok(target);
            }
            if ts_ms > target.payload.start_ms {
                let (_, after) = self.split_timeblock(
                    owner,
                    space,
                    &target.id,
                    ts_ms,
                    &target.payload.activity_type,
                    &target.payload.title,
                    activity_type,
                    title,
                )?;
                if let Some(mut node) = self.get_node(&after.id)? {
                    let mut p = after.payload.clone();
                    p.source = source.to_string();
                    for ev in evidence {
                        if !p.evidence.contains(&ev) {
                            p.evidence.push(ev);
                        }
                    }
                    node.updated_at = now_ms();
                    node.payload = serde_json::to_value(&p)?;
                    self.upsert_node(&node)?;
                    return Ok(TimeBlockRecord {
                        id: after.id,
                        payload: p,
                    });
                }
                return Ok(after);
            }
            // Exact start boundary match: replace existing historical block in place.
            if let Some(mut node) = self.get_node(&target.id)? {
                let mut p = target.payload.clone();
                p.activity_type = activity_type.to_string();
                p.title = title.to_string();
                p.source = source.to_string();
                for ev in evidence {
                    if !p.evidence.contains(&ev) {
                        p.evidence.push(ev);
                    }
                }
                node.updated_at = now_ms();
                node.payload = serde_json::to_value(&p)?;
                self.upsert_node(&node)?;
                return Ok(TimeBlockRecord {
                    id: target.id,
                    payload: p,
                });
            }
        }

        // Unfilled historical gap before a later block.
        let next_start = self
            .query_timeblocks_overlapping(ts_ms, i64::MAX / 2, space)?
            .into_iter()
            .filter(|b| b.payload.start_ms > ts_ms)
            .map(|b| b.payload.start_ms)
            .min();
        let payload = TimeBlockPayload {
            start_ms: ts_ms,
            end_ms: next_start,
            activity_type: activity_type.to_string(),
            title: title.to_string(),
            source: source.to_string(),
            confidence: None,
            evidence,
        };
        let id = new_uuid_v7();
        let now = now_ms();
        self.upsert_node(&Node {
            id: id.clone(),
            kind: "TimeBlock".to_string(),
            space: space.to_string(),
            owner: owner.to_string(),
            created_at: ts_ms,
            updated_at: now,
            deleted: false,
            payload: serde_json::to_value(&payload)?,
        })?;
        Ok(TimeBlockRecord { id, payload })
    }

    /// Returns all TimeBlocks overlapping `[win_start_ms, win_end_ms]` without splitting across midnight.
    pub fn query_timeblocks_overlapping(
        &self,
        win_start_ms: i64,
        win_end_ms: i64,
        space: &str,
    ) -> Result<Vec<TimeBlockRecord>> {
        let mut stmt = self.conn().prepare(
            "SELECT id, payload FROM nodes
             WHERE kind = 'TimeBlock' AND space = ?1 AND deleted = 0
               AND CAST(json_extract(payload, '$.start_ms') AS INTEGER) < ?3
               AND (
                   json_extract(payload, '$.end_ms') IS NULL
                   OR CAST(json_extract(payload, '$.end_ms') AS INTEGER) > ?2
               )
             ORDER BY CAST(json_extract(payload, '$.start_ms') AS INTEGER) ASC",
        )?;
        let rows = stmt.query_map(params![space, win_start_ms, win_end_ms], |row| {
            let id: String = row.get(0)?;
            let payload_str: String = row.get(1)?;
            Ok((id, payload_str))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, payload_str) = item?;
            let payload: TimeBlockPayload = serde_json::from_str(&payload_str)?;
            out.push(TimeBlockRecord { id, payload });
        }
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn split_timeblock(
        &self,
        owner: &str,
        space: &str,
        node_id: &str,
        split_ms: i64,
        before_type: &str,
        before_title: &str,
        after_type: &str,
        after_title: &str,
    ) -> Result<(TimeBlockRecord, TimeBlockRecord)> {
        let mut orig = self
            .get_node(node_id)?
            .ok_or_else(|| KronisError::NotFound(format!("TimeBlock {node_id}")))?;
        let payload: TimeBlockPayload = serde_json::from_value(orig.payload.clone())?;
        if split_ms <= payload.start_ms {
            return Err(KronisError::Validation(
                "split_ms must be after block start_ms".into(),
            ));
        }
        if let Some(end_ms) = payload.end_ms
            && split_ms >= end_ms {
                return Err(KronisError::Validation(
                    "split_ms must be before block end_ms".into(),
                ));
            }

        let ts = now_ms();
        let before_payload = TimeBlockPayload {
            start_ms: payload.start_ms,
            end_ms: Some(split_ms),
            activity_type: before_type.to_string(),
            title: before_title.to_string(),
            source: payload.source.clone(),
            confidence: payload.confidence,
            evidence: payload.evidence.clone(),
        };
        orig.updated_at = ts;
        orig.payload = serde_json::to_value(&before_payload)?;
        self.upsert_node(&orig)?;

        let after_payload = TimeBlockPayload {
            start_ms: split_ms,
            end_ms: payload.end_ms,
            activity_type: after_type.to_string(),
            title: after_title.to_string(),
            source: payload.source,
            confidence: payload.confidence,
            evidence: payload.evidence,
        };
        let after_id = new_uuid_v7();
        let after_node = Node {
            id: after_id.clone(),
            kind: "TimeBlock".to_string(),
            space: space.to_string(),
            owner: owner.to_string(),
            created_at: ts,
            updated_at: ts,
            deleted: false,
            payload: serde_json::to_value(&after_payload)?,
        };
        self.upsert_node(&after_node)?;

        Ok((
            TimeBlockRecord {
                id: orig.id,
                payload: before_payload,
            },
            TimeBlockRecord {
                id: after_id,
                payload: after_payload,
            },
        ))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn adjust_timeblock(
        &self,
        space: &str,
        node_id: &str,
        new_start_ms: i64,
        new_end_ms: Option<i64>,
        activity_type: &str,
        title: &str,
        snap_neighbors: bool,
    ) -> Result<TimeBlockRecord> {
        if let Some(end) = new_end_ms
            && end <= new_start_ms {
                return Err(KronisError::Validation(
                    "new_end_ms must be greater than new_start_ms".into(),
                ));
            }

        let mut target_node = self
            .get_node(node_id)?
            .ok_or_else(|| KronisError::NotFound(format!("TimeBlock {node_id}")))?;
        let orig_payload: TimeBlockPayload = serde_json::from_value(target_node.payload.clone())?;
        let ts = now_ms();

        if snap_neighbors {
            let all = self.query_timeblocks_overlapping(i64::MIN / 2, i64::MAX / 2, space)?;
            if let Some(pos) = all.iter().position(|b| b.id == node_id) {
                if pos > 0 {
                    let prev = &all[pos - 1];
                    if prev.payload.end_ms == Some(orig_payload.start_ms)
                        && new_start_ms > prev.payload.start_ms
                        && let Some(mut prev_node) = self.get_node(&prev.id)? {
                            let mut p = prev.payload.clone();
                            p.end_ms = Some(new_start_ms);
                            prev_node.updated_at = ts;
                            prev_node.payload = serde_json::to_value(&p)?;
                            self.upsert_node(&prev_node)?;
                        }
                }
                if let (Some(old_end), Some(new_end)) = (orig_payload.end_ms, new_end_ms)
                    && pos + 1 < all.len() {
                        let next = &all[pos + 1];
                        if next.payload.start_ms == old_end
                            && next.payload.end_ms.map(|e| new_end < e).unwrap_or(true)
                            && let Some(mut next_node) = self.get_node(&next.id)? {
                                let mut n = next.payload.clone();
                                n.start_ms = new_end;
                                next_node.updated_at = ts;
                                next_node.payload = serde_json::to_value(&n)?;
                                self.upsert_node(&next_node)?;
                            }
                    }
            }
        }

        let updated = TimeBlockPayload {
            start_ms: new_start_ms,
            end_ms: new_end_ms,
            activity_type: activity_type.to_string(),
            title: title.to_string(),
            source: orig_payload.source,
            confidence: orig_payload.confidence,
            evidence: orig_payload.evidence,
        };
        target_node.updated_at = ts;
        target_node.payload = serde_json::to_value(&updated)?;
        self.upsert_node(&target_node)?;
        Ok(TimeBlockRecord {
            id: target_node.id,
            payload: updated,
        })
    }

    /// Merges sequential non-deleted TimeBlocks of the same `activity_type` whose gap
    /// is at most `max_gap_ms` (e.g., overlapping, touching, or micro-split blocks),
    /// tombstoning the absorbed blocks cleanly for CRDT replication.
    pub fn merge_adjacent_same_type_blocks(
        &self,
        space: &str,
        max_gap_ms: i64,
    ) -> Result<usize> {
        let mut all = self.query_timeblocks_overlapping(i64::MIN / 2, i64::MAX / 2, space)?;
        all.sort_by_key(|b| b.payload.start_ms);
        if all.len() < 2 {
            return Ok(0);
        }

        let ts = now_ms();
        let mut merged_count = 0usize;
        let mut keep = all[0].clone();
        let mut keep_dirty = false;

        for curr in all.into_iter().skip(1) {
            let same_type = keep.payload.activity_type == curr.payload.activity_type;
            let within_gap = match keep.payload.end_ms {
                None => true,
                Some(prev_end) => curr.payload.start_ms - prev_end <= max_gap_ms,
            };

            if same_type && within_gap {
                keep.payload.end_ms = match (keep.payload.end_ms, curr.payload.end_ms) {
                    (None, _) | (_, None) => None,
                    (Some(a), Some(b)) => Some(a.max(b)),
                };
                for ev in curr.payload.evidence {
                    if !keep.payload.evidence.contains(&ev) {
                        keep.payload.evidence.push(ev);
                    }
                }
                self.tombstone_node(&curr.id, ts)?;
                keep_dirty = true;
                merged_count += 1;
            } else {
                // Enforce strict contiguity: close older unclosed or overlapping blocks
                // left behind by concurrent offline CRDT switches.
                if keep.payload.end_ms.is_none()
                    || keep
                        .payload
                        .end_ms
                        .is_some_and(|prev_end| prev_end > curr.payload.start_ms)
                {
                    if curr.payload.start_ms <= keep.payload.start_ms {
                        self.tombstone_node(&keep.id, ts)?;
                        merged_count += 1;
                        keep_dirty = false;
                        keep = curr;
                        continue;
                    }
                    keep.payload.end_ms = Some(curr.payload.start_ms);
                    keep_dirty = true;
                    merged_count += 1;
                }
                if keep_dirty {
                    if let Some(mut node) = self.get_node(&keep.id)? {
                        node.updated_at = ts;
                        node.payload = serde_json::to_value(&keep.payload)?;
                        self.upsert_node(&node)?;
                    }
                    keep_dirty = false;
                }
                keep = curr;
            }
        }

        if keep_dirty
            && let Some(mut node) = self.get_node(&keep.id)? {
                node.updated_at = ts;
                node.payload = serde_json::to_value(&keep.payload)?;
                self.upsert_node(&node)?;
            }

        Ok(merged_count)
    }

    /// Reconciles an automatically detected sleep interval (e.g., Watch / OHealth via Health Connect)
    /// into contiguous CRDT TimeBlocks without overwriting explicit manual entries.
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_sleep_session_block(
        &self,
        owner: &str,
        space: &str,
        start_ms: i64,
        end_ms: i64,
        title: &str,
        evidence_tag: &str,
    ) -> Result<bool> {
        // Ignore micro-segments < 15 minutes
        if end_ms <= start_ms || (end_ms - start_ms) < 900_000 {
            return Ok(false);
        }

        let node_id = format!("sleep:hc:{start_ms}:{end_ms}");
        if let Some(existing) = self.get_node(&node_id)?
            && !existing.deleted
        {
            return Ok(false);
        }

        let overlapping = self.query_timeblocks_overlapping(start_ms, end_ms, space)?;
        let span = (end_ms - start_ms) as f64;
        for b in &overlapping {
            let bs = b.payload.start_ms.max(start_ms);
            let be = b.payload.end_ms.unwrap_or(end_ms).min(end_ms);
            let ov = (be - bs).max(0) as f64;
            if (b.payload.activity_type == "sleep" || b.payload.source == "manual")
                && ov / span >= 0.40
            {
                return Ok(false);
            }
        }

        let ts = now_ms();
        // Trim any automatic/non-manual block that spans over [start_ms, end_ms]
        for b in overlapping {
            if b.payload.source == "manual" || b.payload.activity_type == "sleep" {
                continue;
            }
            if let Some(mut node) = self.get_node(&b.id)? {
                let orig_end = b.payload.end_ms;
                if b.payload.start_ms < start_ms {
                    let mut p = b.payload.clone();
                    p.end_ms = Some(start_ms);
                    node.updated_at = ts;
                    node.payload = serde_json::to_value(&p)?;
                    self.upsert_node(&node)?;

                    if orig_end.is_some_and(|e| e > end_ms) {
                        let tail_payload = TimeBlockPayload {
                            start_ms: end_ms,
                            end_ms: orig_end,
                            activity_type: b.payload.activity_type,
                            title: b.payload.title,
                            source: b.payload.source,
                            confidence: b.payload.confidence,
                            evidence: b.payload.evidence,
                        };
                        self.upsert_node(&Node {
                            id: new_uuid_v7(),
                            kind: "TimeBlock".to_string(),
                            space: space.to_string(),
                            owner: owner.to_string(),
                            created_at: end_ms,
                            updated_at: ts,
                            deleted: false,
                            payload: serde_json::to_value(&tail_payload)?,
                        })?;
                    }
                } else if orig_end.is_some_and(|e| e <= end_ms) {
                    self.tombstone_node(&b.id, ts)?;
                } else {
                    let mut p = b.payload.clone();
                    p.start_ms = end_ms;
                    node.updated_at = ts;
                    node.payload = serde_json::to_value(&p)?;
                    self.upsert_node(&node)?;
                }
            }
        }

        let clean_title = if title.trim().is_empty() {
            "Sleep"
        } else {
            title.trim()
        };
        let sleep_payload = TimeBlockPayload {
            start_ms,
            end_ms: Some(end_ms),
            activity_type: "sleep".to_string(),
            title: clean_title.to_string(),
            source: "health_connect".to_string(),
            confidence: Some(0.95),
            evidence: vec![evidence_tag.to_string()],
        };
        self.upsert_node(&Node {
            id: node_id,
            kind: "TimeBlock".to_string(),
            space: space.to_string(),
            owner: owner.to_string(),
            created_at: start_ms,
            updated_at: ts,
            deleted: false,
            payload: serde_json::to_value(&sleep_payload)?,
        })?;
        let _ = self.merge_adjacent_same_type_blocks(space, 60_000);
        Ok(true)
    }

    /// Detects an existing non-deleted TimeBlock owner for upgrades from pre-settings.json installs.
    pub fn find_latest_timeblock_owner(&self) -> Result<Option<String>> {
        let mut stmt = self.conn().prepare(
            "SELECT owner FROM nodes
             WHERE kind = 'TimeBlock' AND deleted = 0 AND trim(owner) != ''
             ORDER BY updated_at DESC
             LIMIT 1",
        )?;
        let mut rows = stmt.query([])?;
        if let Some(row) = rows.next()? {
            return Ok(Some(row.get(0)?));
        }
        Ok(None)
    }

    /// Reassigns all non-deleted TimeBlock, MicroLabel, ActivityInference, and WorkoutSession
    /// entries from `old_name` (case-insensitive) to `new_name`, then coalesces adjacent
    /// identical blocks cleanly for CRDT replication.
    pub fn reassign_activity_type_entries(
        &self,
        space: &str,
        old_name: &str,
        new_name: &str,
        ts_ms: i64,
    ) -> Result<usize> {
        let old_trimmed = old_name.trim();
        let new_trimmed = new_name.trim();
        if old_trimmed.is_empty() || new_trimmed.is_empty() {
            return Err(KronisError::Validation(
                "old_name and new_name cannot be empty".into(),
            ));
        }

        let mut updated = 0usize;
        for mut node in self.list_nodes_by_kind("TimeBlock", space)? {
            if let Ok(mut p) = serde_json::from_value::<TimeBlockPayload>(node.payload.clone())
                && p.activity_type.eq_ignore_ascii_case(old_trimmed)
            {
                if p.title.eq_ignore_ascii_case(old_trimmed) {
                    p.title = new_trimmed.to_string();
                }
                p.activity_type = new_trimmed.to_string();
                node.updated_at = ts_ms;
                node.payload = serde_json::to_value(&p)?;
                self.upsert_node(&node)?;
                updated += 1;
            }
        }
        for mut node in self.list_nodes_by_kind("MicroLabel", space)? {
            if let Ok(mut p) =
                serde_json::from_value::<crate::types::MicroLabelPayload>(node.payload.clone())
                && p.label.eq_ignore_ascii_case(old_trimmed)
            {
                p.label = new_trimmed.to_string();
                node.updated_at = ts_ms;
                node.payload = serde_json::to_value(&p)?;
                self.upsert_node(&node)?;
                updated += 1;
            }
        }
        for mut node in self.list_nodes_by_kind("ActivityInference", space)? {
            if let Ok(mut p) =
                serde_json::from_value::<crate::types::InferencePayload>(node.payload.clone())
                && p.label.eq_ignore_ascii_case(old_trimmed)
            {
                p.label = new_trimmed.to_string();
                node.updated_at = ts_ms;
                node.payload = serde_json::to_value(&p)?;
                self.upsert_node(&node)?;
                updated += 1;
            }
        }
        for mut node in self.list_nodes_by_kind("WorkoutSession", space)? {
            if let Ok(mut p) =
                serde_json::from_value::<crate::types::WorkoutSessionPayload>(node.payload.clone())
                && p.activity_type.eq_ignore_ascii_case(old_trimmed)
            {
                p.activity_type = new_trimmed.to_string();
                node.updated_at = ts_ms;
                node.payload = serde_json::to_value(&p)?;
                self.upsert_node(&node)?;
                updated += 1;
            }
        }

        if updated > 0 {
            let _ = self.merge_adjacent_same_type_blocks(space, 60_000);
        }
        Ok(updated)
    }

    pub fn compute_analysis(
        &self,
        start_ms: i64,
        end_ms: i64,
        space: &str,
    ) -> Result<AnalysisSummary> {
        let blocks = self.query_timeblocks_overlapping(start_ms, end_ms, space)?;
        let mut by_type: HashMap<String, i64> = HashMap::new();
        let mut daily: HashMap<(String, String), i64> = HashMap::new();
        let mut total_ms: i64 = 0;

        for b in blocks {
            let b_start = b.payload.start_ms.max(start_ms);
            let b_end = b.payload.end_ms.unwrap_or(end_ms).min(end_ms);
            if b_end <= b_start {
                continue;
            }
            let dur = b_end - b_start;
            total_ms += dur;
            *by_type.entry(b.payload.activity_type.clone()).or_insert(0) += dur;

            // Clip into UTC day buckets for trend rendering without modifying stored nodes.
            let day_ms = 86_400_000i64;
            let mut cursor = b_start;
            while cursor < b_end {
                let day_idx = cursor.div_euclid(day_ms);
                let next_day_start = (day_idx + 1) * day_ms;
                let slice_end = b_end.min(next_day_start);
                let slice_dur = slice_end - cursor;
                let day_str = chrono::DateTime::from_timestamp_millis(day_idx * day_ms)
                    .map(|dt| dt.format("%Y-%m-%d").to_string())
                    .unwrap_or_else(|| "1970-01-01".to_string());
                *daily
                    .entry((day_str, b.payload.activity_type.clone()))
                    .or_insert(0) += slice_dur;
                cursor = slice_end;
            }
        }

        let mut breakdown: Vec<ActivityDuration> = by_type
            .into_iter()
            .map(|(activity_type, duration_ms)| ActivityDuration {
                activity_type,
                duration_ms,
                percentage: if total_ms > 0 {
                    (duration_ms as f64) / (total_ms as f64)
                } else {
                    0.0
                },
            })
            .collect();
        breakdown.sort_by_key(|a| std::cmp::Reverse(a.duration_ms));

        let mut daily_trends: Vec<DailyBucket> = daily
            .into_iter()
            .map(|((day_utc, activity_type), duration_ms)| DailyBucket {
                day_utc,
                activity_type,
                duration_ms,
            })
            .collect();
        daily_trends.sort_by(|a, b| a.day_utc.cmp(&b.day_utc).then(a.activity_type.cmp(&b.activity_type)));

        Ok(AnalysisSummary {
            start_ms,
            end_ms,
            total_ms,
            breakdown,
            daily_trends,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contiguous_blocks_span_midnight_without_splitting() {
        let db = KronisDb::open_in_memory().expect("open");
        // 2026-12-12T22:00:00Z -> 2026-12-13T06:00:00Z (8 hours across midnight)
        let start = 1_797_112_800_000i64;
        let wake = start + 8 * 3_600_000;
        let b1 = db
            .start_or_switch_timeblock("dr42", "private", start, "sleep", "Post-call sleep", "manual", vec![])
            .expect("start sleep");
        assert!(b1.payload.end_ms.is_none());

        let b2 = db
            .start_or_switch_timeblock("dr42", "private", wake, "study.pathology", "Robbins reading", "manual", vec![])
            .expect("switch to study");
        assert_eq!(b2.payload.start_ms, wake);

        let blocks = db
            .query_timeblocks_overlapping(start, wake + 3_600_000, "private")
            .expect("query");
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].payload.end_ms, Some(wake));
        assert_eq!(blocks[0].payload.title, "Post-call sleep");

        let split_at = start + 4 * 3_600_000;
        let (first, second) = db
            .split_timeblock(
                "dr42",
                "private",
                &blocks[0].id,
                split_at,
                "sleep",
                "Nap part 1",
                "break.rest",
                "Awake break",
            )
            .expect("split");
        assert_eq!(first.payload.end_ms, Some(split_at));
        assert_eq!(second.payload.start_ms, split_at);
        assert_eq!(second.payload.end_ms, Some(wake));
    }

    #[test]
    fn coalesces_same_type_switches_and_merges_adjacent_blocks() {
        let db = KronisDb::open_in_memory().expect("open");
        let t0 = 1_797_126_000_000i64;

        let b1 = db
            .start_or_switch_timeblock(
                "dr42",
                "private",
                t0,
                "coding",
                "Coding",
                "inference_accepted",
                vec!["ev1".into()],
            )
            .expect("first coding");
        let b2 = db
            .start_or_switch_timeblock(
                "dr42",
                "private",
                t0 + 60_000,
                "coding",
                "Coding",
                "inference_accepted",
                vec!["ev2".into()],
            )
            .expect("coalesced coding");
        assert_eq!(b1.id, b2.id);
        assert_eq!(b2.payload.evidence, vec!["ev1".to_string(), "ev2".to_string()]);

        // Insert two raw fragmented closed coding blocks manually + one distinct block
        let raw_a = Node {
            id: new_uuid_v7(),
            kind: "TimeBlock".to_string(),
            space: "private".to_string(),
            owner: "dr42".to_string(),
            created_at: t0 - 120_000,
            updated_at: t0 - 120_000,
            deleted: false,
            payload: serde_json::to_value(TimeBlockPayload {
                start_ms: t0 - 120_000,
                end_ms: Some(t0 - 60_000),
                activity_type: "coding".to_string(),
                title: "Coding".to_string(),
                source: "inference_accepted".to_string(),
                confidence: None,
                evidence: vec!["rawA".into()],
            })
            .expect("json"),
        };
        let raw_b = Node {
            id: new_uuid_v7(),
            kind: "TimeBlock".to_string(),
            space: "private".to_string(),
            owner: "dr42".to_string(),
            created_at: t0 - 60_000,
            updated_at: t0 - 60_000,
            deleted: false,
            payload: serde_json::to_value(TimeBlockPayload {
                start_ms: t0 - 60_000,
                end_ms: Some(t0),
                activity_type: "coding".to_string(),
                title: "Coding".to_string(),
                source: "inference_accepted".to_string(),
                confidence: None,
                evidence: vec!["rawB".into()],
            })
            .expect("json"),
        };
        db.upsert_node(&raw_a).expect("rawA");
        db.upsert_node(&raw_b).expect("rawB");

        let merged = db
            .merge_adjacent_same_type_blocks("private", 60_000)
            .expect("merge");
        assert_eq!(merged, 2);

        let all = db
            .query_timeblocks_overlapping(t0 - 200_000, t0 + 200_000, "private")
            .expect("query");
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].payload.start_ms, t0 - 120_000);
        assert!(all[0].payload.end_ms.is_none());
        assert_eq!(all[0].payload.evidence.len(), 4);
    }

    #[test]
    fn sleep_session_reconciles_over_non_manual_block_idempotently() {
        let db = KronisDb::open_in_memory().expect("open");
        let t0 = 1_797_100_000_000i64;
        db.start_or_switch_timeblock(
            "dr42",
            "private",
            t0,
            "break.rest",
            "Rest",
            "inference_accepted",
            vec![],
        )
        .expect("rest");

        let sleep_start = t0 + 3_600_000;
        let sleep_end = sleep_start + 7 * 3_600_000;
        let inserted = db
            .upsert_sleep_session_block(
                "dr42",
                "private",
                sleep_start,
                sleep_end,
                "Sleep (Watch)",
                "ohealth:health_connect",
            )
            .expect("sleep insert");
        assert!(inserted);

        let inserted_again = db
            .upsert_sleep_session_block(
                "dr42",
                "private",
                sleep_start,
                sleep_end,
                "Sleep (Watch)",
                "ohealth:health_connect",
            )
            .expect("idempotent");
        assert!(!inserted_again);

        let all = db
            .query_timeblocks_overlapping(t0, sleep_end + 1_000_000, "private")
            .expect("query");
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].payload.activity_type, "break.rest");
        assert_eq!(all[0].payload.end_ms, Some(sleep_start));
        assert_eq!(all[1].payload.activity_type, "sleep");
        assert_eq!(all[1].payload.start_ms, sleep_start);
        assert_eq!(all[1].payload.end_ms, Some(sleep_end));
    }

    #[test]
    fn fragmented_sleep_does_not_clone_pre_sleep_rest_across_wake_gaps() {
        let db = KronisDb::open_in_memory().expect("open");
        let t0 = 1_797_332_710_000i64;
        db.start_or_switch_timeblock(
            "dr42",
            "private",
            t0,
            "break.rest",
            "Rest",
            "inference_accepted",
            vec!["accepted_inference:01a27960".into()],
        )
        .expect("rest");

        let s1_start = t0 + 2_000_000;
        let s1_end = s1_start + 4_320_000;
        let s2_start = s1_end + 6_000_000;
        let s2_end = s2_start + 1_860_000;

        assert!(db
            .upsert_sleep_session_block("dr42", "private", s1_start, s1_end, "Sleep", "hc")
            .expect("s1"));
        assert!(db
            .upsert_sleep_session_block("dr42", "private", s2_start, s2_end, "Sleep", "hc")
            .expect("s2"));

        let all = db
            .query_timeblocks_overlapping(t0, s2_end + 1_000_000, "private")
            .expect("query");
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].payload.activity_type, "break.rest");
        assert_eq!(all[0].payload.end_ms, Some(s1_start));
        assert_eq!(all[1].payload.activity_type, "sleep");
        assert_eq!(all[2].payload.activity_type, "sleep");
        assert!(db.active_timeblock("private").expect("active").is_none());
    }

    #[test]
    fn offline_historical_watch_replay_inserts_into_past_without_failing() {
        let db = KronisDb::open_in_memory().expect("open");
        let t0 = 1_797_200_000_000i64;
        let t_phone = t0 + 4 * 3_600_000;
        let t_watch_1 = t0 + 3_600_000;
        let t_watch_2 = t0 + 2 * 3_600_000;

        db.start_or_switch_timeblock("dr42", "private", t0, "break.rest", "Coffee", "manual", vec![])
            .expect("coffee");
        db.start_or_switch_timeblock("dr42", "private", t_phone, "coding", "Coding", "manual", vec![])
            .expect("phone coding");

        // Delayed watch taps arrive after Phone already started a later active block.
        db.replay_historical_switch(
            "dr42",
            "private",
            t_watch_1,
            "clinical.rounds",
            "Clinical Rounds",
            "watch_microlabel",
            vec!["watch:hospital:clinical.rounds".into()],
        )
        .expect("replay watch 1");
        db.replay_historical_switch(
            "dr42",
            "private",
            t_watch_2,
            "study.pathology",
            "Study Pathology",
            "watch_microlabel",
            vec!["watch:hospital:study.pathology".into()],
        )
        .expect("replay watch 2");

        let all = db
            .query_timeblocks_overlapping(t0, t_phone + 3_600_000, "private")
            .expect("query");
        assert_eq!(all.len(), 4);
        assert_eq!(all[0].payload.activity_type, "break.rest");
        assert_eq!(all[0].payload.end_ms, Some(t_watch_1));
        assert_eq!(all[1].payload.activity_type, "clinical.rounds");
        assert_eq!(all[1].payload.end_ms, Some(t_watch_2));
        assert_eq!(all[2].payload.activity_type, "study.pathology");
        assert_eq!(all[2].payload.end_ms, Some(t_phone));
        assert_eq!(all[3].payload.activity_type, "coding");
        assert!(all[3].payload.end_ms.is_none());
    }

    #[test]
    fn reassign_activity_type_entries_migrates_blocks_labels_and_coalesces() {
        let db = KronisDb::open_in_memory().expect("open");
        db.seed_day_one("user1", "private").expect("seed");
        let t0 = 1_797_300_000_000i64;
        let t1 = t0 + 600_000;
        let t2 = t1 + 600_000;
        db.start_or_switch_timeblock("user1", "private", t0, "chores", "Chores", "manual", vec![])
            .expect("chores");
        db.start_or_switch_timeblock("user1", "private", t1, "Cores", "Cores", "manual", vec![])
            .expect("typo");
        db.start_or_switch_timeblock("user1", "private", t2, "focus", "Focus", "manual", vec![])
            .expect("focus");

        let moved = db
            .reassign_activity_type_entries("private", "Cores", "chores", t2 + 1000)
            .expect("reassign");
        assert_eq!(moved, 1);

        let all = db
            .query_timeblocks_overlapping(t0, t2 + 600_000, "private")
            .expect("query");
        // Adjacent chores + migrated Cores should coalesce cleanly into 1 chores + 1 focus block.
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].payload.activity_type, "chores");
        assert_eq!(all[0].payload.end_ms, Some(t2));
        assert_eq!(all[1].payload.activity_type, "focus");
    }

    #[test]
    fn merge_closes_stale_open_and_overlapping_concurrent_blocks() {
        let db = KronisDb::open_in_memory().expect("open");
        let t0 = 1_798_000_000_000i64;
        let t1 = t0 + 900_000;
        let t2 = t1 + 1_800_000;
        let t3 = t2 + 600_000;

        // Simulate concurrent offline switches synced via CRDT leaving multiple open/overlapping blocks.
        for (id, start_ms, end_ms, act) in [
            ("b1", t0, None, "break.rest"),
            ("b2", t1, Some(t3), "coding"),
            ("b3", t2, None, "break.meal"),
        ] {
            let p = TimeBlockPayload {
                start_ms,
                end_ms,
                activity_type: act.to_string(),
                title: act.to_string(),
                source: "manual".to_string(),
                confidence: None,
                evidence: vec![],
            };
            db.upsert_node(&Node {
                id: id.to_string(),
                kind: "TimeBlock".to_string(),
                space: "private".to_string(),
                owner: "u1".to_string(),
                created_at: start_ms,
                updated_at: start_ms,
                deleted: false,
                payload: serde_json::to_value(&p).expect("val"),
            })
            .expect("insert");
        }

        let repaired = db
            .merge_adjacent_same_type_blocks("private", 60_000)
            .expect("merge");
        assert_eq!(repaired, 2);

        let all = db
            .query_timeblocks_overlapping(t0, t3 + 60_000, "private")
            .expect("query");
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].payload.end_ms, Some(t1));
        assert_eq!(all[1].payload.end_ms, Some(t2));
        assert_eq!(all[2].payload.end_ms, None);
    }
}
