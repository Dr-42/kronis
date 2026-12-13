use std::collections::HashMap;

use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::{
    error::Result,
    graph::KronisDb,
    timeblocks::TimeBlockRecord,
    types::{
        now_ms, DailyHealthSummaryPayload, Edge, Node, RoutePoint, WorkoutRoutePayload,
        WorkoutSessionPayload,
    },
};

pub fn is_valid_coord(lat: f64, lon: f64) -> bool {
    lat.is_finite()
        && lon.is_finite()
        && (-90.0..=90.0).contains(&lat)
        && (-180.0..=180.0).contains(&lon)
}

pub fn is_workout_activity(activity_type: &str) -> bool {
    let lower = activity_type.trim().to_ascii_lowercase();
    lower == "workout"
        || lower.starts_with("workout.")
        || lower.contains("run")
        || lower.contains("jog")
        || lower.contains("walk")
        || lower.contains("cycle")
        || lower.contains("cardio")
        || lower.contains("gym")
}

pub fn haversine_meters(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let r = 6_371_000.0_f64;
    let d_lat = (lat2 - lat1).to_radians();
    let d_lon = (lon2 - lon1).to_radians();
    let a = (d_lat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (d_lon / 2.0).sin().powi(2);
    let c = 2.0 * a.sqrt().atan2((1.0 - a).sqrt());
    r * c
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkoutWithRouteDto {
    pub session_id: String,
    pub timeblock_id: Option<String>,
    pub payload: WorkoutSessionPayload,
    pub points: Vec<RoutePoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FitnessSnapshotDto {
    pub today: DailyHealthSummaryPayload,
    pub daily_history: Vec<DailyHealthSummaryPayload>,
    pub workouts: Vec<WorkoutWithRouteDto>,
}

impl KronisDb {
    pub fn get_or_default_daily_health(
        &self,
        space: &str,
        date_local: &str,
    ) -> DailyHealthSummaryPayload {
        let id = format!("health:{space}:{date_local}");
        if let Ok(Some(node)) = self.get_node(&id)
            && !node.deleted
                && let Ok(parsed) = serde_json::from_value::<DailyHealthSummaryPayload>(node.payload)
                {
                    return parsed;
                }
        DailyHealthSummaryPayload {
            date: date_local.to_string(),
            ..Default::default()
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_health_metrics(
        &self,
        owner: &str,
        space: &str,
        date_local: &str,
        step_counter_total: Option<u64>,
        step_detector_delta: u64,
        hr_samples: &[f64],
        workout_active: bool,
        body_weight_kg: f64,
        ts_ms: i64,
    ) -> Result<DailyHealthSummaryPayload> {
        let mut summary = self.get_or_default_daily_health(space, date_local);
        let weight = if body_weight_kg > 25.0 {
            body_weight_kg
        } else {
            70.0
        };

        let mut added_steps: u64 = step_detector_delta;
        if let Some(counter) = step_counter_total {
            match summary.last_step_counter {
                Some(prev) if counter >= prev => {
                    let diff = counter - prev;
                    // Guard against bogus jump while allowing real step bursts
                    if diff <= 10_000 {
                        added_steps = added_steps.max(diff);
                    }
                }
                Some(_) => {
                    // Watch reboot reset step counter; do not add raw total blindly
                }
                None => {
                    // Initialize baseline without inflating day total with boot history
                }
            }
            summary.last_step_counter = Some(counter);
            summary.last_step_counter_ts_ms = Some(ts_ms);
        }

        if added_steps > 0 {
            summary.steps = summary.steps.saturating_add(added_steps);
            let stride_m = if workout_active { 0.92 } else { 0.74 };
            let dist_add = added_steps as f64 * stride_m;
            summary.distance_m += dist_add;
            // ~0.04 kcal per walking step at 70kg scaled linearly by weight, higher during active workout
            let kcal_per_step = (if workout_active { 0.058 } else { 0.040 }) * (weight / 70.0);
            summary.active_kcal += added_steps as f64 * kcal_per_step;
            summary.active_minutes += added_steps / 100;
        }

        for &hr in hr_samples {
            if !(30.0..=230.0).contains(&hr) {
                continue;
            }
            let prev_count = summary.hr_sample_count as f64;
            let new_avg = match summary.avg_hr_bpm {
                Some(avg) if summary.hr_sample_count > 0 => {
                    (avg * prev_count + hr) / (prev_count + 1.0)
                }
                _ => hr,
            };
            summary.avg_hr_bpm = Some(new_avg);
            summary.min_hr_bpm = Some(summary.min_hr_bpm.map_or(hr, |m| m.min(hr)));
            summary.max_hr_bpm = Some(summary.max_hr_bpm.map_or(hr, |m| m.max(hr)));
            summary.hr_sample_count = summary.hr_sample_count.saturating_add(1);
        }

        let id = format!("health:{space}:{date_local}");
        let created_at = self
            .get_node(&id)?
            .map(|n| n.created_at)
            .unwrap_or(ts_ms);
        let node = Node {
            id,
            kind: "DailyHealthSummary".to_string(),
            space: space.to_string(),
            owner: owner.to_string(),
            created_at,
            updated_at: ts_ms,
            deleted: false,
            payload: serde_json::to_value(&summary)?,
        };
        self.upsert_node(&node)?;
        Ok(summary)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync_workout_from_timeblock(
        &self,
        owner: &str,
        space: &str,
        block: Option<&TimeBlockRecord>,
        gps_source: &str,
        static_zone_suppressed: Option<&str>,
        added_steps: u64,
        hr_samples: &[f64],
        body_weight_kg: f64,
        ts_ms: i64,
    ) -> Result<Option<String>> {
        let active_session_id = self.find_active_workout_session_id(space)?;

        match block {
            Some(tb) if is_workout_activity(&tb.payload.activity_type) => {
                let session_id = format!("workout:{}", tb.id);
                let mut payload = if let Some(existing) = self.get_node(&session_id)? {
                    serde_json::from_value::<WorkoutSessionPayload>(existing.payload)
                        .unwrap_or_else(|_| WorkoutSessionPayload {
                            activity_type: tb.payload.activity_type.clone(),
                            title: tb.payload.title.clone(),
                            start_ms: tb.payload.start_ms,
                            end_ms: tb.payload.end_ms,
                            gps_source: gps_source.to_string(),
                            static_zone_suppressed: static_zone_suppressed.map(|s| s.to_string()),
                            ..Default::default()
                        })
                } else {
                    WorkoutSessionPayload {
                        activity_type: tb.payload.activity_type.clone(),
                        title: tb.payload.title.clone(),
                        start_ms: tb.payload.start_ms,
                        end_ms: tb.payload.end_ms,
                        gps_source: gps_source.to_string(),
                        static_zone_suppressed: static_zone_suppressed.map(|s| s.to_string()),
                        ..Default::default()
                    }
                };

                payload.start_ms = tb.payload.start_ms;
                payload.end_ms = tb.payload.end_ms;
                payload.title = tb.payload.title.clone();
                if payload.gps_source == "none" || gps_source == "phone" || gps_source == "watch" {
                    payload.gps_source = gps_source.to_string();
                }
                if let Some(z) = static_zone_suppressed {
                    if payload.gps_source == "none" || payload.gps_source == "suppressed_static_zone"
                    {
                        payload.gps_source = "suppressed_static_zone".to_string();
                    }
                    payload.static_zone_suppressed = Some(z.to_string());
                }

                if added_steps > 0 {
                    payload.steps = payload.steps.saturating_add(added_steps);
                    // Only estimate distance from steps if GPS hasn't already tracked further
                    if payload.gps_source != "phone" && payload.gps_source != "watch" {
                        payload.distance_m += added_steps as f64 * 0.92;
                    }
                }

                for &hr in hr_samples {
                    if (30.0..=230.0).contains(&hr) {
                        let prev = payload.avg_hr_bpm.unwrap_or(hr);
                        payload.avg_hr_bpm = Some((prev * 4.0 + hr) / 5.0);
                        payload.max_hr_bpm = Some(payload.max_hr_bpm.map_or(hr, |m| m.max(hr)));
                    }
                }

                let weight = if body_weight_kg > 25.0 {
                    body_weight_kg
                } else {
                    70.0
                };
                let dur_hours = (ts_ms - payload.start_ms).max(0) as f64 / 3_600_000.0;
                let met = if payload.activity_type.contains("run") {
                    8.5
                } else if payload.activity_type.contains("walk") {
                    3.8
                } else {
                    6.0
                };
                payload.calories_kcal = (met * weight * dur_hours).max(payload.calories_kcal);
                if payload.distance_m > 30.0 && dur_hours > 0.001 {
                    let secs = dur_hours * 3600.0;
                    payload.avg_pace_sec_per_km = Some(secs / (payload.distance_m / 1000.0));
                }

                let created_at = self
                    .get_node(&session_id)?
                    .map(|n| n.created_at)
                    .unwrap_or(tb.payload.start_ms);
                self.upsert_node(&Node {
                    id: session_id.clone(),
                    kind: "WorkoutSession".to_string(),
                    space: space.to_string(),
                    owner: owner.to_string(),
                    created_at,
                    updated_at: ts_ms,
                    deleted: false,
                    payload: serde_json::to_value(&payload)?,
                })?;

                let edge_id = format!("edge:tracks_workout:{session_id}");
                self.upsert_edge(&Edge {
                    id: edge_id,
                    kind: "tracks_workout".to_string(),
                    src: session_id.clone(),
                    dst: tb.id.clone(),
                    space: space.to_string(),
                    owner: owner.to_string(),
                    created_at: ts_ms,
                    updated_at: ts_ms,
                    deleted: false,
                    payload: serde_json::json!({}),
                })?;

                // Close any stale earlier active WorkoutSession if switched
                if let Some(old_id) = active_session_id
                    && old_id != session_id {
                        self.close_workout_session(&old_id, tb.payload.start_ms)?;
                    }

                Ok(Some(session_id))
            }
            _ => {
                if let Some(old_id) = active_session_id {
                    self.close_workout_session(&old_id, ts_ms)?;
                }
                Ok(None)
            }
        }
    }

    fn close_workout_session(&self, session_id: &str, end_ms: i64) -> Result<()> {
        if let Some(mut node) = self.get_node(session_id)?
            && let Ok(mut payload) =
                serde_json::from_value::<WorkoutSessionPayload>(node.payload.clone())
                && payload.end_ms.is_none() {
                    payload.end_ms = Some(end_ms.max(payload.start_ms));
                    node.updated_at = now_ms();
                    node.payload = serde_json::to_value(&payload)?;
                    self.upsert_node(&node)?;
                }
        Ok(())
    }

    fn find_active_workout_session_id(&self, space: &str) -> Result<Option<String>> {
        let mut stmt = self.conn().prepare(
            "SELECT id FROM nodes
             WHERE kind = 'WorkoutSession' AND space = ?1 AND deleted = 0
               AND json_extract(payload, '$.end_ms') IS NULL
             ORDER BY updated_at DESC LIMIT 1",
        )?;
        let mut rows = stmt.query(params![space])?;
        if let Some(row) = rows.next()? {
            return Ok(Some(row.get(0)?));
        }
        Ok(None)
    }

    pub fn append_workout_route_point(
        &self,
        owner: &str,
        space: &str,
        session_id: &str,
        mut point: RoutePoint,
        gps_source: &str,
    ) -> Result<bool> {
        if !is_valid_coord(point.lat, point.lon) {
            return Ok(false);
        }
        point.ele_m = point.ele_m.filter(|v| v.is_finite());
        point.hr_bpm = point.hr_bpm.filter(|v| (30.0..=230.0).contains(v));
        point.speed_mps = point.speed_mps.filter(|v| v.is_finite() && *v >= 0.0);

        let route_id = format!("route:{session_id}");
        let mut route = if let Some(existing) = self.get_node(&route_id)? {
            serde_json::from_value::<WorkoutRoutePayload>(existing.payload).unwrap_or_else(|_| {
                WorkoutRoutePayload {
                    session_id: session_id.to_string(),
                    points: Vec::new(),
                }
            })
        } else {
            WorkoutRoutePayload {
                session_id: session_id.to_string(),
                points: Vec::new(),
            }
        };

        let mut added_dist_m = 0.0_f64;
        let mut added_ele_m = 0.0_f64;
        if let Some(last) = route.points.last() {
            let d = haversine_meters(last.lat, last.lon, point.lat, point.lon);
            let dt = (point.ts_ms - last.ts_ms).abs();
            // Reject multi-kilometer GPS glitches (>120 m/s) or tiny jitter (<5 m within 8s)
            if dt > 0 && d / (dt as f64 / 1000.0) > 120.0 {
                return Ok(false);
            }
            if d < 5.0 && dt < 8_000 {
                return Ok(false);
            }
            added_dist_m = d;
            if let (Some(prev_ele), Some(new_ele)) = (last.ele_m, point.ele_m) {
                let delta_ele = new_ele - prev_ele;
                if delta_ele > 0.5 && delta_ele < 40.0 {
                    added_ele_m = delta_ele;
                }
            }
        }

        let ts_ms = point.ts_ms;
        route.points.push(point);
        if route.points.len() > 4_000 {
            route.points.remove(0);
        }

        let created_at = self
            .get_node(&route_id)?
            .map(|n| n.created_at)
            .unwrap_or(ts_ms);
        self.upsert_node(&Node {
            id: route_id.clone(),
            kind: "WorkoutRoute".to_string(),
            space: space.to_string(),
            owner: owner.to_string(),
            created_at,
            updated_at: ts_ms,
            deleted: false,
            payload: serde_json::to_value(&route)?,
        })?;

        let edge_id = format!("edge:route_of:{route_id}");
        self.upsert_edge(&Edge {
            id: edge_id,
            kind: "route_of".to_string(),
            src: route_id,
            dst: session_id.to_string(),
            space: space.to_string(),
            owner: owner.to_string(),
            created_at: ts_ms,
            updated_at: ts_ms,
            deleted: false,
            payload: serde_json::json!({}),
        })?;

        if let Some(mut session_node) = self.get_node(session_id)?
            && let Ok(mut sp) =
                serde_json::from_value::<WorkoutSessionPayload>(session_node.payload.clone())
            {
                sp.distance_m += added_dist_m;
                sp.elevation_gain_m += added_ele_m;
                sp.gps_source = gps_source.to_string();
                let secs = ((ts_ms - sp.start_ms).max(1) as f64) / 1000.0;
                if sp.distance_m > 30.0 {
                    sp.avg_pace_sec_per_km = Some(secs / (sp.distance_m / 1000.0));
                }
                session_node.updated_at = ts_ms;
                session_node.payload = serde_json::to_value(&sp)?;
                self.upsert_node(&session_node)?;
            }

        Ok(true)
    }

    pub fn get_fitness_snapshot(
        &self,
        space: &str,
        today_local: &str,
        limit_days: usize,
    ) -> Result<FitnessSnapshotDto> {
        let today = self.get_or_default_daily_health(space, today_local);

        let mut daily_history = Vec::new();
        for n in self.list_nodes_by_kind("DailyHealthSummary", space)? {
            if let Ok(p) = serde_json::from_value::<DailyHealthSummaryPayload>(n.payload) {
                daily_history.push(p);
            }
        }
        daily_history.sort_by(|a, b| b.date.cmp(&a.date));
        daily_history.truncate(limit_days);

        let mut routes_by_session: HashMap<String, Vec<RoutePoint>> = HashMap::new();
        for n in self.list_nodes_by_kind("WorkoutRoute", space)? {
            if let Ok(rp) = serde_json::from_value::<WorkoutRoutePayload>(n.payload) {
                routes_by_session.insert(rp.session_id, rp.points);
            }
        }

        let mut workouts = Vec::new();
        for n in self.list_nodes_by_kind("WorkoutSession", space)? {
            if let Ok(sp) = serde_json::from_value::<WorkoutSessionPayload>(n.payload) {
                let points = routes_by_session.remove(&n.id).unwrap_or_default();
                let timeblock_id = n.id.strip_prefix("workout:").map(|s| s.to_string());
                workouts.push(WorkoutWithRouteDto {
                    session_id: n.id,
                    timeblock_id,
                    payload: sp,
                    points,
                });
            }
        }
        workouts.sort_by_key(|a| std::cmp::Reverse(a.payload.start_ms));
        workouts.truncate(30);

        Ok(FitnessSnapshotDto {
            today,
            daily_history,
            workouts,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_metrics_workout_session_and_route_roundtrip() {
        let db = KronisDb::open_in_memory().expect("in-memory db");
        db.seed_day_one("dr42", "private").expect("seed");

        // Initial counter sets baseline; subsequent increment records steps + kcal + HR
        let _ = db
            .record_health_metrics("dr42", "private", "2026-12-13", Some(1000), 0, &[78.0], false, 70.0, 1_000_000)
            .expect("baseline");
        let after = db
            .record_health_metrics("dr42", "private", "2026-12-13", Some(1250), 0, &[142.0], true, 70.0, 1_060_000)
            .expect("update");
        assert_eq!(after.steps, 250);
        assert!(after.active_kcal > 10.0);
        assert_eq!(after.max_hr_bpm, Some(142.0));

        let tb = db
            .start_or_switch_timeblock("dr42", "private", 1_000_000, "workout", "Morning Run", "manual", vec![])
            .expect("tb");
        let session_id = db
            .sync_workout_from_timeblock("dr42", "private", Some(&tb), "phone", None, 250, &[142.0], 70.0, 1_060_000)
            .expect("workout")
            .expect("session id");

        assert!(db
            .append_workout_route_point(
                "dr42",
                "private",
                &session_id,
                RoutePoint {
                    ts_ms: 1_000_000,
                    lat: 22.5726,
                    lon: 88.3639,
                    ele_m: Some(12.0),
                    hr_bpm: Some(140.0),
                    speed_mps: Some(3.1),
                },
                "phone",
            )
            .expect("p1"));
        assert!(db
            .append_workout_route_point(
                "dr42",
                "private",
                &session_id,
                RoutePoint {
                    ts_ms: 1_020_000,
                    lat: 22.5736,
                    lon: 88.3639,
                    ele_m: Some(14.0),
                    hr_bpm: Some(148.0),
                    speed_mps: Some(3.2),
                },
                "phone",
            )
            .expect("p2"));

        let snap = db
            .get_fitness_snapshot("private", "2026-12-13", 7)
            .expect("snap");
        assert_eq!(snap.today.steps, 250);
        assert_eq!(snap.workouts.len(), 1);
        assert_eq!(snap.workouts[0].points.len(), 2);
        assert!(snap.workouts[0].payload.distance_m > 100.0);
    }
}
