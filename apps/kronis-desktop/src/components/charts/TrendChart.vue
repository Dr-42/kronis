<template>
  <div class="trend-wrap">
    <canvas ref="canvas"></canvas>
  </div>
</template>

<script lang="ts">
import { defineComponent, PropType } from 'vue';
import { Chart, registerables } from 'chart.js';
import {
  ActivityTypeDto,
  DailyBucket,
  activityColor,
  activityLabel,
} from '../../types';

Chart.register(...registerables);

export default defineComponent({
  name: 'TrendChart',
  props: {
    dailyTrends: {
      type: Array as PropType<DailyBucket[]>,
      required: true,
    },
    activityTypes: {
      type: Array as PropType<ActivityTypeDto[]>,
      required: true,
    },
    selectedTypes: {
      type: Array as PropType<string[]>,
      default: () => [],
    },
  },
  data() {
    return {
      chart: null as Chart<'line', number[], string> | null,
    };
  },
  watch: {
    dailyTrends: {
      deep: true,
      handler() {
        this.rebuildChart();
      },
    },
    selectedTypes: {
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

      const filtered =
        this.selectedTypes.length > 0
          ? this.dailyTrends.filter((t) => this.selectedTypes.includes(t.activity_type))
          : this.dailyTrends;

      const days = Array.from(new Set(filtered.map((t) => t.day_utc))).sort();
      const types = Array.from(new Set(filtered.map((t) => t.activity_type)));

      const datasets = types.map((act) => {
        const color = activityColor(this.activityTypes, act);
        const byDay = new Map<string, number>();
        for (const row of filtered) {
          if (row.activity_type === act) {
            byDay.set(row.day_utc, (byDay.get(row.day_utc) ?? 0) + row.duration_ms);
          }
        }
        return {
          label: activityLabel(this.activityTypes, act),
          borderColor: color,
          backgroundColor: color,
          tension: 0.25,
          fill: false,
          data: days.map((d) => Math.round(((byDay.get(d) ?? 0) / 3600000) * 100) / 100),
        };
      });

      this.chart = new Chart(ctx, {
        type: 'line',
        data: {
          labels: days,
          datasets,
        },
        options: {
          responsive: true,
          maintainAspectRatio: false,
          animation: false,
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
            y: {
              beginAtZero: true,
              suggestedMax: 12,
              title: {
                display: true,
                text: 'Hours / day (UTC)',
                color: '#7a7a8c',
                font: { family: 'Azeret Mono, monospace', size: 11 },
              },
              ticks: {
                color: '#7a7a8c',
                font: { family: 'Azeret Mono, monospace', size: 10 },
              },
              grid: { color: 'rgba(255,255,255,0.06)' },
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
.trend-wrap {
  position: relative;
  width: 100%;
  height: 300px;
}
</style>
