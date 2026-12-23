<template>
  <div class="time-cards-wrap">
    <div v-if="orderedBlocks.length === 0" class="empty-state card">
      <span>No contiguous TimeBlocks in this window yet.</span>
      <button type="button" class="btn btn-primary btn-sm" @click="$emit('startFirst')">
        + Start First Block
      </button>
    </div>

    <div
      v-for="card in orderedBlocks"
      :key="card.id"
      class="card-wrapper"
      @contextmenu.prevent="openContextMenu($event, card)"
    >
      <time-card
        :block="card"
        :activityTypes="activityTypes"
        :nowMs="nowMs"
        :dimmed="highlightedType !== null && highlightedType !== card.payload.activity_type"
        @split="emitSplit(card)"
        @adjust="emitAdjust(card)"
      />
    </div>

    <div
      v-if="showContextMenu && selectedCard"
      class="context-menu"
      :style="{ top: `${contextMenuPosition.y}px`, left: `${contextMenuPosition.x}px` }"
      @click.stop
    >
      <button type="button" class="ctx-item" @click="emitSplit(selectedCard)">
        Split block
      </button>
      <button type="button" class="ctx-item" @click="emitAdjust(selectedCard)">
        Adjust block
      </button>
    </div>
  </div>
</template>

<script lang="ts">
import { defineComponent, PropType } from 'vue';
import { ActivityTypeDto, TimeBlockRecord } from '../../types';
import TimeCard from './TimeCard.vue';

export default defineComponent({
  name: 'TimeCards',
  components: {
    TimeCard,
  },
  props: {
    blocks: {
      type: Array as PropType<TimeBlockRecord[]>,
      required: true,
    },
    activityTypes: {
      type: Array as PropType<ActivityTypeDto[]>,
      required: true,
    },
    highlightedType: {
      type: String as PropType<string | null>,
      default: null,
    },
  },
  emits: ['splitBlock', 'adjustBlock', 'startFirst'],
  data() {
    return {
      showContextMenu: false,
      contextMenuPosition: { x: 0, y: 0 },
      selectedCard: null as TimeBlockRecord | null,
      nowMs: Date.now(),
      timerId: null as number | null,
    };
  },
  computed: {
    chronologicalBlocks(): TimeBlockRecord[] {
      return [...this.blocks].sort((a, b) => a.payload.start_ms - b.payload.start_ms);
    },
    orderedBlocks(): TimeBlockRecord[] {
      return [...this.chronologicalBlocks].reverse();
    },
  },
  methods: {
    openContextMenu(event: MouseEvent, card: TimeBlockRecord) {
      this.showContextMenu = true;
      this.contextMenuPosition = {
        x: Math.min(event.clientX, window.innerWidth - 150),
        y: Math.min(event.clientY, window.innerHeight - 90),
      };
      this.selectedCard = card;
    },
    closeContextMenu() {
      this.showContextMenu = false;
      this.selectedCard = null;
    },
    emitSplit(card: TimeBlockRecord) {
      this.$emit('splitBlock', card);
      this.closeContextMenu();
    },
    emitAdjust(card: TimeBlockRecord) {
      const idx = this.chronologicalBlocks.findIndex((b) => b.id === card.id);
      const pre = idx > 0 ? this.chronologicalBlocks[idx - 1] : null;
      const post =
        idx >= 0 && idx + 1 < this.chronologicalBlocks.length
          ? this.chronologicalBlocks[idx + 1]
          : null;
      this.$emit('adjustBlock', { card, pre, post });
      this.closeContextMenu();
    },
  },
  mounted() {
    window.addEventListener('click', this.closeContextMenu);
    this.timerId = window.setInterval(() => {
      if (!document.hidden && this.blocks.some((b) => !b.payload.end_ms)) {
        this.nowMs = Date.now();
      }
    }, 1000);
  },
  beforeUnmount() {
    window.removeEventListener('click', this.closeContextMenu);
    if (this.timerId !== null) {
      window.clearInterval(this.timerId);
    }
  },
});
</script>

<style scoped>
.time-cards-wrap {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

.empty-state {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 0.65rem;
  text-align: center;
  padding: 2rem 1rem;
  color: var(--text-3);
  font-size: 12px;
  font-style: italic;
}

.context-menu {
  position: fixed;
  background: var(--surface);
  border: 1px solid var(--border-2);
  border-radius: 6px;
  z-index: 300;
  box-shadow: 0 10px 28px rgba(0, 0, 0, 0.45);
  display: flex;
  flex-direction: column;
  min-width: 140px;
  padding: 4px;
}

.ctx-item {
  background: transparent;
  border: none;
  text-align: left;
  padding: 0.45rem 0.7rem;
  font-family: "Azeret Mono", monospace;
  font-size: 12px;
  color: var(--text);
  border-radius: 4px;
  cursor: pointer;
}

.ctx-item:hover {
  background: var(--accent-dim);
  color: var(--accent-text);
}
</style>
