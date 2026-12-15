<template>
  <div class="analysis-view">
    <error-display v-if="errorText" :errorText="errorText" @dismiss="errorText = ''" />

    <div class="panel-header">
      <div>
        <h1 class="panel-title">Analysis</h1>
        <div class="header-meta">
          Continuous time distribution &amp; UTC day trends
        </div>
      </div>

      <div class="presets">
        <button type="button" class="btn btn-sm" @click="applyPreset('24h')">Last 24h</button>
        <button type="button" class="btn btn-sm" @click="applyPreset('7d')">Last 7d</button>
        <button type="button" class="btn btn-sm" @click="applyPreset('30d')">Last 30d</button>
      </div>
    </div>

    <div class="card range-bar">
      <div class="range-field">
        <label for="an-start">Range Start</label>
        <input id="an-start" type="datetime-local" step="60" v-model="startLocal" />
      </div>
      <div class="range-field">
        <label for="an-end">Range End</label>
        <input id="an-end" type="datetime-local" step="60" v-model="endLocal" />
      </div>
      <label class="health-toggle">
        <input type="checkbox" v-model="includeHealth" @change="onToggleHealth" />
        <span>Include Health &amp; Fitness</span>
      </label>
      <button type="button" class="btn btn-primary" :disabled="!isValidRange" @click="fetchAnalysis">
        Compute Analysis
      </button>
    </div>

    <p v-if="!isValidRange" class="range-error">Start timestamp must precede end timestamp.</p>

    <div v-if="summary" class="analysis-grid">
      <div class="card summary-card">
        <div class="summary-top">
          <div>
            <div class="section-label">Total Tracked</div>
            <div class="total-duration">{{ formatTotal(summary.total_ms) }}</div>
          </div>
          <span class="badge">{{ summary.breakdown.length }} activities</span>
        </div>

        <pie-chart
          v-if="summary.breakdown.length > 0"
          :breakdown="summary.breakdown"
          :activityTypes="activityTypes"
        />
        <div v-else class="empty-msg">No tracked intervals in this range.</div>

        <div class="breakdown-list" v-if="summary.breakdown.length > 0">
          <div v-for="row in summary.breakdown" :key="row.activity_type" class="bd-row">
            <span class="bd-name">
              <span class="bd-dot" :style="{ background: colorFor(row.activity_type) }"></span>
              <activity-icon :name="iconFor(row.activity_type)" :iconPath="iconPathFor(row.activity_type)" :size="13" :style="{ color: colorFor(row.activity_type) }" />
              {{ labelFor(row.activity_type) }}
            </span>
            <span class="mono bd-val">
              {{ formatTotal(row.duration_ms) }} · {{ (row.percentage * 100).toFixed(1) }}%
            </span>
          </div>
        </div>
      </div>

      <div class="card trend-card">
        <div class="trend-head">
          <div class="section-label" style="margin: 0">Daily Trends</div>
          <button
            v-if="selectedTypes.length > 0"
            type="button"
            class="btn btn-sm"
            @click="selectedTypes = []"
          >
            Show All
          </button>
        </div>

        <div class="type-chips" v-if="summary.breakdown.length > 0">
          <button
            v-for="row in summary.breakdown"
            :key="'chip-' + row.activity_type"
            type="button"
            class="chip-btn"
            :class="{ active: selectedTypes.includes(row.activity_type) }"
            :style="{ borderColor: colorFor(row.activity_type) }"
            @click="toggleTypeFilter(row.activity_type)"
          >
            {{ labelFor(row.activity_type) }}
          </button>
        </div>

        <trend-chart
          v-if="summary.daily_trends.length > 0"
          :dailyTrends="summary.daily_trends"
          :activityTypes="activityTypes"
          :selectedTypes="selectedTypes"
        />
        <div v-else class="empty-msg">No daily trend buckets in this range.</div>
      </div>
    </div>

    <div v-if="summary && includeHealth" class="health-section">
      <div class="card health-kpi-card">
        <div class="trend-head">
          <div>
            <div class="section-label" style="margin: 0">Health &amp; Fitness Summary</div>
            <div class="health-subnote">Aggregated read-only view across range · raw fitness log untouched</div>
          </div>
          <span class="badge">{{ filteredDailyHealth.length }}d · {{ filteredWorkouts.length }} workouts</span>
        </div>

        <div class="health-kpi-grid">
          <div class="hk-tile">
            <div class="hk-label">Steps</div>
            <div class="hk-val mono">{{ healthTotals.steps.toLocaleString() }}</div>
          </div>
          <div class="hk-tile">
            <div class="hk-label">Active Energy</div>
            <div class="hk-val mono">{{ Math.round(healthTotals.activeKcal).toLocaleString() }} kcal</div>
          </div>
          <div class="hk-tile">
            <div class="hk-label">Distance</div>
            <div class="hk-val mono">{{ (healthTotals.distanceM / 1000).toFixed(2) }} km</div>
          </div>
          <div class="hk-tile">
            <div class="hk-label">Active Mins</div>
            <div class="hk-val mono">{{ Math.round(healthTotals.activeMinutes) }} min</div>
          </div>
          <div class="hk-tile">
            <div class="hk-label">Rest P10 / Mean / Peak HR</div>
            <div class="hk-val mono">
              {{
                healthTelemetry?.summary.resting_hr_p10
                  ? Math.round(healthTelemetry.summary.resting_hr_p10)
                  : healthTelemetry?.summary.min_hr_bpm
                    ? Math.round(healthTelemetry.summary.min_hr_bpm)
                    : '—'
              }} /
              {{ healthTotals.avgHr !== null ? Math.round(healthTotals.avgHr) : (healthTelemetry?.summary.mean_hr_bpm ? Math.round(healthTelemetry.summary.mean_hr_bpm) : '—') }} /
              {{ healthTotals.maxHr !== null ? Math.round(healthTotals.maxHr) : (healthTelemetry?.summary.max_hr_bpm ? Math.round(healthTelemetry.summary.max_hr_bpm) : '—') }} bpm
            </div>
          </div>
          <div class="hk-tile">
            <div class="hk-label">Watch On-Body</div>
            <div class="hk-val mono">
              {{ healthTelemetry?.summary.worn_pct !== null && healthTelemetry?.summary.worn_pct !== undefined ? healthTelemetry.summary.worn_pct + '%' : '—' }}
            </div>
          </div>
          <div class="hk-tile">
            <div class="hk-label">Workouts</div>
            <div class="hk-val mono">
              {{ filteredWorkouts.length }} ({{ formatTotal(healthTotals.workoutDurationMs) }})
            </div>
          </div>
        </div>
      </div>

      <div class="analysis-grid">
        <div class="card">
          <div class="trend-head">
            <div class="section-label" style="margin: 0">Daily Health Multi-Metric</div>
            <span class="badge">{{ filteredDailyHealth.length }} days</span>
          </div>
          <health-trend-chart
            v-if="filteredDailyHealth.length > 0"
            :dailySummaries="filteredDailyHealth"
          />
          <div v-else class="empty-msg">No daily health summaries in this range.</div>
        </div>

        <div class="card">
          <div class="trend-head">
            <div class="section-label" style="margin: 0">Heart Rate, Zones &amp; Circadian</div>
            <span class="badge" v-if="healthTelemetry">{{ healthTelemetry.summary.hr_samples_total }} HR pts</span>
          </div>
          <heart-rate-telemetry-chart
            v-if="healthTelemetry"
            :telemetry="healthTelemetry"
          />
          <div v-else class="empty-msg">No continuous HR samples in this range.</div>
        </div>
      </div>

      <div class="analysis-grid">
        <div class="card">
          <div class="trend-head">
            <div class="section-label" style="margin: 0">Physiology by Activity</div>
            <span class="badge" v-if="healthTelemetry">{{ healthTelemetry.activity_physiology.length }} activities</span>
          </div>
          <div v-if="healthTelemetry && healthTelemetry.activity_physiology.length > 0" class="breakdown-list">
            <div v-for="ap in healthTelemetry.activity_physiology" :key="'ap-' + ap.activity_type" class="bd-row">
              <span class="bd-name">
                <span class="bd-dot" :style="{ background: colorFor(ap.activity_type) }"></span>
                <activity-icon :name="iconFor(ap.activity_type)" :iconPath="iconPathFor(ap.activity_type)" :size="13" :style="{ color: colorFor(ap.activity_type) }" />
                {{ labelFor(ap.activity_type) }}
              </span>
              <span class="mono bd-val">
                {{ formatTotal(ap.duration_ms) }} ·
                {{ ap.avg_hr_bpm ? Math.round(ap.avg_hr_bpm) + ' bpm' : '—' }}
                {{ ap.steps_est > 0 ? '· ' + ap.steps_est + ' st' : '' }}
              </span>
            </div>
          </div>
          <div v-else class="empty-msg">No physiological activity correlation in this range.</div>
        </div>

        <div class="card">
          <div class="trend-head">
            <div class="section-label" style="margin: 0">Workouts in Range</div>
            <span class="badge">{{ filteredWorkouts.length }} sessions</span>
          </div>
          <div v-if="filteredWorkouts.length > 0" class="workout-list">
            <div v-for="w in filteredWorkouts" :key="w.session_id" class="wk-row">
              <div class="wk-main">
                <span class="wk-title">{{ w.payload.title || w.payload.activity_type }}</span>
                <span class="mono wk-meta">
                  {{ formatWorkoutTime(w.payload.start_ms) }} ·
                  {{ formatTotal((w.payload.end_ms ?? endMs) - w.payload.start_ms) }}
                </span>
              </div>
              <div class="mono wk-stats">
                <span>{{ (w.payload.distance_m / 1000).toFixed(2) }} km</span>
                <span>{{ Math.round(w.payload.calories_kcal) }} kcal</span>
                <span v-if="w.payload.avg_hr_bpm !== null">{{ Math.round(w.payload.avg_hr_bpm) }} bpm</span>
                <span class="gps-tag">{{ w.payload.static_zone_suppressed || w.payload.gps_source }}</span>
              </div>
            </div>
          </div>
          <div v-else class="empty-msg">No recorded workout sessions in this range.</div>
        </div>
      </div>
    </div>
  </div>
