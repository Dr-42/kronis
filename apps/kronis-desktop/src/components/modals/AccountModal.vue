<template>
  <div class="modal-overlay" @click.self="$emit('close')">
    <div class="modal-card">
      <div class="modal-head">
        <h3 class="serif-title">Accounts</h3>
        <button type="button" class="icon-close" @click="$emit('close')">✕</button>
      </div>

      <div v-if="authState" class="active-profile-card">
        <div class="avatar-lg-wrap">
          <img
            v-if="authState.active_avatar_url && !activeAvatarError"
            :src="authState.active_avatar_url"
            alt="Account picture"
            class="avatar-img avatar-lg"
            referrerpolicy="no-referrer"
            @error="activeAvatarError = true"
          />
          <div v-else class="avatar-fallback avatar-lg">
            {{ initialsFor(authState.active_display_name) }}
          </div>
        </div>
        <div class="active-profile-meta">
          <strong>{{ authState.active_display_name }}</strong>
          <span class="profile-sub">
            {{ authState.active_email || 'Local device profile' }}
          </span>
        </div>
        <button
          v-if="authState.logged_in"
          type="button"
          class="btn btn-sm"
          :disabled="busy"
          @click="signOut"
        >
          Sign out
        </button>
      </div>

      <div class="google-signin-block">
        <button
          type="button"
          class="btn btn-primary google-btn"
          :disabled="busy"
          @click="onClickGoogleSignIn"
        >
          <span class="g-dot">G</span>
          {{ busy ? 'Opening Google Sign-In...' : 'Continue with Google' }}
        </button>

        <details
          v-if="showClientSetup || !authState?.oauth_client_id_configured"
          :open="showClientSetup"
          class="client-setup-drawer"
        >
          <summary @click.prevent="showClientSetup = !showClientSetup">
            {{
              authState?.oauth_client_id_configured
                ? 'Google OAuth configuration'
                : 'First-time Google sign-in setup'
            }}
          </summary>
          <div class="drawer-body">
            <label>Desktop OAuth Client ID</label>
            <input
              type="text"
              v-model="oauthClientId"
              placeholder="12345-abc.apps.googleusercontent.com"
            />
            <label>Client Secret (optional)</label>
            <input
              type="password"
              v-model="oauthClientSecret"
              placeholder="Optional for Desktop PKCE"
            />
            <button
              type="button"
              class="btn btn-primary btn-sm"
              :disabled="busy || !oauthClientId.trim()"
              @click="startGoogleSignIn"
            >
              Launch Google Consent
            </button>
          </div>
        </details>

        <div v-if="pendingOAuthUrl || authState?.pending_auth" class="pending-oauth">
          <p class="pending-hint">
            Finish signing in on your browser.
            <a
              v-if="pendingOAuthUrl"
              :href="pendingOAuthUrl"
              target="_blank"
              rel="noreferrer"
            >
              Open Google again ↗
            </a>
          </p>
          <div class="inline-row">
            <input
              type="text"
              v-model="manualCallbackInput"
              placeholder="Paste redirect URL if browser didn't return automatically"
            />
            <button
              type="button"
              class="btn btn-sm"
              :disabled="busy || !manualCallbackInput.trim()"
              @click="finishManualOAuth"
            >
              Verify
            </button>
          </div>
        </div>
      </div>

      <div v-if="authState" class="account-section">
        <div class="section-label">Switch Profile on This Device</div>
        <div class="account-list">
          <div class="account-row" :class="{ active: !authState.active_user_hash }">
            <div class="account-row-left">
              <div class="avatar-fallback avatar-sm">LU</div>
              <div class="account-row-text">
                <strong>Local Profile (Default)</strong>
                <span class="profile-sub">Offline personal profile</span>
              </div>
            </div>
            <span v-if="!authState.active_user_hash" class="badge badge-green">Active</span>
            <button
              v-else
              type="button"
              class="btn btn-sm"
              :disabled="busy"
              @click="switchAccount(null)"
            >
              Switch
            </button>
          </div>

          <div
            v-for="acc in authState.accounts"
            :key="acc.user_hash"
            class="account-row"
            :class="{ active: acc.is_active }"
          >
            <div class="account-row-left">
              <img
                v-if="acc.avatar_url"
                :src="acc.avatar_url"
                alt=""
                class="avatar-img avatar-sm"
                referrerpolicy="no-referrer"
              />
              <div v-else class="avatar-fallback avatar-sm">
                {{ initialsFor(acc.display_name || acc.email || 'U') }}
              </div>
              <div class="account-row-text">
                <strong>{{ acc.display_name || acc.email || 'User' }}</strong>
                <span class="profile-sub">
                  {{ acc.email || 'Local isolated profile' }}
                </span>
              </div>
            </div>
            <div class="account-row-actions">
              <span v-if="acc.is_active" class="badge badge-green">Active</span>
              <button
                v-else
                type="button"
                class="btn btn-sm"
                :disabled="busy"
                @click="switchAccount(acc.user_hash)"
              >
                Switch
              </button>
              <button
                v-if="!acc.is_active"
                type="button"
                class="btn btn-danger btn-sm"
                :disabled="busy"
                @click="removeAccount(acc.user_hash)"
              >
                Remove
              </button>
            </div>
          </div>
        </div>

        <div class="inline-row add-local-row">
          <input
            type="text"
            v-model="newOfflineName"
            placeholder="Add another local profile name..."
            @keyup.enter="addOfflineProfile"
          />
          <button
            type="button"
            class="btn btn-sm"
            :disabled="busy || !newOfflineName.trim()"
            @click="addOfflineProfile"
          >
            Add
          </button>
        </div>
      </div>

      <p v-if="statusMsg" class="status-ok">{{ statusMsg }}</p>
      <p v-if="errorMsg" class="status-err">{{ errorMsg }}</p>

      <div class="modal-actions">
        <button type="button" class="btn" @click="$emit('close')">Done</button>
      </div>
    </div>
  </div>
