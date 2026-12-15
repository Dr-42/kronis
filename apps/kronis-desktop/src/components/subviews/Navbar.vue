<template>
  <header class="mobile-topbar">
    <button type="button" class="icon-btn menu-btn" @click="$emit('toggleAside')" title="Menu">
      <menu-icon :size="18" />
    </button>
    <span class="brand-compact">
      <span class="brand-mark">◈</span>
      <span class="brand-name">kronis</span>
    </span>
  </header>
</template>

<script lang="ts">
import { defineComponent } from 'vue';
import MenuIcon from 'vue-material-design-icons/Menu.vue';

export default defineComponent({
  name: 'Navbar',
  components: { MenuIcon },
  emits: ['toggleAside'],
});
</script>

<style scoped>
.mobile-topbar {
  display: none;
  height: 44px;
  flex-shrink: 0;
  align-items: center;
  gap: 0.65rem;
  padding: 0 0.9rem;
  background: var(--surface);
  border-bottom: 1px solid var(--border);
  z-index: 30;
}

.icon-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 30px;
  height: 30px;
  border-radius: 6px;
  border: 1px solid var(--border-2);
  background: var(--surface-2);
  color: var(--text);
  cursor: pointer;
}

.brand-compact {
  display: inline-flex;
  align-items: center;
  gap: 0.4rem;
}

.brand-mark {
  color: var(--accent);
  font-size: 1rem;
  line-height: 1;
}

.brand-name {
  font-family: "Instrument Serif", Georgia, serif;
  font-size: 1.2rem;
  font-style: italic;
  color: var(--text);
  line-height: 1;
}

@media (max-width: 780px) {
  .mobile-topbar {
    display: flex;
  }
}
</style>
