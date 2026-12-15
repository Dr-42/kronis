<template>
  <div class="fitness-view">
    <error-display v-if="errorText" :errorText="errorText" @dismiss="errorText = ''" />

    <div class="panel-header">
      <div>
        <h1 class="panel-title">Health &amp; Fitness</h1>
        <div class="header-meta">
          CRDT synced steps, calories, HR &amp; smart GPS workouts (Phone preferred · Watch fallback)
        </div>
      </div>

      <div class="header-actions">
        <div class="range-pills">
          <button
            v-for="d in [1, 7, 14]"
            :key="d"
            type="button"
            class="btn btn-sm"
            :class="{ 'btn-primary': rangeDays === d }"
            @click="setRangeDays(d)"
          >
            {{ d === 1 ? '24h' : d + 'd' }}
          </button>
        </div>
        <button type="button" class="btn btn-sm" :disabled="loading" @click="loadAll">
          Refresh
        </button>
      </div>
    </div>

    <div v-if="loading && !snapshot" class="loading-box">Loading health metrics...</div>

    <div v-else-if="snapshot" class="fitness-layout">
      <!-- Today & Telemetry KPI Row -->
      <div class="kpi-grid">
        <div class="card kpi-card">
          <div class="section-label">Today Steps</div>
          <div class="kpi-val">{{ snapshot.today.steps.toLocaleString() }}</div>
          <div class="kpi-sub">{{ formatKm(snapshot.today.distance_m) }} km est.</div>
        </div>
        <div class="card kpi-card">
          <div class="section-label">Active Calories</div>
          <div class="kpi-val">{{ Math.round(snapshot.today.active_kcal) }} kcal</div>
          <div class="kpi-sub">{{ snapshot.today.active_minutes }} active min</div>
        </div>
        <div class="card kpi-card">
          <div class="section-label">Heart Rate</div>
          <div class="kpi-val">
            {{
              telemetry?.summary.mean_hr_bpm
                ? Math.round(telemetry.summary.mean_hr_bpm) + ' bpm'
                : snapshot.today.avg_hr_bpm
                  ? Math.round(snapshot.today.avg_hr_bpm) + ' bpm'
                  : '—'
            }}
          </div>
          <div class="kpi-sub" v-if="telemetry?.summary.resting_hr_p10 || snapshot.today.max_hr_bpm">
            rest {{ telemetry?.summary.resting_hr_p10 ? Math.round(telemetry.summary.resting_hr_p10) : Math.round(snapshot.today.min_hr_bpm || 0) }} · max
            {{ telemetry?.summary.max_hr_bpm ? Math.round(telemetry.summary.max_hr_bpm) : Math.round(snapshot.today.max_hr_bpm || 0) }}
          </div>
          <div class="kpi-sub" v-else>optional wearable HR</div>
        </div>
        <div class="card kpi-card">
          <div class="section-label">Workouts Logged</div>
          <div class="kpi-val">{{ snapshot.workouts.length }}</div>
          <div class="kpi-sub">
            {{ gpsEnabled ? 'GPS smart-gated' : 'GPS disabled' }}
          </div>
        </div>
        <div class="card kpi-card">
          <div class="section-label">Watch On-Body</div>
          <div class="kpi-val">
            {{ telemetry?.summary.worn_pct !== null && telemetry?.summary.worn_pct !== undefined ? telemetry.summary.worn_pct + '%' : '—' }}
          </div>
          <div class="kpi-sub">
            {{ telemetry ? telemetry.summary.telemetry_events_scanned.toLocaleString() + ' probe events' : 'optional wearable probe' }}
          </div>
        </div>
        <div class="card kpi-card">
          <div class="section-label">HR Samples</div>
          <div class="kpi-val">{{ telemetry?.summary.hr_samples_total ?? snapshot.today.hr_sample_count }}</div>
          <div class="kpi-sub" v-if="telemetry?.summary.avg_battery_pct !== null && telemetry?.summary.avg_battery_pct !== undefined">
            avg watch batt {{ Math.round(telemetry.summary.avg_battery_pct) }}%
          </div>
          <div class="kpi-sub" v-else>period: {{ rangeDays === 1 ? 'last 24h' : rangeDays + 'd' }}</div>
        </div>
      </div>

      <!-- Rich Health & Physiology Graphs -->
      <div class="charts-grid">
        <div class="card">
          <div class="card-head">
            <span class="section-label" style="margin: 0">Daily Activity &amp; HR Trends</span>
            <span class="badge">{{ chartDailyHistory.length }} days</span>
          </div>
          <health-trend-chart
            v-if="chartDailyHistory.length > 0"
            :dailySummaries="chartDailyHistory"
          />
          <div v-else class="empty-msg">No daily health summaries recorded yet — pair a Wear OS watch or log a workout block anytime.</div>
        </div>

        <div class="card">
          <div class="card-head">
            <span class="section-label" style="margin: 0">Physiology &amp; Heart Rate Zones</span>
            <span class="badge" v-if="telemetry">{{ telemetry.hr_series.length }} bins</span>
          </div>
          <heart-rate-telemetry-chart v-if="telemetry" :telemetry="telemetry" />
          <div v-else class="empty-msg">Loading physiological telemetry...</div>
        </div>
      </div>

      <!-- Main Split: Workouts & Route Map + Static Safe Zones -->
      <div class="main-split">
        <!-- Left: Workout List + Interactive Route Map -->
        <div class="card workouts-card">
          <div class="card-head">
            <span class="section-label" style="margin: 0">Workouts &amp; Run Map</span>
            <span class="badge" v-if="selectedWorkout">
              {{ selectedWorkout.points.length }} track pts · {{ selectedWorkout.payload.gps_source }}
            </span>
          </div>

          <div v-if="snapshot.workouts.length === 0" class="empty-msg">
            No workout sessions recorded yet. Start a <code>workout</code> block (or run outside) to record a session and route.
          </div>

          <div v-else class="workout-grid">
            <div class="session-list">
              <button
                v-for="w in snapshot.workouts"
                :key="w.session_id"
                type="button"
                class="session-item"
                :class="{ active: selectedSessionId === w.session_id }"
                @click="selectedSessionId = w.session_id"
              >
                <div class="session-top">
                  <strong>{{ w.payload.title }}</strong>
                  <span class="badge">{{ w.payload.end_ms ? formatDur(w.payload.end_ms - w.payload.start_ms) : 'LIVE' }}</span>
                </div>
                <div class="session-meta">
                  <span>{{ formatDateTime(w.payload.start_ms) }}</span>
                  <span>{{ formatKm(w.payload.distance_m) }} km · {{ Math.round(w.payload.calories_kcal) }} kcal</span>
                </div>
                <div class="session-badges">
                  <span class="badge badge-accent" v-if="w.payload.gps_source === 'phone'">Phone GPS</span>
                  <span class="badge badge-green" v-else-if="w.payload.gps_source === 'watch'">Watch GPS</span>
                  <span class="badge" v-else-if="w.payload.gps_source === 'suppressed_static_zone'">
                    GPS skipped ({{ w.payload.static_zone_suppressed || 'static zone' }})
                  </span>
                </div>
              </button>
            </div>

            <div class="map-panel" v-if="selectedWorkout">
              <div class="map-stats">
                <span>Dist: <strong>{{ formatKm(selectedWorkout.payload.distance_m) }} km</strong></span>
                <span>Pace: <strong>{{ formatPace(selectedWorkout.payload.avg_pace_sec_per_km) }}</strong></span>
                <span>Elev: <strong>+{{ Math.round(selectedWorkout.payload.elevation_gain_m) }} m</strong></span>
                <span v-if="selectedWorkout.payload.avg_hr_bpm">
                  Avg HR: <strong>{{ Math.round(selectedWorkout.payload.avg_hr_bpm) }} bpm</strong>
                </span>
              </div>

              <div v-if="selectedWorkout.points.length >= 2" class="svg-map-wrap">
                <svg viewBox="0 0 320 200" class="route-svg" aria-label="Workout GPS Route">
                  <g class="map-grid">
                    <line v-for="gx in 4" :key="'gx-' + gx" :x1="gx * 64" y1="8" :x2="gx * 64" y2="192" />
                    <line v-for="gy in 3" :key="'gy-' + gy" x1="8" :y1="gy * 50" x2="312" :y2="gy * 50" />
                  </g>
                  <polyline
                    :points="routePolyline"
                    fill="none"
                    stroke="#6c63ff"
                    stroke-width="3.2"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                  />
                  <circle :cx="routeStart.x" :cy="routeStart.y" r="5" fill="#22c55e" stroke="#0d1015" stroke-width="1.5" />
                  <circle :cx="routeEnd.x" :cy="routeEnd.y" r="5" fill="#ef4444" stroke="#0d1015" stroke-width="1.5" />
                </svg>
                <div class="map-legend">
                  <span><i class="dot-green"></i> Start</span>
                  <span><i class="dot-red"></i> Finish</span>
                  <span class="mono">{{ selectedWorkout.points.length }} GPS pts</span>
                </div>
              </div>

              <div v-else class="map-empty">
                <span v-if="selectedWorkout.payload.gps_source === 'suppressed_static_zone'">
                  GPS tracking paused inside static zone <strong>{{ selectedWorkout.payload.static_zone_suppressed || 'Home' }}</strong> to save battery &amp; storage.
                </span>
                <span v-else>
                  No GPS polyline recorded for this session yet ({{ selectedWorkout.payload.steps }} steps tracked).
                </span>
              </div>

              <workout-splits-chart
                :points="selectedWorkout.points"
                :startMs="selectedWorkout.payload.start_ms"
              />
            </div>
          </div>
        </div>

        <!-- Right: Static Safe Zones + 7-Day Health History -->
        <div class="right-stack">
          <div class="card zones-card">
            <div class="card-head">
              <span class="section-label" style="margin: 0">Static Safe-Zones (GPS Off)</span>
              <button type="button" class="btn btn-sm" @click="toggleGpsGlobal">
                {{ gpsEnabled ? 'GPS: Auto' : 'GPS: Off' }}
              </button>
            </div>
            <p class="zone-hint">
              When Phone or Watch is inside a static zone (e.g. Home, Hospital), GPS tracking stays disabled during workouts to save battery.
            </p>

            <div class="zone-pin-row">
              <input v-model="newZoneName" type="text" placeholder="Zone name (e.g. Home)" />
              <input v-model.number="newZoneRadius" type="number" min="25" max="5000" step="25" style="width: 78px" />
              <button type="button" class="btn btn-primary btn-sm" :disabled="busy" @click="pinCurrentLocation">
                Pin Current
              </button>
            </div>

            <details class="manual-zone-box">
              <summary class="mono" style="font-size: 11px; color: var(--text-2); cursor: pointer">
                + Add by coordinates
              </summary>
              <div class="manual-zone-fields">
                <input v-model.number="manualLat" type="number" step="0.0001" placeholder="Lat" />
                <input v-model.number="manualLon" type="number" step="0.0001" placeholder="Lon" />
                <button type="button" class="btn btn-sm" :disabled="busy" @click="addManualZone">Add</button>
              </div>
            </details>

            <div v-if="staticZones.length === 0" class="empty-zone">
              No static zones configured yet. You can also set Location Zone = <code>home</code> in Settings.
            </div>
            <div v-else class="zone-list">
              <div v-for="z in staticZones" :key="z.name" class="zone-item">
                <div>
                  <strong>{{ z.name }}</strong>
                  <div class="mono" style="font-size: 10px; color: var(--text-2)">
                    {{ z.lat.toFixed(4) }}, {{ z.lon.toFixed(4) }} · {{ Math.round(z.radius_m) }}m
                  </div>
                </div>
                <button type="button" class="btn btn-danger btn-sm" @click="removeStaticZone(z.name)">
                  Remove
                </button>
              </div>
            </div>
          </div>

          <div class="card history-card" v-if="telemetry && telemetry.activity_physiology.length > 0">
            <div class="card-head">
              <span class="section-label" style="margin: 0">Physiology by Activity</span>
              <span class="badge">{{ rangeDays === 1 ? '24h' : rangeDays + 'd' }}</span>
            </div>
            <div class="day-rows">
              <div v-for="ap in telemetry.activity_physiology.slice(0, 8)" :key="ap.activity_type" class="day-row">
                <span class="ap-name">
                  <span class="ap-dot" :style="{ background: colorFor(ap.activity_type) }"></span>
                  {{ labelFor(ap.activity_type) }}
                </span>
                <span class="mono">{{ formatDur(ap.duration_ms) }}</span>
                <span class="mono" style="color: #fb7185">
                  {{ ap.avg_hr_bpm ? Math.round(ap.avg_hr_bpm) + ' bpm' : '—' }}
                </span>
                <span class="mono" style="color: var(--text-2)">
                  {{ ap.steps_est > 0 ? ap.steps_est + ' st' : (ap.avg_motion ? 'm ' + ap.avg_motion.toFixed(1) : 'still') }}
                </span>
              </div>
            </div>
          </div>

          <div class="card history-card">
            <div class="section-label">Daily Health Log</div>
            <div v-if="snapshot.daily_history.length === 0" class="empty-msg">No daily health summaries yet.</div>
            <div v-else class="day-rows">
              <div v-for="d in snapshot.daily_history" :key="d.date" class="day-row">
                <span class="mono">{{ d.date }}</span>
                <span>{{ d.steps.toLocaleString() }} st</span>
                <span>{{ Math.round(d.active_kcal) }} kcal</span>
                <span class="mono" style="color: var(--text-2)">
                  {{ d.avg_hr_bpm ? Math.round(d.avg_hr_bpm) + ' bpm' : '—' }}
                </span>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<script lang="ts">