</template>

<script lang="ts">
import { defineComponent } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import PieChart from '../components/charts/PieChart.vue';
import TrendChart from '../components/charts/TrendChart.vue';
import HealthTrendChart from '../components/charts/HealthTrendChart.vue';
import HeartRateTelemetryChart from '../components/charts/HeartRateTelemetryChart.vue';
import ErrorDisplay from '../components/subviews/ErrorDisplay.vue';
import ActivityIcon from '../components/common/ActivityIcon.vue';
import {
  ActivityTypeDto,
  AnalysisSummary,
  DailyHealthSummaryPayload,
  FitnessSnapshotDto,
  HealthTelemetrySeriesDto,
  HomeStateDto,
  WorkoutWithRouteDto,
  activityColor,
  activityIcon,
  activityIconPath,
  activityLabel,
  formatDurationMs,
  formatError,
  toDatetimeLocalValue,
} from '../types';

export default defineComponent({
  name: 'Analysis',
  components: {
    PieChart,
    TrendChart,
    HealthTrendChart,
    HeartRateTelemetryChart,
    ErrorDisplay,
    ActivityIcon,
  },
  data() {
    const now = Date.now();
    const weekAgo = now - 7 * 24 * 60 * 60 * 1000;
    return {
      startLocal: toDatetimeLocalValue(weekAgo).slice(0, 16),
      endLocal: toDatetimeLocalValue(now).slice(0, 16),
      summary: null as AnalysisSummary | null,
      activityTypes: [] as ActivityTypeDto[],
      selectedTypes: [] as string[],
      includeHealth: true,
      fitnessSnapshot: null as FitnessSnapshotDto | null,
      healthTelemetry: null as HealthTelemetrySeriesDto | null,
      errorText: '',
    };
  },
  computed: {
    startMs(): number {
      return new Date(this.startLocal).getTime();
    },
    endMs(): number {
      return new Date(this.endLocal).getTime();
    },
    isValidRange(): boolean {
      return !Number.isNaN(this.startMs) && !Number.isNaN(this.endMs) && this.endMs > this.startMs;
    },
    startDayStr(): string {
      return toDatetimeLocalValue(this.startMs).slice(0, 10);
    },
    endDayStr(): string {
      return toDatetimeLocalValue(this.endMs).slice(0, 10);
    },
    filteredDailyHealth(): DailyHealthSummaryPayload[] {
      if (!this.fitnessSnapshot || !this.includeHealth) return [];
      const byDate = new Map<string, DailyHealthSummaryPayload>();
      for (const item of this.fitnessSnapshot.daily_history) {
        byDate.set(item.date, item);
      }
      if (this.fitnessSnapshot.today?.date) {
        byDate.set(this.fitnessSnapshot.today.date, this.fitnessSnapshot.today);
      }
      return Array.from(byDate.values())
        .filter((d) => d.date >= this.startDayStr && d.date <= this.endDayStr)
        .sort((a, b) => a.date.localeCompare(b.date));
    },
    filteredWorkouts(): WorkoutWithRouteDto[] {
      if (!this.fitnessSnapshot || !this.includeHealth) return [];
      return this.fitnessSnapshot.workouts
        .filter((w) => {
          const wEnd = w.payload.end_ms ?? this.endMs;
          return wEnd >= this.startMs && w.payload.start_ms <= this.endMs;
        })
        .sort((a, b) => b.payload.start_ms - a.payload.start_ms);
    },
    healthTotals() {
      let steps = 0;
      let activeKcal = 0;
      let distanceM = 0;
      let activeMinutes = 0;
      let hrWeightedSum = 0;
      let hrWeightTotal = 0;
      let hrSimpleSum = 0;
      let hrSimpleCount = 0;
      let maxHr: number | null = null;

      for (const d of this.filteredDailyHealth) {
        steps += d.steps;
        activeKcal += d.active_kcal;
        distanceM += d.distance_m;
        activeMinutes += d.active_minutes;
        if (d.avg_hr_bpm !== null && d.avg_hr_bpm > 0) {
          if (d.hr_sample_count > 0) {
            hrWeightedSum += d.avg_hr_bpm * d.hr_sample_count;
            hrWeightTotal += d.hr_sample_count;
          } else {
            hrSimpleSum += d.avg_hr_bpm;
            hrSimpleCount += 1;
          }
        }
        if (d.max_hr_bpm !== null && (maxHr === null || d.max_hr_bpm > maxHr)) {
          maxHr = d.max_hr_bpm;
        }
      }

      let workoutDurationMs = 0;
      for (const w of this.filteredWorkouts) {
        const wEnd = w.payload.end_ms ?? this.endMs;
        workoutDurationMs += Math.max(0, wEnd - w.payload.start_ms);
        if (w.payload.max_hr_bpm !== null && (maxHr === null || w.payload.max_hr_bpm > maxHr)) {
          maxHr = w.payload.max_hr_bpm;
        }
      }

      const avgHr =
        hrWeightTotal > 0
          ? hrWeightedSum / hrWeightTotal
          : hrSimpleCount > 0
            ? hrSimpleSum / hrSimpleCount
            : null;

      return {
        steps,
        activeKcal,
        distanceM,
        activeMinutes,
        avgHr,
        maxHr,
        workoutDurationMs,
      };
    },
  },
  methods: {
    async applyPreset(preset: '24h' | '7d' | '30d') {
      const now = Date.now();
      const hours = preset === '24h' ? 24 : preset === '7d' ? 24 * 7 : 24 * 30;
      const start = now - hours * 60 * 60 * 1000;
      this.startLocal = toDatetimeLocalValue(start).slice(0, 16);
      this.endLocal = toDatetimeLocalValue(now).slice(0, 16);
      await this.fetchAnalysis();
    },
    async fetchAnalysis() {
      if (!this.isValidRange) return;
      this.errorText = '';
      try {
        const lookbackDays = Math.max(
          2,
          Math.min(365, Math.ceil((Date.now() - this.startMs) / 86_400_000) + 2)
        );
        const [summary, home, fitness, telemetry] = await Promise.all([
          invoke<AnalysisSummary>('get_analysis', {
            startMs: this.startMs,
            endMs: this.endMs,
          }),
          invoke<HomeStateDto>('get_home_state', {
            windowStartMs: this.startMs,
            windowEndMs: this.endMs,
          }),
          this.includeHealth
            ? invoke<FitnessSnapshotDto>('get_fitness_snapshot', { days: lookbackDays })
            : Promise.resolve(this.fitnessSnapshot),
          this.includeHealth
            ? invoke<HealthTelemetrySeriesDto>('get_health_telemetry_series', {
                startMs: this.startMs,
                endMs: this.endMs,
              })
            : Promise.resolve(this.healthTelemetry),
        ]);
        this.summary = summary;
        this.activityTypes = home.activity_types;
        if (this.includeHealth) {
          this.fitnessSnapshot = fitness;
          this.healthTelemetry = telemetry;
        }
      } catch (e) {
        this.errorText = formatError(e);
      }
    },
    async onToggleHealth() {
      if (this.includeHealth && (!this.fitnessSnapshot || !this.healthTelemetry) && this.isValidRange) {
        await this.fetchAnalysis();
      }
    },
    formatWorkoutTime(ms: number): string {
      const d = new Date(ms);
      return d.toLocaleString(undefined, {
        month: 'short',
        day: 'numeric',
        hour: '2-digit',
        minute: '2-digit',
        hour12: false,
      });
    },
    toggleTypeFilter(act: string) {
      if (this.selectedTypes.includes(act)) {
        this.selectedTypes = this.selectedTypes.filter((t) => t !== act);
      } else {
        this.selectedTypes = [...this.selectedTypes, act];
      }
    },
    colorFor(name: string): string {
      return activityColor(this.activityTypes, name);
    },
    iconFor(name: string): string {
      return activityIcon(this.activityTypes, name);
    },
    iconPathFor(name: string): string {
      return activityIconPath(this.activityTypes, name) || '';
    },
    labelFor(name: string): string {
      return activityLabel(this.activityTypes, name);
    },
    formatTotal(ms: number): string {
      return formatDurationMs(ms);
    },
  },
  async mounted() {
    await this.fetchAnalysis();
  },
});
</script>

