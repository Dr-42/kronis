<template>
  <div class="deck-card card">
    <div class="deck-header">
      <div class="deck-title-row">
        <span class="section-label" style="margin: 0">1-Tap MicroLabel Deck</span>
        <span v-if="lastFeedback" class="badge badge-green">{{ lastFeedback }}</span>
      </div>
      <div class="context-toggle" role="group" aria-label="Context toggle">
        <button
          type="button"
          class="ctx-pill"
          :class="{ active: activeContext === 'hospital' }"
          @click="activeContext = 'hospital'"
        >
          Hospital
        </button>
        <button
          type="button"
          class="ctx-pill"
          :class="{ active: activeContext === 'home' }"
          @click="activeContext = 'home'"
        >
          Home
        </button>
      </div>
    </div>

    <div class="label-grid">
      <button
        v-for="item in currentLabels"
        :key="item"
        type="button"
        class="label-btn"
        :class="{ active: activeActivityType === item }"
        :disabled="busy"
        :style="{ borderLeftColor: colorFor(item) }"
        @click="tapLabel(item, false)"
      >
        <span class="label-dot" :style="{ background: colorFor(item) }"></span>
        <span>{{ displayLabel(item) }}</span>
      </button>
    </div>

    <div class="universal-row">
      <span class="uni-caption">Universal</span>
      <div class="uni-buttons">
        <button
          v-for="u in microLabels.universal"
          :key="u"
          type="button"
          class="btn uni-btn"
          :class="{
            'btn-danger': u === 'Wrong label',
            'btn-green': u === 'Start',
          }"
          :disabled="busy"
          @click="tapLabel(u, u === 'Wrong label')"
        >
          {{ u }}
        </button>
      </div>
    </div>
  </div>
</template>

<script lang="ts">
import { defineComponent, PropType } from 'vue';
import {
  ActivityTypeDto,
  MicroLabelSet,
  activityColor,
  activityLabel,
} from '../../types';

export default defineComponent({
  name: 'MicroLabelDeck',
  props: {
    microLabels: {
      type: Object as PropType<MicroLabelSet>,
      required: true,
    },
    activityTypes: {
      type: Array as PropType<ActivityTypeDto[]>,
      required: true,
    },
    activeActivityType: {
      type: String,
      default: '',
    },
    busy: {
      type: Boolean,
      default: false,
    },
    lastFeedback: {
      type: String,
      default: '',
    },
  },
  emits: ['selectLabel'],
  data() {
    return {
      activeContext: 'hospital' as 'hospital' | 'home',
    };
  },
  computed: {
    currentLabels(): string[] {
      return this.activeContext === 'hospital'
        ? this.microLabels.hospital
        : this.microLabels.home;
    },
  },
  methods: {
    colorFor(name: string): string {
      return activityColor(this.activityTypes, name);
    },
    displayLabel(name: string): string {
      return activityLabel(this.activityTypes, name);
    },
    tapLabel(label: string, isNegative: boolean) {
      this.$emit('selectLabel', {
        label,
        context: this.activeContext,
        isNegative,
      });
    },
  },
});
</script>

<style scoped>
.deck-card {
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
}

.deck-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 0.5rem;
}

.deck-title-row {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}

.context-toggle {
  display: inline-flex;
  background: var(--surface-2);
  border: 1px solid var(--border-2);
  border-radius: 6px;
  padding: 2px;
}

.ctx-pill {
  border: none;
  background: transparent;
  color: var(--text-2);
  font-family: "Azeret Mono", monospace;
  font-size: 11px;
  padding: 0.3rem 0.7rem;
  border-radius: 4px;
  cursor: pointer;
}

.ctx-pill.active {
  background: var(--accent-dim);
  color: var(--accent-text);
}

.label-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(132px, 1fr));
  gap: 0.45rem;
}

.label-btn {
  display: flex;
  align-items: center;
  gap: 0.45rem;
  padding: 0.5rem 0.65rem;
  background: var(--surface-2);
  border: 1px solid var(--border-2);
  border-left: 3px solid var(--accent);
  border-radius: 6px;
  color: var(--text);
  font-family: "Azeret Mono", monospace;
  font-size: 11px;
  text-align: left;
  cursor: pointer;
  transition: border-color 0.15s, background 0.15s, transform 0.08s;
}

.label-btn:hover:not(:disabled) {
  border-color: var(--accent);
  background: var(--bg);
}

.label-btn:active:not(:disabled) {
  transform: scale(0.98);
}

.label-btn.active {
  border-color: var(--accent);
  background: var(--accent-dim);
  color: var(--accent-text);
}

.label-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  flex-shrink: 0;
}

.universal-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 0.5rem;
  padding-top: 0.55rem;
  border-top: 1px solid var(--border);
}

.uni-caption {
  font-size: 10px;
  text-transform: uppercase;
  letter-spacing: 0.1em;
  color: var(--text-3);
}

.uni-buttons {
  display: flex;
  flex-wrap: wrap;
  gap: 0.4rem;
}

.uni-btn {
  padding: 0.35rem 0.65rem;
  font-size: 11px;
}
</style>
