<template>
  <div class="modal-backdrop" @click.self="$emit('close')">
    <div class="modal-box">
      <h2 class="modal-title">Adjust TimeBlock</h2>
      <form @submit.prevent="submit">
        <div class="form-group">
          <label for="ab-title">Title</label>
          <input id="ab-title" type="text" v-model="title" required />
        </div>

        <div class="form-group">
          <label for="ab-type">Activity Type</label>
          <custom-dropdown
            id="ab-type"
            v-model="activityType"
            :options="activityOptions"
          />
        </div>

        <div class="form-group">
          <label for="ab-start">Start Time</label>
          <input id="ab-start" type="datetime-local" step="1" v-model="startLocal" required />
        </div>

        <div class="form-group" v-if="timeblock.payload.end_ms !== null">
          <label for="ab-end">End Time</label>
          <input id="ab-end" type="datetime-local" step="1" v-model="endLocal" required />
        </div>
        <div v-else class="active-note">
          Currently active block (`end_ms = null`). Only start time and metadata are adjusted.
        </div>

        <label class="checkbox-row">
          <input type="checkbox" v-model="snapNeighbors" />
          <span>Snap contiguous neighbor boundaries ({{ neighborHint }})</span>
        </label>

        <p v-if="!isValid" class="validation-error">
          End time must be strictly after start time.
        </p>

        <div class="modal-actions">
          <button type="button" class="btn" @click="$emit('close')">Cancel</button>
          <button type="submit" class="btn btn-primary" :disabled="!isValid">Apply</button>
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
  formatClockHm,
  toDatetimeLocalValue,
} from '../../types';

export default defineComponent({
  name: 'AdjustBlockModal',
  components: { CustomDropdown },
  props: {
    timeblock: {
      type: Object as PropType<TimeBlockRecord>,
      required: true,
    },
    preBlock: {
      type: Object as PropType<TimeBlockRecord | null>,
      default: null,
    },
    postBlock: {
      type: Object as PropType<TimeBlockRecord | null>,
      default: null,
    },
    activityTypes: {
      type: Array as PropType<ActivityTypeDto[]>,
      required: true,
    },
  },
  emits: ['close', 'done'],
  data() {
    return {
      title: this.timeblock.payload.title,
      activityType: this.timeblock.payload.activity_type,
      startLocal: toDatetimeLocalValue(this.timeblock.payload.start_ms),
      endLocal:
        this.timeblock.payload.end_ms !== null
          ? toDatetimeLocalValue(this.timeblock.payload.end_ms)
          : '',
      snapNeighbors: true,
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
    parsedStartMs(): number {
      return new Date(this.startLocal).getTime();
    },
    parsedEndMs(): number | null {
      if (this.timeblock.payload.end_ms === null) {
        return null;
      }
      return new Date(this.endLocal).getTime();
    },
    neighborHint(): string {
      const parts: string[] = [];
      if (this.preBlock) {
        parts.push(`prev @ ${formatClockHm(this.preBlock.payload.start_ms)}`);
      }
      if (this.postBlock && this.postBlock.payload.end_ms !== null) {
        parts.push(`next @ ${formatClockHm(this.postBlock.payload.end_ms)}`);
      }
      return parts.length > 0 ? parts.join(', ') : 'none';
    },
    isValid(): boolean {
      if (!this.title.trim() || Number.isNaN(this.parsedStartMs)) {
        return false;
      }
      if (this.parsedEndMs !== null) {
        if (Number.isNaN(this.parsedEndMs) || this.parsedEndMs <= this.parsedStartMs) {
          return false;
        }
      }
      return true;
    },
  },
  methods: {
    submit() {
      if (!this.isValid) return;
      this.$emit('done', {
        nodeId: this.timeblock.id,
        newStartMs: this.parsedStartMs,
        newEndMs: this.parsedEndMs,
        activityType: this.activityType,
        title: this.title.trim(),
        snapNeighbors: this.snapNeighbors,
      });
    },
  },
});
</script>

<style scoped>
.active-note {
  font-size: 11px;
  color: var(--text-2);
  padding: 0.5rem 0.65rem;
  background: var(--surface-2);
  border: 1px solid var(--border);
  border-radius: 6px;
  margin-bottom: 0.85rem;
}

.checkbox-row {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  font-size: 11px;
  color: var(--text-2);
  cursor: pointer;
}

.validation-error {
  margin-top: 0.5rem;
  font-size: 11px;
  color: var(--red);
}
</style>
