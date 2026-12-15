<template>
  <aside class="sidenav" :class="{ open: isOpen }">
    <div class="sidenav-logo">
      <span class="logo-icon">◈</span>
      <span class="logo-text">kronis</span>
      <button type="button" class="close-drawer-btn" @click="$emit('closeAside')" title="Close">
        ×
      </button>
    </div>

    <div class="nav-sections" data-tour="sidebar-prefs">
      <div class="menu-group-label">Preferences</div>

      <button type="button" class="nav-item" @click="trigger('openSettings')">
        <cog-icon :size="16" />
        <span>Settings</span>
      </button>

      <button type="button" class="nav-item" @click="trigger('openThemeSelector')">
        <palette-icon :size="16" />
        <span>Theme</span>
        <span class="nav-tag">{{ activeTheme }}</span>
      </button>

      <button type="button" class="nav-item" @click="trigger('openSecuritySettings')">
        <shield-icon :size="16" />
        <span>App lock</span>
        <span class="nav-tag">{{ lockLabel }}</span>
      </button>

      <button
        v-if="lockMode !== 'none'"
        type="button"
        class="nav-item"
        @click="trigger('lockNow')"
      >
        <lock-icon :size="16" />
        <span>Lock app now</span>
      </button>

      <button type="button" class="nav-item" @click="trigger('openMesh')">
        <lan-icon :size="16" />
        <span>Devices &amp; Sync</span>
      </button>

      <button type="button" class="nav-item" @click="trigger('openWizard')">
        <replay-icon :size="16" />
        <span>Replay Onboarding</span>
      </button>

      <button type="button" class="nav-item" @click="trigger('openTour')">
        <compass-outline-icon :size="16" />
        <span>How to Use</span>
      </button>
    </div>

    <div class="nav-footer">
      <div class="footer-status">
        <span class="status-dot" :class="{ offline: !crsqliteLoaded }"></span>
        <span>{{ crsqliteLoaded ? 'cr-sqlite active' : 'local sqlite' }}</span>
      </div>

      <div class="sidebar-account-card">
        <div class="avatar-circle">
          <img
            v-if="avatarUrl && !avatarImgError"
            :src="avatarUrl"
            alt="Account"
            class="avatar-photo"
            referrerpolicy="no-referrer"
            @error="avatarImgError = true"
          />
          <span v-else class="avatar-initials">{{ initials }}</span>
        </div>
        <div class="account-meta">
          <strong class="account-name">{{ displayName }}</strong>
          <span class="account-sub">
            {{ email || (loggedIn ? 'Signed in' : 'Local profile') }}
          </span>
        </div>
      </div>

      <div class="account-actions">
        <button type="button" class="nav-item compact" @click="trigger('openAccountModal')">
          <account-circle-icon :size="15" />
          <span>{{ loggedIn ? 'Manage accounts' : 'Sign in with Google' }}</span>
        </button>

        <button
          v-if="loggedIn"
          type="button"
          class="nav-item compact danger"
          @click="trigger('signOut')"
        >
          <logout-icon :size="15" />
          <span>Sign out</span>
        </button>
      </div>
    </div>
  </aside>
</template>

<script lang="ts">
import { defineComponent, type PropType } from 'vue';
import CogIcon from 'vue-material-design-icons/Cog.vue';
import PaletteIcon from 'vue-material-design-icons/Palette.vue';
import AccountCircleIcon from 'vue-material-design-icons/AccountCircle.vue';
import ShieldIcon from 'vue-material-design-icons/Shield.vue';
import LockIcon from 'vue-material-design-icons/Lock.vue';
import LogoutIcon from 'vue-material-design-icons/Logout.vue';
import LanIcon from 'vue-material-design-icons/Lan.vue';
import ReplayIcon from 'vue-material-design-icons/Replay.vue';
import CompassOutlineIcon from 'vue-material-design-icons/CompassOutline.vue';
import { DeviceLockMode } from '../../types';

