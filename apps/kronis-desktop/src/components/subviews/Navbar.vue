<template>
  <header class="topbar">
    <div class="topbar-left">
      <button type="button" class="icon-btn menu-btn" @click="$emit('toggleAside')" title="Menu">
        <menu-icon :size="18" />
      </button>
      <span class="route-title serif-title">{{ routeTitle }}</span>
    </div>

    <div class="topbar-right">
      <div ref="menuContainer" class="account-menu-anchor">
        <button
          type="button"
          class="account-pill-btn"
          :title="displayName"
          @click.stop="menuOpen = !menuOpen"
        >
          <span class="avatar-circle">
            <img
              v-if="avatarUrl && !avatarImgError"
              :src="avatarUrl"
              alt="Account"
              class="avatar-photo"
              referrerpolicy="no-referrer"
              @error="avatarImgError = true"
            />
            <span v-else class="avatar-initials">{{ initials }}</span>
          </span>
          <dots-vertical-icon :size="16" class="dots-icon" />
        </button>

        <div v-if="menuOpen" class="account-popover">
          <div class="popover-profile">
            <div class="avatar-circle avatar-md">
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
            <div class="popover-profile-meta">
              <strong>{{ displayName }}</strong>
              <span class="popover-sub">
                {{ email || (loggedIn ? 'Signed in' : 'Local profile') }}
              </span>
            </div>
          </div>

          <div class="popover-sep"></div>

          <button type="button" class="popover-item" @click="trigger('openAccountModal')">
            <account-circle-icon :size="16" />
            <span>{{ loggedIn ? 'Manage accounts' : 'Sign in with Google' }}</span>
          </button>

          <button type="button" class="popover-item" @click="trigger('openSecuritySettings')">
            <shield-icon :size="16" />
            <span>App lock</span>
            <span class="popover-tag">{{ lockLabel }}</span>
          </button>

          <button
            v-if="lockMode !== 'none'"
            type="button"
            class="popover-item"
            @click="trigger('lockNow')"
          >
            <lock-icon :size="16" />
            <span>Lock app now</span>
          </button>

          <button type="button" class="popover-item" @click="trigger('openSettings')">
            <cog-icon :size="16" />
            <span>Settings</span>
          </button>

          <button type="button" class="popover-item" @click="trigger('openThemeSelector')">
            <palette-icon :size="16" />
            <span>Theme</span>
            <span class="popover-tag">{{ activeTheme }}</span>
          </button>

          <button type="button" class="popover-item" @click="trigger('openMesh')">
            <lan-icon :size="16" />
            <span>Devices &amp; Sync</span>
          </button>

          <template v-if="loggedIn">
            <div class="popover-sep"></div>
            <button type="button" class="popover-item danger" @click="trigger('signOut')">
              <logout-icon :size="16" />
              <span>Sign out</span>
            </button>
          </template>
        </div>
      </div>
    </div>
  </header>
</template>

<script lang="ts">
import { defineComponent, type PropType } from 'vue';
import MenuIcon from 'vue-material-design-icons/Menu.vue';
import CogIcon from 'vue-material-design-icons/Cog.vue';
import PaletteIcon from 'vue-material-design-icons/Palette.vue';
import DotsVerticalIcon from 'vue-material-design-icons/DotsVertical.vue';
import AccountCircleIcon from 'vue-material-design-icons/AccountCircle.vue';
import ShieldIcon from 'vue-material-design-icons/Shield.vue';
import LockIcon from 'vue-material-design-icons/Lock.vue';
import LogoutIcon from 'vue-material-design-icons/Logout.vue';
import LanIcon from 'vue-material-design-icons/Lan.vue';
import { DeviceLockMode } from '../../types';

