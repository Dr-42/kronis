<template>
  <div class="shell">
    <template v-if="appUnlocked">
      <div v-if="asideOpen" class="mobile-overlay" @click="asideOpen = false"></div>

      <aside-menu
        :isOpen="asideOpen"
        :crsqliteLoaded="crsqliteLoaded"
        :activeTheme="activeTheme"
        :displayName="authState?.active_display_name || owner"
        :email="authState?.active_email || null"
        :avatarUrl="authState?.active_avatar_url || null"
        :loggedIn="Boolean(authState?.logged_in)"
        :lockMode="lockState?.mode || 'none'"
        @closeAside="asideOpen = false"
        @openThemeSelector="currentModal = 'theme'"
        @openSettings="openSettingsModal('general')"
        @openSecuritySettings="openSettingsModal('security')"
        @openAccountModal="currentModal = 'account'"
        @openMesh="$router.push('/mesh')"
        @openWizard="currentModal = 'wizard'"
        @openTour="startHowToUseTour"
        @signOut="signOutAccount"
        @lockNow="lockAppNow"
      />

      <div class="workspace">
        <navbar @toggleAside="asideOpen = !asideOpen" />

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
                  ? 'SUGGESTION'
                  : `ON ${(pendingAlert.priority_device_name || 'MESH').toUpperCase()}`
              }}
            </span>
            <strong>
              Switch {{ pendingAlert.from_label || 'current' }} → {{ pendingAlert.title }}?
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
              Not this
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

        <nav class="mobile-bottom-nav" data-tour="bottom-nav" aria-label="Primary sections">
          <router-link
            v-for="item in mobileNavItems"
            :key="item.to"
            :to="item.to"
            class="mob-nav-btn"
            :class="{ active: $route.path === item.to }"
          >
            <component :is="item.icon" :size="18" />
            <span>{{ item.label }}</span>
          </router-link>
        </nav>
      </div>

      <theme-selector-modal
        v-if="currentModal === 'theme'"
        :activeTheme="activeTheme"
        @close="currentModal = null"
        @themeApplied="applyTheme"
      />

      <settings-modal
        v-if="currentModal === 'settings'"
        :initialSection="settingsSection"
        @close="currentModal = null"
        @saved="onSettingsSaved"
        @imported="onLegacyImported"
        @lockUpdated="onLockUpdated"
        @openWizard="currentModal = 'wizard'"
        @openTour="startHowToUseTour"
      />

      <welcome-wizard-modal
        v-if="currentModal === 'wizard'"
        @themePreview="applyTheme($event, false)"
        @completed="onWizardCompleted"
      />

      <how-to-use-tour
        v-if="tourOpen"
        @requestAside="asideOpen = $event"
        @close="tourOpen = false"
      />

      <account-modal
        v-if="currentModal === 'account'"
        @close="currentModal = null"
        @updated="onAccountUpdated"
      />
    </template>

    <app-lock-overlay
      v-if="lockState && lockState.mode !== 'none' && lockState.locked"
      :lockState="lockState"
      :displayName="lockState.display_name || authState?.active_display_name || owner"
      :avatarUrl="lockState.avatar_url || authState?.active_avatar_url || null"
      @unlocked="onAppUnlocked"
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
import AccountModal from './components/modals/AccountModal.vue';
import WelcomeWizardModal from './components/modals/WelcomeWizardModal.vue';
import HowToUseTour from './components/modals/HowToUseTour.vue';
import AppLockOverlay from './components/security/AppLockOverlay.vue';
import ClockOutlineIcon from 'vue-material-design-icons/ClockOutline.vue';
import HistoryIcon from 'vue-material-design-icons/History.vue';
import ChartLineIcon from 'vue-material-design-icons/ChartLine.vue';
import HeartFlashIcon from 'vue-material-design-icons/HeartFlash.vue';
import GraphOutlineIcon from 'vue-material-design-icons/GraphOutline.vue';
import AccessPointNetworkIcon from 'vue-material-design-icons/AccessPointNetwork.vue';
import {
  AppSettingsDto,
  AuthStateDto,
  BlockAlertDto,
  DeviceLockStateDto,
  MeshInfoDto,
  ThemeId,
  formatError,
} from './types';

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
    AccountModal,
    WelcomeWizardModal,
    HowToUseTour,
    AppLockOverlay,
    ClockOutlineIcon,
    HistoryIcon,
    ChartLineIcon,
    HeartFlashIcon,
    GraphOutlineIcon,
    AccessPointNetworkIcon,
  },
  data() {
    return {
      mobileNavItems: [
        { to: '/', label: 'Now', icon: 'ClockOutlineIcon' },
        { to: '/history', label: 'History', icon: 'HistoryIcon' },
        { to: '/analysis', label: 'Trends', icon: 'ChartLineIcon' },
        { to: '/fitness', label: 'Health', icon: 'HeartFlashIcon' },
        { to: '/graph', label: 'Graph', icon: 'GraphOutlineIcon' },
        { to: '/mesh', label: 'Mesh', icon: 'AccessPointNetworkIcon' },
      ],
      asideOpen: false,
      tourOpen: false,
      currentModal: null as null | 'theme' | 'settings' | 'account' | 'wizard',
      settingsSection: 'general' as 'general' | 'security',
      onboardingChecked: false,
      activeTheme: 'void' as ThemeId,
      crsqliteLoaded: false,
      owner: 'local',
      space: 'private',
      authState: null as AuthStateDto | null,
      lockState: null as DeviceLockStateDto | null,
      globalError: '',
      refreshKey: 0,
      pendingAlert: null as BlockAlertDto | null,
      dismissedAlertId: '',
      alertBusy: false,
      lastPingMs: 0,
      metaRefreshTimer: null as number | null,
      unlistenUpdated: null as UnlistenFn | null,
      unlistenAlert: null as UnlistenFn | null,
    };
  },
  computed: {
    appUnlocked(): boolean {
      return Boolean(this.lockState && (this.lockState.mode === 'none' || !this.lockState.locked));
    },
  },
  methods: {
    setDomTheme(themeId: ThemeId) {
      document.documentElement.setAttribute('data-theme', themeId);
      this.activeTheme = themeId;
    },
    async applyTheme(themeId: ThemeId, closeModal = true) {
      try {
        await invoke('save_theme', { themeId });
        this.setDomTheme(themeId);
        if (closeModal) {
          this.currentModal = null;
        }
      } catch (e) {
        this.globalError = formatError(e);
      }
    },
    async refreshMeta() {
      if (!this.appUnlocked) return;
      try {
        const [info, theme, auth, lock] = await Promise.all([
          invoke<MeshInfoDto>('get_mesh_info'),
          invoke<ThemeId>('get_theme'),
          invoke<AuthStateDto>('get_auth_state'),
          invoke<DeviceLockStateDto>('get_device_lock_state'),
        ]);
        this.crsqliteLoaded = info.crsqlite_loaded;
        this.owner = info.owner;
        this.space = info.space;
        this.pendingAlert = info.live.pending_alert;
        this.authState = auth;
        this.lockState = lock;
        if (theme && theme !== this.activeTheme) {
          this.setDomTheme(theme);
        }
        if (!this.onboardingChecked) {
          this.onboardingChecked = true;
          const settings = await invoke<AppSettingsDto>('get_settings');
          if (!settings.onboarding_completed && this.currentModal === null) {
            this.currentModal = 'wizard';
          }
        }
      } catch (e) {
        this.globalError = formatError(e);
      }
    },
    openSettingsModal(section: 'general' | 'security') {
      this.settingsSection = section;
      this.currentModal = 'settings';
    },
    async signOutAccount() {
      try {
        this.authState = await invoke<AuthStateDto>('switch_user_account', { userHash: null });
        this.refreshKey += 1;
        await this.refreshMeta();
      } catch (e) {
        this.globalError = formatError(e);
      }
    },
    async lockAppNow() {
      try {
        this.currentModal = null;
        this.asideOpen = false;
        this.lockState = await invoke<DeviceLockStateDto>('lock_app_now');
      } catch (e) {
        this.globalError = formatError(e);
      }
    },
    async onAppUnlocked(next: DeviceLockStateDto) {
      this.lockState = next;
      await this.refreshMeta();
    },
    onLockUpdated(next: DeviceLockStateDto) {
      this.lockState = next;
    },
    async onAccountUpdated(next: AuthStateDto) {
      this.authState = next;
      this.refreshKey += 1;
      await this.refreshMeta();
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
    scheduleRefreshMeta() {
      if (document.hidden) return;
      if (this.metaRefreshTimer !== null) {
        window.clearTimeout(this.metaRefreshTimer);
      }
      this.metaRefreshTimer = window.setTimeout(() => {
        this.metaRefreshTimer = null;
        if (!document.hidden) {
          void this.refreshMeta();
        }
      }, 300);
    },
    onVisibilityChange() {
      if (!document.hidden && this.appUnlocked) {
        this.scheduleRefreshMeta();
      }
    },
    onUserActivityPing() {
      if (!this.appUnlocked) return;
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
    async onWizardCompleted(payload?: { startTour?: boolean }) {
      this.onboardingChecked = true;
      this.currentModal = null;
      this.refreshKey += 1;
      await this.refreshMeta();
      if (payload?.startTour) {
        await this.startHowToUseTour();
      }
    },
    async startHowToUseTour() {
      this.currentModal = null;
      this.asideOpen = false;
      if (this.$route.path !== '/') {
        await this.$router.push('/');
      }
      this.$nextTick(() => {
        window.setTimeout(() => {
          this.tourOpen = true;
        }, 120);
      });
    },
  },
  async mounted() {
    try {
      const [theme, lock] = await Promise.all([
        invoke<ThemeId>('get_theme'),
        invoke<DeviceLockStateDto>('get_device_lock_state'),
      ]);
      this.setDomTheme(theme || 'void');
      this.lockState = lock;
    } catch (e) {
      this.globalError = formatError(e);
    }

    if (this.appUnlocked) {
      await this.refreshMeta();
    }
    try {
      const granted = await isPermissionGranted();
      if (!granted) {
        await requestPermission();
      }
    } catch {
      // Ignore if running on platform without plugin-notification permission prompt
    }
    this.unlistenUpdated = await listen('kronis-updated', () => {
      this.scheduleRefreshMeta();
    });
    document.addEventListener('visibilitychange', this.onVisibilityChange);
    this.unlistenAlert = await listen<BlockAlertDto | null>('kronis-block-alert', (ev) => {
      this.pendingAlert = ev.payload;
    });
    window.addEventListener('pointerdown', this.onUserActivityPing, { passive: true });
    window.addEventListener('keydown', this.onUserActivityPing, { passive: true });
    window.addEventListener('focus', this.onUserActivityPing);

    window.androidBackCallback = () => {
      if (this.tourOpen) {
        this.tourOpen = false;
        return false;
      }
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
    if (this.metaRefreshTimer !== null) {
      window.clearTimeout(this.metaRefreshTimer);
      this.metaRefreshTimer = null;
    }
    document.removeEventListener('visibilitychange', this.onVisibilityChange);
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
  height: 100dvh;
  overflow: hidden;
  background: var(--bg);
}

.workspace {
  flex: 1;
  min-width: 0;
  height: 100dvh;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.mobile-bottom-nav {
  display: flex;
  align-items: stretch;
  justify-content: center;
  gap: 0.35rem;
  flex-shrink: 0;
  background: var(--surface);
  border-top: 1px solid var(--border);
  padding: 0.35rem 0.75rem calc(0.35rem + env(safe-area-inset-bottom));
  z-index: 38;
}

.mob-nav-btn {
  flex: 1;
  max-width: 112px;
  min-width: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 2px;
  padding: 0.38rem 0.3rem;
  border-radius: 8px;
  text-decoration: none;
  color: var(--text-2);
  font-size: 10.5px;
  letter-spacing: 0.02em;
  transition: background 0.14s ease, color 0.14s ease;
}

.mob-nav-btn:hover {
  background: var(--surface-2);
  color: var(--text);
}

.mob-nav-btn.active {
  color: var(--accent-text);
  background: var(--accent-dim);
}

@media (max-width: 780px) {
  .mobile-bottom-nav {
    justify-content: space-around;
    gap: 0;
    padding: 0.25rem 0.25rem calc(0.25rem + env(safe-area-inset-bottom));
  }

  .mob-nav-btn {
    max-width: none;
    padding: 0.35rem 0.15rem;
    font-size: 9.5px;
  }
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
