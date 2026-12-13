<template>
  <div class="health-trend-wrap">
    <canvas ref="canvas"></canvas>
  </div>
</template>

<script lang="ts">
import { defineComponent, PropType } from 'vue';
import { Chart, registerables } from 'chart.js';
import { DailyHealthSummaryPayload } from '../../types';

Chart.register(...registerables);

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
      chart: null as Chart<'bar' | 'line', number[], string> | null,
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
    rebuildChart() {
      if (this.chart) {
        this.chart.destroy();
        this.chart = null;
      }
      const canvas = this.$refs.canvas as HTMLCanvasElement | undefined;
      if (!canvas) return;
      const ctx = canvas.getContext('2d');
      if (!ctx) return;

      const sorted = [...this.dailySummaries].sort((a, b) => a.date.localeCompare(b.date));
      const labels = sorted.map((d) => d.date.slice(5));
      const steps = sorted.map((d) => Math.round(d.steps));
      const kcal = sorted.map((d) => Math.round(d.active_kcal));

      this.chart = new Chart(ctx, {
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
              order: 2,
            },
            {
              type: 'line',
              label: 'Active kcal',
              data: kcal,
              yAxisID: 'yKcal',
              borderColor: '#f59e0b',
              backgroundColor: '#f59e0b',
              tension: 0.28,
              pointRadius: 3,
              fill: false,
              order: 1,
            },
          ],
        },
        options: {
          responsive: true,
          maintainAspectRatio: false,
          animation: false,
          interaction: {
            mode: 'index',
            intersect: false,
          },
          plugins: {
            legend: {
              position: 'bottom',
              labels: {
                color: '#9ca3af',
                font: {
                  family: 'Azeret Mono, monospace',
                  size: 11,
                },
              },
            },
          },
          scales: {
            x: {
              ticks: {
                color: '#7a7a8c',
                font: { family: 'Azeret Mono, monospace', size: 10 },
              },
              grid: { color: 'rgba(255,255,255,0.06)' },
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
              ticks: {
                color: '#7a7a8c',
                font: { family: 'Azeret Mono, monospace', size: 10 },
              },
              grid: { color: 'rgba(255,255,255,0.06)' },
            },
            yKcal: {
              type: 'linear',
              position: 'right',
              beginAtZero: true,
              title: {
                display: true,
                text: 'kcal',
                color: '#f59e0b',
                font: { family: 'Azeret Mono, monospace', size: 10 },
              },
              ticks: {
                color: '#7a7a8c',
                font: { family: 'Azeret Mono, monospace', size: 10 },
              },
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
.health-trend-wrap {
  position: relative;
  width: 100%;
  height: 260px;
}
</style>
