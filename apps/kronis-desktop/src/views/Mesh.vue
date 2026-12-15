<template>
  <div class="mesh-view">
    <error-display v-if="errorText" :errorText="errorText" @dismiss="errorText = ''" />

    <div class="panel-header">
      <div>
        <h1 class="panel-title">Mesh &amp; Telemetry</h1>
        <div class="header-meta">Local-first cr-sqlite node &amp; TCP :11210 hub</div>
      </div>

      <button type="button" class="btn btn-sm" @click="loadMesh">Refresh</button>
    </div>

    <div v-if="meshInfo" class="mesh-content">
      <div class="info-grid">
        <div class="card info-card">
          <div class="info-label">cr-sqlite Status</div>
          <div class="info-value">
            <span class="badge" :class="meshInfo.crsqlite_loaded ? 'badge-green' : 'badge-accent'">
              {{ meshInfo.crsqlite_loaded ? 'CRDT Active' : 'Local SQLite Fallback' }}
            </span>
          </div>
          <div class="info-sub" v-if="meshInfo.db_version !== null">
            db_version: {{ meshInfo.db_version }}
          </div>
        </div>

        <div class="card info-card">
          <div class="info-label">Space &amp; Owner</div>
          <div class="info-value mono">{{ meshInfo.space }} · {{ meshInfo.owner }}</div>
          <div class="info-sub">Local-first capability boundary</div>
        </div>

        <div class="card info-card">
          <div class="info-label">Ed25519 Node Identity</div>
          <div class="info-value mono">{{ meshInfo.node_id.slice(0, 20) }}…</div>
          <div class="info-sub mono" v-if="meshInfo.site_id_hex">
            site_id: {{ meshInfo.site_id_hex.slice(0, 16) }}…
          </div>
          <div class="info-sub mono">
            sync: {{ meshInfo.live.sync_running ? meshInfo.live.sync_addr : 'offline' }} ·
            {{ meshInfo.live.device_name }} ({{ meshInfo.live.device_kind }})
          </div>
        </div>

        <div class="card info-card">
          <div class="info-label">SQLite Store</div>
          <div class="info-value mono path-val">{{ meshInfo.db_path }}</div>
        </div>
      </div>

      <div class="card">
        <div class="section-label">Account &amp; Sync Identity</div>
        <div v-if="authState" class="account-summary-row">
          <div class="account-summary-left">
            <img
              v-if="authState.active_avatar_url"
              :src="authState.active_avatar_url"
              alt="Profile"
              class="mesh-avatar-img"
              referrerpolicy="no-referrer"
            />
            <div v-else class="mesh-avatar-fallback">
              {{ (authState.active_display_name || 'K').slice(0, 2).toUpperCase() }}
            </div>
            <div>
              <strong>{{ authState.active_display_name }}</strong>
              <div class="info-sub">
                {{ authState.active_email || 'Local device profile' }}
              </div>
            </div>
          </div>
          <div class="peer-actions">
            <button type="button" class="btn btn-primary btn-sm" @click="accountModalOpen = true">
              Manage Accounts
            </button>
          </div>
        </div>

        <details class="adv-oauth-details" style="margin-top: 0.75rem">
          <summary class="info-sub" style="cursor: pointer">
            Advanced: Google OAuth &amp; Multi-User Space Details
          </summary>

          <div v-if="authState" class="auth-summary" style="margin-top: 0.65rem">
            <div class="peer-main" style="flex-wrap: wrap">
              <span class="badge" :class="authState.logged_in ? 'badge-green' : 'badge-accent'">
                {{ authState.logged_in ? 'SIGNED IN' : 'LOCAL DEFAULT' }}
              </span>
              <span class="badge">space: {{ authState.active_space }}</span>
              <span v-if="authState.active_user_hash" class="badge mono">
                uid: {{ authState.active_user_hash.slice(0, 12) }}…
              </span>
            </div>
            <p class="hub-desc" style="margin-top: 0.4rem">
              Each Google or local user gets an isolated CRDT space (<code>u-&lt;sha256_sub&gt;</code>)
              so multiple users can share one Kronis server/mesh without mixing personal logs.
            </p>
          </div>

          <div class="row-input" style="margin-top: 0.55rem; margin-bottom: 0.6rem">
            <input
              type="text"
              v-model="oauthClientId"
              placeholder="Google OAuth Desktop Client ID (*.apps.googleusercontent.com)"
            />
            <input
              type="password"
              v-model="oauthClientSecret"
              placeholder="Client Secret (optional for Desktop PKCE)"
            />
            <button
              type="button"
              class="btn btn-primary"
              :disabled="authBusy || !oauthClientId.trim()"
              @click="beginGoogleOAuth"
            >
              {{ authBusy ? 'Waiting...' : 'Sign in with Google' }}
            </button>
          </div>

          <div v-if="pendingOAuthUrl || authState?.pending_auth" class="oauth-pending-box">
            <p class="hub-desc" style="margin-bottom: 0.4rem">
              Waiting for Google loopback callback at
              <code>{{ pendingRedirectUri || authState?.pending_auth?.redirect_uri }}</code>.
              <a v-if="pendingOAuthUrl" :href="pendingOAuthUrl" target="_blank" rel="noreferrer" class="oauth-link">
                Open Consent URL ↗
              </a>
            </p>
            <div class="row-input">
              <input
                type="text"
                v-model="manualCallbackInput"
                placeholder="Optional: paste callback URL or ?code=... if browser redirect didn't auto-close"
              />
              <button
                type="button"
                class="btn"
                :disabled="authBusy || !manualCallbackInput.trim()"
                @click="finishManualOAuth"
              >
                Finish Login
              </button>
            </div>
          </div>

          <div class="row-input" style="margin-top: 0.6rem; margin-bottom: 0.75rem">
            <input
              type="text"
              v-model="newOfflineUserName"
              placeholder="Add offline isolated user (e.g. Alice)"
            />
            <button
              type="button"
              class="btn"
              :disabled="authBusy || !newOfflineUserName.trim()"
              @click="addOfflineUser"
            >
              Add Local User
            </button>
          </div>

          <div v-if="authState" class="peer-list">
            <div class="peer-row">
              <div class="peer-main">
                <span class="badge">DEFAULT</span>
                <strong>Local Profile</strong>
                <span class="mono peer-addr">space: private</span>
              </div>
              <div class="peer-actions">
                <button
                  v-if="authState.active_user_hash"
                  type="button"
                  class="btn btn-sm"
                  :disabled="authBusy"
                  @click="switchAccount(null)"
                >
                  Switch
                </button>
                <span v-else class="badge badge-green">ACTIVE</span>
              </div>
            </div>

            <div v-for="acc in authState.accounts" :key="acc.user_hash" class="peer-row">
              <div class="peer-main" style="flex-wrap: wrap">
                <span class="badge" :class="acc.auth_provider === 'google_oauth' ? 'badge-accent' : ''">
                  {{ acc.auth_provider === 'google_oauth' ? 'GOOGLE' : 'OFFLINE' }}
                </span>
                <strong>{{ acc.display_name || acc.email || acc.space_id }}</strong>
                <span v-if="acc.email" class="info-sub">{{ acc.email }}</span>
                <span class="mono peer-addr">space: {{ acc.space_id }}</span>
              </div>
              <div class="peer-actions">
                <span v-if="acc.is_active" class="badge badge-green">ACTIVE</span>
                <button
                  v-else
                  type="button"
                  class="btn btn-sm"
                  :disabled="authBusy"
                  @click="switchAccount(acc.user_hash)"
                >
                  Switch
                </button>
                <button
                  type="button"
                  class="btn btn-danger btn-sm"
                  :disabled="authBusy"
                  @click="removeAccount(acc.user_hash)"
                >
                  Remove
                </button>
              </div>
            </div>
          </div>
          <p v-if="authNotice" class="save-ok">{{ authNotice }}</p>
        </details>
      </div>

      <div class="card">
        <div class="section-label">Active Devices &amp; Notification Priority</div>
        <div v-if="meshInfo.live.devices.length === 0" class="empty-msg">
          No active devices recorded yet.
        </div>
        <div v-else class="peer-list">
          <div v-for="d in meshInfo.live.devices" :key="d.device_id" class="peer-row">
            <div class="peer-main">
              <span class="badge" :class="d.is_priority ? 'badge-accent' : ''">
                {{ d.is_priority ? 'PRIORITY' : d.device_kind.toUpperCase() }}
              </span>
              <strong>{{ d.device_name }}</strong>
              <span v-if="d.is_self" class="badge badge-green">THIS DEVICE</span>
            </div>
            <span class="mono peer-addr">{{ new Date(d.last_active_ms).toLocaleTimeString() }}</span>
          </div>
        </div>
      </div>

      <div class="card">
        <div class="section-label">Pair New Device (Signed LAN Invite)</div>
        <p class="hub-desc">
          Generate a signed <code>kronis://pair?...</code> invite on one device and paste it on another
          to auto-configure peer sync and allowlist its Ed25519 key without manual IP/pubkey setup.
        </p>

        <div class="peer-actions" style="margin-bottom: 0.65rem; flex-wrap: wrap">
          <button
            type="button"
            class="btn btn-primary btn-sm"
            :disabled="pairingBusy"
            @click="generatePairingInvite"
          >
            {{ pairingBusy ? 'Working...' : 'Generate Pairing Invite' }}
          </button>
          <span v-if="generatedInvite" class="info-sub">
            Expires {{ new Date(generatedInvite.payload.expires_at_ms).toLocaleTimeString() }} ·
            Hub: <code>{{ generatedInvite.payload.hub_addrs[0] || hubAddr }}</code>
          </span>
        </div>

        <div v-if="generatedInvite" class="oauth-pending-box" style="margin-bottom: 0.75rem">
          <div class="row-input">
            <input
              type="text"
              readonly
              :value="generatedInvite.invite_uri"
              class="mono"
              @focus="($event.target as HTMLInputElement).select()"
            />
            <button type="button" class="btn btn-sm" @click="copyInviteUri">
              {{ inviteCopied ? 'Copied!' : 'Copy Invite' }}
            </button>
          </div>
        </div>

        <div class="row-input">
          <input
            type="text"
            v-model="pairInput"
            placeholder="Paste kronis://pair?... invite URI or JSON here"
          />
          <input
            type="text"
            v-model="pairLabel"
            placeholder="Optional label (e.g. Phone or Laptop)"
          />
          <button
            type="button"
            class="btn btn-primary"
            :disabled="pairingBusy || !pairInput.trim()"
            @click="acceptPairingInvite"
          >
            Pair &amp; Sync
          </button>
        </div>
        <p v-if="pairNotice" class="save-ok">{{ pairNotice }}</p>
      </div>

      <div class="card">
        <div class="section-label">Watch Telemetry &amp; Zero-Config Companion Bridge (:11210)</div>
        <p class="hub-desc">
          Paired Wear OS watches switch offline-first with optimistic watchface updates and
          auto-route via Bluetooth Companion RFCOMM to Phone (works outdoors without Wi-Fi), Android
          NSD (<code>_kronis-hub._tcp.</code>), or cached LAN mesh hubs. Raw 50 Hz IMU samples stay in
          local JSONL buffers and never bloat <code>cr-sqlite</code>.
        </p>
        <div class="row-input">
          <input
            type="text"
            v-model="hubAddr"
            placeholder="0.0.0.0:11210"
          />
          <button type="button" class="btn btn-primary" :disabled="saving" @click="saveHub">
            {{ saving ? 'Saving...' : 'Save Hub Addr' }}
          </button>
        </div>
        <label class="hub-auth-toggle">
          <input type="checkbox" v-model="requireSignedHub" @change="saveHub" />
          <span>Require Ed25519 signed telemetry from paired keys (unpaired/unsigned batches rejected)</span>
        </label>
        <p v-if="saveNotice" class="save-ok">{{ saveNotice }}</p>
      </div>

      <div class="card">
        <div class="section-label">Manual Mesh Peers</div>
        <div class="row-input" style="margin-bottom: 0.75rem">
          <input type="text" v-model="newPeerLabel" placeholder="Peer label (e.g. laptop or phone)" />
          <input type="text" v-model="newPeerAddr" placeholder="peer-host:11204" />
          <button
            type="button"
            class="btn"
            :disabled="!newPeerAddr.trim() || saving"
            @click="addPeer"
          >
            Add Peer
          </button>
        </div>

        <div v-if="meshInfo.config.peers.length === 0" class="empty-msg">
          No mesh peers paired yet. Generate a pairing invite above or add a manual peer address.
        </div>

        <div v-else class="peer-list">
          <div v-for="p in meshInfo.config.peers" :key="p.id" class="peer-row">
            <div class="peer-main">
              <span class="badge badge-accent">{{ p.label }}</span>
              <span class="mono peer-addr">{{ p.addr }}</span>
              <span v-if="p.pubkey_hex" class="badge mono" :title="p.pubkey_hex">
                pk:{{ p.pubkey_hex.slice(0, 8) }}…
              </span>
            </div>
            <div class="peer-actions">
              <button type="button" class="btn btn-primary btn-sm" :disabled="saving" @click="syncPeer(p.addr)">
                Sync Now
              </button>
              <button type="button" class="btn btn-danger btn-sm" @click="removePeer(p.id)">
                Remove
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>

    <account-modal
      v-if="accountModalOpen"
      @close="accountModalOpen = false"
      @updated="loadMesh"
    />
  </div>
