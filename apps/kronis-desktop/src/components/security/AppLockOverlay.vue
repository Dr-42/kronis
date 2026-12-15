<template>
  <div class="lock-backdrop">
    <div class="lock-card">
      <div class="lock-avatar-wrap">
        <img
          v-if="avatarUrl && !avatarImgError"
          :src="avatarUrl"
          alt="User avatar"
          class="lock-avatar-img"
          referrerpolicy="no-referrer"
          @error="avatarImgError = true"
        />
        <div v-else class="lock-avatar-fallback">{{ initials }}</div>
      </div>

      <h2 class="serif-title lock-title">Kronis Locked</h2>
      <p class="lock-sub">{{ displayName || 'Local User' }} · This device</p>

      <div v-if="lockState.mode === 'password'" class="lock-body">
        <form @submit.prevent="submitPassword" class="lock-form">
          <input
            ref="pwInput"
            v-model="passwordInput"
            type="password"
            placeholder="Enter device password"
            autocomplete="current-password"
            :disabled="busy"
          />
          <button
            type="submit"
            class="btn btn-primary"
            :disabled="busy || !passwordInput"
          >
            {{ busy ? 'Checking...' : 'Unlock' }}
          </button>
        </form>
      </div>

      <div v-else-if="lockState.mode === 'pattern'" class="lock-body">
        <pattern-pad
          hint="Draw your unlock pattern"
          :autoClearOnComplete="true"
          :errorState="Boolean(errorMsg)"
          @update="onPatternUpdate"
          @complete="submitPattern"
        />
      </div>

      <div v-else-if="lockState.mode === 'biometrics'" class="lock-body">
        <p class="lock-bio-label">{{ lockState.biometrics_label }}</p>
        <button
          type="button"
          class="btn btn-primary"
          :disabled="busy"
          @click="triggerBiometrics"
        >
          {{ busy ? 'Waiting for verification...' : 'Unlock with Biometrics' }}
        </button>
      </div>

      <p v-if="errorMsg" class="lock-error">{{ errorMsg }}</p>
    </div>
  </div>
</template>

<script lang="ts">
import { defineComponent, type PropType } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import PatternPad from './PatternPad.vue';
import { DeviceLockStateDto, formatError } from '../../types';

interface AndroidSecurityBridge {
  isBiometricAvailable(): boolean;
  promptBiometricUnlock(reason: string, challengeNonce: string): void;
}

declare global {
  interface Window {
    KronisAndroidSecurity?: AndroidSecurityBridge;
    __onKronisAndroidBiometricResult?: (ok: boolean, errorMsg?: string) => void;
  }
}

