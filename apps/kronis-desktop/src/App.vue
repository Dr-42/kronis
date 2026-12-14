<template>
  <div class="shell">
    <div v-if="asideOpen" class="mobile-overlay" @click="asideOpen = false"></div>

    <aside-menu
      :isOpen="asideOpen"
      :crsqliteLoaded="crsqliteLoaded"
      :owner="owner"
      :space="space"
      @closeAside="asideOpen = false"
    />

    <div class="workspace">
      <navbar
        :activeTheme="activeTheme"
        :spaceLabel="space"
        @toggleAside="asideOpen = !asideOpen"
        @openThemeSelector="currentModal = 'theme'"
        @openSettings="currentModal = 'settings'"
      />

      <error-display v-if="globalError" :errorText="globalError" @dismiss="globalError = ''" />

      <div
        v-if="pendingAlert && dismissedAlertId !== pendingAlert.inference_id"
        class="alert-banner"
        :class="{ 'alert-priority': pendingAlert.is_this_device_priority }"
      >
        <div class="alert-main">
          <span class="badge" :class="pendingAlert.is_this_device_priority ? 'badge-accent' : ''">
            {{
              pendingAlert.is_this_device_priority
                ? 'PRIORITY DEVICE'
                : `PRIORITY: ${pendingAlert.priority_device_name || 'OTHER DEVICE'}`
            }}
          </span>
          <strong>
            Switch {{ pendingAlert.from_label || 'idle' }} → {{ pendingAlert.title }}?
          </strong>
          <span class="mono alert-conf">
            {{ Math.round(pendingAlert.confidence * 100) }}%
          </span>
        </div>
        <div class="alert-actions">
          <button
            type="button"
            class="btn btn-primary btn-sm"
            :disabled="alertBusy"
            @click="resolvePendingAlert(true)"
          >
            Accept
          </button>
          <button
            type="button"
            class="btn btn-danger btn-sm"
            :disabled="alertBusy"
            @click="resolvePendingAlert(false)"
          >
            Wrong label
          </button>
          <button
            type="button"
            class="btn btn-sm"
            :disabled="alertBusy"
            @click="dismissPendingAlert"
          >
            Dismiss
          </button>
        </div>
      </div>

      <main class="main-scroll">
        <router-view :key="refreshKey" />
      </main>
    </div>

    <theme-selector-modal
      v-if="currentModal === 'theme'"
      :activeTheme="activeTheme"
      @close="currentModal = null"
      @themeApplied="applyTheme"
    />

    <settings-modal
      v-if="currentModal === 'settings'"
      @close="currentModal = null"
      @saved="onSettingsSaved"
      @imported="onLegacyImported"
    />
  </div>
</template>

<script lang="ts">
import { defineComponent } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { isPermissionGranted, requestPermission } from '@tauri-apps/plugin-notification';
import AsideMenu from './components/subviews/AsideMenu.vue';
import Navbar from './components/subviews/Navbar.vue';
import ErrorDisplay from './components/subviews/ErrorDisplay.vue';
import ThemeSelectorModal from './components/modals/ThemeSelectorModal.vue';
import SettingsModal from './components/modals/SettingsModal.vue';
import { AppSettingsDto, BlockAlertDto, MeshInfoDto, ThemeId, formatError } from './types';

declare global {
  interface Window {
    androidBackCallback?: () => boolean;
  }
}

