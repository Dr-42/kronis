<template>
  <div class="history-view">
    <error-display v-if="errorText" :errorText="errorText" @dismiss="errorText = ''" />

    <div class="panel-header">
      <div>
        <h1 class="panel-title">History</h1>
        <div class="header-meta">Continuous multi-day interval query</div>
      </div>

      <div class="presets">
        <button type="button" class="btn btn-sm" @click="applyPreset('today')">Today</button>
        <button type="button" class="btn btn-sm" @click="applyPreset('24h')">Last 24h</button>
        <button type="button" class="btn btn-sm" @click="applyPreset('7d')">Last 7d</button>
      </div>
    </div>

    <div class="card range-bar">
      <div class="range-field">
        <label for="hist-start">Window Start</label>
        <input id="hist-start" type="datetime-local" step="60" v-model="startLocal" />
      </div>
      <div class="range-field">
        <label for="hist-end">Window End</label>
        <input id="hist-end" type="datetime-local" step="60" v-model="endLocal" />
      </div>
      <button type="button" class="btn btn-primary" :disabled="!isValidRange" @click="fetchHistory">
        Load Range
      </button>
    </div>

    <p v-if="!isValidRange" class="range-error">Window start must be before window end.</p>

    <div v-if="showClockPreview" class="clock-preview">
      <semi-clock
        :blocks="blocks"
        :activeBlock="null"
        :activityTypes="activityTypes"
        :windowStartMs="startMs"
        :windowEndMs="endMs"
        :highlightedType="highlightedType"
        @selectType="highlightedType = $event"
        @inspectBlock="openAdjustForBlock"
      />
    </div>

    <div class="cards-section">
      <div class="section-label">
        Matching Intervals ({{ blocks.length }})
      </div>
      <time-cards
        :blocks="blocks"
        :activityTypes="activityTypes"
        :highlightedType="highlightedType"
        @splitBlock="openSplitModal"
        @adjustBlock="openAdjustModal"
      />
    </div>

    <split-block-modal
      v-if="activeModal === 'split' && selectedBlock"
      :timeblock="selectedBlock"
      :activityTypes="activityTypes"
      @close="activeModal = null"
      @done="handleSplit"
    />

    <adjust-block-modal
      v-if="activeModal === 'adjust' && selectedBlock"
      :timeblock="selectedBlock"
      :preBlock="preBlock"
      :postBlock="postBlock"
      :activityTypes="activityTypes"
      @close="activeModal = null"
      @done="handleAdjust"
    />
  </div>
</template>

<script lang="ts">
import { defineComponent } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import SemiClock from '../components/subviews/SemiClock.vue';
import TimeCards from '../components/subviews/TimeCards.vue';
import ErrorDisplay from '../components/subviews/ErrorDisplay.vue';
import SplitBlockModal from '../components/modals/SplitBlockModal.vue';
import AdjustBlockModal from '../components/modals/AdjustBlockModal.vue';
import {
  ActivityTypeDto,
  HomeStateDto,
  TimeBlockRecord,
  endOfLocalDayMs,
  formatError,
  startOfLocalDayMs,
  toDatetimeLocalValue,
} from '../types';

