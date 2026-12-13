<template>
  <div class="modal-backdrop" @click.self="$emit('close')">
    <div class="modal-box">
      <h2 class="modal-title">Add Activity Type</h2>
      <form @submit.prevent="submit">
        <div class="form-group">
          <label for="at-name">Type Identifier</label>
          <input
            id="at-name"
            type="text"
            v-model="name"
            required
            placeholder="e.g. clinical.autopsy or study.hematology"
          />
        </div>

        <div class="form-group">
          <label for="at-color">Color</label>
          <div class="color-row">
            <input id="at-color" type="color" v-model="colorHex" class="color-input" />
            <input type="text" v-model="colorHex" pattern="^#[0-9a-fA-F]{6}$" required />
          </div>
          <div class="preset-swatches">
            <button
              v-for="swatch in presets"
              :key="swatch"
              type="button"
              class="preset-dot"
              :style="{ background: swatch }"
              @click="colorHex = swatch"
            ></button>
          </div>
        </div>

        <div class="form-group">
          <label for="at-group">Context Group (optional)</label>
          <custom-dropdown
            id="at-group"
            v-model="contextGroup"
            :options="contextGroupOptions"
          />
        </div>

        <div class="modal-actions">
          <button type="button" class="btn" @click="$emit('close')">Cancel</button>
          <button type="submit" class="btn btn-primary" :disabled="!name.trim()">
            Create Type
          </button>
        </div>
      </form>
    </div>
  </div>
</template>

<script lang="ts">
import { defineComponent } from 'vue';
import CustomDropdown, { DropdownOption } from '../inputs/CustomDropdown.vue';

export default defineComponent({
  name: 'AddActivityTypeModal',
  components: { CustomDropdown },
  emits: ['close', 'done'],
  data() {
    return {
      name: '',
      colorHex: '#6c63ff',
      contextGroup: '',
      presets: [
        '#6c63ff',
        '#ef4444',
        '#f59e0b',
        '#22c55e',
        '#06b6d4',
        '#ec4899',
        '#a855f7',
        '#b0483d',
      ],
      contextGroupOptions: [
        { value: '', label: 'General' },
        { value: 'hospital', label: 'Hospital' },
        { value: 'home', label: 'Home' },
      ] as DropdownOption[],
    };
  },
  methods: {
    submit() {
      const clean = this.name.trim();
      if (!clean) return;
      this.$emit('done', {
        name: clean,
        colorHex: this.colorHex,
        contextGroup: this.contextGroup || null,
      });
    },
  },
});
</script>

<style scoped>
.color-row {
  display: flex;
  gap: 0.5rem;
  align-items: center;
}

.color-input {
  width: 46px;
  height: 36px;
  padding: 2px;
  background: var(--surface-2);
  border: 1px solid var(--border-2);
  border-radius: 6px;
  cursor: pointer;
}

.preset-swatches {
  display: flex;
  gap: 0.4rem;
  margin-top: 0.45rem;
}

.preset-dot {
  width: 20px;
  height: 20px;
  border-radius: 50%;
  border: 1px solid rgba(255, 255, 255, 0.2);
  cursor: pointer;
}
</style>