</template>

<script lang="ts">
import { defineComponent } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import ErrorDisplay from '../components/subviews/ErrorDisplay.vue';
import AccountModal from '../components/modals/AccountModal.vue';
import {
  AcceptPairingResultDto,
  AuthStateDto,
  MeshInfoDto,
  MeshPeerDto,
  PairingInviteDto,
  StartOAuthResultDto,
  SyncPeerResultDto,
  formatError,
} from '../types';

export default defineComponent({
  name: 'Mesh',
  components: { ErrorDisplay, AccountModal },
  data() {
    return {
      meshInfo: null as MeshInfoDto | null,
      authState: null as AuthStateDto | null,
      accountModalOpen: false,
      oauthClientId: '',
      oauthClientSecret: '',
      pendingOAuthUrl: '',
      pendingRedirectUri: '',
      manualCallbackInput: '',
      newOfflineUserName: '',
      authBusy: false,
      authNotice: '',
      hubAddr: '0.0.0.0:11210',
      requireSignedHub: false,
      generatedInvite: null as PairingInviteDto | null,
      inviteCopied: false,
      pairInput: '',
      pairLabel: '',
      pairingBusy: false,
      pairNotice: '',
      newPeerLabel: '',
      newPeerAddr: '',
      saving: false,
      saveNotice: '',
      errorText: '',
      unlistenUpdated: null as UnlistenFn | null,
    };
  },
  methods: {
    async loadMesh() {
      this.errorText = '';
      try {
        const [info, auth] = await Promise.all([
          invoke<MeshInfoDto>('get_mesh_info'),
          invoke<AuthStateDto>('get_auth_state'),
        ]);
        this.meshInfo = info;
        this.hubAddr = info.config.hub_addr;
        this.requireSignedHub = Boolean(info.config.require_signed_hub);
        this.authState = auth;
        if (!this.oauthClientId && auth.oauth_client_id) {
          this.oauthClientId = auth.oauth_client_id;
        }
        if (!auth.pending_auth) {
          this.pendingOAuthUrl = '';
          this.pendingRedirectUri = '';
        }
      } catch (e) {
        this.errorText = formatError(e);
      }
    },
    async beginGoogleOAuth() {
      this.authBusy = true;
      this.errorText = '';
      this.authNotice = '';
      try {
        const res = await invoke<StartOAuthResultDto>('start_google_oauth', {
          clientId: this.oauthClientId.trim() || null,
          clientSecret: this.oauthClientSecret.trim() || null,
          openBrowser: true,
        });
        this.pendingOAuthUrl = res.auth_url;
        this.pendingRedirectUri = res.redirect_uri;
        this.authNotice = res.browser_opened
          ? 'Browser opened for Google Sign-In. Complete consent to switch into your isolated space.'
          : 'Consent URL ready below; open it in a browser and paste the callback URL/code if needed.';
        await this.loadMesh();
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.authBusy = false;
      }
    },
    async finishManualOAuth() {
      this.authBusy = true;
      this.errorText = '';
      this.authNotice = '';
      try {
        this.authState = await invoke<AuthStateDto>('complete_google_oauth_manual', {
          callbackInput: this.manualCallbackInput.trim(),
        });
        this.manualCallbackInput = '';
        this.pendingOAuthUrl = '';
        this.pendingRedirectUri = '';
        this.authNotice = `Signed in (${this.authState.active_space}).`;
        await this.loadMesh();
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.authBusy = false;
      }
    },
    async addOfflineUser() {
      this.authBusy = true;
      this.errorText = '';
      this.authNotice = '';
      try {
        this.authState = await invoke<AuthStateDto>('create_offline_user', {
          displayName: this.newOfflineUserName.trim(),
          handle: null,
        });
        this.newOfflineUserName = '';
        this.authNotice = `Created and switched to ${this.authState.active_space}.`;
        await this.loadMesh();
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.authBusy = false;
      }
    },
    async switchAccount(userHash: string | null) {
      this.authBusy = true;
      this.errorText = '';
      this.authNotice = '';
      try {
        this.authState = await invoke<AuthStateDto>('switch_user_account', { userHash });
        this.authNotice = `Switched active space to ${this.authState.active_space}.`;
        await this.loadMesh();
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.authBusy = false;
      }
    },
    async removeAccount(userHash: string) {
      this.authBusy = true;
      this.errorText = '';
      this.authNotice = '';
      try {
        this.authState = await invoke<AuthStateDto>('remove_user_account', { userHash });
        this.authNotice = 'Account removed from local registry.';
        await this.loadMesh();
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.authBusy = false;
      }
    },
    async generatePairingInvite() {
      this.pairingBusy = true;
      this.errorText = '';
      this.pairNotice = '';
      this.inviteCopied = false;
      try {
        this.generatedInvite = await invoke<PairingInviteDto>('create_pairing_invite', {
          ttlMinutes: 15,
        });
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.pairingBusy = false;
      }
    },
    async copyInviteUri() {
      if (!this.generatedInvite) return;
      try {
        await navigator.clipboard.writeText(this.generatedInvite.invite_uri);
        this.inviteCopied = true;
      } catch {
        this.pairNotice = 'Select the invite URI box above and copy manually.';
      }
    },
    async acceptPairingInvite() {
      if (!this.pairInput.trim()) return;
      this.pairingBusy = true;
      this.errorText = '';
      this.pairNotice = '';
      try {
        const res = await invoke<AcceptPairingResultDto>('accept_pairing_invite', {
          inviteInput: this.pairInput.trim(),
          customLabel: this.pairLabel.trim() || null,
        });
        this.pairInput = '';
        this.pairLabel = '';
        this.pairNotice = res.synced
          ? `Paired ${res.paired_label} (${res.paired_addr}) and synced ${res.applied_changes} CRDT changes.`
          : `Paired ${res.paired_label} (${res.paired_addr}). ${res.sync_error || ''}`.trim();
        await this.loadMesh();
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.pairingBusy = false;
      }
    },
    async persistConfig(nextPeers?: MeshPeerDto[], nextTrustedPubkeys?: string[]) {
      const peersToSave = nextPeers ?? this.meshInfo?.config.peers ?? [];
      const trustedToSave = nextTrustedPubkeys ?? this.meshInfo?.config.trusted_pubkeys ?? [];
      this.saving = true;
      this.errorText = '';
      this.saveNotice = '';
      try {
        const updated = await invoke<MeshInfoDto>('save_mesh_config', {
          config: {
            hub_addr: this.hubAddr.trim() || '0.0.0.0:11210',
            peers: peersToSave,
            trusted_pubkeys: trustedToSave,
            require_signed_hub: this.requireSignedHub,
          },
        });
        this.meshInfo = updated;
        this.requireSignedHub = Boolean(updated.config.require_signed_hub);
        this.saveNotice = 'Mesh configuration saved.';
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.saving = false;
      }
    },
    async saveHub() {
      await this.persistConfig();
    },
    async addPeer() {
      if (!this.meshInfo || !this.newPeerAddr.trim()) return;
      const peer = {
        id: `peer-${Date.now()}`,
        label: this.newPeerLabel.trim() || 'peer',
        addr: this.newPeerAddr.trim(),
        added_at_ms: Date.now(),
      };
      const next = [...this.meshInfo.config.peers, peer];
      this.newPeerLabel = '';
      this.newPeerAddr = '';
      await this.persistConfig(next);
    },
    async removePeer(id: string) {
      if (!this.meshInfo) return;
      const removed = this.meshInfo.config.peers.find((p) => p.id === id);
      const next = this.meshInfo.config.peers.filter((p) => p.id !== id);
      let nextTrusted = this.meshInfo.config.trusted_pubkeys;
      if (removed?.pubkey_hex) {
        const stillUsed = next.some(
          (p) => p.pubkey_hex && p.pubkey_hex.toLowerCase() === removed.pubkey_hex!.toLowerCase(),
        );
        if (!stillUsed) {
          nextTrusted = nextTrusted.filter(
            (k) => k.toLowerCase() !== removed.pubkey_hex!.toLowerCase(),
          );
        }
      }
      await this.persistConfig(next, nextTrusted);
    },
    async syncPeer(peerAddr: string) {
      this.saving = true;
      this.errorText = '';
      this.saveNotice = '';
      try {
        const res = await invoke<SyncPeerResultDto>('sync_with_peer', { peerAddr });
        this.saveNotice = `Synced ${res.applied_changes} CRDT changes from ${res.peer_addr} (db_v=${res.max_db_version}).`;
        await this.loadMesh();
      } catch (e) {
        this.errorText = formatError(e);
      } finally {
        this.saving = false;
      }
    },
  },
  async mounted() {
    await this.loadMesh();
    this.unlistenUpdated = await listen('kronis-updated', async () => {
      await this.loadMesh();
    });
  },
  beforeUnmount() {
    if (this.unlistenUpdated) {
      this.unlistenUpdated();
      this.unlistenUpdated = null;
    }
  },
});
</script>

