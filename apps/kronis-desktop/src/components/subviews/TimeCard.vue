<template>
  <div
    class="time-card"
    :class="{ active: isActive, dimmed }"
    :style="{ borderLeftColor: colorHex }"
  >
    <div class="card-main">
      <div class="card-top">
        <span class="card-title">{{ block.payload.title || label }}</span>
        <span class="badge" :style="{ borderColor: colorHex, color: colorHex }">
          <activity-icon :name="iconName" :iconPath="iconPathVal" :size="12" />
          {{ label }}
        </span>
      </div>
      <div class="card-sub">
        <span>{{ rangeText }}</span>
        <span class="dot">·</span>
        <span class="source-tag">{{ block.payload.source }}</span>
        <span v-if="spansMidnight" class="badge badge-accent">multi-day</span>
        <span v-if="isActive" class="badge badge-green">active</span>
      </div>
    </div>

    <div class="card-right">
      <div class="duration">{{ durationText }}</div>
      <div class="card-actions">
        <button type="button" class="mini-btn" @click.stop="$emit('split')" title="Split block">
          Split
        </button>
        <button type="button" class="mini-btn" @click.stop="$emit('adjust')" title="Adjust block">
          Adjust
        </button>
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
  name: 'TimeCard',
  components: { ActivityIcon },
  props: {
    block: {
      type: Object as PropType<TimeBlockRecord>,
      required: true,
    },
    activityTypes: {
      type: Array as PropType<ActivityTypeDto[]>,
      required: true,
    },
    nowMs: {
      type: Number,
      default: () => Date.now(),
    },
    dimmed: {
      type: Boolean,
      default: false,
    },
  },
  emits: ['split', 'adjust'],
  computed: {
    isActive(): boolean {
      return this.block.payload.end_ms === null;
    },
    colorHex(): string {
      return activityColor(this.activityTypes, this.block.payload.activity_type);
    },
    label(): string {
      return activityLabel(this.activityTypes, this.block.payload.activity_type);
    },
    iconName(): string {
      return activityIcon(this.activityTypes, this.block.payload.activity_type);
    },
    iconPathVal(): string {
      return activityIconPath(this.activityTypes, this.block.payload.activity_type) || '';
    },
    spansMidnight(): boolean {
      const endMs = this.block.payload.end_ms ?? this.nowMs;
      return formatDayShort(this.block.payload.start_ms) !== formatDayShort(endMs);
    },
    rangeText(): string {
      const sMs = this.block.payload.start_ms;
      const eMs = this.block.payload.end_ms;
      const sStr = this.spansMidnight
        ? `${formatDayShort(sMs)} ${formatClockHm(sMs)}`
        : formatClockHm(sMs);
      if (eMs === null) {
        return `${sStr} → now`;
      }
      const eStr = this.spansMidnight
        ? `${formatDayShort(eMs)} ${formatClockHm(eMs)}`
        : formatClockHm(eMs);
      return `${sStr} → ${eStr}`;
    },
    durationText(): string {
      const endMs = this.block.payload.end_ms ?? this.nowMs;
      return formatDurationMs(endMs - this.block.payload.start_ms);
    },
  },
});
</script>

<style scoped>
.time-card {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  padding: 0.75rem 0.9rem;
  background: var(--surface);
  border: 1px solid var(--border);
  border-left: 4px solid var(--accent);
  border-radius: 7px;
  transition: border-color 0.15s, background 0.15s;
}

.time-card:hover {
  border-color: var(--border-2);
  background: var(--surface-2);
}

.time-card.active {
  background: var(--surface-2);
}

.time-card.dimmed {
  opacity: 0.42;
}

.card-main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
}

.card-top {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 0.5rem;
}

.card-title {
  font-weight: 500;
  font-size: 13px;
  color: var(--text);
}

.card-sub {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 0.4rem;
  font-size: 11px;
  color: var(--text-2);
}

.dot {
  color: var(--text-3);
}

.source-tag {
  color: var(--text-3);
}

.card-right {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 0.35rem;
  flex-shrink: 0;
}

.duration {
  font-size: 13px;
  font-weight: 600;
  color: var(--text);
  font-variant-numeric: tabular-nums;
}

.card-actions {
  display: flex;
  gap: 0.35rem;
}

.mini-btn {
  padding: 2px 7px;
  font-size: 10px;
  font-family: "Azeret Mono", monospace;
  background: var(--bg);
  color: var(--text-2);
  border: 1px solid var(--border-2);
  border-radius: 4px;
  cursor: pointer;
}

.mini-btn:hover {
  border-color: var(--accent);
  color: var(--accent-text);
}
</style>