</template>

<script lang="ts">
import { defineComponent } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { AuthStateDto, StartOAuthResultDto, formatError } from '../../types';

export default defineComponent({
  name: 'AccountModal',
  emits: ['close', 'updated'],
  data() {
    return {
      authState: null as AuthStateDto | null,
      oauthClientId: '',
      oauthClientSecret: '',
      showClientSetup: false,
      pendingOAuthUrl: '',
      manualCallbackInput: '',
      newOfflineName: '',
      busy: false,
      statusMsg: '',
      errorMsg: '',
      activeAvatarError: false,
    };
  },
  methods: {
    initialsFor(name: string): string {
      const clean = (name || 'U').trim();
      const parts = clean.split(/\s+/).filter(Boolean);
      if (parts.length >= 2) {
        return `${parts[0][0]}${parts[1][0]}`.toUpperCase();
      }
      return clean.slice(0, 2).toUpperCase() || 'U';
    },
    async loadAuth() {
      try {
        const res = await invoke<AuthStateDto>('get_auth_state');
        this.authState = res;
        this.activeAvatarError = false;
        if (!this.oauthClientId && res.oauth_client_id) {
          this.oauthClientId = res.oauth_client_id;
        }
      } catch (e) {
        this.errorMsg = formatError(e);
      }
    },
    onClickGoogleSignIn() {
      if (this.oauthClientId.trim() || this.authState?.oauth_client_id_configured) {
        this.startGoogleSignIn();
      } else {
        this.showClientSetup = true;
      }
    },
    async startGoogleSignIn() {
      this.busy = true;
      this.errorMsg = '';
      this.statusMsg = '';
      try {
        const res = await invoke<StartOAuthResultDto>('start_google_oauth', {
          clientId: this.oauthClientId.trim() || null,
          clientSecret: this.oauthClientSecret.trim() || null,
        });
        this.pendingOAuthUrl = res.auth_url;
        this.statusMsg = res.browser_opened
          ? 'Browser opened for Google sign-in.'
          : 'Open the Google link below to complete sign-in.';
        await this.loadAuth();
      } catch (e) {
        this.errorMsg = formatError(e);
        this.showClientSetup = true;
      } finally {
        this.busy = false;
      }
    },
    async finishManualOAuth() {
      this.busy = true;
      this.errorMsg = '';
      try {
        const res = await invoke<AuthStateDto>('complete_google_oauth_manual', {
          callbackInput: this.manualCallbackInput.trim(),
        });
        this.authState = res;
        this.pendingOAuthUrl = '';
        this.manualCallbackInput = '';
        this.statusMsg = `Signed in as ${res.active_display_name}`;
        this.$emit('updated', res);
      } catch (e) {
        this.errorMsg = formatError(e);
      } finally {
        this.busy = false;
      }
    },
    async addOfflineProfile() {
      const name = this.newOfflineName.trim();
      if (!name) return;
      this.busy = true;
      this.errorMsg = '';
      try {
        const res = await invoke<AuthStateDto>('create_offline_user', {
          displayName: name,
          handle: null,
        });
        this.authState = res;
        this.newOfflineName = '';
        this.statusMsg = `Switched to ${res.active_display_name}`;
        this.$emit('updated', res);
      } catch (e) {
        this.errorMsg = formatError(e);
      } finally {
        this.busy = false;
      }
    },
    async switchAccount(userHash: string | null) {
      this.busy = true;
      this.errorMsg = '';
      try {
        const res = await invoke<AuthStateDto>('switch_user_account', { userHash });
        this.authState = res;
        this.activeAvatarError = false;
        this.statusMsg = `Switched to ${res.active_display_name}`;
        this.$emit('updated', res);
      } catch (e) {
        this.errorMsg = formatError(e);
      } finally {
        this.busy = false;
      }
    },
    async signOut() {
      await this.switchAccount(null);
    },
    async removeAccount(userHash: string) {
      this.busy = true;
      this.errorMsg = '';
      try {
        const res = await invoke<AuthStateDto>('remove_user_account', { userHash });
        this.authState = res;
        this.$emit('updated', res);
      } catch (e) {
        this.errorMsg = formatError(e);
      } finally {
        this.busy = false;
      }
    },
  },
  mounted() {
    this.loadAuth();
  },
});
</script>

