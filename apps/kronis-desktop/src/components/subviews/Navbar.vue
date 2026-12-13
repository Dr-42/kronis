<template>
  <header class="topbar">
    <div class="topbar-left">
      <button type="button" class="icon-btn menu-btn" @click="$emit('toggleAside')" title="Menu">
        <menu-icon :size="18" />
      </button>
      <span class="route-title serif-title">{{ routeTitle }}</span>
      <span class="badge badge-accent">{{ spaceLabel }}</span>
    </div>

    <div class="topbar-right">
      <button
        type="button"
        class="btn btn-sm"
        @click="$emit('openThemeSelector')"
        title="Switch Theme"
      >
        <palette-icon :size="15" />
        <span class="btn-label">{{ activeTheme }}</span>
      </button>
      <button
        type="button"
        class="btn btn-sm"
        @click="$emit('openSettings')"
        title="Settings & Import"
      >
        <cog-icon :size="15" />
        <span class="btn-label">Settings</span>
      </button>
    </div>
  </header>
</template>

<script lang="ts">
import { defineComponent } from 'vue';
import MenuIcon from 'vue-material-design-icons/Menu.vue';
import CogIcon from 'vue-material-design-icons/Cog.vue';
import PaletteIcon from 'vue-material-design-icons/Palette.vue';

export default defineComponent({
  name: 'Navbar',
  components: {
    MenuIcon,
    CogIcon,
    PaletteIcon,
  },
  props: {
    activeTheme: {
      type: String,
      required: true,
    },
    spaceLabel: {
      type: String,
      default: 'private',
    },
  },
  emits: ['toggleAside', 'openSettings', 'openThemeSelector'],
  computed: {
    routeTitle(): string {
      const map: Record<string, string> = {
        '/': 'Timeline',
        '/graph': 'Knowledge Graph',
        '/history': 'History',
        '/analysis': 'Analysis',
        '/mesh': 'Mesh & Telemetry',
      };
      return map[this.$route.path] || 'Kronis';
    },
  },
});
</script>

<style scoped>
.topbar {
  height: 50px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 1rem;
  background: var(--surface);
  border-bottom: 1px solid var(--border);
  z-index: 20;
}

.topbar-left,
.topbar-right {
  display: flex;
  align-items: center;
  gap: 0.6rem;
}

.route-title {
  font-size: 1.35rem;
  color: var(--text);
  line-height: 1;
}

.icon-btn {
  display: none;
  align-items: center;
  justify-content: center;
  width: 32px;
  height: 32px;
  border-radius: 6px;
  border: 1px solid var(--border-2);
  background: var(--surface-2);
  color: var(--text);
  cursor: pointer;
}

.btn-sm {
  padding: 0.35rem 0.65rem;
  font-size: 11px;
}

@media (max-width: 780px) {
  .icon-btn.menu-btn {
    display: inline-flex;
  }
  .btn-label {
    display: none;
  }
}
</style>
