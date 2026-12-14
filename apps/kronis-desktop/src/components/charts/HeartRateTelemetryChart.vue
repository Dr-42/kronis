<template>
  <div class="hrt-shell">
    <div class="hrt-head">
      <div class="hrt-tabs">
        <button
          type="button"
          class="hrt-tab"
          :class="{ active: mode === 'timeline' }"
          @click="setMode('timeline')"
        >
          HR Timeline
        </button>
        <button
          type="button"
          class="hrt-tab"
          :class="{ active: mode === 'circadian' }"
          @click="setMode('circadian')"
        >
          24h Circadian
        </button>
      </div>
      <div class="hrt-summary-chips mono" v-if="telemetry.summary.hr_samples_total > 0">
        <span v-if="telemetry.summary.resting_hr_p10">Rest P10: {{ Math.round(telemetry.summary.resting_hr_p10) }}</span>
        <span v-if="telemetry.summary.mean_hr_bpm">Mean: {{ Math.round(telemetry.summary.mean_hr_bpm) }}</span>
        <span v-if="telemetry.summary.max_hr_bpm">Peak: {{ Math.round(telemetry.summary.max_hr_bpm) }}</span>
        <span>{{ telemetry.summary.hr_samples_total }} HR pts</span>
      </div>
    </div>

    <div class="hrt-canvas-wrap">
      <canvas ref="canvas"></canvas>
      <div v-if="isEmptyForMode" class="hrt-empty">
        No continuous telemetry samples in this range yet.
      </div>
    </div>

    <div v-if="totalZoneCount > 0" class="zone-strip">
      <div class="zone-bar" title="Heart Rate Zones Distribution">
        <div
          v-for="z in telemetry.hr_zones"
          :key="'bar-' + z.key"
          class="zone-seg"
          :style="{ width: (z.percentage * 100).toFixed(1) + '%', background: z.color }"
          :title="`${z.label} (${z.range}): ${(z.percentage * 100).toFixed(1)}%`"
        ></div>
      </div>
      <div class="zone-legend">
        <div v-for="z in telemetry.hr_zones" :key="'leg-' + z.key" class="zone-item mono">
          <span class="zone-dot" :style="{ background: z.color }"></span>
          <span class="zone-name">{{ z.label }}</span>
          <span class="zone-pct">{{ (z.percentage * 100).toFixed(0) }}%</span>
        </div>
      </div>
    </div>
  </div>
</template>

<script lang="ts">
import { defineComponent, PropType } from 'vue';
import { Chart, ChartConfiguration, registerables } from 'chart.js';
import { HealthTelemetrySeriesDto } from '../../types';

Chart.register(...registerables);

type PhysioMode = 'timeline' | 'circadian';

