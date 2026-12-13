<template>
  <div class="error-banner" role="alert">
    <div class="error-msg">{{ errorText }}</div>
    <button type="button" class="error-close" @click="$emit('dismiss')" aria-label="Dismiss error">
      ✕
    </button>
  </div>
</template>

<script lang="ts">
import { defineComponent } from 'vue';

export default defineComponent({
  name: 'ErrorDisplay',
  props: {
    errorText: {
      type: String,
      required: true,
    },
  },
  emits: ['dismiss'],
});
</script>

<style scoped>
.error-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  padding: 0.6rem 1rem;
  background: var(--red-dim);
  border-bottom: 1px solid var(--red);
  color: #fecaca;
  font-size: 12px;
}

.error-msg {
  flex: 1;
  word-break: break-word;
}

.error-close {
  background: transparent;
  border: 1px solid rgba(239, 68, 68, 0.5);
  border-radius: 4px;
  color: #fecaca;
  padding: 2px 7px;
  cursor: pointer;
  font-size: 11px;
}
</style>