<style scoped>
.mesh-view {
  padding: clamp(0.85rem, 2.2vw, 1.45rem);
  padding-bottom: 2rem;
  width: 100%;
  display: flex;
  flex-direction: column;
  gap: 1rem;
}

.mesh-content {
  display: flex;
  flex-direction: column;
  gap: 1rem;
}

.btn-sm {
  padding: 0.35rem 0.65rem;
  font-size: 11px;
}

.info-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0.75rem;
}

.info-card {
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
}

.info-label {
  font-size: 10px;
  text-transform: uppercase;
  letter-spacing: 0.1em;
  color: var(--text-3);
}

.info-value {
  font-size: 13px;
  color: var(--text);
  word-break: break-all;
}

.info-sub {
  font-size: 11px;
  color: var(--text-2);
}

.path-val {
  font-size: 11px;
}

.hub-desc {
  font-size: 11px;
  color: var(--text-2);
  margin-bottom: 0.65rem;
}

.row-input {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
}

.row-input input {
  flex: 1;
  min-width: 180px;
}

.save-ok {
  margin-top: 0.5rem;
  font-size: 11px;
  color: var(--green);
}

.peer-list {
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
}

.peer-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  padding: 0.5rem 0.7rem;
  background: var(--surface-2);
  border: 1px solid var(--border);
  border-radius: 6px;
}