<style scoped>
.analysis-view {
  padding: clamp(0.85rem, 2.2vw, 1.45rem);
  padding-bottom: 2rem;
  width: 100%;
  display: flex;
  flex-direction: column;
  gap: 1rem;
}

.presets {
  display: flex;
  gap: 0.4rem;
}

.btn-sm {
  padding: 0.35rem 0.65rem;
  font-size: 11px;
}

.range-bar {
  display: flex;
  align-items: flex-end;
  flex-wrap: wrap;
  gap: 0.85rem;
}

.range-field {
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
  flex: 1;
  min-width: 200px;
}

.range-field label {
  font-size: 10px;
  text-transform: uppercase;
  letter-spacing: 0.1em;
  color: var(--text-2);
}

.range-error {
  font-size: 11px;
  color: var(--red);
}

.analysis-grid {
  display: grid;
  grid-template-columns: minmax(290px, 1fr) minmax(320px, 1.3fr);
  gap: 1rem;
  align-items: start;
}

.summary-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 0.75rem;
}

.total-duration {
  font-size: 1.4rem;
  font-weight: 600;
  color: var(--text);
}

.breakdown-list {
  margin-top: 1rem;
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
  max-height: 220px;
  overflow-y: auto;
}

.bd-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 11px;
  padding: 0.3rem 0.4rem;
  border-bottom: 1px solid var(--border);
}

