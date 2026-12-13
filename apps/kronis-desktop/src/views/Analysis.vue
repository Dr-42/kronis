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
  </div>
</template>

<script lang="ts">
import { defineComponent } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import PieChart from '../components/charts/PieChart.vue';
import TrendChart from '../components/charts/TrendChart.vue';
import ErrorDisplay from '../components/subviews/ErrorDisplay.vue';
import {
  ActivityTypeDto,
  AnalysisSummary,
  HomeStateDto,
  activityColor,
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
    ErrorDisplay,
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
        const [summary, home] = await Promise.all([
          invoke<AnalysisSummary>('get_analysis', {
            startMs: this.startMs,
            endMs: this.endMs,
          }),
          invoke<HomeStateDto>('get_home_state', {
            windowStartMs: this.startMs,
            windowEndMs: this.endMs,
          }),
        ]);
        this.summary = summary;
        this.activityTypes = home.activity_types;
      } catch (e) {
        this.errorText = formatError(e);
      }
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
  padding: 1.35rem 1.5rem 2rem;
  max-width: 1200px;
  margin: 0 auto;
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
</style>