export default defineComponent({
  name: 'AppLockOverlay',
  components: { PatternPad },
  props: {
    lockState: {
      type: Object as PropType<DeviceLockStateDto>,
      required: true,
    },
    displayName: {
      type: String,
      default: 'Local User',
    },
    avatarUrl: {
      type: String as PropType<string | null>,
      default: null,
    },
  },
  emits: ['unlocked'],
  data() {
    return {
      passwordInput: '',
      busy: false,
      errorMsg: '',
      avatarImgError: false,
    };
  },
  computed: {
    initials(): string {
      const clean = (this.displayName || 'K').trim();
      const parts = clean.split(/\s+/).filter(Boolean);
      if (parts.length >= 2) {
        return `${parts[0][0]}${parts[1][0]}`.toUpperCase();
      }
      return clean.slice(0, 2).toUpperCase() || 'K';
    },
  },
  methods: {
    onPatternUpdate() {
      if (this.errorMsg) {
        this.errorMsg = '';
      }
    },
    async submitPassword() {
      if (!this.passwordInput) return;
      this.busy = true;
      this.errorMsg = '';
      try {
        const next = await invoke<DeviceLockStateDto>('verify_device_unlock', {
          secret: this.passwordInput,
        });
        this.passwordInput = '';
        this.$emit('unlocked', next);
      } catch (e) {
        this.errorMsg = formatError(e);
      } finally {
        this.busy = false;
      }
    },
    async submitPattern(seq: string) {
      if (this.busy) return;
      this.busy = true;
      this.errorMsg = '';
      try {
        const next = await invoke<DeviceLockStateDto>('verify_device_unlock', {
          secret: seq,
        });
        this.$emit('unlocked', next);
      } catch (e) {
        this.errorMsg = formatError(e);
      } finally {
        this.busy = false;
      }
    },
    async triggerBiometrics() {
      if (this.busy) return;
      this.errorMsg = '';
      const androidBridge = window.KronisAndroidSecurity;
      if (androidBridge && typeof androidBridge.promptBiometricUnlock === 'function') {
        this.busy = true;
        let challengeNonce = '';
        try {
          challengeNonce = await invoke<string>('begin_android_biometric_challenge');
        } catch (e) {
          this.busy = false;
          this.errorMsg = formatError(e);
          return;
        }
        window.__onKronisAndroidBiometricResult = async (ok: boolean, msg?: string) => {
          try {
            if (!ok) {
              this.errorMsg = msg || 'Biometric unlock canceled or failed';
              return;
            }
            const next = await invoke<DeviceLockStateDto>('complete_android_biometric_unlock', {
              nonce: challengeNonce,
            });
            this.$emit('unlocked', next);
          } catch (e) {
            this.errorMsg = formatError(e);
          } finally {
            this.busy = false;
          }
        };
        androidBridge.promptBiometricUnlock(
          `Unlock ${this.displayName || 'Kronis'}`,
          challengeNonce
        );
        return;
      }

      this.busy = true;
      try {
        const next = await invoke<DeviceLockStateDto>('verify_device_unlock', {
          secret: null,
        });
        this.$emit('unlocked', next);
      } catch (e) {
        this.errorMsg = formatError(e);
      } finally {
        this.busy = false;
      }
    },
  },
  mounted() {
    if (this.lockState.mode === 'password') {
      this.$nextTick(() => {
        const input = this.$refs.pwInput as HTMLInputElement | undefined;
        input?.focus();
      });
    } else if (this.lockState.mode === 'biometrics') {
      this.$nextTick(() => {
        this.triggerBiometrics();
      });
    }
  },
  beforeUnmount() {
    if (window.__onKronisAndroidBiometricResult) {
      window.__onKronisAndroidBiometricResult = undefined;
    }
  },
});
</script>

<style scoped>
.lock-backdrop {
  position: fixed;
  inset: 0;
  z-index: 250;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 1rem;
  background: var(--bg);
  backdrop-filter: blur(22px);
}

.lock-card {
  width: 100%;
  max-width: 360px;
  padding: 1.75rem 1.5rem;
  border-radius: 18px;
  background: var(--surface);
  border: 1px solid var(--border);
  box-shadow: 0 24px 60px rgba(0, 0, 0, 0.45);
  display: flex;
  flex-direction: column;
  align-items: center;
  text-align: center;
}

.lock-avatar-wrap {
  margin-bottom: 0.75rem;
}

.lock-avatar-img,
.lock-avatar-fallback {
  width: 58px;
  height: 58px;
  border-radius: 50%;
  object-fit: cover;
  border: 2px solid var(--accent);
}

.lock-avatar-fallback {
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--surface-2);
  color: var(--accent);
  font-weight: 700;
  font-size: 1.15rem;
  letter-spacing: 0.04em;
}

.lock-title {
  margin: 0;
  font-size: 1.4rem;
  color: var(--text);
}

.lock-sub {
  margin: 0.25rem 0 1rem 0;
  font-size: 12px;
  color: var(--text-2);
}

.lock-body {
  width: 100%;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 0.75rem;
}

.lock-form {
  width: 100%;
  display: flex;
  flex-direction: column;
  gap: 0.65rem;
}

.lock-form input {
  width: 100%;
  text-align: center;
}

.lock-bio-label {
  font-size: 12px;
  color: var(--text-2);
  margin: 0;
}

.lock-error {
  margin: 0.85rem 0 0 0;
  font-size: 12px;
  color: var(--red);
}
</style>