export default defineComponent({
  name: 'App',
  components: {
    AsideMenu,
    Navbar,
    ErrorDisplay,
    ThemeSelectorModal,
    SettingsModal,
  },
  data() {
    return {
      asideOpen: false,
      currentModal: null as null | 'theme' | 'settings',
      activeTheme: 'void' as ThemeId,
      crsqliteLoaded: false,
      owner: 'dr42',
      space: 'private',
      globalError: '',
      refreshKey: 0,
      pendingAlert: null as BlockAlertDto | null,
      dismissedAlertId: '',
      alertBusy: false,
      lastPingMs: 0,
      unlistenUpdated: null as UnlistenFn | null,
      unlistenAlert: null as UnlistenFn | null,
    };
  },
  methods: {
    setDomTheme(themeId: ThemeId) {
      document.documentElement.setAttribute('data-theme', themeId);
      this.activeTheme = themeId;
    },
    async applyTheme(themeId: ThemeId) {
      try {
        await invoke('save_theme', { themeId });
        this.setDomTheme(themeId);
        this.currentModal = null;
      } catch (e) {
        this.globalError = formatError(e);
      }
    },
    async refreshMeta() {
      try {
        const [info, theme] = await Promise.all([
          invoke<MeshInfoDto>('get_mesh_info'),
          invoke<ThemeId>('get_theme'),
        ]);
        this.crsqliteLoaded = info.crsqlite_loaded;
        this.owner = info.owner;
        this.space = info.space;
        this.pendingAlert = info.live.pending_alert;
        if (theme && theme !== this.activeTheme) {
          this.setDomTheme(theme);
        }
      } catch (e) {
        this.globalError = formatError(e);
      }
    },
    async resolvePendingAlert(accept: boolean) {
      if (!this.pendingAlert) return;
      this.alertBusy = true;
      try {
        await invoke('resolve_inference', {
          nodeId: this.pendingAlert.inference_id,
          accept,
        });
        this.pendingAlert = null;
        this.refreshKey += 1;
      } catch (e) {
        this.globalError = formatError(e);
      } finally {
        this.alertBusy = false;
      }
    },
    dismissPendingAlert() {
      if (this.pendingAlert) {
        this.dismissedAlertId = this.pendingAlert.inference_id;
      }
    },
    onUserActivityPing() {
      const now = Date.now();
      if (now - this.lastPingMs < 10_000) return;
      this.lastPingMs = now;
      invoke('ping_device_activity').catch(() => {});
    },
    async onSettingsSaved(saved: AppSettingsDto) {
      this.owner = saved.owner;
      this.space = saved.space;
      this.currentModal = null;
      this.refreshKey += 1;
      await this.refreshMeta();
    },
    onLegacyImported() {
      this.refreshKey += 1;
    },
  },
  async mounted() {
    try {
      const theme = await invoke<ThemeId>('get_theme');
      this.setDomTheme(theme || 'void');
    } catch (e) {
      this.globalError = formatError(e);
    }

    await this.refreshMeta();
    try {
      const granted = await isPermissionGranted();
      if (!granted) {
        await requestPermission();
      }
    } catch {
      // Ignore if running on platform without plugin-notification permission prompt
    }
    this.unlistenUpdated = await listen('kronis-updated', async () => {
      await this.refreshMeta();
    });
    this.unlistenAlert = await listen<BlockAlertDto | null>('kronis-block-alert', (ev) => {
      this.pendingAlert = ev.payload;
    });
    window.addEventListener('pointerdown', this.onUserActivityPing, { passive: true });
    window.addEventListener('keydown', this.onUserActivityPing, { passive: true });
    window.addEventListener('focus', this.onUserActivityPing);

    window.androidBackCallback = () => {
      if (this.currentModal !== null) {
        this.currentModal = null;
        return false;
      }
      if (this.asideOpen) {
        this.asideOpen = false;
        return false;
      }
      if (this.$route.path === '/') {
        return true;
      }
      this.$router.push('/');
      return false;
    };
  },
  beforeUnmount() {
    if (this.unlistenUpdated) {
      this.unlistenUpdated();
      this.unlistenUpdated = null;
    }
    if (this.unlistenAlert) {
      this.unlistenAlert();
      this.unlistenAlert = null;
    }
    window.removeEventListener('pointerdown', this.onUserActivityPing);
    window.removeEventListener('keydown', this.onUserActivityPing);
    window.removeEventListener('focus', this.onUserActivityPing);
  },
});
</script>

<style scoped>
.shell {
  display: flex;
  width: 100vw;
  height: 100vh;
  overflow: hidden;
  background: var(--bg);
}

.workspace {
  flex: 1;
  min-width: 0;
  height: 100vh;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.main-scroll {
  flex: 1;
  overflow-y: auto;
  overflow-x: hidden;
}

.mobile-overlay {
  position: fixed;
  inset: 0;
  background: rgba(0, 0, 0, 0.55);
  z-index: 35;
}

.alert-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 0.65rem;
  padding: 0.65rem 1.25rem;
  background: var(--surface-2);
  border-bottom: 1px solid var(--border-2);
  font-size: 12px;
}

.alert-priority {
  border-bottom: 2px solid var(--accent);
}

.alert-main {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 0.5rem;
}

.alert-conf {
  color: var(--text-3);
}

.alert-actions {
  display: flex;
  gap: 0.45rem;
}

.btn-sm {
  padding: 0.3rem 0.6rem;
  font-size: 11px;
}
</style>