.peer-main {
  display: flex;
  align-items: center;
  gap: 0.55rem;
}

.peer-addr {
  font-size: 12px;
  color: var(--green);
}

.empty-msg {
  font-size: 11px;
  color: var(--text-3);
  font-style: italic;
}

.oauth-pending-box {
  padding: 0.65rem 0.75rem;
  background: var(--surface-2);
  border: 1px solid var(--accent-dim);
  border-radius: 6px;
}

.oauth-link {
  color: var(--accent-text);
  margin-left: 0.4rem;
  text-decoration: underline;
}

.account-summary-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  flex-wrap: wrap;
}

.account-summary-left {
  display: flex;
  align-items: center;
  gap: 0.75rem;
}

.mesh-avatar-img,
.mesh-avatar-fallback {
  width: 40px;
  height: 40px;
  border-radius: 50%;
  object-fit: cover;
  border: 1px solid var(--accent);
}

.mesh-avatar-fallback {
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgba(124, 108, 255, 0.18);
  color: var(--accent);
  font-weight: 700;
  font-size: 13px;
}

.hub-auth-toggle {
  display: flex;
  align-items: center;
  gap: 0.55rem;
  margin-top: 0.7rem;
  font-size: 12px;
  color: var(--text-dim);
  cursor: pointer;
}

.hub-auth-toggle input[type='checkbox'] {
  accent-color: var(--accent);
  width: 15px;
  height: 15px;
  flex-shrink: 0;
}

@media (max-width: 700px) {
  .info-grid {
    grid-template-columns: 1fr;
  }
}
</style>