export default defineComponent({
  name: 'AsideMenu',
  components: {
    CogIcon,
    PaletteIcon,
    AccountCircleIcon,
    ShieldIcon,
    LockIcon,
    LogoutIcon,
    LanIcon,
    ReplayIcon,
    CompassOutlineIcon,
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
    activeTheme: {
      type: String,
      default: 'void',
    },
    displayName: {
      type: String,
      default: 'Local User',
    },
    email: {
      type: String as PropType<string | null>,
      default: null,
    },
    avatarUrl: {
      type: String as PropType<string | null>,
      default: null,
    },
    loggedIn: {
      type: Boolean,
      default: false,
    },
    lockMode: {
      type: String as PropType<DeviceLockMode>,
      default: 'none',
    },
  },
  emits: [
    'closeAside',
    'openSettings',
    'openSecuritySettings',
    'openThemeSelector',
    'openAccountModal',
    'openMesh',
    'openWizard',
    'openTour',
    'signOut',
    'lockNow',
  ],
  data() {
    return {
      avatarImgError: false,
    };
  },
  watch: {
    avatarUrl() {
      this.avatarImgError = false;
    },
  },
  computed: {
    initials(): string {
      const clean = (this.displayName || 'LU').trim();
      const parts = clean.split(/\s+/).filter(Boolean);
      if (parts.length >= 2) {
        return `${parts[0][0]}${parts[1][0]}`.toUpperCase();
      }
      return clean.slice(0, 2).toUpperCase() || 'LU';
    },
    lockLabel(): string {
      const map: Record<string, string> = {
        none: 'Off',
        password: 'Password',
        pattern: 'Pattern',
        biometrics: 'Biometric',
      };
      return map[this.lockMode] || 'Off';
    },
  },
  methods: {
    trigger(
      eventName:
        | 'openSettings'
        | 'openSecuritySettings'
        | 'openThemeSelector'
        | 'openAccountModal'
        | 'openMesh'
        | 'openWizard'
        | 'openTour'
        | 'signOut'
        | 'lockNow'
    ) {
      this.$emit(eventName);
      this.$emit('closeAside');
    },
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
  height: 100dvh;
  overflow: hidden;
  transition: transform 0.2s ease, background 0.25s ease;
  z-index: 40;
}

.sidenav-logo {
  display: flex;
  align-items: center;
  gap: 0.6rem;
  height: 50px;
  padding: 0 1.05rem;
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

.close-drawer-btn {
  display: none;
  margin-left: auto;
  width: 28px;
  height: 28px;
  border-radius: 6px;
  border: 1px solid var(--border);
  background: transparent;
  color: var(--text-2);
  font-size: 18px;
  line-height: 1;
  cursor: pointer;
}

.nav-sections {
  flex: 1;
  padding: 0.75rem 0.55rem;
  display: flex;
  flex-direction: column;
  gap: 4px;
  overflow-y: auto;
}

.menu-group-label {
  padding: 0.2rem 0.65rem 0.35rem;
  font-size: 10px;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.08em;
  color: var(--text-3);
}

.nav-item {
  width: 100%;
  border: none;
  background: transparent;
  text-align: left;
  cursor: pointer;
  display: flex;
  align-items: center;
  gap: 0.6rem;
  padding: 0.58rem 0.7rem;
  border-radius: 6px;
  color: var(--text-2);
  font-family: inherit;
  font-size: 12px;
  transition: background 0.15s, color 0.15s;
}

.nav-item:hover {
  background: var(--surface-2);
  color: var(--text);
}

.nav-item.compact {
  padding: 0.45rem 0.55rem;
  font-size: 11.5px;
}

.nav-item.danger {
  color: var(--red);
}

.nav-tag {
  margin-left: auto;
  font-size: 10px;
  padding: 0.1rem 0.42rem;
  border-radius: 999px;
  background: var(--surface-2);
  border: 1px solid var(--border);
  color: var(--text-2);
}

.nav-footer {
  padding: 0.75rem 0.7rem calc(0.8rem + env(safe-area-inset-bottom));
  border-top: 1px solid var(--border);
  display: flex;
  flex-direction: column;
  gap: 0.55rem;
  background: var(--surface);
}

.footer-status {
  display: flex;
  align-items: center;
  gap: 0.45rem;
  padding: 0 0.25rem;
  font-size: 10.5px;
  color: var(--text-3);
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

.sidebar-account-card {
  display: flex;
  align-items: center;
  gap: 0.55rem;
  padding: 0.5rem 0.55rem;
  border-radius: 8px;
  border: 1px solid var(--border);
  background: var(--surface-2);
}

.avatar-circle {
  width: 30px;
  height: 30px;
  border-radius: 50%;
  overflow: hidden;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  background: rgba(124, 108, 255, 0.2);
  color: var(--accent);
  border: 1px solid var(--accent);
  flex-shrink: 0;
}

.avatar-photo {
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.avatar-initials {
  font-size: 11px;
  font-weight: 700;
}

.account-meta {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.account-name {
  font-size: 12px;
  color: var(--text);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.account-sub {
  font-size: 10.5px;
  color: var(--text-3);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.account-actions {
  display: flex;
  flex-direction: column;
  gap: 2px;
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
  .close-drawer-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
}
</style>