export default defineComponent({
  name: 'History',
  components: {
    SemiClock,
    TimeCards,
    ErrorDisplay,
    SplitBlockModal,
    AdjustBlockModal,
  },
  data() {
    const start = startOfLocalDayMs() - 24 * 60 * 60 * 1000;
    const end = endOfLocalDayMs();
    return {
      startLocal: toDatetimeLocalValue(start).slice(0, 16),
      endLocal: toDatetimeLocalValue(end).slice(0, 16),
      blocks: [] as TimeBlockRecord[],
      activityTypes: [] as ActivityTypeDto[],
      highlightedType: null as string | null,
      errorText: '',
      activeModal: null as null | 'split' | 'adjust',
      selectedBlock: null as TimeBlockRecord | null,
      preBlock: null as TimeBlockRecord | null,
      postBlock: null as TimeBlockRecord | null,
    };
  },
  computed: {
    startMs(): number {
      return new Date(this.startLocal).getTime();
    },
    endMs(): number {
      return new Date(this.endLocal).getTime();
    },
    isValidRange(): boolean {
      return !Number.isNaN(this.startMs) && !Number.isNaN(this.endMs) && this.endMs > this.startMs;
    },
    showClockPreview(): boolean {
      return this.isValidRange && this.endMs - this.startMs <= 36 * 60 * 60 * 1000;
    },
  },
  methods: {
    async applyPreset(preset: 'today' | '24h' | '7d') {
      const now = Date.now();
      let start = startOfLocalDayMs();
      let end = endOfLocalDayMs();
      if (preset === '24h') {
        start = now - 24 * 60 * 60 * 1000;
        end = now;
      } else if (preset === '7d') {
        start = now - 7 * 24 * 60 * 60 * 1000;
        end = now;
      }
      this.startLocal = toDatetimeLocalValue(start).slice(0, 16);
      this.endLocal = toDatetimeLocalValue(end).slice(0, 16);
      await this.fetchHistory();
    },
    async fetchHistory() {
      if (!this.isValidRange) return;
      this.errorText = '';
      try {
        const res = await invoke<HomeStateDto>('get_home_state', {
          windowStartMs: this.startMs,
          windowEndMs: this.endMs,
        });
        this.blocks = res.blocks;
        this.activityTypes = res.activity_types;
      } catch (e) {
        this.errorText = formatError(e);
      }
    },
    openSplitModal(block: TimeBlockRecord) {
      this.selectedBlock = block;
      this.activeModal = 'split';
    },
    openAdjustModal(payload: {
      card: TimeBlockRecord;
      pre: TimeBlockRecord | null;
      post: TimeBlockRecord | null;
    }) {
      this.selectedBlock = payload.card;
      this.preBlock = payload.pre;
      this.postBlock = payload.post;
      this.activeModal = 'adjust';
    },
    openAdjustForBlock(block: TimeBlockRecord) {
      const sorted = [...this.blocks].sort((a, b) => a.payload.start_ms - b.payload.start_ms);
      const idx = sorted.findIndex((b) => b.id === block.id);
      this.selectedBlock = block;
      this.preBlock = idx > 0 ? sorted[idx - 1] : null;
      this.postBlock = idx >= 0 && idx + 1 < sorted.length ? sorted[idx + 1] : null;
      this.activeModal = 'adjust';
    },
    async handleSplit(payload: {
      nodeId: string;
      splitMs: number;
      beforeType: string;
      beforeTitle: string;
      afterType: string;
      afterTitle: string;
    }) {
      try {
        await invoke('split_timeblock', payload);
        this.activeModal = null;
        await this.fetchHistory();
      } catch (e) {
        this.errorText = formatError(e);
      }
    },
    async handleAdjust(payload: {
      nodeId: string;
      newStartMs: number;
      newEndMs: number | null;
      activityType: string;
      title: string;
      snapNeighbors: boolean;
    }) {
      try {
        await invoke('adjust_timeblock', payload);
        this.activeModal = null;
        await this.fetchHistory();
      } catch (e) {
        this.errorText = formatError(e);
      }
    },
  },
  async mounted() {
    await this.fetchHistory();
  },
});
</script>

<style scoped>
.history-view {
  padding: clamp(0.85rem, 2.2vw, 1.45rem);
  padding-bottom: 2rem;
  width: 100%;
  display: flex;
  flex-direction: column;
  gap: 1rem;
}

.presets {
  display: flex;
  gap: 0.4rem;
}

.btn-sm {
  padding: 0.35rem 0.65rem;
  font-size: 11px;
}

.range-bar {
  display: flex;
  align-items: flex-end;
  flex-wrap: wrap;
  gap: 0.85rem;
}

.range-field {
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
  flex: 1;
  min-width: 200px;
}

.range-field label {
  font-size: 10px;
  text-transform: uppercase;
  letter-spacing: 0.1em;
  color: var(--text-2);
}

.range-error {
  font-size: 11px;
  color: var(--red);
}
</style>
