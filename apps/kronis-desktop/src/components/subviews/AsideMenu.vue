<template>
  <aside class="sidenav" :class="{ open: isOpen }">
    <div class="sidenav-logo">
      <span class="logo-icon">◈</span>
      <span class="logo-text">kronis</span>
    </div>

    <div class="nav-sections">
      <router-link
        v-for="item in navItems"
        :key="item.to"
        :to="item.to"
        class="nav-item"
        :class="{ active: $route.path === item.to }"
        @click="$emit('closeAside')"
      >
        <component :is="item.icon" :size="16" />
        <span>{{ item.label }}</span>
      </router-link>
    </div>

    <div class="nav-footer">
      <div class="footer-status">
        <span class="status-dot" :class="{ offline: !crsqliteLoaded }"></span>
        <span>{{ crsqliteLoaded ? 'cr-sqlite active' : 'local sqlite' }}</span>
      </div>
      <div class="footer-meta">{{ displayName }}</div>
    </div>
  </aside>
</template>

<script lang="ts">
import { defineComponent } from 'vue';
import ClockOutlineIcon from 'vue-material-design-icons/ClockOutline.vue';
import GraphOutlineIcon from 'vue-material-design-icons/GraphOutline.vue';
import HistoryIcon from 'vue-material-design-icons/History.vue';
import ChartLineIcon from 'vue-material-design-icons/ChartLine.vue';
import HeartFlashIcon from 'vue-material-design-icons/HeartFlash.vue';
import AccessPointNetworkIcon from 'vue-material-design-icons/AccessPointNetwork.vue';

export default defineComponent({
  name: 'AsideMenu',
  components: {
    ClockOutlineIcon,
    GraphOutlineIcon,
    HistoryIcon,
    ChartLineIcon,
    HeartFlashIcon,
    AccessPointNetworkIcon,
  },
  props: {
    isOpen: {
      type: Boolean,
      required: true,
    },
    crsqliteLoaded: {
      type: Boolean,
      default: false,
    },
    owner: {
      type: String,
      default: 'local',
    },
    space: {
      type: String,
      default: 'private',
    },
    displayName: {
      type: String,
      default: 'Local User',
    },
  },
  emits: ['closeAside'],
  data() {
    return {
      navItems: [
        { to: '/', label: 'Timeline', icon: 'ClockOutlineIcon' },
        { to: '/graph', label: 'Graph', icon: 'GraphOutlineIcon' },
        { to: '/history', label: 'History', icon: 'HistoryIcon' },
        { to: '/analysis', label: 'Analysis', icon: 'ChartLineIcon' },
        { to: '/fitness', label: 'Fitness', icon: 'HeartFlashIcon' },
        { to: '/mesh', label: 'Mesh', icon: 'AccessPointNetworkIcon' },
      ],
    };
  },
});
</script>

<style scoped>
.sidenav {
  width: var(--nav-w);
  flex-shrink: 0;
  background: var(--surface);
  border-right: 1px solid var(--border);
  display: flex;
  flex-direction: column;
  height: 100vh;
  overflow: hidden;
  transition: transform 0.2s ease, background 0.25s ease;
  z-index: 40;
}

.sidenav-logo {
  display: flex;
  align-items: center;
  gap: 0.6rem;
  height: 50px;
  padding: 0 1.15rem;
  border-bottom: 1px solid var(--border);
}

.logo-icon {
  font-size: 1.25rem;
  color: var(--accent);
  line-height: 1;
}

.logo-text {
  font-family: "Instrument Serif", Georgia, serif;
  font-size: 1.45rem;
  font-style: italic;
  color: var(--text);
  letter-spacing: -0.02em;
}

.nav-sections {
  flex: 1;
  padding: 0.75rem 0.55rem;
  display: flex;
  flex-direction: column;
  gap: 4px;
  overflow-y: auto;
}

.nav-item {
  display: flex;
  align-items: center;
  gap: 0.65rem;
  padding: 0.6rem 0.75rem;
  border-radius: 6px;
  color: var(--text-2);
  text-decoration: none;
  font-size: 12px;
  transition: background 0.15s, color 0.15s;
}

.nav-item:hover {
  background: var(--surface-2);
  color: var(--text);
}

.nav-item.active {
  background: var(--accent-dim);
  color: var(--accent-text);
}

.nav-footer {
  padding: 0.85rem 1.1rem 1rem;
  border-top: 1px solid var(--border);
  font-size: 11px;
  color: var(--text-2);
}

.footer-status {
  display: flex;
  align-items: center;
  gap: 0.45rem;
  margin-bottom: 0.25rem;
}

.status-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--green);
  box-shadow: 0 0 6px var(--green);
  flex-shrink: 0;
}

.status-dot.offline {
  background: var(--accent);
  box-shadow: none;
}

.footer-meta {
  font-size: 10px;
  color: var(--text-3);
}

@media (max-width: 780px) {
  .sidenav {
    position: fixed;
    top: 0;
    left: 0;
    bottom: 0;
    transform: translateX(-100%);
  }
  .sidenav.open {
    transform: translateX(0);
    box-shadow: 8px 0 28px rgba(0, 0, 0, 0.5);
  }
}
</style>
