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
        <div class="section-label">Watch Telemetry Hub (:11210)</div>
        <p class="hub-desc">
          4-byte BE length-framed TCP ingestion endpoint for OnePlus Watch 2R
          (<code>OPWWE234</code>) schema-2 events. Raw 50 Hz IMU samples stay in JSONL logs and
          never enter <code>cr-sqlite</code>.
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
        <p v-if="saveNotice" class="save-ok">{{ saveNotice }}</p>
      </div>

      <div class="card">
        <div class="section-label">Manual Mesh Peers</div>
        <div class="row-input" style="margin-bottom: 0.75rem">
          <input type="text" v-model="newPeerLabel" placeholder="Peer label (e.g. desktop-fedora)" />
          <input type="text" v-model="newPeerAddr" placeholder="192.168.1.42:11204" />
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
          No manual mesh peers configured yet.
        </div>

        <div v-else class="peer-list">
          <div v-for="p in meshInfo.config.peers" :key="p.id" class="peer-row">
            <div class="peer-main">
              <span class="badge badge-accent">{{ p.label }}</span>
              <span class="mono peer-addr">{{ p.addr }}</span>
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
  </div>
</template>

<script lang="ts">
import { defineComponent } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import ErrorDisplay from '../components/subviews/ErrorDisplay.vue';
import { MeshInfoDto, MeshPeerDto, SyncPeerResultDto, formatError } from '../types';

export default defineComponent({
  name: 'Mesh',
  components: { ErrorDisplay },
  data() {
    return {
      meshInfo: null as MeshInfoDto | null,
      hubAddr: '0.0.0.0:11210',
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
        const info = await invoke<MeshInfoDto>('get_mesh_info');
        this.meshInfo = info;
        this.hubAddr = info.config.hub_addr;
      } catch (e) {
        this.errorText = formatError(e);
      }
    },
    async persistConfig(nextPeers?: MeshPeerDto[]) {
      const peersToSave = nextPeers ?? this.meshInfo?.config.peers ?? [];
      this.saving = true;
      this.errorText = '';
      this.saveNotice = '';
      try {
        const updated = await invoke<MeshInfoDto>('save_mesh_config', {
          config: {
            hub_addr: this.hubAddr.trim() || '0.0.0.0:11210',
            peers: peersToSave,
            trusted_pubkeys: this.meshInfo?.config.trusted_pubkeys ?? [],
          },
        });
        this.meshInfo = updated;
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
      const next = this.meshInfo.config.peers.filter((p) => p.id !== id);
      await this.persistConfig(next);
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
  padding: 1.35rem 1.5rem 2rem;
  max-width: 1020px;
  margin: 0 auto;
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

@media (max-width: 700px) {
  .info-grid {
    grid-template-columns: 1fr;
  }
}
</style>