export default defineComponent({
  name: 'HeartRateTelemetryChart',
  props: {
    telemetry: {
      type: Object as PropType<HealthTelemetrySeriesDto>,
      required: true,
    },
  },
  data() {
    return {
      mode: 'timeline' as PhysioMode,
      chart: null as Chart | null,
      themeObserver: null as MutationObserver | null,
    };
  },
  computed: {
    totalZoneCount(): number {
      return this.telemetry.hr_zones.reduce((acc, z) => acc + z.count, 0);
    },
    isEmptyForMode(): boolean {
      if (this.mode === 'timeline') {
        return this.telemetry.hr_series.length === 0;
      }
      return this.telemetry.hourly_circadian.every(
        (h) => h.avg_hr_bpm === null && h.steps_est === 0 && h.motion_intensity === 0,
      );
    },
  },
  watch: {
    telemetry: {
      deep: true,
      handler() {
        this.rebuildChart();
      },
    },
  },
  methods: {
    setMode(next: PhysioMode) {
      this.mode = next;
      this.rebuildChart();
    },
    cssVar(name: string, fallback: string): string {
      const val = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
      return val || fallback;
    },
    rebuildChart() {
      this.$nextTick(() => {
        if (this.chart) {
          this.chart.destroy();
          this.chart = null;
        }
        if (this.isEmptyForMode) return;
        const canvas = this.$refs.canvas as HTMLCanvasElement | undefined;
        if (!canvas) return;
        const ctx = canvas.getContext('2d');
        if (!ctx) return;

        const textMuted = this.cssVar('--text-2', '#8a8aa0');
        const gridColor = 'rgba(148, 163, 184, 0.14)';

        let config: ChartConfiguration;

        if (this.mode === 'timeline') {
          const pts = this.telemetry.hr_series;
          const labels = pts.map((p) => p.label);
          const mins = pts.map((p) => p.min_bpm);
          const maxs = pts.map((p) => p.max_bpm);
          const avgs = pts.map((p) => p.avg_bpm);
          const singleOrSparse = pts.length <= 3;

          const grad = ctx.createLinearGradient(0, 0, 0, 230);
          grad.addColorStop(0, 'rgba(251, 113, 133, 0.34)');
          grad.addColorStop(1, 'rgba(251, 113, 133, 0.02)');

          config = {
            type: 'line',
            data: {
              labels,
              datasets: [
                {
                  label: 'Min BPM',
                  data: mins,
                  borderColor: 'rgba(56, 189, 248, 0.45)',
                  borderWidth: 1,
                  borderDash: [3, 3],
                  pointRadius: singleOrSparse ? 3 : 0,
                  tension: 0.32,
                  fill: false,
                },
                {
                  label: 'Max BPM',
                  data: maxs,
                  borderColor: 'rgba(244, 63, 94, 0.48)',
                  backgroundColor: grad,
                  borderWidth: 1,
                  pointRadius: singleOrSparse ? 3 : 0,
                  tension: 0.32,
                  fill: pts.length > 1 ? 0 : false,
                },
                {
                  label: 'Mean HR',
                  data: avgs,
                  borderColor: '#fb7185',
                  backgroundColor: '#fb7185',
                  borderWidth: 2.5,
                  pointRadius: singleOrSparse ? 5 : pts.length > 48 ? 1.5 : 3,
                  pointHoverRadius: 6,
                  tension: 0.32,
                  fill: false,
                },
              ],
            },
          options: {
            responsive: true,
            maintainAspectRatio: false,
            animation: false,
            interaction: { mode: 'index', intersect: false },
            plugins: {
              legend: {
                position: 'bottom',
                labels: {
                  color: textMuted,
                  usePointStyle: true,
                  boxWidth: 8,
                  font: { family: 'Azeret Mono, monospace', size: 10 },
                },
              },
            },
            scales: {
              x: {
                ticks: {
                  color: textMuted,
                  maxTicksLimit: 9,
                  font: { family: 'Azeret Mono, monospace', size: 10 },
                },
                grid: { color: gridColor },
              },
              y: {
                suggestedMin: 45,
                suggestedMax: 155,
                title: {
                  display: true,
                  text: 'bpm',
                  color: '#fb7185',
                  font: { family: 'Azeret Mono, monospace', size: 10 },
                },
                ticks: { color: textMuted, font: { family: 'Azeret Mono, monospace', size: 10 } },
                grid: { color: gridColor },
              },
            },
          },
        };
      } else {
        const hrs = this.telemetry.hourly_circadian;
        const labels = hrs.map((h) => h.label);
        const steps = hrs.map((h) => h.steps_est);
        const avgHr = hrs.map((h) => h.avg_hr_bpm);
        const motion = hrs.map((h) => Number((h.motion_intensity * 10).toFixed(1)));

        config = {
          type: 'bar',
          data: {
            labels,
            datasets: [
              {
                type: 'bar',
                label: 'Steps',
                data: steps,
                yAxisID: 'ySteps',
                backgroundColor: 'rgba(34, 197, 94, 0.55)',
                borderColor: '#22c55e',
                borderWidth: 1,
                borderRadius: 4,
                order: 3,
              },
              {
                type: 'line',
                label: 'Mean HR (bpm)',
                data: avgHr,
                yAxisID: 'yHr',
                borderColor: '#fb7185',
                backgroundColor: '#fb7185',
                borderWidth: 2.2,
                tension: 0.35,
                pointRadius: 2.5,
                spanGaps: true,
                order: 1,
              },
              {
                type: 'line',
                label: 'Wrist Motion ×10',
                data: motion,
                yAxisID: 'yHr',
                borderColor: '#38bdf8',
                borderDash: [4, 3],
                borderWidth: 1.6,
                tension: 0.35,
                pointRadius: 0,
                order: 2,
              },
            ],
          },
          options: {
            responsive: true,
            maintainAspectRatio: false,
            animation: false,
            interaction: { mode: 'index', intersect: false },
            plugins: {
              legend: {
                position: 'bottom',
                labels: {
                  color: textMuted,
                  usePointStyle: true,
                  boxWidth: 8,
                  font: { family: 'Azeret Mono, monospace', size: 10 },
                },
              },
            },
            scales: {
              x: {
                ticks: {
                  color: textMuted,
                  maxTicksLimit: 12,
                  font: { family: 'Azeret Mono, monospace', size: 10 },
                },
                grid: { color: gridColor },
              },
              ySteps: {
                type: 'linear',
                position: 'left',
                beginAtZero: true,
                title: {
                  display: true,
                  text: 'Steps',
                  color: '#22c55e',
                  font: { family: 'Azeret Mono, monospace', size: 10 },
                },
                ticks: { color: textMuted, font: { family: 'Azeret Mono, monospace', size: 10 } },
                grid: { color: gridColor },
              },
              yHr: {
                type: 'linear',
                position: 'right',
                beginAtZero: false,
                title: {
                  display: true,
                  text: 'bpm / motion',
                  color: '#fb7185',
                  font: { family: 'Azeret Mono, monospace', size: 10 },
                },
                ticks: { color: textMuted, font: { family: 'Azeret Mono, monospace', size: 10 } },
                grid: { drawOnChartArea: false },
              },
            },
          },
        };
        }

        this.chart = new Chart(ctx, config);
      });
    },
  },
  mounted() {
    this.rebuildChart();
    this.themeObserver = new MutationObserver(() => this.rebuildChart());
    this.themeObserver.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-theme'],
    });
  },
  beforeUnmount() {
    if (this.themeObserver) {
      this.themeObserver.disconnect();
      this.themeObserver = null;
    }
    if (this.chart) {
      this.chart.destroy();
      this.chart = null;
    }
  },
});
</script>