import { defineComponent } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { listen, UnlistenFn } from '@tauri-apps/api/event';
import ErrorDisplay from '../components/subviews/ErrorDisplay.vue';
import HealthTrendChart from '../components/charts/HealthTrendChart.vue';
import HeartRateTelemetryChart from '../components/charts/HeartRateTelemetryChart.vue';
import WorkoutSplitsChart from '../components/charts/WorkoutSplitsChart.vue';
import {
  ActivityTypeDto,
  AppSettingsDto,
  DailyHealthSummaryPayload,
  FitnessSnapshotDto,
  HealthTelemetrySeriesDto,
  HomeStateDto,
  StaticSafeZone,
  WorkoutWithRouteDto,
  activityColor,
  activityLabel,
  formatDurationMs,
  formatError,
} from '../types';

export default defineComponent({
  name: 'Fitness',
  components: {
    ErrorDisplay,
    HealthTrendChart,
    HeartRateTelemetryChart,
    WorkoutSplitsChart,
  },
  data() {
    return {
      snapshot: null as FitnessSnapshotDto | null,
      telemetry: null as HealthTelemetrySeriesDto | null,
      activityTypes: [] as ActivityTypeDto[],
      rangeDays: 7 as number,
      settings: null as AppSettingsDto | null,
      selectedSessionId: '' as string,
      loading: true,
      busy: false,
      errorText: '',
      newZoneName: 'Home',
      newZoneRadius: 150,
      manualLat: 22.5726,
      manualLon: 88.3639,
      unlistenUpdate: null as UnlistenFn | null,
    };
  },
  computed: {
    staticZones(): StaticSafeZone[] {
      return this.settings?.static_zones ?? [];
    },
    gpsEnabled(): boolean {
      return this.settings?.gps_tracking_enabled ?? true;
    },
    chartDailyHistory(): DailyHealthSummaryPayload[] {
      if (!this.snapshot) return [];
      const byDate = new Map<string, DailyHealthSummaryPayload>();
      for (const item of this.snapshot.daily_history) {
        byDate.set(item.date, item);
      }
      if (this.snapshot.today?.date) {
        byDate.set(this.snapshot.today.date, this.snapshot.today);
      }
      return Array.from(byDate.values()).sort((a, b) => a.date.localeCompare(b.date));
    },
    selectedWorkout(): WorkoutWithRouteDto | null {
      if (!this.snapshot || this.snapshot.workouts.length === 0) return null;
      return (
        this.snapshot.workouts.find((w) => w.session_id === this.selectedSessionId) ??
        this.snapshot.workouts[0]
      );
    },
    projectedPoints(): { x: number; y: number }[] {
      const pts = this.selectedWorkout?.points ?? [];
      if (pts.length < 2) return [];
      let minLat = pts[0].lat;
      let maxLat = pts[0].lat;
      let minLon = pts[0].lon;
      let maxLon = pts[0].lon;
      for (const p of pts) {
        if (p.lat < minLat) minLat = p.lat;
        if (p.lat > maxLat) maxLat = p.lat;
        if (p.lon < minLon) minLon = p.lon;
        if (p.lon > maxLon) maxLon = p.lon;
      }
      const dLat = Math.max(0.0002, maxLat - minLat);
      const dLon = Math.max(0.0002, maxLon - minLon);
      const pad = 20;
      const w = 320 - pad * 2;
      const h = 200 - pad * 2;
      const scale = Math.min(w / dLon, h / dLat);
      const xOffset = pad + (w - dLon * scale) / 2;
      const yOffset = pad + (h - dLat * scale) / 2;
      return pts.map((p) => ({
        x: xOffset + (p.lon - minLon) * scale,
        y: 200 - (yOffset + (p.lat - minLat) * scale),
      }));
    },
    routePolyline(): string {
      return this.projectedPoints.map((p) => `${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(' ');
    },
    routeStart(): { x: number; y: number } {
      return this.projectedPoints[0] ?? { x: 0, y: 0 };
    },
    routeEnd(): { x: number; y: number } {
      const arr = this.projectedPoints;
      return arr[arr.length - 1] ?? { x: 0, y: 0 };
    },
  },
  methods: {
    async setRangeDays(days: number) {
      this.rangeDays = days;
      await this.loadAll();
    },
    colorFor(name: string): string {
      return activityColor(this.activityTypes, name);
    },
    labelFor(name: string): string {
      return activityLabel(this.activityTypes, name);
    },
    async loadAll() {
      this.loading = true;
      try {
        const endMs = Date.now();
        const startMs = endMs - this.rangeDays * 24 * 60 * 60 * 1000;
        const [snap, cfg, tel, home] = await Promise.all([
          invoke<FitnessSnapshotDto>('get_fitness_snapshot', { days: Math.max(14, this.rangeDays) }),
          invoke<AppSettingsDto>('get_settings'),
          invoke<HealthTelemetrySeriesDto>('get_health_telemetry_series', { startMs, endMs }),
          invoke<HomeStateDto>('get_home_state', { windowStartMs: startMs, windowEndMs: endMs }),
        ]);
        this.snapshot = snap;
        this.settings = cfg;
        this.telemetry = tel;
        this.activityTypes = home.activity_types;
        if (!this.selectedSessionId && snap.workouts.length > 0) {
          this.selectedSessionId = snap.workouts[0].session_id;
        }
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.loading = false;
      }
    },
    async toggleGpsGlobal() {
      if (!this.settings) return;
      this.busy = true;
      try {
        const next: AppSettingsDto = {
          ...this.settings,
          gps_tracking_enabled: !this.gpsEnabled,
        };
        this.settings = await invoke<AppSettingsDto>('save_settings', { settings: next });
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.busy = false;
      }
    },
    async pinCurrentLocation() {
      this.busy = true;
      this.errorText = '';
      try {
        const zones = await invoke<StaticSafeZone[]>('pin_static_zone_now', {
          name: this.newZoneName.trim() || 'Home',
          radiusM: Number(this.newZoneRadius) || 150,
        });
        if (this.settings) {
          this.settings = { ...this.settings, static_zones: zones };
        }
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.busy = false;
      }
    },
    async addManualZone() {
      if (!this.settings) return;
      this.busy = true;
      try {
        const name = this.newZoneName.trim() || 'Home';
        const existing = (this.settings.static_zones ?? []).filter(
          (z) => z.name.toLowerCase() !== name.toLowerCase(),
        );
        existing.push({
          name,
          lat: Number(this.manualLat),
          lon: Number(this.manualLon),
          radius_m: Number(this.newZoneRadius) || 150,
        });
        const next: AppSettingsDto = { ...this.settings, static_zones: existing };
        this.settings = await invoke<AppSettingsDto>('save_settings', { settings: next });
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.busy = false;
      }
    },
    async removeStaticZone(name: string) {
      if (!this.settings) return;
      this.busy = true;
      try {
        const filtered = (this.settings.static_zones ?? []).filter((z) => z.name !== name);
        const next: AppSettingsDto = { ...this.settings, static_zones: filtered };
        this.settings = await invoke<AppSettingsDto>('save_settings', { settings: next });
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.busy = false;
      }
    },
    formatKm(m: number): string {
      return (Math.max(0, m) / 1000).toFixed(2);
    },
    formatDur(ms: number): string {
      return formatDurationMs(ms);
    },
    formatPace(secPerKm: number | null): string {
      if (!secPerKm || secPerKm <= 0 || !Number.isFinite(secPerKm)) return '—';
      const mins = Math.floor(secPerKm / 60);
      const secs = Math.round(secPerKm % 60);
      return `${mins}:${secs.toString().padStart(2, '0')} /km`;
    },
    formatDateTime(ms: number): string {
      const d = new Date(ms);
      return d.toLocaleString(undefined, {
        month: 'short',
        day: 'numeric',
        hour: '2-digit',
        minute: '2-digit',
      });
    },
  },
  async mounted() {
    await this.loadAll();
    this.unlistenUpdate = await listen('kronis-updated', () => {
      this.loadAll();
    });
  },
  beforeUnmount() {
    if (this.unlistenUpdate) {
      this.unlistenUpdate();
    }
  },
});
</script>

<style scoped>
.fitness-view {
  padding: clamp(0.85rem, 2.2vw, 1.45rem);
  padding-bottom: 2rem;
  width: 100%;
  display: flex;
  flex-direction: column;
  gap: 1rem;
}

.kpi-grid {
  display: grid;
  grid-template-columns: repeat(6, minmax(0, 1fr));
  gap: 0.75rem;
}

.header-actions {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}

.range-pills {
  display: flex;
  gap: 0.25rem;
}

.charts-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0.9rem;
}

.ap-name {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  font-weight: 600;
}

.ap-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
}

.kpi-card {
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
}

.kpi-val {
  font-family: 'Azeret Mono', monospace;
  font-size: 1.35rem;
  font-weight: 700;
  color: var(--text);
}

.kpi-sub {
  font-size: 11px;
  color: var(--text-2);
}

.main-split {
  display: grid;
  grid-template-columns: 1.45fr 1fr;
  gap: 0.9rem;
  align-items: start;
}

.card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 0.65rem;
}

.workout-grid {
  display: grid;
  grid-template-columns: 0.9fr 1.1fr;
  gap: 0.85rem;
}

.session-list {
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
  max-height: 340px;
  overflow-y: auto;
}

.session-item {
  text-align: left;
  background: var(--surface-2);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 0.55rem 0.65rem;
  color: var(--text);
  cursor: pointer;
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
}

.session-item.active {
  border-color: var(--accent);
  background: rgba(108, 99, 255, 0.12);
}

.session-top {
  display: flex;
  justify-content: space-between;
  align-items: center;
  font-size: 13px;
}

.session-meta {
  display: flex;
  justify-content: space-between;
  font-size: 11px;
  color: var(--text-2);
}

.session-badges {
  display: flex;
  gap: 0.35rem;
  flex-wrap: wrap;
}

.map-panel {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

.map-stats {
  display: flex;
  flex-wrap: wrap;
  gap: 0.65rem;
  font-size: 11px;
  color: var(--text-2);
}

.map-stats strong {
  color: var(--text);
}

.svg-map-wrap {
  background: #0d1015;
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 0.5rem;
}

.route-svg {
  width: 100%;
  height: auto;
  display: block;
}

.map-grid line {
  stroke: rgba(255, 255, 255, 0.06);
  stroke-width: 1;
}

.map-legend {
  display: flex;
  gap: 0.9rem;
  font-size: 10px;
  color: var(--text-2);
  margin-top: 0.35rem;
  align-items: center;
}

.dot-green,
.dot-red {
  display: inline-block;
  width: 7px;
  height: 7px;
  border-radius: 50%;
  margin-right: 3px;
}

.dot-green {
  background: #22c55e;
}

.dot-red {
  background: #ef4444;
}

.map-empty {
  background: var(--surface-2);
  border: 1px dashed var(--border);
  border-radius: var(--radius);
  padding: 1rem;
  font-size: 12px;
  color: var(--text-2);
}

.right-stack {
  display: flex;
  flex-direction: column;
  gap: 0.9rem;
}

.zone-hint {
  font-size: 11px;
  color: var(--text-2);
  margin-bottom: 0.65rem;
}

.zone-pin-row {
  display: flex;
  gap: 0.4rem;
  margin-bottom: 0.5rem;
}

.zone-pin-row input[type='text'] {
  flex: 1;
}

.manual-zone-box {
  margin-bottom: 0.65rem;
}

.manual-zone-fields {
  display: flex;
  gap: 0.4rem;
  margin-top: 0.4rem;
}

.manual-zone-fields input {
  width: 105px;
}

.zone-list,
.day-rows {
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
}

.zone-item,
.day-row {
  display: flex;
  justify-content: space-between;
  align-items: center;
  background: var(--surface-2);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 0.45rem 0.6rem;
  font-size: 12px;
}

.empty-zone,
.empty-msg {
  font-size: 12px;
  color: var(--text-2);
}

@media (max-width: 1120px) {
  .kpi-grid {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
  .charts-grid {
    grid-template-columns: 1fr;
  }
}

@media (max-width: 960px) {
  .kpi-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .main-split,
  .workout-grid {
    grid-template-columns: 1fr;
  }
}
</style>
