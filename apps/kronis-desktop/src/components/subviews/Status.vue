<template>
  <div class="status-card card">
    <div class="status-top">
      <div class="greeting">
        <span class="owner-pill">{{ displayName }}</span>
        <span class="status-sub" v-if="activeBlock">
          since {{ startedAtLabel }}
        </span>
        <span class="status-sub" v-else>No active TimeBlock</span>
      </div>
      <div class="status-right">
        <span
          v-if="activeBlock"
          class="activity-chip"
          :style="{ borderColor: activeColor, color: activeColor }"
        >
          <span class="chip-dot" :style="{ background: activeColor }"></span>
          <activity-icon :name="activeIcon" :iconPath="activeIconPath" :size="13" />
          {{ activeTypeLabel }}
        </span>
        <button
          v-if="activeBlock"
          type="button"
          class="btn btn-sm quick-adj-btn"
          @click="$emit('adjustActive')"
          title="Adjust active block"
        >
          Adjust
        </button>
      </div>
    </div>

    <div class="timer-row">
      <div class="timer-value" :style="{ borderLeftColor: activeColor }">
        {{ elapsedText }}
      </div>
      <div class="block-meta">
        <div class="block-title serif-title">{{ activeTitle }}</div>
        <div class="block-source" v-if="activeBlock">
          source: {{ activeBlock.payload.source }}
          <span v-if="activeBlock.payload.confidence !== null">
            · conf {{ Math.round(activeBlock.payload.confidence * 100) }}%
          </span>
        </div>
      </div>
    </div>
  </div>
</template>

<script lang="ts">
import { defineComponent, PropType } from 'vue';
import ActivityIcon from '../common/ActivityIcon.vue';
import {
  ActivityTypeDto,
  TimeBlockRecord,
  activityColor,
  activityIcon,
  activityIconPath,
  activityLabel,
  formatClockHm,
  formatDayShort,
  formatDurationMs,
} from '../../types';

export default defineComponent({
  name: 'Status',
  components: { ActivityIcon },
  props: {
    displayName: {
      type: String,
      required: true,
    },
    activeBlock: {
      type: Object as PropType<TimeBlockRecord | null>,
      default: null,
    },
    activityTypes: {
      type: Array as PropType<ActivityTypeDto[]>,
      required: true,
    },
  },
  emits: ['adjustActive'],
  data() {
    return {
      nowMs: Date.now(),
      intervalId: null as number | null,
    };
  },
  computed: {
    activeColor(): string {
      if (!this.activeBlock) {
        return 'var(--border-2)';
      }
      return activityColor(this.activityTypes, this.activeBlock.payload.activity_type);
    },
    activeTypeLabel(): string {
      if (!this.activeBlock) {
        return 'idle';
      }
      return activityLabel(this.activityTypes, this.activeBlock.payload.activity_type);
    },
    activeIcon(): string {
      if (!this.activeBlock) {
        return 'tag-outline';
      }
      return activityIcon(this.activityTypes, this.activeBlock.payload.activity_type);
    },
    activeIconPath(): string {
      if (!this.activeBlock) {
        return '';
      }
      return activityIconPath(this.activityTypes, this.activeBlock.payload.activity_type) || '';
    },
    activeTitle(): string {
      if (!this.activeBlock) {
        return 'Tap a micro-label or start a block';
      }
      return this.activeBlock.payload.title || this.activeTypeLabel;
    },
    startedAtLabel(): string {
      if (!this.activeBlock) {
        return '';
      }
      const startMs = this.activeBlock.payload.start_ms;
      const today = formatDayShort(this.nowMs);
      const startDay = formatDayShort(startMs);
      if (startDay !== today) {
        return `${startDay} ${formatClockHm(startMs)}`;
      }
      return formatClockHm(startMs);
    },
    elapsedText(): string {
      if (!this.activeBlock) {
        return '00s';
      }
      return formatDurationMs(this.nowMs - this.activeBlock.payload.start_ms);
    },
  },
  mounted() {
    this.intervalId = window.setInterval(() => {
      if (!document.hidden) {
        this.nowMs = Date.now();
      }
    }, 1000);
  },
  beforeUnmount() {
    if (this.intervalId !== null) {
      window.clearInterval(this.intervalId);
    }
  },
});
</script>

<style scoped>
.status-card {
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
}

.status-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 0.5rem;
}

.status-right {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 0.4rem;
}

.quick-adj-btn {
  padding: 2px 8px;
  min-height: 24px;
  font-size: 10px;
}

.greeting {
  display: flex;
  align-items: center;
  gap: 0.55rem;
  font-size: 11px;
  color: var(--text-2);
}

.owner-pill {
  font-weight: 600;
  color: var(--text);
}

.activity-chip {
  display: inline-flex;
  align-items: center;
  gap: 0.4rem;
  padding: 2px 8px;
  border-radius: 999px;
  border: 1px solid var(--border-2);
  font-size: 11px;
  background: var(--surface-2);
}

.chip-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
}

.timer-row {
  display: flex;
  align-items: center;
  gap: 1rem;
  flex-wrap: wrap;
}

.timer-value {
  font-size: 1.65rem;
  font-weight: 600;
  color: var(--text);
  padding: 0.35rem 0.75rem;
  background: var(--surface-2);
  border-radius: 6px;
  border-left: 4px solid var(--accent);
  font-variant-numeric: tabular-nums;
}

.block-meta {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.block-title {
  font-size: 1.45rem;
  color: var(--text);
  line-height: 1.15;
}

.block-source {
  font-size: 10px;
  color: var(--text-2);
  margin-top: 2px;
}
</style>
