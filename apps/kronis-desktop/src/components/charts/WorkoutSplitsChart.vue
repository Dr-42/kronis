<template>
  <div v-if="hasMetrics" class="splits-wrap">
    <div class="section-label" style="margin-bottom: 0.35rem">
      Session Splits (HR · Speed · Elevation)
    </div>
    <div class="splits-canvas">
      <canvas ref="canvas"></canvas>
    </div>
  </div>
</template>

<script lang="ts">
import { defineComponent, PropType } from 'vue';
import { Chart, registerables } from 'chart.js';
import { RoutePoint } from '../../types';

Chart.register(...registerables);

export default defineComponent({
  name: 'WorkoutSplitsChart',
  props: {
    points: {
      type: Array as PropType<RoutePoint[]>,
      required: true,
    },
    startMs: {
      type: Number,
      required: true,
    },
  },
  data() {
    return {
      chart: null as Chart<'line', (number | null)[], string> | null,
    };
  },
  computed: {
    hasMetrics(): boolean {
      return (
        this.points.length >= 2 &&
        this.points.some((p) => p.hr_bpm !== null || p.speed_mps !== null || p.ele_m !== null)
      );
    },
  },
  watch: {
    points: {
      deep: true,
      handler() {
        this.$nextTick(() => this.rebuildChart());
      },
    },
  },
  methods: {
    rebuildChart() {
      if (this.chart) {
        this.chart.destroy();
        this.chart = null;
      }
      if (!this.hasMetrics) return;
      const canvas = this.$refs.canvas as HTMLCanvasElement | undefined;
      if (!canvas) return;
      const ctx = canvas.getContext('2d');
      if (!ctx) return;

      const textMuted =
        getComputedStyle(document.documentElement).getPropertyValue('--text-2').trim() || '#8a8aa0';
      const labels = this.points.map((p) => `${Math.max(0, Math.round((p.ts_ms - this.startMs) / 60000))}m`);
      const hrData = this.points.map((p) => (p.hr_bpm !== null ? Math.round(p.hr_bpm) : null));
      const speedKmh = this.points.map((p) =>
        p.speed_mps !== null ? Number((p.speed_mps * 3.6).toFixed(1)) : null,
      );
      const eleData = this.points.map((p) => (p.ele_m !== null ? Math.round(p.ele_m) : null));

      this.chart = new Chart(ctx, {
        type: 'line',
        data: {
          labels,
          datasets: [
            {
              label: 'HR (bpm)',
              data: hrData,
              yAxisID: 'yLeft',
              borderColor: '#fb7185',
              borderWidth: 2,
              pointRadius: 0,
              tension: 0.3,
              spanGaps: true,
            },
            {
              label: 'Speed (km/h)',
              data: speedKmh,
              yAxisID: 'yRight',
              borderColor: '#38bdf8',
              borderWidth: 2,
              pointRadius: 0,
              tension: 0.3,
              spanGaps: true,
            },
            {
              label: 'Elev (m)',
              data: eleData,
              yAxisID: 'yRight',
              borderColor: '#22c55e',
              backgroundColor: 'rgba(34, 197, 94, 0.14)',
              borderWidth: 1.5,
              pointRadius: 0,
              tension: 0.3,
              fill: true,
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
              ticks: {
                color: textMuted,
                maxTicksLimit: 8,
                font: { family: 'Azeret Mono, monospace', size: 9 },
              },
              grid: { color: 'rgba(148, 163, 184, 0.12)' },
            },
            yLeft: {
              type: 'linear',
              position: 'left',
              ticks: { color: textMuted, font: { family: 'Azeret Mono, monospace', size: 9 } },
              grid: { color: 'rgba(148, 163, 184, 0.12)' },
            },
            yRight: {
              type: 'linear',
              position: 'right',
              ticks: { color: textMuted, font: { family: 'Azeret Mono, monospace', size: 9 } },
              grid: { drawOnChartArea: false },
            },
          },
        },
      });
    },
  },
  mounted() {
    this.rebuildChart();
  },
  beforeUnmount() {
    if (this.chart) {
      this.chart.destroy();
      this.chart = null;
    }
  },
});
</script>

<style scoped>
.splits-wrap {
  margin-top: 0.6rem;
}

.splits-canvas {
  position: relative;
  width: 100%;
  height: 175px;
}
</style>