.bd-name {
  display: flex;
  align-items: center;
  gap: 0.45rem;
}

.bd-dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
}

.bd-val {
  color: var(--text-2);
}

.trend-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 0.65rem;
}

.type-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 0.35rem;
  margin-bottom: 0.75rem;
}

.chip-btn {
  padding: 2px 8px;
  font-size: 10px;
  font-family: "Azeret Mono", monospace;
  background: var(--surface-2);
  color: var(--text-2);
  border: 1px solid var(--border-2);
  border-radius: 999px;
  cursor: pointer;
}

.chip-btn.active {
  background: var(--accent-dim);
  color: var(--accent-text);
}

.empty-msg {
  padding: 2rem 0;
  text-align: center;
  font-size: 11px;
  color: var(--text-3);
  font-style: italic;
}

@media (max-width: 900px) {
  .analysis-grid {
    grid-template-columns: 1fr;
  }
}

.health-toggle {
  display: inline-flex;
  align-items: center;
  gap: 0.45rem;
  font-size: 11px;
  color: var(--text-2);
  cursor: pointer;
  padding: 0.42rem 0.65rem;
  background: var(--surface-2);
  border: 1px solid var(--border);
  border-radius: 6px;
  user-select: none;
}

.health-section {
  display: flex;
  flex-direction: column;
  gap: 1rem;
}

