<template>
  <div class="pie-wrap">
    <canvas ref="canvas"></canvas>
  </div>
</template>

<script lang="ts">
import { defineComponent, PropType } from 'vue';
import { Chart, registerables } from 'chart.js';
import {
  ActivityDuration,
  ActivityTypeDto,
  activityColor,
  activityLabel,
  formatDurationMs,
} from '../../types';

Chart.register(...registerables);

export default defineComponent({
  name: 'PieChart',
  props: {
    breakdown: {
      type: Array as PropType<ActivityDuration[]>,
      required: true,
    },
    activityTypes: {
      type: Array as PropType<ActivityTypeDto[]>,
      required: true,
    },
  },
  data() {
    return {
      chart: null as Chart<'doughnut', number[], string> | null,
    };
  },
  watch: {
    breakdown: {
      deep: true,
      handler() {
        this.rebuildChart();
      },
    },
    activityTypes: {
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

      const labels = this.breakdown.map((b) => activityLabel(this.activityTypes, b.activity_type));
      const values = this.breakdown.map((b) => Math.round((b.duration_ms / 3600000) * 100) / 100);
      const colors = this.breakdown.map((b) => activityColor(this.activityTypes, b.activity_type));

      this.chart = new Chart(ctx, {
        type: 'doughnut',
        data: {
          labels,
          datasets: [
            {
              data: values,
              backgroundColor: colors,
              borderColor: '#111114',
              borderWidth: 2,
            },
          ],
        },
        options: {
          responsive: true,
          maintainAspectRatio: false,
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
            tooltip: {
              callbacks: {
                label: (context) => {
                  const idx = context.dataIndex;
                  const item = this.breakdown[idx];
                  if (!item) return '';
                  const pct = (item.percentage * 100).toFixed(1);
                  return `${context.label}: ${formatDurationMs(item.duration_ms)} (${pct}%)`;
                },
              },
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
.pie-wrap {
  position: relative;
  width: 100%;
  height: 300px;
}
</style>
