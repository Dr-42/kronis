<template>
  <div class="modal-backdrop" @click.self="$emit('close')">
    <div class="modal-box">
      <h2 class="modal-title">Split TimeBlock</h2>
      <div class="block-summary">
        <div>{{ timeblock.payload.title || timeblock.payload.activity_type }}</div>
        <div class="summary-sub">
          {{ startLabel }} → {{ endLabel }}
        </div>
      </div>

      <form @submit.prevent="submit">
        <div class="form-group">
          <label for="split-slider">Split Point: {{ splitLabel }}</label>
          <input
            id="split-slider"
            type="range"
            :min="minSplitMs"
            :max="maxSplitMs"
            :step="1000"
            v-model.number="splitMs"
          />
          <input
            type="datetime-local"
            step="1"
            :value="splitDatetimeValue"
            @change="onDatetimeInput"
          />
        </div>

        <div class="split-pane">
          <div class="section-label">Before Split</div>
          <div class="form-group">
            <label for="sb-before-title">Title</label>
            <input id="sb-before-title" type="text" v-model="beforeTitle" required />
          </div>
          <div class="form-group">
            <label for="sb-before-type">Activity Type</label>
            <custom-dropdown
              id="sb-before-type"
              v-model="beforeType"
              :options="activityOptions"
            />
          </div>
        </div>

        <div class="split-pane">
          <div class="section-label">After Split</div>
          <div class="form-group">
            <label for="sb-after-title">Title</label>
            <input id="sb-after-title" type="text" v-model="afterTitle" required />
          </div>
          <div class="form-group">
            <label for="sb-after-type">Activity Type</label>
            <custom-dropdown
              id="sb-after-type"
              v-model="afterType"
              :options="activityOptions"
            />
          </div>
        </div>

        <div class="modal-actions">
          <button type="button" class="btn" @click="$emit('close')">Cancel</button>
          <button type="submit" class="btn btn-primary" :disabled="!isValid">Split Block</button>
        </div>
      </form>
    </div>
  </div>
</template>

<script lang="ts">
import { defineComponent, PropType } from 'vue';
import CustomDropdown, { DropdownOption } from '../inputs/CustomDropdown.vue';
import {
  ActivityTypeDto,
  TimeBlockRecord,
  formatClockHms,
  formatDayShort,
  toDatetimeLocalValue,
} from '../../types';

export default defineComponent({
  name: 'SplitBlockModal',
  components: { CustomDropdown },
  props: {
    timeblock: {
      type: Object as PropType<TimeBlockRecord>,
      required: true,
    },
    activityTypes: {
      type: Array as PropType<ActivityTypeDto[]>,
      required: true,
    },
  },
  emits: ['close', 'done'],
  data() {
    const start = this.timeblock.payload.start_ms;
    const end = this.timeblock.payload.end_ms ?? Date.now();
    const mid = Math.floor((start + end) / 2);
    return {
      effectiveEndMs: end,
      splitMs: mid,
      beforeTitle: this.timeblock.payload.title,
      beforeType: this.timeblock.payload.activity_type,
      afterTitle: this.timeblock.payload.title,
      afterType: this.timeblock.payload.activity_type,
    };
  },
  computed: {
    activityOptions(): DropdownOption[] {
      return this.activityTypes.map((t) => ({
        value: t.name,
        label: t.label,
        color: t.color_hex,
        meta: t.name,
      }));
    },
    minSplitMs(): number {
      return this.timeblock.payload.start_ms + 1000;
    },
    maxSplitMs(): number {
      return Math.max(this.minSplitMs, this.effectiveEndMs - 1000);
    },
    startLabel(): string {
      return `${formatDayShort(this.timeblock.payload.start_ms)} ${formatClockHms(this.timeblock.payload.start_ms)}`;
    },
    endLabel(): string {
      if (this.timeblock.payload.end_ms === null) {
        return `now (${formatClockHms(this.effectiveEndMs)})`;
      }
      return `${formatDayShort(this.effectiveEndMs)} ${formatClockHms(this.effectiveEndMs)}`;
    },
    splitLabel(): string {
      return `${formatDayShort(this.splitMs)} ${formatClockHms(this.splitMs)}`;
    },
    splitDatetimeValue(): string {
      return toDatetimeLocalValue(this.splitMs);
    },
    isValid(): boolean {
      return (
        this.splitMs > this.timeblock.payload.start_ms &&
        this.splitMs < this.effectiveEndMs &&
        this.beforeTitle.trim().length > 0 &&
        this.afterTitle.trim().length > 0
      );
    },
  },
  methods: {
    onDatetimeInput(ev: Event) {
      const val = (ev.target as HTMLInputElement).value;
      const parsed = new Date(val).getTime();
      if (!Number.isNaN(parsed)) {
        this.splitMs = Math.max(this.minSplitMs, Math.min(this.maxSplitMs, parsed));
      }
    },
    submit() {
      if (!this.isValid) return;
      this.$emit('done', {
        nodeId: this.timeblock.id,
        splitMs: this.splitMs,
        beforeType: this.beforeType,
        beforeTitle: this.beforeTitle.trim(),
        afterType: this.afterType,
        afterTitle: this.afterTitle.trim(),
      });
    },
  },
});
</script>

<style scoped>
.block-summary {
  padding: 0.65rem 0.85rem;
  background: var(--surface-2);
  border: 1px solid var(--border);
  border-radius: 6px;
  margin-bottom: 1rem;
  font-size: 12px;
}

.summary-sub {
  font-size: 11px;
  color: var(--text-2);
  margin-top: 2px;
}

.split-pane {
  padding: 0.75rem;
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 6px;
  margin-bottom: 0.75rem;
}

input[type="range"] {
  width: 100%;
  accent-color: var(--accent);
}
</style>
