<template>
  <div class="ht-shell">
    <div class="ht-tabs">
      <button
        type="button"
        class="ht-tab"
        :class="{ active: mode === 'steps_kcal' }"
        @click="setMode('steps_kcal')"
      >
        Steps &amp; Energy
      </button>
      <button
        type="button"
        class="ht-tab"
        :class="{ active: mode === 'dist_mins' }"
        @click="setMode('dist_mins')"
      >
        Distance &amp; Mins
      </button>
      <button
        type="button"
        class="ht-tab"
        :class="{ active: mode === 'hr_range' }"
        @click="setMode('hr_range')"
      >
        Daily HR Band
      </button>
    </div>
    <div class="health-trend-wrap">
      <canvas ref="canvas"></canvas>
    </div>
  </div>
</template>

<script lang="ts">
import { defineComponent, PropType } from 'vue';
import { Chart, ChartConfiguration, registerables } from 'chart.js';
import { DailyHealthSummaryPayload } from '../../types';

Chart.register(...registerables);

type ChartMode = 'steps_kcal' | 'dist_mins' | 'hr_range';

export default defineComponent({
  name: 'HealthTrendChart',
  props: {
    dailySummaries: {
      type: Array as PropType<DailyHealthSummaryPayload[]>,
      required: true,
    },
  },
  data() {
    return {
      mode: 'steps_kcal' as ChartMode,
      chart: null as Chart | null,
      themeObserver: null as MutationObserver | null,
    };
  },
  watch: {
    dailySummaries: {
      deep: true,
      handler() {
        this.rebuildChart();
      },
    },
  },
  methods: {
    setMode(next: ChartMode) {
      this.mode = next;
      this.rebuildChart();
    },
    cssVar(name: string, fallback: string): string {
      const val = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
      return val || fallback;
    },
    rebuildChart() {
      if (this.chart) {
        this.chart.destroy();
        this.chart = null;
      }
      const canvas = this.$refs.canvas as HTMLCanvasElement | undefined;
      if (!canvas) return;
      const ctx = canvas.getContext('2d');
      if (!ctx) return;

      const textMuted = this.cssVar('--text-2', '#8a8aa0');
      const gridColor = 'rgba(148, 163, 184, 0.14)';
      const accent = this.cssVar('--accent', '#6c63ff');

      const sorted = [...this.dailySummaries].sort((a, b) => a.date.localeCompare(b.date));
      const labels = sorted.map((d) => d.date.slice(5));

      let config: ChartConfiguration;

      if (this.mode === 'steps_kcal') {
        const steps = sorted.map((d) => Math.round(d.steps));
        const kcal = sorted.map((d) => Math.round(d.active_kcal));
        const barGrad = ctx.createLinearGradient(0, 0, 0, 240);
        barGrad.addColorStop(0, 'rgba(34, 197, 94, 0.78)');
        barGrad.addColorStop(1, 'rgba(34, 197, 94, 0.12)');

        config = {
          type: 'bar',
          data: {
            labels,
            datasets: [
              {
                type: 'bar',
                label: 'Steps',
                data: steps,
                yAxisID: 'yLeft',
                backgroundColor: barGrad,
                borderColor: '#22c55e',
                borderWidth: 1.5,
                borderRadius: 6,
                maxBarThickness: 36,
                order: 2,
              },
              {
                type: 'line',
                label: 'Active kcal',
                data: kcal,
                yAxisID: 'yRight',
                borderColor: '#f59e0b',
                backgroundColor: 'rgba(245, 158, 11, 0.14)',
                borderWidth: 2.4,
                tension: 0.35,
                pointRadius: 3.5,
                pointHoverRadius: 5.5,
                fill: true,
                order: 1,
              },
            ],
          },
          options: this.commonOptions(textMuted, gridColor, 'Steps', '#22c55e', 'kcal', '#f59e0b'),
        };
      } else if (this.mode === 'dist_mins') {
        const distKm = sorted.map((d) => Number((d.distance_m / 1000).toFixed(2)));
        const mins = sorted.map((d) => Math.round(d.active_minutes));
        const areaGrad = ctx.createLinearGradient(0, 0, 0, 240);
        areaGrad.addColorStop(0, 'rgba(56, 189, 248, 0.38)');
        areaGrad.addColorStop(1, 'rgba(56, 189, 248, 0.02)');

        config = {
          type: 'bar',
          data: {
            labels,
            datasets: [
              {
                type: 'bar',
                label: 'Active min',
                data: mins,
                yAxisID: 'yRight',
                backgroundColor: accent + '88',
                borderColor: accent,
                borderWidth: 1.4,
                borderRadius: 6,
                maxBarThickness: 32,
                order: 2,
              },
              {
                type: 'line',
                label: 'Distance (km)',
                data: distKm,
                yAxisID: 'yLeft',
                borderColor: '#38bdf8',
                backgroundColor: areaGrad,
                borderWidth: 2.4,
                tension: 0.35,
                pointRadius: 3.5,
                fill: true,
                order: 1,
              },
            ],
          },
          options: this.commonOptions(textMuted, gridColor, 'km', '#38bdf8', 'min', accent),
        };
      } else {
        const minHr = sorted.map((d) => (d.min_hr_bpm !== null ? Math.round(d.min_hr_bpm) : null));
        const avgHr = sorted.map((d) => (d.avg_hr_bpm !== null ? Math.round(d.avg_hr_bpm) : null));
        const maxHr = sorted.map((d) => (d.max_hr_bpm !== null ? Math.round(d.max_hr_bpm) : null));

        config = {
          type: 'line',
          data: {
            labels,
            datasets: [
              {
                label: 'Min HR',
                data: minHr,
                yAxisID: 'yLeft',
                borderColor: 'rgba(56, 189, 248, 0.7)',
                borderDash: [4, 3],
                borderWidth: 1.5,
                tension: 0.3,
                pointRadius: 2.5,
                fill: false,
                spanGaps: true,
              },
              {
                label: 'Max HR (Corridor)',
                data: maxHr,
                yAxisID: 'yLeft',
                borderColor: 'rgba(244, 63, 94, 0.75)',
                backgroundColor: 'rgba(244, 63, 94, 0.14)',
                borderWidth: 1.5,
                tension: 0.3,
                pointRadius: 2.5,
                fill: 0,
                spanGaps: true,
              },
              {
                label: 'Mean HR',
                data: avgHr,
                yAxisID: 'yLeft',
                borderColor: '#fb7185',
                backgroundColor: '#fb7185',
                borderWidth: 2.8,
                tension: 0.3,
                pointRadius: 4,
                fill: false,
                spanGaps: true,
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
                ticks: { color: textMuted, font: { family: 'Azeret Mono, monospace', size: 10 } },
                grid: { color: gridColor },
              },
              yLeft: {
                type: 'linear',
                position: 'left',
                suggestedMin: 45,
                suggestedMax: 165,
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
      }

      this.chart = new Chart(ctx, config);
    },
    commonOptions(
      textMuted: string,
      gridColor: string,
      leftLabel: string,
      leftColor: string,
      rightLabel: string,
      rightColor: string,
    ): ChartConfiguration['options'] {
      return {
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
            ticks: { color: textMuted, font: { family: 'Azeret Mono, monospace', size: 10 } },
            grid: { color: gridColor },
          },
          yLeft: {
            type: 'linear',
            position: 'left',
            beginAtZero: true,
            title: {
              display: true,
              text: leftLabel,
              color: leftColor,
              font: { family: 'Azeret Mono, monospace', size: 10 },
            },
            ticks: { color: textMuted, font: { family: 'Azeret Mono, monospace', size: 10 } },
            grid: { color: gridColor },
          },
          yRight: {
            type: 'linear',
            position: 'right',
            beginAtZero: true,
            title: {
              display: true,
              text: rightLabel,
              color: rightColor,
              font: { family: 'Azeret Mono, monospace', size: 10 },
            },
            ticks: { color: textMuted, font: { family: 'Azeret Mono, monospace', size: 10 } },
            grid: { drawOnChartArea: false },
          },
        },
      };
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
.ht-shell {
  display: flex;
  flex-direction: column;
  gap: 0.6rem;
}

.ht-tabs {
  display: flex;
  flex-wrap: wrap;
  gap: 0.35rem;
}

.ht-tab {
  background: var(--surface-2);
  border: 1px solid var(--border);
  border-radius: 6px;
  color: var(--text-2);
  font-family: 'Azeret Mono', monospace;
  font-size: 10px;
  padding: 0.25rem 0.55rem;
  cursor: pointer;
}

.ht-tab.active {
  border-color: var(--accent);
  color: var(--accent-text);
  background: var(--accent-dim);
}

.health-trend-wrap {
  position: relative;
  width: 100%;
  height: 255px;
}
</style>