<style scoped>
.modal-overlay {
  position: fixed;
  inset: 0;
  background: rgba(5, 7, 11, 0.72);
  backdrop-filter: blur(8px);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 120;
  padding: 1rem;
}

.modal-card {
  width: 100%;
  max-width: 460px;
  max-height: 88vh;
  overflow-y: auto;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 14px;
  padding: 1.25rem;
  display: flex;
  flex-direction: column;
  gap: 0.9rem;
}

.modal-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.modal-head h3 {
  margin: 0;
  font-size: 1.25rem;
}

.icon-close {
  background: transparent;
  border: none;
  color: var(--text-2);
  font-size: 1rem;
  cursor: pointer;
}

.active-profile-card {
  display: flex;
  align-items: center;
  gap: 0.85rem;
  padding: 0.75rem;
  border-radius: 12px;
  background: var(--surface-2);
  border: 1px solid var(--border);
}

.avatar-img,
.avatar-fallback {
  border-radius: 50%;
  object-fit: cover;
  flex-shrink: 0;
}

.avatar-lg {
  width: 46px;
  height: 46px;
}

.avatar-sm {
  width: 32px;
  height: 32px;
  font-size: 11px;
}

.avatar-fallback {
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgba(124, 108, 255, 0.18);
  color: var(--accent);
  font-weight: 700;
  border: 1px solid var(--accent);
}

.active-profile-meta {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
}

.profile-sub {
  font-size: 11px;
  color: var(--text-2);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.google-signin-block {
  display: flex;
  flex-direction: column;
  gap: 0.55rem;
}

.google-btn {
  width: 100%;
  justify-content: center;
  gap: 0.5rem;
  font-weight: 600;
}

.g-dot {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 18px;
  height: 18px;
  border-radius: 50%;
  background: rgba(255, 255, 255, 0.22);
  font-weight: 800;
  font-size: 11px;
}

.client-setup-drawer {
  border: 1px solid var(--border);
  border-radius: 10px;
  padding: 0.5rem 0.7rem;
  background: var(--surface-2);
  font-size: 12px;
}

.client-setup-drawer summary {
  cursor: pointer;
  color: var(--text-2);
}

.drawer-body {
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
  margin-top: 0.6rem;
}

.drawer-body label {
  font-size: 11px;
  color: var(--text-2);
}

.pending-oauth {
  padding: 0.6rem;
  border-radius: 10px;
  border: 1px dashed var(--accent);
  background: rgba(124, 108, 255, 0.08);
  font-size: 12px;
}

.pending-hint {
  margin: 0 0 0.45rem 0;
  color: var(--text-2);
}

.pending-hint a {
  color: var(--accent);
  margin-left: 0.35rem;
}

.account-section {
  display: flex;
  flex-direction: column;
  gap: 0.55rem;
}

.account-list {
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
}

.account-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  padding: 0.5rem 0.65rem;
  border-radius: 10px;
  border: 1px solid var(--border);
  background: var(--surface-2);
}

.account-row.active {
  border-color: var(--accent);
}

.account-row-left {
  display: flex;
  align-items: center;
  gap: 0.6rem;
  min-width: 0;
}

.account-row-text {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.account-row-actions,
.inline-row {
  display: flex;
  align-items: center;
  gap: 0.4rem;
}

.inline-row input {
  flex: 1;
}

.status-ok {
  font-size: 12px;
  color: var(--green);
  margin: 0;
}

.status-err {
  font-size: 12px;
  color: var(--red);
  margin: 0;
}

.modal-actions {
  display: flex;
  justify-content: flex-end;
}
</style>