<style scoped>
.hrt-shell {
  display: flex;
  flex-direction: column;
  gap: 0.65rem;
}

.hrt-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  flex-wrap: wrap;
  gap: 0.5rem;
}

.hrt-tabs {
  display: flex;
  gap: 0.35rem;
}

.hrt-tab {
  background: var(--surface-2);
  border: 1px solid var(--border);
  border-radius: 6px;
  color: var(--text-2);
  font-family: 'Azeret Mono', monospace;
  font-size: 10px;
  padding: 0.25rem 0.55rem;
  cursor: pointer;
}

.hrt-tab.active {
  border-color: var(--accent);
  color: var(--accent-text);
  background: var(--accent-dim);
}

.hrt-summary-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 0.55rem;
  font-size: 10px;
  color: var(--text-2);
}

.hrt-canvas-wrap {
  position: relative;
  width: 100%;
  height: 235px;
}

.hrt-empty {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--text-2);
  font-size: 12px;
}

.zone-strip {
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
}

.zone-bar {
  display: flex;
  width: 100%;
  height: 8px;
  border-radius: 999px;
  overflow: hidden;
  background: var(--surface-2);
}

.zone-seg {
  height: 100%;
  min-width: 2px;
}

.zone-legend {
  display: flex;
  flex-wrap: wrap;
  gap: 0.65rem;
}

.zone-item {
  display: inline-flex;
  align-items: center;
  gap: 0.3rem;
  font-size: 10px;
}

.zone-dot {
  width: 7px;
  height: 7px;
  border-radius: 999px;
}

.zone-name {
  color: var(--text-2);
}

.zone-pct {
  color: var(--text);
  font-weight: 600;
}
</style>