export default defineComponent({
  name: 'Navbar',
  components: {
    MenuIcon,
    CogIcon,
    PaletteIcon,
    DotsVerticalIcon,
    AccountCircleIcon,
    ShieldIcon,
    LockIcon,
    LogoutIcon,
    LanIcon,
  },
  props: {
    activeTheme: {
      type: String,
      required: true,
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
    'toggleAside',
    'openSettings',
    'openSecuritySettings',
    'openThemeSelector',
    'openAccountModal',
    'openMesh',
    'signOut',
    'lockNow',
  ],
  data() {
    return {
      menuOpen: false,
      avatarImgError: false,
    };
  },
  watch: {
    avatarUrl() {
      this.avatarImgError = false;
    },
  },
  computed: {
    routeTitle(): string {
      const map: Record<string, string> = {
        '/': 'Timeline',
        '/graph': 'Knowledge Graph',
        '/history': 'History',
        '/analysis': 'Analysis',
        '/fitness': 'Health & Fitness',
        '/mesh': 'Mesh & Telemetry',
      };
      return map[this.$route.path] || 'Kronis';
    },
    initials(): string {
      const clean = (this.displayName || 'DR').trim();
      const parts = clean.split(/\s+/).filter(Boolean);
      if (parts.length >= 2) {
        return `${parts[0][0]}${parts[1][0]}`.toUpperCase();
      }
      return clean.slice(0, 2).toUpperCase() || 'DR';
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
        | 'signOut'
        | 'lockNow'
    ) {
      this.menuOpen = false;
      this.$emit(eventName);
    },
    onDocClick(ev: MouseEvent) {
      if (!this.menuOpen) return;
      const box = this.$refs.menuContainer as HTMLElement | undefined;
      if (box && !box.contains(ev.target as Node)) {
        this.menuOpen = false;
      }
    },
    onDocKeydown(ev: KeyboardEvent) {
      if (ev.key === 'Escape' && this.menuOpen) {
        this.menuOpen = false;
      }
    },
  },
  mounted() {
    document.addEventListener('click', this.onDocClick);
    document.addEventListener('keydown', this.onDocKeydown);
  },
  beforeUnmount() {
    document.removeEventListener('click', this.onDocClick);
    document.removeEventListener('keydown', this.onDocKeydown);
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
  z-index: 40;
}

.topbar-left,
.topbar-right {
  display: flex;
  align-items: center;
  gap: 0.55rem;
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

.account-menu-anchor {
  position: relative;
}

.account-pill-btn {
  display: inline-flex;
  align-items: center;
  gap: 0.25rem;
  padding: 2px 6px 2px 2px;
  border-radius: 999px;
  border: 1px solid var(--border-2);
  background: var(--surface-2);
  color: var(--text);
  cursor: pointer;
  transition: border-color 120ms ease, background 120ms ease;
}

.account-pill-btn:hover {
  border-color: var(--accent);
}

.avatar-circle {
  width: 28px;
  height: 28px;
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

.avatar-circle.avatar-md {
  width: 36px;
  height: 36px;
}

.avatar-photo {
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.avatar-initials {
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0.03em;
}

.dots-icon {
  color: var(--text-2);
  display: inline-flex;
}

.account-popover {
  position: absolute;
  top: calc(100% + 8px);
  right: 0;
  width: 248px;
  padding: 0.45rem;
  border-radius: 12px;
  background: var(--surface);
  border: 1px solid var(--border);
  box-shadow: 0 18px 40px rgba(0, 0, 0, 0.45);
  display: flex;
  flex-direction: column;
  gap: 0.15rem;
  z-index: 80;
}

.popover-profile {
  display: flex;
  align-items: center;
  gap: 0.65rem;
  padding: 0.45rem 0.5rem;
}

.popover-profile-meta {
  display: flex;
  flex-direction: column;
  min-width: 0;
  font-size: 12px;
}

.popover-sub {
  font-size: 11px;
  color: var(--text-2);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.popover-sep {
  height: 1px;
  background: var(--border);
  margin: 0.25rem 0;
}

.popover-item {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 0.6rem;
  padding: 0.5rem 0.6rem;
  border: none;
  border-radius: 8px;
  background: transparent;
  color: var(--text);
  font-size: 12px;
  text-align: left;
  cursor: pointer;
}

.popover-item:hover {
  background: var(--surface-2);
}

.popover-item.danger {
  color: var(--red);
}

.popover-tag {
  margin-left: auto;
  font-size: 10px;
  padding: 0.12rem 0.45rem;
  border-radius: 999px;
  background: var(--surface-2);
  border: 1px solid var(--border);
  color: var(--text-2);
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