.health-subnote {
  font-size: 10px;
  color: var(--text-3);
  margin-top: 2px;
}

.health-kpi-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
  gap: 0.65rem;
}

.hk-tile {
  background: var(--surface-2);
  border: 1px solid var(--border);
  border-radius: 6px;
  padding: 0.55rem 0.7rem;
}

.hk-label {
  font-size: 10px;
  text-transform: uppercase;
  letter-spacing: 0.08em;
  color: var(--text-3);
  margin-bottom: 0.25rem;
}

.hk-val {
  font-size: 0.98rem;
  font-weight: 600;
  color: var(--text);
}

.workout-list {
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
  max-height: 260px;
  overflow-y: auto;
}

.wk-row {
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
  padding: 0.5rem 0.6rem;
  background: var(--surface-2);
  border: 1px solid var(--border);
  border-radius: 6px;
}

.wk-main {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
}

.wk-title {
  font-size: 12px;
  font-weight: 600;
  color: var(--text);
}

.wk-meta {
  font-size: 10px;
  color: var(--text-3);
}

.wk-stats {
  display: flex;
  flex-wrap: wrap;
  gap: 0.65rem;
  font-size: 11px;
  color: var(--text-2);
}

.gps-tag {
  margin-left: auto;
  color: var(--accent-text);
  font-size: 10px;
}
</style>
