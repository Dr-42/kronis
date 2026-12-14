<template>
  <div class="modal-backdrop" @click.self="$emit('close')">
    <div class="modal-box">
      <h2 class="modal-title">Color Theme</h2>
      <div class="theme-grid">
        <button
          v-for="t in themes"
          :key="t.id"
          type="button"
          class="theme-swatch"
          :class="{ active: selectedTheme === t.id }"
          @click="selectedTheme = t.id"
        >
          <span
            class="swatch-preview"
            :style="{ background: `linear-gradient(135deg, ${t.bg} 50%, ${t.accent} 50%)` }"
          ></span>
          <span>{{ t.name }}</span>
        </button>
      </div>
      <div class="modal-actions">
        <button type="button" class="btn" @click="$emit('close')">Cancel</button>
        <button type="button" class="btn btn-primary" @click="applyTheme">Apply Theme</button>
      </div>
    </div>
  </div>
</template>

<script lang="ts">
import { defineComponent, PropType } from 'vue';
import { THEME_OPTIONS, ThemeId } from '../../types';

export default defineComponent({
  name: 'ThemeSelectorModal',
  props: {
    activeTheme: {
      type: String as PropType<ThemeId>,
      required: true,
    },
  },
  emits: ['close', 'themeApplied'],
  data() {
    return {
      themes: THEME_OPTIONS,
      selectedTheme: this.activeTheme as ThemeId,
    };
  },
  methods: {
    applyTheme() {
      this.$emit('themeApplied', this.selectedTheme);
    },
  },
});
</script>

<style scoped>
.theme-grid {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 0.6rem;
  max-height: 55vh;
  overflow-y: auto;
  padding-right: 2px;
}

@media (max-width: 480px) {
  .theme-grid {
    grid-template-columns: repeat(2, 1fr);
  }
}

.theme-swatch {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 0.45rem;
  padding: 0.75rem 0.5rem;
  background: var(--surface-2);
  border: 1px solid var(--border-2);
  border-radius: 8px;
  cursor: pointer;
  font-family: "Azeret Mono", monospace;
  font-size: 11px;
  color: var(--text-2);
  transition: border-color 0.15s, color 0.15s;
}

.theme-swatch:hover {
  border-color: var(--text-2);
  color: var(--text);
}

.theme-swatch.active {
  border-color: var(--accent);
  color: var(--accent-text);
  background: var(--accent-dim);
}

.swatch-preview {
  width: 38px;
  height: 20px;
  border-radius: 4px;
  border: 1px solid rgba(255, 255, 255, 0.12);
}
</style>
